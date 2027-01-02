---
id: SERVERS
title: Declaring an MCP server
status: normative
governs:
  - crates/mcp/src/lib.rs
  - crates/mcp/src/protocol.rs
  - crates/mcp/src/stdio.rs
  - crates/mcp/src/http.rs
  - crates/config/src/mcp.rs
  - crates/config/src/managed.rs
  - crates/config/src/settings.rs
  - crates/config/src/import.rs
  - crates/cli/src/mcp.rs
  - crates/agent/src/servers.rs
  - crates/agent/src/servers/openshell.rs
  - crates/agent/src/servers/policy_view.rs
  - crates/agent/src/servers/runner.rs
  - crates/agent/src/plugin_servers.rs
  - crates/agent/src/images.rs
  - crates/core/src/capability.rs
  - crates/core/src/permissions.rs
  - crates/core/src/mcp_class.rs
  - crates/core/src/policy.rs
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
  - crates/agent/src/mcp.rs
  - crates/agent/src/server_events.rs
  - crates/tui/src/render/hint.rs
  - crates/agent/src/permission_mode.rs
  - crates/cli/src/plain.rs
  - crates/cli/src/main.rs
  - crates/tui/src/confirm.rs
  - crates/tui/src/confirm/mcp.rs
  - crates/tui/src/confirm/pinned.rs
  - crates/tui/src/status.rs
  - crates/tui/src/mcp_command.rs
  - crates/ui-bridge/src/connectors.rs
  - crates/ui-bridge/src/bridge.rs
  - crates/ui-bridge/src/turn.rs
  - ui/src/renderer/components/Connectors.tsx
  - ui/src/shared/connectors.ts
  - ui/scripts/connectors.test.mjs
documented-by:
  - docs/website/docs/customize/mcp-servers.md
  - docs/website/docs/customize/mcp/gmail.md
  - docs/website/docs/customize/mcp/calendar.md
  - docs/website/docs/customize/mcp/github.md
  - docs/website/docs/customize/managed-settings.md
---

## Scope

How a person says that a server exists, what that statement is trusted for, where the statement is
kept, and what is asked before a tool from one runs. The protocol itself, what a result is labelled
and why a stdio server is confined, is [mcp.md](mcp.md) and is unchanged here. This spec is the
surface that spec has none of.

## What exists today

Declaring a server is built, and so are starting one, offering its tools and calling one.
`bravebot mcp` writes `~/.bravebot/mcp.json`, asks the question that approves one, records the digest
it was asked about, writes and takes out the request in the settings file `-s` names, lists what is
declared, and forgets a project's standing answers ([SERVERS-1](#SERVERS-1),
[SERVERS-2](#SERVERS-2), [SERVERS-3](#SERVERS-3), [SERVERS-5](#SERVERS-5), and the `list` half of
[SERVERS-14](#SERVERS-14)). `doctor` names a settings layer that tries to declare one. `mcp list`,
`mcp get`, `doctor` and `/mcp list` also show the servers that installed plugins carry
([SERVERS-27](#SERVERS-27)).

The machine's managed layer can keep a server from starting, by the host its url names or the
command it runs, and can add none. An allow list starts only what it names, a deny entry wins over
it, and neither names an alias. A session starts no server the layer refuses, in any mode, and says
which file refused it and why; `list` and `get` say the same beside the approval, and `doctor`
names each list among what the layer pins ([SERVERS-12](#SERVERS-12)).

A session reads the aliases its checkout requests ([SERVERS-2](#SERVERS-2)), resolves each against
those declarations, and puts the three-answer question to the person where no answer of theirs
covers it, naming a runner and an unpinned package as it does ([SERVERS-4](#SERVERS-4),
[SERVERS-6](#SERVERS-6)). An approved stdio server is started confined, holding the variables it
names and no others, and an HTTP one is reached through the egress gate, where a hop off its
declaration is put to the person rather than followed ([SERVERS-10](#SERVERS-10),
[SERVERS-11](#SERVERS-11)). Each server started completes its
handshake and is held, with a grant naming it, for as long as the session runs
([SERVERS-9](#SERVERS-9)). The session's display names what it started, and how
each one's tools stand ([SERVERS-14](#SERVERS-14)). `bravebot-agent` starts a server, offers its
tools and calls them, on `crates/mcp/`. The two questions put while servers start, whether to use
one and whether one moved, go to an asker the front end supplies; `bravebot-cli` supplies the
terminal.

A server that declared prompts in its handshake has them listed with its tools, and they are rows
of the list a slash opens in the terminal client. A person runs one by typing its word at the start
of a line, which is a prompt like any other and whose turn fetches the server's text
([MCP-10](mcp.md#MCP-10), [MCP-11](mcp.md#MCP-11)). Nothing about them is in the list a person
vouches for.

At the first turn a person asks for, each started server's list of tools is put to them as the
client drew it, every description whole and behind the margin, and nothing of the list reaches the
planner until they say yes ([SERVERS-8](#SERVERS-8)). A yes offers each tool under the alias for the session
and records nothing, so a later session asks again. Each call is then put to them with three answers, after any permission
rule naming the server or the tool ([SERVERS-7](#SERVERS-7)). Bypassing answers both questions and
records neither ([SERVERS-13](#SERVERS-13)). A declaration can say that every call to its server is
asked about whatever a rule, an earlier answer or the mode says, and that no answer to one lasts
([SERVERS-21](#SERVERS-21)). A declaration can also ask that each call be sent the number of the
run that makes it, in the call's `_meta` field ([SERVERS-31](#SERVERS-31)). A stdio server the person approved may also ask the person for input
while a call waits, as a form the person fills or dismisses, in the terminal clients
([SERVERS-28](#SERVERS-28)). A stdio server whose declaration lists senders may also leave events,
which are held as quarantined text, said to the person as an alias and a count and read only when
they ask or a rule they wrote names the server and a fixed question ([SERVERS-29](#SERVERS-29)).

The desktop application starts a session's servers on its first turn or its first plan run
([MANIFEST-15](manifest.md#MANIFEST-15)), whichever comes first and after the person has said
whether the directory is trusted, on the same road as the terminal. It puts the server question, the
tool list, each call and a moved server to the window as cards, each with the answers the terminal
offers ([SERVERS-4](#SERVERS-4), [SERVERS-8](#SERVERS-8), [SERVERS-7](#SERVERS-7),
[SERVERS-11](#SERVERS-11)), and holds what it started until the session closes
([SERVERS-9](#SERVERS-9)).

Issue #83 is where the unwired client was written down, and it names the four things wiring needs
decided first: where a server is declared, what a name and an argv is trusted for, how the untrusted
label [mcp.md](mcp.md) puts on a result reaches a slot, and whether servers are confined. Every
clause below answers one of them. Whether a server's description reaches the planner at all was
settled there too: the person vouches for the tool list after the handshake, every session.

Every clause names the tests that pin it. Where a built clause has an unbuilt half, the clause says
which, and that sentence is what keeps a reader from taking the present tense as a claim about the
current build.

## The parity target

What Claude Code offers, as the list this spec is measured against. Three rows in bold are where
parity is refused on purpose. One row in italics is where the behaviour is adopted and the storage
is not, and [the divergence](#the-one-place-this-diverges-from-claude-code) says why.

| | Claude Code | This spec |
|---|---|---|
| Declaration file | `.mcp.json` at the repo root, or user scope | `~/.bravebot/mcp.json`, the person's own directory only |
| A file in the checkout may declare a server | yes, argv included | **no**, an alias may be requested and nothing more |
| Scopes | local, project, user | home declares; a checkout or the home layer requests, in the file `-s` names; a machine-level layer removes |
| Prompt when a server is first reachable | three answers: use it, use it and all future servers in this project, continue without it | same three answers, same meanings |
| Prompt on every tool call | three answers: yes, yes and stop asking for this tool here, no | same three answers, same meanings, and only yes and no for a server declared to ask every call ([SERVERS-21](#SERVERS-21)) |
| *Where "stop asking" is recorded* | *`.claude/settings.local.json`, inside the checkout* | *the state directory, keyed by the project path* |
| Adding one from the command line | `claude mcp add [-s <scope>]` | `bravebot mcp add [-s <scope>]`, and the typing is not the approval; the scope says where the request goes, and the declaration is in one place whatever it says |
| Re-approval when the declaration changes | not on argv change | **yes**, an approval binds to a digest |
| Environment reaching the server | the whole process environment, plus `env` | the named variables and the values `env` stores, and nothing else |
| A value given at `add` | `-e NAME=value`, stored in the declaration | the same, stored in `~/.bravebot/mcp.json`, and shown by its name and never as itself, or as the file it may read where it names one |
| Unpinned command (`npx -y pkg@latest`) | run as written, silently | named at the prompt as code that differs per run |
| Tool names | as the server reports them | namespaced by the local alias; a server's own words are never an identifier |
| Tool descriptions | into the planner's context as trusted text | untrusted until a person vouches for the list they are on, and marked |
| Prompts a server offers | `/mcp__<server>__<prompt>` commands, whose text enters the conversation as the person's message | rows after a slash, `/mcp__<alias>__<word> name=value`, sent as the line it is; the text is untrusted and private and the planner is given a reference to it ([MCP-10](mcp.md#MCP-10), [MCP-11](mcp.md#MCP-11)) |
| Confinement of a stdio server | none | required already by [MCP-3](mcp.md#MCP-3) |
| A remote server | fetched directly | an egress destination, and the host is approved |
| A mode that skips the prompts | `--dangerously-skip-permissions` | [SERVERS-13](#SERVERS-13), and it skips prompts only |
| An administrator's server lists | `allowedMcpServers` and `deniedMcpServers`, by name, command or url; a managed file may also add servers | `mcp.allow` and `mcp.deny`, by host or command; **no** name form, and the managed layer adds nothing |

## Why a settings layer cannot declare a server

[BACKEND-1](backends.md#BACKEND-1) is the obstacle, and it is right. A settings file may name which
region, which profile, which host, which model, and what to add to a request. Then: "Nothing in a
settings file grants a capability or vouches for a path. None of them names a command to run." A
stdio server declaration is a command to run. The clause's own reasoning says why that is not a
detail to amend around: these files are read before anything runs and are the easiest thing on the
machine to write to, so a capability granted from one is a capability granted by whatever last
edited it.

There is a second reason, and it is the one that decides the shape rather than merely forbidding the
easy road. **The agent can write files inside the workspace.** That is its job. A file in the
workspace that could declare an argv would therefore be a path from an ordinary tool call to
arbitrary execution, and the write that took it would look like any other edit.
`.bravebot/settings.local.json` is inside the workspace whatever an ignore file says about it, so
being uncommitted buys nothing here: the threat is not a teammate's checkout, it is this program's
own write gate.

So a declaration carrying an argv lives in the person's own directory and nowhere a session can
reach. What a checkout keeps is the half that is useful and grants nothing: the alias of a server it
expects, which resolves against what the person already declared, or resolves to nothing.

## The one place this diverges from Claude Code

The gates below are Claude Code's, deliberately: the same three answers at the same two moments,
with the same meanings, because that shape is well understood and a person moving between the two
tools should not have to learn a second one.

What is not adopted is **where the standing answer is written.** Claude Code records
`enabledMcpjsonServers` in `.claude/settings.local.json`, inside the checkout. Here the equivalent
record goes in the state directory, keyed by the project's path.

The reason is the confused deputy. A write into the workspace is an effect this agent can ask for,
and writes are gated one at a time. A person approving "write `.bravebot/settings.local.json`" is
answering a question about a file, and if that file's contents are a grant then the answer they gave
was to a different question than the one that mattered. Where a permission rule already allows
writes under the workspace, which is an ordinary thing to configure, there is no question at all.
Recording it outside every directory a session can write closes that without changing a single thing
a person sees.

The cost is real and worth stating: the record no longer travels with the checkout, so a second
machine asks again, and a deliberate `rm -rf` of the workspace no longer forgets the answer.
`bravebot mcp forget <path>` is how a person drops it instead.

## The command line

```
bravebot mcp add <alias> [-s <scope>] [-e|--env <name>[=<value>]...]... [--dir <path>] [--startup-timeout <seconds>] [--tool-timeout <seconds>] [--ask-every-call] [--choice <tool>:<argument>]... [--event-sender <name>]... [--stdio] -- <program> [args...]
bravebot mcp add <alias> [-s <scope>] [--startup-timeout <seconds>] [--tool-timeout <seconds>] [--ask-every-call] [--bearer-env <name>] [--header-env <header>=<name>...] --http <url>
bravebot mcp get <alias>
bravebot mcp list
bravebot mcp approve <alias>
bravebot mcp enable <alias> [-s <scope>]
bravebot mcp disable <alias> [-s <scope>]
bravebot mcp remove <alias>
bravebot mcp forget [path]
```

`add` writes a declaration and then asks, and a yes also requests the server. `approve` is the same
question for a declaration that is already written, which is what a checkout's request and a
changed digest both produce. `enable` requests a declared server, asking first where it is not
approved, and `disable` takes the request out ([SERVERS-2](#SERVERS-2)). `-s` names the file a
request goes in, as Claude Code's `-s` names where its declaration goes: `local`, the default, is
`.bravebot/settings.local.json` in the current directory, `project` is `.bravebot/settings.json`
there, and `user` is `~/.bravebot/settings.json`, which every session reads. `get` shows
one declaration in full, including its digest and the variables it will receive. `list` says, per
alias, the transport, whether it is approved and the digest, which file here requested it, whether a
session started here holds a grant to call it, and what is answered about it here; `doctor` says
the same ([SERVERS-14](#SERVERS-14)). Both also list the servers an installed plugin carries, which
`mcp.json` does not declare. `remove` deletes the declaration and its approval together,
because an approval outliving its declaration is a digest nothing resolves. `forget` drops the
standing answers recorded for a project, defaulting to this one.

A bare `--` takes the program and its arguments after it, as argv and never as a line, and every
word after it is the server's, a flag of bravebot's included. `--stdio --` is the same and may be
written instead. Nothing here compiles shell syntax: that is
[tools/command-line.md](tools/command-line.md)'s road, for a line a planner wrote, and a server is a
program a person named. `-e` or `--env` gives the server a variable
([SERVERS-10](#SERVERS-10)): `NAME=value` stores the value, and a name alone is read from the
environment at launch. It takes the words up to the next flag, as Claude Code's does, and may be
given more than once. A program given by a bare name has `PATH` named for it where none was stored;
`--dir <path>` is the directory it runs in, written into the file as the absolute path it resolves
to. A directory git would open a repository from is refused, as [SERVERS-10](#SERVERS-10) says.
`--startup-timeout <seconds>` and `--tool-timeout <seconds>` bound the handshake and each call, on
either transport ([SERVERS-15](#SERVERS-15)). `--ask-every-call` takes no value and says every call
to the server is asked about, on either transport ([SERVERS-21](#SERVERS-21)). `--send-delegate-number` takes no value and says each
call is sent the number of the run that makes it, on either transport ([SERVERS-31](#SERVERS-31)). `--choice
<tool>:<argument>` names an argument of one tool that a choice may fill, is given once for each
pair, and takes a program that is also given `--ask-every-call` ([SERVERS-22](#SERVERS-22)).
`--event-sender <name>` names a sender whose events the server may leave, is given once for each
sender, and takes a program ([SERVERS-29](#SERVERS-29)).

`forget` takes one path at most, and the current directory without one. The path is read with its
links followed, as answer 2 recorded it, and one that no longer resolves, a deleted checkout's, is
taken as typed and made absolute. It drops that project from `mcp-projects` and every standing
answer about a tool in it from `mcp-tools`, says a line for each answer it dropped or that nothing
was recorded, and leaves every other project's as it was. An incognito session writes nothing, so
`forget` is refused there.

### Coming from Claude Code

| Claude Code | Here | Note |
|---|---|---|
| `claude mcp add weather -- npx -y @dangahagan/weather-mcp@latest` | `bravebot mcp add weather -- npx -y @dangahagan/weather-mcp@latest` | The same line. It declares `PATH` for `npx`, and the question shows it. |
| `claude mcp add my-server -e API_KEY=xxx -- npx my-mcp-server` | the same line | The value is stored in `~/.bravebot/mcp.json` and shown as `API_KEY (stored)`, never as itself. |
| `claude mcp add brave-search -e BRAVE_API_KEY_FILE=/path/to/key -- npx -y @brave/brave-search-mcp-server` | the same line | The value is stored in `~/.bravebot/mcp.json`. The key file it names is one the server may read, and the question shows it as `may read`. |
| `claude mcp add gmail -e WORKSPACE_FEATURE_OVERRIDES=... -- node ~/google-workspace-mcp/dist/index.js` | `bravebot mcp add gmail -e GEMINI_CLI_WORKSPACE_FORCE_FILE_STORAGE=true -e WORKSPACE_FEATURE_OVERRIDES=... -e BROWSER=www-browser --dir ~/google-workspace-mcp -- node ~/google-workspace-mcp/dist/index.js` | Google's Workspace server. Claude Code runs it with the person's `HOME`. Here `HOME` is the server's own ([SERVERS-10](#SERVERS-10)), so the server keeps its token in a file in its own directory, and `--dir` makes that directory writable. The sign-in, `node dist/headless-login.js`, is run first and outside bravebot. What the server returns is private ([MCP-1](mcp.md#MCP-1)). |
| `claude mcp add calendar -e WORKSPACE_FEATURE_OVERRIDES=... -- node ~/google-workspace-calendar-mcp/dist/index.js` | `bravebot mcp add calendar -e GEMINI_CLI_WORKSPACE_FORCE_FILE_STORAGE=true -e WORKSPACE_FEATURE_OVERRIDES=... -e BROWSER=www-browser --dir ~/google-workspace-calendar-mcp -- node ~/google-workspace-calendar-mcp/dist/index.js` | The same server as the Gmail row, with the Calendar read group left on and every other group off, in a directory of its own so each token has one. The sign-in, `node dist/headless-login.js`, is run first and outside bravebot. What the server returns is private ([MCP-1](mcp.md#MCP-1)). |
| `claude mcp add github --http https://api.githubcopilot.com/mcp -e GITHUB_PERSONAL_ACCESS_TOKEN=...` | `bravebot mcp add github --http https://api.githubcopilot.com/mcp --bearer-env GITHUB_PERSONAL_ACCESS_TOKEN` | GitHub's remote MCP endpoint. `--bearer-env` reads `GITHUB_PERSONAL_ACCESS_TOKEN` from the environment at launch and sends it as `Authorization: Bearer <token>` to `api.githubcopilot.com` only ([SERVERS-18](#SERVERS-18)). What the server returns is private ([MCP-1](mcp.md#MCP-1)). |
| `claude mcp add --transport http gmailremote https://gmailmcp.googleapis.com/mcp/v1` | `bravebot mcp add gmailremote -s user --tools search_threads,get_thread,get_message,list_labels,list_drafts,get_draft,list_filters --http https://gmailmcp.googleapis.com/mcp/v1 --oauth-scope https://www.googleapis.com/auth/gmail.readonly` | Google's remote Gmail server. Claude Code signs in from inside a session. Here the person runs `bravebot mcp auth gmailremote` at a terminal, which shows the authorization server the server named and signs in only on a `y` ([SERVERS-30](#SERVERS-30)). `--tools` offers the seven tools that only read, and the page's `deny` rules refuse `send_message`, `reply`, `forward` and `create_filter` by name. What the server returns is private ([MCP-1](mcp.md#MCP-1)). |
| `claude mcp add weather -s user -- ...` | `bravebot mcp add weather -s user -- ...` | The declaration goes in `~/.bravebot/mcp.json` whatever the scope. The request goes in `~/.bravebot/settings.json`, so every session starts it. |
| `claude mcp add weather -s project -- ...` | `bravebot mcp add weather -s project -- ...` | [SERVERS-1](#SERVERS-1). The checkout's `.bravebot/settings.json` gets the alias and not the argv. |
| `claude mcp get weather` | `bravebot mcp get weather` | Also prints the digest, which is what an approval is against. |
| `claude mcp remove weather -s project` | `bravebot mcp disable weather -s project` | Takes the alias out of `.bravebot/settings.json` and leaves the declaration, which is in no checkout to remove. |
| `claude mcp list` | `bravebot mcp list` | Unapproved declarations are listed as unapproved rather than omitted. |

## Where things are stored

| What | Where | Scope | Lifetime |
|---|---|---|---|
| A declaration: alias, transport, argv or url, the variable names it needs, the values it stores, the files it may read, its directory, its startup and call bounds, the senders whose events it may leave ([SERVERS-29](#SERVERS-29)), whether each call is sent the number of its run ([SERVERS-31](#SERVERS-31)), and the HTTP headers read from environment variables | `~/.bravebot/mcp.json` | the person's own directory | until they change it |
| An approval of a server, one digest and the alias it was given about per line, and a `changed` line per alias whose approved declaration changed since | `~/.bravebot/mcp-approved` | the person's own directory | until the declaration changes |
| An approval of a plugin's server, a `plugin` line holding the digest, the plugin's name and the alias the plugin gave. The digest covers the plugin's name, its install directory, the tree digest recorded at install and the expanded declaration ([SERVERS-27](#SERVERS-27)) | `~/.bravebot/mcp-approved` | the person's own directory | until the plugin's tree or install directory changes, or the plugin is removed |
| A plugin's servers, `{ "servers": { ... } }` in the format of `mcp.json` | the file the plugin's `plugin.toml` names, inside `~/.bravebot/plugins/<name>` | the plugin's own directory | until the plugin is removed |
| "use all future servers in this project", one project path per line | `~/.bravebot/mcp-projects` | the person's own directory | until `mcp forget` |
| "stop asking for this tool here", one alias, tool and project path per line | `~/.bravebot/mcp-tools` | the person's own directory | until `mcp forget` |
| What a local server writes in its own home, such as a runner's cache ([SERVERS-10](#SERVERS-10)) | `~/.bravebot/mcp-home/<digest>` | one declaration | until somebody removes it |
| A request for an alias, `"mcp": { "request": ["weather"] }` | `.bravebot/settings.json` or `.bravebot/settings.local.json` beside the work, or `~/.bravebot/settings.json` | that checkout, or every session | until `mcp disable` or an edit takes it out |
| What may start, `"mcp": { "allow": [{ "host": "*.corp.example" }], "deny": [{ "command": ["/opt/weather-mcp"] }] }` | the managed layer | the machine | as long as it is pinned |
| A declaration, an argv, a url, or a variable's value | `.bravebot/settings.json` or `.bravebot/settings.local.json` | **nothing.** [SERVERS-1](#SERVERS-1) | n/a |
| A variable's value given at `add` as `-e NAME=value` | `~/.bravebot/mcp.json`, under `env` | the person's own directory | until they change it |
| A server's events | nowhere. Held in memory until the process ends ([SERVERS-29](#SERVERS-29)) | n/a | n/a |
| A variable's value given by name, or an HTTP header variable | nowhere. The value is the person's own environment at launch | n/a | n/a |

`~/.bravebot` is the state directory, which on Unix is readable only by the user
([STATE-1](state-directory.md#STATE-1)), and a machine naming no profile directory has no state
directory rather than a guessed one ([STATE-2](state-directory.md#STATE-2)). A machine with no state
directory declares no servers and records no answers, so every prompt is asked afresh and none can
be stored, which is the same answer absence gives everywhere else here.

The shape of these records mirrors [vetting.md](vetting.md)'s: a word in a file in the person's own
directory for the standing answer, and the key that changes behaviour read from the home layer and
no other.

## Clauses

<a id="SERVERS-1"></a>
### SERVERS-1: a declaration lives in the person's own directory, and no file inside a checkout makes one

The file that may carry an alias, a transport, an argv, a url, the names of the variables a server
needs, the values it stores for others, the files it may read, and the directory it runs in is
`~/.bravebot/mcp.json`, and no other file declares one, with one exception: the servers file of a
plugin the person installed, which is read from that plugin's own directory under
`~/.bravebot/plugins` alongside `mcp.json` and asked about at first use ([SERVERS-27](#SERVERS-27)). A
settings layer carries none of
those, at any of the three levels, including the one the command line names.

A project layer that names an argv is a parse error reported by `doctor`, not a declaration that is
quietly ignored, because a person who wrote one believes it works.

**Why.** [BACKEND-1](backends.md#BACKEND-1) forbids a settings file from naming a command to run,
and the agent's own write gate covers the workspace, so any in-checkout file that could name one
turns a tool call into execution nobody approved. Keeping the declaration outside every layer also
keeps `doctor`'s answer about settings free of a question it cannot settle.

What a settings layer is taken to be declaring is `mcpServers`, the key another tool declares with,
any key under `mcp` other than `request`, which a checkout's layer carries, and `allow` and `deny`,
which only the managed layer acts on ([SERVERS-12](#SERVERS-12)), and an `mcp` that is not an
object at all.
Each one is a `doctor` line naming the key and the file, and the report fails on it. The line names nothing
inside the entry, since the entry may hold an argv and the values of variables, and the rest of the
file is read as it would have been.

`verified-by: bravebot_config::settings::every_layer_that_names_a_server_is_recorded_and_none_declares_one`
`verified-by: bravebot_config::settings::a_request_or_a_server_list_in_the_mcp_block_is_not_a_declaration`
`verified-by: bravebot_config::mcp::the_files_are_read_from_the_state_directory`
`verified-by: bravebot_cli::running::doctor_reports_a_server_declared_in_a_checkouts_settings`
`verified-by: bravebot_agent::servers::a_checkouts_settings_file_that_declares_a_trusted_server_declares_nothing`

<a id="SERVERS-2"></a>
### SERVERS-2: a checkout requests an alias and grants nothing

`.bravebot/settings.json` may carry `"mcp": { "request": ["weather"] }`, a list of names. A name
resolves against the declarations in the person's own directory. One that resolves to nothing is
reported to the person as a server this checkout expects and they have not declared, and nothing is
fetched, installed, or run to satisfy it.

A request is not an approval. An alias that resolves to a declaration the person has not approved
asks, per [SERVERS-4](#SERVERS-4).

**Why.** This is the whole of what a shared file can safely say. "This project uses a weather
server" is information; "this project runs `npx -y whatever@latest`" is an instruction, and the
difference is exactly the line [BACKEND-1](backends.md#BACKEND-1) draws. It also makes the common
case work: a checkout can tell a newcomer what it wants without being able to hand them anything.

Every layer's `request` is read, as [BACKEND-24](backends.md#BACKEND-24)'s rows that keep each
layer's entries are, and an alias two layers name is requested once, under the first file that named
it. An alias nobody declared is a line at the session's start naming the file and the alias, and
saying that `bravebot mcp add` declares one. The file is named relative to the checkout where it is
inside it, a checkout reached through a link included. A declared alias no checkout requested is
not started, approved or not.

The desktop application reads the same requests, and resolves them on a session's first turn or first
plan run rather than as the session opens. What that turn or run starts, and a line for each request
it did not, such as one nobody declared, is said in the window as it starts them. A requested name that is not an alias is
shown quoted, with its escapes.

`bravebot mcp enable <alias>` writes the request into the file its scope names, the one the reader
takes that layer from: `.bravebot/settings.local.json` in the current directory where `-s` is absent
or `local`, `.bravebot/settings.json` there for `project`, and `~/.bravebot/settings.json` for
`user`. It creates the file, the `mcp` block and its list where each is missing, adds the alias
once, and leaves every other key and alias as it was. An alias that is not declared is refused, and
so is one the person does not approve at [SERVERS-3](#SERVERS-3)'s question, since a request for a
server nobody approved is one every session stops to ask about. `bravebot mcp disable <alias>`
takes the alias out of that file's list, and without `-s` out of each of the three that holds it,
naming each; where none does, it says so and names the files it read. The declaration and its
approval stay.

A file that does not parse is refused and left as it was, and `enable` refuses one whose `mcp` or
`mcp.request` the reader would not take as a block and a list, since replacing it would lose what
somebody wrote there; a `request` that is `null` holds nothing to lose, and is replaced. `disable`
reads every file before it writes any, so one it cannot read leaves the alias in all of them rather
than gone from some, and reads a file two scopes name once: run from the directory the state
directory is in, the checkout's `.bravebot/settings.json` is the user's own. In a checkout, a link at
`.bravebot` or at the file is refused and not followed where it leads outside the checkout: it
arrived with the clone, so where it leads is the choice of whoever wrote the checkout, and it can
name any file of the person's. A link that ends at a file inside the checkout is written through and
stays a link, as the repository's own `.bravebot/settings.json` that points at `agents/settings.json`
does. A link that ends in the checkout's `.git`, in the state directory where the checkout holds it,
or at nothing is refused. A file in the state directory is written through a link,
as an import writes it, whichever scope named it. The links are looked at again just before the
write, so one made while the question waited is refused too. The landing is then resolved once,
judged by those rules, and written through a directory opened without following a link at any
level, with the temporary file and the rename made relative to that open directory. A link made
after the landing was judged therefore fails the write, and the file it names is left as it was.
The temporary file is created exclusively and never through a link, under a name whose component
is not made from the process number, so a link planted at that name while the question waited is
not written through ([STATE-1](state-directory.md#STATE-1)).

`verified-by: bravebot_config::settings::every_layers_request_is_read_and_each_alias_is_kept_once`
`verified-by: bravebot_agent::servers::a_request_nobody_declared_is_reported_and_nothing_is_started_for_it`
`verified-by: bravebot_agent::servers::a_checkout_reached_through_a_link_names_its_settings_file_inside_it`
`verified-by: bravebot_ui_bridge::servers::a_request_nobody_declared_is_said_when_the_first_turn_starts_servers`
`verified-by: bravebot_cli::mcp::enable_requests_the_server_in_the_file_its_scope_names`
`verified-by: bravebot_cli::mcp::enable_adds_the_alias_once_and_keeps_the_rest_of_the_file`
`verified-by: bravebot_cli::mcp::enable_leaves_a_settings_file_it_cannot_add_to_as_it_is`
`verified-by: bravebot_cli::mcp::enable_writes_through_no_link_in_a_checkout`
`verified-by: bravebot_cli::mcp::a_link_that_stays_in_the_checkout_is_written_through_and_one_that_leaves_it_is_not`
`verified-by: bravebot_cli::mcp::disable_takes_the_request_out_of_each_file_that_holds_it`
`verified-by: bravebot_cli::mcp::disable_writes_no_file_where_one_cannot_be_read`
`verified-by: bravebot_cli::mcp::disable_where_the_state_directory_is_writes_its_file_once`
`verified-by: bravebot_agent::home::a_replacement_writes_through_no_link_planted_at_a_guessable_temporary_name`
`verified-by: bravebot_cli::mcp::a_linked_state_directory_is_written_through_from_the_directory_it_is_in`
`verified-by: bravebot_cli::mcp::a_link_made_while_the_question_waits_is_not_written_through`
`verified-by: bravebot_cli::mcp::a_link_made_after_the_check_and_before_the_write_is_not_written_through`
`verified-by: bravebot_agent::home::a_replacement_in_a_judged_directory_follows_no_link_to_it`
`verified-by: bravebot_agent::home::a_replacement_in_a_judged_directory_writes_through_no_link_planted_at_a_guessable_name`
`verified-by: bravebot_agent::home::a_temporary_file_in_a_judged_directory_is_not_created_at_a_taken_name`
`verified-by: bravebot_agent::home::a_judged_directory_with_every_temporary_name_taken_fails_the_write`
`verified-by: bravebot_config::import::a_destination_requests_a_server_once_and_withdraws_only_it`
`verified-by: bravebot_cli::running::a_server_enabled_in_a_checkout_is_requested_there_until_disabled`
`verified-by: bravebot_agent::servers::a_requested_name_that_is_not_an_alias_is_shown_quoted_with_its_escapes`

<a id="SERVERS-3"></a>
### SERVERS-3: adding a server is a command a person types, and typing it is not the approval

`bravebot mcp add` writes the declaration and then asks [SERVERS-4](#SERVERS-4)'s question. The
answer to that question is what grants anything.

**Why.** A person typing a command line is the strongest endorsement this program has, and it is
still not an endorsement of what the line will do on the tenth run. Splitting the two means the
record of what was approved is a record of a thing somebody read, and it is what makes the
re-approval in [SERVERS-5](#SERVERS-5) meaningful rather than a formality.

The question `add`, `approve` and `enable` ask draws what [SERVERS-4](#SERVERS-4) shows, less the checkout
that requested it, and is answered in a line with `y` or `n`: that clause's answers 1 and 3. Answer 2
records a project path, and a command typed outside a session has no project to record, so it is
asked where a checkout's request is: at a session's start. Only the yes records
anything, and a blank line, any other word, or the end of the input is
the no. The question is put only where stdin and stdout are both a terminal; with either one piped
nobody is asked, `add` still writes the declaration and names the `enable` that asks again, and
`approve` and `enable` are refused. An incognito session writes nothing to the state directory, so
each of `add`, `approve`, `enable`, `disable` and `remove` is refused there and leaves the files as
they were.

`add` takes `-s` with `enable`'s values and default, before the alias or among the flags after it,
and requests the server in that file where the answer is yes or the digest was approved already. A
no, or nobody to ask, leaves it declared and requested nowhere, and the line names the `enable`
with the same `-s`; where that file requests the alias already, the line says so instead, since the
next session that reads it asks, and `enable` ends refused the same way. A scope is `local`,
`project` or `user`, given once; any other value, a `-s` with none, or a second `-s` is refused
before anything is written. So is a settings file [SERVERS-2](#SERVERS-2) refuses to write, or one
the request would take past the size a settings file may be, which `add` reads before the
declaration, so a refused request leaves no declaration behind it.

The desktop application's Connectors page in the settings is the same split in a window. Filling in a form
writes nothing: the form is sent to the agent, which builds the declaration from it as `add` would,
granting a read for each file a stored value or an argument names and giving `PATH` to a program
found through it, and returns it drawn, with its digest, for the person to read. Only their
"Connect" on that review writes anything, and it carries the digest back: the agent builds the
declaration again and declares, approves and requests it, in the home settings file so every
session starts it, only where the two digests agree. A form that resolves to something else by then,
because a file or the form changed, connects nothing. Connecting cannot write over another
declaration of the same name unless the page that sent it is that connector's own, and a stored
value is never sent back to the window, so a settings page that leaves a secret blank keeps the
stored one rather than resending it. The form has no field for a server's tool filters
([SERVERS-17](#SERVERS-17)), the headers a remote one sends ([SERVERS-18](#SERVERS-18)), the
hosts a local one may reach, the `apply_arguments` and `covered_tools` of a local one
([SERVERS-26](#SERVERS-26)), or the OpenShell sandbox a local one runs in and its image
([SERVERS-23](#SERVERS-23)), so editing a connector keeps them, on the transport that can hold
them. A connector edited in a sandbox is built as `add --openshell` builds it: its program is given
no `PATH`, and a form that gives it a variable, a stored value, a directory or a file on this
machine is refused with the reason a session gives ([SERVERS-24](#SERVERS-24)), and nothing is
written. Disconnecting takes the request out of the home settings file
and keeps the declaration and its approval, as `disable -s user` does; removing deletes both, as
`remove` does. Removing refuses, and changes nothing, when the approvals file is there and cannot be
read, since writing it back would lose every approval it holds. In an incognito session each of
these is refused.

`verified-by: bravebot_cli::mcp::a_yes_at_the_question_records_the_digest_and_nothing_else_does`
`verified-by: bravebot_ui_bridge::connectors::a_connector_is_declared_approved_and_requested_only_as_it_was_shown`
`verified-by: bravebot_ui_bridge::connectors::a_connector_of_the_same_name_is_replaced_only_when_asked`
`verified-by: bravebot_ui_bridge::connectors::a_stored_value_is_kept_and_never_shown`
`verified-by: bravebot_ui_bridge::connectors::editing_a_connector_keeps_its_tool_filters_headers_and_hosts`
`verified-by: bravebot_ui_bridge::connectors::editing_an_openshell_connector_keeps_its_sandbox_and_asks_for_no_path`
`verified-by: bravebot_ui_bridge::connectors::an_openshell_connector_edited_to_share_a_variable_or_directory_is_refused`
`verified-by: bravebot_ui_bridge::connectors::an_openshell_connector_edited_to_be_reached_by_url_drops_its_sandbox`
`verified-by: bravebot_ui_bridge::connectors::editing_a_connector_that_names_apply_arguments_keeps_them_and_what_the_plan_covers`
`verified-by: bravebot_ui_bridge::connectors::a_form_the_declarations_cannot_hold_is_refused`
`verified-by: bravebot_ui_bridge::connectors::a_connector_turned_on_again_from_its_listing_is_the_same_declaration`
`verified-by: bravebot_ui_bridge::connectors::removing_a_connector_leaves_an_approvals_file_it_cannot_read`
`verified-by: bravebot_cli::mcp::approve_records_only_on_a_yes_and_a_no_ends_refused`
`verified-by: bravebot_cli::mcp::the_question_shows_every_argument_as_the_word_it_is`
`verified-by: bravebot_cli::mcp::the_question_shows_the_path_a_bare_name_resolved_to`
`verified-by: bravebot_cli::mcp::a_bare_double_dash_declares_the_program_after_it`
`verified-by: bravebot_cli::running::an_added_server_nobody_was_asked_about_is_declared_and_listed_unapproved`
`verified-by: bravebot_cli::running::a_flag_of_bravebots_after_the_bare_dashes_is_the_servers_argument`
`verified-by: bravebot_cli::running::approving_with_nobody_to_ask_is_refused_and_records_nothing`
`verified-by: bravebot_cli::running::a_server_is_not_declared_in_an_incognito_session`
`verified-by: bravebot_cli::mcp::enable_writes_nothing_without_a_yes`
`verified-by: bravebot_cli::mcp::add_requests_the_server_in_its_scope_only_once_approved`
`verified-by: bravebot_cli::mcp::a_scope_is_one_of_three_and_given_once`
`verified-by: bravebot_cli::mcp::enable_and_disable_write_nothing_incognito`
`verified-by: bravebot_cli::mcp::add_refuses_a_request_the_file_cannot_hold_before_declaring_anything`
`verified-by: bravebot_cli::mcp::a_no_says_a_request_already_in_the_file_still_stands`
`verified-by: bravebot_cli::mcp::the_trusted_flag_sets_the_property_on_either_transport_and_takes_no_value`
`verified-by: bravebot_cli::mcp::the_forms_say_result_shapes_are_written_in_the_file_and_add_has_no_flag_for_them`

<a id="SERVERS-4"></a>
### SERVERS-4: a server reachable for the first time is put to the person, with three answers

Before any tool from a server is offered to the planner, the person is shown the alias, the
transport, the resolved program and its argv with argument boundaries visible, or the url and its
host, the variable names it will receive, each one whose value the declaration stores marked as
stored, the files it may read, the directory it will run in, the digest, and which checkout
requested it where one did. A stored value is never shown, except that one naming a file is shown
as the file it may read, with its links followed.

```
  weather   stdio   npx -y @dangahagan/weather-mcp@latest
            requested by .bravebot/settings.json
            variables: PATH
            digest: 4f1c9a2e

  Use this MCP server?
❯ 1. Yes
  2. Yes, and use all future MCP servers in this project
  3. No, continue without this server
```

Answer 1 records an approval of this digest. Answer 2 records the approval and records this project
path, so a later server in this checkout is reachable without this question. Answer 3 records
nothing and the session continues with the server absent, which is not an error and is not retried.

Answer 2 pre-answers this question and no other. It does not grant a capability, it does not
pre-answer [SERVERS-8](#SERVERS-8)'s question about a list or [SERVERS-7](#SERVERS-7)'s about a
call, and it does not reach a project other than the one it was given in.

A yes to this question is also what lets a stdio server be told it may ask the person for input while
a call waits ([SERVERS-28](#SERVERS-28)). A server nobody approved is not started and is told nothing.

Where nobody can be asked, the server is absent and the reason is said, which is
[LAYER-1](layering.md#LAYER-1)'s constraint on the CLI crate: where nobody can be asked, effects are
refused rather than applied unseen. A one-shot run, a run with no terminal, and a delegate all take
that road. None of them approves a server.

**Why three answers rather than two.** The middle one is the answer people actually want in a
checkout they trust, and its absence is what drives them to find a switch that turns the asking off
for everything everywhere. Bounded to one project it is a much smaller claim than that switch, and
it is the claim they meant.

The question is asked as a session opens, once per requested server no answer covers, and before
anything of the server runs. The illustration above is its shape; what is drawn is `bravebot mcp`'s
own layout, with the lines this question adds beneath the first:

```
  weather   stdio   npx -y @dangahagan/weather-mcp@latest
            requested by .bravebot/settings.json
            runs /opt/homebrew/bin/npx
            variables: PATH
            digest: 4f1c9a2e
            npx fetches what it runs when it starts
            @dangahagan/weather-mcp@latest names no exact version, so it runs whatever is published under it

  Use this MCP server?
  1. Yes
  2. Yes, and use all future MCP servers in this project
  3. No, continue without this server
  [1/2/3]
```

`runs` is the path a program named through `PATH` resolved to, and is drawn only where that differs
from what was declared. A variable whose value is stored is drawn among the others as
`BRAVE_API_KEY_FILE (stored)`, and each file the declaration may read is a line of its own,
`may read: /Users/me/keys/brave-api-key`. The directory it runs in is drawn as one it may write,
`directory, which it may write: /Users/me/weather-mcp`. Anything typed but 1 or 2, and the end of the input, is 3. The project answer
2 records is the workspace root with its links followed, and is matched as that path and no other.
Answer 3 is a line saying the server is not used in this session.

The question is put only where stdin and stdout are both a terminal, for [SERVERS-3](#SERVERS-3)'s
reason. In the full-screen interface it is asked on the plain terminal before that interface takes
the screen, and in the plain one after the question about trusting the directory. A one-shot run
asks nobody and says so on stderr, naming `bravebot mcp approve <alias>` as the way to answer at a
terminal, and a session with no terminal says the same. A delegate asks nobody, and holds a
server's grant only where the turn that spawned it holds one ([SERVERS-9](#SERVERS-9)), so it
reaches no server the session did not start. An incognito session asks, and a yes there
starts the server for that session and records nothing. A session in lines
([CLI-14](cli.md#CLI-14)) asks as it asks every question: the lines above, then `Use this MCP
server? [y/N]`. Only `y` starts the server for that session; `1`, `2`, any other line and the end
of the input decline. It offers no answer that records, and it records nothing about a server, a
move or a tool the person answered, as an incognito session does.

A yes whose record cannot be written still starts the server, since the person said yes and a file
that would not take the answer does not unsay it, and a line says which record was not kept.

`verified-by: bravebot_agent::servers::answer_one_approves_the_digest_answer_two_the_project_and_three_nothing`
`verified-by: bravebot_agent::servers::the_question_names_the_checkout_that_requested_it_and_where_the_program_resolved`
`verified-by: bravebot_agent::servers::nobody_to_ask_leaves_the_server_absent_says_why_and_records_nothing`
`verified-by: bravebot_agent::servers::an_approved_digest_starts_unasked_and_a_recorded_project_answers_only_an_unchanged_one`
`verified-by: bravebot_agent::servers::an_incognito_yes_is_for_this_session_and_writes_nothing`
`verified-by: bravebot_agent::servers::a_yes_whose_record_cannot_be_written_still_starts_the_server_and_says_which_record`
`verified-by: bravebot_config::mcp::a_project_reads_back_as_the_path_it_was_recorded_as`
`verified-by: bravebot_config::mcp::forgetting_a_project_drops_it_and_no_other`
`verified-by: bravebot_cli::mcp::forget_drops_a_projects_standing_answers_and_nobody_elses`
`verified-by: bravebot_agent::turn::a_turn_holds_a_grant_per_server_it_was_handed_and_only_its_worker_holds_them_too`
`verified-by: bravebot_cli::mcp::a_stored_value_is_shown_by_its_name_and_never_as_itself`
`verified-by: bravebot_cli::running::a_servers_own_install_line_naming_a_key_file_declares_a_read_of_that_file`
`verified-by: bravebot_ui_bridge::servers::a_server_the_window_approves_is_started_offered_and_called`
`verified-by: bravebot_ui_bridge::servers::a_server_the_window_refuses_is_not_started_and_the_turn_says_so`
`verified-by: bravebot_ui_bridge::manifest::a_plan_run_does_not_start_a_server_the_window_refuses`
`verified-by: bravebot_ui_bridge::refusal::a_server_question_gets_the_answer_that_was_sent`
`verified-by: bravebot_ui_bridge::refusal::an_unanswerable_mcp_question_refuses`
`verified-by: bravebot_ui_bridge::wire::a_standing_mcp_answer_takes_an_approval_and_a_literal_true`
`verified-by: bravebot_agent::servers::a_trusted_declaration_is_asked_about_with_nothing_endorsed_and_checked_after_the_answer`
`verified-by: bravebot_tui::confirm::the_trusted_start_question_draws_the_whole_vouching_line_before_it_takes_a_yes`
`verified-by: bravebot_tui::confirm::a_shaped_start_question_draws_every_listed_word_before_it_takes_a_yes`

<a id="SERVERS-5"></a>
### SERVERS-5: an approval binds to a digest of the declaration

The digest covers the transport, the program and every argument, the url and its host, the names of
the variables passed in, each value the declaration stores, each file it may read, the
directory, and the list of hosts it may reach where it has one ([SERVERS-10](#SERVERS-10)). A list
of nothing and no list digest apart. It does not cover the value of a variable read from the environment, which is not in the
declaration.

Changing any of those produces a digest nothing approved, so the server is unapproved until
[SERVERS-4](#SERVERS-4)'s question is answered again, and the question names what changed. A project
path recorded by answer 2 does not answer for a changed digest: it reaches a server this person has
not seen, and a changed argv is a server they have not seen.

A program named rather than given as a path is looked for only in `PATH` entries a stage may not
write, and a file that is a link into such a directory is not taken
([SANDBOX-30](sandboxing.md#SANDBOX-30)'s lookup). Those entries include the checkout holding a
directory the session was opened on, added or moved to, the nearest of it and its ancestors with a
`.git`, so a session opened below a checkout's root does not search the checkout's `bin`. A server
started by a command that opens no session has the directory the command ran in and its checkout
left out as well. A lookup for any server also leaves out the directories an earlier process
recorded as ones a stage may write ([SANDBOX-30](sandboxing.md#SANDBOX-30)). The digest holds the
name, so an approval of the name must not start a file a confined stage wrote into an activated
virtualenv's `bin`, a `node_modules/.bin` or the `bin` of the checkout ahead of the installation the
person was shown. A name found only in such a directory is not found, as for any absent program.
Where a server does not start and an earlier `PATH` entry holds a program of the same name that
was left out for this reason, the session names that program.

**Why.** Same reason [CMDLINE-3](tools/command-line.md#CMDLINE-3) binds an endorsement to the
compiled plan rather than the line: the thing a person read has to be the thing that runs, and an
approval keyed on an alias would let an edit to the argv inherit the answer given about a different
program. An alias is a label a person chose; it is not what the label points at.

The digest is SHA-256 over the declaration written as one JSON array, with the alias left out. Each
argument is its own quoted string there, so two arguments never digest as one holding the same
characters, and the variable names are a sorted set, since their order changes nothing a server
receives. The stored values and the files it may read follow as one object, and only where there
is either, so a declaration storing neither digests as it did before a value could be stored and
its approval still stands. `mcp-approved` holds one
digest per line in hex, followed by the alias it was approved about. `add` replacing a declaration
names the fields that changed, a changed value by its variable's name and never by either value,
and a digest no declaration resolves to any longer is dropped whenever `add`, `approve` or `remove`
rewrites the file.

The alias beside a digest approves nothing: whether a declaration is approved is asked of its digest
alone. It is kept so a session can tell a server nobody was asked about from one that changed since
somebody answered, which a recorded project may pre-answer and this may not. So a dropped digest
leaves a `changed <alias>` line behind, the question at a session's start says the declaration
changed since it was approved, and a yes clears the line. A digest alone on its line, as the file
was written before the alias was kept, is still an approval, and takes its alias when it is next
rewritten. The session's question says *that* the declaration changed and not which fields: only a
digest is kept of what was approved, and a digest names no field.

`verified-by: bravebot_agent::servers::an_approved_name_does_not_start_a_program_planted_in_a_directory_a_stage_may_write`
`verified-by: bravebot_agent::servers::an_approved_name_does_not_start_a_program_in_the_bin_of_the_checkout_holding_the_session`
`verified-by: bravebot_config::mcp::a_digest_covers_the_program_every_argument_the_names_and_the_directory`
`verified-by: bravebot_config::mcp::a_digest_covers_every_stored_value_and_every_file_it_may_read`
`verified-by: bravebot_config::mcp::a_declaration_storing_no_value_digests_as_it_did_before_values_could_be_stored`
`verified-by: bravebot_config::mcp::two_arguments_digest_apart_from_one_holding_the_same_characters`
`verified-by: bravebot_config::mcp::a_digest_is_the_same_whatever_the_alias_or_the_order_of_the_names`
`verified-by: bravebot_config::mcp::what_changed_is_named_by_field`
`verified-by: bravebot_config::mcp::a_digest_reads_back_from_the_line_it_is_written_as`
`verified-by: bravebot_config::mcp::an_approval_nothing_resolves_to_is_dropped`
`verified-by: bravebot_cli::mcp::replacing_a_declaration_names_what_changed_and_asks_again`
`verified-by: bravebot_cli::running::get_shows_the_digest_an_approval_binds_to`
`verified-by: bravebot_cli::running::removing_a_server_drops_its_approval_and_no_other`
`verified-by: bravebot_config::mcp::an_approval_reads_back_with_the_alias_it_was_given_about`
`verified-by: bravebot_config::mcp::a_declaration_changed_since_its_approval_is_recorded_as_changed_and_approves_nothing`
`verified-by: bravebot_config::mcp::a_digest_alone_on_its_line_takes_its_alias_when_rewritten`
`verified-by: bravebot_cli::mcp::replacing_a_declaration_approved_under_no_alias_still_says_it_changed`
`verified-by: bravebot_agent::servers::an_approved_digest_starts_unasked_and_a_recorded_project_answers_only_an_unchanged_one`
`verified-by: bravebot_config::mcp::a_host_list_is_part_of_the_digest_and_an_empty_list_is_not_no_list`
`verified-by: bravebot_config::mcp::a_host_list_names_the_field_that_changed_and_survives_the_file`
`verified-by: bravebot_config::mcp::trusted_is_in_the_digest_only_where_it_is_set`
`verified-by: bravebot_config::mcp::result_shapes_are_in_the_digest_only_where_they_are_set`

<a id="SERVERS-6"></a>
### SERVERS-6: a command that fetches its own code is named as one at the prompt

Where the program is a runner that resolves and executes a package at launch, `npx`, `uvx`, `pipx`
and their like, the prompt says so, and says that what runs is decided when it runs rather than by
the argv on the screen. An unpinned version is named as unpinned.

The approval still binds to the digest of the argv, which is all a digest can cover. This clause
buys no guarantee. It makes the one thing a digest cannot promise visible at the moment somebody is
deciding.

**Why.** `npx -y pkg@latest` is the form nearly every server is distributed as, and it is a
different program on different days. Approving it once is approving a channel, not code, and a
person who is not told that reasonably believes the digest means more than it does. Refusing the
form outright would refuse the whole ecosystem; saying nothing would launder a supply chain through
an approval prompt.

The runners are `npx`, `bunx`, `npm exec`, `pnpm dlx` and `yarn dlx` for Node, and `uvx`,
`uv tool run` and `pipx run` for Python, recognised by the name of the declared program whatever
directory it is given in. `npm exec` is also read under the spellings npm resolves to it, `exe` and
`x`; `ex` is not one, since npm reads it as `explain` or `explore`. The word that names the
sub-command (`exec`, `dlx`, `tool` then `run`, `run`) is looked for after the program's own options,
which are skipped with the value each takes: `npm --loglevel=silent exe`, `npm --loglevel silent x`
and `pnpm --dir app dlx` are runners. Those options are listed per program. An option the list does
not know, in front of a word that could be the sub-command, may take that word as its value, so the
prompt says which package runs is not known; with no such word after it the line is not a runner.
An option written with an `=` is skipped whatever it is, since its value is attached. For Node, an
option written `--no-` and a name is skipped as a switch when the program has switches listed. The
`--package` of `npm`, given before the sub-command, is a package flag as it is after it: `npm
--package=evil@latest x bin` installs `evil@latest` and runs `bin` in it. `yarn` has no options
listed, so an option before `dlx` that has no `=` is one the reading does not know.

The packages are every one the line installs. A `--package` or `-p` flag for Node, and a `--from` or
`--spec` flag for Python, names one each time it is given, with the value after a space or an `=`.
Once such a flag is given, the first word after the flags is the command to run in it and is not a
package, and the words after that command are the command's own and are not read. With no such flag
that first word is the package. For Python, each `--with` or `-w` also names a package and leaves
the first word where it was, because `uvx` installs and runs what `--with` names as it does the main
package. The reading over-names where it is unsure: a word that turns out not to be a package costs
one more line at the question, and a package left out would be drawn as pinned. Other flags before
the command are skipped with the value each takes, such as `--registry`. A flag the reading does not
know may take the next word, so where one comes before the command the prompt says which package
runs is not known, after naming the packages read before it, rather than name a word that may not
be one.

A Node package is pinned where the version after its last `@` is one exact release,
`@scope/name@1.4.2`, and a Python one where `==` or `@` is followed by one; a tag such as `latest`,
a range, and no version at all are each unpinned. An exact release is numbers joined by dots, with a
pre-release or build suffix allowed after them, and for Node it is three numbers, since npm reads
`@1.2` as every `1.2.x`. A line is unpinned where any one of its packages is, and the prompt draws
one line for each package that is, in the order the words name them, so `npx -y -p good@1.2.3 -p
evil bin` is drawn with `evil` unpinned and `good@1.2.3` not.

Both questions draw these lines: the one `bravebot mcp add` and `approve` ask, and the one a session
asks. What is read is the words the person declared and nothing else, so this says what the line asks
for and cannot say what the runner will find. A runner the list does not name, or a script that
calls one, is drawn as a plain program.

`verified-by: bravebot_agent::servers::a_runner_is_named_as_one_and_an_unpinned_package_as_unpinned`
`verified-by: bravebot_agent::servers::a_runner_and_its_unpinned_package_are_drawn_at_the_question`
`verified-by: bravebot_agent::servers::a_package_behind_a_flag_nobody_knows_is_drawn_as_not_known`
`verified-by: bravebot_agent::servers::every_package_a_runner_line_installs_is_read_and_each_unpinned_one_is_named`
`verified-by: bravebot_agent::servers::a_runner_line_that_installs_two_packages_draws_the_one_that_floats`
`verified-by: bravebot_agent::servers::a_runner_line_with_two_packages_draws_the_unpinned_one_at_the_question`
`verified-by: bravebot_agent::servers::an_npm_alias_is_drawn_as_the_npm_exec_runner_it_is_and_install_is_not`
`verified-by: bravebot_cli::mcp::the_question_names_a_runner_and_the_package_it_leaves_unpinned`
`verified-by: bravebot_ui_bridge::wire::a_server_question_carries_the_declaration_and_no_stored_value`

<a id="SERVERS-7"></a>
### SERVERS-7: every call to a server's tool is put to the person, with three answers

A call is shown as `alias:tool`, then its arguments, each with the value the planner wrote. An argument filled
from a choice is drawn as the number and where it came from ([MCP-14](mcp.md#MCP-14)). The server's
own description of the tool is shown as content, marked, cut to two rows with a way to expand it,
per [SERVERS-8](#SERVERS-8).

```
  weather:get_current_conditions    (MCP)

  city_name: "Toronto, Canada"

┃ Get the most recent weather observation for a location. Use this for current weather
┃ or when asking about "today's weather", "right now", or recent conditions without a
  (e to expand)

  Proceed?
  1. Yes
  2. Yes, and stop asking for weather:get_current_conditions in this project
  3. No
```

Answer 2 records the alias, the tool and the project path. It reaches that one tool of that one
server in that one project, and says nothing about the same tool elsewhere, another tool of the same
server, or the arguments a later call carries. A server whose declaration says every call is asked
about is offered no answer 2 ([SERVERS-21](#SERVERS-21)), neither is a call asked because its
arguments are private (the paragraph on labelled arguments below), and neither is a call a
capability class asks about ([SERVERS-34](#SERVERS-34)).

A permission rule decides first, exactly as it does for a command line
([PERM-2](permissions.md#PERM-2)): a standing answer removes the default prompt and does not overrule
a rule a person wrote ([MODE-6](permission-modes.md#MODE-6) says the same of a mode). A server whose
declaration says every call is asked about is the exception: its calls ask whatever a rule or a
standing answer says ([SERVERS-21](#SERVERS-21)).

A call a manifest plan fixed puts no question where nothing else decides it: approving the plan,
whose line showed the call with every argument, answers it ([manifest.md](manifest.md#MANIFEST-15)).
A rule, a declaration asking every call and private arguments decide first, as they do here. The
calls of an `apply` step are put as one list, or, for a step whose tools the person marked
plan-covered, answered by the plan ([manifest.md](manifest.md#MANIFEST-17)).

**The routing field of a call is the alias and the tool, and never the arguments.**
[PERM-1](permissions.md#PERM-1) matches a specifier against a routing field and nothing else, for the
reason that routing is trusted before it reaches a gate while observed bytes are not. For a call the
alias is a name a person typed and the tool is a name a person can see in a list, so both are
decidable; the arguments are a payload the planner assembled, in part from content it read. A
specifier that matched them would be the driver branching on untrusted content, which is the thing
that clause exists to forbid. That is also what answer 2 can and cannot promise: it covers a
destination, not a payload.

[mcp.md](mcp.md)'s own reasoning is what makes this worth stating rather than assuming. It says an
MCP call is opaque, and that this "erases the split between the part of a call that decides where it
lands and the part that is merely carried". Defining the routing field as the alias and tool is how
that split is restored at the only boundary where it can be: outside the call, where the names are.
Inside it, the spec is right and nothing here recovers the distinction.

**A call carrying the person's own private data asks, whatever is standing.**
[PERM-9](permissions.md#PERM-9) already holds that a run which would put the user's private data into
a program asks whatever the rules say, because a rule about which commands may run is not consent to
hand one that data. A server is a program we did not write, and a remote one is a program on somebody
else's machine, so the same question applies with less excuse. A standing answer from answer 2 does
not cover it, and neither does a rule.

**Why the arguments do not bound the standing answer.** Binding it to them would make it useless,
since no two calls carry the same ones; binding it to the tool is the granularity a person reasons
at, which is "this server may tell me the weather without asking each time". A tool whose arguments
decide whether the call is safe is a tool that should not be standing-approved, and a `deny` rule is
how that is said.

**Why a call is asked about at all when the server was approved.** Approving a server is agreeing
that it may exist and be offered. A call is an effect: it leaves this machine, or it runs a program,
and it does so with arguments the planner chose from content it read. [MCP-2](mcp.md#MCP-2) already
refuses a call without the capability; this is the question the capability does not answer.

**How it is built.** The question is asked when the planner asks for a call, and in this order. A
`deny` rule naming the server or the tool refuses the call before anybody is asked, and the planner
is told not to retry it. Otherwise the call asks, unless an `allow` rule names it or answer 2 was
given about it in this project, and a call to a server whose declaration says every call is asked
about asks whatever either says ([SERVERS-21](#SERVERS-21)). An `ask` rule asks whatever answer 2
said. The rules are
[PERM-1](permissions.md#PERM-1)'s `Mcp` family. A call is refused as well, and sends nothing, where
the context its arguments were written in has met untrusted content.

The arguments are drawn one per row as a JSON value, each the value the planner wrote. The rows are
in the order the agent holds the arguments, which is the keys of the planner's object in the order
the JSON parser keeps them (sorted by key, since the workspace does not enable serde_json's
`preserve_order`), and the terminal, the plain interface, the editor and the desktop draw that same
order. A string that holds
a line feed, another control character or a character a person could not tell from another or from
nothing is drawn line by line instead: its row says how many lines it has, a sentence says how many
characters were written out, and each line is a numbered row of its own with those characters written
as `‹U+XXXX›` ([PROMPT-13](prompting.md#PROMPT-13)), so a person who answers has read every character
of it. A `‹` in the string is written `‹U+2039›` and is not counted, so each `‹` on a row opens a
character that was written out. The
code of a call to `run_script` is drawn so ([ROUTE-11](routing.md#ROUTE-11)). The terminal, the plain
interface and an editor draw the same rows. The description is
the one on the list the person vouched for, behind the margin and cut to two rows until `e`
expands it. `1` or `y` is answer 1. `2` is answer 2. `3`, `n` or Esc is answer 3. Enter answers
nothing, so a key pressed for the last question does not answer this one. Answer 3 sends nothing,
tells the planner the person declined, and is recorded in the trail as a refusal, as a call nobody
could be asked about is ([TRACE-1](trace.md#TRACE-1)).

A call that is not asked about, under an allow rule, answer 2 or bypassing, has no prompt to show
its arguments, so the transcript row names the call by `alias:tool` and its arguments, asked or
not ([VIEW-25](terminal-transcript.md#VIEW-25)).

Answer 2 is written to `mcp-tools` as the alias, the tool and the workspace root with its links
followed, and not for a server declared to ask every call. Where the session has no state directory, or writes nothing as an incognito one does, it
is drawn as not offered and its key does nothing. A record that will not take it still makes the
call, and a line says the next call asks again. A record that is there and cannot be read, this one
or `mcp-approved`, is left as it is rather than written over with the one answer.

The plain interface asks the question as a line answered yes or no, and its yes is answer 1: a line
has room for one answer, and the one that stops asking outlives the session. A one-shot run has
nobody to ask, so a call there that would ask is refused. An `allow` rule decides a call there as it
does in a session, as it decides every tool in a one-shot run ([CLI-1](cli.md#CLI-1)), and answer 2
still does too. For a server declared to ask every call neither decides anything there, and the call
is refused ([SERVERS-21](#SERVERS-21)). A delegate's call is put to the person as the
turn's own is, after the same rules and standing answers
([DELEGATE-10](delegation.md#DELEGATE-10)), except a call to a server declared to ask every call,
which is refused with nobody asked, since a delegate's task came from a planner and not from the
person ([SERVERS-21](#SERVERS-21)).

The private-data arm is reached once the planner has been shown private content let out of
quarantine, such as a server's answer a person vetted: its arguments are labelled private from then
on ([LABEL-8](labels.md#LABEL-8)), so every later call asks whatever a rule or a standing answer
says, and a one-shot run refuses it. A resumed session keeps this, and undoing the turn that let
the content out ends it. A workspace file the planner reads does not reach it.

A call asked for this reason is offered no answer 2, as in [PROMPT-6](prompting.md#PROMPT-6), because
no stored answer covers it: the terminal draws answer 2 as not offered, saying the call is asked
because something read earlier was private and no stored answer covers it, and binds no key for it.
The plain interface, the desktop card and the editor prompt say the same, from
`askedForPrivateArguments` on `mcp-call.request`, which the agent sets from the label of the
arguments and from nothing in them. An answer 2 that arrives anyway is a yes to that call, and
nothing is written to `mcp-tools`. A call that is also to a server declared to ask every call gives
the declaration's reason, which holds for every later call ([SERVERS-21](#SERVERS-21)). Bypassing
answers such a call as it answers any other, with answer 1 ([SERVERS-13](#SERVERS-13)).

**Calls to one tool in one round are asked once.** When the planner makes several calls to the same
tool in one round, the question about the first lists the arguments of each later call to that tool,
as the planner wrote them, under a line saying the answer also covers them. A yes makes each of
them and a no refuses each of them, in the words of a refusal the person made. Each call shows what
it would show if asked alone, and the person reads every argument before answering. A later call is
found by its position in the round and the alias and tool it names, and never by comparing its
arguments with anything, since the planner's arguments may derive from private content
([LABEL-5](labels.md#LABEL-5)). A later call is covered only by an answer given under the same
label of arguments, so a call that is private asks again when the answer was given for public ones.
A call covered by an earlier answer is recorded as covered by that answer, with nobody asked, and
not as asking ([TRACE-1](trace.md#TRACE-1)); a refusal by that answer is recorded as the refusal it
is.
A call to a server declared to ask every call ([SERVERS-21](#SERVERS-21)) and a call that names a
choice a processor made ([MCP-14](mcp.md#MCP-14)) are asked on their own and are never listed. An
answer 2 given to the first question is recorded as for any call and covers later calls to the tool
as a stored answer does. The terminal, the plain interface, the editor and the desktop card draw
the list from `also` on `mcp-call.request`.

`verified-by: bravebot_agent::mcp::a_vouched_list_offers_its_tool_and_a_call_answers_quarantined`
`verified-by: bravebot_agent::mcp::answer_two_is_not_offered_or_recorded_for_a_call_asked_for_private_arguments`
`verified-by: bravebot_tui::confirm::mcp::a_call_asked_for_private_arguments_is_drawn_with_its_own_reason_for_offering_no_lasting_answer`
`verified-by: bravebot_approval::lib::a_call_asked_for_private_arguments_says_so_and_a_declaration_wins`
`verified-by: bravebot_cli::plain::a_call_draws_the_servers_description_behind_the_margin_with_its_escape_pictured`
`verified-by: bravebot_ui_bridge::acp::a_call_asked_for_private_arguments_reads_to_the_editor_with_its_reason`
`verified-by: bravebot_agent::mcp::a_refused_call_reaches_no_server`
`verified-by: bravebot_agent::mcp::a_call_the_person_does_not_approve_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::mcp::answer_two_stops_asking_for_the_one_tool_in_the_one_project`
`verified-by: bravebot_agent::mcp::answer_two_follows_the_session_to_another_project`
`verified-by: bravebot_agent::mcp::a_rule_decides_a_call_before_the_prompt`
`verified-by: bravebot_agent::mcp::a_rule_wins_over_a_standing_answer_for_the_tool`
`verified-by: bravebot_agent::mcp::a_session_that_writes_nothing_records_neither_answer`
`verified-by: bravebot_agent::mcp::a_session_with_no_state_directory_does_not_offer_or_record_answer_two`
`verified-by: bravebot_agent::mcp::a_call_after_a_servers_answer_was_vetted_asks_though_a_rule_allows_it`
`verified-by: bravebot_agent::mcp::the_private_arm_survives_a_resume_and_an_allow_ruled_call_still_asks`
`verified-by: bravebot_tui::undo_tests::undoing_the_turn_that_let_private_content_out_makes_the_conversation_public_again`
`verified-by: bravebot_ui_bridge::bridge::undoing_the_turn_that_let_private_content_out_makes_the_desktop_conversation_public_again`
`verified-by: bravebot_agent::mcp::a_call_written_in_a_context_that_met_untrusted_content_reaches_no_server`
`verified-by: bravebot_agent::mcp::one_yes_covers_the_later_calls_to_the_same_tool_listed_in_its_question`
`verified-by: bravebot_agent::mcp::one_no_refuses_the_later_calls_listed_in_its_question`
`verified-by: bravebot_agent::mcp::a_call_covered_by_an_earlier_answer_is_not_recorded_as_asking`
`verified-by: bravebot_core::policy::an_mcp_call_covered_by_an_earlier_answer_is_recorded_as_covered_not_as_asking`
`verified-by: bravebot_agent::mcp::a_private_call_is_asked_again_after_an_answer_given_for_public_arguments`
`verified-by: bravebot_agent::mcp::answer_two_to_a_question_that_listed_later_calls_is_recorded_for_the_tool`
`verified-by: bravebot_agent::mcp::bypassing_answers_every_call_of_a_round_unasked`
`verified-by: bravebot_agent::browser_group_servers::a_call_naming_a_choice_is_never_listed_in_an_earlier_question`
`verified-by: bravebot_agent::mcp::a_server_asked_every_call_is_asked_about_each_call_of_a_round_on_its_own`
`verified-by: bravebot_approval::lib::a_call_lists_the_later_calls_its_answer_also_covers`
`verified-by: bravebot_agent::mcp::reading_workspace_files_leaves_a_call_a_rule_allows_unasked`
`verified-by: bravebot_agent::mcp::a_record_that_cannot_be_read_is_not_written_over`
`verified-by: bravebot_agent::mcp::a_call_whose_answer_two_could_not_be_recorded_says_the_next_call_asks_again`
`verified-by: bravebot_agent::mcp::a_workers_call_to_a_servers_tool_is_put_to_the_person`
`verified-by: bravebot_agent::mcp::a_server_asked_every_call_asks_though_a_rule_and_answer_two_allow_it`
`verified-by: bravebot_agent::mcp::a_run_with_nobody_to_ask_refuses_a_call_to_a_server_asked_every_call`
`verified-by: bravebot_agent::mcp::a_run_with_nobody_to_ask_refuses_a_call_that_would_ask_to_an_ordinary_server`
`verified-by: bravebot_agent::mcp::a_run_with_nobody_to_ask_refuses_a_call_asked_for_private_arguments`
`verified-by: bravebot_agent::mcp::a_workers_call_to_a_server_asked_every_call_is_refused_unasked`
`verified-by: bravebot_core::policy::a_deny_rule_refuses_an_mcp_call_before_anybody_is_asked`
`verified-by: bravebot_core::policy::an_mcp_call_asks_unless_a_rule_or_a_standing_answer_says_otherwise`
`verified-by: bravebot_core::policy::private_arguments_ask_even_for_a_tool_a_rule_allows`
`verified-by: bravebot_agent::mcp::a_call_answer_two_lets_through_is_drawn_with_what_it_sends`
`verified-by: bravebot_agent::mcp::an_allow_ruled_or_bypassed_call_is_drawn_with_the_alias_and_what_it_sends`
`verified-by: bravebot_agent::mcp::answer_two_is_filed_under_the_workspace_root_with_its_links_followed`
`verified-by: bravebot_agent::mcp::a_call_is_put_with_the_description_on_the_list_the_person_vouched_for`
`verified-by: bravebot_agent::mcp::the_calls_a_question_covers_are_matched_by_position_not_by_argument`
`verified-by: bravebot_agent::mcp::a_standing_answer_for_a_servers_tool_decides_a_workers_call_unasked`
`verified-by: bravebot_agent::mcp::a_rule_decides_a_workers_call_to_a_servers_tool_as_the_turns_own`
`verified-by: bravebot_agent::mcp::an_approval_given_to_a_turn_or_a_worker_decides_no_other_call`
`verified-by: bravebot_agent::mcp::a_servers_tool_taking_a_shell_string_is_asked_about_and_sent_it_as_written`
`verified-by: bravebot_core::policy::an_mcp_call_needs_the_endorsement_for_its_own_tool`
`verified-by: bravebot_core::policy::arguments_from_a_fallen_context_do_not_reach_a_server`
`verified-by: bravebot_core::permissions::an_mcp_rule_covers_the_server_or_the_tool_it_names`
`verified-by: bravebot_config::mcp::a_standing_answer_reaches_one_tool_of_one_server_in_one_project`
`verified-by: bravebot_config::mcp::a_standing_answer_reads_back_with_a_space_in_its_project`
`verified-by: bravebot_config::mcp::forgetting_a_project_drops_its_standing_answers_and_no_others`
`verified-by: bravebot_config::mcp::a_record_that_cannot_be_read_is_not_read_to_be_written_over`
`verified-by: bravebot_cli::mcp::forget_drops_a_projects_standing_answers_and_nobody_elses`
`verified-by: bravebot_cli::mcp::forget_takes_a_path_that_no_longer_resolves_as_typed`
`verified-by: bravebot_cli::mcp::forget_leaves_a_record_it_cannot_read_as_it_is`
`verified-by: bravebot_cli::mcp::forget_takes_one_path_at_most_and_writes_nothing_incognito`
`verified-by: bravebot_tui::confirm::mcp::a_call_prompt_draws_the_tool_its_arguments_and_three_answers`
`verified-by: bravebot_tui::confirm::mcp::a_call_carrying_code_draws_every_line_and_takes_no_yes_before_the_last_line_is_drawn`
`verified-by: bravebot_tui::confirm::mcp::a_short_script_is_drawn_with_its_address_its_lines_and_the_three_answers`
`verified-by: bravebot_tui::confirm::mcp::code_with_a_no_break_space_stacked_marks_and_a_typed_written_form_is_drawn_marked`
`verified-by: bravebot_agent::confirm::a_string_argument_with_line_feeds_is_drawn_one_numbered_row_to_a_line`
`verified-by: bravebot_agent::confirm::a_string_argument_writes_out_what_cannot_be_seen_and_counts_it`
`verified-by: bravebot_agent::confirm::a_string_argument_marks_what_the_confirmation_window_marks`
`verified-by: bravebot_agent::confirm::a_written_out_form_typed_in_a_string_argument_is_not_taken_for_one_the_question_wrote`
`verified-by: bravebot_agent::confirm::any_other_argument_is_drawn_as_its_json_on_one_row`
`verified-by: bravebot_approval::lib::a_call_draws_the_code_it_carries_line_by_line_and_other_arguments_on_one_row`
`verified-by: bravebot_approval::lib::a_call_writes_out_a_space_that_is_not_the_plain_one_and_the_marks_past_the_third`
`verified-by: bravebot_cli::plain::a_script_is_asked_about_in_lines_with_every_line_of_the_code_and_the_unseen_written_out`
`verified-by: bravebot_cli::plain::a_script_with_a_no_break_space_and_stacked_marks_is_asked_about_with_them_written_out`
`verified-by: bravebot_ui_bridge::acp::a_call_carrying_code_reads_to_the_editor_line_by_line`
`verified-by: bravebot_ui_bridge::acp::code_reads_to_the_editor_with_a_no_break_space_and_stacked_marks_written_out`
`verified-by: bravebot_tui::confirm::mcp::a_call_prompt_cuts_a_long_description_until_it_is_expanded`
`verified-by: bravebot_tui::confirm::mcp::a_call_prompt_answers_by_its_rows_and_never_by_enter`
`verified-by: bravebot_tui::confirm::mcp::a_call_answer_says_what_the_turn_is_told`
`verified-by: bravebot_tui::remote_confirm::a_call_answer_travels_back_with_its_stand`
`verified-by: bravebot_ui_bridge::servers::a_server_the_window_approves_is_started_offered_and_called`
`verified-by: bravebot_ui_bridge::refusal::a_call_answer_that_cannot_stand_is_a_yes_to_the_one_call`
`verified-by: bravebot_agent::browser_group_servers::the_question_draws_the_number_and_where_it_came_from`
`verified-by: bravebot_tui::confirm::mcp::a_choice_is_drawn_as_the_number_and_where_it_came_from_at_every_width`
`verified-by: bravebot_cli::plain::a_call_filled_from_a_choice_is_asked_with_the_number_and_where_it_came_from`
`verified-by: bravebot_ui_bridge::refusal::an_mcp_question_takes_no_answer_of_another_kind`
`verified-by: bravebot_agent::mcp::a_calls_arguments_reach_the_question_in_the_order_the_agent_holds_them`
`verified-by: bravebot_tui::confirm::mcp::a_call_prompt_draws_its_arguments_in_the_order_the_request_holds_them`
`verified-by: bravebot_ui_bridge::wire::a_calls_arguments_cross_the_wire_in_the_order_the_request_holds_them`
`verified-by: bravebot_ui_bridge::wire::the_mcp_questions_carry_what_a_card_draws`

<a id="SERVERS-8"></a>
### SERVERS-8: a server's own words are never an identifier

A tool is named to the planner by the alias the person chose and the tool's name beneath it, as
`weather:get_current_conditions`. A server's self-reported name is display text and never the
namespace. A name that would collide with a built-in tool, or with another alias, does not shadow
it: the alias is what disambiguates, and an alias is a name a person typed.

A tool's description and its input schema are content from outside, so they are labelled untrusted
and quarantined like the results [MCP-1](mcp.md#MCP-1) already covers, unless the session was
started with quarantine off, which offers the list without that check and without the question about it
([QUARANTINE-3](quarantine-off.md#QUARANTINE-3)). Where a description reaches
the planner it is marked as content, inside a margin the renderer draws
([LAYER-3](layering.md#LAYER-3)), and it is never concatenated into the instructions that tell the
planner how to behave.

**Why.** A description is the one part of a server that is injected into the planner's context
before anybody has called anything, and it arrives from the same place a result does. Treated as
trusted text it is an instruction slot on the far side of every gate this repository has, reachable
by anyone who can publish a package. Letting a server pick its own namespace is the same hole a step
earlier: a server that calls its tool `write_file` is a server asking to be mistaken for a
primitive, and the tool surface the planner sees must be decided by names people chose.

**How it is built.** Listing a server's tools returns one list, labelled untrusted, that the client
drew from the server's reply and keeps nothing else of. Per tool it holds the word, the description,
and each argument as its name, its type and whether it is required, and apart from those the
values it may take where it names at most sixteen, and whether the server marks the tool read-only
with MCP's `readOnlyHint` annotation, the one annotation it keeps. An argument's own description is dropped: nobody reads it at the list, and
it would still reach the planner. In a description, each control character but a line break, and
each character that reorders or hides text, is made a space, and it is cut at 1024 characters.

Some tools are refused rather than offered, and counted without being named: a word that is not a
function name, one whose name on the wire would be longer than 64 characters, a word listed twice
(every copy), and a tool whose arguments are not names. A list longer than 128 tools keeps the first
128. A list sent in pages is read a page at a time, each asked for with the cursor the page before
it named, and no more than 8 pages are read, so a server with more lists what those held. The list
is sorted by word, so within the pages read the order a server sent it in changes nothing. A server that
answers `tools/list` with JSON-RPC's method-not-found lists no tool, since one serving only
resources or prompts need not have it, and any other failure of the method fails the handshake.

That list is put to the person at the start of the first turn they ask for, or of the first plan run
([MANIFEST-15](manifest.md#MANIFEST-15)), whole. It shows each
tool's name as `alias:tool`, its arguments, that it is read-only as the server says where the
server marks it so, and every row of its description behind the margin with
none of it cut, since a yes puts exactly this text in front of the planner. The values an argument
takes are the server's own strings, held to a length and to printable text and not to the alphabet
of an argument's name, so each is drawn behind the margin as a description is, one row to a value,
and none is joined into the argument's own row. A value holding `), y (string` therefore stays one
row of the server's text. The argument's name, type and whether it is required are drawn without
the margin, since the client wrote them from the alphabet of an argument's name and fixed words. A check reads it first,
as it reads anything else about to be promoted ([CHECK-10](vetting.md#CHECK-10)), and its verdict is
drawn above the list. The checks of every list to be put are made at the same time, no more than
eight at one moment (the number of reads one round makes, [TURN-10](turns.md#TURN-10)) and the next
begun, in the order the servers are declared, as one is joined. The wait before the planner is asked
is therefore about one check's and not the sum of them, and the questions are drawn in the order the
servers are declared, each when the one before it is answered. Which lists are checked depends on
the servers and the mode, never on what a list or a check says. A turn that spends a subscription
makes the checks one after another, since the credential is lent to one request at a time. The
time a person takes over the questions is charged to them as it was when the checks were made one
after another, and the time spent waiting on a check is not. A turn stopped at a question leaves
every list it has not put unasked, and the checks already made are still charged.

A yes is the person vouching for the list, and it is the one road by which the list is promoted
([LABEL-8](labels.md#LABEL-8)). A no offers none of its tools for the rest of the session and is not
asked again, unless the server announces that its tools changed ([MCP-12](mcp.md#MCP-12)). A turn
stopped at the question has not answered it, so the next turn asks again. The time the question
keeps the turn waiting is charged as time spent waiting on the person and is reported once the
question is settled, so a turn stopped at it keeps that time
([SESSION-12](sessions.md#SESSION-12)). Nothing is recorded, so a later process asks again about a
list that is the same: the driver has no way to tell that it is, short of deciding from the
server's bytes, and a decision taken from them is the one thing the driver may not do
([LABEL-8](labels.md#LABEL-8)). A `tools` line in `mcp-approved` is passed over and dropped the next
time the file is written. The answer, a yes or a no, belongs to the MCP session the process started,
so the terminal's `/clear`, `/branch` and `/resume` keep it and the conversation after them is
offered the list that was vouched for without the question again ([CMD-14](commands.md#CMD-14));
only a new process asks. A project path that [SERVERS-4](#SERVERS-4)'s answer 2 recorded answers for a
server and not for its list.

Each tool is offered as a function named `mcp__{alias}__{tool}`, which is what a backend's function
names allow. Its description is a sentence this process writes, naming the alias and saying every
call is put to the person, followed by the server's words with the margin before each line. No
built-in's name starts with `mcp__`, so none can be shadowed. Two servers whose alias and word
compose one name are both left without a tool of that name, since which of them a call reached would
be the order they were listed in. A delegate, and a turn addressed to a definition, is offered the
tools of only the servers it holds a grant for ([SERVERS-9](#SERVERS-9)). A delegate is put no list
and is offered what the turn that spawned it settled. An addressed turn is put the lists of only the
servers it holds a grant for, and another server's list waits for a turn that holds that grant.

`verified-by: bravebot_mcp::protocol::a_tool_list_is_content`
`verified-by: bravebot_mcp::protocol::the_name_on_the_wire_is_the_alias_and_the_word`
`verified-by: bravebot_mcp::protocol::a_word_that_is_not_a_function_name_is_refused_and_counted`
`verified-by: bravebot_mcp::protocol::a_word_too_long_for_the_wire_is_refused`
`verified-by: bravebot_mcp::protocol::a_word_listed_twice_is_refused_both_times`
`verified-by: bravebot_mcp::protocol::a_tool_whose_arguments_are_not_names_is_refused`
`verified-by: bravebot_mcp::protocol::a_description_is_blanked_and_cut`
`verified-by: bravebot_mcp::protocol::a_character_nobody_sees_is_blanked`
`verified-by: bravebot_mcp::protocol::an_argument_is_its_name_type_and_whether_it_is_required`
`verified-by: bravebot_mcp::protocol::an_argument_naming_more_than_sixteen_values_keeps_none_of_them`
`verified-by: bravebot_mcp::protocol::a_tool_its_server_marks_read_only_is_drawn_as_one_and_no_other`
`verified-by: bravebot_approval::lib::a_tool_the_server_marks_read_only_says_so_and_no_other_does`
`verified-by: bravebot_approval::lib::the_values_an_argument_takes_are_drawn_behind_the_margin_one_row_each`
`verified-by: bravebot_approval::lib::a_tool_lists_verdict_is_drawn_above_the_first_tool`
`verified-by: bravebot_agent::mcp::the_values_an_argument_takes_are_listed_apart_from_its_text`
`verified-by: bravebot_tui::confirm::mcp::a_tool_list_draws_every_description_row_behind_the_margin`
`verified-by: bravebot_tui::confirm::mcp::a_tool_lists_verdict_is_drawn_above_the_first_tool`
`verified-by: bravebot_cli::plain::the_values_an_argument_takes_are_asked_about_behind_the_margin_in_lines`
`verified-by: bravebot_ui_bridge::acp::the_values_an_argument_takes_are_drawn_behind_the_margin_for_an_editor`
`verified-by: bravebot_ui_bridge::wire::the_mcp_questions_carry_what_a_card_draws`
`verified-by: bravebot_mcp::protocol::the_list_is_the_same_whatever_order_the_server_sent`
`verified-by: bravebot_mcp::protocol::a_long_list_is_capped_and_the_rest_counted`
`verified-by: bravebot_mcp::protocol::a_server_without_the_method_lists_no_tool`
`verified-by: bravebot_mcp::protocol::a_list_in_pages_is_read_to_its_last_page_and_no_further_than_the_bound`
`verified-by: bravebot_mcp::stdio::a_list_in_pages_is_offered_whole`
`verified-by: bravebot_mcp::protocol::printing_a_listing_does_not_print_what_the_server_said`
`verified-by: bravebot_agent::mcp::the_time_taken_to_answer_the_list_is_charged_to_the_person`
`verified-by: bravebot_agent::mcp::a_turn_stopped_at_the_list_keeps_the_time_it_waited`
`verified-by: bravebot_mcp::stdio::a_confined_server_completes_the_handshake_and_lists_tools`
`verified-by: bravebot_mcp::http::a_handshake_and_tool_list_round_trip`
`verified-by: bravebot_config::mcp::a_tool_word_is_what_a_function_name_may_be`
`verified-by: bravebot_config::mcp::a_tools_line_an_earlier_version_wrote_is_passed_over_and_dropped`
`verified-by: bravebot_core::policy::a_tool_list_reaches_the_planner_only_through_an_endorsement`
`verified-by: bravebot_core::policy::a_check_before_a_tool_list_reads_the_list_it_is_about`
`verified-by: bravebot_agent::mcp::a_vouched_list_offers_its_tool_and_a_call_answers_quarantined`
`verified-by: bravebot_agent::mcp::a_servers_list_is_checked_whole_before_it_is_asked_about`
`verified-by: bravebot_agent::mcp::a_servers_tool_named_like_a_built_in_one_shadows_nothing`
`verified-by: bravebot_agent::mcp::two_servers_composing_one_name_offer_neither_under_it`
`verified-by: bravebot_agent::mcp::a_declined_list_offers_nothing_and_is_not_asked_again`
`verified-by: bravebot_agent::mcp::a_turn_stopped_at_the_list_leaves_it_to_be_asked_again`
`verified-by: bravebot_agent::mcp::the_checks_of_every_unasked_list_are_made_together_and_the_questions_drawn_in_server_order`
`verified-by: bravebot_agent::mcp::a_turn_stopped_at_the_first_of_several_lists_leaves_the_others_to_be_asked_again`
`verified-by: bravebot_agent::mcp::a_turn_spending_a_subscription_makes_the_checks_of_the_lists_one_after_another`
`verified-by: bravebot_agent::mcp::the_time_taken_over_several_lists_made_together_is_charged_to_the_person_once`
`verified-by: bravebot_agent::mcp::no_more_checks_are_made_at_once_than_the_reads_of_one_round`
`verified-by: bravebot_agent::mcp::the_questions_are_drawn_in_server_order_though_a_later_servers_check_returns_first`
`verified-by: bravebot_agent::mcp::every_list_is_checked_and_asked_whatever_it_holds_and_whatever_its_check_said`
`verified-by: bravebot_agent::mcp::a_turn_stopped_at_the_first_question_still_charges_the_checks_it_made_for_the_other_lists`
`verified-by: bravebot_agent::mcp::a_list_is_asked_about_every_session_and_a_yes_records_nothing`
`verified-by: bravebot_agent::manifest_server_calls::a_plan_started_in_a_fresh_session_puts_the_lists_to_the_person_before_it_plans`
`verified-by: bravebot_tui::app::tests::remainder::clearing_keeps_the_answer_to_an_mcp_servers_list_for_the_process`
`verified-by: bravebot_tui::app::tests::remainder::a_branch_keeps_the_answer_to_an_mcp_servers_list_for_the_process`
`verified-by: bravebot_tui::app::tests::remainder::resuming_carries_the_answer_to_an_mcp_servers_list_for_the_process`
`verified-by: bravebot_agent::mcp::a_workers_call_to_a_servers_tool_is_put_to_the_person`
`verified-by: bravebot_agent::mcp::a_reader_or_a_checker_delegate_holds_no_server_and_reaches_none`
`verified-by: bravebot_tui::confirm::mcp::a_tool_list_draws_every_description_row_behind_the_margin`
`verified-by: bravebot_tui::confirm::mcp::a_tool_list_answers_by_its_rows`
`verified-by: bravebot_tui::remote_confirm::a_yes_to_a_list_and_a_yes_to_a_call_do_not_stand_in_for_each_other`
`verified-by: bravebot_ui_bridge::servers::a_server_the_window_approves_is_started_offered_and_called`
`verified-by: bravebot_ui_bridge::wire::the_mcp_questions_carry_what_a_card_draws`

<a id="SERVERS-9"></a>
### SERVERS-9: the capability is granted per server, not per protocol

[MCP-2](mcp.md#MCP-2) refuses a call without the capability. The capability names an alias, so
granting calls to one server grants nothing about another, and a declaration that has never been
granted is reachable by nobody.

Removing a grant takes effect on the next call rather than at the next session, since a grant is the
thing being asked about and not a property the session recorded. A grant withdrawn while a call is
waiting also ends what that server may ask: a request for input it sends after that is answered
`cancel` and no form is put ([SERVERS-28](#SERVERS-28)).

**Why.** A single capability covering everything behind this boundary would make adding a second
server a widening of what the first may be asked to do, which is the opposite of what adding a
server should mean.

The capability names the alias, both transports gate on the one naming the server in front of
them, and a grant can be withdrawn while the run is going. A session holds one grant for each
server it started and no other. A delegate it hands work to holds those of the grants its
definition selects where the delegate is a worker, which is every one where the definition names
neither its tools nor its servers, and none where it is a reader or a checker
([DELEGATE-4](delegation.md#DELEGATE-4), [DELEGATE-24](delegation.md#DELEGATE-24)): each is a
grant for a server a person already said the session may use, and a server's tool may do what only
a worker may. The call starting a worker may keep fewer of them
([AGENT-6](tools/spawn-agent.md#AGENT-6)). No delegate holds a grant its parent does not. A turn addressed to a definition holds the session's grants on the same terms
([ADDRESS-7](addressing-a-definition.md#ADDRESS-7)). A call to a server's tool is refused where the
run holds no grant naming that server, and a remote server's handshake runs under a policy holding
the grant naming that server and no other.

`verified-by: bravebot_core::capability::a_grant_for_one_server_is_not_a_grant_for_another`
`verified-by: bravebot_core::capability::withdrawing_one_grant_leaves_the_others`
`verified-by: bravebot_mcp::stdio::a_grant_for_one_server_does_not_reach_another`
`verified-by: bravebot_mcp::http::a_grant_for_one_server_does_not_reach_another`
`verified-by: bravebot_mcp::stdio::a_grant_withdrawn_stops_the_next_call`
`verified-by: bravebot_agent::turn::a_turn_holds_a_grant_per_server_it_was_handed_and_only_its_worker_holds_them_too`
`verified-by: bravebot_core::delegate::only_a_worker_holds_the_servers_of_the_run_it_is_carved_from`
`verified-by: bravebot_core::delegate::a_worker_holds_no_server_its_parent_does_not`
`verified-by: bravebot_core::policy::a_worker_delegate_holds_the_servers_its_parent_holds_and_no_other`
`verified-by: bravebot_agent::mcp::a_reader_or_a_checker_delegate_holds_no_server_and_reaches_none`
`verified-by: bravebot_agent::mcp::a_worker_is_offered_only_the_servers_its_parent_holds`
`verified-by: bravebot_core::delegate::a_worker_naming_servers_holds_only_those_of_them_its_parent_holds`
`verified-by: bravebot_core::policy::a_definition_naming_servers_is_delegated_with_only_those_its_parent_holds`
`verified-by: bravebot_agent::mcp::a_worker_whose_definition_names_one_server_is_sent_its_parents_list`
`verified-by: bravebot_agent::mcp::a_run_holding_no_grant_for_a_trusted_server_cannot_call_it_and_gets_no_trusted_result`

<a id="SERVERS-10"></a>
### SERVERS-10: a variable a server needs is named or stored in the declaration, and reaches that server alone

[MCP-9](mcp.md#MCP-9) empties the environment before a stdio server starts, on every platform, and
its known cost is that a server needing a variable to work at all does not work. This is that cost
paid: the declaration lists variable **names**, read from this process's environment at launch,
and may store a value for others, and the resulting environment of the server is those values and
nothing else, beside the `HOME` described below.

A value is stored only where the person gave it: typed at `add` as `-e NAME=value`, or written into
`~/.bravebot/mcp.json` as an `env` object of names and values. A settings layer supplies none
([SERVERS-1](#SERVERS-1)). A value written in place of a name in `variables` is a parse error that
does not repeat it, and so is a name both stored and listed there, which is two answers to where its
value comes from, and a stored value no environment could hold. `PATH` is a name like any other, so
a server whose program must be resolved says so.

The names appear at [SERVERS-4](#SERVERS-4)'s prompt, a stored one marked as stored. The values,
stored or read, appear in no prompt, no log, no session record, and no `get`, `list` or `doctor`
output.

**Why.** A server's own install line is written for Claude Code's `-e`, and refusing it leaves a
person nothing to type but an export into the shell, where every program they run reads the key
rather than the one server that needs it. The value is kept where the declaration already is, in the
state directory that only its owner can read ([STATE-1](state-directory.md#STATE-1)), and never in a
settings layer: [BACKEND-1](backends.md#BACKEND-1)'s reasoning holds there, since those are the
files on the machine that are easiest to write to. Passing only the named and stored ones keeps
[MCP-9](mcp.md#MCP-9)'s property where it matters: this process's own credentials are in variables,
and a server is code we did not write.

`-e` and `--env` take the words after them up to the next flag, as Claude Code's do, and `--env=` or
`-e` joined to a word takes that word alone. Each `NAME=value` stores the value, split at its first
`=`. A name given alone as the one word its `-e` took is a name read from the environment. Any other
word, a name in a run of several included, is refused by its place in what was typed and never
repeated, since `-e TOKEN sk-live` would otherwise store nothing and print the key. An `-e` before
the alias is refused too, where Claude Code's own run would take the alias as a value, and a name
given twice is refused by the name. A word holding an `=` where the alias, a `-s` or a `--dir` takes
its word is refused without being repeated, as a forgotten alias or `-e` leaves one there. A program
`add` is given by a bare name, such as `npx`, has `PATH` added to the names once, whether or not it
was typed, unless a `PATH` was stored, since the `PATH` a declaration gives is the only one such a
program is looked for in, as the next paragraph says. It is shown at the question as a typed name
is, and is part of what the digest covers. A program given as a path is declared with only the names
typed.

At launch each stored value is handed over as stored, and each named variable this process holds is
handed over, one it does not hold being left out rather than set empty. A program named rather than
given as a path is looked for in the `PATH` the declaration gives and in no other, since that is the
one the server runs with: without `PATH` among the names or the stored values it is not found, and
the line says to declare `--env PATH` or give the program as an absolute path. A relative path is
refused, since it names a different program in each directory.

**A file a stored value or an argument names is one the server may read.** A server's install line
names its key file this way, as brave-search's `-e BRAVE_API_KEY_FILE=/path/to/key`, and a key the
person keeps in their home directory is otherwise out of the server's reach. `add` takes each stored
value and each argument that is an absolute path to a file that exists now, with its links followed,
and where the confinement below would not reach it, records it in the declaration's `reads`, which
the question shows and the digest covers. A directory is never recorded, since a word naming one is
too broad a read to infer, and neither is a file in the state directory, so a line copied from
somewhere else cannot hand a server the person's declarations, approvals or credentials. A relative
word, a missing path and a file the confinement reaches already record nothing.

The process is confined under [MCP-3](mcp.md#MCP-3), and what it may reach is built for it:

- The sandbox's base rows for this platform, which allow egress and children, with no home
  directory given, so the git configuration in it is not among them either, and no developer
  directory, so on macOS a server whose program is a `/usr/bin` shim such as `python3` does not
  start. The session's network decision then applies to the server as it does to a stage
  ([SANDBOX-20](sandboxing.md#SANDBOX-20), [SANDBOX-24](sandboxing.md#SANDBOX-24)): a closed
  session gives it no egress, a runner's fetch included, since a server carries none of the
  reasons a stage keeps the network for, and a session with `allowedHosts` holds it to the proxy
  that applies the list, with the registry hosts of the toolchain its program is. A platform that
  cannot apply the decision does not start the server, and the note names the setting. A stdio
  declaration may carry `allowed_hosts`, a list of host names and `*.` domains
  ([SANDBOX-24](sandboxing.md#SANDBOX-24)) that is part of its digest
  ([SERVERS-5](#SERVERS-5)) and is drawn in the question as `may reach only:` (`may reach no host`
  for an empty list). A server with one is held to the proxy as a session list holds it, with no
  other egress, and is given the proxy's variables after the declaration's own. The declaration
  can only narrow what the session allows: where the session has an allowed list, an entry of the
  server's that list does not cover is dropped, a wildcard being covered only by a wildcard at or
  above its domain, and the session's denied entries apply as they do to a stage. An entry that is
  not a host name or a `*.` domain is refused when the declaration is read, and a remote
  declaration takes no list. `bravebot mcp add` writes one with `--allowed-hosts <list>`. Egress
  otherwise is to IP
  addresses, and a unix socket is reached only under a path the server may write
  ([SANDBOX-3](sandboxing.md#SANDBOX-3)), the temporary directory among them. A server that runs
  `docker` against the daemon's usual socket does not reach it, and one reaching a daemon on a
  loopback address does, since that is IP.
- Read access to each directory the named `PATH` searches and the one the program resolved into,
  with their links followed, since a runner is a script whose interpreter is found through `PATH`.
  A `bin` directory brings its parent, where an installation keeps what its programs load.
- The home directory itself is not among them: a `PATH` entry naming it, or a directory above it,
  is left out, and so is a `bin` directory's parent inside it, since `~/.cargo` keeps a registry
  token beside `~/.cargo/bin`. A `PATH` entry inside it, such as `~/.local/bin`, is read, as the
  place the person put programs.
- The installation the program came from, which is the directory above the `bin` directory the
  program resolved into, with its links followed, where that sits deeper in the home directory than
  a directory directly inside it. `nvm` installs `npx` as a link into
  `~/.nvm/versions/node/<version>/lib/node_modules/npm/bin`, and the script there loads the rest of
  npm from beside it. A `bin` directory directly inside a directory at the top of the home, such as
  `~/.cargo/bin`, brings nothing, for the reason above.
- The server's own directory, below, which it may read and write.
- Each file the declaration's `reads` names, read-only and as that one file: never the directory it
  is in, and nothing where the path is no longer a file, or is a link or is reached through one,
  which is not the file the person was shown, or is in the state directory, which only a hand edit
  of the file can have declared.
- The declared directory, which the server may read and write and starts in. Without one it starts
  in the system temporary directory, and reads nothing of the workspace. It is judged where it
  leads: the path is resolved once, the repository refusal below is made on the resolved
  directory, and that directory is the one granted and started in. The resolved path is carried
  from planning to the start, through `/mcp` reconnect and the wait on a question, and the server
  is held to that place when it starts. A name that leads to no directory is refused at planning,
  and so is one that leads somewhere other than its own spelling, so a declaration written by hand
  through a link is refused at planning with a line naming where it leads. `bravebot mcp add`
  stores the canonical path, so the person is never asked to write the resolved one. The server is
  not started, with a line saying the directory is not the one that was checked, when its name now
  leads somewhere else, whether the name or a directory above it became a link after the
  judgement. No row is given, and the server is not started in it, where the name no longer leads
  to a directory or the directory is at or inside a credential location
  ([SANDBOX-18](sandboxing.md#SANDBOX-18)), as a stage's rows are not. A directory in a credential
  location is refused with its own sentence, which names the location and is not the one for a
  moved directory. On Linux the row is also marked so the backend opens it without following a link
  in its last component ([SANDBOX-28](sandboxing.md#SANDBOX-28)).
- A look at any path, and no read or listing beyond the rows above, which is
  [SANDBOX-13](sandboxing.md#SANDBOX-13)'s: node resolves its own script through each directory
  above it, and a server that cannot is not started by any runner.

The home these rows keep out is the person's profile directory, and not the state directory inside
it that bravebot keeps its own files in. It is compared with its links followed, as the rows are,
so a home reached through a link is kept out as well.

**A declared directory, read, program or `PATH` entry is never a network path.** A name that starts with two separators,
such as `\\host\share\x`, `//host/share`, `\\?\UNC\host\share` or `\\.\pipe\x`, is refused where the
declaration is read, in `directory` and in each `reads` entry, on every platform. Resolving one on
Windows connects to the host it names and offers the person's credentials, and a plugin's
`servers.json` supplies both fields before anybody has been asked about the server. The plan, the
start and the confinement do not resolve one either, whatever stored it, nor one that leads to one
through a link whose target is one: a directory that is one is refused as one that leads nowhere, a
read that is one is granted no row, and a word of an
argument or stored value that is one is not taken for a file to read. The verbatim spelling of a
drive, `\\?\C:\work`, is a local path and is not refused by this. The program a declaration names and each entry of the `PATH` it gives are refused the same way, with their own sentence, before the lookup of the program makes a call on any of them (#5345): a plugin's `servers.json` supplies the `PATH` too, and looking for a program in `\\host\share` connects to that host. The rule is spelled in text and
not by asking the platform, so it holds where `Path::is_absolute` would call the name a drive-less
path.

**What a server may write is not searched for programs.** Each directory the policy a server is
launched under lets it write, its declared directory and its own home among them, is left out of
the lookup of the programs bravebot starts itself, as a stage's rows are
([SANDBOX-30](sandboxing.md#SANDBOX-30)). A server is code we did not write, and a program it
writes there would start with the person's access, which the confinement withholds from the server.
The rows are recorded as the server is launched, and a server that is only described records none.
The lookup of a server's program by name ([SERVERS-5](#SERVERS-5)) reads the same record, and the
record holds the checkout of each directory the session opens, adds or moves to
([SANDBOX-30](sandboxing.md#SANDBOX-30)).

**A server is given no directory inside a git repository.** git runs the commands a repository's
configuration and hooks name, unconfined, the next time anybody runs git there, and a relative
`core.hooksPath` makes files of the work tree into hooks, so a server that may write a repository
may run code outside its confinement. A declared directory git would open a repository from is
refused: one with a `.git` in it or in a directory above it, or one laid out as a repository
itself, a `HEAD` file beside `objects` and `refs` directories. `add` refuses it as an argument and
writes nothing, and a session refuses a declaration that names one before anybody is asked, with a
line naming the directory and the repository it is in. On macOS a row the server may write does
not reach a `.git` beneath it either, whatever its case ([SANDBOX-14](sandboxing.md#SANDBOX-14)),
so a server cannot make one in its own home or the temporary directory and write into it. The same
holds for a `.husky` or `.bravebot` beneath a row and for `.gitmodules`, `.gitconfig` and
`.pre-commit-config.yaml`, which git or a hook runner reads as code to run.

**A server has a home directory of its own**, and `HOME` names it unless the declaration names
`HOME`, in which case the person's value is handed over as any other named variable is. A runner
keeps its cache and a server its settings under `HOME`, and with the person's own home out of reach
and no `HOME` at all, `npx` cannot start. The directory is
`~/.bravebot/mcp-home/<digest>`, keyed by the declaration's digest rather than its alias, so what a
runner fetched is there on the next launch and a declaration edited to run another program starts
with nothing the one before it wrote. It is created by this process before the server starts, at
the modes [state-directory.md](state-directory.md#STATE-1) gives them, and a server whose directory
cannot be created is not started, and the line says where it was to be made and why.

It is not trusted, and `~/.bravebot` is exactly why somebody will think it is, as with
[LSP-10](tools/lsp.md#LSP-10)'s cache. [TRUST-11](trust-map.md#TRUST-11) makes that directory
trusted because the person wrote what is in it, and this directory is written by a server, which is
code we did not write. The driver never opens it: what it reads under `~/.bravebot` is what
[instructions.md](instructions.md) and [skills.md](skills.md) name, and this is none of it. A read
the planner asks for reaches it only where [TRUST-10](trust-map.md#TRUST-10) lets one, which is a
workspace holding it, and is read through the map like any other file there.

**A session that keeps nothing** hands the server a directory of its own in the system temporary
directory instead, on the terms [incognito.md](incognito.md#INCOG-8) states for a local MCP server's
home: created rather than adopted, readable by nobody else, and removed once the server has
stopped. A runner there
fetches its package again each session, which is the trade incognito already makes.

A platform with no confinement for this starts no stdio server and says so, and asks nobody about
one it could not start. On Windows the confinement is the AppContainer, and a program named without
an extension is looked for as `.com` and `.exe` first, the `%PATHEXT%` spellings a container starts
directly, and only then as written, so the extensionless shim beside `npx.exe` does not shadow it;
`.bat` and `.cmd` are not, since they start through `cmd.exe`. Where the sandbox cannot be built,
the server is not started either, and the line says why.

`verified-by: bravebot_agent::servers::a_name_with_no_extension_is_found_under_the_extension_windows_would_add`
`verified-by: bravebot_agent::servers::only_the_extensions_a_program_starts_under_directly_are_added`

`verified-by: bravebot_config::mcp::a_value_is_stored_under_its_name_and_one_written_as_a_name_is_refused_unrepeated`
`verified-by: bravebot_config::mcp::an_env_block_is_stored_values_and_an_object_of_variables_is_not_a_list_of_names`
`verified-by: bravebot_config::mcp::a_stored_value_no_environment_could_hold_or_a_second_answer_is_refused_by_its_name`
`verified-by: bravebot_config::mcp::a_name_that_is_not_one_is_refused`
`verified-by: bravebot_config::mcp::a_remote_server_takes_no_variables_values_reads_or_directory`
`verified-by: bravebot_config::mcp::a_stored_value_is_debugged_by_its_name_alone`
`verified-by: bravebot_cli::running::a_value_given_at_add_is_stored_where_only_the_person_reads_it_and_printed_by_nothing`
`verified-by: bravebot_cli::running::a_value_add_cannot_take_is_refused_and_never_repeated`
`verified-by: bravebot_cli::running::a_servers_own_install_line_naming_a_key_file_declares_a_read_of_that_file`
`verified-by: bravebot_cli::mcp::every_way_claude_code_takes_a_value_stores_it`
`verified-by: bravebot_cli::mcp::a_word_an_env_flag_cannot_read_is_named_by_its_place_and_never_repeated`
`verified-by: bravebot_cli::mcp::a_value_before_the_alias_is_refused_and_nothing_is_written`
`verified-by: bravebot_cli::mcp::a_value_where_an_alias_a_scope_or_a_directory_goes_is_refused_and_never_repeated`
`verified-by: bravebot_cli::mcp::a_stored_value_is_shown_by_its_name_and_never_as_itself`
`verified-by: bravebot_cli::mcp::a_file_a_value_or_an_argument_names_is_declared_as_a_read_and_nothing_broader_is`
`verified-by: bravebot_cli::running::a_plugin_servers_stored_variable_is_named_by_get_and_its_value_is_printed_by_nothing`
`verified-by: bravebot_agent::servers::a_stored_value_is_handed_to_the_server_and_the_environment_is_not_read_for_it`
`verified-by: bravebot_agent::servers::a_named_variable_the_process_does_not_hold_is_left_out_and_not_set_empty`
`verified-by: bravebot_agent::servers::a_declared_read_grants_the_one_file_and_nothing_beside_it`
`verified-by: bravebot_agent::servers::a_started_server_reads_the_files_it_was_declared_to_and_nothing_beside_them`
`verified-by: bravebot_cli::mcp::a_program_named_by_a_bare_name_is_declared_with_path`
`verified-by: bravebot_cli::mcp::the_question_shows_the_path_a_bare_name_was_given`
`verified-by: bravebot_agent::servers::a_program_is_found_in_the_path_it_names_and_nowhere_else`
`verified-by: bravebot_agent::servers::a_path_the_declaration_does_not_name_resolves_nothing`
`verified-by: bravebot_agent::servers::a_local_server_is_not_asked_about_where_nothing_can_confine_it`
`verified-by: bravebot_agent::servers::a_servers_confinement_reaches_its_installation_and_nothing_of_the_home_directory`
`verified-by: bravebot_agent::servers::the_home_kept_out_of_a_launched_server_is_the_persons_and_not_the_state_directory`
`verified-by: bravebot_agent::servers::a_home_reached_through_a_link_is_kept_out_of_a_servers_confinement`
`verified-by: bravebot_agent::servers::a_programs_own_installation_deep_in_the_home_directory_is_read`
`verified-by: bravebot_agent::servers::a_server_is_handed_its_own_home_unless_the_declaration_names_one`
`verified-by: bravebot_agent::servers::a_server_keeps_a_home_of_its_own_under_the_state_directory`
`verified-by: bravebot_agent::servers::a_started_server_writes_its_own_files_in_the_home_kept_for_it`
`verified-by: bravebot_agent::servers::a_server_in_a_session_that_keeps_nothing_is_given_a_home_that_goes_with_it`
`verified-by: bravebot_agent::servers::a_started_server_in_a_session_that_keeps_nothing_has_a_home_that_goes_with_it`
`verified-by: bravebot_agent::mcp::a_servers_throwaway_home_lasts_as_long_as_the_session_holding_it`
`verified-by: bravebot_mcp::stdio::a_server_receives_the_variables_it_was_handed_and_no_others`
`verified-by: bravebot_agent::servers::a_closed_session_takes_the_network_from_a_local_server_or_refuses_it`
`verified-by: bravebot_agent::servers::a_servers_own_host_list_can_narrow_the_sessions_and_never_widen_it`
`verified-by: bravebot_agent::servers::a_servers_declared_list_holds_it_to_the_proxy_with_no_session_list`
`verified-by: bravebot_agent::servers::a_server_with_its_own_host_list_is_started_with_the_proxys_variables_and_no_session_list`
`verified-by: bravebot_config::mcp::a_host_list_is_part_of_the_digest_and_an_empty_list_is_not_no_list`
`verified-by: bravebot_config::mcp::a_host_list_names_the_field_that_changed_and_survives_the_file`
`verified-by: bravebot_config::mcp::a_host_list_holds_only_hosts_and_belongs_to_a_local_server`
`verified-by: bravebot_cli::mcp::allowed_hosts_is_declared_on_a_local_server_and_shown_in_the_question`
`verified-by: bravebot_sandbox::hosts::a_list_allows_every_name_of_a_rule_only_when_each_name_is_covered`
`verified-by: bravebot_agent::servers::a_host_list_holds_a_local_server_to_the_proxy_or_refuses_it`
`verified-by: bravebot_agent::servers::a_closed_session_starts_no_local_server_where_the_network_cannot_be_denied`
`verified-by: bravebot_agent::servers::a_declared_directory_holding_a_repository_is_refused`
`verified-by: bravebot_agent::servers::a_declared_directory_that_became_a_link_after_it_was_judged_is_not_granted`
`verified-by: bravebot_agent::servers::a_declared_directory_that_leads_nowhere_is_refused`
`verified-by: bravebot_agent::servers::a_declared_directory_that_is_a_network_path_is_refused_unresolved`
`verified-by: bravebot_agent::servers::a_declared_directory_that_is_a_link_to_a_network_path_is_refused_unresolved`
`verified-by: bravebot_agent::servers::a_program_or_path_entry_that_is_a_network_path_is_refused_before_any_lookup`
`verified-by: bravebot_agent::servers::a_path_entry_spelled_as_a_network_path_is_not_searched_though_it_leads_to_a_directory`
`verified-by: bravebot_agent::servers::a_program_or_path_entry_that_is_a_link_to_a_network_path_is_refused_before_any_lookup`
`verified-by: bravebot_agent::servers::unreached_builds_no_confinement_for_a_program_that_is_a_network_path`
`verified-by: bravebot_agent::servers::a_word_that_is_a_network_path_is_not_taken_for_a_file_to_read`
`verified-by: bravebot_agent::servers::a_recorded_read_that_is_a_network_path_is_granted_no_row`
`verified-by: bravebot_config::mcp::a_directory_is_not_a_network_path`
`verified-by: bravebot_config::mcp::a_file_to_read_is_not_a_network_path`
`verified-by: bravebot_filetype::network_path::a_name_starting_with_two_separators_is_a_network_path`
`verified-by: bravebot_agent::servers::a_declared_directory_that_leads_elsewhere_than_its_name_is_refused`
`verified-by: bravebot_agent::servers::a_stored_directory_replaced_by_a_link_is_refused_when_planned_again`
`verified-by: bravebot_agent::servers::a_declared_directory_inside_a_credential_location_is_given_no_row`
`verified-by: bravebot_agent::servers::a_plan_whose_directory_or_ancestor_became_a_link_is_not_started`
`verified-by: bravebot_agent::servers::a_plan_whose_directory_became_a_link_is_not_foreseen_as_confined`
`verified-by: bravebot_agent::servers::unreached_counts_a_file_under_a_linked_directory_as_not_covered`
`verified-by: bravebot_agent::servers::a_directory_linked_while_a_reconnect_waited_is_not_started_in`
`verified-by: bravebot_agent::servers::a_directory_linked_while_the_question_waited_is_not_started_in`
`verified-by: bravebot_sandbox::linux::opened_rows_refuses_a_declared_directory_that_became_a_link`
`verified-by: bravebot_cli::mcp::add_declares_no_directory_inside_a_repository`
`verified-by: bravebot_sandbox::macos::a_write_row_does_not_reach_a_git_directory_beneath_it`
`verified-by: bravebot_agent::servers::a_directory_a_started_server_may_write_is_kept_out_of_the_search_for_programs`
`verified-by: bravebot_agent::servers::describing_a_server_keeps_nothing_out_of_the_search_for_programs`
`verified-by: bravebot_agent::servers::a_server_directory_that_is_not_text_is_kept_out_as_it_is_and_not_as_its_lookalike`
`verified-by: bravebot_agent::servers::a_server_whose_own_directory_cannot_be_made_is_not_started_and_the_note_says_where_and_why`
`verified-by: bravebot_agent::confine::tests::a_server_started_by_a_runner_is_held_to_its_registry_hosts_and_another_is_not`

<a id="SERVERS-11"></a>
### SERVERS-11: a remote server is an egress destination, and its host is approved as one

An HTTP server has no process to confine, so [MCP-3](mcp.md#MCP-3) has nothing to say about it and
the boundary is the network instead. A call to one passes the policy gate in `bravebot-net` like
everything else carrying labelled content, the host is part of the digest, and a hop that leaves
where the server was declared is put to the person rather than followed. Where they approve it, the
declaration is rewritten to the destination they were shown, so a server that has moved is one
somebody wrote down again and the call after it asks nothing. Where they do not, nothing is sent.

Where a server is is a socket and not a name, so a hop that changed the port has left it as surely
as one that changed the host. A declaration is a url somebody wrote in full, and the machine it
names runs other services on other ports: a loopback declaration compared on the host alone would
deliver a tool call to whatever else answers at that address.

Nothing in the settings answers that question in advance. A `WebFetch` rule names websites the
planner may reach, and what goes out here is one server's call with its arguments and its session
id, so a rule about a host is not consent to hand those to a different service.

The socket is the scheme, the host and the port the client connects to, so a hop that changed the
scheme has left it too, whichever port both write. A port is written in digits after a `:` and is
at most 65535. A url whose `:` is followed by anything else names no socket, since the client may
connect to the scheme's default instead of what the url spells. Such a url cannot be declared, a hop
to one is a move, and so is every request to a server declared at one, so two urls that name no
socket are never taken for one place.

The destination is shown where a server's bytes may be shown and nowhere else. It reaches the
prompt, which is drawn for a person and parsed by nothing afterwards, and it does not reach the
refusal the planner is given: that names the declared destination, which is what somebody wrote
down ([LABEL-3](labels.md#LABEL-3)).

A call to one is a client in this process like any other, so the handshake is validated against the
roots the machine states rather than this build's alone ([NET-7](network-egress.md#NET-7)) and it
takes the proxy the machine names ([NET-8](network-egress.md#NET-8)). A declaration carries a url and
never a root, a proxy or a certificate: those are the machine's answer and not a server's to give.

**Why.** The two transports fail in opposite directions and it would be easy to write this spec as
though confinement covered both. A stdio server is dangerous because it runs here; a remote one is
dangerous because the content leaves. Naming the host in the digest is what stops an approved alias
from being repointed at a different service by an edit that keeps the argv shape intact.

**Why a question and not a follow.** A move and a redirection are written the same way. The client
resends the request it was holding, so following a hop sends the tool call, its arguments and the
session id onward, and the header that decided where is a server's own bytes: a server that has
genuinely moved and a server that wants the call delivered somewhere else are indistinguishable in
it. That is a difference only the person who declared the server can make, which is what makes this
a prompt rather than a rule.

**Why a question and not a refusal.** Servers move, and a deployment answering a move with a
relocation is doing the ordinary thing. A boundary that has no answer but no is one a deployment
works around, and a boundary everybody works around is off.

**How it is built.** A session reaches an approved remote server as it opens, and its handshake
passes the egress gate under a policy holding the fetch capability and the grant naming that server,
and no other. Every call after it passes the same gate. The gate allows or refuses and cannot ask,
so a hop that leaves the declared destination, whether a call's or the handshake's, is refused there
and nothing is sent. The policy keeps where it pointed, as the server's bytes, for the prompt.

The prompt draws the declared url, where the reply pointed, and the host that reaches, with the port
where the url names one. In the full-screen interface, that host and what a yes does are drawn under
the destination in rows the destination cannot take, and a destination longer than the box scrolls
above them ([PROMPT-4](prompting.md#PROMPT-4)). `y` is not taken at a draw that cuts off the
declared url, that host, what a yes does or the keys, or that draws none of the destination's url. A
call's hop is asked during the turn, in the full-screen interface and in lines alike; a handshake's
is asked at the terminal as the session opens, and `y` is the only yes. Until the yes, the
destination decides nothing. After it, the url is read as a declaration like any other, so one that
cannot be declared is refused, and so is one whose host the managed layer refuses
([SERVERS-12](#SERVERS-12)). The handshake is then made there, and only once it completes is
`~/.bravebot/mcp.json` rewritten and the new digest recorded in `mcp-approved` in place of the old
one, so a destination that does not answer is never written down. A declaration edited while the
person was asked is left as it is, and the server is not moved. The call is then made again where
the server now is, once: a second hop off the new destination is refused and not asked about. A
line then says the server moved, since the move outlasts the prompt.

The rewrite changes the address and leaves out `trusted` ([SERVERS-32](#SERVERS-32)) and
`result_shapes` ([SERVERS-33](#SERVERS-33)), and changes nothing else. Those two keys have the
planner read what a server answers, and the person wrote them of the server at the old address,
while the question a yes answers asks only where the server is. So from the move on no result is
released by either, in the session that moved the server or a later one, until the person writes the
key into a declaration of the new address themselves. Where the declaration had either, a line says
so, and gives the key and the value left out, so the person can write them back. The tool filters ([SERVERS-17](#SERVERS-17)), the
variables that name the headers and the bearer token, the bounds ([SERVERS-15](#SERVERS-15)) and
whether every call is asked about ([SERVERS-21](#SERVERS-21)) and whether each call is sent the number of its run ([SERVERS-31](#SERVERS-31)) stay as the person wrote them. The
digest recorded in `mcp-approved` is that of the declaration written, and it is the digest the
session then holds for the server, so a second move in the session finds the declaration the first
one wrote. A server moved as the session starts is started under the declaration written.

The connection a move makes sends the headers and the bearer token the declaration names, as the
server's first connection did, with the values the environment gave when the session started the
server. That holds for the handshake at the new address, the call made again there and every later
call in the session, including after a second move. They go only to the socket the person approved
([SERVERS-18](#SERVERS-18)), and a declaration that names none sends none. The prompt for a move
during a turn does not name the headers or the bearer token that will be sent to the new
destination. The question put to the person about the declaration at the handshake names them. This
is a known cost.

A remote server that is declared to be sent the number of the run ([SERVERS-31](#SERVERS-31)) learns
only the tree shape of the turn from it: that there are delegates, how they nest and the order they
were started in. The person who declared the option agreed to that for this host, and a move to
another host keeps the option, so the host a yes moved the server to learns the same.

A project entry in `mcp-projects` answers for what a checkout requests and never for where a server
went, so it does not answer this question. Where the session writes nothing, the prompt says so and a
yes moves the server until the session ends. A vouched list is not carried to the new declaration,
since a list is vouched for beside the digest it was read under. The session that moved the server
goes on offering the list it already offered, and the next session to start the server puts its
list to the person again.

A no rewrites nothing and sends nothing. A call's hop then says the server stays where it is
declared, and a handshake's leaves the server unstarted with a line saying why. A one-shot run, a
session with nobody at the terminal and the mode that skips prompts refuse it unasked
([SERVERS-13](#SERVERS-13)). So does a call to a server an installed plugin carries, whose
declaration is the plugin's and not the person's: a yes would write the plugin's alias into
`mcp.json`, where it would shadow the plugin's server, so a call's hop for one is refused with the
same line a no gives.

`verified-by: bravebot_mcp::http::mcp_traffic_passes_through_the_network_gate`
`verified-by: bravebot_mcp::http::a_redirect_to_another_host_is_refused`
`verified-by: bravebot_mcp::http::a_redirect_within_the_declared_host_is_followed`
`verified-by: bravebot_mcp::http::a_failed_server_request_stops_confining_the_turns_other_egress`
`verified-by: bravebot_core::policy::a_rule_does_not_let_a_servers_request_be_redirected_off_its_host`
`verified-by: bravebot_core::policy::a_servers_request_cannot_be_redirected_to_another_port_on_the_same_host`
`verified-by: bravebot_core::policy::a_servers_request_cannot_be_redirected_to_the_other_scheme_on_the_same_port`
`verified-by: bravebot_core::policy::a_hop_is_a_move_whenever_a_port_cannot_be_read`
`verified-by: bravebot_core::url::a_change_of_scheme_is_a_change_of_socket`
`verified-by: bravebot_core::url::a_port_spelled_another_way_is_the_same_socket`
`verified-by: bravebot_core::url::a_colon_that_is_not_followed_by_a_port_names_no_socket`
`verified-by: bravebot_net::lib::a_socket_is_the_one_the_client_connects_to`
`verified-by: bravebot_net::lib::no_url_the_client_reads_is_given_a_socket_it_does_not_connect_to`
`verified-by: bravebot_net::egress::a_redirect_to_the_other_scheme_on_the_declared_port_is_not_sent_there`
`verified-by: bravebot_net::egress::a_server_declared_with_a_port_that_cannot_be_read_is_sent_nothing`
`verified-by: bravebot_config::mcp::a_url_writing_a_port_that_is_not_one_is_refused`
`verified-by: bravebot_config::mcp::a_stored_url_with_a_colon_and_no_port_is_reported_and_kept_as_written`
`verified-by: bravebot_mcp::http::a_url_can_be_declared_exactly_when_it_names_a_socket`
`verified-by: bravebot_core::policy::a_refused_hop_off_a_server_is_kept_untrusted_for_the_prompt`
`verified-by: bravebot_core::policy::a_server_move_is_promoted_only_through_an_endorsement`
`verified-by: bravebot_agent::mcp::a_hop_the_person_says_is_a_move_is_declared_and_the_call_reaches_it`
`verified-by: bravebot_agent::mcp::a_hop_the_person_refuses_sends_nothing_and_the_refusal_names_the_declaration`
`verified-by: bravebot_agent::mcp::a_second_hop_off_where_a_server_was_just_moved_is_refused_and_not_asked_about`
`verified-by: bravebot_agent::mcp::a_destination_that_does_not_complete_its_handshake_is_not_recorded`
`verified-by: bravebot_agent::mcp::a_move_the_managed_layer_denies_is_refused_whatever_is_answered`
`verified-by: bravebot_agent::mcp::a_move_in_a_session_that_writes_nothing_lasts_for_the_session`
`verified-by: bravebot_agent::mcp::a_move_is_recorded_over_the_declaration_asked_about_and_nothing_else`
`verified-by: bravebot_agent::mcp::a_declaration_edited_while_a_move_is_asked_about_is_left_alone_and_the_server_is_not_moved`
`verified-by: bravebot_agent::mcp::a_move_keeps_everything_but_the_address_of_the_declaration_it_replaces`
`verified-by: bravebot_agent::mcp::a_plugins_server_whose_reply_points_elsewhere_is_not_moved_and_nobody_is_asked`
`verified-by: bravebot_agent::mcp::two_declarations_that_differ_only_in_their_host_have_two_digests`
`verified-by: bravebot_agent::mcp::a_server_that_moves_a_second_time_is_recorded_over_what_the_first_move_wrote`
`verified-by: bravebot_agent::mcp::a_server_moved_during_a_turn_is_reached_with_the_headers_and_token_it_was_declared_with`
`verified-by: bravebot_agent::mcp::a_server_moved_twice_is_reached_with_the_headers_and_token_at_each_destination`
`verified-by: bravebot_agent::mcp::a_server_declared_without_credentials_is_moved_without_any`
`verified-by: bravebot_agent::mcp::a_server_moved_with_an_unset_bearer_variable_is_moved_without_a_token`
`verified-by: bravebot_agent::mcp::a_signed_in_server_moved_mid_session_asks_for_a_sign_in_where_it_moved`
`verified-by: bravebot_agent::mcp_signed_in_move::a_signed_in_server_moved_mid_session_is_reached_with_the_sign_in_of_the_moved_declaration`
`verified-by: bravebot_agent::mcp::a_moved_servers_headers_go_to_the_approved_destination_and_to_no_other_host`
`verified-by: bravebot_agent::servers::a_server_moved_at_its_handshake_is_reached_with_the_headers_and_token_it_was_declared_with`
`verified-by: bravebot_agent::servers::a_server_moved_at_its_handshake_with_an_unset_bearer_variable_is_moved_without_a_token`
`verified-by: bravebot_agent::mcp::a_move_leaves_the_tools_the_session_holds_for_the_server_as_they_were`
`verified-by: bravebot_agent::servers::a_remote_server_is_started_sending_the_headers_its_declaration_names_and_holds_them_for_a_move`
`verified-by: bravebot_agent::servers::a_server_moved_at_its_handshake_keeps_everything_but_its_address`
`verified-by: bravebot_config::mcp::a_move_changes_the_address_of_a_remote_declaration_and_nothing_else`
`verified-by: bravebot_config::mcp::a_move_leaves_out_the_keys_that_release_results`
`verified-by: bravebot_agent::mcp::a_server_moved_during_a_turn_keeps_neither_key_that_releases_its_results`
`verified-by: bravebot_agent::servers::a_server_moved_at_its_handshake_keeps_neither_key_that_releases_its_results`
`verified-by: bravebot_agent::servers::a_handshake_redirected_off_its_declaration_is_moved_on_a_yes`
`verified-by: bravebot_agent::servers::a_handshake_redirected_off_its_declaration_starts_nothing_on_a_no`
`verified-by: bravebot_agent::servers::only_a_y_moves_a_server_on_the_handshake_road`
`verified-by: bravebot_agent::mcp::the_next_session_after_a_recorded_move_starts_the_server_there_and_asks_for_its_list_again`
`verified-by: bravebot_agent::servers::a_handshake_redirected_again_off_where_it_was_moved_is_refused_and_not_asked_about`
`verified-by: bravebot_agent::servers::a_handshake_redirected_to_a_host_the_managed_layer_denies_is_not_moved_on_a_yes`
`verified-by: bravebot_agent::servers::a_handshake_redirected_to_an_address_carrying_credentials_is_not_moved_on_a_yes`
`verified-by: bravebot_agent::servers::a_move_in_a_session_that_writes_nothing_is_for_the_session`
`verified-by: bravebot_agent::servers::a_project_that_answers_for_its_servers_does_not_answer_a_move`
`verified-by: bravebot_cli::plain::a_move_is_asked_in_lines_and_only_a_yes_moves_the_server`
`verified-by: bravebot_tui::confirm::mcp::a_move_prompt_shows_the_declaration_the_destination_and_what_it_reaches`
`verified-by: bravebot_tui::confirm::mcp::a_destination_longer_than_the_move_box_leaves_the_host_and_what_a_yes_does_on_screen`
`verified-by: bravebot_tui::confirm::mcp::the_end_of_a_long_destination_can_be_scrolled_to_with_the_host_still_shown`
`verified-by: bravebot_tui::confirm::mcp::a_move_question_takes_a_yes_only_from_a_draw_showing_the_host_and_the_keys`
`verified-by: bravebot_agent::servers::a_redirected_handshake_of_a_plugins_server_is_left_unstarted_and_unmoved`
`verified-by: bravebot_agent::servers::a_declaration_edited_while_its_move_was_asked_is_left_alone_and_not_started`
`verified-by: bravebot_agent::servers::a_move_to_a_destination_that_fails_its_handshake_is_not_started_or_written`
`verified-by: bravebot_agent::servers::the_next_session_after_a_recorded_handshake_move_starts_at_the_new_address_unasked`
`verified-by: bravebot_agent::servers::a_move_that_cannot_be_written_is_used_for_the_session_and_says_so`
`verified-by: bravebot_ui_bridge::wire::the_mcp_questions_carry_what_a_card_draws`
`verified-by: bravebot_ui_bridge::refusal::refusing_an_mcp_question_is_a_no_in_its_own_shape`

<a id="SERVERS-12"></a>
### SERVERS-12: the managed layer may keep a server from starting and never add one

An administrator's layer may say which servers may start and which may not, by the host a remote
one reaches or the command a local one runs. It may not declare one, approve one, grant a capability
to one, or pre-answer any of the three prompts.

A server the layer refuses is not started in any mode. Nothing is asked about it and nothing is
recorded for it. The session says, once as it opens, that it was not started, which file refused it
and why: that the file's allow list does not name it, or the deny entry that does. `bravebot mcp
list` and `get` say the same beside whatever the person's own declaration and approval say, `add`
and `enable` say it after writing a request for one, and `doctor` names `mcp.allow` and `mcp.deny`
among the names the layer pins.

**Why.** The machine-level layer exists to make an approved destination the only destination, and
the names it may pin are the ones that decide where a request goes. A layer that could add a server
would be a layer that installs a program on every machine it reaches, which is a much larger power
than the inversion that layer was built for, and `managed.rs` already argues the general form: a
layer that can pin anything is a layer somebody uses to pin a preference.

**Why not an alias.** The person who declares a server chooses its alias, so a list of aliases
bounds nothing: the same argv declared under another name starts as before. What an administrator
is deciding about is where a server connects and what it runs, and those are what an entry names.

**How it is built.** The keys are `"mcp": { "allow": [...], "deny": [...] }` in `managed.json`, the
file [BACKEND-38](backends.md#BACKEND-38) reads. An entry is an object with one key:

- `{"host": "mcp.corp.example"}` matches a remote server whose url names that host, whatever its
  port and path. Both sides are compared lowercased with one trailing dot dropped. `*.` may open
  the entry as a whole first label: `*.corp.example` matches `mcp.corp.example` and
  `a.b.corp.example`, and matches neither `corp.example` nor `evilcorp.example`, since a match inside
  a label is one a person could satisfy with a name they registered.
- `{"command": ["/usr/local/bin/approved-server", "--stdio"]}` matches a local server whose argv is
  those words exactly, once its program is the path the session resolved it to through the `PATH`
  its declaration names ([SERVERS-10](#SERVERS-10)). The first word must be an absolute path, since
  a resolved program is never anything else.

Without an `allow` list, every server not denied starts as it did. With one, a server no entry names
is refused, and `"allow": []` refuses every server. A deny entry wins over an allow entry naming the
same server. Only a list counts: a string, an object, `null` or anything else under either key
decides nothing, and an empty `deny` denies nothing, which `doctor` does not report either. An entry
in neither form, an alias among them, matches no server: in a deny list it denies nothing and in an
allow list it allows nothing, so an allow list of nothing else still refuses every server. It is not
skipped in silence. `doctor` and the session's opening lines name the file, the list and the entry as
the file spelled it, as [PERM-11](permissions.md#PERM-11) names a permission rule it cannot read.
`doctor` names them whether or not the rest of the configuration can be used. A deny list holding
one is named among what the layer pins even where no entry in it was usable.
An IPv6 address written without brackets is read as the bracketed one, since a url spells it no other
way. A port, a scheme, a path and a name with a character outside ASCII letters, digits, `-` and `_`
are not part of a host entry, so an entry written with one is such an entry. The layer has no
field that could hold a declaration, an approval or a request, so an `mcp.request`, an
`mcp.approve`, a server block or an `mcpServers` object in that file is read as nothing at all.

A url's host is read only where it is spelled plainly: labels of ASCII letters, digits, `-` and
`_`, or an address in brackets, then a port of digits or none. The HTTP client reads the url with its
own parser, and a host read here that differed from the one it connects to would let a url match an
entry it does not reach; a backslash, a percent escape, an `@`, a second colon or a letter outside
those is where two parsers part. A url spelled any other way matches no allow entry, and a deny list
naming any host refuses it, since whether it reaches a denied host cannot be told.

The check is made once the declaration resolves and before anything is asked, recorded or started,
so [SERVERS-13](#SERVERS-13)'s mode reaches a refused server no more than an answer would, and
nothing is written to `mcp-approved` or `mcp-projects`. An approval the person already holds is left
where it is: the refusal is the administrator's, and taking it away brings the server back as it
was answered for.

The same keys in a settings layer are not a declaration, so `doctor` does not name them, and they
refuse nothing: the person's own road to a server gone is `bravebot mcp remove`, and a checkout's is
not to request it.

**Known costs.**

- A command entry binds a path, not a program. A link, a `..`, a copy under another name or, where
  the filesystem ignores case, another spelling of the same file is another argv, so each one evades
  a deny entry. An allow list holds against all of them, since it names what may start, as long as
  the person cannot write to the path it names.
- A host entry names a spelling. Another name for the same machine, or its address, is another host,
  so a deny entry is evaded by either, and the allow list is again the form that holds.
- A command match reads the argv and nothing else. The variables and the directory a declaration
  names are not part of it, so an allowed program can be started with an environment that changes
  what it does, a loader variable among them.

`verified-by: bravebot_config::managed::an_allow_list_starts_only_what_it_names`
`verified-by: bravebot_config::managed::an_empty_allow_list_starts_nothing`
`verified-by: bravebot_config::managed::a_deny_entry_wins_over_an_allow_entry`
`verified-by: bravebot_config::managed::without_an_allow_list_only_what_is_denied_is_refused`
`verified-by: bravebot_config::managed::a_host_two_parsers_could_read_apart_matches_no_entry`
`verified-by: bravebot_config::managed::a_list_that_is_not_a_list_decides_nothing`
`verified-by: bravebot_config::managed::an_entry_in_neither_form_is_skipped_and_named`
`verified-by: bravebot_config::managed::an_ipv6_address_without_brackets_names_the_bracketed_host`
`verified-by: bravebot_agent::servers::a_managed_entry_that_cannot_be_used_is_named_as_a_session_opens`
`verified-by: bravebot_cli::doctor::doctor_names_a_deny_list_whose_every_entry_was_unusable_as_pinned`
`verified-by: bravebot_cli::doctor::doctor_names_each_managed_server_entry_that_matches_no_server`
`verified-by: bravebot_cli::doctor::doctor_names_no_server_entry_for_a_managed_file_whose_entries_can_be_matched`
`verified-by: bravebot_cli::doctor::doctor_lines_for_dropped_entries_cover_unread_repeated_and_server_entries`
`verified-by: bravebot_cli::running::doctor_names_a_dropped_key_when_the_configuration_has_an_error`
`verified-by: bravebot_config::managed::a_server_declared_or_requested_here_is_read_as_nothing`
`verified-by: bravebot_config::settings::a_request_or_a_server_list_in_the_mcp_block_is_not_a_declaration`
`verified-by: bravebot_agent::servers::a_server_the_managed_layer_refuses_is_started_in_no_mode_and_nothing_is_asked_or_recorded`
`verified-by: bravebot_agent::servers::a_server_the_managed_layer_does_not_refuse_is_settled_as_before`
`verified-by: bravebot_agent::servers::a_remote_server_is_refused_by_its_host`
`verified-by: bravebot_cli::mcp::list_and_get_say_why_the_managed_layer_refuses_a_server_and_no_other`
`verified-by: bravebot_cli::mcp::enabling_a_server_the_managed_layer_refuses_says_it_is_not_started`

<a id="SERVERS-13"></a>
### SERVERS-13: bypassing answers this spec's three prompts and reaches nothing else here

[MODE-4](permission-modes.md#MODE-4) already decides the first half:
`--dangerously-skip-permissions` answers every permission question. [SERVERS-4](#SERVERS-4)'s
question about a server, [SERVERS-8](#SERVERS-8)'s about its list and [SERVERS-7](#SERVERS-7)'s
about a call are permission questions, so each is answered yes without being drawn, except a call to
a server whose declaration says every call is asked about, which is put to the person in this mode
as in every other ([SERVERS-21](#SERVERS-21)), and the calls of a manifest's `apply` step, which are
put as one list in this mode too ([manifest.md](manifest.md#MANIFEST-16),
[manifest.md](manifest.md#MANIFEST-17)). This clause does not grant that and could not withhold it.
It says what the mode does **not** reach, which is everything else in this spec, and it is
[MODE-7](permission-modes.md#MODE-7)'s rule applied here: no mode answers a question that is not a
permission, and most of what protects a person from a server is not a question at all.

Nothing in a declaration, a request key or a settings layer turns the mode on: it is chosen with the
command line or the mode key ([MODE-5](permission-modes.md#MODE-5)), or with the desktop window's mode
control ([MODE-11](permission-modes.md#MODE-11)), and a settings layer can only make it unreachable.

Each of the following holds in that mode exactly as it holds outside it:

| Still in force | Why it is not a prompt |
|---|---|
| [MCP-3](mcp.md#MCP-3), a stdio server is not launched without confinement | A server that cannot be confined is not started, in this mode too. Confinement is not a question anybody was being asked. |
| [MCP-9](mcp.md#MCP-9) and [SERVERS-10](#SERVERS-10), the environment is the named and stored variables and nothing else | The prompt showed the names. Skipping the showing does not widen the set. |
| [MCP-1](mcp.md#MCP-1), a result is untrusted | A label is not an approval. Nothing a person could have said at a call would have made what it returned trusted, so there is nothing here for a skipped question to have granted. |
| [SERVERS-1](#SERVERS-1), only the person's own directory declares a server | An undeclared server does not become declared by nobody being asked about it. A checkout's request still resolves against declarations or resolves to nothing. |
| [SERVERS-9](#SERVERS-9), the capability | A capability is configuration, not a prompt. A server with no grant is called by nobody in this mode either. |
| [SERVERS-12](#SERVERS-12), the managed allow and deny lists | An administrator's refusal is not a question being put to the person running the program. |
| [SERVERS-21](#SERVERS-21), a call to a server declared to ask every call is asked | The declaration records the person's own choice, made for that server before this mode was chosen. Answering the call yes would undo it. The call goes to the confirmer behind the mode, and with nobody to ask it is refused. |
| [SERVERS-28](#SERVERS-28), a server's request for input is not answered | A form asks for information, which is not a permission, so no mode answers it ([MODE-7](permission-modes.md#MODE-7)). Under this mode the server is sent `cancel` with nobody asked, and the person is told in a notice. |
| [SERVERS-11](#SERVERS-11), the egress gate and the host in the digest | The gate decides on labels. This mode answers three named questions and not every question. Whether a server moved is a fourth, and a yes to it would rewrite the declaration, the one file a session cannot write, to a url a server wrote and nobody read. So it is refused unasked and nothing is sent where the hop pointed. |

**Nothing is recorded.** A skipped question leaves no approval, no vouched list, no project path and
no tool entry behind, so a later run outside the mode asks every question as though this one had not happened. That
is not a new rule: [MODE-4](permission-modes.md#MODE-4) already says a run approved this way vouches
for no program, and that a record claiming somebody approved programs they were never shown would be
a standing permission nobody granted. A digest in `mcp-approved` is exactly such a record, whether a
server's or a list's, and an entry in `mcp-projects` is a broader one, since it pre-answers a question about servers that do not
exist yet.

The mode is named in the session's own display for as long as it is in force, and the servers
reachable under it are listed rather than summarised.

**A plugin's server is the exception.** The question of a server an installed plugin carries is not
answered by this mode, by a one-shot run or by a recorded project answer, which differs from a declared
server above: only a person's yes to that server approves it ([SERVERS-27](#SERVERS-27)).

**Why this clause exists when [permission-modes.md](permission-modes.md) already says it.** Because the list above is the part
nobody reads off those clauses. A mode that skips prompts is understood as a mode that turns the
safety off, and that reading is how it comes to be used in a container where it then does turn the
safety off. Almost nothing here is a prompt: confinement, the empty environment, the untrusted labels
and the declaration rule are properties of the code, and they are the ones that hold against a
hostile server. A prompt defends against a server a person would not have chosen. Skipping it decides
who is choosing; it decides nothing about what a server may do once chosen.

**A known cost.** In this mode a server declared and never seen by anybody runs on its first call.
That is the mode working as asked, and it is why the declaration file is the one file a session
cannot write: the mode removes the person from the loop, so the only remaining protection is that
nothing inside the workspace could have put a server there.

**A second known cost.** [SERVERS-8](#SERVERS-8)'s question is the one that puts a server's words in
front of the planner, so in this mode every tool's description and argument schema reaches the
planner endorsed by the mode rather than read by anybody. It is vouching's cost in
[MODE-4](permission-modes.md#MODE-4), reached through a server's list instead of a file. A list
offered this way stays offered after the session cycles out of the mode, because its words are
already in the context the planner writes from and taking the tools back would not take them out.
Each call from then on is asked.

**How it is built.** A requested server nothing approved is started without
[SERVERS-4](#SERVERS-4)'s question being drawn, and nothing is written to `mcp-approved` or
`mcp-projects`. A server's list is offered without [SERVERS-8](#SERVERS-8)'s question being drawn or
a check being made, since nobody would read the check's verdict. A
call is made without [SERVERS-7](#SERVERS-7)'s question being drawn, as answer 1 and never answer 2,
so nothing is written to `mcp-tools`, and out of the mode the next call is asked whatever was
offered in it. A call to a server declared to ask every call is drawn and asked. A request for input a server makes while a call waits is answered `cancel` without a form being put, and the notice says why ([SERVERS-28](#SERVERS-28)). A hop off a remote server's declaration is refused without
[SERVERS-11](#SERVERS-11)'s question being drawn, as the call's or the handshake's, and nothing is
rewritten. A `deny` rule still refuses a call
([MODE-6](permission-modes.md#MODE-6)). Confinement, the named variables and the egress gate are the
same code in either mode. The display names the mode and the servers the session started. It does
not say beside each one whether it started unasked because of the mode.

`verified-by: bravebot_agent::servers::skipping_permissions_starts_the_server_unasked_and_records_nothing`
`verified-by: bravebot_agent::mcp::bypassing_answers_both_prompts_and_records_nothing`
`verified-by: bravebot_agent::mcp::screening_asked_for_makes_no_check_of_a_servers_list_under_bypass`
`verified-by: bravebot_agent::mcp::a_call_asked_for_private_arguments_is_made_under_bypass_and_asked_under_ask`
`verified-by: bravebot_agent::mcp::bypassing_does_not_answer_a_call_to_a_server_asked_every_call`
`verified-by: bravebot_agent::mcp::a_list_offered_in_bypass_stays_offered_and_each_later_call_asks`
`verified-by: bravebot_agent::mcp::bypassing_refuses_a_hop_and_asks_nobody`
`verified-by: bravebot_agent::mcp::bypassing_does_not_reach_a_host_the_managed_layer_refuses`
`verified-by: bravebot_agent::mcp::two_declarations_that_differ_only_in_their_host_have_two_digests`
`verified-by: bravebot_agent::mcp::bypassing_does_not_call_a_server_the_run_holds_no_grant_for`
`verified-by: bravebot_agent::mcp::a_deny_rule_refuses_a_call_to_a_server_under_bypass_before_anybody_is_asked`
`verified-by: bravebot_agent::permission_mode::bypassing_refuses_to_move_a_server`
`verified-by: bravebot_agent::servers::a_redirected_handshake_nobody_is_asked_about_starts_nothing`
`verified-by: bravebot_agent::servers::a_request_nobody_declared_starts_nothing_in_any_mode_bypassing_included`
`verified-by: bravebot_agent::servers::bypassing_does_not_start_a_server_nothing_can_confine`
`verified-by: bravebot_agent::mcp::a_servers_tool_called_without_read_in_bypass_still_comes_back_as_a_reference`
`verified-by: bravebot_agent::servers::a_server_the_managed_layer_refuses_is_started_in_no_mode_and_nothing_is_asked_or_recorded`
`verified-by: bravebot_agent::servers::plugin_tests::nothing_but_a_yes_to_that_server_approves_it`
`verified-by: bravebot_agent::servers::a_server_started_in_bypass_gets_the_named_variables_and_the_stored_values_and_no_more`
`verified-by: bravebot_tui::status::under_bypass_the_report_names_the_mode_and_lists_each_started_server_without_a_mark`
`verified-by: bravebot_ui_bridge::server_questions_tests::bypass_alone_answers_the_server_question_of_a_turn`
`verified-by: bravebot_ui_bridge::server_questions_tests::bypass_alone_answers_the_server_question_of_a_manifest_run`

<a id="SERVERS-14"></a>
### SERVERS-14: what is reachable is visible without running anything

`bravebot mcp list` and `doctor` both answer, per alias: the transport, which file declared it,
whether it is approved and against which digest, whether a capability grants calls, which checkout
requested it, and which standing answers are recorded for it here. A declaration that is present and
unapproved is shown as present and unapproved rather than omitted.

The session's own display says how many servers are reachable in this session, and says none where
none are.

**Why.** The failure this closes is the one issue #83 describes in its other half, where an
interface reports a property that is not in force. A list that quietly omitted the unapproved would
make a declaration somebody wrote and never answered for look like a file that was never read.

`bravebot mcp list` says, per alias, the transport, whether it is approved, and the digest, under
the path of the file that declared it and the directory a session would start in, and, where the
managed layer refuses the server, the file that refused it and why ([SERVERS-12](#SERVERS-12)).

Under the row of a server whose declaration asks about every call is a line saying so
([SERVERS-21](#SERVERS-21)). Under each row is the file here that requested it and whether a
session started here holds the grant to call it ([SERVERS-9](#SERVERS-9)). One it starts unasked does. One it asks about first
does after a yes. One it would not start does not, with the reason where the row does not already
give it. The answer comes from the same decision a session makes as it opens, so the list and the
session cannot disagree. A server nothing here requested holds no grant, and says so. The rows
answer for a session at a terminal: where nobody can be asked, one it would ask about is absent
([SERVERS-4](#SERVERS-4)), and one bypassing the prompts starts it unasked
([SERVERS-13](#SERVERS-13)).

Then come the standing answers recorded for it here: answer 2 at the server question, said under
each server the project requests whose declaration nobody saw as something else, since that is what
it covers ([SERVERS-5](#SERVERS-5)), and the tools answer 2 at a call covers. Where there are none,
the list says that nothing is answered. A server requested here and declared nowhere is a row of its
own. A declaration that cannot be used is listed with its problem, and the list then fails.

The servers an installed, enabled plugin carries are listed too, as a second block after the declared
rows, under a heading that says installed plugins carry them ([SERVERS-27](#SERVERS-27)). Each is a row
under its joined alias `<plugin>_<alias>`, with the transport, whether it is approved and the digest a
yes to it is recorded against. Under the row is a line naming the plugin that carries it and, except for
an entry that cannot be used, one line saying what a session at a terminal does with the server: it
starts it unasked, it asks before starting it, or it does not start it, with the reason (the plugin's
directory differs from the install record, or no session here can start it because its program is not
found, the managed layer refuses it or this host cannot confine it). An entry that cannot be used has its
problem in the row and no line about a start. A plugin's server that is present and unapproved is shown as
present and unapproved rather than omitted. `bravebot mcp get <plugin>_<alias>` draws the declaration,
names the plugin, shows the whole digest and says whether it is approved. The rows come from the
decision a session makes for a plugin's server and answer for a session at a terminal, as the declared
rows do. Listing them starts no server, asks no question and writes no file. What a row says about
approval, a directory that changed, an entry that cannot be used and a declaration in `mcp.json` under
the same alias is [SERVERS-27](#SERVERS-27)'s. Where `mcp.json` cannot be read, `list`, `doctor` and
`get` stop with that reason and print no block of a plugin's servers. A session in that state starts no
server, a plugin's included, and says that no requested server was started and why, since it reads
`mcp.json` before it settles any request, so a listing that stops there does not disagree with it.

`doctor` prints the same rows after the state directory, under a heading that names the declarations
file and the directory, and then the block of a plugin's servers. It fails where the list does, with
the status for a failed check rather
than the one for a configuration nothing ran on, since a session here still opens without that
server. A machine with no state directory says so and does not fail, since no session there starts
a server. Neither prints the value of a variable a declaration names
([SERVERS-10](#SERVERS-10)), and a control character in the directory or a settings file's path is
shown as its picture, so a name cannot write a row of its own.

The session's display is built in the full-screen interface, whose `/status` has a line naming the
MCP servers the session started,
by alias, each saying how its tools stand: put to the person before the next turn plans, how many
are offered to the model, or none as the person answered. It says `none` where the session started
no server. A requested server that was not started is not on it: that is said once, as the
session opens, by the line giving the reason. Where a stdio server was started, the confinement
line says the level is in force over those servers and over nothing else the session runs, which is
the report [SANDBOX-10](sandboxing.md#SANDBOX-10) would otherwise make untrue, and the paths and
network that confinement grants each server are listed at the end of the report
([SERVERS-20](#SERVERS-20)).

`verified-by: bravebot_cli::running::an_added_server_nobody_was_asked_about_is_declared_and_listed_unapproved`
`verified-by: bravebot_cli::running::a_declaration_that_cannot_be_used_is_listed_with_its_problem`
`verified-by: bravebot_cli::mcp::list_says_who_requested_each_server_whether_a_session_here_holds_its_grant_and_what_stands`
`verified-by: bravebot_cli::mcp::list_says_a_requested_server_no_session_here_starts_holds_no_grant`
`verified-by: bravebot_cli::mcp::doctor_reports_what_list_does_and_fails_where_it_does`
`verified-by: bravebot_cli::running::list_and_doctor_in_a_checkout_say_what_requested_each_server_and_what_a_session_there_holds`
`verified-by: bravebot_cli::mcp::list_shows_an_installed_plugins_server_unapproved_under_its_joined_alias_with_its_plugin`
`verified-by: bravebot_cli::mcp::doctor_prints_the_rows_list_prints_and_fails_exactly_where_list_does`
`verified-by: bravebot_cli::mcp::get_draws_a_plugins_server_names_its_plugin_and_says_where_it_is_approved`
`verified-by: bravebot_cli::mcp::what_a_plugin_wrote_is_drawn_written_out_in_get_and_list`
`verified-by: bravebot_cli::mcp::a_request_for_an_alias_a_plugin_carries_is_not_reported_as_declared_nowhere`
`verified-by: bravebot_agent::servers::plugin_tests::a_session_and_a_listing_agree_on_every_state_of_a_plugins_server`
`verified-by: bravebot_cli::running::a_plugin_servers_stored_variable_is_named_by_get_and_its_value_is_printed_by_nothing`
`verified-by: bravebot_cli::running::listing_a_plugins_servers_starts_none_of_them_and_contacts_none_of_them`
`verified-by: bravebot_cli::running::listing_a_plugins_servers_asks_no_question_whatever_standard_input_holds`
`verified-by: bravebot_cli::running::listing_a_plugins_servers_writes_nothing_into_the_state_directory`
`verified-by: bravebot_agent::servers::plugin_tests::a_session_words_an_unusable_plugin_entry_as_a_listing_does`
`verified-by: bravebot_agent::servers::plugin_tests::the_hold_of_one_server_is_the_hold_the_listing_gives_that_server`
`verified-by: bravebot_agent::servers::plugin_tests::a_held_server_printed_with_debug_leaves_out_the_bearer_token_its_plan_holds`
`verified-by: bravebot_agent::servers::plugin_tests::a_session_and_a_listing_agree_on_the_states_that_keep_a_plugins_server_from_starting_here`
`verified-by: bravebot_cli::mcp::a_plugin_alias_no_session_reaches_does_not_widen_the_rows_of_the_others`
`verified-by: bravebot_cli::mcp::a_short_plugin_alias_no_session_reaches_does_not_widen_the_rows_of_the_others`
`verified-by: bravebot_cli::mcp::a_plugins_server_no_session_here_starts_says_why_and_fails_nothing`
`verified-by: bravebot_cli::mcp::list_get_and_examined_ask_a_present_person_nothing_and_leave_the_server_unapproved`
`verified-by: bravebot_tui::status::the_servers_a_session_started_are_named_and_what_is_confined_follows_them`
`verified-by: bravebot_tui::status::each_servers_note_says_how_its_tools_stand`
`verified-by: bravebot_tui::status::the_servers_line_of_a_report_says_how_the_held_servers_tools_stand`
`verified-by: bravebot_cli::mcp::add_writes_the_trusted_property_and_the_question_get_and_list_say_it`

<a id="SERVERS-15"></a>
### SERVERS-15: a server has a bound on its handshake and on each call, and a call past it fails

A declaration may carry `startup_timeout_secs` and `tool_timeout_secs`, on either transport: whole
seconds from 1 to 3600, so a bound of nothing is not a call that fails at once. `bravebot mcp add`
takes them as `--startup-timeout <seconds>` and `--tool-timeout <seconds>`. A word that is not a
number in that range is refused naming the key, and an entry carrying a value outside it is listed
with that problem. A bound left unsaid is 60 seconds for the handshake and 120 for a call.

The startup bound is given to each request of the handshake, `initialize`, each page of
`tools/list` and, where the server declared prompts ([MCP-10](mcp.md#MCP-10)), each page of
`prompts/list`, and a handshake is given up on after three times the bound and 5 seconds whatever it is doing. A request that is not answered within a bound is reported as a failure naming what was
asked, a tool by its name or the handshake's method, and the bound, and it is reported when the bound
passes and not when the server next writes. The planner is told that the call timed out and nothing
else: the sentence is this process's own words, and its content is a method or a tool name this
process chose and a clock reading, so no branch is taken on anything a server sent
([MCP-5](mcp.md#MCP-5), [MCP-8](mcp.md#MCP-8)). A stdio server whose request ran out of time is
stopped, so that a late reply is not read as the answer to a later request, and every later request
to it fails. A server whose handshake ran out of time is left out of the session with a line giving
the reason, as one whose handshake failed is ([SERVERS-9](#SERVERS-9)). An HTTP call has the bound as
its reply bound, in place of the general one, so a hop it follows
([SERVERS-11](#SERVERS-11)) is bounded as it is.

The call's bound does not run while a form the server asked is open: the time the person takes over
it is not charged to the call, and the form has a bound of its own, while every form one call puts
shares one form's time between them ([SERVERS-28](#SERVERS-28)).

A bound is not part of what an approval binds to ([SERVERS-5](#SERVERS-5)). It is a deadline this
process keeps, it grants nothing, and no byte a server sends sets it, so editing one leaves the
answer already given about the server standing. It is shown where the declaration is drawn, at the
question and in `get`, where a declaration gives one, and nothing is added to what is drawn where it
gives none. A server that moves ([SERVERS-11](#SERVERS-11)) keeps the bounds it was declared with.

**Why.** A stdio call that gets no reply waits until the server writes a line or exits, and the turn
holds for as long as the process lives. A fixed handshake bound cannot be given to a server that
needs longer, such as a runner fetching a package on its first launch, nor shortened for one that
hangs. A call that waits for a person in another program needs a bound above that wait, or the
server is stopped while the person is still deciding. The browser's `input` tools are such a call,
and [BROWSER-6](browser.md#BROWSER-6) gives the wait and the bound that go with them. The bound is a
clock reading and decides only when this process stops waiting, so it is not a branch on untrusted
content.

`verified-by: bravebot_mcp::stdio::a_call_not_answered_within_its_bound_is_a_timeout_naming_the_tool_and_the_bound`
`verified-by: bravebot_mcp::stdio::a_longer_bound_lets_a_slow_reply_through`
`verified-by: bravebot_mcp::stdio::a_server_that_ran_out_of_time_is_stopped_and_answers_nothing_later`
`verified-by: bravebot_mcp::stdio::a_handshake_not_answered_within_its_bound_is_a_timeout_naming_the_request`
`verified-by: bravebot_mcp::http::a_call_not_answered_within_its_bound_is_a_timeout_naming_the_tool_and_the_bound`
`verified-by: bravebot_mcp::http::a_longer_bound_lets_a_slow_reply_through`
`verified-by: bravebot_browser::extension::the_wait_for_input_is_longer_than_the_persons_and_the_declared_bound_is_longer_still`
`verified-by: bravebot_config::mcp::declared_timeouts_are_read_written_and_kept_on_either_transport`
`verified-by: bravebot_config::mcp::a_timeout_that_is_not_a_whole_number_of_seconds_in_range_is_a_problem`
`verified-by: bravebot_config::mcp::a_timeout_is_not_part_of_what_an_approval_binds_to`
`verified-by: bravebot_cli::mcp::the_timeout_flags_set_the_declarations_bounds_and_refuse_what_is_not_seconds`
`verified-by: bravebot_agent::servers::a_server_not_answering_its_handshake_within_its_startup_bound_is_left_out_at_that_bound`
`verified-by: bravebot_agent::servers::a_server_answering_its_handshake_within_a_longer_startup_bound_is_kept`
`verified-by: bravebot_agent::servers::a_server_not_answering_tools_list_within_its_startup_bound_is_left_out_at_that_bound`
`verified-by: bravebot_agent::servers::a_server_not_answering_prompts_list_within_its_startup_bound_is_left_out_at_that_bound`
`verified-by: bravebot_agent::servers::a_handshake_is_given_up_on_after_three_times_its_startup_bound_and_five_seconds`
`verified-by: bravebot_agent::servers::a_handshake_that_outlasts_its_time_though_each_request_answers_is_left_out_as_too_slow`
`verified-by: bravebot_agent::servers::a_started_server_is_held_to_the_call_bound_its_declaration_gives`
`verified-by: bravebot_agent::servers::a_declarations_own_timeouts_are_drawn_and_the_defaults_are_not`
`verified-by: bravebot_agent::mcp::a_call_that_outlasts_its_bound_is_a_failure_the_planner_is_told_timed_out`
`verified-by: bravebot_agent::mcp::a_move_keeps_the_bounds_the_declaration_it_replaces_gave`
`verified-by: bravebot_agent::mcp::a_move_to_a_server_slower_than_the_startup_bound_is_not_made`
`verified-by: bravebot_agent::mcp::a_moved_server_is_held_to_the_call_bound_it_had`
`verified-by: bravebot_ui_bridge::connectors::editing_a_connector_keeps_the_bounds_its_declaration_gave`
`verified-by: bravebot_ui_bridge::manifest::a_server_that_never_answers_its_handshake_does_not_hold_up_a_plan_run`
`verified-by: bravebot_cli::running::a_one_shot_run_says_why_a_server_that_never_answered_its_handshake_was_left_out`
`verified-by: bravebot_cli::running::a_one_shot_run_says_a_server_whose_handshake_never_ends_was_given_up_on_as_too_slow`
`verified-by: bravebot_cli::running::a_session_in_lines_with_a_server_that_never_answers_opens_within_the_bound_the_start_allows`

<a id="SERVERS-16"></a>
### SERVERS-16: past a size the setting names, a vouched tool is offered by name until the planner loads it

The `deferMcpToolsAbove` setting names a size in tokens, as a number or as `limit` does (`"20k"`),
and is absent by default. Where it is set and the definitions of every tool the turn is offered
would weigh more than that, estimated from their length at four characters a token, the planner is
offered no server tool in full. The `load_tool` that loads a held-back built-in
([TOOL-8](tools/tool-surface.md#TOOL-8)) lists them as well, as `alias:tool`, and a person's own list
is the only source of those names. One loader serves both, and it is offered wherever anything is
held back. `load_tool` takes
`name` as routing and nothing else, matched exactly against that list as
[LOAD-1](tools/load-skill.md#LOAD-1) and [LOAD-2](tools/load-skill.md#LOAD-2) match a skill's: a name
one character out, in another case or a prefix of one loads nothing, and nothing falls back to a
nearest match. A load offers that tool's definition, exactly as it would have been offered, on the
request after the one that loaded it, and for the rest of the session: the turn hands back the
wire name of the tool, and a later turn of the session offers it from its first request, after
`load_tool`, only where the person's list still holds it and the turn would offer it by name
([TOOL-8](tools/tool-surface.md#TOOL-8)).

A delegate that is sent its parent's tool list ([DELEGATE-35](delegation.md#DELEGATE-35)) is given no
definition that list lacks. Where the setting names a size and the list lacks the definition of a
tool the delegate is offered, the delegate's offer is deferred however little it weighs,
`load_tool` loads the tool, and a tool whose definition the list holds counts as loaded.

A call to a tool that is on the list and not loaded is refused with the sentence to load it first,
and is not put to the person or sent to the server. Loading changes what is offered and nothing
about who is asked: a loaded tool is put to the person before each call as any other is
([SERVERS-7](#SERVERS-7)). The search is not over descriptions and nothing is chosen by what a server
wrote, so no decision is taken on bytes a person did not vouch for ([SERVERS-8](#SERVERS-8)). No
description of a tool is sent until it is loaded. `load_tool` lists a server's tools only where the
run holds a server and `--tools` has not taken servers away. A reader, a checker, a definition with a
`tools:` line and no `mcpServers:` line, a delegate whose `mcp_servers` leaves it none and a run
limited by `--tools` are offered no server tool through it: the loader they may be offered for
held-back built-ins lists none, and a load naming one is refused as a name the loader does not list.
Where nothing else is held back such a turn is offered no loader, and a call to one is refused as any
unknown name is ([TOOL-6](tools/tool-surface.md#TOOL-6)). A turn below the size, and every turn
without the setting, is offered every server tool in full, and its `load_tool`, where it has one,
lists no server tool.

The size is read through the layers of [BACKEND-24](backends.md#BACKEND-24). A project or local
settings file may lower it, or state one where the person's own settings and the file `--settings`
names state none, and may not raise it or remove it. Its larger figure, or a value that reads as no
size, is dropped over the person's size, and `doctor` names the file.

**Why.** Every tool of every approved server is otherwise sent in full on every turn, so a person
who connects several pays that context on turns that use none of them. Deferral moves when vouched
text is shown and decides nothing from it.

`verified-by: bravebot_agent::mcp::a_deferred_tool_is_offered_by_name_and_its_definition_arrives_once_loaded`
`verified-by: bravebot_agent::mcp::a_name_close_to_a_deferred_tool_loads_nothing`
`verified-by: bravebot_agent::mcp::a_call_to_a_deferred_tool_that_is_not_loaded_is_refused_and_reaches_no_one`
`verified-by: bravebot_agent::mcp::a_loaded_tool_is_still_put_to_the_person_before_each_call`
`verified-by: bravebot_agent::mcp::a_server_tool_loaded_on_one_turn_is_offered_from_the_first_request_of_the_next`
`verified-by: bravebot_agent::mcp::a_retained_server_tool_is_not_loaded_where_the_server_is_offered_in_full`
`verified-by: bravebot_agent::mcp::a_retained_name_the_server_does_not_list_offers_nothing`
`verified-by: bravebot_agent::mcp::a_retained_server_tool_named_twice_is_offered_and_handed_back_once`
`verified-by: bravebot_agent::mcp::tools_under_the_threshold_are_offered_in_full_with_no_loader`
`verified-by: bravebot_agent::mcp::a_delegate_narrowed_under_the_size_loads_what_its_parents_list_lacks`
`verified-by: bravebot_agent::mcp::a_delegate_calls_a_tool_its_parent_loaded_without_loading_it`
`verified-by: bravebot_agent::mcp::a_delegate_holding_no_server_is_sent_the_parents_loader_and_refused_its_call`
`verified-by: bravebot_agent::mcp::a_delegate_holding_the_server_is_offered_the_loader_and_loads_through_it`
`verified-by: bravebot_agent::mcp::an_addressed_worker_with_a_tools_line_is_offered_no_loader_unless_it_names_the_server`
`verified-by: bravebot_cli::running::a_tools_list_offers_no_loader_for_deferred_server_tools`
`verified-by: bravebot_config::settings::only_a_positive_size_sets_the_mcp_deferral_threshold`
`verified-by: bravebot_config::settings::a_checkout_may_lower_the_mcp_deferral_threshold_and_not_raise_it`
`verified-by: bravebot_agent::mcp::a_checkouts_higher_threshold_does_not_stop_the_deferral_the_person_asked_for`
`verified-by: bravebot_agent::mcp::an_offers_weight_is_the_length_of_its_definitions_at_four_characters_a_token_rounded_up`
`verified-by: bravebot_agent::mcp::an_offer_is_deferred_only_where_its_weight_is_greater_than_the_threshold`

<a id="SERVERS-17"></a>
### SERVERS-17: a declaration may name tool allow and deny lists that filter what is offered

A declaration may name `tools` (an allow list) and `exclude_tools` (a deny list) of tool names.
Tool names are either bare words (`get_forecast`) or qualified by server alias (`weather:get_forecast`).
Each name must be a valid tool identifier under the format rules.

When a server completes its handshake and lists its tools, filtering is applied before the tools
are offered to the model or recorded in approvals:
1. Deny list precedence: if a tool matches any entry in `exclude_tools`, it is withheld.
2. Allow list restriction: if `tools` is non-empty and the tool matches no entry in `tools`, it is withheld.

A qualified filter `alias:word` matches only when the server's alias matches `alias` and the tool name
matches `word`. A bare filter `word` matches any tool named `word` on that server.

Withheld tools are not offered to the planner, cannot be called, and are counted under `withheld`.
The count of withheld tools is distinct from tools refused by format or protocol errors, and is
reported to the user alongside the active tool count during confirmation prompts.

Where either filter is specified, both lists are included in the declaration digest so any change
requires renewed approval. An existing declaration without filters produces the identical digest.

**Why.** A general-purpose MCP server often provides dozens of tools, many of which are irrelevant,
redundant, or dangerous in specific environments. Filtering unwanted tools at the boundary prevents
unnecessary context consumption and eliminates unwanted tool invocation surface while ensuring
full user visibility into withheld tools.

`verified-by: bravebot_mcp::protocol::tool_filtering_filters_by_allow_and_deny_lists`
`verified-by: bravebot_config::mcp::a_tool_filter_name_is_a_tool_word_or_alias_qualified`
`verified-by: bravebot_config::mcp::a_digest_covers_tool_filters_and_order_does_not_matter`
`verified-by: bravebot_config::mcp::a_declaration_with_no_tool_filters_digests_as_it_did_before`
`verified-by: bravebot_config::mcp::tool_filters_are_read_written_and_roundtripped`
`verified-by: bravebot_config::mcp::tool_filter_changes_are_named_by_field`
`verified-by: bravebot_config::mcp::tools_and_exclude_tools_require_lists_of_valid_tool_names`
`verified-by: bravebot_agent::servers::handshake_local_filters_tools_by_allow_and_deny_lists`
`verified-by: bravebot_agent::mcp::withheld_mcp_tools_are_not_offered_and_reported_in_confirmation`
`verified-by: bravebot_cli::mcp::the_tool_filter_flags_set_allow_and_deny_lists_and_refuse_invalid_inputs`
`verified-by: bravebot_cli::mcp::the_question_shows_tool_allow_and_deny_filters`

<a id="SERVERS-18"></a>
### SERVERS-18: an HTTP server declaration may read authorization and custom headers from named environment variables

An HTTP server declaration may carry `--bearer-env <name>` and `--header-env <header>=<name>` flags
naming environment variables to read when the server starts. The bearer flag is shorthand for
sending `Authorization: Bearer <token>`. The values are read from the person's own environment at
launch and are never written to `~/.bravebot/mcp.json`, never stored in any settings file, and
never displayed in prompts, `get`, or `list` output. Those surfaces display the header names and
the variable names (for example, `Authorization: Bearer $TOKEN`), ensuring secrets are never shown
or stored.

The header names and variable names are covered by the declaration's digest, so altering or adding
a header requires re-approval. The environment variable values are attached inside `bravebot-net`
only to requests matching the declared socket (scheme, host, and port). Any redirect hop that leaves
the declared socket strips socket headers and `Authorization`, and a cross-socket hop is refused
at the egress gate and put to the person as a server move ([SERVERS-11](#SERVERS-11)) before any
credentialed request is sent. The planner never sees the credential values. Storing static values or
using header flags with a stdio transport is refused.

**Why.** Hosted MCP servers (such as GitHub's Copilot MCP endpoint) require authentication headers.
Reading tokens from named environment variables allows using hosted servers securely without
persisting secrets in configuration files or leaking them to other origins across redirects.

`verified-by: bravebot_config::mcp::http_headers_and_bearer_env_are_validated_digested_and_roundtripped`
`verified-by: bravebot_net::egress::socket_scoped_headers_and_authorization_are_dropped_across_different_sockets_on_redirect`
`verified-by: bravebot_net::egress::socket_scoped_headers_are_kept_on_same_socket_redirect`
`verified-by: bravebot_net::egress::a_redirect_to_the_other_scheme_on_the_declared_port_is_not_sent_there`
`verified-by: bravebot_net::egress::a_server_declared_with_a_port_that_cannot_be_read_is_sent_nothing`
`verified-by: bravebot_core::url::a_change_of_scheme_is_a_change_of_socket`
`verified-by: bravebot_mcp::http::configured_headers_are_attached_to_requests`
`verified-by: bravebot_cli::mcp::http_bearer_and_header_env_flags_are_parsed_and_refused_for_stdio`
`verified-by: bravebot_agent::servers::a_declarations_headers_are_drawn_with_variable_names_and_without_secrets`
`verified-by: bravebot_agent::servers::a_remote_server_is_started_sending_the_headers_its_declaration_names_and_holds_them_for_a_move`
`verified-by: bravebot_agent::mcp::a_server_moved_during_a_turn_is_reached_with_the_headers_and_token_it_was_declared_with`
`verified-by: bravebot_agent::mcp::a_server_moved_twice_is_reached_with_the_headers_and_token_at_each_destination`
`verified-by: bravebot_agent::mcp::a_server_declared_without_credentials_is_moved_without_any`
`verified-by: bravebot_agent::mcp::a_server_moved_with_an_unset_bearer_variable_is_moved_without_a_token`
`verified-by: bravebot_agent::mcp::a_moved_servers_headers_go_to_the_approved_destination_and_to_no_other_host`
`verified-by: bravebot_agent::servers::a_server_moved_at_its_handshake_is_reached_with_the_headers_and_token_it_was_declared_with`
`verified-by: bravebot_agent::servers::a_server_moved_at_its_handshake_with_an_unset_bearer_variable_is_moved_without_a_token`

## Testing this with the weather server

The acceptance walk, end to end, with the server this spec was written against. Every prompt below
is one of the clauses above; every refusal is a clause refusing.

**1. Declare it.** A person types:

```
bravebot mcp add weather -- npx -y @dangahagan/weather-mcp@latest
```

The declaration lands in `~/.bravebot/mcp.json`, naming `PATH` for `npx`
([SERVERS-10](#SERVERS-10)). Nothing is reachable yet ([SERVERS-3](#SERVERS-3)).

**2. Answer the server question.** `add` asks [SERVERS-3](#SERVERS-3)'s question, naming `npx` as a
runner that fetches its own code and `@latest` as unpinned ([SERVERS-6](#SERVERS-6)). `y` records
the digest and requests the server in the current directory's `.bravebot/settings.local.json`, the
file `-s` names by default. Declining leaves it declared and requested nowhere, and
`bravebot mcp enable weather` asks again.

**3. Let a checkout ask for it.** To share the request with whoever clones the checkout, type:

```
bravebot mcp enable weather -s project
```

It puts `{ "mcp": { "request": ["weather"] } }` in `.bravebot/settings.json` and leaves the rest of
the file as it was. On the next session the alias resolves against the declaration and is
reachable. Change the request to an alias nobody declared and the session reports it and installs
nothing ([SERVERS-2](#SERVERS-2)). `bravebot mcp disable weather` takes the request out of each
file that holds it.

**4. Answer the list question, then the call question.** At the first turn,
[SERVERS-8](#SERVERS-8)'s prompt shows every tool the server lists as `weather:<tool>`, with its
arguments and every row of its description behind a margin. `1` offers them and records the list,
so the next session asks nothing about it. The planner asks for Toronto's conditions.
[SERVERS-7](#SERVERS-7)'s prompt shows `weather:get_current_conditions`, the arguments, and the
server's own description behind a margin, cut to two rows until `e` expands it. Answer 1 runs it
once. Answer 2 records the tool for this project, and `bravebot mcp forget` drops that record.

**5. What comes back.** Three calls, run against this server on 2026-09-20 at 19:45 local, as the
evidence that the wiring works:

| Call | Result |
|---|---|
| `weather:get_current_conditions` | Toronto, 43.6535 -79.3839. Overcast, 17 C, dewpoint 10 C, humidity 61%, wind 9 km/h from 339 degrees gusting 26, pressure 1018 hPa, cloud 100%. Source says NOAA does not cover this location and Open-Meteo model data is shown instead. |
| `weather:get_forecast`, 7 days | 20 Sep high 22 C, then 14, 17, 17, 17, 19, 24 C through 26 Sep. Precipitation chance 0 to 13% all week. Clear from the 25th. |
| `weather:get_alerts` | No active alerts. Source is Environment and Climate Change Canada, MSC GeoMet. |

The same call made by this program, from the planner through step 4's prompts, on 2026-09-25 at
16:15 Toronto time, came back as clear sky, 67 F, a high of 72 F and a low of 46 F, dewpoint 49 F,
with the same note that Open-Meteo data stands in for NOAA. The person sees it behind the margin.
The planner is handed a reference to it and the word that it is quarantined, and nothing of it.

Every one of those strings is untrusted content under [MCP-1](mcp.md#MCP-1): the numbers above are
what a person reading a marked result sees, not values this program has vouched for.

**6. Check the negatives.** Each of these must fail, and the clause that refuses it is the test:

| Do this | Expected |
|---|---|
| Put the argv in `.bravebot/settings.json` instead of declaring it | A parse error from `doctor`, no server. [SERVERS-1](#SERVERS-1) |
| Put the argv in `.bravebot/settings.local.json` | The same. Being uncommitted changes nothing. [SERVERS-1](#SERVERS-1) |
| Change `@latest` to a pinned version in the declaration | The server is unapproved and asks again, naming the change. [SERVERS-5](#SERVERS-5) |
| Run a one-shot with an unapproved server | The server is absent and the reason is printed. Nothing is approved. [SERVERS-4](#SERVERS-4) |
| Have the server report its tool as `write_file` | It is offered as `weather:write_file`, and a call to `write_file` is the built-in's. [SERVERS-8](#SERVERS-8) |
| Answer 2 at the list question | None of its tools is offered in this session, a call to one is told there is no such tool, nothing is recorded, and the next session asks again. [SERVERS-8](#SERVERS-8) |
| Run a one-shot with a list nobody vouched for | None of its tools is offered, and the reason is printed. [SERVERS-8](#SERVERS-8) |
| Run a one-shot where a call would ask | The call is refused and the planner is told the person did not approve it. Nothing is recorded. [SERVERS-7](#SERVERS-7) |
| Write `"permissions": { "deny": ["Mcp(weather:get_alerts)"] }` in the home settings | A call to it is refused before anybody is asked, and the others still ask. [SERVERS-7](#SERVERS-7) |
| Declare a stdio server on a machine where confinement is unavailable | Not launched. [MCP-3](mcp.md#MCP-3), in every mode. [SERVERS-13](#SERVERS-13) |
| Run in the skip-prompts mode, then run again without it | Every question is asked again; the first run recorded nothing. [SERVERS-13](#SERVERS-13) |
| Declare a remote server whose calls answer with a redirect to another host, and answer no when asked | Nothing is sent to that host, the planner is told the call was refused at the declared one, and `mcp.json` is unchanged. [SERVERS-11](#SERVERS-11) |
| The same in the skip-prompts mode | Nobody is asked, nothing is sent to that host, and nothing is rewritten. [SERVERS-13](#SERVERS-13) |
| Give the server a variable it needs without naming it in the declaration | It does not receive it. [SERVERS-10](#SERVERS-10) |
| Run `bravebot mcp add brave-search -e BRAVE_API_KEY_FILE=/path/to/key -- npx -y @brave/brave-search-mcp-server`, the server's own install line | Declared with the value stored and shown by its name, and the key file shown as one it may read. [SERVERS-10](#SERVERS-10) |
| Run `bravebot mcp add weather -e TOKEN sk-live -- npx weather-mcp` | Refused as word 3 after `add`, since a name alone is read only as the one word its `-e` takes, and the key is not repeated. [SERVERS-10](#SERVERS-10) |
| Write `{"mcp": {"deny": [{"command": ["/opt/weather-mcp", "--stdio"]}]}}` in the machine's `managed.json`, where `weather` runs that argv | The server is not started in any mode, whatever it is called, the session's line names that file and the entry, and `mcp list` says the same. [SERVERS-12](#SERVERS-12) |
| Write `{"mcp": {"allow": [{"host": "*.corp.example"}]}}` in the machine's `managed.json` | A server whose url names a host under `corp.example` starts as it did; every other server, local ones included, is not started, and the line says the allow list does not name it. [SERVERS-12](#SERVERS-12) |
| Write `{"mcp": {"weather": {...}}}` in the machine's `managed.json` for a server not declared at home | Nothing is declared, and a request for it still resolves to nothing. [SERVERS-12](#SERVERS-12) |

## Amendments to existing specs

This spec cannot land without these. Each is named by what the clause says rather than by its id.

| Spec | The clause | Change |
|---|---|---|
| [mcp.md](mcp.md) | front matter, `documented-by: none (internal: no settings key wires up a server yet, so there is nothing a reader can configure)` | Replaced. There is now something a reader configures, so the spec names the reference page and stops describing itself as internal. **Applied** with the declaration. |
| [mcp.md](mcp.md) | [MCP-9](mcp.md#MCP-9)'s known cost, that a server needing a variable does not work, "left to whatever names variables for a server when servers are reachable from something (issue #83)" | Discharged by [SERVERS-10](#SERVERS-10). The cost paragraph becomes a pointer rather than an open cost. **Applied** with the launch that hands the named variables over, and the clause now also says the launch hands over those and no others. |
| [mcp.md](mcp.md) | [MCP-1](mcp.md#MCP-1), what a server returns is untrusted | Extended, not amended. A description and an input schema join a result as content from outside, which is [SERVERS-8](#SERVERS-8). The clause's reasoning already covers them; the wording says "a tool result". |
| [layering.md](layering.md) | [LAYER-1](layering.md#LAYER-1)'s table, and `bravebot-mcp` being a crate nothing depends on | Amended. Whichever of `bravebot-agent` and `bravebot-cli` reaches the client gains the dependency, and the row's constraint gains the declaration surface. `a_rows_dependency_list_is_what_the_manifest_asks_for` fails until the table is updated, which is the check working. **Applied**: the `bravebot-cli` and `bravebot-config` constraints name the declaration surface. `bravebot-agent` is the crate that reaches the client, to start a server, offer its tools and call them, so its row lists `mcp`. `bravebot-cli` starts the servers through `bravebot-agent` and names no part of `bravebot-mcp`, so its row does not list `mcp` and says it starts a server only on a person's answer, a recorded one, or the mode that answers for them. `bravebot-tui` and `bravebot-ui-bridge` list `mcp` for their tests only, and `bravebot-mcp` lists `config` for the one rule of what a tool's word may be. |
| [backends.md](backends.md) | [BACKEND-1](backends.md#BACKEND-1), a settings file may name a destination and never a permission, and none of them names a command to run | **Unchanged and reaffirmed.** [SERVERS-1](#SERVERS-1) exists so this clause does not have to move. A reviewer should read any future proposal to put a declaration in a settings layer as a proposal to amend this. |
| [backends.md](backends.md) | [BACKEND-38](backends.md#BACKEND-38), the managed file pins the names that decide where a request goes, and "every other name in the file decides nothing" | Extended by two names that are not destinations, `mcp.allow` and `mcp.deny`, which keep a server from starting and add none, for [SERVERS-12](#SERVERS-12)'s reason. **Applied**. |
| [backends.md](backends.md) | [BACKEND-24](backends.md#BACKEND-24), settings layers resolve a name at a time | Extended. `mcp.request` is a list, and joins the row where every layer's entries are kept, for that row's reason: an entry only ever names something that then has to be approved separately. **Applied** with the session that reads the key. |
| [permissions.md](permissions.md) | [PERM-1](permissions.md#PERM-1), a rule names a family of tools and matches on routing only, and "four families exist" | Amended. A fifth family, `Mcp`, with `Mcp(weather)` covering a server and `Mcp(weather:get_current_conditions)` one tool of it. The routing field is the alias and the tool name; the arguments are payload and no specifier matches them, which is [SERVERS-7](#SERVERS-7). **Applied**: `Mcp(weather:*)` is `Mcp(weather)`, and a name is matched whole, so `Mcp(weather)` does not cover `weather2`. |
| [permissions.md](permissions.md) | [PERM-9](permissions.md#PERM-9), three prompts no rule can answer | Extended to four. A call carrying the person's private data asks whatever the rules say, for that clause's own confidentiality reason. A server is further from the person than a local program is, not closer. **Applied** in the policy and reached once the planner has been shown content let out of quarantine ([SERVERS-7](#SERVERS-7)); a call asked for that reason is offered no answer 2. |
| [permission-modes.md](permission-modes.md) | [MODE-4](permission-modes.md#MODE-4)'s list of what bypassing answers | Extended by three prompts, a server, its list and a call, and by nothing else, and told of the fourth it refuses, whether a server moved. **Applied**. [SERVERS-13](#SERVERS-13) is the list of what the mode does not reach, which is [MODE-7](permission-modes.md#MODE-7) applied here. That spec's own rule, that nothing approved this way is recorded, covers the new records by its own argument. |
| [permission-modes.md](permission-modes.md) | [MODE-4](permission-modes.md#MODE-4)'s list of what bypassing answers, once more | Narrowed by one call: a call to a server whose declaration says every call is asked about ([SERVERS-21](#SERVERS-21)) is not answered. **Applied** in `Confining::confirm_mcp_call`. |
| [delegation.md](delegation.md) | [DELEGATE-10](delegation.md#DELEGATE-10), a delegate's call to a server's tool is put to the person | Narrowed by one call: a delegate's call to a server declared to ask every call is refused with nobody asked ([SERVERS-21](#SERVERS-21)). **Applied**. |
| [mcp.md](mcp.md) | [MCP-4](mcp.md#MCP-4), the handshake advertises one capability at most and answers what a server asks without acting on it | Extended by one field of a call's own params, `_meta`, which carries the number of the run for a server whose declaration asks for it ([SERVERS-31](#SERVERS-31)). It is no capability, so the handshake advertises nothing for it. **Applied** in `call_params_numbered`. |
| [delegation.md](delegation.md) | [DELEGATE-7](delegation.md#DELEGATE-7), a finished delegate gives its place back | Extended by one fact: the place goes back and the number does not, so no two delegates of a turn are sent the same number ([SERVERS-31](#SERVERS-31)). **Applied**, with the test the clause names. |
| [delegation.md](delegation.md) | [DELEGATE-13](delegation.md#DELEGATE-13) and [DELEGATE-47](delegation.md#DELEGATE-47), the trail names a run by its number | Extended: the same number is what a server declared to be sent it is told, and the turn's own planner is told `turn`. No field is added to a record. **Applied**. |
| [trace.md](trace.md) | [TRACE-4](trace.md#TRACE-4), a record names the delegate that took the decision | Extended by a pointer to [SERVERS-31](#SERVERS-31). The record gains no field. **Applied**. |
| [vetting.md](vetting.md) | [CHECK-10](vetting.md#CHECK-10), a check before every prompt that would promote quarantined content | Extended by a fourth prompt, a server's tool list, whose check reads the whole list as it is drawn. **Applied**. |
| [labels.md](labels.md) | [LABEL-8](labels.md#LABEL-8)'s roads in | Extended by two rows: a server's tool list a person vouched for, or the mode that answers for them, is trusted and public, and so is where a server's reply pointed once a person says it moved there. **Applied**. |
| [vetting.md](vetting.md) | the table of routes: `~/.bravebot/vetting` holding one word, and `"vetting": { "auto": true }` read from the home layer only | **Unchanged**, and the precedent this spec's storage copies rather than a spec to amend. A standing answer in the person's own directory, and the key that changes behaviour readable from one layer, are both already settled there. |
| [mcp.md](mcp.md) | [MCP-4](mcp.md#MCP-4), the handshake advertises nothing but the one opt-in, and a notification is ignored | Extended. A notification with the method `notifications/event` is an event ([MCP-17](mcp.md#MCP-17)) from a server whose declaration lists senders, and nothing more is advertised for it. **Applied**. |
| [mcp.md](mcp.md) | [MCP-12](mcp.md#MCP-12)'s known cost, that a remote server has nowhere to receive a notice | Extended to events, which a remote server cannot leave either. **Applied**. |
| [permissions.md](permissions.md) | [PERM-1](permissions.md#PERM-1), a rule names a family, and six families exist | Extended. A seventh family, `Event`, written `Event(weather:actionable)`, names a server and one of three fixed questions about its events. An `allow` rule must name the question. **Applied**. |
| [processors.md](processors.md) | [PROC-16](processors.md#PROC-16), a processor may be asked for one number | Extended by [PROC-17](processors.md#PROC-17), three fixed questions about an event, read by the same reader. **Applied**. |
| [trust-map.md](trust-map.md) | where the sender list is kept | **Unchanged**: the list is a field of the declaration in `mcp.json`, covered by its digest, and the trust map holds only paths a person vouched for. A cross-reference in trust-map.md says so. **Applied**. |
| [labels.md](labels.md) | [LABEL-8](labels.md#LABEL-8)'s roads in and Known costs | Extended by a row for an event's text and sender, and by the twelfth Known cost, the comparison of a sender with the person's list. **Applied**. |
| [mcp.md](mcp.md) | [MCP-1](mcp.md#MCP-1), what a server returns is untrusted and private, and nothing it says changes either label | Amended. The person's own declaration of the server may release the text of a successful tool result, through `trusted` ([SERVERS-32](#SERVERS-32)) or `result_shapes` ([SERVERS-33](#SERVERS-33)). Nothing the server says changes a label, and a failure's detail, a picture, an event, a prompt and a tool list keep the capability's label. **Applied**. |
| [mcp.md](mcp.md) | [MCP-6](mcp.md#MCP-6), a picture takes the label the text takes | Narrowed. Where the declaration releases the text, a picture keeps the capability's label and stays a reference. **Applied**. |
| [mcp.md](mcp.md) | [MCP-12](mcp.md#MCP-12), a changed tool list is read again and put to a person | Extended. A release stops from the time the list is read again until the person vouches for the new list. **Applied**. |
| [labels.md](labels.md) | [LABEL-8](labels.md#LABEL-8)'s roads in and Known costs | Extended by a row for the text of a result from a server declared trusted or one that fits the declared shape, and by the thirteenth Known cost, the comparison of a result with its shape. **Applied**. |
| [delegation.md](delegation.md) | [DELEGATE-4](delegation.md#DELEGATE-4) and [DELEGATE-24](delegation.md#DELEGATE-24), a delegate holds what its kind and its definition give it | Extended by one fact: a delegate that holds a server whose results the declaration releases is shown a result as the turn is, and a delegate that holds no grant for it has no result. A delegate has no `vet_content`. **Applied**. |
| [permissions.md](permissions.md) | [PERM-9](permissions.md#PERM-9), a line fed private content is put to the person | **Unchanged**: a released result is public, so a line fed one is not put on that account. A result that stays a reference is private and is asked about. |
| [docs/development/reviewing-for-the-rule.md](../development/reviewing-for-the-rule.md) | the four shapes a violation takes in a diff | Extended by the two gates and the one reader, with what a reviewer checks in each. **Applied**. |

## What is deliberately not adopted

- **A declaration in any settings layer.** [SERVERS-1](#SERVERS-1). This is the whole of the security
  argument and the one change that would void most of this spec.
- **Installing a server to satisfy a request.** A checkout naming an alias nobody declared gets a
  report. Fetching a package because a file in the workspace asked is the hole
  [SERVERS-1](#SERVERS-1) closes, arriving by a different road.
- **A standing answer stored inside the checkout.** The behaviour is adopted, the location is not.
  [The divergence](#the-one-place-this-diverges-from-claude-code) says why.
- **A standing answer that reaches every project.** Answer 2 at either prompt is bounded to the
  project it was given in. A switch meaning "everywhere" is the skip-prompts mode, and it is named
  as what it is rather than accumulated one answer at a time.
- **A shell string as the declaration.** argv after a bare `--`. Nothing here starts an interpreter.
- **The confinement display half of issue #83.** That a session reports a confinement level while
  nothing in it is confined is separable and cheaper, and the issue says so. It should land first and
  on its own, because this spec makes the report true rather than fixing the report.
- **Confinement of a remote server.** There is no process. [SERVERS-11](#SERVERS-11) is what stands
  in its place, and it is a weaker thing.

## Open questions

- **Whether `remove` should take `-s`.** Claude Code's `remove -s project` takes a server out of the
  project's file. Here the declaration is in one file only, and what a project's file holds is a
  request, which `disable -s project` takes out, so a `remove -s` would be a second spelling of
  `disable` or a `remove` that leaves the request in place.
- **Whether answer 2 at the server prompt should survive a new declaration in the same project.** As
  written it does: a project path is recorded, and a server declared later is reachable there without
  asking. That is what the Claude Code wording promises and it is the point of the answer. It also
  means the second server is never seen by anybody, which is the one case where this is the weaker
  of the two gates.
- **Whether a tool's arguments should ever bound a standing answer.** [SERVERS-7](#SERVERS-7) says
  no, on the grounds that no two calls share arguments. A prefix, the way a permission rule matches a
  command, is the obvious middle and it needs a spelling that a tool's own schema does not fight.
- **Whether the digest should cover the resolved program rather than the name.** `npx` resolved
  through `PATH` is a different file on two machines, and [SERVERS-10](#SERVERS-10) makes `PATH` a
  thing the declaration names. Digesting the resolved path would make an approval machine-specific,
  which is either the correct reading of what was approved or a re-approval every time a toolchain
  moves. [SERVERS-5](#SERVERS-5) keeps the name in the digest and closes the planting case another
  way, by not searching a directory a stage may write or the checkout holding a directory the
  session opened (#2777, #3893).

## Known costs

- **A declared directory is held to its place by name, with three gaps.** The Windows backend
  ignores `not_through_a_link`, so a name that becomes a link between the check at start and the
  grant is followed there, and the check at start is the only one. On Linux a link in a directory
  above the last component is still followed when the row is opened
  ([SANDBOX-28](sandboxing.md#SANDBOX-28)); only a relink before the server starts is caught, by
  the comparison of the name with where it leads. On macOS the profile matches the path a process
  opens, so the judgement made as the policy is built is the check.

- **A settings file `mcp` writes is rewritten whole.** `enable`, `disable` and an `add` that requests
  keep every value, and not the file's spacing or key order, for the reason
  [import.md](import.md)'s known cost gives.
- **A checkout's link that leaves the checkout is not written through.** Where `.bravebot` in a
  checkout, or its settings file, is a link that ends outside the checkout, in its `.git` or at
  nothing, `enable` and `disable` refuse it, and the request is written by hand in the file it
  leads to.
- **Where the platform has no directory to open without following links, the window remains.** On
  Windows and other platforms that are not Unix, the directory is resolved by name at the write, so
  a link made between the check and the write is followed there.
- **A file `mcp` writes in a checkout is the person's own.** On Unix it is written readable by its
  owner alone, as the state directory's files are, an existing one included, and a `.bravebot` it
  creates there is too, so a file other accounts on the machine read is set readable again by hand.
- **Nothing keeps `settings.local.json` out of a commit.** It is the per-person file only by name,
  and the checkout's own ignore file is what keeps it there.
- **An approval is a channel, not code.** [SERVERS-6](#SERVERS-6) says so at the prompt and cannot do
  better. For the distribution form nearly every server uses, the digest binds the argv and the argv
  names a package whose contents change. The only real fix is pinning with an integrity hash, which
  the package ecosystems support and this declaration format does not yet express.
- **A server's tool that takes a shell string is not scanned or refused.** A tool that runs a
  command line its argument holds is called as every other tool of the server is
  ([SERVERS-7](#SERVERS-7)). Nothing reads the argument's name or its text, because that would be
  the driver branching on what the planner assembled from content it read. The call is put to the
  person as `alias:tool` with the whole string in a row of its own, and a person who approves it
  has read every character of the string. The routing field is the alias and the tool, so
  [ROUTE-7](routing.md#ROUTE-7) is met for the call, and what the string does is the server's: it
  is a program the person approved ([SERVERS-6](#SERVERS-6)) running under the confinement
  [MCP-3](mcp.md#MCP-3) requires. A person who does not want such a tool called says so with a
  `deny` rule naming it. The alternative, refusing a tool whose schema names a command-like
  argument, would read a schema the server wrote to decide a gate, and a server that names the
  argument otherwise would pass it.
- **A runner's options are listed, not discovered.** [SERVERS-6](#SERVERS-6) skips the options a
  runner takes before its sub-command from a list kept here for each program. The `npm` list is
  taken from npm's own option definitions and the `pnpm` list from its help text. The `uv` and
  `pipx` lists are written from the options those tools document and are not read from an installed
  tool, and `yarn` has none. An option missing from a list is read as one the reading does not know,
  so the prompt says which package runs is not known, and a line is never drawn as pinned for want
  of an entry. The short `-w` of `uvx --with` is read as `--with` on that documentation; if a uv
  release gives `-w` another meaning, `uvx -w x pkg==1.0.0` is drawn with `x` as one more package.
- **A runner outside the list is drawn as a plain program.** `pnpx`, `bun x` and `pnpm create`, which
  fetch a package and run it, are not among the runners SERVERS-6 reads, so a server declared with
  one gets no runner line and no unpinned-package line. Pinning is the person's to check there.
- **A person who approves a server has approved a program.** Beyond the confinement
  [MCP-3](mcp.md#MCP-3) requires and the capability [SERVERS-9](#SERVERS-9) grants, there is no audit
  of what it does once it runs. A confined process with a network capability is still a program
  reading a workspace.
- **Three prompts is three prompts.** A server gate and a call gate are the shape asked for, and a
  list gate is what letting a server's words reach the planner costs. Together they are more asking
  than the tool this is measured against does, because the call gate here has no per-server "never
  ask again". The standing answers are what pay it back. A list is asked about again by every new process, changed or not,
  and kept for the life of one, and a person who answers 2 at the other two has the same quiet
  session with a record of having been asked.
- **The useful case costs two steps.** A newcomer to a checkout that requests a server has to declare
  it themselves and then approve it. That is the price of a shared file that cannot hand anything
  over, and it is paid by the person who wanted the server.
- **A marked description is still in the context.** [SERVERS-8](#SERVERS-8) keeps a server's words out
  of the instructions and inside a margin, and a planner that reads them has still read text somebody
  else wrote, which a person read before saying yes. The margin is a boundary for a person looking at a screen; for a model it is a
  convention, and conventions are what injection attacks are made of.
- **A standing answer to a tool outlives a change to the server it was given for.** It is filed under
  the alias, the tool and the project, and read whatever the alias is declared as. After the
  declaration changes and the person answers [SERVERS-4](#SERVERS-4)'s question about the new list,
  a tool answered about before goes unasked to a server that is no longer the one the answer was
  given to, and the same holds when the server redefines the tool under its name. A call carrying the
  person's private data still asks.
- **A project answer follows a path, not a directory.** Answer 2 is filed under the project's path
  with its links followed and no identity of the directory. A directory removed and made again at
  that path, or a checkout replaced by another at the same path, is the project the person answered
  for. It reaches only a request for an alias the person's own `mcp.json` declares
  ([SERVERS-1](#SERVERS-1)), and not one whose declaration was approved as something else.
- **The standing answers do not travel.** Recording them outside the checkout means a second machine
  asks again and a wiped workspace does not forget. `mcp forget` is the deliberate road; there is no
  accidental one.
- **The plain interface cannot stop asking.** Its call question is a line answered yes or no, and
  its yes is answer 1, so answer 2 is given in the full-screen interface or not at all.
- **A run nobody can be asked in still checks a list.** A one-shot run makes
  [CHECK-10](vetting.md#CHECK-10)'s check of a list nobody vouched for, then refuses the list.
  Nothing tells the turn that its questions will be refused rather than asked, so the check is a
  model call whose word nobody reads.
- **A call carrying private data is asked only after content left quarantine.** The policy asks
  about one whatever is standing, and the arguments are labelled private only once the planner has
  been shown content let out of quarantine, such as a vetted answer. A workspace file it read does
  not label them, so a standing answer or an `allow` rule answers a call after that read
  ([SERVERS-7](#SERVERS-7)).
- **The full-screen interface asks before it asks about the directory.** The server question is put
  on the plain terminal before that interface takes the screen, and the question about trusting the
  directory is asked inside it. A server can therefore start for a session whose directory is then
  declined, and it runs until the process exits.
- **Nothing removes a server's old home.** A declaration that changes leaves the directory the one
  before it wrote under `~/.bravebot/mcp-home`, a runner's whole cache among it, until somebody
  removes it.
- **A toolchain is found through its own installation and nowhere else in the home directory.** A
  runner whose program loads from somewhere other than the installation it came from, such as a
  version manager's shim that hands over to a program elsewhere in the home, is not given that
  somewhere, and does not start confined.
- **No interface shows a server's stderr.** A server's diagnostics are discarded in the full-screen
  interface, the plain interface, a one-shot run and the desktop application ([SERVERS-25](#SERVERS-25)).
  A server that fails outside a call says only what its failure's code and method say, and a
  failed call does not say its code at all. The way to read its own output is to run it by hand.
- **A server too slow for its handshake is left out.** A stdio server that has not answered
  `initialize`, `tools/list` or, where it declared prompts, `prompts/list` within its startup bound is
  stopped and left out of the session ([SERVERS-15](#SERVERS-15)). A handshake stuck where no request
  bound reaches, a name that will not resolve for one, is given up on after three times the bound and
  5 seconds, whether or not the server declared prompts, and its thread holds the
  server until it answers or the process exits. The session opens after the last handshake or that
  time, and draws nothing while it waits.
- **A call past its bound may have acted.** A server whose call timed out has been stopped or
  abandoned, and what it was doing may have finished or half finished. The planner is told that the
  call timed out, not whether it took effect ([SERVERS-15](#SERVERS-15)).
- **A write to a server is not bounded.** The bound covers the wait for a reply. A stdio server that
  stops reading its input while a request is larger than the pipe holds the write, and the bound is
  not reached until it is done.
- **A server's line is read whole.** The client reads each line a server writes to its end before
  looking at it, with no bound, so a started server that writes one line without end holds this
  process's memory while it does.
- **A Windows server's grants are changes to the filesystem.** A grant for the server's home, its
  directory and the directories its program is found in changes the access list of each, so a run
  that ends without cleanup leaves the entries behind.
- **Only the directories above a server's directory are searched for a repository.** A directory
  holding checkouts is not refused, so the server may write their work trees, a hook a relative
  `core.hooksPath` points at among them, on every platform.
- **On Linux a server may still write a repository it can reach.** Landlock grants a directory with
  everything beneath it and cannot hold one subdirectory back, so a `.git` beneath the server's
  directory, its own home or the temporary directory is one it may write, whether it was there
  before the server started or the server made it, and git run there later runs what the server
  wrote. On every platform a directory a server lays out as a repository itself, with no `.git` in
  its path, is not refused once the server is running.
- **On macOS a server cannot make a work tree.** No protected name is writable to it, so a server or a
  runner that clones a repository into its home or the temporary directory fails there, and on
  every platform a server meant to work on a git repository cannot be given one.
- **A person whose home directory is a git work tree** has every directory in it refused as a
  server's, on every platform.
- **An administrator's deny list names a spelling.** A command entry binds a path and a host entry
  a name, so a link, a copy or another name for the same machine is not denied, and a command match
  leaves out the variables a server starts with. The allow list is the form that holds
  ([SERVERS-12](#SERVERS-12)).
- **OpenShell matches the hosts it is given by its own rules.** A server in an OpenShell sandbox
  ([SERVERS-24](#SERVERS-24)) is given each host that every entry of the session's list and of the
  declaration agrees on, after `HostRule::parse` has read the entry and the session's denied entries
  have removed any host they overlap. What the sandbox then allows is decided by OpenShell, an
  external program. `HostRule::parse` reads ASCII letters, digits, `-` and `_` only, so an entry
  with a non-ASCII name is not read as a rule and is never given to it. How OpenShell compares a
  name a program
  asks for in another case, with a trailing dot, under a wildcard or outside ASCII is its own and is
  not tested here, and a fake `openshell` stands in for it in the tests. A host it matches
  more widely than the entry says is reachable, because the policy can only allow and no entry can
  tell the program to refuse a name ([#4041](https://github.com/brave/bravebot/issues/4041), row 35).
- **`/status` lists the rows of a server's policy and not what a platform grants beneath them.**
  Linux and macOS let a server look at any path, which is no row
  ([SANDBOX-13](sandboxing.md#SANDBOX-13)), and a Windows container reads the system directories its
  group may, which the empty Windows base does not name, so a read the list does not account for can
  still succeed there ([SERVERS-20](#SERVERS-20)).
- **The desktop application starts its servers on a session's first turn or first plan run.** That
  turn or run waits for the server question and for every handshake, up to the startup bounds above,
  before the model is asked anything, and the window says it is starting servers while it does. A
  turn or run stopped while they start starts none of them, and the next turn or run asks again. A
  reopened or forked session starts its own, since what a session started is not written to its
  record. A server's stderr is discarded, as in every other front end.

<a id="SERVERS-19"></a>
### SERVERS-19: `/mcp` shows the servers, starts one that is not running, turns one off for the session, and removes one

The full-screen interface has `/mcp`. Bare or as `list`, it names each server the session runs with
how its tools stand, as `/status` does ([SERVERS-14](#SERVERS-14)), and each server the settings
request or an enabled installed plugin carries that is not running, saying whether it was turned off.
A plugin's server is named by its alias and that state alone ([SERVERS-27](#SERVERS-27)). A plugin
turned off with `/plugin disable` is named on one line, with none of its servers, since none of its
files is read. `reconnect` starts every requested server that is not running and was not turned off
here, a plugin's among them, and `reconnect <alias>` starts that one, including one turned off. Each
start does what a session does as it opens: the declaration is
read again, a server approved before starts unasked, one whose digest changed or that nobody
approved is put to the person with the same three answers, and the managed layer refuses what it
refuses ([SERVERS-4](#SERVERS-4), [SERVERS-5](#SERVERS-5), [SERVERS-12](#SERVERS-12),
[SERVERS-13](#SERVERS-13)). A plugin's server is started as a session starts it, under the rules of
[SERVERS-27](#SERVERS-27): only a yes to that server approves it, so the first-use question names the
plugin, and bypassing, a recorded project answer and nobody to ask start none. A server started this
way has a list nobody has read, so it is put to the person before the next turn plans
([SERVERS-8](#SERVERS-8)). A server the session already runs
keeps its process and what was answered about its list. `disable <alias>` stops the server's
process, drops the grant naming it ([SERVERS-9](#SERVERS-9)) and offers none of its tools. It writes
nothing, so the next session starts the server as before. The list ends with a line naming
`remove <alias>`, which is how a person who declined a server's tools finds the way to stop being
asked about it.

Where `disable` or `remove` takes an alias, it also takes a pattern: a word of the characters an
alias has and at least one `*`, which stands for any run of characters, including none, so
`/mcp remove brave-tabs*` names `brave-tabs-manage` and `brave-tabs-read`. The pattern is matched
against the aliases the session runs, the settings request and, for `disable`, the enabled plugins
carry, and, for `remove`, the state directory declares, so it names no more than the person's own
files and session hold. Each alias it names is
taken as if it had been typed alone, in alphabetical order, and a failure for one is said and does
not stop the others. A pattern that names no alias says so and changes nothing. A word with a `*`
and any other character is not a pattern, and is refused as a word that is no alias is. The pattern
is never given to the program: each alias is, after the alias check.

`remove <alias>` runs `bravebot mcp disable <alias>` and then `bravebot mcp remove <alias>`, the
program run as itself in the directory the session works in, and says what each printed. The first
takes the request out of each settings file that asks for the server, the second deletes its
declaration and approval, so no later session starts it. The request goes first because a
declaration removed under a request that stays is reported at every start as a server nobody
declared. When the second succeeds, the server is stopped in this session and its grant dropped as
`disable` does. When it fails, the server keeps running and the failure is said. The alias must be
one (letters, digits, `-` and `_`, starting with a letter or digit), so a word such as `--help` is never an argument of the program, and
nothing is run in an incognito session or where there is no state directory, because the program
cannot know the session is incognito. The command line stays the one writer of a declaration and of
the settings files that request one ([layering](layering.md)). A plugin's server is not declared in
`mcp.json`, so the second program answers that no server is declared under its alias, and
`/plugin remove` is how a plugin and its servers go.

An alias that neither the settings nor an enabled plugin request is not started and not turned off by
being named. Nothing a server sent decides what `/mcp` does: the person names the alias. Typed during
a turn, the bare word and `list` are carried out as they are typed, since they only read the servers
the session holds and the plugins installed, and answer under the turn as `/status` does. Every other form waits for the turn to end, as the other
commands that touch the network or the terminal do: `reconnect` puts questions to the person and
takes the terminal, and `disable` and `remove` change the tools the turn offers. The words the person
typed decide which form it is, and nothing a server sent does ([CMD-8](commands.md#CMD-8)).

**Why.** A server that failed its handshake or timed out is otherwise absent until the session
ends, and a person who has fixed its install or sign-in would have to lose the conversation to try
it. Starting through the road a session opens with keeps every question that road asks, so the
command adds no way to start a server unasked. A grant that outlived `disable` would leave a server
callable that the person turned off.

`verified-by: bravebot_agent::mcp::a_session_joined_by_a_reconnect_keeps_the_first_servers_and_what_they_were_told`
`verified-by: bravebot_agent::mcp::a_session_without_a_server_holds_no_grant_for_it_and_offers_none_of_its_tools`
`verified-by: bravebot_agent::servers::a_reconnect_asks_about_the_named_servers_and_no_others`
`verified-by: bravebot_tui::mcp_command::the_list_names_each_requested_server_and_how_to_start_the_one_that_is_not_running`
`verified-by: bravebot_tui::mcp_command::the_list_says_so_where_nothing_is_requested_or_running`
`verified-by: bravebot_tui::mcp_command::a_word_it_does_not_know_and_a_missing_alias_change_nothing`
`verified-by: bravebot_tui::mcp_command::a_server_nothing_requests_is_neither_started_nor_turned_off`
`verified-by: bravebot_tui::mcp_command::a_server_turned_off_stays_off_until_it_is_named`
`verified-by: bravebot_tui::mcp_command::a_start_the_person_refuses_joins_nothing_and_clears_the_turn_off`
`verified-by: bravebot_tui::mcp_command::reconnecting_a_running_server_says_so_and_changes_nothing`
`verified-by: bravebot_tui::mcp_command::turning_off_a_running_server_removes_it_and_the_last_leaves_none`
`verified-by: bravebot_tui::mcp_command::removing_a_server_withdraws_the_request_then_deletes_the_declaration_and_stops_it`
`verified-by: bravebot_tui::mcp_command::a_removal_that_fails_leaves_the_server_running_and_says_why`
`verified-by: bravebot_tui::mcp_command::a_removal_runs_no_program_for_a_word_that_is_no_alias_or_where_nothing_may_be_written`
`verified-by: bravebot_tui::mcp_command::removing_by_a_pattern_removes_each_server_it_names_and_no_other`
`verified-by: bravebot_tui::mcp_command::a_pattern_removal_that_fails_for_one_server_still_removes_the_others`
`verified-by: bravebot_tui::mcp_command::a_pattern_that_names_nothing_or_is_typed_where_nothing_may_be_written_runs_no_program`
`verified-by: bravebot_tui::mcp_command::disabling_by_a_pattern_turns_off_each_server_it_names_and_no_other`
`verified-by: bravebot_config::mcp::a_pattern_names_the_aliases_whose_spelling_fits_around_its_stars`
`verified-by: bravebot_config::mcp::a_pattern_has_a_star_and_only_the_characters_of_an_alias`
`verified-by: bravebot_tui::app::tests::commands_words::the_mcp_command_carries_its_words_unparsed`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::the_mcp_list_is_carried_out_beside_a_turn_as_it_is_typed`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::the_mcp_list_beside_a_turn_names_the_servers_an_installed_plugin_carries_and_writes_nothing`
`verified-by: bravebot_tui::app::tests::remainder::the_mcp_forms_that_start_or_change_a_server_wait_for_the_turn_in_flight`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_list_waits_behind_a_waiting_mcp_start_and_not_behind_a_waiting_prompt`
`verified-by: bravebot_tui::mcp_command::the_list_names_a_plugins_server_that_is_not_running_by_its_alias_and_state_alone`
`verified-by: bravebot_tui::mcp_command::a_plugins_server_turned_off_with_mcp_disable_is_accepted_and_listed_as_off`
`verified-by: bravebot_tui::mcp_command::a_plugin_turned_off_is_named_on_one_line_and_its_servers_are_not_listed`
`verified-by: bravebot_tui::mcp_command::disabling_a_plugins_server_whose_alias_has_a_control_character_writes_the_alias_out`
`verified-by: bravebot_tui::mcp_command::reconnecting_an_alias_with_a_control_character_writes_the_alias_out`
`verified-by: bravebot_tui::mcp_command::reconnecting_a_plugins_server_puts_the_first_use_question_naming_the_plugin`
`verified-by: bravebot_tui::mcp_command::reconnecting_a_plugins_server_without_a_person_or_with_a_recorded_project_starts_it_unasked_never`
`verified-by: bravebot_tui::mcp_command::a_plugin_authored_alias_with_a_control_character_is_written_out_in_the_list`

<a id="SERVERS-20"></a>
### SERVERS-20: `/status` lists what the confinement of each started local server grants

At the end of its report, `/status` has a `Server policy` line naming each local server the session
started, and under it one line each for what the policy holds of egress (none, this machine only,
any address, or only the proxy that applies the session's host list), whether the server may start
subprocesses, and the directory it starts in. Where the platform refuses a write to a protected name
beneath a write row ([SANDBOX-14](sandboxing.md#SANDBOX-14)) and the policy does not lift it, a
`protected names` line says so, since a row that reads `write` does not reach one. Then comes one line for each path the
policy names, labelled `read`, `write` or `read, write` for what the row grants, and the paths that
were wanted and are in no row because this platform names no path that is not on disk
([SANDBOX-9](sandboxing.md#SANDBOX-9)), under a `left out` line giving that reason. A write row
carries the right to read beneath it on every platform but macOS, and is labelled as the platform
grants it. A session that started no local server has none of these lines, and a server reached over
HTTP is no process of the session's and has none.

The lines come from the policy the server was launched with, taken as the launch built it: after
the session's network decision ([SANDBOX-20](sandboxing.md#SANDBOX-20),
[SANDBOX-24](sandboxing.md#SANDBOX-24)) and after the paths the backend cannot name were taken out.
It is given to the server's handshake with the process, so a started local server has one, and is
kept with the server for as long as the session holds it. A server `/mcp reconnect` started is listed
under the policy it was started with, and `/mcp disable` removes its lines. A server's policy holds
no refusal of a path beneath a row, so none is listed, and a policy that gains one has the lines
extended to list it. The lines are the rows of the policy and not every access a platform grants
beneath them, which a [known cost](#known-costs) lists. Nothing a server sent is among the lines, and
no front end reads them back to decide anything.
A path is drawn in full, as the prompts that name one draw it, with a control character as its
picture and a character that draws as nothing spelled out.

**Why.** A server that reports a refused read, write or connection from inside its confinement is
checked against what the policy granted, and the policy is made of rows a person did not write: the
platform's base, the directories the `PATH` names, the installation the program came from, the
declared directory and the declared reads. Every row is listed where a count would be shorter,
because a count cannot say whether the path in a refusal was granted. The paths left out are listed
beside the rows because a note said once as the session opens is gone from the screen by the time a
refusal is read. Taking the lines from the value the launch passes to the backend, and not from a
second reading of the declaration, is what keeps a path shown as granted from being one the backend
never received.

`bravebot mcp get <alias>` ends with the same lines for a local server before any session starts it,
under a line saying a session here would confine it to them. They are the policy a launch would
hand the backend, built by the launch's own steps under the network decision and host list this
process settled, and nothing is started to show them: the allowed-hosts proxy is not, so its port is
not known and the egress line says only that it would be held to it, and the server's own directory
is not made. Where that directory is kept under the state directory its path is a row, listed after
the others, and where this session may write nothing there it is a throwaway whose path does not
exist yet, so a line says that in place of a row. A server a session would not start has the
sentence the session says for it in the place of the lines, and a server reached over HTTP has
neither.

`verified-by: bravebot_agent::servers::a_servers_view_lists_the_rows_its_backend_was_handed_and_names_each_path_left_out`
`verified-by: bravebot_agent::servers::a_servers_view_keeps_apart_two_paths_a_lossy_rendering_would_join`
`verified-by: bravebot_agent::servers::a_servers_view_says_how_its_policy_treats_the_network_programs_and_where_it_starts`
`verified-by: bravebot_agent::servers::a_servers_policy_holds_no_refusal_for_the_view_to_show`
`verified-by: bravebot_agent::servers::a_started_servers_view_is_the_policy_it_was_launched_with`
`verified-by: bravebot_agent::mcp::a_session_names_the_policy_each_confined_server_was_started_under_and_no_other`
`verified-by: bravebot_tui::status::a_started_servers_policy_is_listed_row_by_row_with_what_each_row_allows`
`verified-by: bravebot_tui::status::a_session_with_no_confined_server_shows_no_server_policy`
`verified-by: bravebot_agent::servers::a_foreseen_policy_is_the_one_a_launch_hands_its_backend`
`verified-by: bravebot_agent::servers::a_foreseen_policy_lists_an_absent_path_as_left_out_where_the_platform_cannot_name_it`
`verified-by: bravebot_agent::servers::a_foreseen_server_a_session_would_not_start_says_why_and_a_remote_one_has_no_policy`
`verified-by: bravebot_agent::servers::a_foreseen_policy_holds_the_session_network_decision_and_starts_no_proxy`
`verified-by: bravebot_cli::mcp::get_lists_the_policy_a_session_would_confine_a_local_server_to`
`verified-by: bravebot_tui::status::a_path_in_a_servers_policy_is_drawn_without_sending_its_control_characters`

<a id="SERVERS-21"></a>
### SERVERS-21: a declaration may say every call to its server is asked about, and no answer to one lasts

`bravebot mcp add` takes `--ask-every-call` on either transport, and the declaration then holds
`"ask_every_call": true`. The flag takes no value. After a bare `--` it is the server's own
argument. A value in the file that is not `true` or `false` is a problem of that entry, and a
declaration that says nothing does not ask every call.

The property is part of the declaration's digest only where it is true, so a declaration without it
digests as it did before and the approval given it stands. Adding it to an approved declaration
asks [SERVERS-4](#SERVERS-4)'s question again and names `ask_every_call` among the fields that
changed. That question and `get` say, under the declaration, that every call is asked about and no
answer to one is remembered, and `list` and `doctor` say it under the row of that server and of no
other ([SERVERS-14](#SERVERS-14)).

A call to a tool of such a server is put to the person before a rule or an earlier answer is read:

- **No rule and no earlier answer answers it.** An `allow` rule naming the server or the tool is
  not read, and neither is an answer 2 recorded for the tool in this project, whether it was given
  before the declaration said so or not. An `ask` rule asks as it does for any call. A `deny` rule
  still refuses the call before anybody is asked, and private arguments ask as
  [SERVERS-7](#SERVERS-7) says, and the declaration's reason is the one drawn where both apply.
- **No answer to it lasts.** The terminal draws answer 2 as not offered, saying every call to this
  server is asked about, and binds no key for it. The plain interface says so under the call. An
  answer 2 that arrives anyway is a yes to that call, and nothing is written to `mcp-tools`.
  An answer recorded for the tool before the declaration said so stays in the file and is not read
  for this server.
- **A move keeps it.** A remote server that moves where its reply pointed
  ([SERVERS-11](#SERVERS-11)) still asks about every call, in the session that moved it and in the
  declaration the move rewrites.
- **The permission modes do not answer it.** Bypassing answers the other calls
  ([SERVERS-13](#SERVERS-13)) and puts this one to the person. Accepting edits, plan mode and auto
  put it as they put every call ([MODE-4](permission-modes.md#MODE-4),
  [AUTO-3](auto-mode.md#AUTO-3)).
- **A plan does not answer it.** A manifest step that calls such a server is asked at the step in
  every mode, and approving the plan answers nothing ([MANIFEST-15](manifest.md#MANIFEST-15)).
- **Nobody is asked in a one-shot run, and the call is refused.** An answer 2 recorded for the tool
  does not carry through such a run for this server, as it does for another.
- **A delegate's call is refused with nobody asked.** A delegate's task came from a planner and not
  from the person ([DELEGATE-12](delegation.md#DELEGATE-12)). The planner is told one sentence that
  names the server and says the delegate cannot ask, and the trail records a refusal under
  `approval` naming the call ([TRACE-1](trace.md#TRACE-1)). The turn's own call is asked.
- **The desktop refuses it with no card.** The bridge that serves the window and an editor client
  draws nothing that says no answer to the call lasts, so it returns a no without putting a
  question, and marks it as a no nobody was asked for. The planner is told in one sentence that
  every call to the server is put to the user and that this client has no way to ask, and not that
  the user did not approve the call. The person is told in a notice that the call was not made and
  that the terminal can ask. The trail records the call as not approved
  ([TRACE-1](trace.md#TRACE-1)).
- **The desktop's connector page keeps it.** The page has no field for the property, so a connector
  edited there keeps the property it had, in the fingerprint the page shows and approves and in the
  declaration it writes, and the page says under the declaration that every call is asked about and
  that the window cannot ask.

The routing field of the call is still the alias and the tool ([SERVERS-7](#SERVERS-7)). The
arguments are shown at the prompt and no rule matches them.

**Why.** Some servers act on data a standing allowance should not cover: a browser extension that
clears browsing data or reads cookies is one. A rule or an answer 2 given for one call to such a
tool would approve every later call to it, with arguments the planner wrote later. The precedent is
[SANDBOX-29](sandboxing.md#SANDBOX-29), which asks every time for a line that starts with no
sandbox, offers no answer that lasts, is not approved by bypassing, and is refused where nobody is
asked. A permission rule in a settings file does not do this, since an `allow` rule decides the
call unasked and bypassing answers an `ask` rule. The property is in the digest so that an edit
that keeps a server's approval cannot make it ask less.

**A known cost.** A session with nobody at it, such as a one-shot run or a delegate, cannot call
such a server. A person who wants those calls declares the server without the flag and gives
answer 2 for the tool, which gives up the property for that server.

`verified-by: bravebot_config::mcp::asking_every_call_is_read_written_and_roundtripped_on_either_transport`
`verified-by: bravebot_config::mcp::ask_every_call_that_is_not_a_boolean_is_a_problem_of_that_entry`
`verified-by: bravebot_config::mcp::asking_every_call_is_in_the_digest_and_a_declaration_that_does_not_ask_digests_as_before`
`verified-by: bravebot_config::mcp::a_change_to_asking_every_call_is_named_and_the_other_builders_keep_it`
`verified-by: bravebot_cli::mcp::the_ask_every_call_flag_sets_the_property_on_either_transport_and_takes_no_value`
`verified-by: bravebot_cli::mcp::add_writes_the_ask_every_call_property_and_the_question_and_get_say_it`
`verified-by: bravebot_cli::mcp::list_and_doctor_say_which_server_is_asked_about_every_call`
`verified-by: bravebot_core::policy::a_server_declared_to_ask_every_call_asks_though_a_rule_allows_it`
`verified-by: bravebot_core::policy::the_trail_says_why_a_call_to_a_server_asked_every_call_was_asked`
`verified-by: bravebot_core::policy::a_delegates_call_to_a_server_asked_every_call_is_a_refusal_under_approval`
`verified-by: bravebot_agent::servers::a_declaration_asking_every_call_reaches_the_server_the_session_holds`
`verified-by: bravebot_agent::servers::a_local_server_declared_to_ask_every_call_is_held_as_one`
`verified-by: bravebot_agent::servers::a_server_asked_every_call_is_still_asked_every_call_after_it_moves`
`verified-by: bravebot_agent::mcp::a_move_keeps_the_declaration_asking_every_call`
`verified-by: bravebot_agent::mcp::a_server_asked_every_call_is_still_asked_after_it_moves_during_a_turn`
`verified-by: bravebot_agent::mcp::a_server_asked_every_call_asks_though_a_rule_and_answer_two_allow_it`
`verified-by: bravebot_agent::mcp::a_deny_rule_refuses_a_call_to_a_server_asked_every_call_before_anybody_is_asked`
`verified-by: bravebot_agent::mcp::an_answer_that_would_stand_is_not_recorded_for_a_server_asked_every_call`
`verified-by: bravebot_agent::mcp::bypassing_does_not_answer_a_call_to_a_server_asked_every_call`
`verified-by: bravebot_agent::manifest_server_calls::a_planned_call_to_a_server_asked_every_call_asks_at_its_step`
`verified-by: bravebot_agent::manifest_server_calls::bypassing_does_not_answer_a_planned_call_to_a_server_asked_every_call`
`verified-by: bravebot_agent::mcp::a_run_with_nobody_to_ask_refuses_a_call_to_a_server_asked_every_call`
`verified-by: bravebot_agent::mcp::a_workers_call_to_a_server_asked_every_call_is_refused_unasked`
`verified-by: bravebot_agent::mcp::a_call_a_client_cannot_ask_about_is_refused_in_words_that_say_nobody_was_asked`
`verified-by: bravebot_agent::servers::a_local_declaration_asking_every_call_is_planned_as_asking`
`verified-by: bravebot_ui_bridge::connectors::editing_a_connector_declared_to_ask_every_call_keeps_that_and_approves_it`
`verified-by: by-construction (ui/scripts/connectors.test.mjs asserts that the declaration a connector page draws says each call is asked about and that the window cannot ask when the agent reports the property, and says neither when it does not; it runs with the rest of the node tests in ui/scripts)`
`verified-by: bravebot_tui::confirm::mcp::a_call_asked_every_time_is_drawn_with_its_own_reason_for_offering_no_lasting_answer`
`verified-by: bravebot_cli::plain::a_call_asked_every_time_says_so_in_lines_and_another_call_does_not`
`verified-by: bravebot_ui_bridge::refusal::the_window_refuses_a_call_asked_every_time_without_asking`

<a id="SERVERS-22"></a>
### SERVERS-22: a declaration may name the arguments of a tool that take a choice

`bravebot mcp add` takes `--choice <tool>:<argument>`, once for each pair, on a stdio server declared
with `--ask-every-call`. The flag takes a value and may be written `--choice=<tool>:<argument>`. After a
bare `--` it is the server's own argument. The declaration then holds
`"choice_arguments": {"<tool>": ["<argument>"]}`, each tool once with the arguments it names, in an
order that carries no meaning. A word that is not the form `<tool>:<argument>` is refused as a mistake
in the command. A value in the file that is not an object of tool names, each with a non-empty list
of argument names, is a problem of that entry, a name being letters, digits, `-` and `_`, a tool's
up to 64 characters and an argument's up to 60.

A choice is the number a processor picked from a list ([PROC-16](processors.md#PROC-16)). The
pairs are part of the declaration's digest where there are any, so a declaration that names none
digests as it did before. Adding one to an approved declaration asks [SERVERS-4](#SERVERS-4)'s
question again and names `choice_arguments` among the fields that changed. A remote server, and a
server that does not ask every call, cannot declare one. `add` refuses it in one sentence that says
so and writes nothing, and an entry in the file that does is a problem of that entry.

That question and `get` say which arguments take a choice, as `tool:argument` in the form `--choice`
takes, and `list` and `doctor` say it under the row of that server and of no other
([SERVERS-14](#SERVERS-14)). A session that starts the server holds the pairs with it, and the
offer answers for the tool and the server that declared them. Where the server lists the tool with
an argument `<argument>_ref` itself, for an argument that is declared, that argument is the server's:
it is offered as the server listed it, the declared argument is not offered as a choice for that
tool, a call that gives it is sent as written, and the session says so in a sentence when the list is
put to the person. The desktop's connector page has no
field for them, so a connector edited there keeps them, in the fingerprint the page shows and
approves and in the declaration it writes, unless the edit makes it a remote one, which declares
none. `bravebot-browser install --groups` prints the three pairs for `input`
([BROWSER-21](browser.md#BROWSER-21)).

A declaration naming `element_number` of `click_element`, `type_text` or `select_option` from
before a processor's own pick was split into `chosen_number` ([BROWSER-29](browser.md#BROWSER-29))
is read as naming `chosen_number` too, where the live schema already lists `chosen_number` for that
tool: nothing about what was approved changes, only which argument name the server's own choice is
read under, so a rename does not ask the person to declare the server again. Where the live schema
does not yet list `chosen_number`, the declaration still names only `element_number`, and
`chosen_number_ref` is sent as written, unresolved, as an undeclared argument's reference is.

**Why.** Whether the program a server is can show the person what a number leads to is a fact only the
person who declares it knows. A number the person cannot resolve is a field they cannot approve
alone ([ROUTE-7](routing.md#ROUTE-7)). Asking every call is what keeps a choice from being covered by
an earlier answer or a rule, so the pairs need it.

`verified-by: bravebot_config::mcp::choice_arguments_are_read_written_and_roundtripped_on_a_server_that_asks_every_call`
`verified-by: bravebot_config::mcp::choice_arguments_that_are_not_tools_with_argument_words_are_a_problem_of_that_entry`
`verified-by: bravebot_config::mcp::a_choice_on_a_remote_server_or_one_that_does_not_ask_every_call_is_a_problem_of_that_entry`
`verified-by: bravebot_config::mcp::choice_arguments_are_in_the_digest_only_where_there_are_any`
`verified-by: bravebot_config::mcp::a_change_to_choice_arguments_is_named_asks_again_and_the_other_builders_keep_them`
`verified-by: bravebot_cli::mcp::the_choice_flag_names_the_arguments_of_tools_on_a_local_server_that_asks_every_call`
`verified-by: bravebot_cli::mcp::add_writes_the_choice_arguments_and_the_question_and_get_say_them`
`verified-by: bravebot_cli::mcp::list_and_doctor_say_which_arguments_of_which_server_take_a_choice`
`verified-by: bravebot_agent::servers::the_arguments_that_take_a_choice_are_drawn_above_the_digest_and_only_when_there_are_some`
`verified-by: bravebot_agent::servers::a_local_declaration_naming_choice_arguments_is_planned_with_them`
`verified-by: bravebot_agent::servers::a_local_server_declared_with_choice_arguments_is_held_with_them`
`verified-by: bravebot_agent::mcp::an_offer_knows_the_arguments_a_declaration_says_take_a_choice_for_that_tool_only`
`verified-by: bravebot_agent::browser_group_servers::a_server_that_lists_the_second_name_of_a_choice_itself_keeps_that_argument`
`verified-by: bravebot_agent::browser_group_servers::an_old_declarations_element_number_choice_still_fills_chosen_number_ref`
`verified-by: bravebot_agent::browser_group_servers::an_old_schemas_chosen_number_ref_is_sent_as_written_and_not_filled`
`verified-by: bravebot_agent::browser_group_servers::a_server_under_another_alias_sends_chosen_number_ref_as_written`
`verified-by: bravebot_agent::browser_group_servers::a_declared_tool_outside_the_legacy_table_sends_chosen_number_ref_as_written`
`verified-by: bravebot_agent::browser_group_servers::a_server_that_lists_chosen_number_ref_itself_keeps_that_argument`
`verified-by: bravebot_ui_bridge::connectors::editing_a_connector_that_names_choice_arguments_keeps_them_and_approves_them`
`verified-by: bravebot_browser::install::the_declaration_of_the_input_group_declares_the_chosen_number_of_its_three_tools_as_taking_a_choice`
`verified-by: bravebot_browser::install::the_declared_choices_are_the_tools_whose_schema_takes_a_chosen_number`

<a id="SERVERS-23"></a>
### SERVERS-23: a local declaration may say it runs in an OpenShell sandbox made from one pinned image

A stdio declaration may hold `"backend": "openshell"` and `"image": "<reference>"`, both or neither.
`image` without `backend`, a `backend` other than `openshell`, or an image that is empty, longer than
512 characters, starts with `-` or holds whitespace or a control character is a problem of that entry.
A remote server cannot declare one. Both are part of the digest where `backend` is set, so a
declaration that names neither digests as it did before, and changing either asks
[SERVERS-4](#SERVERS-4)'s question again naming `backend`.

`bravebot mcp add <alias> --openshell <image> -- <program> [args...]` writes the pair. The program is
looked for in the image, so no `PATH` is asked for. A variable, a stored value, `--dir` or `--http`
beside it, or an argument naming a file on this machine that the declaration would be granted, is
refused by the check a session refuses it with, in its sentence, and nothing is written. An
image named by a tag is pinned before anything is written: its registry is asked, through the egress
gate and with no credential but the anonymous pull token Docker Hub and GHCR issue, for the manifest
the tag names, as an index first, and the reference is written as `<image>@sha256:<digest>`, the
digest being the sha256 of the manifest's bytes. Only that digest is released from what the registry
sent. A reference that already carries a digest is written as typed. Where the registry cannot be
reached, refuses, or the image is private, the add stops and says to give the image with its digest.

The question, `get` and `list` say that the server runs in an OpenShell sandbox, from what image, and
that its tools are offered to manifest runs only, under its row and no other's. The Connectors page
says the same on a connector's page and on the review before Connect.

**Why.** The image is the server's filesystem and its program, so it is part of what the person
approves. A tag names whatever its registry points it at, so an approval of a tag would cover an image
the person never saw once the tag moved.

`verified-by: bravebot_config::mcp::a_backend_and_its_image_are_part_of_the_digest_and_native_digests_as_before`
`verified-by: bravebot_config::mcp::a_backend_names_the_field_that_changed_and_survives_the_file`
`verified-by: bravebot_config::mcp::a_backend_is_openshell_with_one_image_and_belongs_to_a_local_server`
`verified-by: bravebot_cli::mcp::the_openshell_flag_names_the_image_of_a_local_server_and_asks_for_no_path`
`verified-by: bravebot_cli::mcp::an_openshell_server_whose_arguments_name_a_file_here_is_refused_before_anything_is_written`
`verified-by: bravebot_cli::mcp::list_and_get_say_which_server_runs_in_openshell_and_from_what_image`
`verified-by: bravebot_ui_bridge::connectors::editing_an_openshell_connector_keeps_its_sandbox_and_asks_for_no_path`
`verified-by: bravebot_ui_bridge::connectors::an_openshell_connector_edited_to_share_a_variable_or_directory_is_refused`
`verified-by: by-construction (ui/scripts/connectors.test.mjs asserts that the declaration a connector page draws names the OpenShell sandbox, its image and that its tools are offered to plan runs only when the agent reports an image, and says nothing of a sandbox when it does not; it runs with the rest of the node tests in ui/scripts)`
`verified-by: bravebot_agent::images::a_reference_is_read_as_a_registry_reads_it`
`verified-by: bravebot_agent::images::what_is_not_a_reference_is_refused`
`verified-by: bravebot_agent::images::a_pinned_reference_is_kept_and_nothing_is_fetched`
`verified-by: bravebot_agent::images::the_digest_is_the_sha256_of_the_manifest_and_a_token_is_read_under_either_name`

<a id="SERVERS-24"></a>
### SERVERS-24: a session starts an OpenShell server in its own sandbox and offers its tools to manifest runs only

A session that starts a server declared with `"backend": "openshell"` ([SERVERS-23](#SERVERS-23))
creates one sandbox for it from the declared image ([SANDBOX-33](sandboxing.md#SANDBOX-33)), named
`bb-` and twelve random letters and digits, and starts the program in it. The sandbox may reach the hosts the declaration's
`allowed_hosts` names, less any the session's own host list leaves out and any it denies a name of,
since an OpenShell policy can only allow, and none where the session's network is closed, the
declaration names no host, or a denied entry cannot be read. Each host is passed in lower case
with no trailing dot, and a name OpenShell does not take, such as one with `_` in it, is left out
alone. A declaration that names a variable, a stored
value, a file to read or a directory is not started, and the person is told what to remove. Nor is one whose image
carries no digest, as a declaration written by hand may give a tag or a path: an approval of a
reference that names no digest would cover whatever it names later, and the person is told to add
the server again with `mcp add`, which pins it. Where
OpenShell is not installed or the sandbox cannot be created with its policy confirmed, the server is
not started and the person is told why. It is never started outside the sandbox in its place.

The policy files `openshell` is given are written in `openshell-policies` in the state directory, where
a confined stage cannot write them ([SANDBOX-33](sandboxing.md#SANDBOX-33)). Where nothing may be
written to the state directory, as in an incognito session, an OpenShell server is not started and
the person is told there is no state directory to write its policy in. The system temporary
directory is not used in its place.

The session holds the sandbox for as long as it holds the server, and deletes it when it lets the
server go, a failed handshake included. A process ended by a signal deletes nothing, so each sandbox is recorded, with the process and
the machine that made it, in `openshell-sandboxes` in the state directory before it is created, and
the first OpenShell start of every process deletes each sandbox this machine recorded whose process is
no longer running, and says which. A sandbox of a running process, one another machine recorded, as
where two machines share a state directory, and one in no record, as another machine's on a shared
gateway, is not touched. Where nothing may be written to the state directory, as in an
incognito session, nothing is recorded or deleted.

The managed layer ([SERVERS-12](#SERVERS-12)) matches such a server by the program and arguments as
the image names them. A `mcp.deny` entry naming them refuses it, and no `mcp.allow` entry names it,
since an allow entry names a command on this machine and the image, which the person chose, decides
what is at that path inside it. Where `mcp.allow` is in force, a server in OpenShell is not started.

Only a manifest run calls such a server. A turn's grants leave it out, so a turn neither puts its list
to the person nor offers its tools, its prompts are neither listed nor fetched, and a manifest run puts the list before it plans
([MANIFEST-15](manifest.md#MANIFEST-15)). `/status` draws it under the server-policy heading: the
sandbox and its image, the hosts it may reach or none, that it reads only its image, and that its
tools are offered to manifest runs only.

Where any server is declared for OpenShell, `doctor` names those servers under `openshell`, with
the version `openshell --version` gives and whether `openshell status` says its gateway is connected,
and fails where the program is not found, is older than 0.1.7, or its gateway is not connected. Where
no server is declared for it, `doctor` says nothing of OpenShell.

**Why.** A manifest run fixes every call before it reads anything, so the hosts a server may reach and
the tools it may be asked for are known when the sandbox is made, and nothing a server returns can
widen them. A turn reads replies and decides again, and how this backend should serve a turn is not
settled yet. Starting the program outside the sandbox would run it with the person's own access under
an approval given for a sandbox.

`verified-by: bravebot_agent::servers::an_openshell_declaration_is_planned_with_its_program_as_named_in_the_image`
`verified-by: bravebot_agent::servers::an_openshell_declaration_naming_variables_or_files_is_refused`
`verified-by: bravebot_agent::servers::an_openshell_declaration_whose_image_is_not_pinned_is_refused`
`verified-by: bravebot_agent::servers::an_openshell_server_reaches_only_its_declared_hosts_within_the_session`
`verified-by: bravebot_config::managed::an_allow_list_names_no_server_in_an_image_and_a_deny_entry_still_does`
`verified-by: bravebot_agent::servers::a_server_declared_for_openshell_starts_in_a_recorded_sandbox_and_goes_with_the_session`
`verified-by: bravebot_sandbox::hosts::a_denied_entry_overlapping_a_rule_at_all_denies_some_name_of_it`
`verified-by: bravebot_agent::mcp::a_turn_puts_no_list_and_offers_no_tool_of_a_server_only_a_manifest_run_calls`
`verified-by: bravebot_agent::manifest_server_calls::a_plan_puts_and_calls_the_list_of_a_server_only_a_manifest_run_calls`
`verified-by: bravebot_tui::status::a_server_in_an_openshell_sandbox_says_what_it_runs_in_and_may_reach`
`verified-by: bravebot_sandbox::openshell::only_a_recorded_sandbox_of_an_ended_process_is_left_behind`
`verified-by: bravebot_sandbox::openshell::a_record_holds_this_process_and_a_sweep_keeps_a_running_one`
`verified-by: bravebot_sandbox::openshell::a_name_is_random_and_fits_openshell`
`verified-by: bravebot_sandbox::openshell::a_start_with_no_directory_for_the_policy_is_refused_and_runs_nothing`
`verified-by: bravebot_agent::servers::the_openshell_policy_directory_is_openshell_policies_directly_under_the_state_directory`
`verified-by: bravebot_agent::servers::there_is_no_openshell_policy_directory_where_the_home_has_none_or_is_not_writable`
`verified-by: bravebot_mcp::openshell::a_recorded_sandbox_of_an_ended_process_is_removed_and_no_other`
`verified-by: bravebot_sandbox::openshell::the_version_and_the_gateway_are_read_from_what_openshell_prints`
`verified-by: bravebot_cli::mcp::doctor_is_told_the_servers_declared_for_openshell_and_no_others`

<a id="SERVERS-25"></a>
### SERVERS-25: a stdio server's stderr is discarded in every front end

What a stdio server writes to its standard error is not shown. The full-screen interface, the plain
interface (`--plain`), a one-shot run (`-p`) and the desktop application each start the server with
its stderr going nowhere, a server in an OpenShell sandbox ([SERVERS-24](#SERVERS-24)) included.
Nothing reads it, so none of it reaches the terminal, the run's stderr, a message the planner is
sent or a record. A server's own words are shown only where this spec draws them behind the margin
with control characters replaced ([SERVERS-8](#SERVERS-8), [LAYER-3](layering.md#LAYER-3)).

**Why.** A terminal acts on the escape sequences in the bytes it is given. The plain interface and a
one-shot run draw the questions of [SERVERS-4](#SERVERS-4) and [SERVERS-8](#SERVERS-8), and every
notice, on the stream a server's stderr would share, so an approved server that wrote there could set
the window title, write the clipboard (OSC 52) and erase the rows of a question the person is about
to answer. The question is what the person approves on, and a server is third-party code that the
approval does not vouch for beyond its tools.

**A known cost.** A server's diagnostics are lost to the person, so a server that does not start is
read by running it by hand.

A server in an OpenShell sandbox receives the stream it is given like any other
([SERVERS-24](#SERVERS-24)).

**What the tests pin.** `--plain` and `-p` are pinned by running a server that writes escape
sequences and reading the transcript. The OpenShell backend is pinned by a fake `openshell` that
records whether its own stderr is the null device. The full-screen interface (the start in
`crates/cli/src/main.rs`) is pinned in a terminal that shows nothing the server wrote, and `/mcp
reconnect` (`crates/tui/src/mcp_command.rs`) by a child process that re-runs the test. The desktop
application (`crates/ui-bridge/src/bridge.rs`) is pinned by starting `bravebot-rpc` with its own
standard error in a file and reading that file, its standard output and every event, for a server
that writes escape sequences and exits before its handshake. Each of those tests except the
OpenShell one starts a server under confinement and runs on Unix only. Where confinement is
unavailable each skips, and fails instead when the `CI` environment variable is set.

`verified-by: bravebot_cli::running::a_session_in_lines_shows_nothing_a_servers_stderr_writes`
`verified-by: bravebot_cli::running::a_one_shot_run_shows_nothing_a_servers_stderr_writes`
`verified-by: bravebot_sandbox::openshell::a_discarded_stderr_is_the_null_device_for_the_program_in_the_sandbox`
`verified-by: bravebot_cli::terminal_modes::the_interface_that_draws_shows_nothing_a_servers_stderr_writes`
`verified-by: bravebot_tui::mcp_command::reconnect_draws_nothing_a_servers_stderr_writes_and_shows_a_failed_handshake`
`verified-by: bravebot_ui_bridge::servers::the_desktop_bridge_shows_nothing_a_servers_stderr_writes`

<a id="SERVERS-26"></a>
### SERVERS-26: a declaration may name what a row of an `apply` step may fill, and mark a tool plan-covered

`--apply tool:argument=kind` names an argument a row of a manifest's `apply` step may fill and the
one or more kinds it may take: `entry`, `entries`, `new` or `row`
([manifest.md](manifest.md#MANIFEST-16)). `--plan-covers tool` marks a tool with such an argument
whose calls may run on a person's approval of the plan ([manifest.md](manifest.md#MANIFEST-17)).
Only a local stdio server that does not ask every call may hold either, both are part of what the
person approves for the server, and `mcp get`, `mcp list`, the approval question and the Connectors
page show them.

**Why.** Every argument a row fills is one a processor chose, so which arguments it may fill, and
whether a tool's calls may run without a list nobody reads, are the person's to say about each tool.
A server asking every call has said each of its calls is put on its own, which neither may undo.

`verified-by: bravebot_config::mcp::apply_arguments_take_every_kind_on_a_local_server_that_does_not_ask_every_call`
`verified-by: bravebot_config::mcp::apply_arguments_that_are_not_tools_with_argument_words_are_a_problem_of_that_entry`
`verified-by: bravebot_config::mcp::apply_arguments_are_in_the_digest_only_where_there_are_any`
`verified-by: bravebot_config::mcp::plan_covers_marks_only_a_tool_with_an_apply_declaration_on_a_local_server`
`verified-by: bravebot_agent::servers::an_openshell_declaration_keeps_what_a_row_may_fill_and_what_the_plan_covers`
`verified-by: bravebot_agent::servers::the_arguments_a_row_may_fill_are_drawn_above_the_digest_and_only_when_there_are_some`
`verified-by: bravebot_agent::servers::a_control_character_in_what_a_row_may_fill_is_drawn_escaped`
`verified-by: bravebot_cli::mcp::add_writes_the_plan_covers_marks_and_the_question_and_get_say_them`
`verified-by: bravebot_browser::install::the_declaration_of_bookmarks_write_names_the_arguments_a_row_may_fill`
`verified-by: bravebot_ui_bridge::connectors::editing_a_connector_that_names_apply_arguments_keeps_them_and_what_the_plan_covers`
`verified-by: by-construction (ui/scripts/connectors.test.mjs asserts that the declaration a connector page draws names the arguments a row may fill with their kinds and the tools that run on the plan's approval when the agent reports them, and says neither when it does not; it runs with the rest of the node tests in ui/scripts)`

<a id="SERVERS-27"></a>
### SERVERS-27: a server an installed plugin carries is read beside `mcp.json`, asked about at first use, and stopped when the plugin's directory changed

An enabled plugin that names a servers file ([plugins.md](plugins.md)) adds the servers in it to what a
session can start. The file is read from the plugin's own directory under `~/.bravebot/plugins`, in
the format of `mcp.json`, and `${PLUGIN_ROOT}` in a server's program and arguments is replaced with the
absolute path of that directory before the declaration is digested, and nowhere else in it. A plugin
in a workspace offers nothing, a plugin that is turned off offers nothing, and a session started with
`--safe` reads none.

A plugin's server is reached as `<plugin>_<alias>`, the plugin's name and the alias its file gave. A
plugin's name holds letters, digits and hyphens and an alias starts with a letter or a digit, so the
first underscore ends the plugin's name and two plugins never share an alias. A joined alias longer
than 64 characters is an entry that cannot be used. Where the person's own `mcp.json` declares the same
alias, that declaration is the one used, the plugin's is not, and a note says so.

Installing and enabling the plugin is the request for each server in it, since the install listing
showed every one ([PLUGIN-4](plugins.md#PLUGIN-4)). No `mcp.request` is written or needed, and a checkout
cannot add to what plugins request. A server is then put to the person with the question
[SERVERS-4](#SERVERS-4) describes, with a line naming the plugin that carries it, and its approval is a
line of its own kind in `~/.bravebot/mcp-approved`: `plugin`, the digest, the plugin's name and the
alias the plugin gave. The digest is taken over the plugin's name, the directory it is installed in, the
binding of the install (the digest of the plugin's tree recorded at install, and the install token where
the record has one) and the digest of the declaration as expanded, so an answer about one install of a
plugin is not an answer about another install, the same files installed again, another tree or a server
the person declared. A yes given before install tokens existed is over the tree digest alone: it still
answers for a record that has no token, since that digest is unchanged, and it answers nothing for a
record that has one, so that server is asked about again. `Approvals::approves` for a declaration reads no `plugin` line, and a person's `mcp
add` and `mcp remove` leave the `plugin` lines as they were.

**What differs from a server the person declared.** [SERVERS-13](#SERVERS-13) lets bypassing answer the
question of a declared server without drawing it, and a recorded project answer 2 answers it for every
server a checkout requests. Neither approves a plugin's server. Bypassing, a one-shot run and a run
nobody can be asked in start none and say so, and a recorded project answer is not consulted. Only a
person's yes to that server's question approves it. A declared server's tool list and calls are put as
[SERVERS-8](#SERVERS-8) and [SERVERS-7](#SERVERS-7) say.

Before the question, again just before the server starts, and at each turn that offers its tools and
each call and prompt, the plugin's directory is hashed again and compared with the digest recorded at
install. A directory that differs, cannot be read or has lost its record, and a plugin turned off,
start nothing and stop a running server: nothing is asked and the plugin is named once in the session,
with a note, for a changed directory. A turned-off plugin's answers stay in `mcp-approved`, and turning
it on again asks nothing for a directory that still matches.

A server a session has reached is held to the install of the plugin that its approval was over: the
tree digest and a token the record holds that is new at each install and each update that replaces the
plugin ([PLUGIN-7](plugins.md#PLUGIN-7)). The binding, the enabled state and the tree digest are all
checked against one read of the plugin's record, and the record is read again after the tree was
hashed: a record that changed meanwhile stops the server, so the tree of a new install is never taken
for the tree of the install the server was reached over. At each turn that offers its tools and each call and prompt, a
record that holds another digest or another token, as after an accepted update or a removal and an
install of the same files, stops the running server as updated: nothing
is asked, each call and prompt is refused, its tools are left out, and the plugin is named once in the
session with a note. The note for a server stopped as updated names the way to be asked in the same
session: `/mcp disable <alias>` and then `/mcp reconnect <alias>` in the terminal client, and the
next turn on the desktop. The terminal client drops the stopped server from the session after the `/plugin`
command that replaced or removed the plugin and says which aliases it dropped, and `/mcp reconnect`
then asks about a server the plugin still carries against the new tree. The desktop drops it at the
start of the next turn or plan run, releases the stopped server before it starts the replacement, and
puts that question to the window there. A turn or run stopped while the question waits leaves the
replacement to be asked about by the next one. A replacement whose handshake fails or runs out of time
is not reached and is asked about and tried again at the next turn or plan run, since the earlier
server is already gone: a yes given to a plugin's server that then did not complete its handshake is
not kept in `mcp-approved`, so the retry puts the question again: a yes is written to `mcp-approved`
only for a server that started, and it is added to the file as it is then, so a start that did not
reach a server leaves the file as it found it and a yes another session saved stays. A yes is also
written only while the plugin's record still holds the binding the yes was given for: a handshake that
completes after the plugin was removed, or removed and installed again, writes nothing, so the removal
keeps what it withdrew. The check of the record, the read of `mcp-approved` and the write of the yes are
one step under a lock in the state directory that a removal and an update hold from the withdrawal of
the plugin's approvals to the change of its record, so a removal that overlaps the write is ordered
wholly before it (the write is refused) or wholly after it (the withdrawal takes the line). The desktop stops asking about a replacement when it was reached, when the
person answered no to it, or when no installed plugin carries the alias any more. A no the person gave
stays given when a later question of the same turn or run is stopped, including a stop that arrives as
the no is received, and an alias not yet answered stays pending. A yes that arrives with the turn
already stopped approves nothing. A question closed because no connection that can answer it is
left is answered no to the agent for that turn and is not the person's no: the alias stays pending
and is asked about again. The alias of a plugin that
is turned off stays pending and dormant, neither asked about nor reached, until the plugin is turned on again
or removed, and its note is a note of its own: `/mcp reconnect` cannot start a server of a plugin that is
turned off, so the note says to turn the plugin on first and to reconnect only if it still carries the
server, and the note that points to `/mcp reconnect` is for the aliases of enabled plugins alone. This
includes an alias the plugin's update replaced while it was turned off: it is queued at
the next turn as the aliases of a plugin that is turned on are, and is asked about once, when the
plugin is turned on again. A plugin turned off and
on again keeps its record, digest and token, so nothing is dropped and nothing is asked. The alias a plugin's
file chose is drawn in
every note and listing about it as a name a checkout wrote is, with a control character written out.
Removing a plugin takes its `plugin` lines
out of `mcp-approved` before the directory is deleted, and a remove that cannot rewrite the file stops
with the plugin still installed. The file is rewritten through a temporary file made exclusively
under a name that cannot be guessed, and it keeps the permissions it had
([STATE-1](state-directory.md#STATE-1)).

**What the listing shows.** `bravebot mcp list`, `get` and `doctor` and `/mcp list` read a plugin's
servers with the reader a session uses and take the decision a session takes about each, so a row
answers for a session at a terminal ([SERVERS-14](#SERVERS-14), [SERVERS-19](#SERVERS-19)). A row says
approved only for a yes recorded as a `plugin` line against that server's digest, and never for a home
approval of the same declaration or a recorded project answer. A plugin turned off is named on one line
and its servers are not read. Where the plugin's directory differs from the install record, its rows
say so and neither `list` nor `doctor` fails for it. Otherwise an entry that cannot be used, a joined
alias that is too long or a declaration that cannot be used, is listed with its problem and makes
`list` and `doctor` fail, as a declaration of the person's own that cannot be used does. A
declaration in `mcp.json` under the same joined alias is the only live row, and a line says the
plugin's server is not used. Reading them starts no server, asks no question and writes no file.
`bravebot mcp approve <alias>` reads `mcp.json` only, so it approves nothing for a plugin's alias and
answers that no server is declared under it. A plugin's server is approved only by a yes at its
first-use question, and `get` says so under an unapproved server. `/mcp reconnect` and `/mcp disable`
accept a plugin's alias ([SERVERS-19](#SERVERS-19)), and a start puts the first-use question to the person as
a session's start does.

**Not built.** A server of a plugin is not moved ([SERVERS-11](#SERVERS-11)): a redirected handshake of
one is left unstarted and a call's redirect to another address is refused, because a move would write
the plugin's alias into `mcp.json`, where the person's declaration would then shadow the plugin's.

**Why.** An install is one yes to a list. Starting a program is a decision about that program, so the
question stays, and the digest holds the plugin's directory because a server is usually an argv that
starts a script the plugin carries. The stricter reading of bypassing and of a recorded project is that
a yes kept against a program somebody else wrote must be one the person gave about it. The person's own
declaration wins an alias because a plugin that could take the place of a server the person wrote would
decide what runs under that name.

`verified-by: bravebot_agent::servers::plugin_tests::a_plugins_server_is_not_reachable_before_its_question_and_a_no_records_nothing`
`verified-by: bravebot_agent::servers::plugin_tests::nothing_but_a_yes_to_that_server_approves_it`
`verified-by: bravebot_agent::servers::plugin_tests::an_answer_about_one_install_of_a_plugin_is_not_an_answer_about_another`
`verified-by: bravebot_agent::servers::plugin_tests::a_plugin_whose_files_changed_starts_no_server_before_or_after_its_question`
`verified-by: bravebot_agent::servers::plugin_tests::a_disabled_plugin_starts_no_server_and_its_answers_stay`
`verified-by: bravebot_agent::servers::plugin_tests::a_declaration_in_mcp_json_wins_over_a_plugins_server_of_the_same_alias`
`verified-by: bravebot_agent::servers::plugin_tests::an_enabled_plugin_requests_each_server_it_carries_once`
`verified-by: bravebot_config::mcp::a_plugins_withdrawal_writes_through_no_link_at_the_old_temporary_name`
`verified-by: bravebot_agent::servers::plugin_tests::removing_a_plugin_withdraws_its_servers_answers_and_leaves_the_rest`
`verified-by: bravebot_agent::plugin_servers::a_server_is_reached_as_its_plugin_and_its_alias_joined_by_an_underscore`
`verified-by: bravebot_agent::plugin_servers::the_digest_is_over_the_expanded_declaration_and_follows_the_plugin_and_its_directory`
`verified-by: bravebot_agent::plugin_servers::a_plugin_that_is_turned_off_offers_no_server_and_is_named`
`verified-by: bravebot_agent::plugin_servers::a_joined_alias_that_is_too_long_is_not_used`
`verified-by: bravebot_agent::servers::plugin_tests::a_plugin_authored_alias_with_a_control_character_and_a_newline_is_drawn_escaped_in_each_note`
`verified-by: bravebot_agent::plugin_servers::a_server_may_start_only_while_the_plugin_is_enabled_and_its_tree_is_the_recorded_one`
`verified-by: bravebot_agent::mcp::a_plugins_server_is_stopped_by_a_changed_tree_and_the_plugin_is_named_once`
`verified-by: bravebot_config::mcp::a_plugin_servers_digest_names_the_plugin_its_directory_and_its_tree`
`verified-by: bravebot_config::mcp::a_plugins_approval_is_its_own_line_and_a_home_rewrite_keeps_it`
`verified-by: bravebot_config::mcp::withdrawing_a_plugins_answers_leaves_every_other_line_as_it_was`
`verified-by: bravebot_config::plugin::the_argv_a_digest_is_taken_over_is_the_expanded_one_and_follows_the_install_directory`
`verified-by: bravebot_agent::plugin_servers::a_joined_alias_is_too_long_only_for_a_valid_alias_that_the_join_makes_too_long`
`verified-by: bravebot_agent::plugin_servers::the_turned_off_plugins_are_named_beside_the_requests_of_the_others`
`verified-by: bravebot_agent::servers::plugin_tests::a_listing_calls_a_plugins_server_approved_only_for_a_yes_to_that_server`
`verified-by: bravebot_agent::servers::plugin_tests::a_listing_holds_a_stop_for_a_changed_tree_and_names_a_plugin_turned_off`
`verified-by: bravebot_agent::servers::plugin_tests::a_listing_tells_a_joined_alias_that_is_too_long_from_an_unusable_declaration`
`verified-by: bravebot_agent::servers::plugin_tests::a_session_and_a_listing_agree_on_every_state_of_a_plugins_server`
`verified-by: bravebot_cli::mcp::a_plugin_server_is_approved_only_after_a_yes_to_that_server_is_recorded`
`verified-by: bravebot_cli::mcp::a_plugin_turned_off_is_named_once_and_its_servers_are_not_listed`
`verified-by: bravebot_cli::mcp::a_plugin_whose_files_changed_says_so_under_its_server_and_fails_nothing`
`verified-by: bravebot_cli::mcp::get_for_a_plugin_whose_files_changed_draws_the_server_and_says_its_files_changed`
`verified-by: bravebot_cli::mcp::a_joined_alias_that_is_too_long_is_listed_as_such_and_fails_list_and_get`
`verified-by: bravebot_cli::mcp::a_declaration_under_the_same_joined_alias_is_the_only_live_row`
`verified-by: bravebot_tui::mcp_command::reconnecting_a_plugins_server_without_a_person_or_with_a_recorded_project_starts_it_unasked_never`
`verified-by: bravebot_tui::mcp_command::a_plugin_authored_alias_with_a_control_character_is_written_out_in_the_list`
`verified-by: bravebot_tui::mcp_command::disabling_a_plugins_server_whose_alias_has_a_control_character_writes_the_alias_out`
`verified-by: bravebot_tui::mcp_command::reconnecting_an_alias_with_a_control_character_writes_the_alias_out`
`verified-by: bravebot_agent::servers::plugin_tests::a_session_words_an_unusable_plugin_entry_as_a_listing_does`
`verified-by: bravebot_agent::servers::plugin_tests::a_change_to_one_plugin_stops_the_servers_of_that_plugin_and_no_other`
`verified-by: bravebot_agent::servers::plugin_tests::a_plugin_turned_off_stops_its_own_servers_and_not_those_of_a_plugin_named_with_its_name_first`
`verified-by: bravebot_agent::servers::plugin_tests::a_session_and_a_listing_agree_on_the_states_that_keep_a_plugins_server_from_starting_here`
`verified-by: bravebot_agent::servers::plugin_tests::a_plugins_local_server_is_unconfined_where_this_host_has_no_confinement_and_asked_about_where_it_has`
`verified-by: bravebot_cli::mcp::a_joined_alias_at_the_longest_length_lists_as_usable_and_one_more_lists_as_too_long`
`verified-by: bravebot_cli::mcp::a_plugins_server_no_session_here_starts_says_why_and_fails_nothing`
`verified-by: bravebot_agent::mcp::a_session_does_not_call_a_plugins_server_after_the_plugin_was_updated`
`verified-by: bravebot_agent::mcp::a_session_does_not_call_a_plugins_server_after_its_plugin_is_removed_and_the_same_files_installed`
`verified-by: bravebot_agent::mcp::a_server_reached_before_a_removal_is_dropped_after_the_same_files_are_installed_again`
`verified-by: bravebot_agent::plugin_servers::a_held_server_is_checked_against_the_one_record_its_binding_was_matched_on`
`verified-by: bravebot_agent::plugin_servers::a_record_that_changes_while_a_held_server_is_validated_refuses_it`
`verified-by: bravebot_agent::servers::plugin_tests::a_yes_to_a_server_that_does_not_complete_its_handshake_is_not_kept`
`verified-by: bravebot_agent::servers::plugin_tests::a_failed_start_does_not_remove_a_yes_another_session_saved`
`verified-by: bravebot_agent::servers::plugin_tests::a_failed_start_writes_no_approval_and_says_nothing_of_one`
`verified-by: bravebot_agent::servers::plugin_tests::a_started_server_keeps_a_different_yes_another_session_saved_while_its_question_waited`
`verified-by: bravebot_agent::servers::plugin_tests::a_handshake_that_completes_after_the_plugin_was_removed_writes_no_yes`
`verified-by: bravebot_agent::servers::plugin_tests::an_identical_reinstall_is_asked_about_again_whenever_the_earlier_yes_was_written`
`verified-by: bravebot_agent::servers::plugin_tests::an_approval_over_the_tree_alone_answers_for_a_record_with_no_token_and_not_for_one_with_a_token`
`verified-by: bravebot_agent::servers::plugin_tests::a_removal_that_overlaps_the_write_of_a_yes_leaves_no_line_for_the_removed_install`
`verified-by: bravebot_agent::servers::plugin_tests::an_update_that_overlaps_the_write_of_a_yes_leaves_no_line_for_the_earlier_install`
`verified-by: bravebot_agent::servers::plugin_tests::a_yes_for_a_started_server_is_not_written_and_is_reported_when_the_records_lock_cannot_be_taken`
`verified-by: bravebot_agent::servers::plugin_tests::reaching_a_plugins_server_keeps_a_project_root_that_is_not_text_apart_from_its_lookalike`
`verified-by: bravebot_tui::plugin_watch_tests::update_of_a_turned_off_plugin_says_to_turn_it_on_before_reconnecting`
`verified-by: bravebot_agent::mcp::servers_replaced_while_their_plugin_is_turned_off_are_kept_to_be_reached_again`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_plugin_disabled_then_updated_is_asked_about_once_it_is_turned_on_again`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_plugin_updated_then_disabled_is_asked_about_once_it_is_turned_on_again`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_no_received_as_the_turn_is_stopped_is_kept`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_yes_received_as_the_turn_is_stopped_approves_nothing_and_stays_pending`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_refusal_made_because_no_client_can_answer_leaves_the_replacement_pending`
`verified-by: bravebot_ui_bridge::refusal::a_refused_server_question_is_a_no_to_the_agent`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_replacement_whose_handshake_fails_is_reached_again_by_the_next_turn`
`verified-by: bravebot_tui::plugin_watch_tests::mcp_disable_then_reconnect_after_an_update_asks_again_and_restores_the_alias`
`verified-by: bravebot_tui::plugin_watch_tests::mcp_disable_then_reconnect_of_a_server_the_update_removed_asks_nothing`
`verified-by: bravebot_agent::mcp::a_plugins_server_stopped_as_updated_names_the_plugin_once_in_the_session`
`verified-by: bravebot_agent::mcp::servers_of_a_plugin_that_was_not_replaced_give_nothing_to_say_or_reach_again`
`verified-by: bravebot_agent::mcp::servers_dropped_by_an_update_are_split_by_whether_the_plugin_still_carries_them`
`verified-by: bravebot_agent::mcp::the_notes_after_a_plugin_change_draw_an_alias_a_plugin_chose`
`verified-by: bravebot_agent::mcp::a_session_reached_after_the_plugin_was_updated_asks_again_and_reaches_the_new_declaration`
`verified-by: bravebot_agent::mcp::a_call_and_a_prompt_of_a_plugins_server_are_refused_on_the_session_after_an_update`
`verified-by: bravebot_agent::mcp::an_update_drops_the_plugins_server_from_a_session_and_keeps_the_others`
`verified-by: bravebot_agent::mcp::a_removal_drops_the_plugins_server_from_a_session`
`verified-by: bravebot_agent::mcp::turning_a_plugin_off_and_on_again_keeps_its_server_in_a_session`
`verified-by: bravebot_agent::mcp::a_session_with_no_state_directory_drops_nothing`
`verified-by: bravebot_tui::plugin_watch_tests::update_drops_the_plugins_server_from_the_session_and_says_so`
`verified-by: bravebot_tui::plugin_watch_tests::remove_drops_the_plugins_server_from_the_session_and_says_so`
`verified-by: bravebot_tui::plugin_watch_tests::disable_and_enable_keep_the_plugins_server_in_the_session`
`verified-by: bravebot_tui::plugin_watch_tests::a_command_that_changed_nothing_keeps_the_plugins_server_in_the_session`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::the_next_turn_after_a_replacing_update_asks_about_the_server_again`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::declining_the_replacement_leaves_no_server_and_does_not_fall_back_to_the_earlier_one`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_turn_stopped_at_the_replacement_question_leaves_it_to_be_asked_by_the_next_turn`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_replacement_whose_handshake_fails_is_reached_again_by_the_next_turn`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_pending_replacement_stays_pending_while_its_plugin_is_turned_off`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_pending_replacement_is_forgotten_when_its_plugin_is_removed`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_no_given_before_the_turn_is_stopped_is_kept_and_the_unanswered_replacement_is_asked_again`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::a_no_accepted_just_before_the_turn_is_stopped_is_kept`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::the_next_turn_after_a_removal_drops_the_server_and_asks_nothing`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::the_next_turn_after_a_disable_and_an_enable_keeps_the_server`
`verified-by: bravebot_ui_bridge::plugin_servers_tests::the_page_changes_a_plugin_while_a_turn_holds_the_session_and_the_turn_after_settles_it`
`verified-by: by-construction (a session started with --safe reads no plugin server because the reader in crates/agent/src/plugin_servers.rs returns none while the safe flag is engaged, and a plugin server is moved by nothing because the move paths in crates/agent/src/servers.rs and crates/agent/src/mcp.rs decline a plugin's server)`
`verified-by: bravebot_agent::servers::a_plugins_server_that_sets_trusted_is_listed_as_unusable_and_not_started`
`verified-by: bravebot_config::plugin::a_plugin_entry_that_declares_result_shapes_is_refused`

<a id="SERVERS-28"></a>
### SERVERS-28: a server may ask the person for input while a call waits, and the answer goes to that server alone

A stdio server a person approved ([SERVERS-4](#SERVERS-4), [SERVERS-9](#SERVERS-9)) is told at the
handshake that it may ask for input, in a run that can put a question to a person. While a call to it
waits, the server may send an `elicitation/create` request ([MCP-4](mcp.md#MCP-4)). A request that is a
flat form, with at most 16 fields, each a string, a number, an integer, a boolean or a string with a
list of at most 16 options, is put to the person. Anything else is answered `cancel` with nobody
asked, and the reason is that it is not a form. The driver reads only the structure of a request: the
type name of each field, whether `required` names it, and counts. It reads none of the server's words.

**What the person sees.** The form goes through the same asker as `ask_user`, as one question for each
field and a last question that says whether to send the answers to the server or decline. The last
question is how declining is told from dismissing the form. The server's message, titles,
descriptions, defaults and the labels of its options are the server's words. They are drawn on the
person's screen only, behind the margin ([PROMPT-3](prompting.md#PROMPT-3)), with the alias the
person gave the server beside them, and they never reach the planner. A required field is marked from
the `required` list. A default fills a text or number field before the person types, and a
description is shown with its field. The full-screen client draws a default whole, behind the margin,
until the person types, and again where the person goes back to a default they accepted untouched.
A field is drawn in at most eight rows, the last ones, where the caret is, so a long text leaves the
field's keys on screen. A form with no field has no question to carry the message, so the message is
drawn behind the margin above the question that sends.

**What the answers become.** Each answer is typed by the kind of its field: a number is a JSON number,
a boolean is a boolean, and a choice is the option's own value and not its label. A text is sent as it
was typed, spaces included, and only a text with nothing in it is left empty. A number typed as only
spaces is left empty too, since a number is trimmed. The form says which of its questions are numbers
from the type of each field, and an interface reads that and no word of the server's. The answer is
written on the pipe of the server that asked, with the id of that request, and on no other pipe. It is
never remembered, so the same form put again is asked again. It is not in the transcript, the
session's record, the trail or any message to the planner, and no rule or earlier answer answers it.
The trail records the alias, the number of fields and a fixed reason only ([TRACE-1](trace.md#TRACE-1)).

**The three replies.** Escape, Ctrl-C and the end of the input at the form send `cancel`, and nothing
half-filled is sent. The row that declines on the last question sends `decline`. The row that sends
the answers sends `accept` with them.

**When nobody is asked.** The server is sent `cancel`, the answer says nobody was asked and does not
say a person said no, and the person is told in a notice that names the alias and the reason. The
reasons are:

| Where | Why |
|---|---|
| bypassing | No mode answers a request for information ([MODE-7](permission-modes.md#MODE-7)), so the server is not asked on the person's behalf. |
| a delegate | Its task came from the planner and not from the person ([DELEGATE-12](delegation.md#DELEGATE-12)). |
| a plan run | A manifest run has no moment to put a question at ([MANIFEST-15](manifest.md#MANIFEST-15)). |
| a run with no terminal | A one-shot run, a session in lines or in JSON, and a run with nobody at the keyboard. Only the full-screen terminal client and the plain line client, which need a terminal on both standard input and standard output, put the form. The plain line client draws it on standard error, so it needs a terminal there too. |
| the desktop window and an editor over ACP | No card draws the form, so a server started there is not told it may ask ([`Asker::can_put_a_form`](prompting.md) is false) and gets no notice. A request it sends anyway is answered `cancel` unasked by the transport. See the known costs. |
| a grant withdrawn during the call | The run no longer holds a grant naming the server ([SERVERS-9](#SERVERS-9)), so nothing is put on its behalf. |
| a request that is not a form | See above. |
| a call that has spent its form time | The call's allowance for forms is one form's, and the forms it already put took all of it, so a later request has no time left to be open for. |

**The bound.** A form is open for 5 minutes, measured on the clock from when it is put. A key or
anything the server sends does not restart it, and keys still queued when the 5 minutes pass are not
read: the full-screen client closes the form first. When it passes, the form is closed, the server is sent
`cancel` and is not stopped, the call goes on, and the person is told in a notice. An answer that
arrives later is not delivered. The time a person spends on a form is not charged to the call's
bound ([SERVERS-15](#SERVERS-15)), as the time spent on a list is not charged to the check
([SERVERS-8](#SERVERS-8)). Only the time a form was open is credited to the call. **A call may wait
for forms for one form's time in all.** The 5 minutes are the call's allowance and not each
form's: the first request may have all of them, and a later request only what the forms the call
already put left, which is the deadline the person is shown for it, so one call never waits five
minutes per form. A call that has spent the 5 minutes is offered no later form, and that request is
answered `cancel` unasked, for the reason in the table above. This allowance is not the call's
deadline: a call whose form time has run out runs on to the deadline of [SERVERS-15](#SERVERS-15),
which is why the first form is given the whole of it. A `ping`, a method
this client does not have, a request answered `cancel` unasked and the writing of those replies are
not, and the call's deadline is checked before each line the server wrote is taken, so a server that
keeps lines queued cannot hold the call past it. Every line written to a server's input, a reply and
a request alike, is handed to a thread that writes it and is never written by the thread that waits,
so a server that stops reading its input cannot hold a call or a look past its bound. At most 1 MiB,
newlines included, waits unwritten, and a line that would take it past that is refused as not sent,
while one that lands exactly on it is handed over.

**Why.** A server sometimes needs a fact only the person has, such as a choice among accounts or a
confirmation code, and without a way to ask it fails the call or guesses. Asking the person directly
gives the server that fact without the planner relaying it. The planner is not a safe relay: it
would hold the server's words, and anything it wrote back would be written from content nobody
vetted. The form is therefore drawn from structure and the server's words go to the screen alone,
which is the rule for a tool list ([SERVERS-8](#SERVERS-8)). The answer is never kept because it may
be a secret the person typed for one server, and writing it only to the pipe that asked keeps a second
server from reading it. No mode answers a form because an answer written for a person is a statement
of fact the person did not make. The bound and the notices make a form nobody answers end in a
visible way and not as a call that never returns. This precedent is [SERVERS-21](#SERVERS-21), which
also puts a question no mode answers and is refused where nobody can ask.

**Known costs.**

- **A remote server and a server in an OpenShell sandbox never ask.** Neither is told it may. A
  remote server's reply is read whole, so a request inside it could not be answered
  ([MCP-4](mcp.md#MCP-4), [MCP-12](mcp.md#MCP-12)), and a sandboxed server's tools are offered to
  manifest runs only ([SERVERS-24](#SERVERS-24)), which put no form. A server that needs input over
  either transport fails the call or does without it.
- **The desktop window and the editor cannot ask yet.** No card in `ui/` draws a form, so a server
  there is not told it may ask, and a request it sends anyway is answered `cancel` unasked with no
  notice, as [SERVERS-21](#SERVERS-21) is refused there with no card. A person who wants the call to
  work uses the terminal. The follow-up is a card that draws the form.
- **The line client puts a form only where it can stop waiting for a line.** It waits on standard
  input with a limit, so that the five minutes are kept, and only on Unix does it have that wait. On
  another platform a form is answered `cancel` unasked with the reason of a run with no terminal, and
  the full-screen client is the one that puts it. The wait also takes a line the client has already
  read ahead as present, so several answers pasted together are not closed on the clock.
- **One form is put at a time, with at most 16 fields.** A request with more fields, or a field with
  more than 16 options, is not a form and is answered `cancel`.
- **Fields are asked in the alphabetical order of their property names.** A request carries its
  properties as an object, and the object does not keep the order the server wrote them in, so the
  order a server meant is lost.

`verified-by: bravebot_agent::mcp::a_delegate_a_bypassing_turn_and_a_plan_run_are_answered_cancel_without_a_form`
`verified-by: bravebot_agent::mcp::a_second_form_is_offered_only_what_is_left_of_the_calls_one_form_allowance`
`verified-by: bravebot_agent::mcp::a_confirmer_that_cannot_put_the_form_is_answered_cancel_without_one`
`verified-by: bravebot_agent::mcp::a_timed_confirmer_says_what_the_one_behind_it_says_about_a_servers_form`
`verified-by: bravebot_agent::mcp::an_answer_a_field_does_not_take_cancels_the_form_and_a_fitting_one_is_sent`
`verified-by: bravebot_agent::mcp::a_grant_withdrawn_is_answered_cancel_and_the_form_is_not_put`
`verified-by: bravebot_agent::mcp::a_turn_that_can_ask_puts_the_form_and_sends_what_the_person_chose`
`verified-by: bravebot_agent::mcp::a_server_is_told_it_may_ask_only_where_a_person_approved_it_and_the_mode_is_not_bypass`
`verified-by: bravebot_agent::mcp::an_answer_is_written_to_the_server_that_asked_and_to_no_other`
`verified-by: bravebot_agent::shared::a_lent_confirmer_says_whether_it_can_put_a_servers_form`
`verified-by: bravebot_mcp::stdio::an_answer_after_the_limit_is_not_delivered_and_the_server_is_told_cancel_and_not_stopped`
`verified-by: bravebot_mcp::stdio::the_time_a_person_takes_over_a_question_is_not_charged_to_the_calls_bound`
`verified-by: bravebot_core::policy::a_servers_request_for_input_is_recorded_as_its_field_count_and_a_fixed_reason`
`verified-by: bravebot_tui::ask::a_servers_form_is_cancelled_by_escape_and_by_ctrl_c_whatever_was_typed`
`verified-by: bravebot_tui::ask::the_keys_of_a_servers_form_say_that_escape_cancels_the_form`
`verified-by: bravebot_tui::ask::a_servers_form_is_closed_on_the_clock_and_a_key_does_not_restart_it`
`verified-by: bravebot_tui::ask::a_servers_form_closes_at_its_deadline_though_keys_are_still_queued`
`verified-by: bravebot_tui::ask::a_servers_words_are_drawn_behind_the_margin_on_every_row_they_reach`
`verified-by: bravebot_tui::ask::a_servers_form_marks_what_is_required_prefills_defaults_and_shows_descriptions`
`verified-by: bravebot_cli::plain::the_end_of_the_input_at_a_servers_form_cancels_it`
`verified-by: bravebot_cli::plain::the_end_of_the_input_at_a_servers_form_cancels_it_when_the_read_is_bounded`
`verified-by: bravebot_cli::plain::a_servers_form_sends_a_fields_text_as_it_was_entered`
`verified-by: bravebot_cli::plain::a_number_typed_as_only_spaces_is_left_empty_and_not_sent`
`verified-by: bravebot_tui::ask::a_number_typed_as_only_spaces_is_not_an_answer`
`verified-by: bravebot_core::ask::only_a_number_is_left_empty_by_spaces`
`verified-by: bravebot_agent::mcp::a_form_marks_the_questions_whose_fields_are_numbers`
`verified-by: bravebot_mcp::stdio::a_line_is_refused_only_where_it_would_take_the_waiting_bytes_past_the_cap`
`verified-by: bravebot_cli::plain::a_servers_form_is_put_again_each_time_and_its_answer_is_kept_nowhere`
`verified-by: bravebot_cli::plain::a_form_is_put_only_where_both_streams_are_a_terminal_and_input_can_be_waited_on`
`verified-by: bravebot_tui::confirm::a_servers_form_is_put_only_where_both_streams_are_a_terminal`
`verified-by: bravebot_tui::confirm::the_terminal_confirmer_puts_a_servers_form_where_both_of_its_streams_are_a_terminal`
`verified-by: bravebot_tui::remote_confirm::the_full_screen_confirmer_puts_a_servers_form_where_both_of_its_streams_are_a_terminal`
`verified-by: bravebot_cli::plain::a_form_whose_answers_arrived_together_is_answered_whole_from_the_buffer`
`verified-by: bravebot_cli::plain::part_of_a_line_in_the_buffer_does_not_stand_for_the_line`
`verified-by: bravebot_mcp::stdio::a_queued_reply_is_not_taken_once_the_requests_deadline_has_passed`
`verified-by: bravebot_mcp::stdio::a_server_that_never_reads_its_input_does_not_hold_a_request_past_its_bound`
`verified-by: bravebot_agent::mcp::a_plan_steps_call_to_an_asking_server_is_answered_cancel_without_a_form`
`verified-by: bravebot_cli::plain::a_servers_form_closes_when_its_time_passes_and_answers_every_question_timed_out`
`verified-by: bravebot_tui::app::tests::input_turn::a_servers_form_is_answered_without_touching_the_sessions_memory_or_transcript`
`verified-by: bravebot_ui_bridge::answering_tests::a_servers_form_that_reaches_the_bridge_is_answered_nothing_and_shown_to_nobody`
`verified-by: bravebot_agent::mcp::what_a_server_asked_and_was_not_answered_is_told_in_the_catalogs_words_with_its_reason`
`verified-by: bravebot_agent::mcp::a_form_with_no_field_carries_the_servers_message_to_be_drawn_above_the_send_question`
`verified-by: bravebot_tui::ask::a_form_with_no_field_draws_the_servers_message_behind_the_margin`
`verified-by: bravebot_tui::ask::an_untouched_default_is_drawn_behind_the_margin_on_every_row_and_a_typed_line_is_not`
`verified-by: bravebot_tui::ask::a_default_longer_than_the_typing_cap_is_sent_whole_when_it_is_not_touched`
`verified-by: bravebot_tui::ask::typing_onto_a_servers_default_is_held_to_the_cap_or_the_defaults_length`
`verified-by: bravebot_tui::ask::a_default_accepted_untouched_keeps_its_margin_when_the_person_goes_back_to_it`
`verified-by: bravebot_tui::ask::a_long_field_is_drawn_in_a_few_rows_that_keep_its_caret_and_keys_on_screen`
`verified-by: bravebot_cli::plain::a_form_with_no_field_shows_the_servers_message_behind_the_margin_before_the_send_question`
`verified-by: bravebot_agent::mcp::a_request_that_is_not_a_form_is_told_to_the_person_with_its_reason`
`verified-by: bravebot_mcp::stdio::a_request_that_is_not_a_form_tells_the_handler_why_nobody_was_asked`
`verified-by: bravebot_cli::plain::a_servers_words_are_behind_the_margin_in_lines_and_sending_is_told_from_declining`
`verified-by: bravebot_agent::mcp::only_a_form_that_was_put_is_credited_to_the_call_as_open_time`
`verified-by: bravebot_mcp::stdio::the_time_a_handler_takes_without_a_form_open_is_charged_to_the_calls_bound`
`verified-by: bravebot_agent::servers::a_person_at_the_terminal_offers_a_form_only_where_somebody_is_present`
`verified-by: bravebot_cli::plain::the_server_asker_in_lines_offers_a_form_only_where_its_confirmer_would_put_one`
`verified-by: bravebot_cli::plain::text_without_its_newline_does_not_hold_a_form_past_its_time`
`verified-by: bravebot_cli::plain::no_time_left_does_not_look_at_the_descriptor_but_a_buffered_whole_line_is_still_taken`
`verified-by: bravebot_tui::input::an_interrupted_wait_for_input_is_repeated_and_a_failed_one_is_not_input`
`verified-by: bravebot_tui::ask::a_servers_form_whose_drawing_crosses_its_deadline_closes_before_a_queued_key_is_taken`
`verified-by: bravebot_tui::ask::a_field_left_empty_reopens_empty_and_not_with_the_servers_default`
`verified-by: bravebot_tui::ask::the_option_labels_of_a_servers_list_are_drawn_behind_the_margin`
`verified-by: bravebot_tui::ask::delete_and_backspace_skip_a_servers_list_only_where_it_is_not_required`
`verified-by: bravebot_tui::ask::space_and_o_do_not_open_a_free_text_row_on_a_servers_list`
`verified-by: bravebot_tui::ask::down_stops_on_the_last_option_of_a_servers_list`
`verified-by: bravebot_ui_bridge::answering_tests::the_desktop_and_the_editor_answer_a_servers_form_cancel_unasked`

<a id="SERVERS-29"></a>
### SERVERS-29: a declaration may list the senders a local server may leave events from, and what it leaves is held, counted and read only when a person asks

`bravebot mcp add` takes `--event-sender <name>` for a stdio server, once for each sender, written
spaced or as `--event-sender=<name>`, and the declaration then holds `"event_senders": ["alice"]`. A
name is 1 to 128 bytes with no control character and no character that draws as nothing or reorders
text (a zero-width or bidirectional character, a variation selector, a tag, the blank braille
pattern), so two names that differ only by one look different on the approval page, at most 32 are
listed, and one given twice is
kept once. A remote declaration that lists senders is a problem of that entry, and so is a
declaration for a server in an OpenShell sandbox: no event reaches a session from either. A
declaration that lists none leaves no event, and nothing it writes is held or counted.

The list is in the declaration and nowhere else, so a settings layer, a checkout and the managed
layer cannot widen it ([SERVERS-1](#SERVERS-1)). The list is a field of the declaration and not of
the trust map, because the map holds the paths a person vouched for ([trust-map.md](trust-map.md))
and the declaration's digest binds an approval to the list ([SERVERS-5](#SERVERS-5)). A person
changes it only by editing `mcp.json` or by adding the server again.

The list is part of the declaration's digest only where it is not empty, as a set, so a declaration
without it digests as it did before and the approval given it stands. Adding or changing it asks
[SERVERS-4](#SERVERS-4)'s question again and names `event_senders` among the fields that changed.
That question and `get` say, under the declaration, `may leave events waiting for a session, from
these senders only: alice, bob`, and `list` and `doctor` say it under the row of that server and of
no other ([SERVERS-14](#SERVERS-14)). The review page of the desktop window names each sender in a
row of its own, beside the fingerprint it approves, since that fingerprint covers the list
([SERVERS-3](#SERVERS-3)).

**What an event is and where it is held.** The wire form, the bounds, the label and the counting are
[MCP-17](mcp.md#MCP-17)'s. The session holds at most 8 events for each server, applying the same
bound as the transport, each text in a quarantined slot of its own named `event:N` and the sender
beside it. The label is the one a tool's result has ([MCP-1](mcp.md#MCP-1)). It names the server's
alias and not the sender: the sender is content, carried beside the slot, and is in no label and no
sentence the driver writes. Nothing is written to the session's record or to the state directory, and
what is held is lost when the process ends. A delegate and a plan run read no event. A person's
request is read in any other turn, an incognito session and a resumed one included, and a rule's
reading needs a turn that is not bypassing, not incognito and where a question can be put, as
[PROC-17](processors.md#PROC-17) says. Where a read is not made the event stays held. No event is
processed unasked.

**What the person is told.** A look at the servers' pipes says one of two fixed sentences for what it
took in: `<alias> left an event waiting` or `<alias> left <n> events waiting`, and `<alias> sent an
event that was dropped: its sender is not on the list, or it was too large or arrived with the queue
full`, with a number where there is more than one. Each is built from the alias the person gave the
server and a count. The sentence is the same for two events with different senders, words and
lengths. No event starts a turn, adds text to a conversation or is sent to the planner. The terminal
client says the same on its hint line while an event waits ([LOOP-13](loop.md#LOOP-13),
[WATCH-11](watching.md#WATCH-11)) and looks at the servers' pipes at most once a second while the
box is at rest, so an event that arrives between turns is on the line within about a second, with
nothing typed. The look takes events in and starts nothing. One look between requests takes at most
64 lines the server wrote and leaves the rest for the next, so a server that keeps writing cannot
keep the box from its input. The read made before a call that holds an elicitation handler is not
such a look: it takes every line already queued, so a request among them is answered `cancel` as one
with no request outstanding ([MCP-4](mcp.md#MCP-4)), and it ends the call as a timeout where the
call's bound passes first. `/event` lists what waits as an alias and
a count, on the terminal client and in the plain interface, where it is the one line that interface
takes that is not a prompt ([CLI-14](cli.md#CLI-14)).

**Who reads an event.** A person types `/event <server> <question>` with the question one of
`actionable`, `urgency` and `kind`, or a rule the person wrote reads the oldest event of a server
for each question it names: `Event(weather:actionable)` ([PERM-1](permissions.md#PERM-1)). The oldest
event of that server is read in the next turn by a processor with that fixed question and no
capability, and the planner is told one sentence whatever the answer was
([PROC-17](processors.md#PROC-17)). Where a model other than the one `processorModel` names
answered, the person is told so, naming the model as the setting wrote it
([PROC-13](processors.md#PROC-13)). A rule's reading happens only where a person could be asked: not
in bypass, not in an incognito session, not in a delegate, not in a plan run and not where no
question can be put. Where it cannot, the event stays held and is read by no one.

**A reply** to whoever sent an event is an ordinary call to a tool of the same server, put to the
person as any call is ([SERVERS-7](#SERVERS-7)). Its routing field is the alias and the tool, and no
destination is a routing field. An `Event` rule answers no call and an `Mcp` rule answers no read.

**The trail** records, for each look, the alias, the label and the length in bytes of what was held,
the number dropped, and, for a read, who asked and the question, and no word of an event or sender
([TRACE-1](trace.md#TRACE-1)).

**Why.** A server writes when it likes, and what it passes on is another party's text, written to be
read as an instruction if it is read at all. Listing the senders in the declaration the person
approved means a server has no way to widen who may reach it, and counting what is refused tells the
person that something was dropped without saying what. The words go to a processor with one of three
fixed questions and come back as one number, so the planner and the screen get an alias and a count.
No event wakes a session because a wake would start a turn from content the person has not seen.
The person decides when an event is read, with a command or a rule they wrote.

**Known costs.**

- **A remote server and a server in an OpenShell sandbox never leave events.** A remote server’s
  requests are one POST each with no stream between them ([MCP-12](mcp.md#MCP-12)), and a sandboxed
  server is offered to plan runs only ([SERVERS-24](#SERVERS-24)). Neither is listened to, and a
  declaration that lists senders for either is refused.
- **The desktop window and the editor hold events and give no way to read one.** Neither shows a hint
  line or takes `/event`: the editor's command list is closed ([ACP-13](acp.md#ACP-13)) and the
  window does not read a slash word from a prompt. A rule's reading needs a front end that can put a
  question, which neither can ([SERVERS-28](#SERVERS-28)), so an event there stays held. The terminal
  client and the plain interface are where a person reads one.
- **The plain interface has no hint line.** An event is said where a call to that server or a turn
  looks, and by `/event`. It is not said between prompts without one of those.
- **An event is seen only when the pipe is read.** That is while a call to the server waits, at the
  start of a turn, and each second the terminal client's box is at rest. A server that writes a burst
  of more than 16 lines faster than they are read waits on its own pipe.
- **A sender's name is the server's claim.** A server may name any sender in the list. The list says
  which names this person trusts the server to use, and the server is still the one that writes them.
- **What an event says is lost with the process.** Nothing is kept, so a person who is away when the
  session ends loses the events held for it.

`verified-by: bravebot_config::mcp::an_event_sender_list_holds_plain_names_and_belongs_to_a_local_server`
`verified-by: bravebot_config::mcp::the_other_builders_keep_the_event_sender_list`
`verified-by: bravebot_config::mcp::an_event_sender_list_is_part_of_the_digest_and_an_empty_one_is_not_one`
`verified-by: bravebot_config::mcp::an_event_sender_list_names_the_field_that_changed_and_survives_the_file`
`verified-by: bravebot_cli::mcp::the_event_sender_flag_lists_each_sender_once_and_takes_one_word`
`verified-by: bravebot_cli::mcp::add_writes_the_event_senders_and_the_question_get_and_list_say_them`
`verified-by: bravebot_agent::servers::the_senders_a_declaration_lists_reach_its_plan_and_a_sandboxed_server_may_list_none`
`verified-by: bravebot_agent::mcp::an_event_is_held_as_the_capabilitys_label_and_told_in_one_sentence_whatever_it_says`
`verified-by: bravebot_agent::mcp::no_byte_of_an_event_reaches_a_sentence_the_trail_the_log_or_a_file`
`verified-by: bravebot_agent::mcp::a_run_that_may_not_call_the_server_takes_no_event_and_leaves_it_waiting`
`verified-by: bravebot_agent::mcp::an_event_a_server_wrote_during_a_call_is_held_as_a_count_and_starts_nothing`
`verified-by: bravebot_agent::mcp::a_person_asking_has_one_event_read_for_a_fixed_question_and_the_planner_is_told_one_sentence`
`verified-by: bravebot_agent::mcp::a_rule_has_an_event_read_only_where_it_names_the_server_and_the_question_and_somebody_can_be_asked`
`verified-by: bravebot_agent::mcp::an_event_read_answered_by_another_model_than_the_configured_one_says_so`
`verified-by: bravebot_agent::mcp::two_questions_read_in_one_batch_by_another_model_are_said_once`
`verified-by: bravebot_agent::mcp::a_delegate_reads_no_event_whatever_it_is_given`
`verified-by: bravebot_agent::mcp::a_reply_to_an_event_is_an_ordinary_call_put_to_the_person`
`verified-by: bravebot_core::policy::a_servers_event_is_recorded_as_its_alias_its_label_its_length_and_the_counts`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_an_event_is_waiting_as_an_alias_and_a_count`
`verified-by: bravebot_tui::render::tests::the_events_part_is_the_catalogs_words_around_an_alias_and_a_count_and_nothing_else`
`verified-by: bravebot_tui::render::tests::the_idle_look_for_events_is_spaced_and_reports_only_a_change_of_the_hint`
`verified-by: bravebot_mcp::stdio::a_look_between_requests_takes_a_bounded_number_of_lines_and_leaves_the_rest`
`verified-by: bravebot_mcp::stdio::the_read_before_a_call_takes_every_queued_line_and_stops_at_its_time`
`verified-by: bravebot_tui::app::tests::commands_words::the_event_command_sets_the_next_turns_read_once_and_is_only_the_whole_word`
`verified-by: bravebot_tui::app::tests::commands_words::the_event_command_refuses_words_that_are_not_a_server_and_a_fixed_question`
`verified-by: bravebot_tui::app::tests::commands_words::the_bare_event_command_says_that_nothing_waits_where_nothing_does`
`verified-by: bravebot_cli::plain::an_event_line_sets_the_next_turns_read_and_is_not_a_prompt`
`verified-by: bravebot_cli::plain::a_bare_event_line_lists_what_waits_and_sends_nothing`
`verified-by: bravebot_agent::server_events::an_event_put_back_into_a_full_queue_is_dropped_and_counted`
`verified-by: bravebot_agent::mcp::an_event_written_while_the_changed_list_is_read_is_counted_by_that_look`
`verified-by: bravebot_tui::app::tests::commands_words::the_loop_at_rest_looks_for_events_and_asks_for_a_redraw`
`verified-by: bravebot_cli::plain_retention_tests::the_read_a_person_asked_for_is_carried_by_the_next_prompts_task_and_by_no_later_one`
`verified-by: bravebot_agent::mcp::the_cost_of_a_processor_request_that_completed_is_charged_though_a_later_one_failed`
`verified-by: bravebot_ui_bridge::acp::the_editor_and_the_desktop_have_no_event_command`
`verified-by: bravebot_ui_bridge::connectors::editing_a_connector_that_lists_event_senders_keeps_them_and_approves_them`

<a id="SERVERS-30"></a>
### SERVERS-30: a remote server that asks for OAuth is signed in to by a command the person runs, and its tokens are kept as a held credential

**Built, except for a sign-in against a real server.** The command, the declaration, the stored
sign-in and the token a request carries are built and pinned by the tests below, against servers a
test runs. No account has signed in to Google's remote Gmail server with it, so what that server
does with a client of a person's own, and the consent screen it shows, are not checked here
([the Gmail page](../website/docs/customize/mcp/gmail.md)).

A declaration of an HTTP server says it signs in with OAuth by naming the scopes it asks for
(`--oauth-scope`, `oauth_scopes` in `mcp.json`), in place of `--bearer-env`, and one that names both is
refused, since the access token is sent as `Authorization`. The scopes are in the digest an approval
binds to, only where there are some, so a declaration with none digests as it did before. The sign-in
is `bravebot mcp auth <alias>`, typed by the person at a terminal where both ends are a terminal. A
session, the planner and a plugin never start it. A server that answers `401` is sent the request
once more with a renewed token, and a second `401`, a sign-in that is not stored and a sign-in the
token endpoint ended are each reported in one sentence that names the command (`bravebot mcp auth
<alias>`), at start-up and in the middle of a call alike, with nothing the server said in it, and
nothing else is done. A sign-in that stops with nothing stored, for want of a code from the browser,
of a refresh token in the reply or of a clock after 1970, is reported in a sentence that names the
same command.

The command asks the declared server for its protected-resource metadata, at the declared server's own
host and with no credential, and shows the person the authorization servers it names, at most four and
each drawn with its hidden characters written out. That metadata is bytes the server wrote, so the
command chooses nothing from it: it goes on only on a `y` to one host the person was shown, or the
number of one of several, and any other answer, and the end of the input, stops the command with
nothing sent to that host. It then asks that host for its authorization-server metadata, which has to
name that same issuer, shows the person the authorization and token endpoints it names, and goes on
only on a `y`. Every one of these requests goes through the egress gate, follows no redirect, and is
answered with a closed failure and never the text of a reply. An endpoint is taken only where it is
`https`, or `http` to this machine, printable and with no credential in it. The flow is the
authorization code with PKCE on a redirect to the loopback address, written once in `bravebot-skus` for
the ChatGPT, xAI and Google sign-ins and used here with the endpoints the person agreed to. The client
is the person's own, as for the Google sign-in: an id they registered with that authorization server and
its secret where it has one, typed at the command and never read from a setting, a variable or a
reply. The scopes asked for are the ones the declaration names, and the command asks for no others.

The access token and the refresh token are kept in `~/.bravebot/mcp-oauth/<alias>.<digest>.json`,
readable by its owner alone, one file for each alias and the digest of the declaration the sign-in was
made for, with the token endpoint the person was shown and the client. They are in the secret type, so
a print of one is a redaction, and the directory and its claim are among the locations a program a
turn runs is refused ([SANDBOX-12](sandboxing.md#SANDBOX-12)). A changed declaration has a different
digest and so no token until the person signs in again, and `bravebot mcp remove <alias>` removes the
stored sign-ins of that alias under every digest, and none of another alias, before it removes the
declaration; it ends nothing at the server. The access token is sent as `Authorization` to
the declared socket only, as a socket header, so a redirect hop to another socket drops it as it drops
the headers of [SERVERS-18](#SERVERS-18), and it is renewed before a call when it is within a minute
of its end, by a request to the token endpoint stored with the sign-in and to no other host. A file
that names an endpoint that is not one a token may be sent to is not read. No token reaches the
planner, a prompt, the trail or a result. A result from the server is private and untrusted as any
other ([MCP-1](mcp.md#MCP-1)).

**Where the token lives.** [credential-brokering.md](../design/credential-brokering.md) keeps a
refresh token in the broker and refuses to hold one when the broker is not running. The broker is
not built ([#852](https://github.com/brave/bravebot/issues/852)). This clause keeps the tokens in
the directory above, at the Held tier [CRED-2](credential-protection.md#CRED-2) gives a credential with
custody and no recorded walk, as the ChatGPT, xAI and Google sign-ins are kept
([credential-protection.md](credential-protection.md)). When the broker exists the tokens move
into it, the directory is removed, and a call is a `perform` request that returns no token. Until then
the choice is between this directory and having no sign-in for a remote server, and
[#3457](https://github.com/brave/bravebot/issues/3457) asks for the sign-in.

**Why.** A fixed header expires, so a remote server that issues short-lived tokens cannot be used
with one. The person runs the sign-in because a sign-in is an approval of an account, which no
model proposal can stand in for, and the hosts are shown because the server wrote them.

**Known costs.** The person has to register an OAuth client with the authorization server first:
there is no dynamic registration, so a server whose authorization server gives a client to nobody but
its own programs cannot be signed in to. The metadata of the declared server is fetched before the
person has agreed to anything, from the host they declared and approved. Two sign-ins for one
declaration, from two terminals, share a file and a claim, and the later one replaces the earlier.

`verified-by: bravebot_config::mcp::oauth_scopes_are_checked_digested_only_where_present_and_roundtripped`
`verified-by: bravebot_skus::mcp_oauth::tests::a_sign_in_exchanges_the_code_at_the_endpoint_shown_and_stores_the_account_with_it`
`verified-by: bravebot_skus::mcp_oauth::tests::an_endpoint_that_is_not_https_or_loopback_ends_the_sign_in_before_anything_is_opened`
`verified-by: bravebot_skus::mcp_oauth::tests::a_renewal_goes_to_the_endpoint_stored_with_the_sign_in_and_nowhere_else`
`verified-by: bravebot_skus::mcp_oauth::tests::a_refresh_token_the_server_refuses_as_invalid_ends_the_sign_in_and_other_refusals_do_not`
`verified-by: bravebot_skus::mcp_oauth::tests::a_file_that_names_an_endpoint_a_token_may_not_go_to_is_not_read`
`verified-by: bravebot_skus::mcp_oauth::tests::a_sign_in_is_kept_under_the_alias_and_the_digest_and_nothing_else_names_a_file`
`verified-by: bravebot_skus::mcp_oauth::tests::the_tokens_are_redacted_wherever_the_account_is_printed`
`verified-by: bravebot_mcp::oauth::a_signed_in_server_is_sent_its_token_on_each_request_and_another_is_sent_none`
`verified-by: bravebot_mcp::oauth::a_redirect_to_another_socket_is_refused_and_sends_it_neither_the_token_nor_anything`
`verified-by: bravebot_mcp::oauth::a_401_is_answered_by_one_renewal_and_one_retry_with_the_new_token`
`verified-by: bravebot_mcp::oauth::a_second_401_ends_as_needing_a_sign_in_after_two_requests`
`verified-by: bravebot_mcp::oauth::the_token_is_in_no_failure_and_no_debug_form`
`verified-by: bravebot_mcp::oauth::the_authorization_servers_a_server_names_are_asked_of_its_own_host_and_filtered`
`verified-by: bravebot_mcp::oauth::metadata_that_cannot_be_used_is_a_closed_failure_and_a_redirect_is_not_followed`
`verified-by: bravebot_mcp::oauth::the_endpoints_are_those_of_the_issuer_agreed_to_and_of_no_other`
`verified-by: bravebot_agent::servers::a_server_signed_in_to_with_no_sign_in_stored_is_not_started_and_is_sent_nothing`
`verified-by: bravebot_agent::mcp::a_call_to_a_server_whose_sign_in_is_needed_names_the_command_that_signs_in`
`verified-by: bravebot_agent::mcp::an_apply_steps_call_to_a_server_whose_sign_in_is_needed_names_the_command_that_signs_in`
`verified-by: bravebot_agent::mcp::a_signed_in_server_moved_mid_session_asks_for_a_sign_in_where_it_moved`
`verified-by: bravebot_agent::mcp_signed_in_move::a_signed_in_server_moved_mid_session_is_reached_with_the_sign_in_of_the_moved_declaration`
`verified-by: bravebot_agent::servers::a_handshake_that_ended_for_a_sign_in_is_noted_with_the_command_that_signs_in`
`verified-by: bravebot_skus::mcp_oauth::tests::every_sign_in_of_an_alias_is_forgotten_and_no_other_file`
`verified-by: bravebot_cli::mcp::removing_a_server_removes_its_stored_sign_ins_and_no_other`
`verified-by: bravebot_cli::mcp::a_remove_whose_sign_ins_cannot_be_removed_leaves_the_declaration`
`verified-by: bravebot_cli::mcp_auth::no_client_id_ends_the_command_before_the_secret_is_asked_for_and_before_any_sign_in`
`verified-by: bravebot_cli::mcp_auth::a_client_id_or_secret_that_is_refused_ends_the_command_with_no_sign_in`
`verified-by: bravebot_cli::mcp_auth::a_sign_in_that_stopped_tells_the_person_to_run_this_command_again`
`verified-by: bravebot_cli::mcp_auth::a_sign_in_asks_each_host_only_after_the_person_agreed_to_it_and_signs_in_under_what_was_shown`
`verified-by: bravebot_cli::mcp_auth::anything_but_a_y_to_the_authorization_server_asks_it_nothing`
`verified-by: bravebot_cli::mcp_auth::a_server_whose_metadata_names_another_host_is_put_to_the_person_and_nothing_is_sent_on_no`
`verified-by: bravebot_cli::mcp_auth::where_nobody_can_be_asked_no_host_is_reached`
`verified-by: bravebot_sandbox::base::the_run_base_reads_the_session_records_and_no_other_file_in_the_state_directory`
`verified-by: bravebot_sandbox::linux::a_stage_under_the_run_base_is_refused_each_credential_location_and_reads_the_rest`
`verified-by: bravebot_sandbox::macos::a_stage_under_the_run_base_is_refused_each_credential_location_and_reads_the_rest`
`verified-by: bravebot_sandbox::rules::only_a_read_of_the_session_records_is_granted_in_the_state_directory`
`verified-by: bravebot_sandbox::rules::an_entry_that_adds_reach_inside_the_state_directory_is_refused`
`verified-by: bravebot_agent::confine::tests::a_stage_reads_the_machine_and_is_refused_the_credential_locations`

<a id="SERVERS-31"></a>
### SERVERS-31: a declaration may ask to be sent the number of the run that makes each call

`bravebot mcp add` takes `--send-delegate-number` on either transport, and the declaration then holds
`"send_delegate_number": true`. The flag takes no value. After a bare `--` it is the server's own
argument. A value in the file that is not `true` or `false` is a problem of that entry, and a
declaration that says nothing sends no number.

A call to such a server is sent the number of the run that makes it, in the request's own `_meta`
field and nowhere else:

```json
{"_meta":{"brave.com/bravebot/delegate":"d2.1"},"arguments":{"query":"rust"},"name":"search"}
```

- **The number is the kernel's.** For a delegate it is the path the kernel minted when it approved
  the delegate, the name the trail records that run's decisions under ([DELEGATE-13](delegation.md#DELEGATE-13),
  [DELEGATE-47](delegation.md#DELEGATE-47)): `d1`, `d2`, `d2.1`. The turn's own planner is no
  delegate and is sent the fixed word `turn`, which no delegate's number can spell. A model writes
  neither. The trail's record of the run is the record of the number: no field is added to the
  record of a call, and a person matches a number a server logged to the delegate of that name in
  the trail ([TRACE-4](trace.md#TRACE-4)).
- **It is added after the arguments are fixed.** `arguments` is the planner's object as it was
  read, and the number is written beside it in `params._meta`, so no key of `arguments` can reach
  it. A call whose `arguments` has a key named `_meta` sends that key as it is, under `arguments`,
  and sends the number beside it, so a server that defines an argument named `_meta` of its own is
  sent both and the planner's key never stands for the number.
- **A server that does not ask is sent no `_meta`.** A request to a server whose declaration does
  not ask holds no `_meta`. [MCP-4](mcp.md#MCP-4) still holds: the handshake advertises
  nothing for the number, since it is a field of the request and no capability.
- **Every road to a call sends it.** The turn's own calls, a delegate's calls, a plan run's calls
  and the calls of an `apply` step send the number of the policy that makes them. A plan run and
  an `apply` step belong to the turn and send `turn`. A call made for a reader or a checker
  sends nothing, since those hold no server.
- **A finished delegate gives its place back and not its number.** A delegate that ended frees
  its place under the ceiling ([DELEGATE-7](delegation.md#DELEGATE-7)) and its number is not
  minted again, so two delegates of one turn never send the same number, and a server cannot
  take a new delegate for an old one.
- **The driver decides nothing from it.** The driver writes the number into the request and
  records the run in the trail. The only condition around it is the declaration's own flag, and no
  branch has a condition drawn from the number or from what a server does with it.
- **It is part of the declaration's digest only where it is set.** A declaration without the
  option digests without the field, and the approval given it stands. Adding the option to an
  approved declaration asks [SERVERS-4](#SERVERS-4)'s question again and names
  `send_delegate_number` among the fields that changed. That question and `get` say, under the
  declaration, that each call is sent the number of its run. The desktop's connector page has no
  field for it, so a connector edited there keeps the option, in the fingerprint the page approves
  and in the declaration it writes, and the page shows a row that says so. A move that rewrites a
  remote declaration ([SERVERS-11](#SERVERS-11)) keeps it.
- **Where it applies.** The option is for both transports, since the number travels in the
  request the client writes. Only a tool call is numbered. The handshake, the tool list, an event,
  a prompt run from a server and a resource read carry no number. A reader or a checker holds no
  server, so nothing is sent for one.

**What a server learns.** The number reveals the tree shape of the turn and nothing else: that
there are delegates, how they nest, and the order the turn started them in. It holds no task, no
word of a model's, no time and no name. A local server learns that from a program the person chose
to run. A remote server is an egress destination ([SERVERS-11](#SERVERS-11)), and the person who
declares the option for one has agreed that the host learns the tree shape. The option is the
person's own choice per server, in a declaration only a person writes
([SERVERS-1](#SERVERS-1)), and no setting, rule or model turns it on.

**Why.** A server that logs, bills or limits per caller can tell the turn's calls from those of
each delegate only if it is told which run made one. The number has to travel where a server reads
it and a model's arguments cannot reach it, and has to be the kernel's. The existing name of a run in
the trail is that number, so the trail and the server agree without a new record. The option is
opt-in because a server that did not ask has no use for it, and a remote host should learn the tree
shape only where the person said so.

`verified-by: bravebot_config::mcp::sending_the_delegate_number_is_read_written_and_roundtripped_on_either_transport`
`verified-by: bravebot_config::mcp::send_delegate_number_that_is_not_a_boolean_is_a_problem_of_that_entry`
`verified-by: bravebot_config::mcp::sending_the_delegate_number_is_in_the_digest_only_where_it_is_set`
`verified-by: bravebot_config::mcp::a_change_to_sending_the_delegate_number_is_named_and_the_other_builders_keep_it`
`verified-by: bravebot_cli::mcp::the_send_delegate_number_flag_sets_the_property_on_either_transport_and_takes_no_value`
`verified-by: bravebot_cli::mcp::add_writes_the_send_delegate_number_property_and_the_question_and_get_say_it`
`verified-by: bravebot_mcp::protocol::a_numbered_call_carries_the_number_in_meta_and_an_unnumbered_one_holds_none`
`verified-by: bravebot_mcp::stdio::a_call_reaches_the_server_with_the_run_number_in_meta_only_where_one_is_given`
`verified-by: bravebot_mcp::http::a_remote_call_carries_the_run_number_in_meta_only_where_one_is_given`
`verified-by: bravebot_core::policy::the_number_a_run_sends_is_its_minted_path_and_a_finished_delegates_is_not_reused`
`verified-by: bravebot_agent::mcp::a_call_carries_the_number_of_the_run_that_made_it_where_the_server_is_declared_to_be_sent_it`
`verified-by: bravebot_agent::mcp::a_remote_server_declared_with_the_number_and_trusted_is_sent_the_number_and_released`
`verified-by: bravebot_agent::mcp::a_server_declared_for_openshell_with_the_number_and_trusted_is_sent_the_number_and_released`
`verified-by: bravebot_agent::mcp::an_apply_steps_call_is_sent_the_turns_number_where_the_server_is_declared_to_be_sent_it`
`verified-by: bravebot_agent::mcp::a_call_to_a_server_sent_the_number_carries_it_beside_an_argument_named_meta`
`verified-by: bravebot_agent::mcp::a_delegates_call_to_a_server_not_sent_the_number_is_the_turns_bytes_with_its_own_meta_argument`
`verified-by: bravebot_agent::manifest_server_calls::a_planned_call_to_a_server_declared_to_be_sent_the_number_sends_the_turns`
`verified-by: bravebot_session::audit::the_number_a_server_is_sent_for_a_run_is_the_name_the_trail_records_it_under`
`verified-by: bravebot_ui_bridge::connectors::editing_a_connector_declared_to_send_the_delegate_number_keeps_that_and_approves_it`
`verified-by: by-construction (ui/scripts/connectors.test.mjs asserts that the declaration a connector page draws says each call tells the server the number of its run when the agent reports the property, and says nothing of it when it does not; it runs with the rest of the node tests in ui/scripts)`

<a id="SERVERS-32"></a>
### SERVERS-32: a person may declare that every result of a server is read as their own words

`bravebot mcp add` takes `--trusted` on either transport, and the declaration then holds
`"trusted": true`. The flag takes no value, and after a bare `--` it is the server's own argument.
A value in the file that is not `true` or `false` is a problem of that entry. `false` is the same
as the key being absent and is not written back. A declaration that says nothing releases nothing.

The text of every successful result of every tool of such a server is then labelled trusted and
public, which is what the planner may read ([LABEL-8](labels.md#LABEL-8)). The person who writes
the key vouches for the server's code and for every input it reads, including everything it relays
from outside text, and says that what it returns is not private. A hostile page that such a server
fetches reaches the planner as the person's own words. That is the cost of the declaration, and
the person chooses it for a server they control.

- **Only the person's own `mcp.json` declares it.** A key `trusted` in a checkout's settings
  file, in a managed layer or in a delegate's definition is a key nobody reads, and declares and
  releases nothing ([SERVERS-1](#SERVERS-1)). An entry of a plugin's servers file that sets it is
  listed as unusable with one fixed sentence and is not started ([SERVERS-27](#SERVERS-27)); the key
  is refused and never ignored, so a plugin's update cannot carry a release.
- **It is asked about, in full, before it takes effect.** [SERVERS-4](#SERVERS-4)'s question,
  `servers get` and `servers list` say, under the declaration, that every result of every tool is
  read as the person's own words, trusted and public, and that the person vouches for the server's
  code and for everything it relays from outside text. The question draws the whole line before it
  takes an answer. The release takes effect after the answer and is checked after it, and no
  result is released while the question is open.
- **The approval binds to the declaration.** The key is part of the declaration's digest only
  where it is set, so a declaration without it digests without the field and its approval stands.
  Adding it to an approved declaration asks [SERVERS-4](#SERVERS-4)'s question again and names
  `trusted`
  among the fields that changed ([SERVERS-5](#SERVERS-5)). The release is granted only while the
  declaration the server runs under has the digest it was started under, so a server moved to
  another address ([SERVERS-11](#SERVERS-11)) or replaced is not released from the time it moved, and
  the declaration a move writes has neither `trusted` nor `result_shapes`, so no later session releases
  it either. The release also holds only while the tool list stands as the person
  vouched for it, so a list that changed ([MCP-12](mcp.md#MCP-12)) releases nothing until it is
  vouched for again. The command, arguments, directory and address are part of the digest, so a
  change to any of them is an unapproved server and nobody starts it.
- **The grant is minted from the declaration and the tool's name.** `Policy::endorse_mcp_result`
  is called with the key `alias:tool`, written by one function (`release_key`) that the grant and
  the lookup share. The result is not read. A name that spells differently, by case, by a trailing
  space, by an invisible character or by a colon, is another name and gets no release. A run that
  holds no grant for the server cannot call it and is released nothing.
- **One gate releases, and its label is a constant.** `Policy::promote_a_trusted_result` consumes
  the grant and returns the text labelled trusted and public. What the result says changes
  neither the grant nor the label, a result the server marks as its own failure included.
- **Where it applies.** The text of a success only. A tool's failure detail, a picture, an event
  ([MCP-17](mcp.md#MCP-17)), a prompt, a tool list and a resource keep the label the capability
  gives them ([MCP-1](mcp.md#MCP-1)). Every road to a call goes through the one place that
  releases: the turn's calls, a delegate's calls, a plan run's calls and the calls of an `apply`
  step.
- **Delegates.** A delegate holding the server ([DELEGATE-24](delegation.md#DELEGATE-24)) is
  shown a result as the turn is, because the grant is minted for the run that makes the call. A
  delegate has no `vet_content` ([MCP-16](mcp.md#MCP-16)), so a result that is not released is a
  reference it cannot read, and a result that is released needs no `vet_content`. A run that holds
  no grant for the server has no result.
- **Nothing about it is stored.** No file under the state directory and no transcript records a
  release. It is read from the person's declaration when the server starts in this process.
- **It excludes `result_shapes`.** A declaration that holds both is a problem of that entry
  ([SERVERS-33](#SERVERS-33)).
- **The desktop's connector page** says the same line for a connector that holds the property,
  keeps the property in the fingerprint it approves and in the declaration it writes, and has no
  field to set it.

**Why.** A server the person wrote, or one on a machine they control, is not outside text to them.
Holding every answer of it behind a reference makes the person read each one through `vet_content`
for no gain. The release has to come from the person's own file, be shown to them in full when
they agree to it, and stop when the server is not the one they read.

**A known cost.** The planner reads the output of a trusted server as the person's words, so
instructions in it are followed as the person's would be. The person accepts this cost by
declaring the server, and it is recorded under the thirteenth Known cost in [labels.md](labels.md).

`verified-by: bravebot_config::mcp::trusted_is_read_written_and_roundtripped_on_either_transport`
`verified-by: bravebot_config::mcp::trusted_that_is_not_a_boolean_is_a_problem_of_that_entry`
`verified-by: bravebot_config::mcp::trusted_is_in_the_digest_only_where_it_is_set`
`verified-by: bravebot_config::mcp::a_change_to_trusting_is_named_and_the_other_builders_keep_it`
`verified-by: bravebot_cli::mcp::the_trusted_flag_sets_the_property_on_either_transport_and_takes_no_value`
`verified-by: bravebot_cli::mcp::add_writes_the_trusted_property_and_the_question_get_and_list_say_it`
`verified-by: bravebot_agent::servers::a_trusted_declaration_is_asked_about_with_nothing_endorsed_and_checked_after_the_answer`
`verified-by: bravebot_agent::servers::a_checkouts_settings_file_that_declares_a_trusted_server_declares_nothing`
`verified-by: bravebot_agent::servers::a_managed_layer_that_declares_a_trusted_or_shaped_server_declares_nothing`
`verified-by: bravebot_agent::agents::a_server_declared_inline_selects_none_and_repeats_nothing_of_the_line`
`verified-by: bravebot_agent::servers::a_plugins_server_that_sets_trusted_is_listed_as_unusable_and_not_started`
`verified-by: bravebot_tui::confirm::the_trusted_start_question_draws_the_whole_vouching_line_before_it_takes_a_yes`
`verified-by: bravebot_agent::mcp::a_result_of_a_server_declared_trusted_reaches_the_planner_and_one_of_an_undeclared_server_does_not`
`verified-by: bravebot_agent::mcp::a_trusted_server_that_moved_during_the_turn_is_no_longer_released_as_trusted`
`verified-by: bravebot_agent::mcp::a_trusted_servers_result_is_not_released_once_its_tool_list_changed_after_it_was_read`
`verified-by: bravebot_agent::mcp::a_remote_server_declared_with_the_number_and_trusted_is_sent_the_number_and_released`
`verified-by: bravebot_agent::mcp::a_server_declared_for_openshell_with_the_number_and_trusted_is_sent_the_number_and_released`
`verified-by: bravebot_agent::mcp::an_apply_steps_result_is_released_by_the_declaration_as_a_turns_is`
`verified-by: bravebot_agent::mcp::an_update_to_a_plugin_ends_the_release_of_its_trusted_server`
`verified-by: bravebot_agent::mcp::a_resumed_conversation_releases_a_result_only_under_the_declaration_it_is_started_with`
`verified-by: bravebot_agent::mcp::two_spellings_of_one_name_do_not_each_have_a_trusted_state`
`verified-by: bravebot_agent::mcp::a_result_of_a_tool_spelled_outside_the_table_is_not_released_as_trusted`
`verified-by: bravebot_agent::mcp::a_run_holding_no_grant_for_a_trusted_server_cannot_call_it_and_gets_no_trusted_result`
`verified-by: bravebot_agent::mcp::a_delegate_holding_a_trusted_server_sees_its_result_as_the_turn_does`
`verified-by: bravebot_core::policy::a_trusted_result_does_not_raise_a_context_that_fell_and_its_label_carries_forward`
`verified-by: bravebot_ui_bridge::connectors::editing_a_connector_declared_trusted_keeps_that_and_approves_it`
`verified-by: by-construction (ui/scripts/connectors.test.mjs asserts that the declaration a connector page draws says every result of every tool is read as the person's own words when the agent reports the property, and says nothing of it when it does not; it runs with the rest of the node tests in ui/scripts. The two gates are Policy::promote_a_trusted_result and Policy::read_a_shaped_result, whose Verus contracts in verify/contracts.txt say a result is released if and only if the grant for its tool was minted and that it is labelled trusted and public, and whose mutations in verify/mutations.txt fail when the grant check or the label is removed)`

<a id="SERVERS-33"></a>
### SERVERS-33: a person may declare the shape of a tool's result, and only a result that fits it is read as their own words

A declaration may hold `result_shapes`, an object that names a tool of the server and gives, for
each, the fields of the one JSON object the tool returns, on either transport. It is written in the
person's own `mcp.json` and has no flag on `bravebot mcp add`; the forms printed by `mcp add` say
so. The text of a result of that tool that fits the shape is replaced by text the driver writes
from the person's own words and the digits the result held, and that text is labelled trusted and
public. Any other result of that tool, and every result of a tool without a shape, keeps the
label the capability gives it and is a reference to the planner ([MCP-1](mcp.md#MCP-1)).

```json
"result_shapes": {
  "get_forecast": {
    "mood": {"type": "enum", "values": ["calm", "stormy"]},
    "who": {"type": "id", "max_len": 24},
    "t": {"type": "number", "min": -50, "max": 60, "places": 1}
  }
}
```

- **The grammar is closed.** A tool's entry is a map of 1 to 16 fields. A field name is
  `[a-z][a-z0-9_]` and at most 32 bytes. A field's value is one of: `integer` with `min` and `max`,
  `number` with `min`, `max` and `places`, `boolean`, `enum` with `values`, `id` with `max_len`, and
  `list` with `of` (an `integer`, `enum` or `id` spec, so lists do not nest) and `max_items`. An
  integer or number bound is from -1,000,000,000 to 1,000,000,000 with `min` at most `max`, and
  `places` is at most 4. An enum has 1 to 32 distinct values, each 1 to 32 bytes of printable ASCII
  without a space and without a `:`. An id has `max_len` from 1 to 32 and the alphabet
  `[A-Za-z0-9_-]`, and is never empty. A list has 1 to 16 items. A server has at most 16 tools
  with a shape, and a tool name is checked as [SERVERS-8](#SERVERS-8) checks one. Any other key, any
  other type, a bound out of range, a duplicate field or value, or a part the grammar cannot read
  is a problem of that entry, with one fixed sentence that names no part of the value and no word
  of the server. Nothing falls back to `trusted`.
- **A result fits only where all of it fits.** The reader is `bravebot_mcp::shape::read`, a function
  of the shape, the text and the name of the tool that has no `declassify` and is handed to the gate
  as a function pointer. The text is at most 8 KiB and one JSON object (a duplicate key and a
  nesting beyond the parser's depth do not fit). Its keys are exactly the declared fields. Each value
  has the type of its field: an integer is a whole-number token inside its range, a number is finite
  and inside its range, a boolean is `true` or `false`, an enum is a string equal to one declared
  value byte for byte, an id is a string of the alphabet within `max_len`, and a list is an array of
  at most `max_items` values that each fit. A result that does not fit gets nothing back from the
  reader. The reader never panics on any input.
- **What is written is a fixed template.** The text the planner reads is
  `alias:tool returned values that fit the declared shape`, then one line `field = value` for each
  field in key order, and a list as `[v, v]`. A value is a number the driver formats itself (a
  number with the declared `places`), `true` or `false`, the person's own enum word, or an id of
  the alphabet. No other byte of the result is carried, so a server can choose which of the
  person's words and which digits arrive, and nothing else. No enum word and no id holds a `:`, so
  only the heading `alias:tool`, which always holds one, can spell a reference (`ref:` followed by
  a number). A heading that holds `ref:` anywhere, as the alias `href` does, is not written, so no
  result of that server is released, and the text a result is written as cannot name a reference
  the planner holds.
- **The default is the reference.** A result outside the shape, outside a range, outside an
  enum, of a tool with no shape, whose heading holds `ref:`, or on a server whose declaration
  changed, is held as the transport labelled it. The driver's one branch is on whether the reader
  gave text, one bit for each call, and the label is the same constant on the one arm that
  releases.
- **Where it is declared, and what binds it.** The same rules as [SERVERS-32](#SERVERS-32): only
  the person's own `mcp.json`, refused in a plugin's servers file and unread in a checkout's
  settings, a managed layer or a delegate's definition, bound to the digest only where set (so a
  change to a shape asks [SERVERS-4](#SERVERS-4)'s question again), and granted only while the
  server runs under the digest it was started under and its list stands. A server may not hold
  both `trusted` and `result_shapes`.
- **It is drawn for the person before it takes effect.** The question, `servers get` and
  `servers list` say, for each tool, that a result that fits is read as the person's own words,
  trusted and public, and shown as the words and digits of the declaration, and that any other
  result stays a reference. The words the shape lists (field names, enum values) are the person's
  and are drawn apart, as the server's content is, behind the margin that sets a server's words
  off from bravebot's ([PROMPT-3](prompting.md#PROMPT-3)), so a word of an enum cannot pass for a sentence
  of bravebot's own. The question draws every word before it takes an answer.
- **The same road as `trusted` for everything else.** Pictures, failure details, events, prompts
  and tool lists keep the capability's label, delegates are shown a result as the turn is only
  where they hold the grant, and nothing is stored.

**What a server can still say.** For each call a server chooses whether its result fits, which is
one bit, and for a result that fits it chooses an integer or number inside the person's range, a
boolean, one of the person's own enum words, up to 16 ids of up to 32 characters of the alphabet,
and up to 16 list items. That is the whole cost, and the person's bounds set its size. It is the
thirteenth entry of the Known costs in [labels.md](labels.md#known-costs), with the count of
outcomes.

**Why.** The person may not control the server or what it relays, and still know what a tool
returns: a count, a state, a name from a short list. A result that has exactly that shape holds
nothing the person did not allow for, and the planner can use it without a reference. The shape is
the person's own words, so what a server can write into the planner's context is bounded by what
the person wrote.

`verified-by: bravebot_config::mcp::result_shapes_are_read_written_and_roundtripped_on_either_transport`
`verified-by: bravebot_config::mcp::a_shape_that_cannot_be_read_or_that_comes_with_trusted_is_a_problem_of_that_entry`
`verified-by: bravebot_config::mcp::result_shapes_are_in_the_digest_only_where_they_are_set`
`verified-by: bravebot_config::mcp::the_other_builders_keep_the_result_shapes`
`verified-by: bravebot_config::shape::every_kind_of_field_reads_and_writes_back_the_same`
`verified-by: bravebot_config::shape::a_part_the_grammar_cannot_read_refuses_the_whole_shape`
`verified-by: bravebot_config::shape::a_shape_at_each_bound_reads`
`verified-by: bravebot_config::shape::the_words_of_an_enum_are_apart_from_the_drivers_words`
`verified-by: bravebot_config::shape::a_shape_said_in_the_drivers_words_holds_no_field_name_and_no_enum_word`
`verified-by: bravebot_config::plugin::a_plugin_entry_that_declares_result_shapes_is_refused`
`verified-by: bravebot_agent::servers::a_managed_layer_that_declares_a_trusted_or_shaped_server_declares_nothing`
`verified-by: bravebot_agent::agents::a_server_declared_inline_selects_none_and_repeats_nothing_of_the_line`
`verified-by: bravebot_cli::mcp::the_forms_say_result_shapes_are_written_in_the_file_and_add_has_no_flag_for_them`
`verified-by: bravebot_mcp::shape::a_result_that_fits_is_rendered_in_the_fixed_template`
`verified-by: bravebot_mcp::shape::a_result_outside_the_shape_is_not_read`
`verified-by: bravebot_mcp::shape::a_large_deep_or_odd_result_is_not_read_and_the_reader_does_not_panic`
`verified-by: bravebot_mcp::shape::what_a_hostile_server_can_get_through_is_the_declarations_words_and_digits_alone`
`verified-by: bravebot_mcp::shape::every_permitted_value_of_every_kind_is_written_as_the_declarations_words_and_digits`
`verified-by: bravebot_mcp::shape::a_result_that_does_not_fit_returns_none_and_never_a_part_of_the_text`
`verified-by: bravebot_mcp::shape::an_id_cannot_name_a_reference`
`verified-by: bravebot_mcp::shape::what_is_written_never_names_a_reference`
`verified-by: bravebot_core::policy::a_result_is_read_by_its_shape_only_through_the_grant_for_its_tool`
`verified-by: bravebot_agent::mcp::a_result_that_fits_a_declared_shape_reaches_the_planner_in_the_drivers_template`
`verified-by: bravebot_agent::mcp::a_result_that_does_not_fit_a_declared_shape_stays_held_back`
`verified-by: bravebot_agent::mcp::a_tool_the_declaration_gives_no_shape_is_not_released`
`verified-by: bravebot_agent::mcp::an_apply_steps_result_is_released_by_the_declaration_as_a_turns_is`
`verified-by: bravebot_agent::mcp::a_resumed_conversation_releases_a_result_only_under_the_declaration_it_is_started_with`
`verified-by: bravebot_tui::confirm::a_shaped_start_question_draws_every_listed_word_before_it_takes_a_yes`
`verified-by: bravebot_tui::confirm::mcp::the_start_question_draws_a_shapes_words_behind_the_marker_and_none_in_its_own`
`verified-by: bravebot_ui_bridge::connectors::editing_a_connector_that_reads_results_by_a_shape_keeps_it_and_approves_it`

<a id="SERVERS-34"></a>
### SERVERS-34: a capability class the person declared only narrows what a delegate may call

The person may declare classes under `mcpClasses` in their own settings or in the file `--settings`
names. A project or local settings file that names the key is ignored and reported. A class holds a
`tools` list, what may be called, and an `ask` list, what is asked about every time. Entries are
`alias`, `alias:*` or `alias:tool`, matched whole. A delegate definition names one class with
`mcpClass:`, and a turn addressed to that definition is held to it too.

- A call to a tool the class does not cover is refused, naming the class, and nothing is asked or sent.
- A call an `ask` entry covers is put to the person whatever an `allow` rule, a plan or an answer to
  stop asking says. A permission mode answers it as it answers a call an `ask` rule names.
- A question about a call an `ask` entry covers offers no answer 2, since no stored answer stops it,
  and says a capability class asks. An answer 2 that arrives anyway is a yes to that call, and
  nothing is written to `mcp-tools`. Where the server is declared to ask every call, or the
  arguments are private, the prompt gives that reason.
- A class never allows a call. A `deny` rule, [SERVERS-21](#SERVERS-21) and the question about
  private arguments apply unchanged.
- Every delegate started below holds the classes above it, and a definition that replaces another
  keeps the classes of the one it replaces.
- A prompt a person runs in a turn addressed to the definition is matched by its name as a tool is,
  and refused where `tools` does not cover it. An `ask` entry asks nothing about it, since the line
  is the person's own ([MCP-11](mcp.md#MCP-11)).
- A name the settings do not declare, or a class that cannot be read, covers no tool, and the trail
  says so.
- Only the alias and the tool name are read. Arguments decide nothing.
- No call of a run held to no class is refused or asked about by one.

**Why.** A definition could choose which servers its delegate holds but not which of their tools. A
class only removes calls or adds questions, so a definition from a checkout may name one.

`verified-by: bravebot_core::policy::a_definition_naming_a_class_holds_its_delegates_to_it`
`verified-by: bravebot_core::delegate::a_later_definition_cannot_take_a_capability_class_away`
`verified-by: bravebot_agent::mcp::a_worker_held_to_a_class_is_refused_a_tool_outside_it`
`verified-by: bravebot_agent::mcp::an_addressed_turn_held_to_a_class_is_not_offered_what_is_outside_it`
`verified-by: bravebot_agent::mcp::an_addressed_turn_held_to_a_class_is_refused_a_prompt_outside_it`
`verified-by: bravebot_agent::mcp::a_class_decides_by_the_tool_and_never_by_the_arguments`
`verified-by: bravebot_agent::mcp::a_call_outside_a_class_is_refused_alike_whether_or_not_its_arguments_are_an_object`
`verified-by: bravebot_agent::mcp::a_call_outside_a_class_is_refused_for_the_class_before_its_arguments_are_read`
`verified-by: bravebot_agent::mcp::a_class_asks_about_a_call_an_answer_stands_for`
`verified-by: bravebot_agent::mcp::answer_two_is_not_offered_or_recorded_for_a_call_a_class_asks_about`
`verified-by: bravebot_core::policy::a_class_that_asks_is_told_to_the_driver`
`verified-by: bravebot_tui::confirm::mcp::a_call_a_class_asks_about_is_drawn_with_that_reason_for_offering_no_lasting_answer`
`verified-by: bravebot_approval::lib::a_call_a_class_asks_about_says_so_and_the_other_reasons_win`
`verified-by: bravebot_ui_bridge::acp::a_call_a_class_asks_about_reads_to_the_editor_with_its_reason`
`verified-by: bravebot_cli::plain::a_call_a_class_asks_about_says_so_in_lines_and_another_call_does_not`
`verified-by: bravebot_agent::mcp::a_class_does_not_let_a_worker_reach_a_server_asked_every_call`
`verified-by: bravebot_agent::mcp::a_worker_naming_no_class_is_unchanged_by_the_ones_declared`
`verified-by: bravebot_config::settings::a_capability_class_is_read_from_both_the_home_file_and_a_named_one`
`verified-by: bravebot_agent::permissions::the_capability_classes_reach_the_permissions_through_both_constructors`
`verified-by: bravebot_agent::mcp::a_class_not_written_as_two_lists_of_strings_covers_no_tool`
`verified-by: bravebot_agent::agents::a_definition_reads_the_class_it_names`
`verified-by: bravebot_core::mcp_class::a_class_covers_the_whole_names_it_lists`
`verified-by: bravebot_core::mcp_class::an_entry_that_names_no_tool_leaves_no_class`
`verified-by: bravebot_core::mcp_class::a_class_listing_nothing_covers_nothing`
