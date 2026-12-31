---
id: MEMORY
title: A definition's memory and its checkout
status: proposed
governs:
  - crates/agent/src/agents.rs
  - crates/agent/src/preamble.rs
  - crates/agent/src/delegate.rs
  - crates/agent/src/turn.rs
  - crates/agent/src/turn/hooked.rs
  - crates/agent/src/turn/result.rs
  - crates/agent/src/turn/delegate_end.rs
  - crates/agent/src/turn/setup.rs
  - crates/agent/src/turn/round_steps.rs
  - crates/agent/src/turn/prompts.rs
  - crates/agent/src/turn/task.rs
  - crates/agent/src/turn/sentences.rs
  - crates/agent/src/memory.rs
  - crates/agent/src/memory/records.rs
  - crates/agent/src/workspace.rs
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
  - crates/agent/src/rewind.rs
  - crates/agent/src/manifest.rs
  - crates/core/src/delegate.rs
  - crates/core/src/policy.rs
  - crates/ui-bridge/src/bridge.rs
  - crates/ui-bridge/src/standing.rs
  - crates/ui-bridge/src/bots.rs
  - ui/src/shared/bots.ts
  - ui/src/main/bots.ts
  - ui/src/main/memory.ts
  - ui/src/shared/bot-history.ts
  - ui/src/shared/summons.ts
  - ui/src/main/summons.ts
  - ui/scripts/summons.test.mjs
  - ui/scripts/bot-directory.test.mjs
  - ui/scripts/bot-model.test.mjs
  - ui/scripts/bot-servers.test.mjs
  - ui/scripts/memory-note.test.mjs
documented-by:
  - docs/website/docs/customize/agents.md
---

## Scope

What a definition keeps from one conversation to the next, where it is kept, and which checkout a
definition works in. Then what the desktop front end's bots become once a definition can keep
both: a definition file, and a row the desktop keeps for itself.

What a definition is, where one is read from and what it is trusted for is
[delegation.md](delegation.md). Running one yourself is
[addressing-a-definition.md](addressing-a-definition.md). What a write does to the record of which
paths are trusted is [trust-map.md](trust-map.md). Where a clause here changes one of those, that
file says so at the place it changes.

The memory and the checkout are built, [MEMORY-2](#MEMORY-2) to [MEMORY-7](#MEMORY-7), and so are
writing a bot's definition, [MEMORY-8](#MEMORY-8), rewriting it on an edit,
[MEMORY-9](#MEMORY-9), addressing it in a bot's turns, [MEMORY-10](#MEMORY-10), for a bot that has
one, and [MEMORY-11](#MEMORY-11), which migrates an existing bot and asks it to carry its old notes
over. Summoning a bot for one turn, [MEMORY-14](#MEMORY-14), is built.
[MEMORY-1](#MEMORY-1), the split between the file and the desktop's store, is what those build. The
desktop composes no briefing and keeps no quiet-turn counter. A bot made before definitions is
migrated before its turn, and the row has no `remembered` or `quiet` field. Not built are the
sentences in
[MEMORY-4](#MEMORY-4) about the desktop's panel, which are a design, written to be agreed before
that work starts.

## What exists today

A definition is read for its name, description, kind, tools, model, skills, rounds, memory and
isolation, and every other key is ignored. One whose `memory:` is `project` or `local` keeps a memory in the
working directory ([MEMORY-2](#MEMORY-2)), and every other definition keeps nothing between runs: a
delegate begins with the task it was given, and a run a person addresses begins with the session's
conversation. It works in whichever directory the session is in, except that a delegate of one
whose `isolation:` asks for a checkout works in a checkout of it
([CHECKOUT-2](checkouts.md#CHECKOUT-2)).

The desktop front end's bots are a format of their own. A bot is a row in the desktop's store: a
name, a purpose, a model, a home folder the desktop makes for it under its own data directory, the
name of the definition written for it ([MEMORY-8](#MEMORY-8)), and a history of conversations, each
with the folder it ran in. Opening a bot opens its newest conversation in the home folder, and a
person sends it into a project by summoning it for one turn in that project's chat
([MEMORY-14](#MEMORY-14)). The conversations recorded for it in project folders are listed on its
earlier-conversations page ([MEMORY-7](#MEMORY-7)). A bot that has a definition has every turn addressed to it
([MEMORY-10](#MEMORY-10)): the purpose reaches the run as the definition's body, and its memory is
`.bravebot/memory/<definition>.md` in the folder the conversation runs in, which the run is told
about and reads with its ordinary tools. A bot made before definitions existed is given one before its turn is sent
([MEMORY-11](#MEMORY-11)). The desktop composes no briefing for that turn, and the row has no
`remembered` or `quiet` field. The old notes stay in `.bravebot-ui/bots/<slug>.md` in the folder
the conversation ran in. The carry-over turn names that file, and the bot reads and writes the
definition's memory with its ordinary tools. The desktop keeps up to thirty earlier versions of each in
its own data directory, and a person can edit the memory and restore an earlier version from a panel.
A memory file the desktop seeded for a bot made before definitions existed, and that still holds the
opening note as earlier versions wrapped it, has the note joined onto one line the first time it is
read while the bot has no conversation running, and the version it replaces stays in the history.

## The comparison

Claude Code reads a `memory:` key on a subagent definition with three values: `user`, kept under
`~/.claude/agent-memory/<name>/`, `project`, under `.claude/agent-memory/<name>/`, and `local`,
under `.claude/agent-memory-local/<name>/`. The first 200 lines or 25 KB of the `MEMORY.md` in that
directory go into the subagent's system prompt, and setting the key turns on its read, write and
edit tools. `isolation: worktree` runs a subagent in a temporary git worktree branched from the
default branch, removed afterwards if nothing in it changed. No key names a fixed checkout: a
subagent starts in the conversation's working directory.

Three of those cannot be taken as they are. A key that turns on a write tool is a checked-in file
choosing what a run may reach, which [DELEGATE-19](delegation.md#DELEGATE-19) refuses for `tools:`
and [MEMORY-6](#MEMORY-6) refuses here. A memory in the system prompt would put words a run wrote
where a delegate's prompt keeps its definition's, and no word a planner wrote goes there
([DELEGATE-5](delegation.md#DELEGATE-5)), so [MEMORY-4](#MEMORY-4) names the file and the run reads
it. A memory under the home directory is outside the map ([TRUST-11](trust-map.md#TRUST-11)): a
turn writes there only once a person opens that directory ([TRUST-10](trust-map.md#TRUST-10)), and
a write there could not leave the file untrusted. The rest is taken: the key's name, its `project`
and `local` values, and one memory per definition name.

## Which half is a file

<a id="MEMORY-1"></a>
### MEMORY-1: the definition file holds what a bot is for, and the desktop's store holds what happened to it

| Kept in | What | Why there |
|---|---|---|
| the definition file | its name, description, kind, tools, model, skills, rounds, `memory:` and `isolation:`, and the purpose as its body | each says what the bot is for or narrows what it may reach, and each means the same on every machine |
| the desktop's store | the name it is shown under, its home folder, its avatar, its session and every conversation with the folder it ran in, how much compaction has taken from that session, and when it was archived, made and last changed | each is a fact about one machine or a record of what happened |

The memory itself is in neither. It is a file in each folder the bot works in ([MEMORY-2](#MEMORY-2)).

**Why no folder is in the file.** A path is a fact about one machine, and
[MEMORY-7](#MEMORY-7) gives the rest of the reasons.

**Why the history is not in the file.** A session id and a list of conversations are records of
what happened, which the desktop already refuses to take from anything a window typed. A checked-in
file carrying them would change on every turn, and anyone who can commit to the checkout could
write one.

**Why the name it is shown under is not the definition's name.** The definition's name is fixed
when the bot is made ([MEMORY-3](#MEMORY-3)), since its memory is named after it. What a person
calls the bot is free text they may change, like its avatar.

[MEMORY-8](#MEMORY-8) to [MEMORY-11](#MEMORY-11) build this split.

`verified-by: bravebot_agent::agents::making_a_bot_writes_a_worker_keeping_a_project_memory`
`verified-by: bravebot_agent::agents::nothing_typed_into_the_form_becomes_a_key`
`verified-by: bravebot_agent::bots::a_row_with_a_repairable_field_is_listed_repaired`
`verified-by: by-construction (the desktop's store is ui/src/shared/bots.ts, written only by the main process, and the definition file is written only by the agent crate; ui/scripts/bot-model.test.mjs pins that a window cannot name the definition a turn is addressed to; make check-ui runs it)`

## The memory

<a id="MEMORY-2"></a>
### MEMORY-2: `memory: project` or `local` keeps one file in the working directory, and no other value keeps one anywhere

A definition with `memory: project` or `memory: local` keeps its memory in one file,
`.bravebot/memory/<name>.md` under the session's working directory, named after the definition. A
definition with no `memory:` key, or an empty one, keeps none. Any other value, `user` included, is
a definition that loads and keeps no memory, and the turn says so, naming the definition's file and
the value. Where that path falls inside the person's own directory, `~/.bravebot`, as it does for a
session in the home directory, no memory is kept either, and the turn says so once for all the
definitions that ask for one. The same holds where the working directory is `~/.bravebot` or is
inside it, or reaches it through a link. The notice gives their count, says the cause is that the
session's working directory is the home directory, or is `~/.bravebot` or inside it, and that
starting in a project directory gives them a memory. It names none of them and no command, since
every front end draws it and only the terminal client has `/memory`
([MEMORY-12](#MEMORY-12)). A definition there loads only as the project's own, through the
trust map ([DELEGATE-20](delegation.md#DELEGATE-20), [SKILL-3](skills.md#SKILL-3)), never from
`~/.bravebot` itself, since its path goes through the working directory.

The turn a person is watching is told the same in its system prompt, so it can say what the notice
means when asked: how many definitions keep no memory and why, and that `~/.bravebot/AGENTS.md` was
not read where the working directory is the home directory ([SKILL-3](skills.md#SKILL-3)), with the
remedy. The words are the driver's own, written from a count and a flag, and name no command. No
definition's name, file or word is in them. The count is of definitions that loaded through the
trust gate, so a directory nobody vouched for gives a count of zero, and nothing is said where the
working directory is not in the home directory. The flag is one bit: the comparison of the working
directory's path with the home directory's path, both held by the driver, and whether the home
directory lists an entry spelled `AGENTS.md` that is a file. That is a measurement of the kind
[reviewing-for-the-rule.md](../development/reviewing-for-the-rule.md) says is not a branch on
untrusted content: no file is opened, the name compared is the fixed one, and one fact comes out.

`project` and `local` are one file. In Claude Code they differ over whether the file is meant to be
committed, and whether a file is committed is decided by the person and their ignore rules rather
than by a key. Nothing here writes an ignore rule.

The working directory is read each turn, so a session moved with `/cd` reads the memory kept where
it moved to.

**Why the working directory.** It is where a run can write, and where the trust map records what a
write did. A memory there is kept with the tools a run already has, and a write its file tools make
passes the gate every such write passes.

**Why not inside the person's own directory.** The map does not govern it
([TRUST-11](trust-map.md#TRUST-11)). A file there is trusted for being the person's, so neither a
write nor the record [MEMORY-5](#MEMORY-5) keeps could leave a memory there untrusted.

**Why `user` loads.** It is Claude Code's default. A definition written for it would otherwise not
load here, which would lose the definition over where its notes go;
[DELEGATE-6](delegation.md#DELEGATE-6) holds a number past a ceiling rather than refusing the file,
for the same reason. It is said, because an author not told would believe a memory was being kept.

**A later definition of the same name takes the key over**, with the body and the model
([DELEGATE-20](delegation.md#DELEGATE-20)), because a memory changes what a run knows and never what
it may do ([MEMORY-6](#MEMORY-6)). Two definitions of one name that both keep a memory keep the same
one, since the file is named after the name.

`verified-by: bravebot_agent::agents::a_definition_keeping_its_memory_in_the_project_or_locally_keeps_one`
`verified-by: bravebot_agent::agents::a_memory_value_nothing_here_keeps_loads_the_definition_and_says_it_keeps_none`
`verified-by: bravebot_agent::agents::a_memory_that_would_sit_in_the_state_directory_is_kept_in_home`
`verified-by: bravebot_agent::agents::a_memory_that_would_sit_inside_the_state_directory_is_not_kept_and_is_said`
`verified-by: bravebot_agent::agents::definitions_that_keep_no_memory_in_the_home_directory_are_said_once_with_the_cause`
`verified-by: bravebot_agent::turn::the_planner_is_told_what_the_home_directory_notices_mean_and_only_in_the_home_directory`
`verified-by: bravebot_agent::turn::prompts::the_planner_is_told_what_the_home_directory_notices_mean_only_where_they_were_shown`
`verified-by: bravebot_agent::agents::a_working_directory_inside_the_state_directory_is_said_to_be_inside_it`
`verified-by: bravebot_agent::agents::definitions_in_an_untrusted_agents_directory_are_not_counted_as_keeping_no_memory`
`verified-by: bravebot_agent::turn::the_planner_is_told_no_count_for_definitions_in_an_untrusted_agents_directory`
`verified-by: bravebot_core::delegate::a_later_definition_takes_over_whether_a_memory_is_kept`
`verified-by: bravebot_core::delegate::keeping_no_memory_clears_it_from_every_definition_and_nothing_else`

<a id="MEMORY-3"></a>
### MEMORY-3: only a definition whose name is a slug keeps a memory

The name becomes a path segment. A definition keeping a memory has a name made of lowercase letters
and digits, in runs joined by single hyphens, at most 64 characters long. A definition whose name is
not one loads and keeps no memory, and the turn says so, naming its file.

**Why this narrow.** A name that cannot traverse is the floor. Lowercase is for a filesystem that
folds case, where `Reviewer` and `reviewer` would be two definitions sharing one file. It is the
class the desktop already holds its bots' slugs to, so a bot's slug becomes a definition's name
without being rewritten.

This amends the sentence in [DELEGATE-21](delegation.md#DELEGATE-21) saying a name is never
resolved against anything. The name of a definition that keeps no memory is held to nothing beyond
that clause.

`verified-by: bravebot_agent::memory::only_a_lowercase_hyphenated_name_of_64_characters_or_fewer_is_a_slug`
`verified-by: bravebot_agent::agents::a_definition_whose_name_is_no_slug_keeps_no_memory_and_says_why`

<a id="MEMORY-4"></a>
### MEMORY-4: the run is told where its memory is and what the map says of it, and reads it itself

Before the turn, with the definitions, the driver asks the map about the memory's path. Trust is
decided first and by the path alone, so a path the map does not trust is withheld whatever is or is
not there. The path is asked under every name the file has ([TRUST-4](trust-map.md#TRUST-4)), so a
memory that is a hard link to a distrusted file is withheld. The run is told, in the driver's words:

| The path | What the run is told |
|---|---|
| not trusted | its path, and that the memory is withheld; a read of it is quarantined like any other |
| trusted, and the person withdrew it ([MEMORY-15](#MEMORY-15)) | its path, and that it is withdrawn and is not to be read or written unless the person asks |
| trusted, and a link, reached through one, or not a file | its path, and that it is not read |
| trusted, and nothing is there | its path, and that nothing is kept yet |
| trusted, and a file is there | its path, and that its notes are there to read |

That sentence goes in the run's first user message, after the definition's body and before what the
run cannot do ([DELEGATE-5](delegation.md#DELEGATE-5)), alike for a run a person addressed and for a
delegate a planner spawned, since each is a run under the definition. It is not in a delegate's
system message, which is its parent's ([AGENT-1](tools/spawn-agent.md#AGENT-1)). What the memory
holds reaches the run
only through a read the run makes, on the map's terms, as any file's does. Nothing puts its bytes in
the prompt or the conversation, and nothing keeps a copy of them under another path.

In the desktop front end, which nothing yet builds this for, the history of earlier versions is
retired, and restoring one with it. Its panel still shows the file to the person, and a change they
save there is written as a program they run writes a file. Where a conversation is open in the
folder, the panel asks that session's listing ([MEMORY-12](#MEMORY-12)) first, and a memory the map
withholds is neither shown nor offered for editing.

**Why the path and not the bytes.** A delegate's prompt holds the driver's words and its
definition's body, and no word a planner wrote ([DELEGATE-5](delegation.md#DELEGATE-5)). A memory
is words runs wrote. A planner in a vouched checkout writes one without being asked, and in the
prompt of the next run under that definition its words would stand where that clause keeps the
definition's. Read as a file, a memory is what any file a run reads is.

**Why through the map.** A write whose body is quarantined content leaves its path untrusted
([TRUST-4](trust-map.md#TRUST-4)): content the run passed on by reference, or a processor's reading
of something nobody vouched for. A memory handed to a run whatever the map said would bring those
bytes back as trusted on the next turn, which is the round trip that table exists to close. What the
planner writes in its own words is trusted, since it was never shown what the map does not trust
([LABEL-9](labels.md#LABEL-9)). The desktop found the round trip once already. It named its bots'
memory in every briefing, and naming a path vouches for it, so a memory a write had left untrusted
came back trusted.

**Why trust is decided first.** Whether a file is at a path nobody vouched for is something that
directory decides, and the driver's words carry nothing such a directory decides.

**Why a link is not read.** The map keys a path by the name it is spelled with. A link at the
memory's path to another file in the checkout would be read on the link's terms, whatever a write
had left the file it points at, and the record [MEMORY-5](#MEMORY-5) keeps would name the link.

**Why the path is said even when nothing else is.** The path is made from the working directory and
the definition's name, which the driver already holds, and nothing in it is read out of the file. A
run told nothing would take a withheld memory for an empty one and write over it.

**Why no copy.** The map keys by path. A copy under a path it has never recorded, such as a cache, a
briefing or a list of earlier versions, is read on that path's terms, and in a vouched checkout those
are trusted. Restoring one could put back bytes a write had left untrusted, after a later write had
made the path trusted again: a copy is how untrusted bytes are laundered.

`verified-by: bravebot_agent::memory::a_trusted_memory_stands_as_what_is_at_its_path`
`verified-by: bravebot_agent::memory::a_memory_the_map_does_not_trust_is_withheld_whatever_is_there`
`verified-by: bravebot_agent::memory::a_memory_that_is_another_name_of_a_distrusted_file_is_withheld`
`verified-by: bravebot_agent::delegate::a_delegates_memory_is_said_after_its_body_and_before_what_it_cannot_do`
`verified-by: bravebot_agent::turn::an_addressed_run_is_told_where_its_memory_is_and_not_what_it_holds`
`verified-by: bravebot_agent::turn::a_delegate_under_a_definition_keeping_a_memory_is_told_where_it_is`
`verified-by: bravebot_agent::memory::a_run_is_told_a_memory_that_is_not_a_file_is_not_to_be_read`
`verified-by: bravebot_agent::memory::a_withdrawn_memory_is_told_as_withdrawn_and_a_distrusted_one_stays_withheld`

<a id="MEMORY-5"></a>
### MEMORY-5: a memory a write left untrusted is still untrusted in the next session

The map belongs to the session ([TRUST-6](trust-map.md#TRUST-6)), so a fresh one does not know what
an earlier session's writes marked untrusted. [trust-map.md](trust-map.md) accepts that as a cost
for files in general. For a memory it does not hold.

A write that leaves a memory's path untrusted, whether a file tool makes it or a command's
redirection does, is recorded before the write lands, naming the path in full, in
`~/.bravebot/untrusted/`, beside the remembered answers to the startup question and keyed as they
are. The path named is the one a session in the memory's directory asks about: that directory
resolved as a working directory is, through every link and in the case the host reports for it,
then `.bravebot/memory/<name>.md`. So a write through a link to `sub` is recorded under `sub`, and
on a volume that holds two spellings differing only in case as one file, a write to
`.Bravebot/memory/NOTES.md` is recorded as `.bravebot/memory/notes.md` and one to
`Sub/.bravebot/memory/notes.md` under `sub`. A write that cannot be recorded, because the session
has no state directory or the record cannot be written, does not land. A rewind putting back bytes
the map will not trust is recorded first in the same way, and is not put back where it cannot be.
That is asked of every name the file has ([TRUST-4](trust-map.md#TRUST-4)): where a file's hard link
or its spelling under a second path to an open tree is a memory, the memory is recorded as well, and
a rewind that cannot record one of them does not put the file back. A `/hunks` put back that fails
after the file may have changed records a memory under every name the same way.
The record will also hold the old notes [MEMORY-11](#MEMORY-11) puts in it, which the desktop now
records when it migrates a bot. Before every turn, a planned one included, each path the record names is untrusted in the
session's map, as though the session's own write had marked it, so the memory is withheld
([MEMORY-4](#MEMORY-4)) and a read of it is quarantined. That holds however the session came to the
directory: started there, cleared, resumed, reopened, or moved there with `/cd`.

A path leaves the record when a session trusts it again: by a later write that leaves it trusted, by
a rewind that puts back bytes the map trusts, by a person's yes when a read of it is quarantined
([TRUST-8](trust-map.md#TRUST-8)), or by their naming it with `@`, dropping it or attaching it, which
vouches for it as the yes does. Under another spelling, that takes the memory out only where the
volume opens the spelling as the file kept there: NTFS holds `claß.md` apart from `class.md`, and
a yes for one is no yes for the other. A rewind past that grant takes it back, and the path is
recorded again, since a rewind point holds the map with the record's rules in it. A path already
distrusted by a rule of its own is left as it is when the record is read again, so a run starting
changes nothing another run's command is labelled by. A run and its delegates changing the record
at once lose no line either wrote. The record is kept in every session, incognito included.

**Why a memory and not every file.** Every other file reaches a run because something asked to
read it. A memory is read because the driver tells every run under the definition where it is, and
a fresh session is exactly the one the map's forgetting reaches. The cost the map accepts is a file
somebody might read; a memory is a file certain to be read.

**Why this is not the per-directory map the trust map refuses.** That map would be a directory that
trusts itself. This record can only distrust, one path at a time, and it is kept with the person's
own configuration rather than in the directory it is about, so no file in the checkout can take a
line out of it. It is the record trust-map.md's cost about a kept answer says would close that
cost's second half, kept for memories alone.

**Why before every turn.** A session's map is made at a start, a clear and a resume, and moved by
`/cd`. A record read only as a session opened would reach the first of those and miss the rest.

**Why a person's yes takes a path out.** The yes comes after they were shown the file, with what a
check found in all of it, which is what vouching for any file is. A record that outlived the yes
would take it back on the next turn.

**Why before the write lands.** A session killed between the two would leave the bytes and no
record, which is the case this clause is for. A write that cannot be recorded at all would leave the
same, so it is refused.

**Why incognito keeps it.** The record names a path and nothing a person typed. Without it, the next
session would read what the incognito one poisoned as trusted. It does record that a session wrote
in that directory, which [INCOG-3](incognito.md#INCOG-3) otherwise refuses, so
[INCOG-8](incognito.md#INCOG-8) lists it with the other things that mode still writes.

`verified-by: bravebot_agent::memory::a_recorded_memory_is_read_back_for_its_directory_alone`
`verified-by: bravebot_agent::memory::a_directory_sharing_a_record_file_reads_none_of_the_other_s_lines`
`verified-by: bravebot_agent::memory::an_untrusted_memory_write_with_nowhere_to_record_it_is_refused`
`verified-by: bravebot_agent::memory::a_record_that_cannot_be_written_refuses_the_write`
`verified-by: bravebot_agent::incognito::an_untrusted_write_to_a_memory_in_an_incognito_session_is_recorded`
`verified-by: bravebot_agent::memory::a_path_trusted_again_leaves_the_record_and_the_rest_stays`
`verified-by: bravebot_agent::memory::trusting_the_last_recorded_path_again_removes_the_record`
`verified-by: bravebot_agent::memory::a_path_recorded_after_a_half_written_line_is_read_back`
`verified-by: bravebot_agent::memory::a_path_recorded_while_another_is_trusted_again_stays_recorded`
`verified-by: bravebot_agent::memory::the_map_a_rewind_point_holds_distrusts_every_recorded_memory`
`verified-by: bravebot_agent::memory::on_a_volume_that_folds_case_a_memory_in_any_case_is_that_memory`
`verified-by: bravebot_agent::memory::a_memory_written_in_another_case_is_recorded_as_a_session_asks_about_it`
`verified-by: bravebot_agent::memory::a_spelling_the_volume_does_not_open_as_the_memory_leaves_it_recorded`
`verified-by: bravebot_agent::workspace::an_untrusted_write_to_a_memory_is_recorded_in_the_state_directory`
`verified-by: bravebot_agent::workspace::an_untrusted_write_to_a_memory_in_another_case_is_recorded_in_the_state_directory`
`verified-by: bravebot_agent::workspace::an_untrusted_write_to_a_memory_under_a_directory_in_another_case_is_recorded_for_it`
`verified-by: bravebot_agent::workspace::a_write_to_a_memory_through_a_linked_directory_is_recorded_for_the_directory_it_reaches`
`verified-by: bravebot_agent::workspace::a_rewind_into_a_memory_in_another_case_is_recorded_in_the_state_directory`
`verified-by: bravebot_agent::workspace::an_untrusted_write_to_a_memory_with_nowhere_to_record_it_is_refused`
`verified-by: bravebot_agent::workspace::a_trusted_write_to_a_memory_takes_it_out_of_the_record`
`verified-by: bravebot_agent::turn::a_memory_a_write_left_untrusted_is_withheld_from_the_next_session_until_trusted_again`
`verified-by: bravebot_agent::turn::a_persons_yes_to_a_recorded_memory_takes_it_out_of_the_record`
`verified-by: bravebot_agent::turn::a_recorded_memory_named_dropped_or_attached_leaves_the_record`
`verified-by: bravebot_agent::turn::a_redirection_into_a_memory_is_recorded_before_it_opens_it`
`verified-by: bravebot_agent::turn::a_redirection_into_a_memory_in_another_case_is_recorded_before_it_opens_it`
`verified-by: bravebot_agent::rewind::a_rewind_into_a_memory_is_recorded_as_a_write_is`
`verified-by: bravebot_agent::rewind::a_rewind_into_a_memory_in_another_case_is_recorded_as_a_session_asks_about_it`
`verified-by: bravebot_agent::rewind::a_rewind_into_a_file_that_is_also_a_memory_records_the_memory_too`
`verified-by: bravebot_agent::rewind::a_rewind_into_a_file_hard_linked_as_a_memory_records_the_memory`
`verified-by: bravebot_agent::rewind::a_rewind_that_ends_trusted_settles_every_name_of_the_file`
`verified-by: bravebot_agent::hunks::a_hunk_put_back_into_a_file_that_is_also_a_memory_distrusts_and_settles_the_memory`
`verified-by: bravebot_agent::manifest::a_memory_an_earlier_session_left_untrusted_is_untrusted_in_a_plan`
`verified-by: bravebot_agent::manifest::a_plan_writing_untrusted_bytes_into_a_memory_records_it`
`verified-by: bravebot_agent::incognito::a_memory_left_untrusted_is_still_recorded`
`verified-by: bravebot_core::policy::a_remembered_path_already_distrusted_is_left_as_it_is_and_said_once`

<a id="MEMORY-6"></a>
### MEMORY-6: a memory is kept with the tools the run holds, and keeping one adds none

A run updates its memory by writing the file with its ordinary tools, and a write its file tools
make passes the gate every such write passes ([TRUST-4](trust-map.md#TRUST-4)). A program a run
starts writes the memory as it writes any file, which the map does not see. Keeping a memory adds
no tool and no capability.

A `reader` writes nothing and runs nothing, so it cannot change its memory. A `checker` has no tool
that writes a file ([DELEGATE-4](delegation.md#DELEGATE-4)). A delegate's write is shown to a person
first, as every delegate's write is ([DELEGATE-1](delegation.md#DELEGATE-1)). Two runs under one
definition writing its memory at once meet as any two writers of one path do: the second is refused
while the first is in progress.

**Why nothing is added.** A key that turned on a write tool would be a checked-in file choosing what
a run may reach, which [ADDRESS-7](addressing-a-definition.md#ADDRESS-7) says a file may never do. A
definition meant to keep its memory is written as a kind that writes.

**Why no tool of its own.** A tool that wrote only the memory would be a write gated on which file it
is. Every other write is gated on whether the data and the destination are trusted, and that is the
gate a memory needs.

`verified-by: bravebot_agent::turn::keeping_a_memory_offers_no_tool_the_kind_does_not_hold`

## The checkout

<a id="MEMORY-7"></a>
### MEMORY-7: no file names the directory a definition works in

A definition works in the session's working directory, as every run does, except where its
`isolation:` key asks for a checkout the driver makes of it for its delegates
([CHECKOUT-2](checkouts.md#CHECKOUT-2)). No `directory:` key is read, and no key names a directory. The desktop keeps a bot's
home folder and the folder each of its conversations ran in in its own store
([MEMORY-1](#MEMORY-1)), and each conversation is a session in its folder
([SESSION-1](sessions.md#SESSION-1)).

The desktop sends a bot's turn only in a folder the agent confirmed the session runs in, and only
when that folder is one of three: the bot's home folder, which the module of the bots composes from the
bot's slug under the data directory the main process names; a folder the native picker handed over in this run; or a
folder the bot's store records a conversation in. The store records a folder only when a turn sent
there under this rule ends, so a window cannot add one by opening a session somewhere
([TRUST-20](trust-map.md#TRUST-20)). The purpose is the definition in the person's own directory,
outside the home folder, so a run in the home folder cannot rewrite it. A turn a
person summons a bot for ([MEMORY-14](#MEMORY-14)) is not one of the bot's own turns: it runs in the
folder of the conversation it was summoned into, and the store records no folder for it.

**Why no file names one.** Each of three reasons is enough:

- A path in a checked-in file is the file choosing where a run reaches, and
  [ADDRESS-7](addressing-a-definition.md#ADDRESS-7) says a file may choose what a run is for and
  never what it may reach.
- A path is a fact about one machine. A definition carrying one works on the machine it was written
  on, so the file stops being something a team can share.
- A run cannot write outside its working directory and the directories a person opened
  ([TRUST-10](trust-map.md#TRUST-10)). A checkout named in a file is reachable only once somebody
  opens it, and that is a person's act and not a file's.

`isolation:` is read as a request for a checkout the driver makes
([CHECKOUT-2](checkouts.md#CHECKOUT-2)), so that key starts a delegate somewhere other than the
working directory. The file still names no path, a turn a person addresses to the definition still
works in the working directory, and a delegate in a checkout keeps no memory
([CHECKOUT-9](checkouts.md#CHECKOUT-9)). A definition keeping a memory and asking for a checkout
says so when it loads, so its author learns that only an addressed turn keeps one.

`verified-by: by-construction (a definition is read for its named keys alone, none of which is a directory, and every run works in the session's workspace or in a checkout the driver made of it)`
`verified-by: bravebot_agent::bots::operations::a_bot_is_made_with_its_definition_its_row_and_its_home`
`verified-by: bravebot_agent::bots::operations::a_home_the_row_names_is_the_one_made_whatever_the_data_folder`
`verified-by: by-construction (the desktop is not a crate this workspace compiles, so the folder rule is pinned instead by ui/scripts/bot-directory.test.mjs, which asserts that a make and an edit send the agent no home and no directory the window named, that a bot works in its home and in a folder the picker handed over and in no other absolute path, that a cancelled picker grants nothing, and that a recorded folder survives a restart; ui/scripts/bot-operations-bridge.test.mjs asserts through the real bravebot-rpc that the home of a new bot is under the app's data directory, and ui/scripts/bot-model.test.mjs that a bot written before home folders keeps its conversations in the folder it was pinned to; make check-ui and the Front end CI job run them)`

## The desktop's bots

<a id="MEMORY-8"></a>
### MEMORY-8: making a desktop bot writes a definition in the person's own directory

Making a bot writes a definition to `~/.bravebot/agents/<name>.md`. The crate that reads the
person's definitions writes it, since a surface writes nothing into that directory itself
([STATE-3](state-directory.md#STATE-3)). The name is the bot's
slug. The description is the first line of its purpose that is not blank, and the body is the whole
purpose. The kind is `worker`, `memory:` is `project`, and the model is given where one was chosen.
The desktop's row names the definition and the home folder.

Nothing typed into the form becomes a key. The description and the model are each written so that
reading the file back gives exactly what was typed, and the body comes after the front matter
closes. A model that is not one line, or a purpose with no line that is not blank, is refused, and
no bot is made.

Making a bot never writes over a file. A name some file in that directory already declares, or one
of the kinds' own names ([DELEGATE-19](delegation.md#DELEGATE-19)), is taken, and the next free name
with a number after it is used.

**Why the person's own directory.** A file there is trusted for being theirs
([SKILL-3](skills.md#SKILL-3)), whatever folder a conversation runs in. It is outside every checkout, so
a run cannot rewrite the definition it runs under.

**Why a worker that names no tools.** A bot's turn has the session's reach today, since the desktop
addresses nothing. A worker that names no tools keeps that reach, with every server the session
reached ([ADDRESS-7](addressing-a-definition.md#ADDRESS-7)), less a later look and a watch, which an
addressed run is never offered ([ADDRESS-8](addressing-a-definition.md#ADDRESS-8)). A person
narrows its servers from the bot's details ([MEMORY-13](#MEMORY-13)), and anything else by editing
the file.

The crate that reads the person's definitions writes it (`bravebot_agent::agents::make_definition`).
The desktop makes a bot through the bridge method `bot.make`, and the module behind it calls
`make_definition` and then writes the row. `bot.define` remains as a bridge method. The row keeps
the name the agent answers with. A bot's turns are addressed to that definition
([MEMORY-10](#MEMORY-10)); moving the briefing's purpose into it for a bot made before this is
[MEMORY-11](#MEMORY-11).

`verified-by: bravebot_agent::agents::making_a_bot_writes_a_worker_keeping_a_project_memory`
`verified-by: bravebot_agent::agents::a_bot_with_no_model_chosen_names_none`
`verified-by: bravebot_agent::agents::nothing_typed_into_the_form_becomes_a_key`
`verified-by: bravebot_agent::agents::a_model_of_several_lines_or_a_blank_purpose_makes_no_bot`
`verified-by: bravebot_agent::agents::a_taken_name_gets_the_next_free_one_and_no_file_is_written_over`
`verified-by: bravebot_agent::agents::a_bots_definition_is_readable_only_by_its_owner`
`verified-by: bravebot_agent::agents::a_numbered_name_is_still_a_slug`
`verified-by: bravebot_ui_bridge::definitions::a_bot_is_answered_with_the_name_its_definition_was_given`
`verified-by: bravebot_ui_bridge::definitions::a_refused_bot_writes_nothing`
`verified-by: bravebot_agent::bots::operations::a_bot_is_made_with_its_definition_its_row_and_its_home`
`verified-by: bravebot_agent::bots::operations::a_taken_name_is_numbered_and_each_bot_has_a_definition_of_its_own`
`verified-by: bravebot_agent::bots::operations::a_definition_the_agent_refuses_saves_no_row`
`verified-by: bravebot_agent::bots::operations::a_definition_name_that_is_not_a_slug_saves_no_row`
`verified-by: bravebot_agent::bots::operations::a_definition_that_cannot_be_written_saves_no_row`
`verified-by: bravebot_agent::bots::a_row_with_a_repairable_field_is_listed_repaired`
`verified-by: by-construction (the desktop's main process is not a crate this workspace compiles, so ui/scripts/bot-model.test.mjs pins its half: a form for a bot that is not kept is sent to the agent through bot.make, a make the agent refuses leaves no row, and an edit sends bot.edit and never bot.make; ui/scripts/bot-operations-bridge.test.mjs asserts through the real bravebot-rpc that the row keeps the name of the definition file the agent wrote; make check-ui runs both)`

<a id="MEMORY-9"></a>
### MEMORY-9: editing a bot rewrites only the fields the form shows

Editing a bot's purpose or model rewrites the description, the body and the model, and leaves every
other line of the file as it is, so a `tools:` line somebody added by hand survives an edit made in
a form that does not show it. What is written is held to the terms [MEMORY-8](#MEMORY-8) holds a
new bot to.

**Why not the whole file.** The file is the person's as much as the desktop's. A form that wrote the
whole file back would undo whatever it does not show, such as a narrowing somebody made by hand.

The rewrite is built: `bravebot_agent::agents::rewrite_definition` takes a definition's text, the
purpose and the model, and returns the text with the description, the `model:` line and the body
replaced and every other line as it was. It writes the description and the model in single quotes
and reads the result back, refusing a text that would not read back as what was given.
`bravebot_agent::agents::redefine` applies it to the file [MEMORY-8](#MEMORY-8) wrote, and the
module behind the bridge methods `bot.edit` and `bot.set_model` calls it when the desktop edits a
bot's purpose or model. `bot.redefine` remains as a bridge method. The row is saved only if the file
was rewritten.

`verified-by: bravebot_agent::agents::editing_a_definition_rewrites_the_description_the_model_and_the_body_alone`
`verified-by: bravebot_agent::agents::editing_a_definition_adds_a_model_it_lacked_and_drops_one_no_longer_chosen`
`verified-by: bravebot_agent::agents::a_purpose_or_model_typed_as_yaml_is_written_as_text_and_reads_back`
`verified-by: bravebot_agent::agents::an_edit_that_cannot_be_written_as_asked_is_refused`
`verified-by: bravebot_agent::agents::a_wrapped_description_is_replaced_whole`
`verified-by: bravebot_agent::bots::operations::an_edit_rewrites_the_definition_and_keeps_what_happened`
`verified-by: bravebot_agent::bots::operations::an_edit_that_names_no_model_leaves_it_and_one_that_clears_it_removes_it`
`verified-by: bravebot_agent::bots::operations::setting_the_model_rewrites_the_definition_then_the_row_and_clears_with_none`
`verified-by: bravebot_agent::bots::operations::an_edit_whose_definition_is_refused_saves_no_row_change`
`verified-by: bravebot_agent::bots::operations::an_edit_of_a_bot_whose_definition_is_gone_saves_nothing`

<a id="MEMORY-10"></a>
### MEMORY-10: every turn in a bot's conversation addresses the bot's definition

Each turn in a bot's conversation names the bot's definition, and the driver resolves and addresses
that name as it does one typed after `/agent`
([addressing-a-definition.md](addressing-a-definition.md)). That includes the turns the desktop
composes itself, such as the one it sends after a compaction, and the turn a watch the person armed
there fires. The name comes from the row the person opened, never from the line they typed and never
from a reply. There are two exceptions, each lasting one turn: a turn a person summons another bot
for ([MEMORY-14](#MEMORY-14)), and a turn a person addresses to a definition picked from the desktop's
`@` list ([ADDRESS-3](addressing-a-definition.md#ADDRESS-3)). A row whose definition no longer resolves, because the file was removed
or no longer loads, runs nothing and says so, naming the definition.

The bot's name wins over the `agent` setting's
([ADDRESS-13](addressing-a-definition.md#ADDRESS-13)) and is not written into the session's record.
The setting is not applied in a bot's conversation, which is one in a bot's home folder or one a
bot's row lists. So a `/loop` tick that is the first turn after such a conversation is opened, which
names no definition, does not take the setting's: it runs as the session's own.

A reply is drawn in the bot's window under the name the bot is shown under, which comes from that
row, as the definition's name does.

The briefing file is retired, and so are the memory's recorded modification time and the count of
quiet turns that decided when it was sent. The purpose reaches the run as the definition's body, and
the memory's path as [MEMORY-4](#MEMORY-4) puts it, which leaves the briefing nothing to carry.

**Why every turn, where `/agent` lasts one.** [ADDRESS-10](addressing-a-definition.md#ADDRESS-10)
refuses a mode because of four questions. What happens to the conversation so far? What does the
box look like? What key leaves the mode? What does a queued line mean when the mode changes? A
bot's conversation has been the bot's since its first turn, and it has a window of its own. Leaving
it is closing that window, and every line queued there is the bot's. None of the four arises.

**What stands in for the keystroke.** [ADDRESS-3](addressing-a-definition.md#ADDRESS-3) rests an
addressed run on a person's act. Here there are two: making the bot, which wrote the definition,
and opening its conversation, which chose the row. Arming a watch there is a third, for the turns
that watch fires.

**Why the composed turns too.** Addressing only narrows. A turn in a bot's conversation sent
unaddressed would hold the session's whole reach, wider than the bot's own, on a turn nobody typed.

**Why this stops short of a turn the run arranged.** A later look the run schedules and a file it
watches are still never addressed, and are still withheld from an addressed run
([ADDRESS-8](addressing-a-definition.md#ADDRESS-8)). What separates them is who decided the turn
happens. The desktop sends its own turn when the agent reports a compaction, and a person arms a
watch: the run chose neither. A scheduled turn is one the run chose.

**Why the shown name.** [ADDRESS-12](addressing-a-definition.md#ADDRESS-12) draws a reply under the
definition's name so that no reply chooses what it is drawn under. The row is the driver's fact in
the same way, and it holds the name the person gave the bot.

This amends [ADDRESS-3](addressing-a-definition.md#ADDRESS-3), which admits only a line typed into
the box, [ADDRESS-12](addressing-a-definition.md#ADDRESS-12), and the sentence in
[addressing-a-definition.md](addressing-a-definition.md) saying the desktop addresses nothing.

**What is built.** A bot that has a definition ([MEMORY-8](#MEMORY-8)) is addressed on every turn.
The desktop's main process sends the row's definition name as the `definition` parameter of
`turn.send`, and strips that parameter from anything a window sends. The bridge takes only a name
that is a slug, refusing anything else when the turn is asked for. It keeps the name on the session,
so the turn the bridge starts when a watch fires is addressed without a request to carry one, and
it hands the name to the turn as `Task::addressing`. The kernel then resolves it as it does a line
typed after `/agent` ([ADDRESS-5](addressing-a-definition.md#ADDRESS-5)): a name that does not
resolve runs nothing and names the definition. The desktop attaches no briefing, and it keeps no
quiet-turn counter. The bot's memory is
`.bravebot/memory/<definition>.md`, where the agent keeps it ([MEMORY-2](#MEMORY-2)). The desktop
sends the definition name on the turn it composes after a compaction like any other, and the panel
saves the memory to the same file. Editing a bot's purpose or model, or changing its model, rewrites
its definition through the bridge methods `bot.edit` and `bot.set_model`, whose module calls
`bravebot_agent::agents::redefine` ([MEMORY-9](#MEMORY-9)); the row is saved only if the file was.

**What is not built.** The history of earlier
memory versions is not retired ([MEMORY-4](#MEMORY-4)). A reply is drawn under the name the row
gives, as it was before this clause.

`verified-by: bravebot_ui_bridge::addressing::a_turn_naming_a_bots_definition_runs_under_it`
`verified-by: bravebot_ui_bridge::addressing::a_later_turn_in_the_conversation_is_addressed_without_naming_the_definition_again`
`verified-by: bravebot_ui_bridge::addressing::a_definition_that_no_longer_resolves_runs_nothing_and_is_named`
`verified-by: bravebot_ui_bridge::addressing::a_definition_that_is_no_slug_is_refused_before_a_turn_starts`
`verified-by: bravebot_ui_bridge::addressing::the_turn_a_watch_fires_in_a_bots_conversation_is_addressed`
`verified-by: bravebot_ui_bridge::addressing::status_names_a_bots_definition_and_not_one_summoned_for_a_turn`
`verified-by: bravebot_ui_bridge::addressing::a_bots_definition_wins_over_the_agent_setting_and_is_not_recorded`
`verified-by: bravebot_ui_bridge::addressing::a_first_tick_in_a_bots_chat_does_not_take_the_agent_setting`
`verified-by: bravebot_ui_bridge::definitions::an_edit_rewrites_the_file_made_for_the_bot`
`verified-by: bravebot_ui_bridge::definitions::an_edit_the_agent_refuses_or_cannot_find_is_a_bad_request`
`verified-by: bravebot_agent::agents::editing_a_bot_rewrites_its_definition_file_and_keeps_a_hand_added_tools_line`
`verified-by: bravebot_agent::agents::editing_a_bot_whose_definition_is_gone_or_whose_purpose_is_blank_writes_nothing`
`verified-by: bravebot_agent::bots::operations::an_edit_whose_definition_is_refused_saves_no_row_change`
`verified-by: bravebot_agent::bots::operations::an_edit_of_a_bot_whose_definition_is_gone_saves_nothing`
`verified-by: by-construction (the desktop's main process is not a crate this workspace compiles, so ui/scripts/bot-model.test.mjs pins its half: the definition name a turn carries is the row's and a window's definition parameter is stripped by sanitised, a bot with a definition keeps its memory at the definition's path, a walk of ui/src finds no ground(, groundText, seedProjectMemory, nudgeDue, noteBotNudged, noteBotMemory or keepingMemoryMark, and an edit sends bot.edit and a change of model sends bot.set_model; make check-ui runs it)`

<a id="MEMORY-11"></a>
### MEMORY-11: a bot made before this keeps its notes where they are, untrusted until a person reads them

The first time a bot with no definition is opened, it is given one as [MEMORY-8](#MEMORY-8) makes
one, named after its old slug where that name is free. Its old memory file is left where it is, and
nothing reads its bytes on the way. Its path goes into the record [MEMORY-5](#MEMORY-5) keeps, so
from then on it is untrusted in every session, as a memory a write left untrusted is.

The turn that opened the bot runs addressed to the new definition. When it ends, the next turn is one
the desktop composes and addresses. It tells the run where the old notes are, in the words of the
turn and never as a file handed to it, and asks it to carry what still holds into its memory. The
run's read of them is quarantined, so a person is shown them, with what a check found in all of
them, and asked before they reach the run ([TRUST-8](trust-map.md#TRUST-8)).

**Why untrusted whatever the map would say.** A write in an earlier session may have left them
untrusted, and the map that recorded it is gone ([TRUST-6](trust-map.md#TRUST-6)). Until its fix,
the desktop also named them in every briefing, which vouched for them whatever a write had left.
Nothing now knows whether a given bot's notes were ever left untrusted, so a person decides.

**Why the run and not the desktop.** A copy made by the desktop would put those bytes under a path
the map has never recorded, which in a vouched checkout is trusted by the directory above it. What
the run writes from notes a person let it read is what it writes from any file it read.

**Why not handed as a file.** A file handed to a turn is one a person is recorded as vouching for,
and nobody vouched for these notes.

All of it is built:

- `bravebot_agent::agents::migrate_definition` gives the bot its definition as `make_definition`
  does and records the path `.bravebot-ui/bots/<old slug>.md` under the folder the bot's first conversation ran in, or its home folder where it has none, in the record
  [MEMORY-5](#MEMORY-5) keeps. The file is not opened and need not exist. The record is written
  first, and a record that cannot be written makes no definition. A person's yes, or naming the
  file, takes the path out of the record as it does a memory's. The desktop asks for it through the
  bridge method `bot.migrate`, which the window cannot call.
- The desktop asks for it before it sends any turn for a bot whose row has no definition, keeps the
  name the agent answers with, and sends nothing if that fails, so it tries again on the next
  turn. Once the row has a definition, the carry-over turn below is the composed turn that names
  the old path. The desktop does not make the old file for a bot that has a definition. The run is
  told the definition's memory, `.bravebot/memory/<name>.md`, by the driver
  ([MEMORY-4](#MEMORY-4)).
- When the turn that migrated the bot ends, the desktop sends the composed turn, tagged
  `consolidation` so that a reopened transcript draws it as the housekeeping it is. The turn names
  the old file, `.bravebot-ui/bots/<old slug>.md`, and the definition's memory. It is sent only in
  the folder the old path was recorded under, since the record holds no other folder's notes.
  Where a compaction's consolidation is owed at the same time, that goes first and this one follows
  the next turn that ends without one. A turn owed when the window or the session closes is not
  sent: the old notes stay recorded as untrusted and a person can ask the bot for them.

`verified-by: bravebot_agent::agents::migrating_a_bot_records_its_old_memory_as_untrusted_and_leaves_it_alone`
`verified-by: bravebot_agent::agents::a_migrated_bot_given_another_name_still_records_its_old_slug`
`verified-by: bravebot_agent::agents::a_bot_whose_old_memory_cannot_be_recorded_is_not_migrated`
`verified-by: bravebot_agent::memory::a_persons_yes_to_the_old_notes_takes_them_out_of_the_record`
`verified-by: bravebot_ui_bridge::definitions::a_bot_made_before_definitions_is_migrated_and_its_old_memory_recorded`
`verified-by: bravebot_ui_bridge::definitions::a_refused_migration_writes_nothing`
`verified-by: by-construction (the desktop's main process is not a crate this workspace compiles, so ui/scripts/bot-model.test.mjs pins its half: a bot with no definition is migrated through bot.migrate with the folder its first conversation ran in or its home folder, the row keeps only a name the agent answers with that is a slug, a failed migration leaves the row as it was, a bot with a definition is not migrated again, the compaction's composed prompt names the definition's memory and never the old path, the carry-over prompt names both the old file and the definition's memory, and a turn owes the carry-over only for a bot with no definition in the folder its old notes were recorded under; make check-ui runs it)`

<a id="MEMORY-13"></a>
### MEMORY-13: a bot's details show and set the servers its definition lists

A bot's details show which of the person's servers the bot may use, read from its definition each
time they open, so a line written by hand shows. There are two choices. Every connected server
writes no `mcpServers:` line. Only these writes one line naming the servers ticked, and a bare
`mcpServers:` where none is ticked, which selects none
([DELEGATE-24](delegation.md#DELEGATE-24)). A name the line holds that no server declares is shown
ticked and marked as not set up, so a save does not drop it.

Setting the servers rewrites the `mcpServers:` line alone. It replaces the first such line, a list
under it included, drops any repeat, and keeps every other line as it was, so a `tools:` line and a
key nothing here reads survive. A name that is not an alias is refused, and so is a file whose line
declares a server inline, since rewriting that line would drop what the person declared. Nothing is
written when the line already says what was chosen. The text is read back before it is written, and
one that would not read back as the servers chosen is refused.

The details cannot set the servers of a definition whose kind is not `worker`, since those kinds
hold none whatever the line says, or of one that declares a server inline. They show why, and the
agent refuses to set the servers of such a kind. Where a `tools:` line stands, removing the
`mcpServers:` line would leave the bot no server
([ADDRESS-7](addressing-a-definition.md#ADDRESS-7)), so every connected server is not offered.
Whether the servers may be set, whether the line selects every server, and whether removing it
could, are the agent's answers to the read, so the window works none of them out. Where the
person's servers cannot be listed, nothing is offered, since only these would then save a line
selecting none.

The window names no definition. It names the row's slug, and the desktop's main process sends the
definition the row holds, as it does for a turn ([MEMORY-10](#MEMORY-10)). A change applies from
the bot's next turn, in a conversation already open too, since a turn resolves its definition
afresh.

**Why the line and not a record of the desktop's.** The definition is what a run is addressed to,
and the line is what narrows it. A choice kept anywhere else would be one the run never sees, or
one a hand edit silently contradicts.

**Why only narrowing.** The line narrows what the session reached and cannot widen it
([DELEGATE-24](delegation.md#DELEGATE-24)). Which servers the session reaches at all is the
person's settings, set on the Connectors page.

The rewrite is `bravebot_agent::agents::rewrite_servers`, applied to the file by
`bravebot_agent::agents::set_servers` and read by `bravebot_agent::agents::servers_of`. The desktop
asks for them through the bridge methods `bot.servers.write` and `bot.servers.read`, which the
window cannot call.

`verified-by: bravebot_agent::agents::setting_servers_writes_one_line_naming_them_and_keeps_the_body`
`verified-by: bravebot_agent::agents::setting_no_servers_writes_a_bare_line_that_selects_none`
`verified-by: bravebot_agent::agents::clearing_servers_removes_the_line_and_every_repeat_of_it`
`verified-by: bravebot_agent::agents::a_yaml_list_of_servers_is_replaced_in_place`
`verified-by: bravebot_agent::agents::setting_servers_keeps_a_tools_line_and_keys_this_module_does_not_read`
`verified-by: bravebot_agent::agents::a_line_that_declares_a_server_inline_is_not_rewritten`
`verified-by: bravebot_agent::agents::a_server_name_that_is_not_an_alias_is_refused`
`verified-by: bravebot_agent::agents::setting_the_servers_a_bot_already_has_writes_nothing`
`verified-by: bravebot_agent::agents::the_servers_a_bot_may_use_are_read_with_its_tools_line_and_any_inline_declaration`
`verified-by: bravebot_agent::agents::the_servers_of_a_kind_that_holds_none_are_not_set`
`verified-by: bravebot_ui_bridge::definitions::the_servers_written_for_a_bot_are_read_back`
`verified-by: bravebot_ui_bridge::definitions::a_refused_server_write_leaves_the_file_untouched`
`verified-by: by-construction (the desktop's main process is not a crate this workspace compiles, so ui/scripts/bot-servers.test.mjs pins its half: a write is sent only with null or an array of strings, whose names the agent judges; an answer is taken only whole, with the agent's own reading of the line; make check-ui runs it)`

<a id="MEMORY-14"></a>
### MEMORY-14: a person may summon a bot for one turn, in a project's chat or in another bot's

In both front ends, typing `@` lists the definitions a message may be addressed to above the files
([ADDRESS-2](addressing-a-definition.md#ADDRESS-2)). The desktop's list is the person's bots, less
the archived ones and the bot whose conversation is open, followed by the definitions the bridge
offers. The terminal's is the set `/agent` accepts. Picking one writes a marker, `[@Name]`, into the draft and stages the definition beside it,
as a dropped file is staged ([DROP-6](dropping.md#DROP-6)). Deleting the marker takes the
definition off. A message addresses at most one, and picking a second replaces the first. A message
that addresses one is queued while a turn runs and is never sent into that turn. In the terminal it
queues as the `/agent` line it becomes.

**One marker, decided once.** The marker is text in the draft and says that the pick stands. It is
taken out of what is sent: the turn's prompt is the task alone, as it is after `/agent <name>`. The
rows of the list, how a typed word matches them, the marker's text, whether the marker is still in
the draft and the task left once it is removed are pure functions in `bravebot-mentions`. The
terminal calls them directly. The bridge offers the rows to a client that asks for them with
`definitions` on `mentions.offer`, so a client reads a pick as the terminal does. The desktop builds
its own bot rows and their marker, and sends `definitions` to list the resolved definitions after
its bot rows ([ADDRESS-2](addressing-a-definition.md#ADDRESS-2)).

The marker is not an `@` name, so a line holding it names no file
([NAME-9](naming-files.md#NAME-9)).

That message's turn is addressed to the summoned bot's definition, and to it alone. The next turn is
addressed as the conversation's turns were before the summon: to the bot's own definition in a
bot's conversation ([MEMORY-10](#MEMORY-10)), and to none in a project's chat. The turn runs in the
conversation's folder, under the conversation's history, and the summoned bot's memory is the one
[MEMORY-2](#MEMORY-2) names in that folder.

The reply is drawn under a label with the summoned definition's name, and the desktop adds the
bot's face. In the terminal the label comes from the `address` field of the prompt's row in the session record
([ADDRESS-12](addressing-a-definition.md#ADDRESS-12)), which `turn.done` and the rows of a
reopened session carry, so a label is the same in the turn that ended and in the session opened
again, and the terminal keeps no copy of it. The desktop draws its label from its own record. The row's `standing` flag says whether the
definition was the session's own, which is how a bot's own turn in its conversation is told from a
summon in it. The summoned bot's own conversation shows a card for each reply it gave elsewhere. The
card says "Replied to" and names the bot whose conversation it was, or the project, and shows the
reply's text. Pressing it opens that conversation at the summoned prompt. The card is drawn beside
the summoned bot's conversation and is not part of it: nothing on the card reaches that bot's turns.

**Where the name comes from.** The person's pick in the list. The window sends the bot's slug, and
the main process sends that bot's definition name, judged a slug when it was stored, as the
`address` parameter of `turn.send`. It strips `address` from anything a window sends, as it strips
`definition`. The bridge takes only a name that is a slug, refusing anything else when the turn is
asked for, addresses that turn to it, and does not keep it on the session. Nothing a turn produced
and no word of the prompt chooses the name. In a bot's conversation the main process sends that
bot's own definition as `definition` on the same turn, so the session has it standing even when the
summon is the first turn, and a turn that names no definition, such as a watch's, is the bot's own. The summoned
bot's model is its definition's, so the only `model` sent is the conversation's. The marker is not an
`@` name, so the bridge does not read it as a file ([NAME-9](naming-files.md#NAME-9)).

**What stands in for the keystroke.** [ADDRESS-3](addressing-a-definition.md#ADDRESS-3) rests an
addressed run on a person's act. Here it is picking the bot for the message. It lasts one turn for
the reason `/agent` does: the conversation is not the summoned bot's, so the four questions
[ADDRESS-10](addressing-a-definition.md#ADDRESS-10) asks about a mode all arise.

**Why the conversation's folder.** [MEMORY-7](#MEMORY-7) limits where a bot's own turns run. A
summoned turn runs where the conversation already runs, which is a folder the agent confirmed the
session works in, and it holds only what the session holds narrowed by the definition
([ADDRESS-7](addressing-a-definition.md#ADDRESS-7)). Summoning grants nothing a turn of that
conversation did not already hold.

**Why the card is not part of the summoned bot's conversation.** The reply was written under
another conversation's history, which may hold content the summoned bot's conversation never met.
Putting it into that bot's turns would carry it to a planner that has not seen it, under a label
the main process cannot know.

**What the main process records.** When the summoned turn ends, the main
process still writes down the conversation's id and folder, the prompt's ordinal the agent
reported, the summoned bot's slug, whose conversation it was, the text the `reply` field of
`turn.done` carried for display, and where the summoned bot's own conversation stood, and the cards
are drawn from those records. It writes all of it from what the agent answered and from the pick,
never from anything a window says afterwards. A later turn ending at the same ordinal without a
summon removes the record, and deleting the conversation removes its records. The cards decide
nothing from the reply's text.

The desktop opens a bot as one conversation in its home folder: its newest one there, or a new one
when it has none. A bot is sent into a project by summoning it there rather than by choosing a
project for its conversation. The bot's earlier conversations, in its home and in projects, are
listed on a page of their own, reached from the conversation's header.

`verified-by: bravebot_ui_bridge::addressing::a_summoned_turn_runs_under_the_summoned_definition_and_the_next_does_not`
`verified-by: bravebot_ui_bridge::addressing::a_summon_in_a_bots_conversation_leaves_the_bots_own_definition_standing`
`verified-by: bravebot_ui_bridge::addressing::a_summon_as_the_first_turn_of_a_bots_conversation_still_leaves_its_definition_standing`
`verified-by: bravebot_ui_bridge::addressing::an_address_that_is_no_slug_is_refused_before_a_turn_starts`
`verified-by: bravebot_mentions::lib::a_bot_marker_is_not_collected_as_a_reference`
`verified-by: bravebot_mentions::lib::a_pick_stands_while_its_marker_is_in_the_line_and_the_task_is_the_rest`
`verified-by: bravebot_tui::app::tests::summoning::picking_a_definition_writes_its_marker_and_names_no_file`
`verified-by: bravebot_tui::app::tests::summoning::taking_the_marker_out_sends_an_ordinary_prompt`
`verified-by: bravebot_tui::app::tests::summoning::a_picked_line_waits_as_an_agent_command_and_addresses_the_turn_after`
`verified-by: bravebot_tui::app::tests::summoning::a_marker_typed_after_the_line_was_sent_addresses_nothing`
`verified-by: by-construction (the desktop's main process and window are not crates this workspace compiles, so ui/scripts/sanitise.test.mjs pins that a window's address is stripped, ui/scripts/summons.test.mjs pins the record's shape, that a bot's conversation sends the bot's own definition beside the address and the conversation's model and not the summoned bot's, that a record is replaced at its ordinal and removed with its conversation, the marker and the one-summon rule of the staging, where a card is placed, and that the summoned send sets address from the bot row alone and refuses a bot's own conversation, a session that is not open, a stopped agent and a bot with no definition, and leaves nothing waiting when a send fails, and ui/scripts/drive-bot-summon.mjs drives the real app and bridge against a stub model: a bot summoned in a project and in another bot's conversation answers under its label, the next turn is not summoned, the summoned bot's conversation shows the card, which opens the reply, and a window that calls the channel itself is refused for an unknown or archived bot, a malformed request and its own bot, and a summoned turn that fails records nothing; make check-ui runs the tests)`

## Seeing it

<a id="MEMORY-12"></a>
### MEMORY-12: `/memory` lists each definition's memory by path and standing, and reads no file

`/memory` draws one note for each definition the session resolves that keeps a memory
([MEMORY-2](#MEMORY-2)): its name, the path [MEMORY-4](#MEMORY-4) tells a run, and the standing
that table gives the path. A withheld memory says the map does not trust the path, and says a write
left it untrusted where the record [MEMORY-5](#MEMORY-5) keeps names it. Where no definition keeps a
memory, it says so. Where a session left definitions without one because its working directory is
the home directory or inside it ([MEMORY-2](#MEMORY-2)), it names them in one note. A memory the
person withdrew ([MEMORY-15](#MEMORY-15)) says so and names `/memory restore`. The bare word lists,
`withdraw <name>` and `restore <name>` are [MEMORY-15](#MEMORY-15), `show <name>` and
`delete <name> <number>` are [MEMORY-17](#MEMORY-17), and any other words after it are answered by
saying what the command takes ([CMD-2](commands.md#CMD-2)).

The desktop lists the same thing from a conversation's More menu: "Memories…" opens a window that
asks the bridge's `memory.list` for the session and draws one row for each definition, with its
name, path and standing, and one note naming the definitions left without a memory. `memory.list`
calls the function `/memory` calls, with the session's map and rules, so the two clients cannot list
a memory differently. The notice of MEMORY-2 points at neither, since the terminal reaches the
listing by a command and the desktop by a menu item.

A bot's memory panel asks the same listing. When a conversation is open in the folder the panel
shows, the panel calls `memory.list` for that session and finds the bot's definition by name. If
the standing is withheld, the panel says so, with the record's reason where the record names the
path, and shows the path in place of the file's text. Where the record names the path, it also says
that naming the file with `@` trusts it again, as [MEMORY-5](#MEMORY-5) says. It does not read the file and does not offer
to edit it. With no conversation open in that folder, no session can be asked, and the panel shows
the file as [MEMORY-4](#MEMORY-4) says.

The set is resolved afresh, as a turn starting now resolves it, and the map is the one that turn
works from: the session's, with every path the record names distrusted. The standing is the one a
run is told, from the same function, so the listing and the run cannot disagree about a path.

The command and the window draw paths and standings and nothing a file holds. It decides nothing with a byte of
the file, since the map is asked by the path alone and the filesystem only what kind of thing is
there, and a memory the map does not trust is listed as withheld whether or not a file is there. It
caches no copy ([MEMORY-4](#MEMORY-4)) and does not open the file for the person: reading a
withheld memory is a read of untrusted content, and a person's own editor is theirs to start.

`/memory` also lists the person's rules and facts, as [RECALL-11](recall.md#RECALL-11) says; that
listing reads no definition's memory either.

**Why.** Without a listing, the only place a memory's standing is said is the sentence given to the
run, so a person has to read `.bravebot/memory/` and `~/.bravebot/untrusted/` by hand to learn which
definitions keep one, where it is, or that it is withheld.

`verified-by: bravebot_agent::memory::a_listed_memory_is_withheld_when_the_map_does_not_trust_it_whatever_is_on_disk`
`verified-by: bravebot_tui::app::tests::instructions::the_memory_command_lists_and_takes_withdraw_and_restore`
`verified-by: bravebot_tui::app::tests::instructions::the_memory_listing_says_each_standing_with_its_path`
`verified-by: bravebot_agent::agents::the_definitions_left_without_a_memory_in_the_home_directory_are_named_on_request`
`verified-by: bravebot_tui::app::tests::instructions::the_memory_listing_names_the_definitions_left_without_one_in_one_note`
`verified-by: bravebot_tui::app::tests::instructions::the_memory_command_names_the_definitions_left_without_a_memory_in_the_home_directory`
`verified-by: bravebot_ui_bridge::memories::each_standing_is_listed_with_its_path`
`verified-by: bravebot_ui_bridge::memories::nothing_listed_is_two_empty_lists`
`verified-by: bravebot_ui_bridge::memory_list_tests::a_trusted_memory_is_empty_and_then_kept`
`verified-by: bravebot_ui_bridge::memory_list_tests::a_distrusted_memory_is_withheld_with_a_file_on_disk`
`verified-by: bravebot_ui_bridge::memory_list_tests::a_recorded_memory_is_withheld_and_said_to_be_recorded`
`verified-by: bravebot_ui_bridge::memory_list_tests::a_definition_in_the_home_directory_is_left_without_a_memory`
`verified-by: bravebot_ui_bridge::memory_list_tests::a_listing_while_a_turn_holds_the_state_is_refused`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/memory-listing.test.mjs reads a memory.list answer, holds a malformed or older answer to no listing, holds each standing to its sentence, with the record named only where the path is withheld, holds the definitions left without a memory to one note, and holds a bot's panel to its own definition's entry, and make check-ui runs it)`

<a id="MEMORY-15"></a>
### MEMORY-15: a person may withdraw a definition's memory and restore it

`/memory withdraw <name>` stops offering the memory of the definition called `<name>`, and
`/memory restore <name>` offers it again. The name is checked against the listing
([MEMORY-12](#MEMORY-12)) before anything is recorded, so only a memory a definition this session
resolved keeps can be named. The typed command is the person's answer, so nothing more is asked,
and the other command takes the change back. The change is recorded and reported in a note.
`restore` of a memory that is not withdrawn records nothing and says so.

The change records the path, and nothing else, in `withdrawn/` of the state directory, one file for
each working directory, beside the record of untrusted paths ([MEMORY-5](#MEMORY-5)). It is keyed
and written as that record is, and nothing is recorded where the working directory's name is not
text, because its lossy rendering would also name another directory. The lines name no byte of the
memory, no note, no tool output and no observation. A line this build cannot read names nothing, so
malformed metadata withdraws nothing. The file is not opened and need not exist. Withdrawing changes
nothing the map holds, and restoring removes only the withdrawal.

A withdrawn memory is a standing between "not trusted" and the filesystem in the table of
[MEMORY-4](#MEMORY-4): the map is asked first, so a path the map does not trust is withheld whether
or not it is withdrawn, and restoring one that is withheld leaves it withheld. The run is told the
memory is withdrawn and is not to read it or write to it unless the person asks. `/memory` and
`memory.list` say it too, from the same function, as `withdrawn`. The bot turns that ask a run to
bring that memory up to date ([BOT-15](bots.md#BOT-15), [BOT-16](bots.md#BOT-16)) are not sent for
a folder where it is withdrawn, and a carry-over that is owed stays owed.

Only a person's typed line reaches this ([CMD-1](commands.md#CMD-1)). Nothing a file, a tool or a
planner returns selects the name or the transition, and none of it is copied into the record. The
record is under the person's home, so another working directory has its own, a checkout cannot
write one, and an incognito session writes none and says so. A rewind does not change it, since a
withdrawal is the person's own choice and not the effect of a write the rewind undoes.

The desktop lists the standing and has no command to change it. A memory is not given a "stale"
standing: what a person has to say about one is that it is offered or that it is not.

**Why.** Without a withdrawal, stopping a run from reading a checkout's stale guidance means
deleting the file, which loses it, or leaving it untrusted, which a write alone does and a person
cannot.

**Why a record in the state directory.** A mark in the checkout would be a file a run or a program
writes, and the withdrawal has to be the person's.

`verified-by: bravebot_agent::memory::a_withdrawn_memory_is_listed_as_withdrawn_through_the_listing`
`verified-by: bravebot_agent::memory::a_withdrawal_is_recorded_for_one_directory_and_one_name`
`verified-by: bravebot_agent::memory::a_withdrawn_memory_is_told_as_withdrawn_and_a_distrusted_one_stays_withheld`
`verified-by: bravebot_agent::memory::a_withdrawal_line_this_build_cannot_read_withdraws_nothing`
`verified-by: bravebot_tui::memory_command::withdraw_and_restore_take_exactly_one_name`
`verified-by: bravebot_tui::app::tests::instructions::a_withdrawal_is_recorded_as_typed_and_restored_by_the_other_command`
`verified-by: bravebot_tui::app::tests::instructions::a_withdrawal_names_only_a_listed_memory_and_is_refused_where_nothing_is_written`
`verified-by: bravebot_ui_bridge::memories::each_standing_is_listed_with_its_path`
`verified-by: by-construction (the desktop has no command that changes it; ui/scripts/memory-listing.test.mjs holds the standing to its sentence)`

<a id="MEMORY-16"></a>
### MEMORY-16: a definition may keep its memory as dated records

`memoryRecords: true` beside `memory: project` or `memory: local` asks for the memory to be kept as
records. An empty value or `false` asks for nothing and nothing is said. Any other value than `true`,
or `true` on a definition keeping no memory, is ignored and the turn says so. It adds no file, tool or
reach. A definition without it is told nothing of the format, and `/memory show` and `/memory delete`
refuse its memory.

Where the memory is offered ([MEMORY-4](#MEMORY-4)), the sentence naming it is followed by fixed
words describing the format. They are the same whatever the file holds, and they are not added where
the memory is withheld, withdrawn or not read. The run reads and writes the file itself and applies
the dates itself: nothing filters what it reads, and nothing enforces that it only adds.

A record starts at a line of its own, and what follows it is its text:

```
<!-- record valid_from=2026-01-01 invalid_at=2026-06-01 supersedes=2 -->
```

`valid_from` is required. `invalid_at` is the first date the record no longer holds on and has to be
later than `valid_from`. `supersedes` is the number of an earlier record. Dates are `YYYY-MM-DD`
days the calendar holds. A record's number is which record line of the file starts it, counting
from 1, so no record's text is read to make one. A line `<!-- deleted id=N -->` marks record N
deleted and ends the record above it.

A record holds on a date where it is not deleted, the date is inside its interval, and no record
that is not deleted and supersedes it has started by that date. A record stays superseded after
the one superseding it ends.

Text before the first record line, or after a deletion line, belongs to no record. It has no dates
and always holds, so a memory written without records is kept as it is. A line starting `<!-- record`
or `<!-- deleted` that cannot be read takes no number, deletes nothing, is counted, and is kept as
text with the lines under it.

**Why the run is only told.** Selecting records for a run would mean the driver reading the memory
into what the run is given, which [MEMORY-4](#MEMORY-4) rules out, and a record tool would be a
tool [MEMORY-6](#MEMORY-6) says a memory does not add.

`verified-by: bravebot_agent::memory::only_an_offered_memory_kept_as_records_is_told_the_format`
`verified-by: bravebot_agent::memory::records::a_date_is_one_the_calendar_holds`
`verified-by: bravebot_agent::memory::records::a_memory_with_no_record_lines_is_one_note`
`verified-by: bravebot_agent::memory::records::a_date_selects_the_records_holding_on_it`
`verified-by: bravebot_agent::memory::records::a_replacement_that_ends_leaves_the_record_replaced_and_a_deleted_one_replaces_nothing`
`verified-by: bravebot_agent::memory::records::a_line_that_cannot_be_read_is_kept_as_text`
`verified-by: bravebot_agent::agents::a_definition_keeps_records_only_beside_a_memory`
`verified-by: bravebot_agent::turn::a_run_under_a_definition_keeping_records_is_told_the_format`

<a id="MEMORY-17"></a>
### MEMORY-17: a person may read a record memory as of a date and delete a record

`/memory show <name>` writes the records holding today, and with `--as-of <date>` those holding on
that date, followed by the text that belongs to no record. It is for the person: it is drawn in the
transcript and is no part of the conversation. The date is today's in UTC.

`/memory delete <name> <number>` shows that record's text and asks. On a yes it adds the deletion
line at the end of the file and changes no other byte, so the text stays in the file. The file is
read again after the answer, and nothing is written unless the record of that number is the one that
was shown. The write goes through the gates of any file write ([MEMORY-5](#MEMORY-5) among them),
is recorded in the audit trail, and leaves no rewind point, in the session or in its record, since
rewinding to one would put the file back without the line. An incognito session deletes too, since the file is the project's own
and not the state directory [MEMORY-15](#MEMORY-15) keeps a withdrawal in.

Both parse the file only where the standing of [MEMORY-4](#MEMORY-4) is that a file is kept, and
only where the bytes read are trusted, so the records are read from trusted content. A memory that is
withheld, withdrawn or not read is not parsed and the command says where it stands. A definition
that does not keep records, and a `deny` rule covering the file, refuse it too. Only the typed line
names the definition, the date and the number ([CMD-1](commands.md#CMD-1)). Nothing in a record
selects any of them.

The desktop has neither command.

`verified-by: bravebot_agent::memory::records::a_memory_a_run_would_not_be_offered_is_not_parsed`
`verified-by: bravebot_agent::memory::records::a_memory_that_is_a_link_is_not_parsed`
`verified-by: bravebot_agent::memory::records::a_memory_with_a_distrusted_other_name_is_not_parsed`
`verified-by: bravebot_agent::memory::records::a_memory_kept_as_text_or_denied_is_left_alone`
`verified-by: bravebot_agent::memory::records::a_deletion_adds_one_line_and_keeps_the_text`
`verified-by: bravebot_agent::memory::records::a_record_changed_since_it_was_shown_is_not_deleted`
`verified-by: bravebot_agent::incognito::a_record_is_deleted_in_an_incognito_session`
`verified-by: bravebot_tui::app::tests::instructions::the_memory_command_shows_the_records_holding_on_a_date`
`verified-by: bravebot_tui::app::tests::instructions::the_memory_command_deletes_a_record_only_on_a_yes`
`verified-by: bravebot_tui::app::tests::instructions::the_memory_command_lists_and_takes_withdraw_and_restore`
`verified-by: bravebot_tui::confirm::grants::a_record_deletion_prompt_shows_the_record_and_that_its_text_stays`
`verified-by: bravebot_tui::confirm::a_record_deletion_takes_no_yes_before_every_row_of_the_record_is_drawn`
`verified-by: bravebot_tui::confirm::a_record_with_no_text_says_so_and_takes_a_yes`

## Open questions

- **Whether a memory may live in the person's own directory.** `memory: user` needs a run to write
  into `~/.bravebot` without a person opening it, which no tool does. It also needs a record of what
  that write did, which the map does not keep there ([TRUST-11](trust-map.md#TRUST-11)). Both are
  new, and until they exist `user` keeps nothing ([MEMORY-2](#MEMORY-2)).

## Known costs

- **A checkout a person vouched for can hold a memory for any name.** A file at
  `.bravebot/memory/<name>.md` there is the memory of any definition of that name, including one in
  the person's own directory, as a checked-in `AGENTS.md` is that project's instructions. The run
  reads it as it reads any file there, and it decides nothing about what the run may reach
  ([MEMORY-6](#MEMORY-6)), which is the bound a definition's body has too.

- **Records are what was written, not what is checked.** A run, or a program that writes where the
  map cannot see, can edit an earlier record, change its dates, or add or remove a line, which also
  renumbers the records after it. `/memory show` then reports what the file says. A deletion is bound
  to the record that was shown, so a change made while the question is open is refused.

- **A program writes a memory where the map cannot see.** [trust-map.md](trust-map.md) records this
  for every file: a `git pull`, an editor, or a program a run was let start, `curl -o` to the
  memory's path among them, puts bytes there that are read as trusted wherever the path is. What a
  memory adds is that every run under its definition is told to read it. A checked-in `AGENTS.md`
  carries the same cost and is put in every turn's prompt. A checkout moved or cloned afresh starts
  without the record [MEMORY-5](#MEMORY-5) keeps.

- **Keeping quarantined content in a memory costs the memory.** Passing a fetched page on by
  reference, or a processor's reading of a file nobody vouched for, asks before it is written, and
  after a yes the memory is withheld until a write that leaves it trusted replaces it, or a person
  shown it says yes or names it ([MEMORY-5](#MEMORY-5)). Deleting it empties it and does not put it back. What
  the run writes in its own words after such a read is trusted and asks nothing.

- **A memory is one read away.** Claude Code puts the head of one in the prompt. Here a run that
  does not read it works without it, and each run that does spends a round on it.

- **A memory is per checkout.** Two clones of one project keep two, and a definition in the
  person's own directory keeps one in each project it runs in. It is also a file `git status` shows
  until the person ignores it or commits it.

- **A rename is a new definition.** The memory is named after the definition's name, so a file
  whose `name:` changes starts with no memory, and the old one stays where it was.

- **A `reader` or a `checker` has no tool that keeps its memory.** It reads one something else
  wrote, and changing it takes a definition of a kind that writes ([MEMORY-6](#MEMORY-6)).

- **A bot cannot arrange a later turn of its own.** Every turn in its conversation is addressed
  ([MEMORY-10](#MEMORY-10)), and an addressed run is offered neither a later look nor a watch
  ([ADDRESS-8](addressing-a-definition.md#ADDRESS-8)). A watch the person arms still fires.

- **A bot is on offer to every planner in every project**, as any definition in the person's own
  directory is ([INSTR-1](instructions.md#INSTR-1)). A planner may spawn one as a delegate in a
  folder the person never sent it to, where its memory is whichever that checkout keeps. Whether a
  definition may say it is meant only to be addressed is an open question in
  [addressing-a-definition.md](addressing-a-definition.md).

- **A vouched checkout can take over what a bot is for.** A definition of the bot's name there
  replaces its body and its `memory:` key, as [DELEGATE-20](delegation.md#DELEGATE-20) lets any
  project do, and cannot widen what it may reach.

- **A bot's session resumed in the terminal runs as the session's own.** The record does not keep
  which definition answered ([addressing-a-definition.md](addressing-a-definition.md)), so the
  terminal does not address it, and the turns there hold the session's reach.

- **Using Claude Code alongside keeps two memories.** Its `.claude/agent-memory/` is not read here,
  and this program's memory is not read there.
