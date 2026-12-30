---
sidebar_position: 3
title: Delegate definitions
description: Define delegates with standing instructions, tool and model limits, persistent memory, isolated checkouts, definition precedence and trust.
---

# Delegate definitions

A delegate is a second agent with its own context: it does a sub-task and hands back one report, so
the reading it did stays with it. Three kinds come with bravebot (`reader`, `checker` and `worker`),
and a definition is one more, written down rather than compiled in.

Put one in `~/.bravebot/agents/<name>.md` and it is available in every project; put it in
`<workspace>/.bravebot/agents/<name>.md` and it belongs to that project.

Making a bot in the desktop app writes a definition to `~/.bravebot/agents/<name>.md`. It is a
`worker` with `memory: project` that names no tools, so it keeps the session's reach. The
description is the first line of the bot's purpose that is not blank, and the body is the whole
purpose. The name is the bot's slug, or the slug with a number after it where another definition
already has the name. An existing file is never written over. A model that is not one line, or a
purpose with no line that is not blank, is refused and no bot is made. Editing the bot's purpose or
model in the app rewrites the description, the body and the model of that file and leaves every
other line as it is, so a `tools` line you added stays. Every turn in the bot's conversation,
including the one the app sends after a compaction and the one a watch you armed fires, is
addressed to that definition, as if you had typed `/agent <name>` for it. The bot's memory is the
definition's own, `.bravebot/memory/<name>.md` in the bot's folder.

A bot's face is chosen in a popover that the edit button on the face opens, in the create dialog and
in the bot's details panel. It offers eight shapes and eight colours, and **Randomize** picks both.
Each choice is saved as soon as you make it. A click outside the popover or Escape closes it and
keeps the choice.

Opening a bot opens its newest conversation in its own folder, or a new one
when it has none. A bot is sent into a project by summoning it there, as described next, and not by
choosing a project for its conversation. The bot's earlier conversations, in its own folder and in
projects, are listed on a page of their own, reached from the conversation's header.

A bot is brought into another chat by typing `@` and picking it from the list, where bots come
before files. The list leaves out archived bots and the bot whose conversation is open. That one message is addressed to the bot's definition and runs in the chat's folder,
a project or another bot's, so its memory there is `.bravebot/memory/<name>.md` in that folder. The
next message is answered as before. The reply is labelled with the bot's face and name, and the
bot's own conversation shows a **Replied to** card that opens it. The card is drawn beside the bot's conversation and nothing on it reaches the bot's turns. If the file is removed or no
longer loads, the bot runs nothing and says which definition it could not find. Editing the file by
hand is how you narrow the bot's tools.

The desktop's `@` list also shows, under Agents, every definition the chat can use whose name is
lowercase letters, digits and single hyphens, each with its description. Picking one addresses that
one message to it, as `/agent <name> <task>` does in the terminal. The next message goes to the
chat's planner again.

The agent control in the desktop's message box picks one of the same definitions for every turn of a
project chat, as `bravebot --agent <name>` does. Pick it before the first turn; after that it cannot
be changed. **Default** uses the agent saved with the chat, else the one your `agent` setting names,
else none.

The bot's details panel has a **Servers** choice for which of your [MCP servers](mcp-servers.md) the
bot may use. **Every connected server** removes the `mcpServers` line from the definition. **Only
these** writes a line naming the servers you tick, and a line with none ticked selects none. It
rewrites that line and leaves every other line as it was. The choice is read from the file each time
the panel opens, so a line you wrote by hand shows, and it applies from the bot's next turn, in a
conversation already open too. A server the line names that is not set up is shown ticked, so saving
keeps it. The choice cannot be changed here for a definition whose kind is not `worker`, or whose line
declares a server inline: the panel says so, and you edit the file. Where the definition has a `tools`
line, **Every connected server** is not offered, since removing the `mcpServers` line would leave the
bot no server. When your servers cannot be listed, the panel says so and offers no change.

Bots made before definitions existed keep working as they
did until they are opened. Opening one gives it a definition, and when its first turn ends the app
asks it to carry what still holds of its old notes, `.bravebot-ui/bots/<slug>.md`, into its new
memory. Those notes count as untrusted, so you are asked before the bot reads them.

```markdown
---
name: rule-reviewer
description: Checks a diff against the rule in docs/development/reviewing-for-the-rule.md. Use before asking anyone to review a label change.
kind: reader
model: haiku
tools: read_file, list_files
---

Read the diff and the four shapes a violation takes. Report the shape and the file, or say none.
```

The planner can then ask for a `rule-reviewer` the way it asks for a `reader`, and what that
delegate is told about itself is the body of your file. Without one, the standing part of the
instruction, the part that is the same every run, has nowhere to live: it has to be written into
the task afresh every time.

You can also run one yourself, without the planner choosing it:
[`/agent rule-reviewer check this branch`](../reference/commands.md#agent-name-task). That is a turn
of your own under the definition's body, model and narrowing rather than a delegate, so it can still
ask you questions and what it reads stays in the conversation.

To address every turn of a session to it, start the session with
[`bravebot --agent rule-reviewer`](../reference/cli.md#--agent-name). That includes `/loop` ticks
and `/goal` rounds, and `/agent other <task>` still addresses another definition for one turn.
`bravebot --agent rule-reviewer -p "check this branch"` does the same for one run. A one-shot run
does not ask whether to trust the checkout, so it reads only the definitions in
`~/.bravebot/agents`.

A terminal session that works under a definition notes, when it opens or resumes, the three newest
turns in the project's other sessions that were addressed to that definition for one turn alone. Each
note gives the session's title, how long ago it was asked and the start of the reply, and one more
note counts the rest. A fork does not list the turns it copied.

## Definitions for one run

[`bravebot --agents <json|path>`](../reference/cli.md#--agents-jsonpath) gives definitions on the
command line, without writing a file. They take the keys below, with the body as `prompt`.

## The keys

| Key | Required | Meaning |
|---|---|---|
| `name` | yes | what the planner names to select it |
| `description` | yes | what the planner decides from, so say *when* to use it rather than what it does |
| `kind` | yes | `reader`, `checker` or `worker` |
| `model` | no | the model this delegate runs on (`haiku`, `sonnet`, `opus`, a key of [`modelNames`](configuration.md#modelnames), or an explicit model identifier); absent or `inherit` means the spawning turn's. A `spawn_agent` call's `model` overrides it ([A delegate's model and effort](../reference/tools.md#a-delegates-model-and-effort)) |
| `effort` | no | how hard that model is asked to think (`low`, `medium`, `high`, `xhigh` or `max`); absent, empty or `inherit` means the spawning turn's level. A `spawn_agent` call's `effort` overrides it ([A delegate's model and effort](../reference/tools.md#a-delegates-model-and-effort)) |
| `tools` | no | fewer tools than the kind's; absent means the kind's own |
| `writes` | no | the files a `worker` may write, as the patterns an `Edit(...)` rule takes (`docs/**, README.md`); anything else is refused, and a deny rule still applies inside them. Absent means any file, and an empty line none. It holds a redirection but not a program the delegate runs, so leave `run` out of `tools` to keep source out of reach, and a turn started with `/agent` is your own and is not held to it. Name `.bravebot/memory/**` if it keeps a memory |
| `skills` | no | the [skills](skills.md) this delegate is offered, out of the ones the turn found; absent means all of them, and an empty line none |
| `spawns` | no | the delegates this one may start with `spawn_agent`, by name, out of the three kinds and your definitions; absent means all of them, and an empty line none |
| `mcpServers` | no | the [MCP servers](mcp-servers.md) a `worker` calls, by alias, out of the ones the turn may; absent means all of them unless `tools` is written, and an empty line none |
| `rounds` | no | how many rounds of tools this delegate may take before it has to answer, up to its kind's ceiling; absent or empty means the kind's own |
| `budget` | no | the most tokens this delegate may spend before it has to answer, as `500000`, `500k` or `2m`; absent or empty means none, and only its rounds bound it |
| `memory` | no | `project` or `local` keeps [a memory](#memory), a file its runs read and write themselves; absent or empty means none |
| `isolation` | no | `checkout` or `worktree` gives each of its delegates [a checkout of its own](#a-checkout-of-its-own) to work in; absent or empty means none |
| `validate` | no | one command line that [checks a delegate's work](#checking-a-delegates-work); read only from your own directory, and only for a `worker` with `isolation: checkout` |
| `repairs` | no | how many times a failed `validate` line sends the delegate back, 0 to 5; absent or empty means 2 |
| `mode` | no | who may start it: `primary` for you only (`/agent`, `--agent`, the `agent` setting, `@`), `subagent` for a planner only (`spawn_agent`), or `all`; absent means `all`. Any other word means the file is not loaded, and a project's file cannot restore a use your own file of the same name took away |
| body | no | the standing instruction |

Keys other than these are ignored rather than refused, so a definition written for another agent
loads here too. That includes another agent's bound, `maxTurns` or `steps`: a definition ported
with one runs at its kind's own limit until you add a `rounds` line.

Ignored is not silent. `bravebot doctor` names, one line per definition, each key a definition declares
that bravebot does not read. A definition that declares `disallowedTools` or `permissionMode` (in any
spelling that differs only in case, hyphens and underscores) is also named in the session, because
another agent reads those as restrictions and bravebot does not: its delegate is not restricted by
them. The notice names the key and never its value. Use a `tools` line to name the tools the delegate
may call, and its `kind` decides whether it may run programs or write files.

**`model` chooses what the delegate runs on.** A tier alias (`haiku`, `sonnet`, `opus`) or an
explicit model identifier resolves through configuration the way any named model does. This lets a
high-volume delegate like a build checker run on a cheap model rather than spending the turn's model
on reading thousands of lines of logs, while a refactoring worker can select a stronger model. Where
`model` is omitted, the delegate inherits the model of the turn that spawned it. Where the named
model needs a sign-in you have not made, the delegate does not run and says so, rather than falling
back to the turn's model, so an intended cost control cannot be silently bypassed. A delegate
answered by a different model than the one named says so, so a misspelt name is not silent.

**`effort` chooses how hard that model is asked to think.** It takes the same five words as
[`/effort`](effort.md): `low`, `medium`, `high`, `xhigh`
and `max`. A checker that greps logs can ask for `low` while a worker doing a refactor asks for
`high`, whatever the session is set to. Where `effort` is omitted the delegate asks for the level
the turn that spawned it runs at, so a level you chose with `/effort` reaches your delegates. The key
reaches a delegate the planner spawns; running a definition yourself with `/agent` or `@` is a turn of
your own and keeps the session's level, as it keeps the session's model choice. A word
naming none of the five levels leaves the definition loading without one, and the turn says so:

```
~/.bravebot/agents/eager.md asks for effort highest, which is none of low, medium, high, xhigh, max, so its delegate keeps the effort of the turn that spawns it
```

A model that does not read a level has the field refused and the request made again without it, as it is for the level a session asks for. `inherit`, or no line at all, means the level of the turn that spawned the delegate.

**`kind` picks what the delegate may do, and your file never describes it.** A `reader` reads,
lists and searches; a `checker` also runs programs and asks a language server; a `worker` also
writes files and calls the tools of the [MCP servers](mcp-servers.md) the turn that spawned it may.
Each still asks you before every write, every command it runs and every call to a server's tool:
delegating saves the agent context, never an approval.

**`tools` can only take things away.** It names a subset of what the kind already reaches, and a
tool the kind does not reach is one the delegate is started without. There is no spelling of it
that adds a capability, including `*`, which is read as a tool name matching nothing rather than as
"all of them". That is the deliberate difference from tools where the same key *is* the permission
list: a file in a repository you cloned cannot hand an agent a shell it was never granted. A call the
delegate makes to a tool the line leaves out is refused with
`error: the <kind> delegate may not call <name>; it can call the other tools it was given.` and runs
nothing, including a tool that shares what it reaches with one the line names, such as `list_files`
beside `read_file`. A server's tools are not held to the line.

**`spawns` chooses which delegates this one may start.** Name definitions or kinds on one line or
as a list: a coordinator written `spawns: reader, checker` is offered those two by `spawn_agent`, is
refused a `worker`, and the delegates it starts are held to the same list. Absent, it may start any
the turn resolved; an empty line, none. The list only takes names away, so a later file of the same
name can shorten it and cannot lengthen it. A turn you start with `/agent` is held to it too. What
`spawn_agent` offers is that list met with the kinds the delegate itself can reach: a `checker`
is not offered the `worker` whatever the list says, since it could only start one without writing.
A list naming only kinds the delegate cannot reach is offered as written. A name
no definition goes by picks nothing, and the turn says so:

```
~/.bravebot/agents/coordinator.md names a delegate this session did not resolve, so its delegate may not start it: reviwer
```

**`mcpServers` chooses which servers a `worker` calls.** Name them by the alias you gave each in
`~/.bravebot/mcp.json`, on one line or as a list. The delegate calls those, where the turn that
spawned it may, and no others. A server's tools are not bravebot's, so no `tools` line names one:
a `worker` whose definition has a `tools` line and no `mcpServers` line calls no server, and one
with neither line calls every server the turn may. A `reader` or a `checker` calls none whatever it
names. A name no server goes by picks nothing, and the turn says so:

```
~/.bravebot/agents/forecaster.md names an MCP server this session did not reach, so its delegate runs without it: wether
```

Another agent's definition may describe a server inline under the same key. That starts nothing,
since servers are declared in `~/.bravebot/mcp.json` alone: the definition calls no server, and the
turn says so without repeating the entry, which may hold a secret.

That includes `spawn_agent`, the tool a delegate starts delegates of its own with. A definition
that names its tools and leaves it out, like `rule-reviewer` above, does its work itself and hands
none of it on. Name `spawn_agent` in the list if it should be able to.

Name bravebot's own tools here. A definition ported from another agent usually names that agent's
(`Read`, `Grep`, `Bash(...)`), and none of those is a tool here, so the delegate starts with no
tools at all. It says which names it dropped, so the fix is to rename them.

**`skills` chooses which of your skills the delegate is told about.** A delegate given one job needs
the skill for that job, not the whole list the turn found. Name them the way `tools` names tools, on
one line or as a list. The delegate is listed those and can load no others. A name only picks
from skills the turn already found, so it cannot load a skill from a directory you did not vouch
for. A name no skill goes by picks nothing, and the turn says so:

```
~/.bravebot/agents/rule-reviewer.md names a skill this session did not find, so its delegate is offered without it: rule-reveiw
```

## Reports, rounds and budget

**A report comes with what the delegate actually did.** When a delegate finishes, stops or fails, the planner and you are told how many commands it ran and how many writes it made in the project, and how many it made in the session directory where it made any, counted by this program and not taken from the report. So a report that says the tests pass, from a delegate that ran nothing, reads as "it ran 0 commands". The count names no file, and says "in its own checkout" in place of "in the project" where the delegate worked in one. The session directory figure counts the delegate's file, download and picture writes there and not what a program it ran wrote there. Where the delegate had a scratch directory of its own, the notice also says it has been removed, so anything the next step needs must be in the report text or in a file in the project; the delegate is told the same in its own conversation.

**A report comes with how long the delegate ran.** The same notice says how long the delegate ran and how long the turn has run since your prompt, each in whole minutes, rounded down, with `under a minute` for less than one. A delegate that stopped or failed has them too. One whose thread was lost has no duration of its own, so only the turn's figure is said. The planner uses them to estimate how long more delegates will take. They are not a time of day, and the planner has no clock. The rounds a delegate made and the cause it ended for stay in the trail and are not told to the planner. `/status` shows the part of the session's time that nothing else accounts for as a share of the whole, which is where a long delegate run that made no model request shows up.

**`rounds` sets how long the delegate may work.** Nobody is watching a delegate, so each kind stops
one after a set number of rounds and makes it answer with what it has: 60 for a `reader`, 80 for a
`checker` and 120 for a `worker`. When a delegate reaches its bound, the planner and you are told in
the delegate's report how many rounds it spent and that it may not be finished. The same is said when
it spent the bound and then failed to answer, so the planner does not start the identical task again.

A round is one reply of the delegate with its tool calls, however many calls it holds. The delegate
is told that its rounds are bounded, and it is warned once before the last of them, when ten remain
(or one fewer than its bound, for a bound of ten or less). The warning gives the count left and asks
the delegate to leave the working tree consistent, by completing or aborting a rebase it has
started and committing or discarding its edits, and to answer with what is left. A delegate bound
to one round is not warned, and neither is a turn you run yourself.

**`budget` sets how many tokens the delegate may spend.** Every request counts the whole
conversation so far, so a budget buys a few dozen requests and not a few dozen thousand tokens of
reading. A delegate with a budget is told its tokens are bounded, and it is warned once, in the
request after the round at which it has spent four fifths of the budget or has less left than two
requests at its current context size cost. The warning asks it to leave the working tree
consistent and to answer with what it did and what is left. A turn you run yourself is not warned.

A definition written for a long job, a staged refactor say, can ask for more, up to its kind's
ceiling: 120 for a `reader`, 160 for a `checker` and 200 for a
`worker`, which is the bound on a one-shot run nobody is watching. Asking for more than that gives
the delegate the ceiling, and the turn says so:

```
~/.bravebot/agents/migrator.md asks for 500 rounds, more than the 200 a worker may make, so its delegate is given 200
```

The value is a whole number above zero. An empty line is the same as none. Anything else, `0` or
`lots` or `1.5`, means the file does not load, and the turn names it. The planner cannot set a
number of rounds when it starts a delegate: only the definition can.

**`budget` stops a delegate at a spend.** Rounds are a poor measure of cost, since one round can
send a large context. `budget` is a number of tokens, and a delegate that has spent it loses its
tools and answers with what it has. The planner and you are told the budget was spent and the work
may not be finished. A delegate that starts delegates of its own pays for them from its own budget:
the tokens its delegates spend count against it, and it gives them at most three quarters of what it
has not spent, so it keeps the rest for its own edits and report. The planner can lower a definition's budget for one call with the `budget`
field of [`spawn_agent`](../reference/tools.md#spawn_agent) and cannot raise it. The value is a count
of tokens above zero, so `0`, `lots` or `3 credits` means the file does not load and the turn names
it. A project definition of a name you defined keeps the lower of the two budgets.

`rounds` bounds the definition only when the planner starts it as a delegate. A turn you run
yourself with `/agent` is yours, and carries no bound, as any turn you are watching does.

A name may not open with `-`, may not contain a colon, which stays reserved for naming things
inside a namespace, and may not be `reader`, `checker` or `worker`: those belong to the kinds, so
that `reader` means the same thing in every project.

## Memory

A definition with `memory: project` or `memory: local` keeps notes from one run to the next, in one
file named after it: `.bravebot/memory/<name>.md` in the directory the session is working in. Each
run under it, a delegate the planner started or a turn you ran with `/agent`, is told where that
file is and reads it itself. Nothing puts the notes in its prompt.

```markdown
---
name: release-notes
description: Drafts the release notes for this branch. Use when asked what changed since the last tag.
kind: worker
memory: project
---

Keep the conventions the maintainers asked for in your memory, and follow them.
```

The run keeps the file up to date with the tools its kind already has, on the same terms as any
other file it writes. `memory` adds no tool, so a `reader` or a `checker` can read a memory
something else wrote and cannot change it.

`project` and `local` are the same file here: whether it is committed is up to you and your ignore
rules, and bravebot writes none. Any other value, `user` included, loads the definition keeping no
memory, and the turn says so:

```
~/.bravebot/agents/release-notes.md keeps no memory: its memory line says user, and only project and local keep one
```

A definition keeping a memory needs a name of lowercase letters and digits in runs joined by single
hyphens, at most 64 characters, since the file is named after it. A session in your home directory
keeps none, because the file would be inside `~/.bravebot`. The session says so once for all of
them, with the count and the cause, and tells you to start bravebot in a project directory to give
them a memory. In the terminal client, `/memory` names them.

**A memory is read on the [trust map](../security/trust.md)'s terms.** In a directory you did not
vouch for, the run is told its memory is withheld, and reading it is a quarantined read like any
other. Where a write leaves the file untrusted, because it passed on something from a page or a file
nobody vouched for, the path is recorded in `~/.bravebot/untrusted`, and later sessions withhold the
memory too. Saying yes when a read of it is quarantined, naming it with `@`, dropping or attaching
it, or a later write that leaves it trusted, takes it out of that record. A write that cannot be
recorded there is refused.

[`/memory`](../reference/commands.md#memory) lists each memory with its path and whether it is
withheld, without reading any of them.

### Records

Add `memoryRecords: true` beside the `memory` line to keep the memory as dated records, so that a
correction does not erase what was true before it:

```markdown
memory: project
memoryRecords: true
```

The run is told the format and writes records into the same file:

```markdown
<!-- record valid_from=2026-01-01 -->
The staging server listens on port 8000.
<!-- record valid_from=2026-03-01 supersedes=1 -->
The staging server listens on port 9000.
```

`valid_from` is the first date a record holds on. `invalid_at=<date>` is the first date it no longer
does, and `supersedes=<number>` replaces an earlier record from the new one's `valid_from`. Records
are numbered from 1 in the order they appear. A deleted record replaces nothing, so the record it
replaced holds again. Notes written before the first record or after a deletion line have no dates
and always hold.

[`/memory show` and `/memory delete`](../reference/commands.md#memory) read the records as of a date
and mark one deleted. bravebot does not filter what the run reads: the run sees the whole file and is
told to apply the dates itself, and nothing stops it, or a program it runs, from editing an earlier
record.

## A checkout of its own

A `checker` or `worker` definition with `isolation: checkout` has each of its delegates work in a
checkout bravebot makes for it under `~/.bravebot/checkouts`, holding the last commit of the
repository the session is in. Its writes land there and not in your working tree, and changes you
have not committed are not in it unless the planner's call carries them in, as described below. `worktree`, the value Claude Code reads, asks for the same thing.
The planner cannot start the delegate without one. Where the session is in bypass, a delegate in a checkout
is given the reach the session has outside the workspace, except the working directory and every other
checkout, which no path of its reaches and its programs are given no write in.

```markdown
---
name: migrator
description: Moves one module to the new API. Use for a staged refactor.
kind: worker
isolation: checkout
---
```

Any other value loads the definition working in your working tree, and the turn says so:

```
.bravebot/agents/migrator.md is loaded without a checkout: its isolation line says none, and only checkout and worktree ask for one
```

The planner can also ask for the changes in your working tree to be carried in, with
`isolation: checkout_with_changes` on the call, so a `checker` builds and tests what the planner
just wrote and not the last commit. A definition cannot ask for that: the call is what knows which
tree the session has. The files carried are the ones the session wrote and, where the session trusts
the whole working tree, the paths `git status` lists as changed. A file you deleted is deleted in the
checkout. A file a deny rule covers, a link, a file over 16 MiB and anything past 1,000 files or 64 MiB
is left as the commit has it. The delegate is told which files were carried, and the planner is told in
the answer to the call, along with any file that was left and why. Git in the checkout reports each
carried file as changed, so `apply_checkout` without `paths` and `/checkouts apply` ask about each of
them as well, whether or not the delegate changed it.

A `reader` is never given one, since it writes nothing, and the turn says that too. Where a
checkout cannot be made, as when the delegate starting it already works in one, the session keeps
no state directory or the working directory is not in a git repository, the delegate does not
start, and the planner is told why. A turn you run
yourself with `/agent` is yours, so it works in your working tree and says so. A delegate in a
checkout keeps no [memory](#memory), so a definition with both keeps its memory only in a `/agent`
turn, and bravebot says so when it loads the definition.

A checkout shares its branches, tags, remote-tracking refs and stash with your working tree and with
every other checkout, as any git worktree does. A `git fetch` a delegate runs in one moves
`origin/main` in your working tree too, and several fetching at once can fail. A `git stash pop` in
one can take an entry you stashed in your working tree. The planner and each delegate are told
this. Each delegate is told not to use `git stash`, and the planner is told not to ask one to and to
have the fetch done once rather than by each delegate.

A delegate in a checkout is not offered the `lsp` tool, because the session's language servers are
rooted at your working directory. The answer to the spawn says so.

A checkout holds tracked files only, so a delegate in one finds no installed dependencies and none
of the files your repository ignores. A [`checkout-made` hook](hooks.md#the-nine-moments) in your own
`hooks.json` runs a command of yours in each new checkout before its delegate starts, and is told
the checkout and your working directory so it can install and copy. A checkout it ran in is kept.

A checkout a delegate wrote in is kept, and the agent's reply names it by number with the paths the
delegate typed for what it wrote. The agent brings those files back with
[`apply_checkout`](../reference/tools.md#apply_checkout), and you are asked about each one, shown
the difference from your own file as it is now, whatever your trust settings say about that path.
Where the session has written that path in your working directory since the checkout was made, the
question says so. Bringing a file back is an ordinary write, so [`/undo`](../reference/commands.md#undo) puts your file
back. You can bring them back yourself with
[`/checkouts apply`](../reference/commands.md#checkouts-apply-n--remove-n), which asks the same
questions. A file a program wrote other than through a redirection is not found. A checkout stays
where it is until you remove it with
[`/checkouts remove`](../reference/commands.md#checkouts-apply-n--remove-n), and
[`/status`](../reference/commands.md#status) and `/checkouts` list each one the session has kept.

## Checking a delegate's work

A definition can name a command that decides whether its delegate's work is finished:

```markdown
---
name: builder
description: Makes a change and has it tested. Use for a fix that the tests can confirm.
kind: worker
isolation: checkout
validate: make test
repairs: 2
---

Make the change you are given.
```

When the delegate answers, bravebot runs the `validate` line in the delegate's checkout. It is a
command like any the delegate runs itself, so your [permission rules](configuration.md#permissions)
and the same confinement apply, and you are asked before it runs wherever you would be asked about a
`run`. It is not a [hook](hooks.md). Only its exit status decides what happens next. Nothing the
command printed and nothing the delegate reported is read to decide it.

The definition's `tools:` line does not apply to this command. A definition that leaves `run` out has
its `validate` line run all the same, and its delegate still cannot run a program itself.

- **It succeeds:** the delegate's work is finished.
- **It fails:** the delegate is sent back with the command's output as a reference, at most `repairs`
  times, within its own `rounds` and `budget`. Work that still fails is reported as incomplete.
- **It does not reach an exit status,** because you declined it, a rule refused it or it was stopped:
  it is not run again, and the work is reported as incomplete.

You and the planner are told how the validation ended. On the [task board](../reference/tools.md),
incomplete work is marked `stopped`, so no task that depends on it starts. The delegate's report is
held as a reference, so the planner does not read it directly.

When the work passes, a `checker` reviews it in the same checkout, on the task the planner gave the
delegate. It gets half of the delegate's token budget where there is one, it cannot write files or
start delegates, and a question it puts to the planner is not answered. Stopping the delegate stops
it too. Its report is also held as a reference, and it changes nothing: it does not send the
delegate back or mark the work incomplete. Where no checker can be started, for example because too
many delegates are already running, the delegate still runs on its whole budget and the planner is
told its work will not be reviewed.

`validate` and `repairs` are read only from `~/.bravebot/agents`. A project's or a plugin's
definition that writes them loads without them and says so. A `goal` beside `validate` is not used,
and a call that names a goal for such a delegate is refused. A
`validate` value that is not one line, or a `repairs` value outside 0 to 5, means the file does not
load.

## Which one wins

Your own directory is read first and the project second, so a project definition of the same name
replaces yours, which is the same "most specific wins" the trust map uses for paths. Two files in one
directory resolve by file name, so which is live is the same on every machine. A definition from a
[plugin](plugins.md) is the least specific source: a definition of the same name from your own
directory or a project replaces it whole.

**It wins about what the definition is for, and never about what it may do.** The project's file
takes over the description, the body, the model, the effort, the skills, the rounds and the memory, the rounds
held to the ceiling of the kind it is loaded as. The kind is the narrower of the two, and the `tools`, `spawns` and `mcpServers`
lists are met name by name, so a checkout you vouched for cannot turn a `reader` you wrote into a
`worker`, and cannot hand back a tool or a server your own lines took away. A checkout is met the
same way: either file asking gives one, so the project's can add one and cannot take yours away.
Vouching for a project is a decision about the project, not one about a name you had already
defined. The same holds for two files of one name in one directory, since which of those is live
is only a matter of file name. Whatever the later file asked for and did not get is said, with the
one that cut it down beside it:

```
.bravebot/agents/rule-reviewer.md does not widen ~/.bravebot/agents/rule-reviewer.md: it names kind worker and is loaded as a reader
```

## Trust

The same rule skills follow, for the same reason and with more riding on it:
`~/.bravebot/agents` is trusted because it is your own directory. A project's `.bravebot/agents` is
workspace content, read through the [trust map](../security/trust.md), so it loads when you vouched
for the directory and is left out when you did not:

```
2 delegate definitions in .bravebot/agents were not loaded: this directory is not trusted
```

Counted and never named, because a file in a project nobody vouched for can be given a name that
reads like an instruction. A definition that fails the gate is dropped entirely rather than
quarantined: an instruction is either followed or absent.

A project definition that a `deny` [rule](configuration.md#permissions) covers, under the name it was
found by or the file it links to, is not selectable, and you are told it was left out.

**A definition's body is the whole of what a second agent is told it is.** A skill's body is
guidance a turn may follow; this is more than that. Read one before you install it, the way you
would read the configuration file that picks your model.
