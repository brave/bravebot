# `bravebot-ui-bridge`: the library and its protocol

This document began as the Phase 0 design. The request and event descriptions below
cover the current bridge; §13–§14 retain historical implementation notes. For exact
wire shapes, consult [`protocol.rs`](../../crates/ui-bridge/src/protocol.rs),
[`wire.rs`](../../crates/ui-bridge/src/wire.rs),
[`bridge.rs`](../../crates/ui-bridge/src/bridge.rs) and
[the UI types](../src/shared/protocol.ts). Setup instructions live in [setup.md](setup.md).

The Electron app does not drive a terminal and does not parse one. It talks to a Rust
**library**, `bravebot-ui-bridge`, which lives in this repository and depends on
`bravebot` as an ordinary Cargo dependency.

**`bravebot` was not modified while it was a separate repository.** That was a hard
constraint on the original design, and §2.3 says what would have violated it. It no longer
holds: the two repositories are one workspace, so widening a shared function is an ordinary
change and is the right answer whenever this side would otherwise re-decide something the
agent already decides. What has not changed is which side decides: the agent, always.

In v1 the library is reached through a thin binary, `bravebot-rpc`, that speaks
newline-delimited JSON on stdin and stdout. The protocol in §4–§9 is the library's
surface expressed as messages; it would be the same set of calls across an FFI boundary,
so the transport is a detail this document deliberately keeps replaceable (§2.2).

Everything here is derived from types that already exist in `bravebot`. Where a
message field maps to a Rust field, the Rust type is named. Where the protocol invents
something, it says so.

---

## 1. Why this shape

`bravebot_agent::turn::resume` already takes its user interface as three traits — a
`Confirmer` for approvals, a `Reporter` for progress, and an `event::Sink` for the audit
trail — plus a `Cancel` token. Nothing in the turn engine knows about a terminal.

`bravebot_tui::remote_confirm` has already exercised that seam for a different reason: a turn
runs on a worker thread, so it cannot touch the terminal, and it talks to the thread that
can over one `mpsc` channel carrying a `ToMain` enum. That enum is, in substance, the
protocol below. This phase moves the far end of that channel out of the process.

Three consequences follow, and they are the reasons for doing it this way:

- **The GUI cannot weaken the security model.** It is a `Confirmer` implementation like
  any other, subject to the same rule that every failure resolves to refusal.
- **Sessions stay one thing.** The bridge reads and writes the same records under
  `~/.bravebot/sessions` as the TUI, so a session begun in the app resumes with
  `bravebot --resume`, and one begun in a terminal appears in the app.
- **Crashes stay on one side.** A renderer bug cannot corrupt a turn; a panic in the
  agent surfaces as a closed pipe, which the protocol already defines as refusal.

### 1.1 Why a subprocess rather than a native addon

The alternative is napi-rs: link the library into the Electron process and call it
directly. It is a reasonable instinct — no framing, no supervision, no serialisation —
and the library layout in §2.1 keeps it available later. It is not what v1 should do, for
three reasons specific to this codebase.

**The turn engine blocks on a human.** `turn::resume` is synchronous and
`Confirmer::confirm_write` blocks its thread until someone answers. In-process that means
a worker thread calling back into JS through a `ThreadsafeFunction` and then blocking on a
channel for the reply — the same `mpsc` dance `remote_confirm.rs` already does, plus
napi's threadsafe machinery, plus a standing invariant that the JS main thread must never
block or the whole app deadlocks. The complexity is relocated, not removed.

**Process isolation makes shutdown explicit.** Closing the bridge's stdin drops the
bridge and refuses pending questions. Electron closes stdin on window close and app
quit. A native addon in the main process would share that process's failure boundary;
the renderer remains a separate process in either design.

This is not a guarantee that every display failure closes the pipe. A renderer-only
crash currently has no dedicated shutdown handler, and the transport ignores stdout
write failures. In those cases a question can remain pending until shutdown or
cancellation, but cannot become an approval. See [security](security.md).

**Practical drag.** A native module needs rebuilding and re-testing per Electron ABI,
with prebuilds per architecture, where a plain binary is already cross-built by the
existing `Makefile` and `contrib/Dockerfile.cross`. And Electron's main process would end up
holding the keyring access and `Egress`'s connection pool.

None of this is permanent. §2.2 is what keeps it cheap to revisit.

---

## 2. Where the code lives

Entirely in this repository:

```
crates/ui-bridge/
  src/lib.rs               crate root and public modules
  src/bridge.rs            dispatch, session lifecycle and turns
  src/turn.rs              Confirmer, Reporter and audit sink
  src/protocol.rs          message envelopes and errors
  src/wire.rs              agent types projected into JSON
  src/store.rs             shared session records
  src/fork.rs              conversation cuts
  src/running.rs           pending replies and cancellation
  src/bin/bravebot-rpc.rs  stdin/stdout transport
```


`crates/ui-bridge/Cargo.toml` depends on the agent as a sibling member of one workspace, so
there is no pin to move and no revision to keep agreeing:

```toml
[dependencies]
bravebot-agent = { path = "../agent" }
bravebot-session = { path = "../session" }
bravebot-stamp = { path = "../stamp" }
bravebot-core  = { path = "../core" }
bravebot-config = { path = "../config" }
```

Every module the bridge needs is `pub`: `bravebot_session::{sessions, store, audit}`, every
module of `bravebot_agent`, and `bravebot_core::{event, label, todo, trust}`. A change to any
of them that breaks this crate now breaks the pull request that made it, which is the whole
reason the two repositories became one.

### 2.1 Reuse the upstream session crate

Upstream now provides `bravebot-session` for the on-disk record, state directory,
prompt history, and audit projection. The bridge uses these public types directly
and reuses `audit::as_json` rather than deriving its own event projection. Standing
watches live in `bravebot_agent::watch`.

`BUILD` still comes from `bravebot_tui::BUILD`, so both front-ends stamp records with
the same string. Session handles receive this stamp explicitly.

### 2.2 Keeping the linkage replaceable

Everything above the transport lives in library modules and knows nothing about stdio. `bravebot-rpc`
is a framing shim: read a line, call a library method, serialise the result. `Bridge::dispatch` routes the methods in §7 and takes a callback for events rather
than writing them directly to stdout.

If in-process linkage is wanted later, it is a second front-end beside `bravebot-rpc`, and the
library does not change. Two rules preserve that, and reviewers should enforce them:

1. **No `println!`, no stdout, no process exit below `src/bin/`.** The kernel never
   prints for the same reason.
2. **Events leave through the callback, never a global.** A second front-end must be able
   to install its own.

### 2.3 What would break the zero-change constraint

Honest limits. Two things could eventually want an upstream change, and neither blocks v1:

- **Structured `doctor` output.** The checks live in `crates/cli/src/doctor.rs`, in a binary,
  so they cannot be called as a library. v1 shells out to `bravebot doctor` and shows its text
  (§7.3). A small upstream extraction would be nicer and is optional.
- **New approval types.** Command, fetch, language-server, plan, credential-exposure and MCP
  approvals are implemented. MCP server startup is shared with the terminal through
  `bravebot_agent::servers`, which takes its questions through an `Asker` the bridge supplies.

If anything else appears to need an upstream edit, that is a signal the bridge is
reaching for something it should not, and it should be raised rather than patched.

---

## 3. Transport

- **Framing.** One JSON object per line, UTF-8, `\n`-terminated. No embedded raw
  newlines: `serde_json`'s compact form never emits one, and the client must not either.
- **Direction.** Client → agent on `bravebot-rpc`'s **stdin**. Agent → client on its
  **stdout**. Nothing else is written to stdout, ever.
- **stderr** carries human-readable diagnostics only. The client should capture it for
  bug reports and must never parse it.
- **No length prefix, no Content-Length header.** A line is a message.
- **Malformed input** — invalid UTF-8, unparseable JSON, an object with no `id` — is
  answered with a protocol error (§7.3) if an `id` can be recovered, logged to stderr if
  not, and otherwise ignored. It never terminates the process, because a client that can
  produce one bad line will produce another and a dead agent loses in-flight work.
- **Exit.** `bravebot-rpc` exits 0 on clean EOF of stdin, having first refused every pending
  confirmation (§8.4). Any other exit is a bug and should be reported as such.

### 3.1 Invocation

```
bravebot-rpc
```

Normal operation takes no arguments. `--version` (or `-V`) prints the bridge version
and the upstream build string. Configuration comes from runtime variables and baked
values via `Config::from_env`; a shell-launched app inherits that shell's environment.
The client should surface the build string, because a transcript read after the
fact is read to find out what went wrong and the first question is which build produced
it.

`bravebot-rpc` is a self-contained binary. It does not shell out to `bravebot` and does not need
one on `PATH`, with the single exception of `doctor` (§7.3, §2.3).

### 3.2 Credentials are a build-time input

The upstream configuration build script bakes available Brave backend values into
`bravebot-rpc`; runtime values override them. This repository opts into unconfigured
builds with `BRAVEBOT_ALLOW_UNCONFIGURED_BUILD=1` in `.cargo/config.toml`, so missing
credentials do not prevent development or CI builds. They do prevent inference unless
configuration is supplied at runtime. See [credentials](setup.md#credentials) for
loading, strict build validation and the difference between shell and Finder launches.

`agent.info` exposes `configured` for readiness checks. Setup help and diagnostics
explain missing configuration without exposing credential values.

## 4. Message envelope

Three shapes, distinguished by which keys are present.

**Request** (client → agent):

```json
{ "id": 17, "method": "turn.send", "params": { ... } }
```

`id` is a client-chosen unsigned integer, unique within the process lifetime.
The parser accepts zero; the Electron client generates increasing IDs.

**Response** (agent → client), exactly one per request, `ok` xor `error`:

```json
{ "id": 17, "ok": { ... } }
{ "id": 17, "error": { "code": "no_such_session", "message": "…" } }
```

**Event** (agent → client), unsolicited, never carries `id`:

```json
{ "event": "tool.started", "session": "s3", "data": { ... } }
```

Every event except `agent.ready` carries `session`. Responses may be interleaved with
events and may arrive out of order relative to one another; the client correlates on
`id`.

---

## 5. Handles and identity

A session's `id` (from `Record::id`) is unique only **within its project directory** —
`~/.bravebot/sessions/<mangled-directory>/`. Rather than make every call carry a
`(directory, id)` pair, `session.open` and `session.new` mint an opaque **session
handle**: a short string, unique for the life of the process, used by every subsequent
call and stamped on every event.

Handles are not persistent and must not be stored by the client. `session.list` returns
`(directory, id)`; `session.open` converts that into a handle.

---

## 6. Type mappings

The protocol is a JSON projection of existing Rust types. This table is normative; the
implementation should have one serialisation function per row and a round-trip test.

| Rust | JSON | notes |
|---|---|---|
| `confirm::Intent` | `"create"` \| `"overwrite"` \| `"edit"` | |
| `confirm::Decision` | `"approve"` \| `"reject"` | |
| `diff::Change` | `{"kind":"kept"\|"added"\|"removed","text":"…"}` or `{"kind":"elided","lines":N}` | |
| `report::Phase` | `"planning"` \| `"thinking"` \| `"compacting"` \| `"reconnecting"` | |
| `report::Reach` | `"not_the_planner"` \| `"no_model"` | |
| `report::Landing` | `"context"` \| `"quarantined"` \| `"reserved"` | |
| `todo::Status` | `"pending"` \| `"active"` \| `"done"` | |
| `conversation::Said` | `{"kind":"user"\|"assistant"\|"tool","text":"…"}` with `"prompt":N` on `user` only and `"why":"…"` on `tool` only, `{"kind":"attached","path":"…"}`, `{"kind":"watch","number":N,"path":"…"}`, `{"kind":"consolidation"}` or `{"kind":"vetted","reference":"…","media":"…"}` | from `recounted()`, §7.1 |
| `core::event::Event` | as `audit::as_json` already produces, `refusal` included | **reuse verbatim**, do not re-derive |
| `label::Label` | `{"integrity":"trusted"\|"untrusted","confidentiality":"public"\|"private"}` | as `audit::label_json` |
| `SystemTime` seconds | JSON number, seconds since epoch | matches `Record::started`/`updated` |

Two rules for the enums above:

1. **Serialise the discriminant, not the prose.** `Landing::describe()` and
   `Reach::note()` return sentences meant for a screen; they are wording, they will
   change, and a client that matches on them is matching on prose. Send the tag. The
   client may render its own words, or call the Rust wording a hint — but the tag is the
   contract.
2. **Unknown tags degrade toward less trust.** A client reading a tag it does not
   recognise treats it as untrusted/quarantined, mirroring what `Snapshot` and
   `Record::trust_map` already do on the Rust side. Never the other way. An audit record
   whose `refusal` cannot be read is drawn as a refusal for the same reason: a check whose
   answer nobody can read is not one to show as though it passed.
3. **A decision the agent has taken is sent, not reconstructed.** Whether a record is a
   refusal, and which of the user's messages a prompt is, are both facts the agent holds,
   so both travel beside what they describe. A client working one back out of the other
   fields has to be taught every shape the answer takes, and the shape it was not taught is
   the one that goes wrong quietly.

`report::Activity::verb` is a `&'static str` chosen by the dispatch table, never model
output; it is safe to send as-is and safe to switch on.

---

## 7. Requests

### 7.1 Session management

#### `session.list`

```json
{ "id": 1, "method": "session.list", "params": { "directory": null } }
```

`directory` absent or `null` lists sessions across **every** project directory under
`~/.bravebot/sessions`, newest `updated` first. A string lists only that project's.

Note that `sessions::list(project)` is per-project today. The cross-project listing is
new: enumerate the child directories of `~/.bravebot/sessions`, call the existing `list` for
each, and merge. `Record::directory` holds the real path (the directory-name mangling is
not reversible), so it is read out of the record rather than un-mangled.

```json
{ "id": 1, "ok": { "sessions": [
  { "id": "…", "directory": "/Users/me/repos/thing", "project": "thing",
    "branch": "main", "title": "fix the parser", "updated": 1756300000, "bytes": 41233 }
] } }
```

`project` is the basename of `directory`, computed by the agent so both front-ends agree.

#### `background.list`

```json
{ "id": 1, "method": "background.list" }
```

Lists the background sessions in the roster, from every project (BG-17). It takes no
parameters and is read-only: nothing in the protocol attaches to, replies to, stops or starts a
background session, which only a terminal does (BG-9). The host client is refused it.

```json
{ "id": 1, "ok": { "groups": [
  { "state": "needs-input", "heading": "Needs input", "count": 1, "sessions": [
    { "id": "…", "short": "0a1b2c3d", "name": "fix the parser", "state": "needs-input",
      "held": "run", "words": "Needs input (run)", "updated": 1756300000,
      "directory": "/Users/me/repos/thing", "prompt": "fix the parser" }
  ] }
] } }
```

The bridge groups the sessions, so the window only draws them. There is a group for each state a
session is in, in the order of the terminal list's headings (BG-16): `needs-input`,
`interrupted`, `working`, `idle`, `stopped`. A state no session is in has no group. Within a
group, sessions come most recent `updated` first.

- A group's `heading` is the word the terminal list heads that state with, from the message
  catalog (`idle` is Ready), and `count` the number of its `sessions`.
- `state` is the BG-6 word, the one `bravebot sessions --json` writes. An entry whose process
  holds no lock is `interrupted` or `stopped`, never `working`.
- `held` is the message catalog's words for the kind of prompt held, and `null` unless `state` is
  `needs-input`.
- `words` is what the terminal's row says about the state: the heading, with `held` in brackets
  where a prompt is held (BG-5, SCREEN-16).
- `short` is the first 8 characters of `id`, which `bravebot attach` takes.
- `name` is the first line of the session's name and `prompt` the last prompt typed, cut as a
  title is. Every text field has its control characters pictured (BG-5).
- `updated` is seconds since the epoch.

No roster, or an empty one, gives `{ "groups": [] }`.

#### `session.open`

```json
{ "id": 2, "method": "session.open", "params": { "directory": "…", "id": "…" } }
```

Loads the `Record` via `sessions::load` and the trail and todos via `sessions::recall`.

```json
{ "id": 2, "ok": {
  "session": "s1",
  "record": { "id": "…", "directory": "…", "branch": "main", "title": "…",
              "started": 1756200000, "updated": 1756300000,
              "turns": 4, "tokens": 51234, "build": "0.1.0 (abcdef1)" },
  "said": [ { "kind": "user", "text": "…", "prompt": 0 }, { "kind": "attached", "path": "…" } ],
  "context": "trusted",
  "todos":  { "1": [ { "content": "…", "status": "done" } ] },
  "audit":  { "1": [ { "at": 1756200003, "event": { "kind": "gate_passed", … } } ] },
  "trust":  { "known": true, "rules": [ { "path": "…", "integrity": "trusted" } ] },
  "branchNote": "the branch has changed since this session ran",
  "buildNote":  null
} }
```

- `said` comes from `Conversation::recounted()`, **not** from `Snapshot::messages`. That
  method is the existing display projection of a stored conversation and it already makes
  the decisions this protocol would otherwise have to re-make, in the same place the TUI
  makes them: system and tool-role messages are dropped; a tool *result* is left out
  because it was written for the planner and a resumed transcript is for the user; an
  assistant message contributes its prose and then one `Said::Tool` line per tool call,
  described by `tools::describe_stored_call`. Sending raw `Snapshot::messages` instead
  would put tool results — whole file bodies, where the live session showed a one-line
  summary — on the screen.
- A `Said::Tool` line says only that a call happened and what it was about. **The record
  does not store what came of it**, so the client must not render a result or a status
  beside a replayed tool line. Live turns get `tool.started`/`tool.finished` with a
  `note`; replayed ones do not, and inventing an outcome would be worse than the gap.
- **Composed messages carry a tag that identifies their origin.** A file somebody named
  arrives as `{"kind":"attached","path":"…"}`, a watch that fired as
  `{"kind":"watch","number":N,"path":"…"}`, a prompt a front end composed on its own account
  as `{"kind":"consolidation"}`, and a picture or a PDF `vet_content` let through as
  `{"kind":"vetted","reference":"…","media":"…"}`, the reference it was held under and its media
  type. All four are user-role messages in the request, because that is how a file reaches a
  planner, and none is a prompt: the client writes its own row from the tag
  and whatever fields come with it. The text is withheld rather than merely unused. The words of
  an attached message are a line the agent wrote followed by **the file's own bytes**, so a client
  that read them back to decide what to draw would let whoever wrote that file choose which row it
  appears as, the interface's own rows included; and the words of a composed prompt are wording a
  front end chose, so a client matching on them would draw that row over any prompt anybody typed
  the same sentence into. Rule 1 of §6, applied where it matters most.
- A board action appears as `{"kind":"board_action","action":"release","text":"Resumed ready tasks"}`
  or `{"kind":"board_action","action":"retry","id":"check","text":"Retried check"}`.
  Its display label also appears in rewind history. The report instruction stays in
  the model conversation. Board actions have no fork ordinal, even if the next typed
  prompt matches the display label.
- `prompt` appears on a `user` entry and no other, and is which of the user's messages it is:
  the coordinate `session.fork` cuts on. **A client must not count this for itself.** A count
  over the rows a transcript calls prompts is a second copy of a rule this side already applies,
  and it agrees only for as long as nobody adds a kind of user message the client is not told
  about: a turn nudged for spending its tool budget adds one mid-turn and no event reports it.
  `session.fork` checks the prompt's text against the ordinal, so a count short by one is a
  refusal. A prompt a client has just sent and has no `Said` for yet is numbered by `turn.done`.
- `context` is `Snapshot::context`, the word for what the conversation has met.
- `todos` and `audit` are keyed by turn number as strings, because JSON object keys are
  strings; the Rust side is a `BTreeMap<usize, _>`.
- `trust.known` is `false` when `Record::trust` is `None` (a record written before the
  map was kept) and no kept answer (§9) settles the directory. **Nothing recorded is not the
  same as nothing trusted**, and the client must ask (§9) rather than assume an empty map.
  Where a kept answer settles it, `known` is `true` and `rules` are the rule a yes writes.
- `remembered` and `keeping` are what §9 says of a kept answer. Both are `null` on a record
  that kept its map, which answers first.
- `branchNote` / `buildNote` are the existing `sessions::branch_note` and
  `sessions::build_note` outputs: a sentence, or `null` when there is nothing to say.

`session.open` does **not** start a turn. If the record has no saved trust map and no kept
answer settles the directory, it emits `trust.request`; the client must answer before sending
a turn.

#### `session.new`

```json
{ "id": 3, "method": "session.new", "params": { "directory": "/Users/me/repos/thing" } }
```

Returns `{ "session": "s2", "directory": "…", "branch": "main", "remembered": null,
"keeping": "…", "shownDirectory": "…", "shownKeeping": "…" }`, the last four as §9 has them. The `Record` is not written until the first
turn, matching `Session::begin` + `save`, so an opened-and-abandoned window leaves nothing
behind.

Errors with `not_a_directory` if the path is not one. Where there is no state directory the
session still opens and its turns run, and nothing is written (SESSION-28).

#### `session.delete`

```json
{ "id": 6, "method": "session.delete",
  "params": { "directory": "…", "id": "…" } }
```

```json
{ "id": 6, "ok": { "deleted": true } }
```

Removes a stored session from disk: its record and the trail beside it, and nothing else
(SESSION-30). `directory` and `id` are the ones `session.list` gave. A fork is a complete copy and
is unaffected.

- `no_such_session` if no record of that id is stored for that directory.
- `bad_request` if `id` is not shaped like a session name, and if the session is open in this
  bridge and idle: close it with `session.close` first.
- `turn_in_flight` while a turn is running in it.
- `internal` if a file could not be removed. The trail goes first, so the session still opens.

#### `session.purge`

```json
{ "id": 7, "method": "session.purge",
  "params": { "directory": "…", "dryRun": true } }
```

```json
{ "id": 7, "ok": {
  "delete": [ { "id": "1756300000-4711", "title": "fix the parser", "updated": 1756300100 } ],
  "held": [ "1756300200-4712" ] } }
```

```json
{ "id": 8, "method": "session.purge",
  "params": { "directory": "…", "ids": [ "1756300000-4711" ] } }
```

```json
{ "id": 8, "ok": { "deleted": [ "1756300000-4711" ], "failed": [], "held": [] } }
```

Removes the records one project wrote, the way `session.delete` removes one (SESSION-30,
CLI-33). A
store is shared by every folder whose path flattens to the same name, so only records whose
directory is this one are counted. The directory is taken as named, not resolved, the way
`session.open` takes it, so a folder opened through a link is purged by that link's path. With `dryRun` it lists them and deletes nothing: `delete` is
what would go, newest first, and `held` is what is kept because a session of this bridge has it
open or a background job is running in it. A held id the caller has open is deleted once the
caller closes it.

Without `dryRun`, `ids` is required and only the listed records among them are touched. `deleted`
is what went, `failed` what could not be removed, and `held` the named ids kept.

- `not_a_directory` if the path is not one.
- `bad_request` without `ids` (checked first), and while a session of this project is open in this bridge and
  idle in a way that keeps the store busy.
- `turn_in_flight` while a turn is running in a session of this project.

#### `session.import`

```json
{ "id": 9, "method": "session.import", "params": { "directory": "…" } }
```

```json
{ "id": 9, "ok": { "found": [
  { "sourceId": "4b0c5a6e-…", "id": "1759752001-…", "title": "fix the parser",
    "updated": 1759752002, "imported": false } ] } }
```

```json
{ "id": 10, "method": "session.import",
  "params": { "directory": "…", "ids": [ "4b0c5a6e-…" ] } }
```

```json
{ "id": 10, "ok": { "copied": [ "1759752001-…" ], "already": [], "failed": [] } }
```

Copies Claude Code's sessions for a folder into this store (SESSION-32). Without `ids` it lists
them and writes nothing; `imported` says a copy is already here, under `id`. With `ids`, each
must be a `sourceId` the listing gives, matched exactly; one that is not refuses the whole call
before anything is copied. A copy that is already here is reported in `already` and left alone.
`failed` holds `{ "sourceId", "message" }` for a copy that could not be written. `title` is the
first thing asked in that session, cut to 80 characters: another program's text, to be shown as
plain text.

- `not_a_directory` if the path is not one.
- `bad_request` if `ids` is not a list of names the listing gives.
- `no_home` if there is no home directory to read from, or no state directory to copy into.

#### `session.stats`

```json
{ "id": 11, "method": "session.stats", "params": { "directory": "/Users/me/repos/thing", "days": 7 } }
```

```json
{ "id": 11, "ok": {
  "directory": "/Users/me/repos/thing", "days": 7,
  "total": { "sessions": 3, "turns": 12, "tokens": 90000,
             "read": 70000, "written": 8000, "unsplit": 12000,
             "cacheRead": 52000, "cacheWritten": 6000, "hitRatePermille": 742, "hitRate": "74.2%" },
  "models": [
    { "model": "claude-opus-5-5", "service": "bedrock", "serviceWord": "bedrock",
      "sessions": 2, "turns": 10, "tokens": 88000, "read": 70000, "written": 8000, "unsplit": 10000,
      "cacheRead": 52000, "cacheWritten": 6000, "hitRatePermille": 742, "hitRate": "74.2%" },
    { "model": null, "service": null, "serviceWord": "unknown", "sessions": 1, "turns": 2, "tokens": 2000,
      "read": 0, "written": 0, "unsplit": 2000,
      "cacheRead": 0, "cacheWritten": 0, "hitRatePermille": null, "hitRate": "-" } ],
  "unreadable": 0,
  "withoutCache": { "sessions": 1, "silent": 0, "older": 1,
    "note": "1 session carries no cache figures and is left out of the hit rate. On a service that states none: 0. Naming no service, so possibly older than the cache figures: 1." },
  "cacheMisses": { "unstated": 0, "statedZero": 1, "causeNotDetermined": 1, "misses": 2,
    "uncachedTokens": 1600, "unexplainedMisses": 1, "unexplainedUncachedTokens": 600,
    "note": "Cause not determined for 1 of 2 misses (50.0%), 600 of 1600 uncached prompt tokens (37.5%)." } } }
```

Totals what the recorded sessions spent, as `bravebot stats --models` does (CLI-37), by calling
`bravebot_session::stats::totals`. Both params are optional. `directory` keeps the records whose
stored path is that directory, the way `--project <dir>` does; without it every project is
totalled. `days` keeps the sessions last written within that many days of 24 hours, the way
`--days` does. Both are sent back, `directory` resolved and cleaned of the characters a terminal
would act on, and `null` when not given.

`total` and each row of `models` carry `sessions`, `turns`, `tokens`, `read`, `written` and
`unsplit`, which is the tokens of sessions that kept no split, so `read + written + unsplit` is
`tokens`. They also carry `cacheRead` and `cacheWritten`, added over the sessions whose record
carries cache figures, and `hitRatePermille`, cache read over the tokens those sessions read in
tenths of a percent, `null` where they read nothing. `hitRate` is the same figure as `bravebot
stats` prints it, `-` where it is `null`. `models` comes from
`Totals::by_shown_model_and_service`, the grouping the terminal uses: a row is a model and the
service that answered it, names are cleaned and cut to 60 characters, names that read alike are one
row, and rows are ordered by tokens, then sessions, then name, then service. `model` is `null` for
the sessions whose record names no model, or a name with nothing left after cleaning; the client
labels it `unknown`. `service` is one of the record's fixed words `aichat`, `bedrock`, `gateway`,
`chatgpt` and `xai`, or `null` for a record that names none or names another word, and
`serviceWord` is the word the terminal shows for it, `unknown` for `null`. `unreadable` counts the entries under the
sessions directory that could not be read as a record; they add to no figure and are never named.
`withoutCache` counts the sessions that carry no cache figures, of those the ones that name a
service (`silent`) and the ones that name none (`older`), and `note` is the terminal's note on
them, `null` where there are none. The bridge words `hitRate`, `serviceWord` and `note` with the
same functions the command does, in the `en-US` catalog `bravebot-rpc` chose (LOCALE-7), and the
client lays them out without wording any of them again. No figure is
in money.

`cacheMisses` is over the total only. `unstated`, `statedZero` and `causeNotDetermined` count
requests by the fixed category of SESSION-41, `misses` is `statedZero + causeNotDetermined`,
`uncachedTokens` is the uncached prompt tokens of those misses, and `unexplainedMisses` and
`unexplainedUncachedTokens` are the cause-not-determined share of each. `note` is the sentence
`bravebot stats` prints on stderr, `null` where `misses` is 0. The counts are display-only. They
are classified per request when it is charged and are not read back to decide anything.

The method writes nothing, needs no open session, and answers the same under incognito, where no
session adds a record.

- `not_a_directory` if `directory` is not one.
- `bad_request` if `directory` is not a string, or `days` is not a whole number from 1 to
  9223372036854775807.

#### `session.fork`

```json
{ "id": 5, "method": "session.fork",
  "params": { "session": "s1", "prompt": 2, "text": "make it handle quotes" } }
```

```json
{ "id": 5, "ok": {
  "session": "s7", "id": "1756300000-4711", "directory": "…", "branch": "main",
  "said": [ { "kind": "user", "text": "…", "prompt": 0 }, { "kind": "attached", "path": "…" } ],
  "prefill": "make it handle quotes",
  "context": "trusted",
  "turns": 2,
  "todos": { "1": [ { "content": "…", "status": "done" } ] },
  "trust": { "known": true, "rules": [ { "path": "…", "integrity": "trusted" } ] },
  "parent": { "id": "…", "directory": "…", "title": "fix the parser", "prompt": 2 }
} }
```

Begins a session holding everything the parent said *before* one of its prompts. `prefill` is
that prompt, handed back rather than kept, because the point of forking is to ask it
differently: the front-end puts it in the composer and the person edits it.

- `prompt` is a **0-based ordinal over `Said::User`**, and not a turn number. It is the ordinal
  this side minted and sent, on the `Said` (§7.1) or on the `turn.done` that reported the
  prompt; a client echoes one back rather than arriving at one of its own. `text` is what that
  prompt said. Both are sent because they check each other: the ordinal says where to cut, and
  the text says the client is holding the conversation this cut is being asked of. They can
  disagree: a client working from a transcript the conversation has moved on from is the case.
  A mismatch is `bad_request`; a fork taken one prompt away from where somebody pointed is worse
  than one that did not happen.
- **A message composed rather than typed is not a prompt on either side.** It is tagged in the
  record and reported as `attached`, `watch`, `consolidation` or `vetted`, so neither the window nor
  the cut has to recognise one by its wording. That is what keeps the two counts aligned rather than
  approximately aligned: while an attachment was recognised by its first line, a file whose own
  first line read `Contents of x:` moved every later ordinal in the session, and one that did not
  read that way moved none.
- The ordinal is turned back into a message index by walking `archive ++ messages`, skipping
  anything tagged, and consuming the drawn prompts in order, matching on text. That is an
  **alignment, not a second copy of `recounted`'s rules**: those rules drop an untagged user
  message on what its text starts with, so a message whose text equals a prompt the transcript
  showed cannot have been one of the dropped ones. If a later build filters on something neither
  the tag nor the text carries, the walk runs out of matches and the fork is refused rather than
  cut somewhere else.
- **The cut is a well-formed request by construction.** It lands in front of a prompt, which is
  the same boundary compaction uses, so it cannot come between a call and its result; and
  `Conversation::with_system` answers any call left unanswered anyway. Nothing here re-implements
  tool-call pairing, and `crates/ui-bridge/src/fork.rs` pins both halves of that.
- A cut inside the archive takes the child's whole history out of it: `archive` empties into
  `messages`, since there is no longer a request for a compaction summary to stand in for. A cut
  after it keeps both, summary included.
- `measured` is reset to **0** — the figure described a conversation that no longer exists, and a
  child inheriting it would open by trying to compact a history it has not sent. `references` is
  carried, because it exists so a name is never handed out twice. `context` is carried verbatim
  and **never raised**: integrity is met over a session's whole life and no message records its
  own, so it cannot be recomputed for a prefix, and the only direction it may be wrong in is
  downwards.
- The **trust map, the vouched programs, and any extra open directories** are inherited
  from the parent's live state — the same person, the same directory, the same window,
  which is the argument `session.open` already makes for a resume. Extra directories are
  the other half of a grant a trust rule cannot express: an absolute path is refused
  unless its directory is open, whatever the map says. This front-end has no `/add-dir`,
  so a session begun here never opens any; they are still carried so a session begun in
  the terminal does not lose them when it is forked or saved here. It is worth naming
  what the rest of this inheritance gives up: a program vouched for *after* the cut is
  not in the child's history, and `TrustedPrograms` has no timeline to filter by. The
  alternative is asking the same person about the same command again, which is how people
  are taught to click through questions. `trust.known` is `false` when the parent was
  itself still holding the question and no kept answer settles the directory, and then the
  fork emits `trust.request` exactly as a new session does. `remembered` and `keeping` are
  as §9 has them.
- `turns` and `todos` are the parent's, cut to the same place: a turn's plan belongs to its turn.
  Tokens start at nothing, because that figure answers "what has this session cost me".
- The fork keeps the **title of the session it came from**, since its title is derived from the
  first thing said in the history it kept. A fork at the first prompt has kept nothing, so it is
  named by whatever is sent next, like any new session.
- **Nothing is written.** The `id` is real and reserved from here, but the record appears on the
  first turn, matching `session.new`: a fork opened and abandoned leaves no trace.
- Refused with `turn_in_flight` while the parent has a turn running. Not tidiness: a worker holds
  the session's state for the whole of its turn and dispatch is one thread, so a fork that waited
  for that lock would stop the bridge answering anything — including the question the turn is
  blocked on.
- Refused with `bad_request` for a session that has not been written down yet: it has no history
  to fork and no id to point back at.
- Session ids are `<second>-<pid>`, so two begun in the same second in one process are the same
  session as far as the store is concerned. Nothing else can reach that — every other way of
  starting one has a turn's worth of time in front of it — but two forks are two clicks. The
  bridge therefore waits a second out rather than handing back an id something else is holding.

**Lineage is not in the record.** `Record` has no field for a parent, and adding one is an
upstream change (§2); worse, `Handle::save` rebuilds the record wholesale, so a key written
beside it would be erased by the fork's first turn. The front-end keeps it instead, in a
`forks` key in `bravebot-ui.json` under `userData`, written by the main process **from this response** —
never from what the renderer asked for. That is the same promise the recents list makes: the
renderer can read the list and ask for something on it, and has no way to write to it.

#### `session.close`

```json
{ "id": 4, "method": "session.close", "params": { "session": "s2" } }
```

Releases the handle. If a turn is running it is cancelled first and any pending
confirmation is **refused** (§8.4). Returns `{}` once the worker has joined.

#### `session.rewind`

```json
{ "id": 5, "method": "session.rewind", "params": { "session": "s1", "steps": 1 } }
```

Puts the session back to where it stood `steps` turns ago, on disk and in the conversation
together, as the terminal's `/undo` and `/rewind` do (SESSION-19). Each file a rewound turn
wrote goes back to what it held before the earliest of them, and the conversation, turn count,
spend, task lists and audit trail go back with it. The answers given to the planner's questions
are forgotten, so a question the planner puts again is sent as an `ask.request`. Refused with `turn_in_flight` while a turn
runs, and with `bad_request` where the session holds fewer than `steps` points.

```json
{ "session": "s1", "turn": 3, "text": "rename the parser",
  "refused": ["src/locked.rs"], "gaps": ["command"],
  "said": [ … ], "context": "", "contextTokens": 0, "archived": 0, "todos": {},
  "trust": { "rules": [ … ] }, "rewind": [ … ] }
```

`turn` is the turn the session now stands before, and `text` is the prompt that began it.
`refused` names each path that did not go back. `gaps` names each kind of effect file backups
do not cover (`command`, `hook`, `scratch`, `language-server`, `desktop`, `backup-unavailable`,
`unknown`), so the window can say what may still differ. `said` and the fields after it are
`session.open`'s, read off the session as it now stands, so the window draws it again rather
than patching what it drew.

`rewind` is the list `turn.done` carries (§8.2), after the rewind.

### 7.2 Turns

#### `turn.send`

`messageId` is required: 1 to 64 ASCII letters, digits, `-` or `_`, new for each Send action within the session handle. A send without one, or with any other value, is refused with `bad_request` and starts no turn (RPCVIEW-10). A send under an id the session has recorded starts no turn: with the same parameters it is given the first answer again, and with others it is refused with `bad_request`. A refusal is recorded too, so a send after one needs a new id. A session records at most 4096 sends and refuses a new id past that (RPCVIEW-11).

The optional `model` parameter selects a model ID for this and subsequent turns on the
open session handle. Provider IDs remain qualified (for example,
`openrouter/anthropic/claude-haiku-4.5`). Omitting it or passing `null` retains the
handle's previous choice, or uses the configured default for a fresh handle.
The UI remembers explicit choices by durable session ID and resends them on reopening.

`models.list` takes no parameters and returns `{ models, defaultModel, warnings, warningCommands }`.
Each model contains `id`, `name`, `provider`, `premium`, and nullable `contextWindow`.
It also includes `capabilities`, an array of reported capability identifiers: `text`,
`vision`, `image-output`, `audio-input`, `audio-output`, `video`, `files`, `tools`,
`reasoning`, and `structured-output`. An empty array means no supported capabilities
were reported to the UI, rather than proof that the model lacks them.
Discovery uses configured backends; partial failures return warnings alongside available
models and the configured default. Each warning is one sentence, and `warningCommands` holds, in the same
order, the words of it that are a command to run, or `null` where it names none, so a client draws them as
code without reading the sentence for them. `session.new` and `session.open` include `model`
with the configured default, or `null` when configuration is unavailable.

```json
{ "id": 5, "method": "turn.send",
  "params": { "session": "s1", "prompt": "why does the parser drop trailing commas?",
              "messageId": "0b6f1c9e-3d2a-4f5e-9a71-2c4d8e6f0a13",
              "files": ["notes.md"], "dropped": ["/Users/me/briefing.md"],
              "attachments": ["/Users/me/Desktop/screenshot.png"],
              "images": [{ "media": "image/png", "data": "iVBORw0KGgo..." }] } }
```

Builds a `Workspace` over the session's project, then re-opens any extra directories the
record still lists. A workspace is built per turn and opens the project only, so those
paths have to be opened again here: the trust rules about them came back with the map,
and a rule about a directory nothing can open refuses every path under it for escaping
the workspace. One that has since moved or been deleted is left closed — the refusal it
causes is the one that was already happening, and this protocol has no way to say so
outside a turn.

Builds a `Task::new(prompt)`, applies `with_file` per entry of `files`,
`with_dropped_text` per entry of `dropped`, `with_attachment` per entry of `attachments`,
`with_image` per entry of `images`, and `with_home(home::directory())`.

The optional `composed` parameter says the client composed this prompt itself rather than
a person typing it, and takes exactly one word: `"consolidation"`, a turn sent to ask a bot
to bring its memory up to date. Omitting it or passing `null` says a person typed it, which is
the ordinary case. It records the tag §7.1 reports, so a transcript drawn from the record can
tell such a turn from a prompt without reading either one's words, and such a prompt is not one
of the places `session.fork` may cut. Any other value, `"attached"` and `"watch"` included, is
`bad_request`: those are the agent's own account of what a turn did, and a client able to claim
one could have a transcript draw a file's row around a line a person typed.

Both lists are optional and both default to empty. They differ in where a path may point
and in nothing else: `files` is workspace-relative and read inside the project, while
`dropped` may name anything on the disk — upstream calls it the read that is not confined
to the workspace, because a dropped path came from a gesture rather than from anything a
model said. Both are trusted for the same reason, both are vouched for by being named
(`policy.vouch_for_named_path`), and both land in the conversation as user messages reading
`Contents of <path>: …`, which means **they accumulate**: a file attached to every turn is a
copy of that file per turn. Each is recorded with the tag §7.1 describes, so a transcript
drawn from the record names the file without reading the body back to find out what it is.

A path that cannot be read as text ends the turn — `turn.error` with `kind: "workspace"` —
rather than being skipped. A caller that attaches a file it maintains has to make sure the
file is there immediately before the send, not once when it was first named.

Two more optional lists carry bytes rather than text, and both default to empty.

`attachments` is a list of absolute paths to pictures and PDFs a person dropped (DROP-10). Each
entry must name a regular file, with an extension the agent carries as bytes (`png`, `jpg`, `jpeg`,
`gif`, `webp`, `pdf`, in any case), no larger than 8 MiB
(`bravebot_agent::workspace::MAX_ATTACHMENT_BYTES`), except a `png`, `jpg` or `jpeg`, which may be as
large as 64 MiB (`bravebot_agent::workspace::MAX_SCALABLE_PICTURE_BYTES`) because the agent scales
one over 8 MiB or 2048 pixels down before it is sent (DROP-4). The bridge takes the media type from that
extension and never from the caller. The read is unconfined and the file is vouched for, as for
`dropped`, and the bytes go in the prompt's own message as a `data:` URL part.

`images` is a list of pictures a person pasted (PASTE-2), each `{ "media": string, "data": string }`.
`media` is one of `image/png`, `image/jpeg`, `image/gif` or `image/webp`, matched exactly, and the
bridge sends its own copy of the matching type (PASTE-3). `data` is the picture as standard base64,
at most 10 MiB once decoded (`bravebot_agent::turn::MAX_PASTED_IMAGE_BYTES`, the terminal's paste
cap) and not empty. The picture is not read from anywhere, so it takes no trust rule; it is recorded
in the audit trail and kept in the session record, so a reopened session still carries it
(PASTE-9).

In the message, dropped attachments come first and pasted pictures after them, as the terminal
sends them.

Either list is checked in full before a turn starts. Each of these refuses the send with
`bad_request`, and no turn starts:

- `attachments` that is not a list, or an entry that is not a string;
- an entry that is relative, names nothing, names a directory, has an extension not in the list
  above, or is larger than 8 MiB, whose message is the note `drops.classify` gives for one;
- `images` that is not a list, or an entry that is not an object with string `media` and `data`;
- a `media` outside the four types, `data` that is not standard base64, an empty picture, or a
  picture larger than 10 MiB.

`null` for either list is the same as leaving it out.

None of these lists may be named by a renderer in this app; see §9 and `src/main/sanitise.ts`. The
app's main process composes `files` itself from native-picker grants. The window names a file a
person dropped by an opaque grant id in its own `drops` list, which the main process turns into
`dropped` and `attachments` itself and never forwards (DROP-12). It names a picture a person pasted
by an opaque grant id in its own `pastes` list, which the main process turns into `images` from the
bytes it read off the clipboard, as `image/png`, and never forwards (PASTE-11).

Unless `composed` is set, the bridge adds to `files` every name `prompt` gives with `@`, read with
the terminal's rule (NAME-6): each word starting with `@`, without the `@`, except a bare `@` and a
name ending in `/`. Each is surveyed first by the read the turn makes of a named file: inside the
workspace, present, not a directory, and text by the agent's binary test. A name that fails is a
`bad_request` naming it (`@<name> is not a file in this project. …` or
`@<name> is not a text file, so it cannot be sent. …`), and no turn starts. A prompt with
`composed` set names no file.

Spawns the worker thread and calls `turn::resume` with an
RPC `Confirmer`, an RPC `Reporter`, and a `Trail` sink — the same call shape as
the upstream TUI, differing only in where the three handles send.

Returns immediately: `{ "turn": 5, "target": 12 }`, the turn number within the session and the target a `turn.cancel` names to stop it. Progress
arrives as events; completion as `turn.done` or `turn.error`.

The prompt is appended to `~/.bravebot/history` (via `store::append_history`), so
recall works across both front-ends, and it names the session if the session has no name yet.

`recall` (optional, default `true`) governs both. A front-end that sends a turn **on its own
account** rather than on a person's — the window asking a bot to bring its memory up to date after
a compaction, say — sets it `false`, and the prompt then joins neither the history nor the title.
Recall is for what somebody typed: boilerplate one front-end wrote would otherwise turn up under
the up-arrow in the other, and a conversation would be named after the one thing nobody in it
asked. Anything that is not a boolean reads as the default, so a caller that has never heard of it
keeps the behaviour it had.

**One turn at a time per session.** A second `turn.send` on a session with a turn in
flight errors `turn_in_flight`. Different sessions run concurrently.

#### `turn.lookup`

```json
{ "id": 7, "method": "turn.lookup", "params": { "session": "s1", "messageId": "0b6f1c9e-3d2a-4f5e-9a71-2c4d8e6f0a13" } }
```

Says what the session answered the `turn.send` with that id: `{ "state": "accepted", "turn": 5, "target": 12 }`, `{ "state": "refused", "error": { "code": "turn_in_flight", "message": "..." } }`, or `{ "state": "not_received" }`. It does not depend on the view's rows, and it says whether a turn started, not how it ended. An unknown handle, which is what a session closed or a bridge restarted leaves, is refused with `no_such_session`; a client takes that as unknown, not as not sent (RPCVIEW-11).

#### `turn.cancel`

```json
{ "id": 6, "method": "turn.cancel", "params": { "session": "s1", "target": 12 } }
```

`target` is optional and names what the cancel is for: the `target` that `turn.send` or
`manifest.run` returned, which the session view also carries. Absent, the cancel stops whatever is
running and returns `{}`, as it always has. Present, it stops that turn or run and no other. It
returns `{ "cancelled": true }` for the running one, and `{ "cancelled": false }` when the named
one is not running or has ended, in which case nothing is stopped, the watches included. A
`target` that is not a number is refused with `bad_request`, as is a `turn` parameter, which a cancel would otherwise ignore and so stop whatever is running. A target is never handed out twice,
unlike a turn number, which repeats after `session.rewind`, so a cancel that arrives late cannot
stop what came after. A target is unique within one bridge process, so a restarted bridge counts again. A client that holds a target should send it.

Calls `Cancel::cancel()` on that turn's token, a fresh token per turn, never reused, matching the
upstream cancellation model. The turn ends with `turn.error` / `Cancelled` when the engine
notices. Cancelling when nothing is running is not an error.

A pending confirmation checks cancellation at most every 50 ms and resolves to refusal.
No approval is sent, and no additional client reply is required. Cancellation also
covers the race where the question is registered just after the stop request.

#### Team board

Only the local desktop can call these methods. Each call names the open `session`.
`boardId` and `sequence` come from the latest complete board view in §8. A stale view
cannot change a target or select a task. Refresh with `board.get` after a refusal.

| Method | Additional params | Result |
| --- | --- | --- |
| `board.get` | none | `{ board }`, with null for an empty board |
| `board.setTarget` | `boardId, sequence, target, runReady, model?` | `{ board, started, persisted }` |
| `board.previewRetry` | `boardId, sequence, id` | `{ preview, id, status, previous, affected }` |
| `board.cancelRetry` | `preview` | `{ started: false }` |
| `board.confirmRetry` | `preview, model?` | `{ board, started: true }` |

For requests that start a turn, `model` is the optional model ID from the picker.
The normal send path validates this selection and falls back to the session model
or configured default when omitted. A bot's pinned model takes precedence. The
bridge resolves the bot from the open chat or the stored bot conversation and its
directory. Renderer-supplied addresses, definitions and prompts have no effect.

The integer `target` ranges from 0 through 64. Zero holds new starts while current
work finishes. A running swarm receives the target immediately. Set `runReady` to
true only to authorize a new turn in an idle session with ready tasks and a positive
target. A mismatch with the current state refuses the request. Other idle edits save
the target without starting a turn. For idle changes, `persisted` is true when the
checkpoint reached disk. If false, the target still applies to the open session.
During a running turn this field is null since the worker handles the next save.
An idle release publishes its saved board before `turn.started`. The client applies
both the reply and events through the same sequence check. An idle request that
detects a changed swarm setting or delegate ceiling publishes a fresh board even
when it refuses the requested action.

A retry preview lists earlier attempt statuses in `previous` and the IDs of dependent
tasks that could run in `affected`. The opaque `preview` string identifies one selection
in that idle session. Choosing another, changing the target, starting a turn, rewinding
or closing the session retires it. Confirmation consumes it and rechecks eligibility.
The driver supplies the prompt and task definitions. Both operator turns use the
session's normal permissions, cancellation and turn events, and finish with a report
that offers the planner no tools.

#### `turn.interject`

```json
{ "id": 7, "method": "turn.interject", "params": { "session": "s1", "prompt": "no, the other one", "target": 12 } }
→ { "accepted": true }
```

Sends words into the turn that is running, for the planner to read at the turn's next round
boundary, after the round's calls have run (INPUT-10, INPUT-46). The words are the person's own,
read under the routing the turn began with, and carry no file. A marker in `prompt` stands for a
dropped file or a pasted picture: optional `files` (a list of `{ "marker", "name" }`) and `pictures`
(a list of markers) say which, and the bridge writes a file as its name and a picture as a sentence
saying it cannot be shown, as the terminal does (DROP-8). A malformed list is `bad_request`.
`target` is optional and names the turn as in `turn.cancel`; absent, the
line is for whatever is running.

`accepted` is `true` when a running turn took it in, and `false` when nothing is running, the turn is
being stopped, the target names something else, or the work is a manifest run, which asks nothing
between rounds. A `false` means nobody will read the line, and the caller makes a turn of it. A
`true` is not a promise: a turn that answers without another round ends with the line unread. The
`turn.interjected` event says when the planner was given one, and lines are read in the order
they were sent. A blank `prompt` is `bad_request`, and a session with a session view is refused with
`bad_request`.

#### `session.enhance`

```json
{ "id": 8, "method": "session.enhance", "params": { "session": "s1", "draft": "add retries to the fetch", "model": null } }
→ { "started": true }
```

Asks the session's model to rewrite `draft` to be more specific, and returns before it has answered
(INPUT-50). The request is the one the terminal's Ctrl-P makes: the draft behind the driver's
instruction, over the exchange as it stands, with no tools. Nothing is sent to a turn and the
conversation is not changed; what the request cost is charged to the session. The answer arrives as
an `enhance.done` event. An empty draft, one over 4000 characters, a turn that is running, and a
session that has not answered the trust question are refused with `bad_request` or `turn_in_flight`.
`session.enhance.cancel` (`{ "session" }`) stops a request that is out and answers `{}` whether or
not one was.

#### `session.recap`

```json
{ "id": 9, "method": "session.recap", "params": { "session": "s1", "model": null } }
→ { "started": true }
```

Asks the session's model to recap the exchange, and returns before it has answered (CMD-16). The
request is the one the terminal's `/recap` makes, over the exchange as it stands, with no tools, and
its answer is cut to 400 characters. The conversation is not changed. The answer is kept as an
aside in the session's record, labelled `/recap`, its cost is charged to the session, and it arrives
as an `aside.done` event. A turn that is running is refused with `turn_in_flight`, since `/recap`
waits for it, and a second question while one is out is refused with `bad_request`. The asides a
record kept come back as `asides` (`[{ question, answer, kept }]`, `answer` null where the record
did not keep it) when the session is opened. `session.aside.cancel` (`{ "session" }`) stops a
question that is out and answers `{}` whether or not one was.

#### `session.btw`

```json
{ "id": 9, "method": "session.btw", "params": { "session": "s1", "question": "why does it retry", "model": null } }
→ { "started": true, "besideTurn": false }
```

Asks the session's model the person's `/btw` question over the exchange as it stands, with no
tools, and returns before it has answered (CMD-8). The conversation is not changed. The answer is
kept as an aside in the session's record under the question, its cost is charged to the session, and
it arrives as an `aside.done` event with `recap` false. An empty question is refused with
`bad_request`, as is a second question while one is out, a `/recap` included.
`session.aside.cancel` stops it.

What was staged on the line goes with the question (CMD-5), under the names `turn.send` uses:
`images` for pictures pasted, `attachments` for absolute paths of pictures and PDFs dropped, read
before the request under a policy of their own (DROP-4), and `files`, `{ marker, name }` pairs that
put a dropped text file back into the question as its name. A non-empty `dropped` is refused with
`bad_request`, because on a `/btw` line a text file is its name. While a turn runs, a non-empty
`attachments` is refused with `bad_request` in the terminal's words; pasted pictures still go.

While a turn runs, the question is asked over the exchange the turn sent at its latest request,
under the turn's own file decisions, and the answer is `besideTurn: true`. It is refused with
`bad_request` before the turn has sent anything. `turn.cancel` stops it with the turn, and its
`aside.done` is `stopped`. Its `aside.done` arrives as soon as it is answered, even while the turn
still runs. The row is kept and the record written again once the turn has ended.

#### `mentions.offer`

```json
{ "id": 7, "method": "mentions.offer", "params": { "session": "s1", "line": "Summarise @src/ma", "cursor": 0 } }
→ { "typed": "src/ma", "entries": [{ "path": "src/main.rs", "directory": false }], "completes": true }
```

What the message box offers for a half-typed `@` name (NAME-4, NAME-5, NAME-9), from the
`bravebot-mentions` crate the terminal uses, against the session's project. `typed` is what
follows the `@` of the line's last word while it is still being typed, or `null`, which closes
the list. `entries` is one directory of the project: directories first, narrowed by the prefix,
at most 40, version-control, build and dependency directories left out, and nothing for `..` or
an absolute path. `completes` is whether Enter with the cursor on row `cursor` (default 0)
completes the name rather than sending the line (NAME-7). Names and kinds only; no file is read.

#### `mentions.named`

```json
{ "id": 8, "method": "mentions.named", "params": { "session": "s1", "prompt": "Summarise @README.md" } }
→ { "files": ["README.md"] }
```

The files a prompt names with `@`, surveyed as `turn.send` surveys them, or the same
`bad_request` that `turn.send` would answer. For drawing the **Read** rows before a send and
refusing it early; `turn.send` reads the prompt again, and that is the check that decides.

#### `mentions.take`

```json
{ "id": 9, "method": "mentions.take", "params": { "session": "s1", "draft": "Summarise @src/ma now", "caret": 17,
  "pick": { "kind": "reference", "path": "src/main.rs", "directory": false } } }
→ { "draft": "Summarise @src/main.rs now", "caret": 23 }
{ "id": 10, "method": "mentions.take", "params": { "session": "s1", "draft": "ask @rev", "caret": 8,
  "pick": { "kind": "definition", "marker": "[@reviewer]", "earlier": null } } }
→ { "draft": "ask [@reviewer] ", "caret": 16 }
```

The draft after a picked row is written into it (NAME-14), from the `bravebot-mentions` splice the
terminal uses, so the window writes nothing into the draft itself. `caret` is in UTF-16 units, as
the text box counts, and so is the answer's. The word that ends at `caret` replaces the `@` word:
a `reference` pick writes `@` and `path` escaped as `written` is, a file or session with the space
that closes it and a directory (`directory: true`) with the caret directly after its `/`; a
`definition` pick writes `marker` and a space, and removes the marker `earlier` from the draft
where it stands. The text after the caret is kept byte for byte, with one space between it and the
word where it does not start with whitespace.

The answer is `null` where nothing may be taken: `caret` is past the draft or between the two
units of a surrogate pair, the text before it does not end in a word beginning with `@`, or the
pick is malformed, has an empty `path` or `marker`, holds a line break or a NUL, or is over 4096
bytes. A missing `draft`, `caret` or `session` is `bad_request`. The pick is not checked against
`mentions.offer`: it is written into the person's own draft and no effect follows from it.

#### `drops.classify`

```json
{ "id": 9, "method": "drops.classify", "params": { "files": [
  { "path": "/Users/me/Desktop/shot.png", "bytes": 48213 },
  { "path": "/Users/me/notes.md", "bytes": 912 },
  { "path": "/Users/me/app.dmg", "bytes": 81920000 },
  { "path": "/Users/me/Desktop/scan.pdf", "bytes": 9437184 }
] } }
→ { "files": [
  { "kind": "image", "noun": "Image" },
  { "kind": "text", "noun": "File" },
  null,
  { "note": "scan.pdf is 9.0 MB, and an attachment carries at most 8.0 MB" }
] }
```

What each dropped file is (DROP-4, DROP-12), from the rules the terminal stages a drop by
(`bravebot_filetype::by_name`) and the agent's attachment cap, one entry per file in the order
given. `bytes` is the size the caller found on disk. `kind` is `image`, `pdf` or `text`; `noun` is
the word the file's marker uses, sent to the model as it stands. `null` in place of an entry is a
type nothing takes, whose path the window writes out as text. `{ "note" }` is a picture or PDF
larger than the agent carries: the window leaves it out and shows the note as it stands. Text has
no cap. At most 100 files; anything other than a list of objects with a string `path` and a whole
`bytes` is `bad_request`. No file is opened. The app's main process calls it when it stages a
drop, and the renderer cannot.

A note is built from the terminal's catalogs (`bravebot_i18n::sizes`), in `en-US` whatever the
machine's language, because the desktop window is in English only. `bravebot-rpc` chooses that
locale when it starts (LOCALE-7); the terminal keeps choosing from the environment.

#### `pastes.check`

```json
{ "id": 10, "method": "pastes.check", "params": { "bytes": 482113 } }
→ { "ok": true, "media": "image/png", "noun": "Image" }

{ "id": 11, "method": "pastes.check", "params": { "bytes": 20971520 } }
→ { "ok": false, "note": "that picture is 20.0 MB, and a paste carries at most 10.0 MB" }
```

Whether a pasted picture of `bytes` may be staged (PASTE-11), held to the cap `turn.send` holds
`images` to and the terminal's clipboard reader stages by. When it fits, `media` is the type a
picture re-encoded as PNG is named by in `images` and `noun` is the word its marker uses. When it
does not, `note` is the terminal's note for it, in `en-US` as `drops.classify`'s notes are, and the
window shows it as it stands. `bytes` that is not a whole number is `bad_request`. The app's main
process calls it when it stages a paste, once for the picture as it came off the clipboard and
again once it is re-encoded, and the renderer cannot.

#### `pastes.scale`

```json
{ "id": 14, "method": "pastes.scale", "params": { "data": "iVBORw0KGgo…" } }
→ { "ok": true, "media": "image/png", "noun": "Image", "data": "iVBORw0KGgo…", "bytes": 1843201 }

{ "id": 15, "method": "pastes.scale", "params": { "data": "iVBORw0KGgo…" } }
→ { "ok": false, "note": "that picture is 23.1 MB, and a paste carries at most 10.0 MB" }
```

A pasted picture over the cap `pastes.check` holds a paste to, scaled down the way the terminal
scales one (PASTE-6). `data` is the picture as it came off the clipboard, as standard base64. The
bridge calls `bravebot_agent::picture::pasted_within_cap`, the function the terminal's clipboard
reader calls: the picture is decoded within the agent's decode limits, scaled so its longest side
is at most 2048 pixels and re-encoded as PNG. When the result is within the cap the answer is
`ok: true` with `media` and `noun` as `pastes.check` gives them, `data` the scaled PNG as standard
base64 and `bytes` its length. When the picture will not decode or is still over the cap, `note` is
the terminal's note at the size the picture was pasted at, in `en-US`. Data that would decode to
more than 64 MiB (`MAX_SCALABLE_PICTURE_BYTES`, the ceiling a dropped picture is read to) is
answered with that note without being decoded. `data` that is missing, not a string, not base64 or
empty is `bad_request`. It is for clipboard bytes that `pastes.check` says are over the cap.

#### `pastes.clean`

```json
{ "id": 12, "method": "pastes.clean", "params": { "text": "see​ this" } }
→ { "text": "see this", "removed": 1, "note": "removed 1 invisible character from that paste" }

{ "id": 13, "method": "pastes.clean", "params": { "text": "see this" } }
→ { "text": "see this", "removed": 0 }
```

A text paste with the characters a terminal draws as nothing removed (PASTE-10), by the same
function the terminal uses (`bravebot_core::invisible::without_invisible`). `removed` is how many
were taken out. `note` is present only when `removed` is above zero, and is the terminal's note, in
`en-US` as `pastes.check`'s note is. `text` that is not a string is `bad_request`.

#### `confirm.reply`

```json
{ "id": 7, "method": "confirm.reply",
  "params": { "session": "s1", "request": 3, "decision": "approve" } }
```

See §8. Returns `{}`. An unknown or already-answered `request` errors
`no_such_request` and changes nothing — an approval is single-use and cannot be replayed.

#### Other decision replies

`run.reply`, `output.reply`, `vouch.reply`, `fetch.reply`, `server.reply`,
`manifest.reply`, `exposure.reply`, `mcp-server.reply`, `mcp-tools.reply`, `mcp-call.reply`,
`mcp-move.reply`, `host.reply`, `path.reply`, `plugin-hook.reply` and `ask.reply` all require `session` and `request`, and
must match the pending question's kind as well as its ID. `run.reply` accepts `decision` and `remember`; only an approval with literal
`remember: true` records a command grant. Output, vouch, fetch, server, manifest and
exposure replies accept `decision`. A fetch reply has no `remember`: an approval covers the one URL it was given
for. A server reply has none either: an approval lasts as long as the session does.
`mcp-server.reply` and `mcp-call.reply` accept `decision` and `remember`, read as a run's are:
`remember: true` with an approval is the third answer, every future server in this project for
the first and no more questions about this tool in this project for the second. `mcp-tools.reply`,
`mcp-move.reply`, `host.reply`, `path.reply` and `plugin-hook.reply` accept `decision`.
`ask.reply` accepts an `answers` array, whose entries contain `typed` text or `chosen`
indices; unreadable entries decline. Choices are fitted to the question before use. The entries
answer the `prompts` of the request by position. A question the person answered earlier in the
session is not in `prompts`, and a series whose questions are all settled sends no `ask.request`
([ASK-8](../../docs/specs/tools/ask-user.md#ASK-8)). A question left without an answer is not
remembered as declined.

#### Permissions

`permissions.list` takes `session` and returns `paths`, `commands` and `remembered`, the
kept answer about the session's directory as §9 has it, read when the list is asked for. Each
`paths` entry is `{ path, shownPath, integrity }`: a client draws `shownPath` and revokes with `path`,
and tells the project root by an empty `path`. Both also carry `rulesQuestion`, `folderQuestion`,
`foldersRefused` and `folders` as §9.1 has them, so a client whose reply was refused with
`no_such_request` can read which question, if any, is out now.
Each `commands` entry is `{ program, startedAs, args, directory, shownDirectory, display }`.
`directory` is the tree the command was vouched in, as held, and is null where the tree has no
text spelling. `shownDirectory` is the same tree spelled for the screen as `/status` spells it,
by the one function `bravebot_agent::confirm::shown_tree` (`.` for the workspace root, relative to
it inside it, absolute elsewhere, a byte that is not text written `\xNN`), without the `~` for the
home directory that `/status` adds, and is only drawn. Two entries for one command
in two trees are two grants, so a client keys rows on all four of `program`, `startedAs`, `args`
and `directory`.
`permissions.revoke` takes `session` plus either `kind: "path"` and `path`,
`kind: "command"` and `command: { program, startedAs, args, directory }`, or
`kind: "remembered"`, which removes every answer kept about the directory so the next session
there is asked, and leaves this session's map as it is. It returns the updated lists, and refuses
`kind: "remembered"` with `bad_request` where nothing is kept. It also refuses `kind: "command"`
with `bad_request` when `directory` is not a string or names a tree the session holds no such
entry in, and then removes nothing; it removes only the entry held in that tree.
`permissions.check` takes `session`, `family` and `words` and says which rule decides a call, as
`bravebot permissions check` does ([CLI-30](../../docs/specs/cli.md#CLI-30)). `family` is one of
`Read`, `Edit`, `Bash`, `WebFetch`, `WebSearch` or `Mcp`, and `words` is an array of strings: one
path for `Read` and `Edit`, the program and its arguments for `Bash`, one host or URL for
`WebFetch` (a URL is read as its host), none for `WebSearch`, and one `server:tool` for `Mcp`.
It matches the call against the rules the session holds, read when it opened (PERM-12), not the
files as they are now, and reads, writes, grants and revokes nothing. It returns
`{ decision, rule, shownRule, file, shownFile, granted, reason, notInForce }`:
- `decision` is `deny`, `ask` or `allow` for the first rule that matches in that order, `none`
  where no rule matches, or `shortName` where the command reads an 8.3 short name and is refused
  before any rule is read (PERM-5).
- `rule` is the deciding rule as its file spelled it, and `file` the file that wrote it. Both are
  null unless a rule decides, and `file` is also null where no file is known for the rule.
- `granted` is true where the rule is a checkout's `allow` rule the person granted (PERM-15);
  `file` is then the checkout's settings file. It is false otherwise.
- `reason` is the person's reason for the rule, where their own file gave one, already spelled
  as text, or null.
- `notInForce` is `{ rule, shownRule, file, shownFile }` for a checkout `allow` rule nobody
  granted that would have allowed the call, or null. It is always null where the decision is
  `deny` or `ask`.

`shownRule` and `shownFile` are `rule` and `file` spelled by `bravebot_agent::confirm::shown_text`
and `shown_path` (PROMPT-1); a client draws those. It refuses with `bad_request` when `family` is
not one of the six, `words` is not an array of strings, or the words do not fit the family, such
as an `Mcp` target with no `:` or `WebSearch` with any words. These methods refuse with
`turn_in_flight` while the session is running. Revocation can reduce existing grants;
it cannot add trust.

**Known cost.** A command vouched for in a tree with no text spelling is listed with `directory`
null, and no `permissions.revoke` can name it, so the window disables its Revoke button and draws
a reason beside it. Another client has no way to name it either; it stays in the list until the
session record is edited. The alternative is to match a rendering of the tree, which would let a
revoke for one tree remove the entry for another that renders alike
([RUN-9](../../docs/specs/tools/run.md#RUN-9)).

#### Memories

`memory.list` takes `session` and returns `{ memories, left }`, the listing the terminal's
`/memory` draws ([MEMORY-12](../../docs/specs/definition-memory.md#MEMORY-12)), from the same
function, `bravebot_agent::agents::memories_with_left`. The definitions are resolved as a turn
starting now resolves them, and the map is the session's with the untrusted-memory record applied.
No memory file is read.
- Each `memories` entry is `{ name, path, standing, recorded }` for a definition that keeps a
  memory. `path` is absolute, under the resolved working directory, spelled as `permissions.list`
  spells a path, with no `~` for the home directory.
- `standing` is `withheld` where the map does not trust the path, whatever is on disk; `notRead`
  where the path is trusted and is a link, is reached through one or is not a file; `empty` where
  it is trusted and nothing is there; and `kept` where it is trusted and a file is there.
- `recorded` is true where the record of memories a write left untrusted names the path, which is
  then the reason a `withheld` memory is withheld.
- `left` names the definitions that keep no memory because the working directory is the home
  directory, so their memory would be under the state directory.

It refuses with `no_such_session` for an unknown handle, and with `turn_in_flight` while a turn
holds the session's state. It reads, writes, grants and revokes nothing. A client of the host may
not call it.

### 7.3 Trust and diagnostics

#### Connectors

The MCP servers a person declares, approves and turns on from the window (SERVERS-3). Each method
except `connectors.preview` returns what `connectors.list` returns.

- `connectors.list` takes nothing and returns `{ home, state, writable, unavailable, connectors }`.
  `home` is the person's home directory, which a `~/` in the window's catalog stands for. Each
  connector carries `alias`, `transport`, `command` or `url`, `variables` (`{ name, stored }`; a
  stored value is never sent), `reads`, `directory`, `digest`, `approved`, `requested` (in the home
  settings file), `connected` (both), `changed` and `refused`, or `alias` and `problem` for a
  declaration that cannot be used.
- `connectors.preview` takes a form, `{ alias, transport, url }` or `{ alias, transport, command,
  variables, directory }`, where a variable is `{ name, value }` to store a value, `{ name }` to
  read it from the environment at launch, or `{ name, keep: true }` to keep the value the existing
  declaration stores. It writes nothing, and returns the declaration drawn as above with
  `fingerprint` (the whole digest), `exists`, `same` and `fetching`.
- `connectors.connect` takes the same form and the `fingerprint` the person was shown, and
  `replace: true` to write over a different declaration of the same name. It declares, approves and
  requests the server in `~/.bravebot/settings.json`, and refuses with `bad_request` where the form
  no longer resolves to that fingerprint.
- `connectors.disconnect` takes `alias` and takes the request out of the home settings file,
  keeping the declaration and its approval. `connectors.remove` also deletes those.

#### Plugins

The plugins installed under `~/.bravebot/plugins`, managed from the window's settings
(docs/specs/plugins.md). The bridge refuses every `plugins.*` method to a host client. With no
state directory each answers `no_home`. `ui/src/shared/plugins.ts` parses every answer and event
below, and refuses a payload of the wrong shape whole.

- `plugins.list` takes nothing and returns `{ state, writable, plugins }`. Each plugin is
  `{ name, version, source, requestedRef, commit, digest, enabled }` from its record, with
  `requestedRef` and `commit` null for a local source. Nothing is hashed (PLUGIN-9).
- `plugins.enable` and `plugins.disable` take `name` and set the record's `enabled`.
  `plugins.remove` takes `name` and deletes the plugin and its record. Each returns what
  `plugins.list` returns, asks nothing (PLUGIN-11), and refuses a bad or unknown name with
  `bad_request` and the sentence `/plugin` says.
- `plugins.add` takes `source`, an absolute path or a git URL with an optional `#ref`, and
  `plugins.update` takes `name`. Each returns `{ job }` at once and runs the shared install or
  update in the background, one job at a time. A relative path, and a second job while one runs,
  are refused with `bad_request`. In the app, `source` is what the person typed into the add form,
  or the folder the main process's native picker returned (`bravebot:plugins:choose-folder`, which
  calls `plugins.add` itself), so nothing in a transcript can name it (PLUGIN-1).
- Each question a job puts is a `plugins.question` event. `plugins.reply` takes
  `{ job, question, yes }` and answers it. Only `yes: true` with the number of the open question
  is a yes. A reply to another number, `plugins.cancel { job }`, the window closing and the bridge
  ending are each a no. A reply to a job that has ended answers `{}`.
- A job ends with one `plugins.ended` event.

#### `trust.reply`

```json
{ "id": 8, "method": "trust.reply",
  "params": { "session": "s1", "directory": "/Users/me/repos/thing", "trusted": true } }
```

Records the user's answer to the startup question into that session's `TrustStore`,
before the first `turn.send`. See §9. Returns `{ "trusted": true, "kept": true }`.

The question is answered once. A repeat, and a reply to a session that was never asked, is refused
with `no_such_request`, and the trust already given stands. The response also carries
`settingsRules`, and `rulesQuestion`, `folderQuestion` and `foldersRefused`, the questions the
answer made due (§9.1).

#### `rules.reply`

```json
{ "id": 9, "method": "rules.reply",
  "params": { "session": "s1", "request": 3, "granted": true } }
```

Answers the question `rules.request` put (§9.1). `granted` is a boolean, else `bad_request`. A
`request` that is not the question out in that session, including one already answered, is
refused with `no_such_request` and changes nothing. Returns
`{ granted, kept, settingsRules, folderQuestion }`: `kept` is `true` where the yes was written to
the grant record, and `false` for a no or a yes held for this session alone. `folderQuestion` is
the first folder question, the one `folder.request` now puts, or `null` where no directory is to
be asked about.

A yes is kept for later sessions in the directory wherever the question carried `keeping`, and
there is no separate field or call to ask for it. A no is never kept. `kept` is `true` when the
yes was written down, `false` when writing it failed (the answer is then a yes for this session
only, and the client says so, naming the file), and `null` when nothing was to be kept: a no, or
a question that carried no `keeping`.

#### `folder.reply`

```json
{ "id": 10, "method": "folder.reply",
  "params": { "session": "s1", "request": 4, "open": true } }
```

Answers the question `folder.request` put (§9.1). `open` is a boolean, else `bad_request`. A
`request` that is not the folder question out in that session, including one already answered, is
refused with `no_such_request` and changes nothing. Returns
`{ opened, folder, shownFolder, problem, folders, folderQuestion }`: `opened` is whether the
directory is now open, `folder` is the directory asked about, `problem` is `null` or the sentence
saying why a yes could not open it (it is then also added to `foldersRefused`), `folders` is every
folder the session holds open beside its project, and `folderQuestion` is the next folder question,
which `folder.request` now puts, or `null` where this was the last.

#### `doctor`

```json
{ "id": 9, "method": "doctor", "params": {} }
```

The app will otherwise fail opaquely on a machine with no credentials, which is the first
machine anyone will try it on.

**v1 shells out.** The checks live in `crates/cli/src/doctor.rs`, in a binary, so they cannot
be called as a library without an upstream change (§2.3). The bridge runs `bravebot doctor`,
captures stdout and stderr, and returns their combined text:

```json
{ "id": 9, "ok": { "structured": false, "text": "…", "exitCode": 0,
                   "found": true } }
```

`found: false` when no `bravebot` is on `PATH` — the app should say so plainly and stay
usable, since `doctor` is a diagnostic and nothing else depends on it. This is the one
place the bridge needs the CLI installed.

If the checks are ever exposed as a library upstream, this returns
`{ "structured": true, "checks": [ { "name": "…", "ok": true, "detail": "…" } ] }`
instead. The flag exists so the client can be written once against both.

#### `agent.info`

`{ "build": "…", "version": "0.1.0", "home": "/Users/me/.bravebot",
"configured": true, "defaultModel": "…" }`. `version` is the bridge package
version; `home` and `defaultModel` may be null. Sent as the
`agent.ready` event at startup and also available as a request. The event is sent once, and the
desktop app can start the agent before its page has a listener, so the page takes `build` and
`configured` from the `agent.info` answer it asks for at start as well as from the event.

#### `schedule.command`

```json
{ "id": 12, "method": "schedule.command", "params": { "session": "s1", "argument": "list" } }
→ { "lines": ["1  0 9 * * *  read  active"], "refused": false, "running": false }
```

Carries out `/schedule <argument>` for a line a person typed into the composer (CMD-1), with the code
`bravebot schedule` runs (SCHEDULE-8). The bridge cuts `argument` into words; a quote left open is
answered with `refused: true` and nothing is run. `lines` is what the command printed, then the
sentence of a refusal, then a notice, each with control characters pictured. `refused` is the
command's own outcome. The lines are for the transcript and are never sent to the model. `add` stores
read mode whatever mode the session is in.

`run-now` answers at once with `running: true` and one line saying the run started. The line the run
ends with arrives later as a `schedule.ran` event. While a turn runs, `list`, `pending` and
`history` are answered and every other form fails with `turn_in_flight` and runs nothing (CMD-8). An
unknown `session` is `no_such_session`.

### 7.4 Error codes

| code | meaning |
|---|---|
| `bad_request` | malformed envelope, unknown method, missing or ill-typed params |
| `no_such_session` | unknown session handle |
| `no_such_request` | unknown or already-answered confirmation id, or a repeated `trust.reply` |
| `turn_in_flight` | a turn is already running on that session |
| `board_stale` | refresh the board and review the latest state before acting again |
| `board_disabled` | swarm is disabled in this session |
| `board_question_pending` | answer the session's trust or project settings question first |
| `not_a_directory` | the path given to `session.new` is not a directory |
| `not_allowed` | the local host does not offer this method, parameter or session to this client ([local host](#local-host)) |
| `no_home` | `~/.bravebot` could not be located or created |
| `state_unusable` | a file in `~/.bravebot` exists and cannot be used, or another program holds its lock; `message` names the file |
| `config` | `Config::from_env` failed; `message` carries the detail |
| `agent_missing` | `turn.send` was refused because the agent picked for the chat no longer exists; `message` is the sentence to show (ADDRESS-3) |
| `agent_model_unusable` | `turn.send` was refused because the model of the chat's agent cannot be used; `message` is the sentence to show (ADDRESS-11) |
| `internal` | a bug; `message` is for a report, not for a user |

---

## 8. Events

Approval, progress and lifecycle events carry `session`, except for `agent.ready`.

| event | `data` | source |
|---|---|---|
| `agent.ready` | `{ build, version, home, configured, defaultModel }` | startup, no `session` |
| `turn.started` | `{ turn, mode, sandbox, boardAction? }` | Turn accepted. For a board action, `boardAction` is the same activity entry returned in history. |
| `session.mode` | `{ permissionMode, bypassReachable? }` | a running turn changed the session's mode, for example when a plan was approved (MODE-14), or a setting took bypass away (PERM-17) |
| `session.agent` | `{ definition, source, notice }` | a session that a person's pick, the record or the `agent` setting names a definition for took its first turn here, and the name was found, or the record's or setting's is gone (ADDRESS-3, ADDRESS-13). `source` is `chosen`, `recorded` or `setting`; `definition` and `source` are `null` where it is gone. `notice` is the text to show |
| `turn.interjected` | `{ prompt }` | the planner was given the oldest line sent with `turn.interject` |
| `enhance.done` | `{ status, text?, removed?, limit?, message? }` | what a `session.enhance` came back with: `ready` (`text`, and `removed` characters that draw as nothing taken out), `untrusted`, `unusable` (empty or past `limit` characters), `stopped`, or `failed` (`message`) |
| `aside.done` | `{ status, question, recap, answer?, kept?, message? }` | what a `session.btw` or `session.recap` came back with: `answered` (`answer`, and `kept`, whether the record keeps it), `stopped`, or `failed` (`message`). `question` is the row's label: the person's question, or `/recap` for a recap |
| `schedule.ran` | `{ lines, refused, running }`, as `schedule.command` answers | the end of a `/schedule run-now` started by `schedule.command`: the line saying how the run ended, never the run's captured result |
| `plugins.question` | `{ job, question, kind, listing }`, `question` numbered from 1 within the job, `kind` one of `host` (`listing` is `{ host, url }`), `install` (the install listing) or `update` (the update difference); every string the plugin wrote sits under an `untrusted` key and is drawn inside the untrusted margin | a `plugins.add` or `plugins.update` job asking the person (PLUGIN-3, PLUGIN-4, PLUGIN-9), no `session` |
| `plugins.ended` | `{ job, outcome, sentence, plugins }`, `outcome` one of `installed`, `updated`, `unchanged`, `declined`, `nobody`, `refused`, and `plugins` as `plugins.list` lists them | the end of a plugin job, no `session` |
| `phase` | `{ phase, retry }`, where `retry` is `{ attempt, in_ms, gives_up_in_ms }` while a failed request waits to be sent again and `null` otherwise | `Reporter::phase` |
| `composing` | `{ call }`, a verb word or `null` | `Reporter::composing`, **a delegate's dropped** |
| `thinking` | `{ text }`, the words that arrived since the last | `Reporter::thinking`, **a delegate's and an empty one dropped** |
| `narration` | `{ text }`, or `{ text, command }` | `Reporter::narration`, **empty ones dropped**; the bridge's own notices (a summary the ChatGPT account could not make, a move to the fallback model after it failed) carry `command`, the words of `text` that are a command to run, or `null` |
| `tool.started` | `Activity` | `Reporter::tool_started` |
| `tool.finished` | `Activity` | `Reporter::tool_finished` |
| `check.started` | `{ lines }` or `{ file }` | `Reporter::check_started` |
| `check.finished` | `{}` | `Reporter::check_finished` |
| `hook.started` | `{ moment, program }` | `Reporter::hook_started` |
| `hook.finished` | `{}` | `Reporter::hook_finished` |
| `board` | complete board view below, or `{ groups: [], sequence }` to clear | board status, dependency, acceptance and target changes (DELEGATE-53) |
| `agents` | `{ agents: [ { id, kind, task, state } ], started, working }`, `id` as the driver spells the number (`d1`, and it may repeat), `state` one of `working`, `finished`, `failed` | `Reporter::delegate_started` and `delegate_finished`, and the end of a turn or run with an agent still working; **nothing the delegate printed, its note and report dropped** (VIEW-35) |
| `landed` | `{ call, landing }`, `call` the id of the call whose result this places, the same as on its `tool.started`, or `null` where no dispatch made the line; a client with no row of that id drops it | `Reporter::landed` |
| `quarantined` | `Shown` | `Reporter::quarantined` |
| `todos` | `{ rows: [ { content, status } ] }` | `Reporter::todos` |
| `tokens` | `{ written }` | `Reporter::output_tokens`, **only when the figure changes** |
| `audit` | `{ at, turn, event }` | the `Sink`, via `audit::as_json` |
| `confirm.request` | see §8.1 | `Confirmer::confirm_write` |
| `run.request` | `{ request, stages, directory, shownDirectory, line, plan, writes, shownWrites, releasesPrivate, confinement, unconfined, unconfinedNote, notRememberedNote, vouches, summary }` | command approval |
| `output.request` | `{ request, command, reference, lines, hidden, hiddenNote, output, summary }` | admit command output |
| `vouch.request` | preview and label fields from `wire::vouch_request` | trust a quarantined path |
| `fetch.request` | `{ request, url, host, ambient, summary }` | fetch one URL; `host` is the agent's reading of `url` and is drawn as sent |
| `server.request` | `{ request, language, program, workspace, runsBuildTooling, summary }` | start a language server for the session |
| `manifest.request` | `{ request, task, title, steps }` | run a frozen plan; one line per step |
| `manifest.started` | `{ run, mode }` | a manifest run began; `run` counts runs in this open session |
| `manifest.done` | `{ run, reply, model, steps, clean, tokens, outputTokens, notices, attempt, record, trust }` | a run finished |
| `manifest.error` | `{ run, kind, message, category, attempts, status, account, accountMessage, accountCommand, stopped, declined, problem, attempt, record, notices }` | a run stopped |
| `exposure.request` | `{ request, path, shownPath, credentials, summary }` | let the planner read a file holding a credential |
| `mcp.starting` | `{ servers }` | a session's first turn or first plan run is starting the MCP servers its settings request |
| `mcp-server.request` | `{ request, alias, transport, command, url, program, variables, reads, directory, digest, requestedBy, changed, fetching }` | use an MCP server (SERVERS-4) |
| `mcp.started` | `{ servers, confined, notes }` | what started, and a line for each request that did not |
| `mcp-tools.request` | `{ request, alias, tools, refused, changed, vetting }` | offer a server's tools to the model (SERVERS-8) |
| `mcp-call.request` | `{ request, alias, tool, name, arguments, description, mayStand, askedForPrivateArguments, also }` | call a server's tool (SERVERS-7) |
| `mcp-move.request` | `{ request, alias, declared, destination, authority, mayRecord }` | a remote server's reply pointed elsewhere (SERVERS-11) |
| `host.request` | `{ request, hosts }` | let programs reach hosts `sandbox.network.allowedHosts` does not list (SANDBOX-24) |
| `path.request` | `{ request, shownPath, write, why }` | let programs reach a path outside the workspace for the session (SANDBOX-28) |
| `plugin-hook.request` | `{ request, plugin, moment, argv, records, hidden, hiddenNote }` | run a hook a plugin carries (HOOK-11) |
| `ask.request` | `{ request, prompts, closesWhenIdle, teamAcceptance? }` | user questions; `closesWhenIdle` is true only for the planner's own `ask_user` |
| `trust.request` | `{ directory, shownDirectory, keeping, shownKeeping, confinedLines }` | initial project trust; `keeping` as §9 |
| `rules.request` | `{ request, rules, grantedBefore, keeping, shownKeeping }` | grant the checkout's proposed `allow` rules, §9.1 |
| `folder.request` | `{ request, directory, shownDirectory, named, shownNamed, remaining }` | open a directory the checkout's settings name, §9.1 |
| `turn.done` | see §8.2 | `Ok(Outcome)` |
| `turn.error` | see §8.3 | `Err(TurnError)` |

A board view contains `{ boardId, sequence, target, limit, swarm, controls, groups }`.
Each session publishes full replacements. `sequence` increases within the open session
when a snapshot is published or the target changes. Discard an older view received
after a newer one. `boardId` is an opaque string, stable across appends and fresh on
replacement or restore. `target` is the requested concurrency (zero holds new starts).
`limit` is the delegate ceiling. `swarm` records the mode used for this view and
`controls` indicates support for operator actions, subject to live validation.
`session.new`, `session.open`, `session.fork`, `session.rewind` and `board.get` include
`board: null` in the absence of a board. A missing key indicates an older bridge.

Each group has `{ status, count, tasks }` in waiting, running, finished, failed and
stopped order. Each task exposes exactly the following fields.

| Field | Meaning |
| --- | --- |
| `id`, `dependencies` | Task ID and all direct dependency IDs, including finished prerequisites |
| `delegate`, `elapsedMillis`, `timingAvailable` | Delegate ID or null, elapsed time at observation and whether that timing is known |
| `waiting` | null, `"slot"` or `{ unfinished, blockedBy }` with direct prerequisite IDs and the subset leading to failure or stop |
| `previous`, `retryEligible` | Earlier statuses in order and whether the driver currently offers retry |
| `requiresAcceptance` | Protected work awaiting acceptance, including before prerequisites finish |

Titles, instructions, reports, messages, selection handles and credentials are omitted.
An `ask.request` for the driver's human checkpoint alone carries `teamAcceptance: true`.
While it is outstanding, the session's protected rows can reveal that specific `request`.
Forget the link on settlement or turn end. Use the same `ask.reply` as for other questions.
Only the explicit first choice accepts the producer and reviewer attempts shown. Typed
answers, a skip or a timeout keep the gate closed. A second choice records refusal.

`Activity` serialises as:

```json
{ "call": 7, "verb": "read", "target": "src/main.rs", "shownTarget": "src/main.rs", "shownFile": "src/main.rs",
  "why": "see the entry point", "note": "412 lines",
  "failed": false, "untrusted": false, "waitedSeconds": null,
  "changes": [ { "kind": "added", "text": "…" } ] }
```

`target` is what the call is about as the model named it, and `shownTarget` is the same text
spelled for a person where the call names a file (PROMPT-1): a name that is empty, is only
whitespace, ends in a space or holds a character that draws as nothing arrives quoted with each
such character made visible, and any other target arrives unchanged. A client draws `shownTarget`
and matches a call to its confirmation on `target`. `shownFile` is the name a list of files
draws: `shownTarget` of the target with the `ref:N(label):` a reference was drawn under and a
leading `./` taken off, so a file named two ways is one row and is spelled as the confirmation for
it is. It equals `shownTarget` where the call names no file.

`why` is the planner's own line on what the call is for, the same on `tool.started` and
`tool.finished`, and empty where it gave none. It is released for the screen and read by
nothing else, so a client draws it beside the call or not at all.

`call` is the id the engine gives a dispatch, taken from a counter and never from the call or the reply. It is the same on a call's `tool.started` and `tool.finished` and unique within the process, so a client pairs a finish with its start by `call` alone, never by `verb` or `target`, which can be content from outside. It is `null` on a line no dispatch made, which no finish ends.

For a team board request, `boardOperation` identifies the operation on the start and finish.
Its values are `status`, `write`, `append`, `emptyAppend` and `invalid`. A finish still uses
`failed` to report a refusal. Clients can group adjacent refusals of the same operation while
retaining every call ID. The field is optional for compatibility with earlier bridges.

`note: null` means the call is still running — that is what distinguishes an unfinished
line from one that finished with nothing to say, and the client must render the two
differently.

`waitedSeconds` is whole seconds this call spent at a model of its own, and `null` for a
call that asked none, which is nearly every call: only a confined check and a processor's
own round ask one. A client has no clock on a tool call, so without it a call that was slow
because a model was slow is indistinguishable from a slow program. A wait under a second
arrives as `0` and is not worth drawing.

`writtenText` is `{ "old": …, "new": … }`, the whole text of the file a write landed on and the text
it left (`old` is `null` for a file the write created). It is on a `tool.finished` only, only for a
write that landed, and is absent where the write failed, was refused or changed nothing, where the
file it replaced was not valid UTF-8 and where
either side is over 262144 bytes. It is released for the screen with `changes`, and is the whole
file where `changes` is the condensed hunks, so it is more than a terminal draws. A client that
draws a diff of the file draws it. The session view does not keep it in the row of the call, and
nothing is released to the model by it.

`output` is `{ "lines": […], "total": N }`, what a command printed: the lines the engine kept (at
most 2000, each cut to 400 characters, the last ones) and how many there were. It is on the
`tool.finished` of a call a command produced, for a failed command as well, and is absent for
every other call. It is released for the screen by the release that gives the terminal its lines
and is not what the model is told. The session view does not keep it in the row of the call.

`check.started` and `check.finished` bracket a confined check that runs *inside* a call
already reported, over `lines` of quarantined content, or over one `file` that is a
`"picture"` or a `"pdf"` and has no lines to count. The pair carries nothing else: not
a fragment of the content, not the verdict, not the checker's sentence. What it decided
reaches a person on the approval card and no model at all (`CHECK-9`). The end arrives
however the check ended, the backend failure that yields no verdict included, so a client
is never left saying a check is running because the backend was down. Drawn ahead of
`phase`, not instead of it: the round's phase does not change while a check runs, so it is
the one word here that is not what the session is waiting on, and it is what the client
goes back to saying once the check is over.

`Shown` serialises as:

```json
{ "origin": "https://example.com/page", "reach": "not_the_planner",
  "label": "(U,priv)", "labelAxes": { "integrity": "untrusted", "confidentiality": "private" },
  "preview": ["…"], "lines": 240 }
```

`labelAxes` is `label` with both axes named, read by the agent's `Label::named` and written by the
same function as an audit record's label, so a client draws a label without reading the short form
(SHARE-001). A word that names no label is sent as untrusted and private. `output.request`,
`vouch.request` and `vet.request` carry it beside `label`, as do a `confirm.request`'s `remark` and
each request's `vetting` (null where `vetting.label` is). `label` stays for search and for clients
that print it; draw from `labelAxes`.

`preview` is already trimmed by the kernel to 12 lines of at most 160 characters
(`turn.rs` `PREVIEW_LINES` / `PREVIEW_WIDTH`) and released for display and nothing else.
`lines` is the true total, so the client can say what it left out.

`audit` events stream **live**, as the sink receives them, in addition to being written to
`<id>.audit.jsonl` at the end of the turn by `append_audit`. The `at` stamp is the
event's own time, taken as it was emitted — not the time it was written down. A trail
whose events all share one second cannot say which came first.

### 8.1 `confirm.request`

```json
{ "event": "confirm.request", "session": "s1", "data": {
  "request": 3,
  "path": "src/parser.rs",
  "intent": "edit",
  "untrusted": false,
  "existing": true,
  "changes": [ { "kind": "kept", "text": "fn parse(" },
               { "kind": "removed", "text": "  let x = 1;" },
               { "kind": "added",   "text": "  let x = 2;" },
               { "kind": "elided",  "lines": 40 } ]
} }
```

- `path` is the name the planner wrote, and is what the decision is about. `shownPath` is the same
  name spelled for a person: a name that is empty, has a space at either end of it or of a
  directory in it, or holds a character that draws as nothing or as a blank cell (a zero-width
  character, a bidirectional control, a no-break space, the blank braille pattern) is quoted with
  each such character written out, and any other name is unchanged. A client
  draws `shownPath` and never `path`. `vouch.request` and `exposure.request` carry it the same way.
- `request` is agent-assigned and **single-use** for its pending question. IDs can
  recur in later turns; clients must discard pending questions when a turn ends.
- `changes` is `WriteRequest::diff()`, already condensed. The full `contents` is **not**
  sent: the whole point of the design is that a reviewer reads a few lines rather than
  spotting a difference in a whole file, and shipping the body to the renderer invites a
  client to show it instead.
- `existing` distinguishes create from overwrite without sending the old body.
- `added`, `removed` and `exact` describe the diff counts and whether it is exact.
- `untrusted: true` means the body came from somewhere nobody vouched for — a file the
  planner never read, returned by an isolated processor. The Rust doc comment is explicit
  that reviewing this is a different act from reviewing the model's own work and the
  screen must not make the two look alike. **The client must render it distinctly**, and
  a UI review should check this specifically.

### 8.2 `turn.done`

```json
{ "event": "turn.done", "session": "s1", "data": {
  "turn": 5,
  "reply": "The parser drops them in `skip_separators`…",
  "model": "claude-…", "service": "Brave", "sessionModel": true,
  "steps": 3, "clean": true, "tokens": 51234, "outputTokens": 812,
  "notices": ["loaded AGENTS.md"],
  "trust": { "rules": [ { "path": "…", "integrity": "untrusted" } ] },
  "id": "0f1c…", "archived": 0, "prompt": 4,
  "rewind": [ { "steps": 1, "turn": 5, "prompt": 4, "text": "…",
                "paths": ["src/parse.rs"], "gaps": [] } ]
} }
```

`sessionModel` is `Outcome::ran_on_the_sessions_model()`: false where an addressed definition's
model, a skill's model or the fallback model answered. `service` names the service the session's
model is sent to (`Brave`, `AWS Bedrock`, `ChatGPT`, `xAI`, or a gateway's display name), chosen
in the order the agent's backend picks one, and is `null` whenever `sessionModel` is false, since
the model that answered may be sent somewhere else.

`rewind` is every point the session can be put back to with `session.rewind`, newest first,
at most five. `steps` is the value that reaches it, `turn` is the turn it undoes, `prompt` is
that turn's prompt in the `Said.prompt` coordinate (`null` where the conversation no longer
holds it), `paths` is what the turn wrote over, and `gaps` is as on `session.rewind`.
`turn.error` and `session.open` carry the same list.

`prompt` is where this turn's prompt landed among the things the user said, the same
coordinate `Said.prompt` carries and the one `session.fork` cuts on. It is here because a
client cannot count it: the turn adds a user message for every file named in the prompt,
and another if it spends its tool budget, and a transcript draws none of those as a prompt.
`null` where the conversation does not hold the prompt, which is a prompt that cannot be
forked rather than one to guess a place for.

`reply` is `Outcome::reply_for_display()`, which was authorised inside the turn while the
policy was still open, so the release is in the audit trail. **Never send
`Outcome::reply`**, the `Labelled<String>`; the released string is the only one that may
leave.

`trust` is the map *after* the turn: a turn that wrote untrusted data into a trusted path
records that path as untrusted, and the next turn must carry it forward or it would read
the data back as trusted. The agent persists this itself; it is echoed so the client can
show the change.

`id` is the session's durable name, and this is the first moment it is one: a session
writes no record until it has something to say, so `session.new` has nothing to hand back
and the id is minted by the save below. `null` only where a record could not be written. A
client keeping a note of its own about a session — which is the only way to keep one, the
agent's record having no field for anybody else's — learns the name here rather than by
guessing which row in a refreshed list is the one it just made.

`archived` is how many messages compaction has taken out of this conversation, in total.
It only ever rises, and it rises exactly when the conversation stopped carrying what was
said before the summary. It is reported rather than inferred from the `compacting` phase
because that phase is emitted *before* compaction is attempted — so it also fires when
there was nothing worth compacting, and then on every round of a conversation that is over
budget and cannot get under it. Anything a client puts at the top of a session and needs to
stay there has to watch this figure, not that phase. `session.open` carries the same field,
read off the record, so a session resumed in a new process knows it without having watched
it happen.

The record is saved (`Session::save` with a `Standing`) before this event is emitted, so
a client that reloads on receipt sees the same thing on disk.

### 8.3 `turn.error`

```json
{ "event": "turn.error", "session": "s1", "data": {
  "turn": 5, "kind": "cancelled"|"precommit"|"workspace"|"chat", "message": "…",
  "category": "too-long", "account": null, "accountMessage": null, "accountCommand": null,
  "failureMessage": "The model reached its output limit of 32000 tokens, which BRAVEBOT_OUTPUT_BUDGET raises, part way through a call to write_file, so the call was not made; the limit is on one reply and not on the context window, so compaction does not change it; ask for the work in smaller parts, or raise the limit in the env block of ~/.bravebot/settings.json.",
  "failureCodes": ["BRAVEBOT_OUTPUT_BUDGET"],
  "cutOff": { "ceiling": 32000, "call": { "tool": "write_file" }, "thought": false },
  "notices": ["hook turn-finished: /usr/bin/fmt could not be started"],
  "prompt": 4, "id": "saved-session-id-or-null" } }
```

`prompt` is as on `turn.done`: a turn that failed still said what it was asked, so the
prompt is in the conversation and is still a place a fork can be cut at.

`account` names which failure of a ChatGPT or an xAI account it was, and is `null` for a failure that did
not come from an account. For ChatGPT it is one of `not-signed-in`, `ended`, `token-refused`, `unusable`,
`usage-limit`, `not-permitted`, `model-not-offered`, `renewal-refused`, `renewal-rate-limited`,
`renewal-unavailable`, `renewal-incomplete` and `renewal-transport`. For xAI it is one of `xai-not-signed-in`,
`xai-ended`, `xai-token-refused`, `xai-not-permitted`, `xai-unusable`, `xai-renewal-refused`,
`xai-renewal-rate-limited`, `xai-renewal-unavailable`, `xai-renewal-incomplete` and `xai-renewal-transport`.
The `category` beside it is still the class the failure belongs to, which is `refused` for `xai-not-permitted`.
The card draws the sentence under one title for either account, `The account could not be used`: the window
keeps no table of service names, and the sentence names the service. `accountMessage` is the bridge's sentence
for that failure, and `null` where `account` is: one sentence in sentence case that says what happened and what to do. `accountCommand`
is the words of it that are a command to run, as they stand in the sentence, and `null` where it names none.
A client draws the sentence as text with the command in a code element, and does not word the failure from
the name or read the sentence for the command. Neither holds text from a reply. For `usage-limit` and
`not-permitted`, `status` is the status of the reply that refused, and `null` where the refusal came in an
event of the stream; a wait the usage limit asked for at a 429 is in `accountMessage`. `model-not-offered`
is the service refusing the model of the turn because the account does not offer it: `accountMessage` says
so and that another model can be chosen, `accountCommand` and `status` are `null`, and the sign-in is
untouched.

`failureMessage` is the agent's own line for a request that did not get through, for a reply that went
quiet past the gap, and for a reply that reached its output limit, and `null` for every other failure and
for a failure of an account: the line the terminal shows, made by the same function, joined into one
sentence in sentence case with no backticks. It says the cause, the gap in force, the setting that changes
it and that a new message continues, or the limit, the call it stopped in, `BRAVEBOT_OUTPUT_BUDGET`,
that the limit is not on the context window, and to ask for the work in smaller parts or raise the
limit in the `env` block of `~/.bravebot/settings.json`. `failureCodes` is the setting names it holds, in order, and
`null` where `failureMessage` is. A client draws the line as the description under the card's title, which `failureCause` or else the category chooses, with each
code in a code element, and words the failure from its category only where no line arrived. Neither holds
text from a reply. `manifest.error` carries both, as it carries `accountMessage`.

`failureCause` is the closed name of which part of the request a transport failure ended, sent beside
`failureMessage` for a request that did not get through and for a reply that went quiet past the gap:
`connection`, `begin` or `idle-gap`. It is `null` for every other failure and where no cause is known. A
client titles the card from it, since the category's title says the service could not be reached and a
reply that did not begin or went quiet came from a service that was reached, and does not read the line
to choose the title. It holds nothing from a reply. `manifest.error` carries it too.

`cutOff` is set where a reply stopped at the output ceiling is what failed, and `null`
otherwise. That is `category: "too-long"`, or `"internal"` where the stop was in a plan's
step (`kind: "manifest"`). `ceiling` is the limit in tokens. `call` is the tool call the
reply was part way through, or `null` where it was in none, and its `tool` is the request's
own name for a tool it offered, `null` for a call to one it did not. `thought` says whether
any reasoning arrived. A client names the ceiling and which of these it was, since a reply
that spent the limit on one call's arguments is asked for in parts and one that spent it
thinking is not.

The four `TurnError` variants. A failed turn is still part of the conversation and the
conversation is handed back either way — the next question is usually about it — so the
client must keep the transcript, not discard it. `id` identifies the recoverable
record when the failed turn was saved; clients should migrate unsent draft
preferences to this ID just as they do for `turn.done`.

`notices` is what the turn said about itself as it ran, as §8.2 carries for a turn that
answered. A failed turn produces no outcome for those sentences to arrive on, and one of
them is a hook of the person's own that could not be started, so a client that drops this
field is a client on which nobody learns their formatter has stopped running. The same list
names each question the turn did not put because the person had already answered it.

### 8.4 Failure semantics — the load-bearing part

`remote_confirm` states the asymmetry, and it is inherited exactly:

> A write **asks**. Progress **announces**.

Therefore:

- **Cancellation, session close and bridge shutdown refuse pending questions.**
  EOF on stdin drops the bridge. Malformed decisions never approve. The current
  transport ignores stdout write errors, so a closed stdout alone can leave a question
  waiting; likewise a renderer-only crash does not automatically stop the child.
  These are liveness limitations, not approval paths.

- **There is no timeout-to-approve.** There is no timeout at all in v1: a write waits for
  a human indefinitely, which is what it should do. If a timeout is ever added it
  resolves to refusal.
- **A progress event that cannot be delivered is dropped, silently.** Failing a turn
  because nobody was watching would let the display outrank the work.
- **An approval is bound to its `request` id and consumed on use.** A replayed
  `confirm.reply` errors and changes nothing.
- **A cancel refuses a pending write.** It wakes the blocked confirmer without approval.

These are the protocol's actual security properties. §12 makes them tests.

---

## 9. Trust

A `Record` carries its own trust map, deliberately: a map kept per directory would answer
the startup question on behalf of a user who was never asked.

The flow:

1. `session.new` → the agent emits `trust.request` with the directory. The client shows a
   modal. The client sends `trust.reply`. Only then may it `turn.send`.
2. `session.open` on a record with `trust.known: true` → inherited, no question. The
   person resuming is the person who gave it.
3. `session.open` on a record with `trust.known: false` → the client **must** ask before
   the first `turn.send`, because nothing recorded is not nothing trusted.

`turn.send` before trust has been answered for that session errors `bad_request`. Not a
default: defaulting either way is the mistake this design exists to avoid.

**A kept yes** is the one exception, and it is one the person gave
([trust-map.md](../../docs/specs/trust-map.md#TRUST-23)). Where a yes was kept about this
directory, or about the root of the git worktree around it, a session the flow above would ask
is not asked: it starts from the rule a yes
writes, emits no `trust.request`, reports `trust.known: true` where its response has `trust`,
and its response carries `remembered: { at, path, shownPath, root, shownRoot }`, when
the answer was given (seconds since the epoch), the file it is kept in and the directory it is
about, for the client to say at the top of the conversation. `shownPath` and `shownRoot` are `path`
and `root` spelled as `shownPath` is on a request, and a client draws those. Otherwise `remembered`
is `null`. The record is the one
the terminal keeps, so an answer kept in either front end settles the other.

Where the question is put and a yes may be kept, the response and the `trust.request`
carry `keeping`, the file a yes writes; the client names it on the question and says that a yes
is kept. `keeping` is `null` where the answer may not be kept: no state directory,
a filesystem root, the home directory or one holding it, a filesystem that cannot say when
the directory was made, or an incognito session.

The `trust.request` event also carries `shownDirectory` and `shownKeeping`, which are `directory`
and `keeping` spelled as `shownPath` is. A client that draws the question from the event draws
those and never `directory` or `keeping`. `shownKeeping` is `null` exactly when `keeping` is. The
responses of `session.new`, `session.open` and `session.fork` carry `shownDirectory` and
`shownKeeping` the same way, for a client that puts the question from the response.

### 9.1 The questions after trust

Once the trust question is answered (or settled by a kept yes as the session opens), the session
asks what the terminal asks about the checkout's settings files (PERM-15), one question at a time:

1. **Rules.** Where a checkout's settings file proposes `allow` rules the grant record does not
   already hold, one `rules.request` lists them: `rules` holds `{ rule, shownRule, file,
   shownFile }` for each rule a yes grants, `grantedBefore` the ones held from an earlier
   session, and `keeping` (with `shownKeeping`) the grant record a yes is written to, `null`
   where it holds for this session alone, as in an incognito session. A rule the checkout
   edited since it was granted is a rule nobody granted, so it is asked about again. A yes
   grants every rule listed; a no grants none, and they stay in `settingsRules.proposed`.
2. **Folders.** Then, whatever the rules were answered, each directory named in
   `additionalDirectories` is asked about on its own, in the order the files name them, with one
   `folder.request`: `{ request, directory, shownDirectory, named, shownNamed, remaining }`.
   `directory` is where the names resolve to, canonical, which is what a yes opens; `named` is
   each name in the files that resolves there, as written; `remaining` is how many folder
   questions come after this one. A yes opens it as `/add-dir` does: it joins the session's open
   folders, the trust map vouches for it, and a rewind keeps it. A no leaves it closed and in
   `settingsRules.directories`. A name that cannot be opened at all (it does not exist, is inside
   the project, or is a location that holds credentials) is not asked about: it is listed in
   `foldersRefused` as `{ directory, shownDirectory, problem, shownProblem }`, `directory` being
   the name as written.

The responses of `session.new`, `session.open`, `session.fork` and `trust.reply` carry
`rulesQuestion` and `folderQuestion`, each the question as its event carries it or `null`, so a
client may put it from either, `foldersRefused`, and `folders`, the folders open beside the project
as `session.folders.list` lists them, which a bypassing session has already opened its named
directories into. At most one of the two is out at a time. Until
every question is answered, `turn.send`, a run and `watches.add` are refused with `bad_request`
naming the method that answers the one out. There is no default and no dismissal.

A session resumed from a record that carries its trust map asks nothing: its rules stand as they
were answered, and the folders it has open are the ones its record reopens. A fork inherits what
its parent holds, and takes over a question the parent had not answered under a request id of its
own. Where the session is bypassing, the mode answers the questions as the terminal's does: the
rules are granted for the session only and nothing is written, and every named directory that can
be opened is. The local host and the ACP server put none of these questions.

---

## 10. Concurrency

- One thread reads stdin and dispatches. It never blocks on a turn.
- One writer, holding a mutex on stdout, so lines cannot interleave. This is the same
  reason the kernel never prints.
- One worker thread per running turn, holding its own `Cancel`, its own `Egress`, and
  its configuration and workspace state.
- The `Confirmer` blocks its worker on an `mpsc::Receiver<Decision>`, which the dispatch
  thread feeds from `confirm.reply`. Unchanged from `RemoteConfirmer`; only the source of
  the answer moves.
- A session permits one running turn. There is currently no global four-turn cap;
  different sessions can run concurrently and each can incur model usage.

---

## 11. Current limits

- Command, output, vouch, fetch, language-server, plan, credential-exposure, MCP and question
  approvals are implemented.
- A manifest run's audit events carry `run` and no `turn`. The window does not show them yet.
- What a manifest run released for a screen is not saved, so a run read back does not show it.
- Replies arrive whole in `turn.done`; output-token events report counts, not text.
- MCP configuration (declaring, approving ahead of time, enabling and forgetting), subscription
  import and skills authoring have no dedicated UI. `bravebot mcp` in a terminal does the first.
- File browsing, previews and attachments are Electron IPC features, not RPC methods. `@`
  completion is `mentions.offer`, `mentions.take` and `mentions.named`, what a dropped file is comes from
  `drops.classify`, whether a paste fits from `pastes.check`, a paste over the cap scaled down
  from `pastes.scale`, and pasted text with its hidden characters removed from `pastes.clean`.
- One `bravebot-rpc` process has one client. There is no multi-client transport.

---

## 12. Verification contracts

The first six are the security properties, not nice-to-haves. Each should fail loudly if
someone later makes the obvious "simplification".

1. A closed stdin with a confirmation outstanding yields `Decision::Reject`.
2. Transport-loss coverage must distinguish stdin EOF from a stdout-only failure;
   the latter currently has the waiting-state limitation described in §8.4.
3. `session.close` during a pending confirmation rejects it, then joins the worker.
4. A replayed `confirm.reply` for a consumed `request` errors and performs no write.
5. `turn.cancel` wakes and refuses a pending confirmation; it never approves it.
6. `turn.send` before `trust.reply` on a fresh session is refused.
7. A malformed line is answered or logged and the process survives; the next valid
   request is served.
8. Every type in §6 round-trips, and an unrecognised enum tag deserialises to the
   less-trusted variant.
9. A session written by `bravebot-rpc` is listed and resumed by the TUI, and one written by
   the TUI is listed and opened by `bravebot-rpc`. This is the whole point of §1 and should be
   an integration test, not a claim.
10. `Outcome::reply` never reaches stdout — only `reply_for_display()`. Assert on the
    serialiser.
11. Nothing below `src/bin/` writes to stdout or exits the process (§2.2). A grep in CI
    is enough and is worth more than a convention nobody re-checks.
12. Refusing when nothing is pending queues nothing. A stale `Reject` sitting in the
    answer channel would be picked up by the *next* write, refusing it without anyone
    being asked — the failure mode is silent and looks like the model giving up.
13. The dispatch thread never learns a turn has ended by probing the answer channel.
    Sending anything down it to test whether it is still connected delivers a real
    decision to a real write; a completion flag is what it reads instead.

---

## 13. Historical implementation order and status

The following records the original Phase 0 milestone: **47 tests passing, upstream
clean at `1ba33f9`**. It is historical evidence, not the current dependency pin or
test count. See [testing](testing.md) for current validation commands.

A real turn has now run end to end through `bravebot-rpc` (`scripts/smoke-turn.sh`, in a shell
where direnv has loaded the agent's `.envrc`): five tool rounds, a gate refusal, two
isolated processors, a quarantined read the planner never saw, and a record on disk that
`bravebot --resume` lists beside the ones the terminal wrote. The confinement behaved as
designed with the directory declined — the file went to a slot, the planner worked from a
processor's summary, and `clean=false` recorded that a gate had refused something.

Two things the live run changed, neither of them visible from the design:

- **`output_tokens` is reported on a timer, not on a change.** 130 of the run's 168 events
  were token updates and 63 of those repeated a figure already sent. A terminal redrawing
  a counter does not care; a front-end across a pipe is woken for each one. Now coalesced
  (§8, `tokens`), which loses nothing because the figure is cumulative.
- **Narration arrives empty** when the model went straight from one tool call to the next.
  Dropped rather than forwarded, so an interface does not draw a row of blank messages.


0. `crates/ui-bridge` builds against the agent crates and a test prints
   `bravebot_stamp::BUILD`. This is the step that proves §2's zero-change claim, it takes
   an hour, and everything else assumes it. Do it first and stop if it fails.
1. `wire.rs`: the §6 projections and their round-trip tests. Pure functions, no I/O.
2. `bravebot-rpc` skeleton: envelope, dispatch loop, `agent.info`, `agent.ready`, error codes.
   No turns yet. Drive it by hand with `echo … | bravebot-rpc`.
3. `session.list` / `session.open` / `session.new` / `session.close`, read-only. Only the
   cross-project listing is new code; the rest wraps `bravebot_session::sessions`. **The Electron
   left column can be built against this alone.**
4. `BridgeReporter` + the `Sink`, then `send_turn` with a `Confirmer` hardwired to
   `RefuseWrites`. **The centre column works, read-only, at this point** — real turns,
   no writes possible, which is also the safest thing to demo.
5. `BridgeConfirmer`, `confirm.request` / `confirm.reply`, and tests 1–5. Do not let this
   step and the previous one merge: a `Confirmer` written alongside its first UI acquires
   a convenience default, and the default is always approve.
6. `turn.cancel`, `trust.request` / `trust.reply`, `doctor`.
7. Integration test 9, both directions.

Steps 3 and 4 each unblock a column of the UI, so Phase 1 can start once step 3 lands
rather than waiting for the whole of Phase 0.

---

## 14. Historical decisions and follow-ups

The original decisions below explain the implementation sequence. Later UI work
added grouping and bot lists; live audit streaming is now implemented (§8).

Settled:

- **Upstream is strictly read-only.** No PRs. `doctor` shells out (§7.3) and upstream
  drift is caught by our own tests (§12).
- **The library lives here**, as `crates/ui-bridge`, with `bravebot-rpc` as a thin transport
  over it (§2).
- **The left-hand column is one flat list across every project**, newest first, with the
  project name as the secondary line — so `session.list` with no `directory` is the call
  the interface actually makes, not a convenience.
- **Phase 1 is electron-vite + React + TypeScript.**
- **The agent is a sibling crate, in one repository.** This went through all three
  arrangements. A path dependency on a sibling checkout was right while the two were written
  together and wrong as soon as anybody else built this, because an upstream field addition
  broke a checkout that had changed nothing. A submodule pin fixed that by deferring the
  break to whoever next moved the pin, which is the one place furthest from the change that
  caused it. Folding the front end in gets what both were reaching for: what the bridge
  depends on still carries no compatibility promise, and it no longer needs one, because a
  change that breaks this crate now fails the pull request that made it.

Still open:

- **Tools missing from the agent's own describe table replay as bare "Tool".**
  `verb_for` and `target_key` in `crates/agent/src/tools.rs` do not know `ask_user`, so
  every stored call to it recounts as the word "Tool" with no target — visible in a real
  session on this machine, and identical in the TUI, so it is upstream behaviour rather
  than a projection bug. Read-only means we cannot fix it there. The interface should
  therefore draw an unrecognised `Said::Tool` line quietly rather than giving it the
  prominence a named call gets.
- **Should `audit` events stream live at all?** They are written at end-of-turn today.
  Streaming is nicer for the right-hand column but means the client holds a trail the
  disk does not have yet, and they will differ if the turn dies. Streaming plus a reload
  on `turn.done` is the suggestion; it is not free.


## 0.9 desktop extensions

- `run.request` stages carry `binary`, the file the step runs, and the request carries
  `confinement`: `null` where the turn does not confine the stages, else `{ heading, directories,
  shownDirectories, sentences }` as the agent worded them. `writes` and `directories` are the paths as
  held. `shownWrites` and `shownDirectories` are the same paths spelled as `shownPath` is, with a byte
  that is not UTF-8 written `\xNN`, for a client to draw in place of them. A `shownWrites` entry for a
  file that a link leads elsewhere also says where it lands, and one for a protected path says so, in
  the words the terminal draws. `protected` is true where a file the line writes is a protected path;
  `canBeRemembered` is then false, and a client does not answer such a request for the person. `shownDirectory` spells
  `directory` the same way, and each stage's `shownBinary` spells `startedAs` and `resolved`, joined
  by ` -> ` where they differ.
- `run.request` carries `unconfined`, true where the planner asked to run the line with no sandbox
  (SANDBOX-29). `canBeRemembered` is then false. `unconfinedNote` is the sentence saying the line
  runs with no sandbox and `notRememberedNote` the sentence saying neither the line nor the request
  is remembered, both worded by the bridge in the person's language and both `null` unless
  `unconfined` is true. A client draws them as sent.
- `vet.request` carries `request`, `origin`, `summary`, `expects`, full `content`, `lines`, `hidden`, `hiddenNote`, `picture` and
  `vetting: { verdict, reason, detail }`. `picture` is `null` for text. For a picture or a PDF it
  is `{ path, media, bytes }`, a copy of the file for the person to open, deleted once the request
  is answered, and `content` is empty. `vet.reply` carries the session, request and
  explicit decision. Its kind is distinct from output and path-vouch replies.
- `output` of `output.request` and `content` of `vet.request` have each character that draws as
  nothing written out as `‹U+XXXX›`, and a tag character also names the letter it stands for. `hidden`
  counts the characters written out, and `hiddenNote` is the sentence saying so in the agent's words,
  or null when the count is zero. The card draws the sentence above the text when there is one. All
  three are drawn as sent: the window does not read the text to make, count or word them.
- `output.request` and `vouch.request` include `vetting`. `confirm.request` includes an
  optional `remark: { preview, lines, label }`. None is interpreted as an approval.
- `watches.list/add/stop` operate on an open session. Add names a project-relative file;
  stop names a number or `all: true`. Listings include remaining lifetime and state.
  Main-process `watches.poll` advances the upstream watch clock and starts eligible turns.
  `watch.fired` names the number/path; `watch.ended` names the number/reason. Both are
  session-scoped. Watch prompts do not enter typed-prompt recall or title a conversation.
- `settings.inspect` optionally takes a session and reports the linked agent's effective
  service configuration, file layers, managed keys, the `model` and `provider` keys a project file
  named and the agent ignored (`ignored`), the limits in force (`limits`), and network transport,
  without credentials. `limits` holds `readsStayInWorkspace` and `bypassUnreachable`, each
  `{ value, path, managed }` (`value` is null where no file named the key, `path` the weakest file
  that did, `managed` true where the administrator's file did), `unreadable` (keys a file spelled as
  something other than a boolean), and `run.{defaultSeconds, maxSeconds, maxOutput}`, each null
  where nothing set it so the agent's built-in figure applies. The window displays these and
  writes none of them.
  `settings.select` is main-process-only and selects/clears a validated file for future turns.
  The native `bravebot:settings:select` picker grants the path; renderer requests cannot set it.
  Model discovery uses the same override and the session's registered project directory.
  `bravebot-rpc --settings <path>` restores the override on process restart.
- `language.get` reports `{ inUse, saved, available, overridden }`: the tag of the catalog a
  window started now reads (by [LOCALE-8](../../docs/specs/localization.md#LOCALE-8)), the tag
  `/language` saved or null, each shipped catalog as `{ tag, name }` with the name in its own
  language, and whether `BRAVEBOT_LOCALE` outranks the choice. The main process replaces its params
  with `system`, the OS's preferred languages, which answer only where nothing else names one. `language.set` takes `tag`, a word
  a catalog answers or `auto`, saves the catalog's own tag in `~/.bravebot/language` (or removes it
  for `auto`) and answers `{ saved, tag }`, with `saved: false` and nothing changed where the file
  could not be written or removed; a word no catalog answers is `bad_request`. The window
  chooses its catalog once, before its first paint, and `bravebot:app:relaunch` (main-process IPC)
  restarts the app to apply a new choice. It answers false and does nothing while a turn runs in
  any session, since quitting would refuse what the turn waits on.
- `changelog.read` takes no parameters and returns `{ version, running, notes }`: the release
  notes compiled into the agent for the version that runs, with each markdown link written as its
  text. Where the build carries none for that version they are the newest release's, `version`
  names that release and `running` is false. `notes` is null where the build carries no release.
  Nothing is read or fetched, and the window shows `notes` as plain text (CMD-25).
- `window.title` takes `{ name, state }`, where `state` is `ready`, `working` or `waiting`, and
  returns `{ title }`: the window's title for the session on screen, built by the same code as the
  terminal's title, with control characters made visible and cut to 60 characters (PANEL-19). It
  reads nothing, and a client of the local host is refused it.
- `caffeinate.confirmed` takes no parameters and returns `{ confirmed }`: whether
  `~/.bravebot/caffeinate` says the person agreed to keeping the computer awake, as `/caffeinate`
  reads it. `caffeinate.confirm` writes that agreement and returns `{ kept }`, false where the
  state directory is not writable, as in an incognito profile. Both are main-process-only: the
  window reaches them through `bravebot:caffeinate:confirmed` and `bravebot:caffeinate:confirm`
  (CMD-12).
- `session.note` takes `{ session, text }` and keeps the text as a note on the session's record,
  on its last finished turn, as the terminal's `/note` does (SESSION-36). It returns
  `{ noted, notes }`: `noted` is `kept`, `unwritable` where the session writes no record and the
  note is held for this process only, or `empty` where the text is blank and nothing was added;
  `notes` is the session's notes as `{ turn, text }`, oldest first. It is refused with
  `turn_in_flight` while a turn runs and with `bad_request` before the session's first turn, when
  there is no record yet. `session.open` returns the record's `notes` in the same shape. A note is
  not part of the conversation and is never sent to the model.
- `opener.judge` takes `XDG_RUNTIME_DIR` and `DBUS_SESSION_BUS_ADDRESS`, each a string or null, and
  returns `{ remove }`: the names among those two that lead to a socket a stage may write, judged
  by the agent, which holds the directories the sessions may write (SANDBOX-30). A value that is
  not a string or null is `bad_request`. Main-process-only: the main process asks before each call
  to Electron's `shell.openExternal`, `shell.openPath` and `shell.showItemInFolder` and deletes the
  names it is given from its own environment. It is not offered to a client of the host.
- `session.folders.list` takes `{ session }` and returns `{ folders, busy }`: the canonical
  absolute paths of the folders open beside the project, in the order they were opened, and
  whether a turn is running. It is answered while a turn runs. `session.folders.add` takes
  `{ session, path }` and opens the folder as `/add-dir` does (TRUST-9): reachable for every later
  turn, undo and watch, and trusted in the session's trust map, which the record keeps.
  It returns `{ folder, folders, endsCheckouts, trust: { rules }, rewind }`, where `folder` is the
  canonical path opened and `endsCheckouts` says the folder holds the project, so no delegate gets
  a checkout while it is open (CHECKOUT-7). `session.folders.close` takes `{ session, path }`, the
  listed path or any absolute path that resolves to it. It closes the folder and withdraws its
  trust as `/add-dir close` does, and returns `{ folder, withdrawn, folders, trust: { rules },
  rewind }`. Both shut the session's rewind points, so `rewind` is `[]`, and both save the record
  where the session has one. An add is refused with `bad_request` unless `path` is absolute and
  names an existing directory outside the project that is not open already. An add is also
  refused before the trust question is answered. Both are refused with `turn_in_flight` while a
  turn runs. `.list` and `.close` are on the window's allowlist. `.add` is not: the window reaches
  it only through `bravebot:folders:add` (main-process IPC), which opens a native folder picker and
  asks the agent about the folder it returned. The main process lets the file tree read under a
  folder (the optional `folder` argument of `bravebot:files:list`, `:preview`, `:search` and
  `:open`) only while the agent's last `.list`, `.add` or `.close` answer has it. It drops a
  `directories` list from a window's `session.new`. All three are denied to the local host and
  ACP.
- `doctor` no longer runs an external CLI. It returns `found: true`, `structured: true`
  and the linked agent's configuration report as formatted `text` for existing consumers.
- Open/fork responses and completion/error events include `contextTokens`, the last
  request's measured size (zero means unmeasured), separately from accumulated usage.
  The desktop category `model-unconfigured` identifies a selected Brave model without
  Brave configuration when another gateway or Bedrock service is configured; select
  a model from that service instead of replacing its credential.
  Error events include stable `category`, optional `status` and `attempts`, `account`, `accountMessage` and
  `accountCommand` for a failure of a ChatGPT account, and `cutOff` for a turn the output ceiling ended; raw backend
  diagnostic text is not sent as a turn error.
- `hooks.inspect` reports the hooks file as the agent reads it: `path`, its `text` (null for a
  file this could not read at all), the `hooks` it declares as `{ on, tool, run, timeout, firesForNothing }`,
  `timeoutSeconds` as `{ min, max, defaultFor }`, the whole numbers of seconds the reader accepts for an
  entry's `timeout` (an entry with any other `timeout` is dropped) and, for each moment word, the
  seconds an entry on it that states none is held to, and `entire`, false where the
  reader passed over part of the file, so that composing it back
  from `hooks` alone would drop what it did not read. An editor that offers a form refuses one for
  such a file. `no_home` where the platform names no state directory. Nothing else parses the
  file: which entries this build can use, and which name a tool on a moment that has none, are the
  same answers a turn fires hooks from.
- `bravebot:hooks:save` is a main-process IPC endpoint, not an arbitrary RPC method. It takes the
  edited JSON and the text `hooks.inspect` last reported (null for an absent file), and writes
  through a descriptor-pinned atomic replace that refuses a symlink and stale text. There is no
  read endpoint: a renderer reads the file through `hooks.inspect`.
- `fetch.request` carries `request`, `url`, `host`, `ambient` and `summary`. `host` is taken
  from the URL by the agent's parser and a front end draws it as sent, on a line of its own,
  because a URL can be written to read as another host. `ambient` has the shape a run's has
  and is empty for every host but a machine's metadata service. Nothing of a reply is sent:
  the question is put before the request goes out. `fetch.reply` carries the session, request
  and explicit decision, and its kind is distinct from every other reply's. An approval is
  consent to that one request, trusts nothing that comes back, and is not remembered.
- A question answered with a yes or a no is added in four places and no others: a `Kind` and
  a `Reply` in `turn.rs`, whose `Kind::refusal` does not build until the new kind has one; a
  projection in `wire.rs`; a row in `Bridge::dispatch`; and, in the window, a row in `REPLY`
  in `src/renderer/transcript.ts` with its entry, its card and its line in the main process's
  allow-list, which `scripts/fetch-card.test.mjs` holds to each other.
- `server.request` carries `request`, `language`, `program`, `workspace`, `runsBuildTooling`
  and `summary`. `program` is the absolute path the server's name resolved to. The name comes
  from a table in the agent, so nothing a turn read chooses what runs. `runsBuildTooling` is
  sent as the fact, and a front end says what it means: code from the dependency tree runs
  with the person's own access. `server.reply` carries the session, request and explicit
  decision, and its kind is distinct from every other reply's.
- The servers a session started are held by the session in the bridge, taken by each turn and
  put back after it, so a language approved on one message is not asked about on the next and
  its index is built once. They are never written to a record: a reopened or forked session
  starts with none and asks. Closing the session stops them, and so does the process ending.
- `manifest.run` takes `session`, `task`, an optional `model`, and what was dropped on the line,
  and answers `{ run }` once the run has begun. `attachments` holds absolute paths of pictures and
  PDFs dropped, checked as `turn.send` checks them (DROP-10) and read before the planner's request
  under a policy of their own (DROP-4), so each reaches the planner as `Dropped file: <path>` and
  its bytes (DROP-11). `markers` holds the marker each of `attachments` stands for in the task, in
  the same order, and the run is titled with each file's name in place of its own marker.
  `files` holds `{ marker, name }` pairs that put a dropped text file back into the task as its
  name. It is refused with `bad_request` for an empty task, for a `markers` that is not one string
  for each of `attachments`, for a `files` entry that is a plain string, which names a project file
  (MANIFEST-9), for any `dropped`, because on a `/manifest` line a text file is its name, for any
  `images`, and before `trust.reply`. It is
  refused with `turn_in_flight` while a turn or another run is in flight. `turn.cancel` stops a run.
- A run is not a turn. The conversation is not sent to the planner and nothing is added to it,
  the session's turn count does not change, and the session's record is not written. The run
  is saved as its own record by `bravebot_session::sessions::record_manifest_run`, and
  `record` names it. A run the person stopped is not saved, and `record` is null.
- `manifest.request` carries `request`, `task`, `title` and `steps`. `title` is the task the run's
  record is titled by, each dropped picture's or PDF's marker replaced by its name, and is the task
  where no file was dropped. `manifest.reply` carries the
  session, request and explicit decision. An approval covers that plan and does not approve its
  writes, which arrive as `confirm.request` when their steps are reached.
- `manifest.error` reports the cause of the failure in `kind`, `category`, `account`, `accountMessage` and
  `accountCommand`, which are those of `turn.error`. `declined` says
  the plan was put to the person and not approved. `stopped` says the person stopped the run.
  `problem` is the agent's own sentence, and is null for a model service failure.
  `attempt` holds `goal`, `proposed`, `plan` and `steps`, whatever the run got as far as making.
- `manifest.done` carries `reply`, which is what the plan's last step released for a screen.
  It can be the text of a file nobody vouched for. A front end draws it as plain text in a
  marked container, and does not add it to the conversation.
- Every row of `session.list` carries `manifest`, which is true for a manifest run's record.
  A run has no conversation, so `session.open` refuses one with `bad_request` and makes no
  session. The terminal's picker refuses one in the same way.
- `manifest.read` takes `directory` and `id` and returns `{ record, model, manifest }`. It
  opens no session, so there is nothing to close afterwards. `manifest` holds `goal`,
  `proposed`, `plan` and `steps`, as `attempt` does, and `failure`, which is the agent's
  sentence about why the run stopped and is null for a run that finished. It is refused with
  `bad_request` for a session's record, and with `no_such_session` for an id that names none.
- `exposure.request` carries `request`, `path`, `shownPath`, `credentials` and `summary`. `credentials` has
  one line per finding, as the agent wrote it: the kind, where it is, and a mask of the value.
  No part of a value and no text of the file is sent. `exposure.reply` carries the session,
  request and explicit decision, and its kind is distinct from every other reply's.
- `host.request` carries `request` and `hosts`, each a host name or IP address a confined program
  asked the session proxy for and the allowed-hosts list did not cover. `host.reply` carries the
  session, request and explicit decision. A yes allows the hosts for the rest of the session and
  writes nothing, so a reopened or new session asks again. It is refused without a card in
  bypass mode, as in the terminal.
- `path.request` asks whether programs the conversation starts may reach a path outside the
  workspace that the model named with `request_path` (SANDBOX-28). It carries `request`,
  `shownPath`, `write` and `why`. `shownPath` is the agent's `shown_path` spelling of the path,
  which writes out unreadable bytes as `\xNN` and marks edge spaces; the raw path is not sent, and
  the window draws `shownPath` as sent. `write` is true where the model asked to read and write,
  false where it asked to read. `why` is the model's reason, as printable text. `path.reply`
  carries the session, request and explicit decision. A yes lets programs reach the path until the
  session ends and writes nothing, so a reopened or new session asks again. It does not mark the
  path trusted.
- An approval covers the file for the session, as the agent keeps it. It is not written to the
  record, so a reopened or new session asks again.
- `plugin-hook.request` asks whether a plugin's hook may run, before it first does
  ([HOOK-11](../../docs/specs/hooks.md#HOOK-11)). A desktop session sends it during a
  turn. An editor's session and the local host's never do. `plugin` is the plugin's name and `argv` is the command, one string for each word. A
  client does not join the words. The name and the words are the plugin's text, drawn as plain text
  in a marked container. Characters that draw as nothing arrive written out in them; `hidden` counts
  those and `hiddenNote` is the sentence saying so, or null where there are none. `moment` is the
  application's own word. `records` is true where a yes is saved in `~/.bravebot/hooks-approved`,
  and false where it lasts until the session ends. `plugin-hook.reply` carries the session, request
  and explicit decision, and none of the words. A phone is shown a placeholder and cannot answer.
- A session's first turn or first plan run, whichever comes first, starts the MCP servers its
  settings request, after the trust question, and sends `mcp.starting` and then `mcp.started`.
  The questions it puts while it does are `mcp-server.request` and `mcp-move.request`, through
  the turn or run like any other. The servers are held until the session closes and are not
  written to the record, so a reopened or forked session starts its own, and the second of the
  first turn and the first run starts none. A turn or run stopped while they start starts none,
  and the next asks again. `session.new`, `session.open` and `session.fork` no longer carry `serversNote`.
- `mcp-server.request` carries the declaration as fields. `command` is the argv of a local
  server and `url` the address of a remote one; `program` is where a local server's program
  resolved, sent only where that is not its first word. `variables` holds `{ name, stored }`,
  and a stored value is never sent. `fetching` is the agent's lines about a runner that fetches
  what it runs. `digest` is what an approval binds to. `lines` is the question as the agent
  words it, one string per line, for a front end that draws the question as text.
- `mcp-tools.request` carries each tool as the client drew it: `name` (`alias:tool`),
  `arguments` as `{ text, choices }` (`text` is the client's own words for the argument, and
  `choices` the values the server says it takes, one string each, drawn as the server's text like
  `description`), `description`, which is the server's own text, and `read_only`,
  set where the server marks the tool read-only with its `readOnlyHint`. `refused`
  counts the tools that could not be offered. `vetting` is shaped as on `vet.request`.
- `mcp-call.request` carries `arguments` as `{ name, value }` with the value as JSON, and
  `mayStand`, which says whether the third answer can be recorded, and `askedForPrivateArguments`,
  which says the call is asked because its arguments are private, so `mayStand` is false and the
  card says no stored answer covers it. `also` lists, as `arguments` does, each later call of the
  same round to the same tool that the answer covers, and is empty where the call is asked on its
  own. A `remember: true` sent where `mayStand` is false is read as a yes to the one call.
- `session.new`, `session.open`, `session.fork`, `trust.reply`, `rules.reply` and
  `permissions.list` carry `settingsRules`:
  `{ deny, ask, allow, unreadable, proposed, granted, grantedRecord, directories, filesystem, filesystemIgnored, namedWithheld, droppedKeys }`. The first three are the rules in
  force, as the files spelled them, and `shownDeny`, `shownAsk` and `shownAllow` are the same
  lists spelled as text. `unreadable` holds `{ rule, shownRule, said }` for each entry that is
  not a rule, where `shownRule` is `rule` spelled as text and `said` is the agent's sentence about
  why, which quotes the entry spelled. `proposed` holds
  `{ rule, shownRule, file, shownFile }` for each `allow` rule a checkout wrote that was not
  granted, which is not in force; `shownRule` is `rule` spelled as text and `shownFile` is `file`
  spelled as `shownPath` is, and a client draws those. `granted` holds
  `{ rule, shownRule, file, shownFile, before }` for each checkout rule granted (§9.1), which is
  in force and also listed in `allow`; `before` is `true` where the grant came from an earlier
  session. `grantedRecord` is the grant record for the checkout, with `shownGrantedRecord`, or
  `null` where the checkout proposed nothing or no record is kept. `directories` holds the names
  in `additionalDirectories` that are not open: ones not answered yet, said no to, or refused
  (§9.1). A name the person opened leaves the list, and the directory is in the session's open
  folders instead. `shownDirectories` holds the same names spelled as `shownPath` is. Each entry of `filesystem` carries `shownPath` and `shownFile` and
  each entry of `filesystemIgnored` carries `shownFile`, spelled the same way. `namedWithheld` is
  the agent's sentence for the file `--settings` named where it is read as a checkout's file (PERM-14),
  or null. `droppedKeys` holds the agent's sentence for each settings key nothing reads, each key a
  file wrote twice and a managed `retrieval` value that pins nothing, with the key and the file
  spelled as `shownPath` is and no value in it (BACKEND-36, RETRIEVE-23). It is empty where there is
  none and absent from an older bridge.
- The rules are read when a session opens and kept for its turns. A fork takes its parent's.
  A settings file edited while a session is open governs the next one.
- A manifest run is passed the session's rules. The agent's runner reads the `Mcp` rules and no
  others, so a `deny` rule about a server's tool refuses a plan's call to it in every mode, and an
  `allow` rule or a standing answer decides it as it does a turn's call (MANIFEST-15). A `deny` or
  `ask` rule about anything else does not apply to a plan run.
- `session.mode` takes `session` and `mode`, one of `ask`, `acceptEdits`, `plan`, `auto`,
  `bypass` or `next`, and answers `{ permissionMode, bypassReachable, notice? }`. `next` is the mode
  shortcut: the mode after the session's own, in the agent's order, past `bypass` where the session
  cannot reach it. The settings are read again for it. Any other word, `acceptRuns` included, is
  `bad_request`, and so is `next` on the bridge behind ACP and the one behind the local host. So is `bypass` where the session cannot reach it (MODE-11, PERM-17): the message names
  `permissions.bypassUnreachable` and the file that set it, or says that locked mode is the reason. The
  bridge behind ACP and the one behind the local host refuse `bypass` in every session. `notice` is a
  sentence for the transcript, present only where the request moved the session into bypass from
  another mode with auto-vetting on (MODE-5). A request is accepted while a turn runs and applies to the
  rest of that turn (MODE-8).
- `session.new`, `session.open` and `session.fork` carry `permissionMode`, which is `ask`, or `auto`
  where the person's `permissions.startInAuto` is true in the home settings file or in the file the
  window selected (AUTO-1); a checkout's copy opens nothing in auto. The reply names the mode the
  session's own handle holds, which is the one its turns run in. A mode is not written to the record
  and a fork does not take its parent's (MODE-10). The key from auto goes to `bypass` where
  `bypassReachable` is true, and to `ask` where it is not. The bridge behind ACP and the one behind the local host open every session in `ask`,
  so a `session.new` reply from either says `ask` as `permissionMode` (ACP-7, HOST-2).
- `session.new`, `session.open` and `session.fork` carry `bypassReachable`, a boolean. It is false
  where `permissions.bypassUnreachable` is true in a settings file or the managed file, and in locked
  mode (PERM-17). It is also false for the bridge behind ACP and the one behind the local host. It is
  read when the session opens, and a fork takes its parent's. It is read again when `session.mode` asks
  for `bypass` or `next` and when a turn or a manifest run starts, and once false it stays false until the session
  is closed. A client reads an absent field, as from an older bridge, as false.
- `turn.started` and `manifest.started` carry `mode`, the mode the turn or run started in. The window
  takes `turn.started`'s `mode` as the session's mode.
- The `session.mode` event, `{ permissionMode, bypassReachable? }`, is sent whenever a running turn's
  mode changes, for example when a plan is approved (MODE-14). Its fields are those of the
  `session.mode` reply, and the window applies them the same way. `bypassReachable` is present, and
  false, only in the event that takes bypass away. It is sent when a setting or locked mode is first
  found to forbid bypass (PERM-17). A session in bypass goes back to `ask`, and any other keeps its
  mode. It is sent before `turn.started` or `manifest.started`, or before a request for `bypass` or
  `next` is answered. The rest of this item is
  about a change a running turn makes. It is sent once for each change: after the `tool.finished` of the
  call that made it, otherwise before the next `phase`, and at the latest before `turn.done` or
  `turn.error`. A delegate's plan approval changes no mode, so it sends nothing. A `session.mode`
  request made while a turn runs is followed by this event with the value the reply named.
- `session.sandbox` takes `session` and `mode`, one of `strict`, `read-only` or `workspace-write`, and answers
  `{ sandboxMode }`. `off`, and any other word, is `bad_request`: a window has no line that shows
  its programs are unconfined (SANDBOX-22). A mode looser than the managed file's `sandbox.mode` pin
  is `bad_request` with a sentence naming the file. The choice applies from the session's next turn
  or manifest run, and the one in flight keeps the mode it started in.
- `session.new`, `session.open` and `session.fork` carry `sandboxMode`, the mode a turn would run
  under now: the settings and the pin, and `workspace-write` where neither names a mode or the
  settings say `off`. A choice is not written to the record and a resume or fork does not take it.
- `turn.started` and `manifest.started` also carry `sandbox`, the mode the turn or run started in.
- `session.agent` takes `session` and, to pick the definition every turn of the session is addressed
  to, `name`; a `null` `name` drops the pick (ADDRESS-3). It answers
  `{ definition, source, offered, fixed }`. `definition` is the name the session stands under, or
  before its first turn the name that turn would be settled from, and `source` is `chosen`,
  `recorded`, `setting` or `bot`; both are `null` where there is none. `offered` holds the names that
  can be picked from the `@` list. `fixed` is true once a turn has settled the definition. A read is
  answered while a turn runs. A pick, or a `null`, is `turn_in_flight` while a turn runs, and
  `bad_request` once `fixed` and in a bot's chat. A name that matches no definition is `bad_request`
  and changes nothing.

## Shared session view, version 1

The optional `capabilities.sessionView` in `agent.info` and `agent.ready` advertises a shared Rust
view for fresh sessions. Require version 1 before using it; an absent capability is unsupported.
After `session.new`, call `session.view.start` with `{ "session": "s1", "version": 1 }` before
sending any turn. Its initial event precedes the response. Repeating the call, subscribing after
a turn, or subscribing to saved/forked history fails. Manifest runs are unavailable on a viewed
session. Clients that do not subscribe keep their existing stream.

`session.view.initial` and `session.view.update` use the Rust `view::Update` shape:

```json
{
  "event": "session.view.update",
  "session": "s1",
  "data": {
    "sequence": 1,
    "turn": 0,
    "target": 0,
    "status": "idle",
    "pending": null,
    "rows": []
  }
}
```

The initial sequence is 0. Apply updates consecutively, replacing each listed row by its `id` and
replacing all status fields. Rows have `id`, `turn`, `kind`, `event`, `data`, and `resolved`.
Kinds are `prompt`, `narration`, `quarantined`, `approval`, `reply`, `error`, and `activity`.
`event` names the original event; it is null for accepted prompts, whose `data` uses the saved
transcript's user/composed shape. Other row payloads preserve the original event's full `data`.
A resolved approval replacement retains its event name and payload.

`pending` holds `row`, `request`, `kind`, `supported`, and `data`. Supported kinds are `confirm`,
`run`, `fetch`, and `ask`; use their existing reply operations. Unsupported kinds require a capable
local surface or cancellation. Startup trust uses the existing local operation. The view never
authorizes an action. Question numbers last the session, a cancel can name its target (the update's `target`), and a trust
answer is taken once, as `capabilities.actionTargets` advertises (RPCVIEW-6): `{ "version": 1,
"questionIds": "session", "cancel": "expected_target", "trust": "once" }`.

Status is `awaiting_trust`, `idle`, `running`, `waiting`, `completed`, `failed`, `cancelled`, or
`detached`. Session close emits `detached`, which means the view ended, not that the worker stopped
or saving succeeded. A lost connection ends the view. After a gap, call `session.view.resync` with `{ "session": "s1" }` when the capability has `"resync": "session.view.resync"`. It sends `session.view.snapshot`, then answers `{ "version": 1, "sequence": number, "omitted": number }`. A snapshot has the update shape with the most recent rows, at most the capability's `retainedRows`, in id order, and `omitted`, how many rows before the first it leaves out (ids 1 to `omitted`). Replace the whole view with it, ignore updates that arrive before it, and apply the updates after it from its sequence. The view also keeps at most 4 MiB of rows, apart from the rows the latest update sent, so a snapshot can hold fewer than `retainedRows`. Each update carries `omitted` as well; leave out the rows up to it so the view holds what a snapshot would. Each update and snapshot also carries `actor`, the name the person gave the host client that sent the last send, answer, trust answer or cancel that took effect, or null; a client that is not run by the host sees null. A runtime without `resync` advertises `"reconnect": false`, and a gap there ends the view. IDs are scoped to the current connection lifetime and session. A request ID is also unique
within its session, across turns. Keep drafts and optimistic UI separate until an accepted prompt row arrives.

The [shared session view spec](../../docs/specs/session-view.md) defines the supported rows, ordering,
approval transitions, label preservation and limits. This is the Rust part of the first mobile
block. The stdio TypeScript client for it is `packages/agent-client`, which answers the four supported question kinds; no native renderer is supplied yet.

## Local host

`bravebot-host` serves the methods below to each client it starts, over an anonymous channel that it makes when it starts that client (see [HOST-1](../../docs/specs/local-host.md#HOST-1)). Its behaviour is specified in [local-host.md](../../docs/specs/local-host.md). The host answers a subset of the methods above, each with the parameters in `crates/ui-bridge/src/allowlist.rs` and no others, and refuses everything else with `not_allowed`.

| Method | Parameters | Result |
|---|---|---|
| `instance.info` | none | `{ "instance": string, "inspection": "refused" \| "not_offered", "sessions": [{ "session": handle, "state": "open" \| "closing" \| "closed", "working": boolean, "attached": boolean }], "answers": [kind] }` |
| `agent.info` | as above | the usual result without `home`, and with `instance` and `inspection` |
| `session.close` | `session` | `{ "state": "closing" }` |
| `session.attach` | `session` | `{ "version": 1, "sequence": number, "omitted": number }` |
| `session.view.resync` | `session` | `{ "version": 1, "sequence": number, "omitted": number }` |

`instance` names the run of the host and changes when the host restarts. `answers` lists the kinds of answer the person allowed this connection to give on the host's command line, some of `confirm`, `run`, `fetch`, `ask` and `trust`, and grants nothing. `session.closed` is sent to the connection that closed the session and to each connection attached to it, after the closer's answer, with `{ "saved": "unknown" }`, once every thread that worked for the session has returned. It says the work has ended and nothing about whether the last save succeeded. `session.new` opens a session only in a directory the host was started with.

A session has a set of attached connections: the one that opened it and each that joined it with `session.attach`. `attached` says whether the asking connection is one of them. Each attached connection may act on the session, and each is sent its events. A connection that is not attached is refused with `not_allowed`, except that it may join with `session.attach` and may close a session nobody is attached to. An attached connection is refused `session.attach` for it with `bad_request`, as is a session that started no view; a closing, closed or unknown session is `no_such_session`.

A session can be asked the kinds of question its attached connections were given, counted once its view has started. Any other question the session's turn asks is refused when it is asked and is not sent, as is a question of a kind the host does not offer a reply for. The turn goes on. A question is shown to every attached connection, and only one given its kind may answer it; the first answer counts. When a connection leaves, the question waiting is refused and its view row resolved only if no connection that stays can answer its kind.

`session.attach` sends the joining connection alone `session.view.snapshot`, then the answer. The event is the snapshot `session.view.resync` sends, with the rows produced while no client was connected among the most recent. Updates that follow have the next sequences. A session whose startup question is unanswered sends `trust.request` again after the snapshot, with `awaiting_trust` as its status.

