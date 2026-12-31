---
id: ADDRESS
title: Addressing a definition
status: normative
governs:
  - crates/tui/src/app.rs
  - crates/tui/src/app/opening.rs
  - crates/tui/src/app/turns.rs
  - crates/tui/src/state.rs
  - crates/tui/src/state/attachments.rs
  - crates/tui/src/state/queue.rs
  - crates/tui/src/state/completion.rs
  - crates/tui/src/state/settings.rs
  - crates/tui/src/render.rs
  - crates/tui/src/render/transcript.rs
  - crates/tui/src/render/prompt.rs
  - crates/tui/src/render/beneath.rs
  - crates/core/src/delegate.rs
  - crates/core/src/policy.rs
  - crates/agent/src/agents.rs
  - crates/agent/src/standing_definition.rs
  - crates/agent/src/delegate.rs
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
  - crates/agent/src/turn.rs
  - crates/agent/src/turn/hooked.rs
  - crates/agent/src/turn/result.rs
  - crates/agent/src/turn/delegate_end.rs
  - crates/agent/src/turn/setup.rs
  - crates/agent/src/turn/round_steps.rs
  - crates/agent/src/turn/prompts.rs
  - crates/agent/src/turn/task.rs
  - crates/agent/src/turn/sentences.rs
  - crates/cli/src/main.rs
  - crates/cli/src/invocation.rs
  - crates/cli/src/flags.rs
  - crates/cli/src/workspace.rs
  - crates/cli/src/doctor.rs
  - crates/cli/src/plain.rs
  - crates/tui/src/status.rs
  - crates/tui/src/command_table.rs
  - crates/ui-bridge/src/standing.rs
guards:
  - symbol: Policy::address
  - symbol: Session::address
documented-by:
  - docs/website/docs/reference/commands.md
  - docs/website/docs/customize/agents.md
  - docs/website/docs/reference/cli.md
---

## Scope

How a person runs a definition themselves, in place of describing what they want and hoping the
planner selects one. What the line looks like, what it starts, what that thing may do, and how long
it lasts.

What a definition is, where one is read from and what it is trusted for is
[delegation.md](delegation.md) and is unchanged here. What a delegate is and what it may not do is
that file too, and nothing below relaxes any of it. The `/` surface every command shares is
[commands.md](commands.md).

## What exists today

A definition is a file naming a kind, narrowing that kind's tools and optionally naming a model and
the skills it is offered; it is resolved before every turn from the person's own directory and from
a checkout they vouched for, and a source nobody vouched for is counted rather than named. All of
that is [delegation.md](delegation.md)'s and holds whoever selects from the set.

The interactive session selects from it with `/agent <name> <task>`. The interface resolves the set
when the line is submitted, and a name matching nothing, a missing task or a model needing a sign-in
runs nothing and says so. Otherwise the next turn carries the name. The driver resolves the set
again for that turn and the kernel decides the rest in `Policy::address`: the capabilities, the tools
offered, and the refusal of a name that is not there. The driver offers only those tools and refuses
a call to any other by name, and the interface draws the reply under the name the driver matched.

`--agent <name>` on the command line selects a definition for every turn of an interactive session,
a session in lines or a one-shot run ([CLI-17](cli.md#CLI-17)). The name is matched against the same
set before the first turn, and each turn then carries it as a `/agent` line's turn does. The
`agent` key in the person's own settings does the same where the flag is absent
([ADDRESS-13](#ADDRESS-13)).

The desktop front end addresses a definition in a bot's conversation and for a turn a person
summons a bot for. [MEMORY-10](definition-memory.md#MEMORY-10) specifies that every turn in a
desktop bot's conversation addresses the bot's definition, and the desktop does so for a bot that
has one. [MEMORY-14](definition-memory.md#MEMORY-14) specifies that a turn a person summons a bot
for, in a project's chat or in another bot's conversation, addresses that bot's definition for that
turn alone. A definition a person picks in the desktop composer's `@` list addresses that
definition for one turn, as a `/agent` line does ([ADDRESS-2](#ADDRESS-2),
[ADDRESS-3](#ADDRESS-3)). A session whose record names a definition works under it on the desktop as
it does in the terminal ([ADDRESS-3](#ADDRESS-3)), and one whose record names none works under the
`agent` setting's ([ADDRESS-13](#ADDRESS-13)). The bridge's `session.agent` picks a definition for a
session before its first turn ([ADDRESS-3](#ADDRESS-3)). The desktop
composer's agent control reads and picks through it in a chat that is no bot's
([ADDRESS-2](#ADDRESS-2)).

## The comparison, and what it is worth

This is not a case where a comparable tool has made an argument this program has failed to answer.
None of the three has made an argument at all.

| | What it offers | What it says about why |
|---|---|---|
| Claude Code | a person may name a subagent in a prompt | documented as a fallback for when automatic delegation is not enough |
| opencode | a `primary` mode, cycled with Tab | where the boundary sits, never why it sits there |
| Codex | an `/agent` command | shipped after upvotes, with no statement that single-agent had been deliberate |

This program is the only one of the four with a written position, so what is on the table is
whether the convenience is worth the surface, not whether it is behind somebody else's reasoning.
The position is worth keeping where it is kept for a reason, and the reasons are specific: each of
the three clauses standing in the way is about a run nobody is watching. That is what
[ADDRESS-1](#ADDRESS-1) turns on.

## What it is

<a id="ADDRESS-1"></a>
### ADDRESS-1: what a person addresses is a run of their own, and never a delegate

A definition supplies four things to the run a person addresses: the prompt, the narrowing, the
model, and the skills it names ([DELEGATE-23](delegation.md#DELEGATE-23)).
[MEMORY-4](definition-memory.md#MEMORY-4) adds a fifth: where the memory it keeps is, which the run
reads itself. A `spawns:` line ([DELEGATE-30](delegation.md#DELEGATE-30)) holds the run to the
delegates it names, as it holds a delegate. It supplies nothing else, and in particular it does not
make the run a delegate. The person is at the keyboard, so the run holds the screen, the confirmer,
the task list and the way to ask a question, exactly as any turn of theirs does.

**Why.** The clauses in [delegation.md](delegation.md) that would forbid this are each about a run
nobody is looking at. A delegate puts no question to a person because its task came from a planner
and a question about it asks somebody to arbitrate something they never set up. Nothing but its
report crosses back because absorbing the log is the whole point of spawning one. It does not
outlive its turn because a person told the turn is over reasonably believes nothing of theirs is
still being read or written.

A person who typed the line set the task up, is watching the result, and has not been told anything
is over. So the answer is a different kind of run and not a delegate with three clauses relaxed:
relaxing them would leave the reasons behind and keep the words, and the next thing spawned by a
planner would inherit the relaxation.

`verified-by: bravebot_agent::turn::an_addressed_turn_runs_under_its_definitions_prompt_model_and_kind`
`verified-by: bravebot_agent::turn::an_addressed_turn_is_offered_only_the_skills_its_definition_names`

## The line

<a id="ADDRESS-2"></a>
### ADDRESS-2: the word is written in this program, and the name is an argument

`/agent <name> <task>`. `agent` is a string literal in the command table like every other command
word, allocated when this program is built. The definition's name is not a command, is not in the
table, and does not put a word on the `/` surface: it is an argument on a line somebody typed,
which is where content belongs.

**Why.** The surface stays one word wide however many definitions a machine holds, which is what
keeps it small enough to reason about. A name read from a directory could never be a command word
itself: a definition's name is written by whoever wrote the definition, it can be composed to read
like an instruction, and the rule that keeps a skill from being a command is exactly that.

**What the alternatives cost.** An `@name` written into the text of a prompt is taken: `@` names a
file there, and a second meaning would make one prefix mean two things at the moment a person is
typing fastest. A bare `name: task` line would make every sentence containing a colon a dispatch. A
word plus an argument is the shape every other command here already has, and the whole word is the
command, so `/agents are useful` stays a prompt.

The `@` list is a second way to address a definition, and it costs the first alternative's
ambiguity only in what the person sees. The terminal lists the definitions a message may be
addressed to as rows above the files, each with its description. The desktop lists the same
definition rows under an Agents heading, each with its description, and lists its bots as rows of
its own. It lists only the definitions whose name is a slug, because the turn it sends names the
definition as `address`, which takes only a slug, so a definition named otherwise is reached on the
desktop by no row and in the terminal by `/agent`. A definition named exactly as typed is listed
first, so the limit on how many rows are listed never leaves it out. The rows, how a typed word
matches them and what Enter does on one are
`bravebot-mentions`', and the bridge offers them to a client that asks, so a client that takes
them cannot read a pick differently from the terminal
([MEMORY-14](definition-memory.md#MEMORY-14)). A pick is never written as an `@` name. It writes a
`[@Name]` marker and stages the definition beside the line, as a dropped file is staged
([DROP-6](dropping.md#DROP-6)), so in the text of a prompt `@` still names only a file. Enter on a
line whose marker is still in it addresses the definition exactly as `/agent <name> <task>` would,
with the marker taken out of the task. A line holds one pick: taking a second row takes the first
marker out of the line, so the name sent is the second and the first marker is not left in the task.
On the desktop this holds across the two kinds of row: picking a definition takes out a bot picked
earlier on the line, and picking a bot takes out a definition. A desktop line holding only the
marker sends nothing, says a task is needed, and keeps the line in the box
([ADDRESS-5](#ADDRESS-5)).
Shift-Enter starts a line in the box and does not send it, so it leaves the marker and the pick as
they are. The heading over the rows a person picks from says which kind of thing they are, and
the list is the cost: a person typing `@` is offered names that a directory's files do not
contain, and has to read which kind each row is.

The desktop composer also has an agent control, which picks a definition for every turn of a chat
([ADDRESS-3](#ADDRESS-3)). Its menu opens only when a person opens it. The first row is Default, with
the `agent` setting's definition, the one the record names, or "No agent" under it. Where a pick was
made before the control read the chat, the row says only that it is what the chat uses without a
pick. The other rows are the definitions `session.agent` offers, whose names are slugs. Picking
Default drops the pick. What the bridge refuses is said in the window's error toast, and the list is
read again, so a name that is gone leaves it. While a turn runs and
after the first turn the control is the definition's name alone, with nothing to press, and a chat
that went on with no definition shows none. A bot's chat has no control, because it runs under the
bot's definition ([MEMORY-10](definition-memory.md#MEMORY-10)).

A turn stopped before it did anything puts the whole line back in the box, name and all, as a
stopped prompt is put back. The task alone would be a prompt for the session's own planner, and
Enter on it would run the work under everything the definition was there to take away. In a session
started under that definition ([CLI-17](cli.md#CLI-17)) only the task comes back, because Enter on
it already addresses the definition.

`verified-by: bravebot_tui::app::tests::naming::a_session_can_address_a_definition`
`verified-by: bravebot_tui::app::tests::naming::a_longer_word_starting_with_agent_is_a_prompt`
`verified-by: bravebot_tui::app::tests::naming::a_stopped_addressed_turn_puts_the_whole_agent_line_back_in_the_box`
`verified-by: bravebot_tui::app::tests::naming::a_stopped_turn_comes_back_naming_a_definition_only_where_the_session_would_not`
`verified-by: bravebot_mentions::lib::a_typed_word_picks_the_definitions_whose_name_holds_it`
`verified-by: bravebot_mentions::lib::the_marker_is_not_an_at_word_and_a_name_cannot_break_it`
`verified-by: bravebot_mentions::lib::a_name_typed_in_full_is_offered_first_past_the_cap`
`verified-by: bravebot_ui_bridge::addressing::the_at_list_offers_the_definitions_ahead_of_the_files`
`verified-by: bravebot_ui_bridge::addressing::the_at_list_leaves_out_a_definition_whose_name_is_no_slug`
`verified-by: bravebot_ui_bridge::mentions_running_tests::offering_definitions_during_a_turn_uses_the_last_list`
`verified-by: bravebot_tui::app::tests::summoning::the_definitions_are_listed_ahead_of_the_files_with_what_each_is_for`
`verified-by: bravebot_tui::app::tests::summoning::a_picked_definition_addresses_the_line_as_the_agent_command_does`
`verified-by: bravebot_tui::app::tests::summoning::a_second_definition_picked_replaces_the_first_and_only_it_is_sent`
`verified-by: bravebot_tui::app::tests::summoning::shift_enter_on_a_picked_definition_starts_a_line_and_keeps_the_pick`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/addressing.test.mjs holds stageDefinition to replacing the half-typed word with the marker the bridge's row carries, which bravebot_mentions::marker builds and bravebot_mentions does not read as an @ name, a second definition pick to replacing the first, a bot pick and a definition pick to replacing each other, and addressOf to being null once the marker is deleted; ui/scripts/mentions.test.mjs holds a definition row's kind and description to reaching the composer's offer; make check-ui runs both)`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/agent-picker.test.mjs holds the composer's agent control to a Default row and one row per offered name before the first turn, to the name with nothing to press while a turn runs and after it, to passing a refusal to the window's toast and reading the list again, and to the composer drawing it only in a chat that is no bot's; make check-ui runs it)`

<a id="ADDRESS-3"></a>
### ADDRESS-3: only a line a person typed into the box, or the command line that started the session

The line comes off the input box and from nowhere else. Never a line the planner produced, never
text read out of a file, never anything a processor returned, never one reconstructed from a
transcript. A model that writes `/agent` has written six characters, and they reach a person's
screen as six characters.

**Why.** An addressed run works under a prompt the session's planner did not write and under a
narrowing it did not choose, which is a decision a turn is not allowed to take on its own. The
endorsement for it is the keystroke, so the keystroke is the only thing that may produce one.

The command line that started a session or a run is the other source. `--agent <name>`
([CLI-17](cli.md#CLI-17)) is an argument a person typed, so the reasoning above applies to it, and
it is read before any turn exists, so no turn's output can set it. It names the definition for every
turn of the session, while a `/agent` line names one for a single turn.

The person's own settings file is a third source for the same reason, and only for the file the
person wrote or named ([ADDRESS-13](#ADDRESS-13)).

The session record is a fourth source, and only for a name that source got from the second. The
driver writes the name `--agent` gave into the record of the session it started, and a session
resumed, continued or forked from that record works under the same name. What stands in for the
keystroke on a resume is the person's own earlier `--agent` and their choice to resume that session.
The name is only ever written by the driver, from the argument, under the state directory and never
from a checkout, so no turn's output and no file in a checkout can set it. It is matched against
the set a turn starting now would resolve ([ADDRESS-5](#ADDRESS-5)) before any turn is sent, so an
edit to the definition is followed. A name that matches nothing now is said, with the definition
named and that the narrowing is gone, and the session opens without it and no longer records it. A
definition whose model needs a sign-in, or is written for a service that has no `provider` block, is
refused, as at the start ([ADDRESS-11](#ADDRESS-11)), rather than replaced by the planner. A
`--agent` on the command line that resumes names the definition for that session in place of the
recorded one. A `/clear` opens a new record under the definition the session still works under.

A session resumed or forked on the desktop follows the recorded name too. The name is matched when
the session's first turn there is sent, after the trust question is answered, and the turns after
it use that match. Every turn is then addressed to the definition, `/loop` ticks and `/goal` rounds
included. The window is told once, in the transcript, that the name was found or that it is gone.
Where the definition's model cannot be used the turn is refused, nothing is sent and the record keeps
the name, so a turn sent after the definition is fixed is matched again. A turn in a bot's
conversation runs under the bot's definition whatever the record names, and the record then names
none.

A definition a person picks for a session through the bridge's `session.agent` is a fifth source. The
pick stands in for the keystroke, and it names the definition for every turn, as `--agent` does. The
bridge refuses a name that is not in the set a turn starting now would resolve
([ADDRESS-5](#ADDRESS-5)), and takes a pick only before the session's first turn there has settled
the definition. It refuses a pick while a turn runs and in a bot's conversation. The first turn
matches the name again, before anything is sent. Where the name is gone or its model cannot be used,
the turn is refused, nothing is sent, and the person can pick another. The order is the pick, then the
recorded name, then the `agent` setting's ([ADDRESS-13](#ADDRESS-13)), so a pick on a reopened session
replaces the recorded name, as `--agent` on a resume does, and the record then carries the picked name.
A pick dropped before the first turn leaves the recorded name in force. A pick that no turn was sent
under is not recorded. Definitions whose name is not a slug are not listed to pick. The method is not
offered to a client of the host or to a paired device ([HOST-3](local-host.md#HOST-3)).
The main process forwards only `session` and `name` from a window's request. In a bot's
conversation, and for a session it knows no folder for, it refuses a pick or a dropped pick before
asking the bridge.

The window's sentences for these are its own. They do not name `--agent` or `/agent`, as the
terminal's sentences do, because the window has neither. A name that matches nothing is said with that name and without the
list of the others, which the agent control shows. A turn refused for a missing pick has the code
`agent_missing`, and one refused for a model that cannot be used has `agent_model_unusable`. The
window titles its card from the code and shows the sentence as it arrived.

[MEMORY-10](definition-memory.md#MEMORY-10) adds a second source: a
turn in a desktop bot's conversation addresses that bot's definition. The name comes from the
conversation a person opened rather than from a line, and nothing a turn produced chooses it, so
what stands in for the keystroke is making the bot and opening its conversation.
[MEMORY-14](definition-memory.md#MEMORY-14) adds a third: a bot a person picked in the desktop's
`@` list for one message. The pick stands in for the keystroke, and the name lasts that turn, as a
`/agent` line's does.

A definition a person picked in the desktop's `@` list for one message is the last source
([ADDRESS-2](#ADDRESS-2)). The pick stands in for the keystroke, as a bot's does, and the name lasts
that turn. The window never names the definition on `turn.send` itself: the main process strips
`address` from every request a window sends, and takes a pick only on its own channel,
`bravebot:definitions:address`. There it checks the picked name against the set the bridge resolves
for that session at the moment of sending, by asking `mentions.offer` for the definition rows, and
sends the turn with `address` only when a definition row has exactly that name. A name the bridge
did not list sends nothing, and the refusal names the definition and lists the definitions the
bridge offers for a bare `@`. In a bot's conversation the bot's own definition stays standing, as it does for a summon. The
bridge resolves the set again for the turn ([ADDRESS-5](#ADDRESS-5)), so a definition removed
between the check and the turn ends in `turn.error` naming it, and nothing is sent. A line with a
pick is never sent into a running turn: it is queued, keeps its pick and is addressed when it
starts.

`verified-by: bravebot_tui::app::tests::naming::a_line_addressing_a_definition_queued_while_a_turn_ran_addresses_it_when_the_turn_ends`
`verified-by: bravebot_cli::main::the_agent_flag_is_taken_out_with_the_name_it_gave`
`verified-by: bravebot_tui::app::tests::remainder::a_name_from_the_command_line_is_worked_under_where_it_was_written_and_refused_where_not`
`verified-by: bravebot_session::sessions::a_session_records_the_definition_it_was_started_under_and_its_fork_and_resume_keep_it`
`verified-by: bravebot_tui::app::tests::naming::a_resumed_session_works_under_the_definition_its_record_names`
`verified-by: bravebot_tui::app::tests::naming::a_recorded_definition_that_is_gone_is_said_and_the_session_opens_without_it`
`verified-by: bravebot_tui::app::tests::naming::a_recorded_definition_whose_model_needs_a_sign_in_is_refused_not_replaced`
`verified-by: bravebot_cli::running::a_continued_run_works_under_the_definition_the_session_recorded`
`verified-by: bravebot_tui::app::tests::naming::a_name_typed_with_a_resume_replaces_the_recorded_one`
`verified-by: bravebot_agent::standing_definition::the_typed_name_outranks_the_recorded_one_and_only_a_recorded_miss_is_survivable`
`verified-by: bravebot_tui::app::tests::naming::a_cleared_session_records_the_definition_it_still_works_under`
`verified-by: bravebot_cli::running::a_definition_named_on_a_continued_run_replaces_the_recorded_one`
`verified-by: bravebot_ui_bridge::interop::resuming_a_session_started_under_a_definition_keeps_recording_it`
`verified-by: bravebot_ui_bridge::addressing::a_session_started_under_a_definition_runs_its_turns_here_under_it`
`verified-by: bravebot_ui_bridge::addressing::a_fork_of_a_session_started_under_a_definition_keeps_the_name`
`verified-by: bravebot_ui_bridge::addressing::a_recorded_definition_that_is_gone_is_reported_and_no_longer_recorded`
`verified-by: bravebot_ui_bridge::addressing::a_recorded_definition_whose_model_cannot_be_used_refuses_the_turn_until_it_is_fixed`
`verified-by: bravebot_ui_bridge::addressing::a_bots_definition_wins_over_the_recorded_one_and_is_not_recorded`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/addressing.test.mjs holds the window's reducer to adding a session.agent event's notice to the transcript as a note, a warning where the definition is gone; ui/scripts/agent-picker.test.mjs holds a turn refused with agent_missing or agent_model_unusable to a card titled from the code, with the bridge's sentence and the actions that fix it; make check-ui runs both)`
`verified-by: bravebot_ui_bridge::addressing::a_picked_definition_runs_every_turn_and_is_recorded`
`verified-by: bravebot_ui_bridge::addressing::a_pick_on_a_reopened_chat_replaces_the_recorded_definition`
`verified-by: bravebot_ui_bridge::addressing::a_pick_after_the_first_turn_is_refused`
`verified-by: bravebot_ui_bridge::addressing::a_pick_naming_nothing_is_refused_and_changes_nothing`
`verified-by: bravebot_ui_bridge::addressing::a_picked_definition_that_cannot_be_used_refuses_the_turn_until_it_is_fixed`
`verified-by: bravebot_ui_bridge::addressing::a_pick_in_a_bots_chat_is_refused`
`verified-by: bravebot_ui_bridge::mentions_running_tests::an_agent_is_not_picked_or_cleared_while_a_turn_runs`
`verified-by: bravebot_ui_bridge::mentions_running_tests::reading_the_sessions_agent_does_not_wait_for_a_turn_holding_the_session`
`verified-by: bravebot_ui_bridge::allowlist::a_method_the_host_does_not_name_is_refused_whether_or_not_the_bridge_has_it`
`verified-by: by-construction (the desktop's main process is not a crate this workspace compiles; ui/scripts/agent-picker.test.mjs holds refusedAgentPick to refusing a pick in a bot's chat and for a session with no known folder, and the request handler to calling it before forwarding; ui/scripts/sanitise.test.mjs holds session.agent to forwarding session and name alone; make check-ui runs both)`
`verified-by: bravebot_ui_bridge::addressing::an_address_to_a_definition_that_is_no_bot_runs_under_it_for_one_turn`
`verified-by: bravebot_ui_bridge::addressing::an_address_naming_nothing_resolved_sends_nothing_and_names_it`
`verified-by: by-construction (the desktop's main process is not a crate this workspace compiles; ui/scripts/addressing.test.mjs holds sendAddressedTurn, given a fake request, to sending turn.send with address only for a name among the definition rows mentions.offer returned, to keeping a host bot's definition standing beside the pick, to sending nothing and returning no_such_definition, listing the definitions a bare @ offers, for a name absent from them or present only as a file row, to returning needs_a_task for an empty prompt and bad_request for a name that is not a slug; ui/scripts/sanitise.test.mjs holds address sent by a window on turn.send to being stripped; ui/scripts/addressing.test.mjs holds route to queueing a line with a definition picked while a turn runs; make check-ui runs both)`
`verified-by: by-construction (in the interface a name reaches a turn only through Session::address or Session::work_under; the first's one caller settles the Action::Address that only the /agent branch of dispatch_command returns, and dispatch_command is reached from the input box's key handler and from the queue that handler filled; Session::work_under is called from the event loop before its first turn, with the name main took off the command line or the one the record carries, which only Handle::set_agent writes, from that same argument or the session's own standing definition, and from address_the_row in crates/tui/src/app/bot.rs, which the bots layout calls with the definition name on the row the person chose and which does not call Handle::set_agent; a session in lines and a one-shot run put a name on a Task only from that same argument; and the turn reads the name off the session as it starts, so nothing a turn produced sets one)`

<a id="ADDRESS-4"></a>
### ADDRESS-4: a conversation that has met untrusted content addresses a definition anyway

Delegating from a run whose context has handled untrusted content is refused outright. Addressing
a definition from such a session is not, and neither the name nor the task is narrowed because of
it.

**Why.** The refusal in [delegation.md](delegation.md) is about who composes the thing that steers
the new run. A delegate's task is composed by the run that spawns it, so a run that has met
untrusted bytes composes tasks that are a function of them. An addressed run's task and the name
selecting its definition are both the line a person typed ([ADDRESS-3](#ADDRESS-3)), so nothing an
attacker wrote reaches either. Refusing here anyway would take the words of that clause and leave
its reason behind, and it would make a person's own tools less reachable the longer their session
went on.

`verified-by: bravebot_core::policy::a_context_that_has_met_untrusted_content_addresses_anyway`

## Which definition

<a id="ADDRESS-5"></a>
### ADDRESS-5: a name selects from the set this session resolved, or it selects nothing

The set is the one [delegation.md](delegation.md) fixes before every turn: the three kinds, which
are this program's own, and whatever definitions resolved from a source somebody vouched for, less
any in the project a `deny` rule covers ([PERM-7](permissions.md#PERM-7)). A person addresses
only the part of it whose definitions a person may start, and a planner selects only the part
whose definitions a planner may start ([ADDRESS-14](#ADDRESS-14)). A name is compared against the
part that applies and matches or does not. A name matching nothing in it runs nothing and says so,
and lists only that part. There is no spelling of a name that reaches a file nobody vouched for.

`/agent` with a name and no task runs nothing and says a task is needed, rather than starting a
definition on an empty one.

**Why.** Comparing the name decides nothing an attacker steers, because the name came from a
keystroke. The set it is compared against is the thing an attacker would want to write instead, and
that is already settled: a definition loads from a trusted source or it is dropped, so a name
nobody vouched for never entered the set to be matched.

A one-shot run does not ask whether to trust its directory, so it counts the checkout's definitions
without reading them. A name that only the checkout defines is refused, and the refusal says how
many definitions were not read ([CLI-17](cli.md#CLI-17)).

`verified-by: bravebot_core::policy::a_name_this_session_did_not_resolve_is_refused_with_the_names_it_did`
`verified-by: bravebot_agent::turn::a_name_this_session_did_not_resolve_sends_nothing_and_lists_what_it_did`
`verified-by: bravebot_agent::agents::the_set_an_interface_resolves_is_the_one_a_turn_would`
`verified-by: bravebot_agent::agents::a_definition_a_deny_rule_covers_is_selectable_nowhere_through_a_link_to_it`
`verified-by: bravebot_tui::app::tests::naming::a_name_this_session_did_not_resolve_runs_nothing_and_lists_what_it_did`
`verified-by: bravebot_tui::app::tests::naming::a_name_with_no_task_runs_nothing_and_says_a_task_is_needed`
`verified-by: bravebot_cli::running::a_run_refuses_a_definition_only_an_untrusted_checkout_holds_and_says_it_counted_one`

<a id="ADDRESS-6"></a>
### ADDRESS-6: a resolved name is printed where somebody asked for it, and never offered in the box

The bare word `/agent` says what this session resolved, and so does the refusal a name matching
nothing produces. Those names may be shown, because each came from a file somebody vouched for and
the ones that did not were counted rather than named.

No definition name is ever a row in the completion list, a suggestion under the box, or anything
else drawn while a person is typing.

**Why.** The two are not the same act. A printed answer follows a line somebody submitted, is read,
and no key turns it back into a line. A completion row arrives unasked, is drawn as though this
program had written it, and Enter submits the highlighted one: a name composed to read like an
instruction would then be one keystroke from dispatching itself. Discovery is what a completion
list is for, and the bare word gives it on demand instead.

A skill's name is offered in that list, and the difference is what taking the row writes. A skill
row writes a prompt naming the skill, which the planner is asked about like any other sentence. A
definition's name is only ever the argument of `/agent`, so a row for one would write a command
line that starts a run.

`verified-by: bravebot_tui::app::tests::naming::the_bare_word_says_what_this_session_resolved`
`verified-by: by-construction (the completion list reads the command table and the resolved skills and nothing else, nothing is offered after the word of a command line except that Tab finishes the word session or a level typed after /effort from the fixed words session and the levels, which no definition name is part of, and the resolved set of definitions exists only in the event loop after a line is submitted, so nothing drawn while a person types can hold a definition name)`

## What it may do

<a id="ADDRESS-7"></a>
### ADDRESS-7: a definition narrows what the person already holds, and widens nothing

The run holds the session's own capabilities, intersected with the kind the definition names and
with the tools it names. A definition of a wider kind than the session gets a run with the
session's reach. A definition naming a tool the session is not offered gets a run without it, and
the trail says what was dropped. The run is told what it holds in the words a delegate is told
them, less the sentence about an agent that asked it, because the planner's own guidance around
them is written for a turn that can edit and run.

An MCP server's grant is held on a delegate's terms ([DELEGATE-4](delegation.md#DELEGATE-4),
[DELEGATE-24](delegation.md#DELEGATE-24)): a run under a worker keeps each server this session
reached that its definition selects, which is every one where it names neither its tools nor its
servers, is put the lists of those as the session's own turn is, and is offered their tools beside
the ones its definition leaves it. It holds no other server's grant, is offered none of that
server's tools, and that server's list is not put to the person for it. A run under a `reader` or
a `checker` holds no server's grant. A `checker` and a `worker` hold a language server and a
`reader` does not ([LSP-9](tools/lsp.md#LSP-9)), so a run addressed to either of the first two
keeps the `lsp` tool the session holds.

**Why.** Addressing a definition is a person choosing which of their own capabilities to work
under, so it can only take away. This is the same direction a delegate's capabilities are computed
in and for the same reason: a checked-in file may choose what a run is for and may never choose
what it may reach. A file that could add a capability would be a configuration file handing out
authority, which is the one thing a definition is not.

`verified-by: bravebot_core::policy::an_addressed_turn_holds_only_what_the_session_and_the_kind_both_hold`
`verified-by: bravebot_core::policy::a_definition_wider_than_the_session_gets_the_sessions_reach`
`verified-by: bravebot_core::policy::a_turn_addressed_to_a_checker_or_a_worker_keeps_the_language_server`
`verified-by: bravebot_core::policy::a_delegate_an_addressed_turn_spawns_holds_no_more_than_the_turn`
`verified-by: bravebot_core::policy::an_addressed_turn_is_offered_only_the_tools_its_definition_named`
`verified-by: bravebot_agent::turn::a_tool_an_addressed_definition_left_out_is_refused_when_the_model_calls_it`
`verified-by: bravebot_agent::turn::an_addressed_turn_is_told_what_its_definition_left_it`
`verified-by: bravebot_agent::mcp::an_addressed_reader_is_offered_no_servers_tool_and_asks_about_no_list`
`verified-by: bravebot_agent::mcp::an_addressed_worker_is_put_the_list_and_calls_the_servers_tool`
`verified-by: bravebot_core::policy::an_addressed_worker_keeps_the_sessions_servers_and_a_reader_gives_them_up`
`verified-by: bravebot_core::policy::an_addressed_worker_naming_its_servers_keeps_only_those`
`verified-by: bravebot_core::policy::an_addressed_reader_naming_servers_holds_none_and_the_trail_says_why`
`verified-by: bravebot_agent::mcp::an_addressed_worker_naming_one_server_is_put_its_list_alone`

<a id="ADDRESS-8"></a>
### ADDRESS-8: the tools withheld from every delegate are not withheld here, except what arms a later turn or keeps condition records

Asking a person, asking a person for reach to a path, writing the task list, fetching a URL, asking for a second opinion on quarantined
content and spawning a delegate are offered to an addressed run wherever the session holds them,
subject to [ADDRESS-7](#ADDRESS-7) like anything else. Scheduling a next turn and watching a file
are not offered, and nothing else the run is offered tells it to use them.

**Why.** Each is kept from a delegate for a reason that names the thing this run is not. A question
and a task list need somebody watching, and somebody is. Fetching a URL and vetting content both
end at a prompt, and this run can raise one. Spawning a delegate is refused inside a delegate
because the bound on a tree of them is a product nobody chose and because a person approving a
write three levels down cannot see which task it belongs to; an addressed run is the session's own
turn, at the depth every other turn starts from.

**The two that are withheld are withheld for a reason of this clause's own.** What a next turn or a
watch's fire starts is a turn of the session's planner ([ADDRESS-10](#ADDRESS-10)), holding
everything the session holds. A reader addressed so that nothing is written could otherwise arm a
turn that writes, with nobody typing anything. Carrying the name onto that later turn would keep
the narrowing, and would make a turn the run chose an addressed one, which
[ADDRESS-3](#ADDRESS-3) leaves to a person. In a session started under a definition
([CLI-17](cli.md#CLI-17)) every turn is addressed, so the later turn would keep the narrowing. The
two are still withheld there, because the run would still choose when that turn happens, and a
definition is offered the same tools whether `/agent` or `--agent` selected it.
[MEMORY-10](definition-memory.md#MEMORY-10) addresses two kinds of
turn nobody typed in a bot's conversation, the desktop's own turn and the fire of a watch a person
armed there, and neither is this kind: the run chooses a later look, and chooses neither of those.

**`remember_ctr` is not offered either.** A condition record is kept and recalled by the session's
own planner alone, so a run of a definition gets neither ([CTR-2](ctr-memory.md#CTR-2)). The driver
withholds it, as it does the two above.

**The cost of this clause is that one file reads two ways.** A definition naming `ask_user` under
`tools:` is a definition loaded without it when a planner spawns it, and with it when a person
addresses it. The alternative is withholding a tool from a person who has it, for a reason that
does not apply to them.

`verified-by: bravebot_core::policy::the_tools_no_delegate_is_offered_are_offered_to_an_addressed_turn`
`verified-by: bravebot_agent::turn::an_addressed_turn_runs_under_its_definitions_prompt_model_and_kind`
`verified-by: bravebot_agent::turn::an_addressed_turn_arranges_no_later_look_and_arms_no_watch`
`verified-by: bravebot_agent::turn::an_addressed_self_paced_tick_is_not_told_to_schedule_the_next`
`verified-by: bravebot_agent::ctr_memory::a_definitions_run_is_given_neither_records_nor_the_tool`

## How long it lasts

<a id="ADDRESS-9"></a>
### ADDRESS-9: the exchange is the session's own

What the run read, what it ran and what it answered are in the transcript, in the record of the
session, and in the context the next prompt is answered from. Nothing is absorbed and nothing is
summarised into a report.

**Why.** A report exists so that a planner is told what failed instead of reading the whole log,
and the person watching this run has read it already. Handing them a summary of something they
watched happen would cost them the detail and buy nobody anything: the context this would save is
the context they are already looking at.

Addressing a definition therefore buys reachability and spends context, where delegating to one
buys context and spends reachability. The two are the same set of files reached two ways, and which
one a person wants depends on whether they are watching.

`verified-by: bravebot_agent::turn::the_turn_after_an_addressed_one_holds_the_exchange_and_not_the_definition`

<a id="ADDRESS-10"></a>
### ADDRESS-10: the definition's prompt lasts the turn it was addressed in

The next line is a prompt for the session's own planner unless it addresses a definition again.
There is no mode, nothing about the input box changes, and nothing has to be left.

A person can also select a definition before the session starts, with `--agent`
([CLI-17](cli.md#CLI-17)). Every turn that session sends is addressed to the definition, including
`/loop` ticks and `/goal` rounds. A `/agent` line naming another definition addresses that one for
one turn, and the next line goes to the session's definition again. The input box does not change,
and `/status` names the definition, because the note shown at the start scrolls away.

A desktop session's pick ([ADDRESS-3](#ADDRESS-3)) does the same. Every turn is addressed to the
picked definition, including `/loop` ticks and `/goal` rounds, a definition addressed for one turn does
not replace it, and the pick cannot be changed after the first turn.

**Why.** A mode would have to answer what happens to the conversation so far, what the box looks
like while it is on, what key leaves it, and what a queued line means when the mode changes under
it. What a person wants from a file they checked in is that it does the piece of work they named,
and the line they typed is where they named it. Addressing it twice costs one word.

`--agent` and a desktop session's pick do not raise those questions. The choice is made once, before there is a conversation,
a queued line or a key to leave by, and a person who wants the planner back starts a new session.
Ticks and rounds are addressed too, because addressing only narrows what a turn can do
([ADDRESS-7](#ADDRESS-7)). An unaddressed tick would have more tools than the turns the person
typed.

`verified-by: bravebot_tui::app::tests::naming::an_addressed_line_runs_the_named_definition_on_its_task_for_one_turn`
`verified-by: bravebot_tui::app::tests::remainder::a_session_started_under_a_definition_addresses_every_turn_a_loop_tick_included`
`verified-by: bravebot_tui::app::tests::remainder::a_definition_named_on_the_line_lasts_one_turn_under_the_one_the_session_works_under`
`verified-by: bravebot_tui::status::the_report_names_the_definition_every_turn_is_addressed_to`
`verified-by: bravebot_ui_bridge::addressing::a_picked_definition_runs_every_turn_and_is_recorded`
`verified-by: bravebot_ui_bridge::addressing::a_loops_tick_settles_a_fresh_chat_on_the_picked_definition`
`verified-by: bravebot_agent::turn::the_turn_after_an_addressed_one_holds_the_exchange_and_not_the_definition`

<a id="ADDRESS-11"></a>
### ADDRESS-11: a definition naming a model this machine cannot use does not run, and says which asked for what

Where the definition names a model that needs a sign-in this machine has not made, nothing runs and
the person is told which definition asked for which model. The session's own model is not
substituted. Where the endpoint answers with a model other than the one asked for, that is said
too, naming the definition and the model it named, and a reply from the model the definition named
is not reported as the session's model substituted. A definition naming a model written
`<id>/<name>` for a service bravebot recognises, where no `provider` block has that id
([BACKEND-3](backends.md#BACKEND-3)), does not run either, and the person is told which block is
missing; the terminal's `/agent` line refuses in the same words. A delegate the run spawns whose own
definition names no model inherits the addressed definition's, not the session's. Where `--model`
named a model for a one-shot run ([CLI-17](cli.md#CLI-17)), that model is asked for in place of the
definition's, and the run says which model the definition asked for and was not given.

**Why.** A definition naming a cheap model is often a cost boundary, and running it on the
session's model would spend past that boundary without anybody choosing to. The person is at the
keyboard, so a refusal costs them a sign-in and a second line, which is the outcome they would have
chosen. The substitution is said because the endpoint substitutes rather than refuses a name it
will not serve, so without it a definition could ask for one model and be answered by another every
time. The command line outranks the definition for the reason in [CLI-9](cli.md#CLI-9): `--model`
names the model for this one invocation. The run says so, so that whoever reads it knows the
definition did not get the model it asked for.

`verified-by: bravebot_agent::turn::an_addressed_definition_whose_model_needs_a_sign_in_sends_nothing_and_says_so`
`verified-by: bravebot_tui::app::tests::naming::a_definition_whose_model_needs_a_sign_in_runs_nothing_and_says_so`
`verified-by: bravebot_agent::turn::an_addressed_definition_naming_a_service_with_no_block_sends_nothing_and_names_it`
`verified-by: bravebot_tui::app::tests::naming::a_definition_whose_model_names_a_service_with_no_block_runs_nothing_and_says_so`
`verified-by: bravebot_agent::turn::an_addressed_definition_answered_by_another_model_says_so`
`verified-by: bravebot_agent::turn::a_delegate_an_addressed_turn_spawns_inherits_the_definitions_model`
`verified-by: bravebot_tui::app::tests::naming::addressing_a_definition_that_names_a_model_carries_that_model`
`verified-by: bravebot_tui::app::tests::naming::an_addressed_turn_is_held_against_the_model_its_definition_named`
`verified-by: bravebot_agent::turn::a_model_the_command_line_named_outranks_the_definitions_and_the_turn_says_so`

<a id="ADDRESS-12"></a>
### ADDRESS-12: the driver says which definition answered

A reply produced by an addressed run is drawn under the definition's name, and the name is the one
the driver resolved rather than anything the reply says about itself.

The driver records the name beside the prompt it addressed. The session record's row for that
prompt carries `address`, holding the definition, whether it is the one the session stands under
(`standing`), as [MEMORY-10](definition-memory.md#MEMORY-10) makes a bot's conversation stand
under its own, and when the line was sent in seconds since the Unix epoch (`at`). `turn.done`
carries the definition and `standing` for the turn that ended, and the rows of a reopened or
recounted session carry all three on the prompt's row. A record written before `at` was kept has
none, and no list built from the times includes its turns. The terminal draws the reply's label
from the field and from nothing the reply holds. A record written before the field existed has none
and is drawn as it always was. The terminal sets the label on a resumed session from the field, so
a resumed reply is drawn under the name it was given.

[MEMORY-10](definition-memory.md#MEMORY-10) draws a desktop bot's reply
under the name the bot is shown under instead. That name comes from the row the person opened, as
the definition's name does, so no reply chooses it there either.

The desktop labels a reply with the definition from `address` on `turn.done`, and from the prompt's
row when a session is reopened, rewound or forked. It labels replies from a definition addressed for
one turn. In a chat that is no bot's it also labels replies from the definition the session stands
under, `/loop` ticks and `/goal` rounds included. In a bot's chat a reply from the standing
definition has no such label. A reopened watch's row carries no `address`, so its reply is not
labelled then, though it was when it arrived.

**Why.** A reply is model output. An interface reading one to decide which definition produced it
would be taking that decision from model output, which is the thing this repository refuses
everywhere else. Which definition was addressed is a fact the driver already holds, because it is
the one that matched the name.

**Why the record and not the front end.** A front end that remembers which turns it addressed has
to keep that beside the record and keep the two in step through a reopen, a fork and a rewind. The
record is where the prompt is, and it already travels with them.

`verified-by: bravebot_tui::render::tests::a_reply_from_an_addressed_turn_is_drawn_under_the_name_the_driver_matched`
`verified-by: bravebot_agent::turn::the_record_keeps_which_definition_each_prompt_was_addressed_to`
`verified-by: bravebot_agent::turn::a_record_without_an_address_still_loads_and_one_with_it_round_trips`
`verified-by: bravebot_ui_bridge::addressing::a_turn_and_a_reopened_session_say_which_definition_was_addressed_and_whether_it_stands`
`verified-by: bravebot_tui::state::tests::a_resumed_reply_is_drawn_under_the_definition_its_prompt_was_addressed_to`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/addressing.test.mjs holds the window to labelling a live and a reopened reply whose address is standing in a chat that is no bot's, and to no such label in a bot's chat; make check-ui runs it)`

<a id="ADDRESS-13"></a>
### ADDRESS-13: the `agent` setting names the definition a session starts under, from the person's own file only

An `agent` key whose value is a definition name addresses every turn of a session, a session in
lines or a one-shot run that was given no `--agent`, as the flag would
([CLI-17](cli.md#CLI-17)). It is read from `~/.bravebot/settings.json` and from the file `--settings`
names, and from no other layer: a project or local file that names it is dropped, `doctor` names the
file, and the desktop settings list it as ignored. A value that is blank or not a string names
nothing.

The order is the flag, then the name a resumed session's record carries, then the setting. The flag
outranks the setting, and a record's name does too, because a session resumed under the definition
it began with must not change definition when a setting is edited. The setting is not applied to a
`--mode manifest` run, which no definition addresses and which the flag is refused with. It is
matched against the set a turn starting now would resolve ([ADDRESS-5](#ADDRESS-5)) before any turn
is sent, by the same match as the flag's name.

A setting is a default and a flag is an instruction, so they differ where the name matches nothing.
A name the set does not hold is said, in the transcript of a session or on stderr of a run, and the
session or run goes on as the planner's without recording a name. A definition that exists and
whose model is refused or needs a sign-in ends the session or run as the flag's does
([ADDRESS-11](#ADDRESS-11)), since going on would substitute the planner's model for the one the
definition asked for. A name that is matched is written into the session's record as the flag's is,
so a resume follows the session. The startup note, the session in lines' opening line, a one-shot
run's stderr and `/status` say that the setting chose the definition. The result object names it in
`agent`. A session in lines resumed from a record that names a definition does not take the
setting's.

The desktop applies the setting to a session whose record names no definition and for which a person
picked none ([ADDRESS-3](#ADDRESS-3)). It is matched when
the session's first turn there is sent, as a recorded name is ([ADDRESS-3](#ADDRESS-3)), and the
turns after it use that match, `/loop` ticks and `/goal` rounds included. The window is told once,
in the transcript, that the setting chose the definition or that the name matches nothing. Where the
definition's model is refused or needs a sign-in, the turn is refused, nothing is sent, and a turn
sent after the definition is fixed is matched again. The setting is not applied in a bot's
conversation ([MEMORY-10](definition-memory.md#MEMORY-10)). A desktop session's Session
Status names the settled definition, says that every turn runs under it, and says that the setting
chose it where it did. Where the definition names a model, the status gives that model in place of
the session's. It does not do so for a bot's definition, whose model the bridge does not hold.

**Why.** [ADDRESS-3](#ADDRESS-3) allows only what a person typed, and a person's own settings file
is the person's own writing: it is read before any turn exists, from under the state directory, and
no turn's output sets it, so it stands in for the keystroke as the flag does. A person who always
wants a session under one definition would otherwise type the flag at every start. A checkout's file
is not the person's. It would choose the prompt and the narrowing of every turn from a file nobody
vouched for, which is what the flag's restriction to definitions a person vouched for exists to
prevent, so it is dropped as `model` is. A setting that failed a session whenever its definition was
renamed would lock the person out of every session, including the ones that wanted no definition,
so a name that matches nothing is said and survived. A refused model is not survivable for the
reason in [ADDRESS-11](#ADDRESS-11).

`verified-by: bravebot_config::settings::a_project_layer_cannot_name_the_agent`
`verified-by: bravebot_config::settings::an_agent_that_is_blank_or_not_a_string_names_nothing`
`verified-by: bravebot_cli::running::a_run_with_no_agent_flag_works_under_the_agent_setting`
`verified-by: bravebot_cli::running::the_agent_flag_outranks_the_agent_setting`
`verified-by: bravebot_cli::running::a_recorded_definition_outranks_the_agent_setting_on_a_continued_run`
`verified-by: bravebot_cli::running::a_checkouts_agent_setting_does_not_address_a_run`
`verified-by: bravebot_cli::running::an_agent_setting_naming_nothing_is_said_and_the_run_goes_on`
`verified-by: bravebot_cli::running::doctor_says_a_checkouts_agent_is_not_obeyed`
`verified-by: bravebot_cli::running::a_manifest_run_is_not_addressed_to_the_agent_setting`
`verified-by: bravebot_cli::running::a_session_in_lines_works_under_the_agent_setting`
`verified-by: bravebot_cli::running::the_agent_flag_outranks_the_agent_setting_in_a_session_in_lines`
`verified-by: bravebot_cli::running::an_agent_setting_naming_nothing_is_said_and_a_session_in_lines_goes_on`
`verified-by: bravebot_tui::app::tests::naming::a_session_with_no_other_name_works_under_the_agent_setting`
`verified-by: bravebot_tui::app::tests::naming::the_agent_setting_does_not_replace_a_typed_or_recorded_name`
`verified-by: bravebot_tui::app::tests::naming::an_agent_setting_naming_nothing_is_said_and_the_session_opens`
`verified-by: bravebot_agent::standing_definition::the_agent_setting_is_survivable_where_a_typed_name_is_not`
`verified-by: bravebot_cli::running::an_agent_setting_whose_definitions_model_is_refused_ends_the_run`
`verified-by: bravebot_ui_bridge::addressing::a_fresh_chat_works_under_the_agent_setting`
`verified-by: bravebot_ui_bridge::addressing::a_loops_tick_settles_a_fresh_chat_on_the_agent_setting`
`verified-by: bravebot_ui_bridge::addressing::a_project_files_agent_does_not_address_a_chat`
`verified-by: bravebot_ui_bridge::addressing::a_recorded_definition_outranks_the_agent_setting`
`verified-by: bravebot_ui_bridge::addressing::an_agent_setting_naming_nothing_is_said_and_the_chat_goes_on`
`verified-by: bravebot_ui_bridge::addressing::an_agent_setting_whose_definitions_model_cannot_be_used_refuses_the_turn`
`verified-by: bravebot_ui_bridge::addressing::status_says_where_the_definition_was_named_and_gives_its_model`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/reports.test.mjs holds Session Status to an Agent row that says every turn runs under the agent and names the agent setting only where definitionSource is setting; make check-ui runs it)`

<a id="ADDRESS-14"></a>
### ADDRESS-14: a definition may restrict who starts it to a person or to a planner

A definition file may carry a `mode:` line. `primary` means only a person starts it, `subagent`
means only a planner starts it, and `all`, or no line, means both. Any other word means the file is
not loaded, and the author is told which file and which words are allowed, because a misspelt word
that withheld nothing would do the opposite of what the line is for. The three built-in kinds
are started by both.

A person starting a definition means `/agent`, `--agent`, the `agent` setting, a resumed session's
record, an `@` mention and the desktop's picker. A planner starting it means `spawn_agent`, the
team board, a `spawns:` catalog and the kinds a delegate is offered. Each list offers only the
definitions its starter may start, and each refusal lists the same names. The restriction is
enforced where a name is resolved, not only where a list is drawn: a name that is not startable by
the starter matches nothing, so an explicit name, a resumed session's record and the `agent`
setting are refused before any turn is sent.

Where a later source defines a name an earlier one defined, the uses it allows are met with the
earlier ones: a later file can take a use away and cannot restore one. A replacement that loses a
use is reported by the same notice as one that narrows its kind.

**Why.** A helper written for a planner to call is noise in the list a person reads, and a
definition meant for a person is a prompt a planner should not run under. A restriction a project
could undo would let a checkout hand a person's own definition to a use its author withheld, so the
uses meet as the kind does.

`verified-by: bravebot_core::delegate::a_later_definition_cannot_restore_a_use_an_earlier_one_took_away`
`verified-by: bravebot_core::delegate::the_sets_a_planner_and_a_person_choose_from_hold_only_the_entries_allowing_the_use`
`verified-by: bravebot_core::policy::a_definition_is_addressed_and_started_only_by_the_uses_it_allows`
`verified-by: bravebot_agent::agents::a_mode_line_names_who_may_start_the_definition`
`verified-by: bravebot_agent::agents::a_mode_word_that_is_no_use_loads_nothing_and_says_so`
`verified-by: bravebot_agent::agents::a_project_cannot_restore_a_use_a_persons_own_definition_withheld`
`verified-by: bravebot_core::policy::a_board_task_cannot_name_a_definition_kept_for_a_person`
`verified-by: bravebot_agent::turn::a_notice_for_a_planner_only_name_lists_no_planner_only_name`
`verified-by: bravebot_tui::app::tests::naming::a_definition_kept_for_a_planner_is_not_listed_or_addressed_by_agent`
`verified-by: bravebot_tui::app::tests::naming::the_at_list_leaves_out_a_definition_kept_for_a_planner`
`verified-by: bravebot_ui_bridge::addressing::the_at_list_leaves_out_a_definition_kept_for_a_planner`
`verified-by: bravebot_cli::running::a_run_refuses_a_definition_kept_for_a_planner_and_lists_only_the_names_a_person_may_use`

<a id="ADDRESS-15"></a>
### ADDRESS-15: `/agent <name> details` shows what each run of a definition is offered, and starts nothing

`/agent <name> details` answers in the transcript with the definition's name, kind and origin, then
the tools a turn the person addresses to it is offered and the tools a delegate a planner starts
under its name is offered, side by side. For each tool present in one list and absent from the other
it says why, except that a tool only the delegate is offered, such as `need_input`
([DELEGATE-72](delegation.md#DELEGATE-72)), is named with no further reason. For each run it says
where the run would write: nowhere, the working directory, or a checkout of its own where the
definition asks for one. Where the definition has a `writes:` line, the delegated run's line says it
writes only the files that line covers, and, where the delegate holds `run` or the definition carries
a `validate:` command, that the limit does not cover what programs write
([DELEGATE-28](delegation.md#DELEGATE-28)). A definition no planner may start
([ADDRESS-14](#ADDRESS-14)) shows the direct run only and says so. A definition with an `answer:`
shape is asked once with no tools and no servers ([DELEGATE-66](delegation.md#DELEGATE-66)), so its
delegated run lists no tools, writes nowhere, and the difference lines give the shape as the reason.

Both lists come from the functions a turn builds its own list with, run under the session's own
restrictions. A delegate is sent its parent's list
([DELEGATE-35](delegation.md#DELEGATE-35)), so the delegated list is the list the session's planner
sends, after the built-ins it holds back for `load_tool`, less each tool the delegate is refused at
dispatch. A built-in the session holds back and has not loaded is in the direct list only, and its
difference line says that the delegate cannot load it. The tools of an MCP server are added as a
turn adds them, for each server whose list the session has already settled, less each tool a
capability class the run is held to does not cover
([SERVERS-34](mcp-servers.md#SERVERS-34)); a server held by a run
whose list nobody has been asked about is named as unsettled, and its tools are not listed. A
delegate appends no server tool to the list it is sent. Where `deferMcpToolsAbove` is set and that
list lacks one of its own servers' tools, it loads the tool for itself
([SERVERS-16](mcp-servers.md#SERVERS-16)), so the delegated list holds it. Each tool of a server
declared to ask about every call is in the direct
list only, and its line says that. Each list holds `load_tool`
where its run can load something with it, and where only the direct list holds `load_tool`, its
line says that the delegate has nothing it can load with it. An answer shape declared on the command line counts as the
definition's own ([DELEGATE-65](delegation.md#DELEGATE-65)). A name the standing definition's
`spawns:` line leaves out has no delegated run ([DELEGATE-30](delegation.md#DELEGATE-30)).

The delegated run shown is one the session's planner starts with `spawn_agent` and no `answer`,
`isolation` or `mcp_servers` argument, before that turn loads a tool. A call that passes one of those
arguments, a delegate started after the turn loaded a tool, a task of a team board
([DELEGATE-42](delegation.md#DELEGATE-42)) and a delegate started by another delegate can be given a
different list or write somewhere else, and none of them is shown.

The line is read-only: no turn is sent, no
tool or server is reached, no checkout is made and nothing is granted. It is not a dispatch, so
[ADDRESS-6](#ADDRESS-6) and [ADDRESS-8](#ADDRESS-8) are unchanged, and a later `/agent <name> <task>`
resolves the definition again. A name outside the set this session resolved, which includes every
definition in a directory nobody vouched for, matches nothing and says so as an address does
([ADDRESS-5](#ADDRESS-5)), so such a directory contributes no names.

`verified-by: bravebot_agent::turn::agent_details::the_preview_lists_what_a_real_addressed_run_and_a_real_delegate_were_offered`
`verified-by: bravebot_agent::turn::agent_details::the_preview_lists_what_a_delegate_is_sent_when_the_planner_holds_tools_back`
`verified-by: bravebot_agent::turn::agent_details::a_worker_naming_ask_user_with_a_checkout_is_asked_about_only_when_addressed`
`verified-by: bravebot_agent::turn::agent_details::an_untrusted_agents_directory_contributes_no_names_to_the_preview`
`verified-by: bravebot_tui::app::tests::details_line::only_a_name_followed_by_the_word_details_is_a_request`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_is_answered_in_the_transcript_and_starts_no_turn`
`verified-by: bravebot_tui::app::tests::details_line::details_of_a_name_that_matches_nothing_say_so_and_list_the_names`
`verified-by: bravebot_tui::app::tests::details_line::a_line_that_is_not_a_details_request_falls_through_to_the_address`
`verified-by: bravebot_agent::turn::agent_details::the_preview_carries_the_settings_a_session_turn_begins_with`
`verified-by: bravebot_agent::turn::agent_details::the_preview_lists_no_condition_record_tool_for_either_run`
`verified-by: bravebot_agent::turn::agent_details::a_definition_for_a_person_has_no_delegated_run_and_one_for_a_planner_has_no_details`
`verified-by: bravebot_agent::turn::agent_details::a_definition_with_an_answer_shape_is_previewed_as_given_no_tools`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_says_where_each_run_writes`
`verified-by: bravebot_agent::mcp::the_preview_of_a_worker_lists_a_settled_servers_tools_and_names_an_unsettled_server`
`verified-by: bravebot_agent::mcp::the_preview_lists_a_settled_servers_tools_past_the_deferral_threshold`
`verified-by: bravebot_agent::mcp::the_preview_leaves_out_the_tools_of_a_plugin_a_turn_would_stop`
`verified-by: bravebot_agent::mcp::the_preview_of_a_reader_lists_no_server_tools_and_names_no_unsettled_server`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_follows_the_sessions_links_plan_mode_and_quarantine`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_says_a_delegate_writes_only_what_its_writes_lines_cover`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_names_programs_only_where_one_can_run_for_the_delegate`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_says_why_a_delegate_is_not_offered_a_server_that_asks_every_call`
`verified-by: bravebot_tui::app::tests::details_line::a_definition_no_planner_starts_says_so_and_shows_no_delegated_run`
`verified-by: bravebot_tui::app::tests::details_line::a_definition_kept_for_a_planner_has_no_details_for_a_person`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_says_why_a_tool_is_not_offered_to_a_delegate`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_says_a_delegate_cannot_load_what_the_session_holds_back`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_names_a_tool_only_the_delegate_is_offered`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_says_a_delegate_has_nothing_to_load_with_the_loader`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_lists_a_tool_the_session_has_loaded_for_the_delegate`
`verified-by: bravebot_agent::turn::agent_details::the_preview_lists_a_loaded_tool_for_the_delegate_that_is_sent_it`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_says_a_definition_with_an_answer_shape_is_given_no_tools`
`verified-by: bravebot_agent::turn::agent_details::a_name_the_standing_definition_may_not_spawn_is_previewed_with_no_delegated_run`
`verified-by: bravebot_agent::turn::agent_details::a_shape_declared_on_the_command_line_previews_a_delegate_with_no_tools`
`verified-by: bravebot_agent::mcp::the_preview_lists_a_server_tool_a_delegate_loads_because_its_list_lacks_it`
`verified-by: bravebot_agent::mcp::the_preview_lists_no_server_tool_outside_the_definitions_class`
`verified-by: bravebot_tui::app::tests::details_line::the_details_line_holds_a_definition_to_the_class_the_session_declares`
`verified-by: bravebot_agent::mcp::the_preview_leaves_a_delegate_the_tools_of_no_server_that_asks_every_call`

<a id="ADDRESS-16"></a>
### ADDRESS-16: the command line may give definitions for one invocation, and they widen none written in a file

`--agents <json-or-path>` gives definitions that exist for the one invocation and are written
nowhere. Its value is a JSON object of name to definition, or the path of a file holding one. A value
whose first character after any space is `{` or `[` is the object itself. An entry takes the keys a
definition file takes, with its body as `prompt`, except `name`: the entry's name in the object is
the definition's name. A `name` key, and an entry name that is empty, has a space at either end or
holds a control character, refuse the value. `tools`, `skills`, `writes`, `spawns` and
`mcpServers` may be a JSON array of names, `rounds` and `budget` a number, and a key no definition
reads is reported and not read, as a file's is.

The entries are read as the person's own words, so they resolve where nothing in the working
directory is vouched for, and in a `--safe` session, which reads no definition file. They are
selectable wherever a definition is, by a person and by a planner, and its `mode:` says which.

An entry has the last word on a name over the person's own files and the project's, and is held to
them as a later definition of a name is held to an earlier one: it may narrow the kind, the tools and
the rest of what they named, and widens none of it, and the person is told where it asked for more. A
plugin's definition of the name is not taken. A turn addressed to an entry, or a delegate started
under one, holds no more than the session does ([ADDRESS-7](#ADDRESS-7)).

`memory` and `isolation` are refused, since each names a path on disk. An `answer` shape is refused,
as one in a project's file is, since a definition file declares one only in `~/.bravebot/agents`
([DELEGATE-65](delegation.md#DELEGATE-65)). A `validate` line is dropped and said, as a project's is
([DELEGATE-74](delegation.md#DELEGATE-74)). The value is read and checked
once, before any turn, by the loader a file goes through, and one bad entry ends the run with the
sentence a file gets for the same fault. A value of a JSON type a key does not take is such a fault,
since dropping it would drop a limit. So is an array element that would not be read as one name, such
as a `writes` pattern holding a space or a comma, since splitting it would cover files the entry did
not name. The exception is `mcpServers` written as an object, or as an
array holding one: it declares a server inline, which selects no server and is reported
([DELEGATE-24](delegation.md#DELEGATE-24)).

A file the value named is the person's own file, as the one `--settings` names is. No edit or
redirected output in the session changes it unasked, and where the platform cannot hold one file
back from a command, a file inside a directory a command may write is refused.

**Why.** The object is typed, or passed by the script a person ran, so it is the same keystroke that
selects a definition ([ADDRESS-3](#ADDRESS-3)), and it needs no vouching for a checkout. A script or
a CI job wants a definition for one run without writing a file into the checkout or the home
directory, and a file left behind by it would be a definition nobody chose to keep. A planner may
start an entry, as it may start a definition from the person's own file, and the entry is no wider
than the session either way. A bad entry that was skipped would leave a job running without a
definition its author believes it has.

`verified-by: bravebot_cli::running::a_run_addresses_a_definition_given_on_the_command_line`
`verified-by: bravebot_cli::running::a_run_given_a_bad_entry_exits_before_the_first_turn`
`verified-by: bravebot_agent::agents::an_entry_of_agents_is_a_definition_in_a_checkout_nobody_vouched_for`
`verified-by: bravebot_agent::agents::an_entry_of_agents_widens_no_file_of_the_same_name`
`verified-by: bravebot_agent::plugin_sources::a_plugin_definition_does_not_narrow_an_entry_of_agents`
`verified-by: bravebot_cli::running::an_agents_file_in_the_working_directory_is_refused`
`verified-by: bravebot_agent::agents::a_bad_entry_of_agents_is_refused`
`verified-by: bravebot_agent::agents::an_entry_declaring_a_server_inline_selects_none_and_says_so`
`verified-by: bravebot_agent::agents::an_entry_declaring_a_validation_loads_without_it_and_says_so`
`verified-by: bravebot_agent::tools::tests::named_settings::the_file_agents_named_is_held_beside_the_named_settings_file`
`verified-by: bravebot_cli::given_agents::a_file_a_stage_could_rewrite_is_refused`
`verified-by: bravebot_cli::running::a_run_does_not_let_the_model_write_the_file_agents_named`

## Known costs

- **The name is typed in full, every time.** No completion and no history of names, so a person
  addressing a definition with a long name types it or recalls the whole line. That is the price of
  [ADDRESS-6](#ADDRESS-6), and it falls on the person who wrote the file and knows what it is
  called, which is the right place for it to fall.

- **One definition file means two slightly different things.** Which tools it ends up with depends
  on whether a planner spawned it or a person addressed it, because five of them are withheld from
  one and not the other. A person reading a definition cannot tell what it will hold without
  knowing how it is reached.

- **A long addressed run fills the context it was asked to do the work in.** Everything it reads
  lands in the session, so addressing a definition for a job that reads a large tree costs what
  doing the job in the session costs. A person who wanted the reading kept out of their context
  wanted a delegate, and the two are reached differently on purpose.

- **An addressed run cannot ask to be asked again, or be told when a file changes.** A person who
  wants a definition to look again addresses it again. That is the price of
  [ADDRESS-8](#ADDRESS-8)'s exception, and a person who wanted the session to keep looking can ask
  the session rather than the definition.

- **A resumed session is under the definition as it is now, not as it was.** The record keeps the
  name and nothing else, so an edit to the definition between the two sessions applies to the turns
  already in the transcript only as far as the next turn reads it. A definition that was deleted
  leaves a session that goes on as the planner's, with the loss said once.

- **A self-paced `/loop` in such a session stops after one tick.** The tick is addressed, so it
  cannot schedule the next one ([ADDRESS-8](#ADDRESS-8)). A `/loop` with an interval is scheduled
  by the session and keeps running.

- **An exported transcript does not name the definition.** It shows the reply as the session's own.
  What the reply says is kept whole; only the heading is missing.

- **A definition's body is trusted exactly as far as a configuration file somebody pasted is.**
  That cost is already recorded for a definition a planner spawns, and addressing one does not add
  to it: the body still decides only what the run is told it is for, and never what it may reach.
  What changes is that the run holding it can ask the person questions, so a body can shape how a
  question is phrased to somebody who is about to answer it.
