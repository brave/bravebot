# Client interface and prototype contract

This is a high-level starting plan, not an exhaustive account of edge cases or behavior. Expect implementation discoveries to change or add to it. Update the affected design, specs, and tests as those decisions are made; resolve security gaps before enabling the affected feature. See the [executive summary](executive-summary.md) for the full proposal in one document.

## Code location and reuse

Create a standalone TypeScript package at `packages/agent-client/` with its own build and test commands. Its common module contains wire types, a thin session interface, and client-local UI state without Node, DOM, Electron, or JNI dependencies. Shared session behavior and presentation transforms live in Rust, as required by [UI-006](../../best-practices/ui.md#UI-006). Put the Node/stdin/stdout adapter in a separate submodule and a small local test program under `packages/agent-client/scripts/`. Building and testing this package must not require the Electron app or its build configuration.

Review `ui/src/main/bridge.ts` for reusable framing/correlation code and tests. Reuse suitable logic without importing Electron modules or requiring desktop migration during the local client proof. Electron binary discovery and app lifecycle remain in the desktop app. Desktop adoption of the shared client is the desktop's host-client mode.

Use a small language-independent scenario fixture directory, `packages/agent-client/test-fixtures/`, for typed operations, serialized boundary payloads, expected responses/events, labels, and symbolic IDs. Thin runners bind fixtures to the TypeScript client, the Rust client of the phone, real stdio process, local socket, and the actual platform bindings. Run native scenarios on each supported platform; success on one does not establish support on the other. Framing cases apply only to stream transports. Use explicit synchronization steps rather than timing-dependent transcripts.

The native phone apps do not import the package: their client is a Rust crate that does what the common module does, over a transport trait the platform implements ([decision 21](decisions-and-tradeoffs.md#21-the-phones-core-reads-bytes-from-the-platforms-connection-and-sends-each-screen-its-changes)), and runs the same fixtures, which cover the stdio session; the host-era rules (RPCVIEW-9, RPCVIEW-12, RPCVIEW-13) are pinned for it by Rust tests ported from the TypeScript client's, and the Rust client's first pull request adds them to these fixtures as host-era scenarios that both clients run. Keep package setup small; repository-wide workspace tooling is not a prerequisite for the local proof. Reuse and extend the Rust crates that own each behavior. Shared display transforms have a presentation crate of their own under the layering rules (decision 21). It lands with its LAYER-1 and LAYER-3 entries, its spec entry and its tests, before its first product caller, the Android app, so that the screens of both platforms are written against a tested crate. The client package does not require a root npm workspace.

## Shared screen state

The execution owner computes session view state in one shared Rust implementation: transcript rows, turn status, pending approvals, and, when supported, the client that acted last. The stdio process, embedded runtime, and persistent host call the same code. Start with the state needed for the local proof, then extend it at the named milestones. Put session transitions beside the bridge and carry content opaquely. Keep transforms that inspect released display content in the separate [Rust presentation layer](architecture.md#rust-sharing-boundary), outside bridge dispatch, `bravebot-core`, and `bravebot-agent`. Display results never decide execution or become planner input.

Expose that view through an additive, negotiated bridge capability. Existing callers retain their current protocol. The new client requires the capability and refuses an older runtime that lacks it; it does not reconstruct the view from legacy events. The local proof therefore includes a small Rust bridge addition as well as the TypeScript adapter. It preserves legacy behavior but is not a claim that the unmodified RPC already provides the new view.

An initial view supplies the current state before updates begin. A snapshot of the current state and the most recent rows, at one sequence boundary, recovers a client that missed an update or takes a session over, and says how many earlier rows it leaves out. Subsequent updates carry replacement rows and authoritative status fields with stable IDs and sequence numbers. The client, in TypeScript for the desktop and in Rust for the phone, applies those replacements, detects sequence gaps, and requests resynchronization. It does not infer session state from content or implement a second domain reducer. A lost connection ends the transcript view without claiming history recovery until the client takes the session over again. Drafts, selection, focus, scrolling, and connection indicators stay client-local; an optimistic send stays separate until Rust reports acceptance with its message ID.

Rust also supplies reusable approval field descriptions and presentation-only label/control-character transforms. Native components draw the supplied segments and trusted markings and still need tests for legibility, accessibility, and complete approval details. Every supported approval field must be displayed or explicitly excluded with a reason. Shared fixtures verify serialization and bindings against the single Rust implementation, rather than keep two implementations of its rules in step.

| Responsibility | Home and access |
|---|---|
| Policy, tools, settings, credentials, session records | Existing Rust crates, extended through typed bridge operations when needed; no TypeScript reimplementation. |
| Session view state and approval semantics | Shared Rust code called by stdio, embedded, and host execution owners; serialized view updates to clients. |
| Released-content display transforms | Shared Rust presentation code; transport preserves labels and components draw markings that content cannot forge. |
| Framing, request correlation, view-update application | For the desktop, thin TypeScript adapters with wire types checked against the Rust schema. For the phone, the Rust client crate over the shared wire types. |
| Each screen's state | For the phone, a Rust presenter whose state reaches the platform through UniFFI, with transcript rows sent as changes. |
| Layout, navigation, focus, local drafts, platform lifecycle | Compose, UIKit or Electron UI; platform code for TLS, keys and other OS services. |

A remote-only phone runs the Rust core but no agent: the host supplies the same view that the embedded adapter returns in-process, and the core applies it. The core is there because the phone links Rust for the embedded mode and the screen state in any case, not to reduce the view a second time. Full snapshots on every event are unnecessary; the recovery tests cover bounded row updates and snapshot replacement under load.

The fixtures cover supported stdio behavior and one unsupported-operation case, and the host's allowlist has its own tests. Give the package one build/type/test command and wire it into the relevant CI and local checks when the package is added.

## Implemented Rust block

`agent.info` and `agent.ready` advertise `capabilities.sessionView` version 1. A client checks
availability, creates a fresh session, and calls `session.view.start` with that version before
its first turn. It receives an initial event and ordered typed updates. Existing callers remain
on their legacy protocol unless they opt in. The [RPC contract](../../../ui/docs/phase-0-rpc-protocol.md#shared-session-view-version-1)
and [normative spec](../../specs/session-view.md) give the exact shapes and limits.

`view.rs` beside the bridge owns row IDs, sequence numbers, status and pending approval metadata. It copies labelled payloads whole. Accepted prompts reuse `wire::submitted` and saved-history tag rules. Answers reuse `Running` and `BridgeConfirmer`; no second approval reducer exists. The view reads no content: `bravebot-view-wire` holds the view's types and carries each payload whole. The content-reading display transform is `bravebot-session-presenter`, a presentation crate apart from the bridge, which reads the payloads and marks their text for the phone's screens ([session-presenter.md](../../specs/session-presenter.md)). The native marking checks remain for the first rendering caller, as [the app shell](app-shell.md#rendering-untrusted-text) records.

The process tests in `crates/ui-bridge/tests/fetch.rs` exercise accepted/rejected sends, approval,
denial, cancellation, two interleaved sessions, labels and planner exclusion. The existing process
suite covers malformed input, EOF and refusal. View unit tests cover unsupported approval kinds,
opaque replacement payloads and failure status; an emitter barrier test covers completion order.
These tests do not establish TypeScript adapter behavior or native rendering.

This block supplies no saved-history import, late subscription, reconnect, controller state,
send deduplication, persistent listener, networking or embedded bindings. Session identity lasts
for the connection. Closing detaches the view without claiming worker termination or save
success. Question numbers last the session, a cancel can name the target of a turn or run, and the trust answer is
taken once (RPCVIEW-6); a runtime that does not advertise these keeps its older, weaker targets. A
cancel issued while a send is unanswered, or after the view has ended, names no target and stops
whatever is running (RPCVIEW-7).

## Implemented TypeScript client

`packages/agent-client` is a standalone package with its own lockfile, build and tests; run it with
`make check-agent-client`, which builds `bravebot-rpc` first. `src/common` holds the wire types,
framing, request correlation, view application and the typed `AgentClient`/`AgentSession`
interfaces, with no Node, DOM, Electron or JNI dependency; `tsconfig.common.json` type-checks it
with no ambient types. `src/node` holds the child-process adapter. Language-independent scenarios
are in `test-fixtures/`.

**Reused from Rust.** The session view, its sequence numbers, status and pending metadata, and
`wire::submitted` are called through the process; the client applies what they send. A Rust test
writes `wire-contract.json` from the `bravebot-view-wire` types and fails if it differs, and the package tests
compare their enumerations and decoders with it, so the TypeScript types are checked against Rust
rather than kept in step by hand. Framing and correlation follow `ui/src/main/bridge.ts`; the
desktop does not import the package, and no desktop caller changed.

**Kept in the client.** Framing, request ids, buffering of events that precede the response naming
their session, the in-memory copy of rows and status, and sequence-gap detection. The client has no
second session reducer: it does not derive busy state, approval state or turn outcomes. It reads no
released content.

**Operations in this increment.** The client can:

- describe the target, with the state-directory path dropped;
- list the configured workspaces by id and name;
- create a fresh session in one of them with the view started (`createSession` never accepts a path);
- answer startup trust when asked to, after which the question is no longer offered;
- send, cancel, and close;
- approve or reject a `confirm`, `run` or `fetch` question, and answer an `ask` question;
- against `bravebot-host`, list the host's run and the sessions it holds, and join one, whether or not another client is attached to it, starting its view from the snapshot the host sends ([RPCVIEW-12](../../specs/session-view.md#RPCVIEW-12)).

Raw dispatch of arbitrary bridge methods is not part of the package. The entry points export no `raw`, no connection class, and no way to reach the client's connection, because dispatch is not confined to configured workspaces and could answer a question the client never offered. Tests reach it through an internal module that the package's `exports` map does not expose.

A reply addresses the question on screen. The method comes from the pending kind Rust reports, not
from anything in its payload; a reply for a request that is not displayed is refused without
sending (`StaleActionError`); a question Rust does not mark supported, a decision given to an `ask`
question, and answers given to an approval are refused without sending. A `run` is answered once
and the request never carries `remember`. Rust still checks every reply and refuses a wrong-kind,
duplicate or late one, which the client reports with its code. A decision other than `approve` or
`reject`, answers that are not typed text, chosen indexes or `null`, and a second reply to a request
while the first is being sent are refused locally.

`instance` and `attach` need `bravebot-host`; `bravebot-rpc` alone refuses them. An `attach` of a session this client holds is refused without sending. The client has no takeover operation, because every attached client may act. A send that may have reached the bridge fails with `UnknownSendError` carrying its message id. `messageStatus` looks the id up with `turn.lookup`, and `resend` sends it again under the same id only after this session's latest lookup of it answered `not_received`, once per such answer ([RPCVIEW-13](../../specs/session-view.md#RPCVIEW-13)). The client never resends on its own. A question a turn asks appears in the
view, and cancelling the turn refuses it.

A runtime without version 1 of the capability is refused before any session is created. A close
reports the view as detached, ending it on the bridge's response even if the detach update has
not arrived, and worker termination and save success as unknown. A failed close
keeps the session subscribed to view updates and connection loss, unless the bridge answers that the session no longer exists.

A failed request carries an `outcome`: `rejected` when the request was refused and had no effect, and
`unknown` when it may have reached the bridge (a lost connection, a failed write, a deadline, or the
bridge reporting an `internal` error), so the
caller must look at the current state before trying again. At most 256 requests wait for an answer at
once and one request line is at most 8 Mi characters; beyond that a request is refused before it is written. Cancel
and close are exempt from the count of waiting requests, so a caller can always stop work. They are still subject to the size limit and the deadline. Parameters that cannot be
written fail the request instead of throwing. A request
unanswered past its deadline (30 seconds by default) ends the connection and stops the
child, since its outcome cannot be known. Nothing is retried. The cleanup request sent after a
failed session startup has no deadline, so a silent bridge cannot end the connection. Stdout EOF,
a read error, or a failed write to the child also ends the connection immediately, even if the
child is still alive.

A view listener, event handler, response handler, diagnostic hook or close callback that throws or
rejects is reported through the diagnostic hook where one is set. It does not affect other
listeners, other sessions, the rest of the data being read, the request it belongs to, or
shutdown. A diagnostic hook that throws does not lose the message being read.

A startup that breaks the protocol (a malformed or out-of-order initial view, a repeated row id)
refuses the session for good, even if a valid initial view follows. A startup trust question that
arrives before the response naming its session is held only while a session is being created. Other
events for an unknown session are dropped. At most 64 sessions' worth are held, earliest first, and
at most 256 events for each.

**Local program.** `scripts/local-client.ts` drives one fresh session from a terminal: it requires an
explicit `--trust yes|no`, answers an approval only as `--decide approve|reject|prompt` says (a
prompt needs a terminal, and without one the answer is reject), declines a user question, and cancels
a question it cannot answer. It prints each released payload as one line of JSON with every control, format and separator
character escaped (zero-width, bidirectional and tag characters among them). The bridge's own version,
build, event names and error messages are escaped the same way. It is a diagnostic dump, not a display surface, and does not
render or mark released content.

**Evidence.** The scenarios run under four read-chunkings against a scripted server: split and
combined frames, early events, interleaved sessions, out-of-order responses, gaps, malformed
input, labelled rows carried whole, connection loss, an unknown method and a question of an
unsupported kind. The real-process tests use a model service of the test's own, an empty home and
a scratch project. They show:

- trust deciding whether a write is asked about;
- an approved write landing and a rejected one not, and the same for a command;
- two sessions with turns in flight together keeping their own rows, and two waiting sessions
  answered in the opposite order to their questions;
- a cancelled write not landing, and its late approval refused;
- a fetched page arriving with its label in the view and never reaching a planner request, with a
  rejected fetch sending nothing;
- a typed answer to a user question reaching the planner and a declined one not;
- fetched page bytes copied into a file: the write is asked about as untrusted, shows those bytes
  with their label, and the bytes never reach a planner request;
- a write that lands while the session store cannot be written: the final reply carries a record id
  that is not proof of saving, and a close still reports saving as unknown;
- the local program approving or rejecting as told, refusing to start without an explicit trust
  answer, rejecting by default without a terminal, declining a user question, and printing released
  text with control, zero-width, separator and bidirectional characters escaped;
- the same session driven through a proxy that hands the real bridge's output on one to three bytes
  at a time, with multi-byte text intact and every update in sequence;
- close, EOF, a killed process and unreadable input.

**Not established.** The local program cancelling a question of an unsupported kind (written, not
exercised), native rendering, remote security, keeping a send cut off by a lost connection across a restart of the app,
qualifying a session by target and runtime instance (a session object belongs to one connection and
ends with it; `instance()` names the host's run, but nothing stores it across restarts), more than one client attached to a session at once, recording which client acted, a stale-action guarantee beyond the targets RPCVIEW-6 gives, a persistent host, and
operating systems other than macOS.

## Common interface

Use a typed `AgentClient` interface for sessions, turns, progress, supported approvals, and cancellation. Target setup is separate: embedded-runtime initialization is not host pairing, and neither requires the common interface to expose sockets. An adapter converts and validates requests; the selected execution owner enforces authority.

Every session, draft, message, and pending action is qualified by target and runtime instance. A remote host restart or embedded-runtime restart creates a new instance. Capabilities describe supported tools and lifecycle behavior. Unsupported calls return a defined failure; never fall back to another execution target.

| Operation | Meaning | Existing mapping or required work |
|---|---|---|
| Describe target | Sanitized identity/version, supported operations, readiness. | Project `agent.info`/`agent.ready`; strip the state-directory path returned by `agent.info` and other raw host-home paths. |
| List workspaces | Only workspaces authorized for this client. | Host-owned project-ID table; no raw client filesystem paths. |
| Create session | Fresh session in an approved workspace, not an implicit trust answer. | `session.new`; map workspace ID to a configured path. No automatic retry. |
| List and open sessions | The target's sessions, newest first, and one of them opened by id. | `AgentClient.listSessions()` and `openSession(id)`, gated by `TargetInfo.sessionList`. `RpcAgentClient` reports `sessionList: false` and rejects both with `UnsupportedError`, sending nothing. A target that has them says what each session shows in a `SessionSummary` and does not make the app read row content. |
| Attach/view | Current state and subscription for an authorized live session. Once attached, a local client or a `control` device may act and a `read` device only watches; other attached clients keep theirs. | New host registry and snapshot operation; never `session.open` on a live record. Several clients may attach to one session. |
| Last actor | Which client made the latest send, answer or cancel. | Host records it per action from its own name for the connection, in the view and the trace. No takeover operation or epoch. |
| Send | Text plus client message ID; acknowledge acceptance separately from completion. | `turn.send` with a required `messageId`; add narrow send deduplication below. Busy returns no queued turn; record that rejection. |
| Answer | Typed reply to the exact session/turn/question; the first answer from any client counts. | Existing reply kinds plus new bridge target checks; phone subset below. |
| Cancel | Apply cancellation to an exact active turn or run. | Expected-target validation on `turn.cancel`; the target is never reused, unlike a turn number. |
| Close | Enter `closing`; reach `closed` only after writer shutdown. | Existing `session.close` acknowledges before the worker necessarily finishes; add completion evidence. |
| Detach | End this client's subscription; other attached clients keep the session. | Does not close a persistent host session. Stdio EOF retains its current process-ending semantics. |

Local host trust controls and embedded trust remain explicit typed capabilities. A paired device with a `control` grant may answer workspace trust, for the session, or kept for its pairing once decision 17's host change lands ([decision 17](decisions-and-tradeoffs.md#17-a-control-device-answers-workspace-trust-and-may-keep-its-yes-for-its-pairing)). For a `read` device, and where no `control` device is attached, the person answers through a capable host-local client before the session can run. The host test client provides this typed startup-trust interaction over the protected local control channel. The host grants that capability based on authenticated local access; a phone cannot obtain it by advertising another answerable kind. Creating a session from a phone that may not answer trust can therefore produce `awaiting host setup` rather than immediately executing. The demo may use a workspace explicitly prepared on the host; project pairing alone never answers trust.

## First non-stdio listener allowlist

Local OS-user identity is not sufficient proof that a person controls a client: an approved unconfined command can run as the same user. Resolve the [local control boundary](architecture.md#local-control-boundary) before exposing live-session control. The initial local proof does not establish protection against same-user programs.

Define and test the application allowlist before exposing the local listener; add remote field/kind restrictions before enabling remote clients. Do not reuse the broader desktop or Android prototype lists wholesale. The Android work on [android-shell](README.md#current-mobile-status) provides input restrictions and Node source-consistency checks to build on; these do not test JNI or Kotlin runtime behavior. Assess their fit for the narrower remote API and add runtime integration coverage. The listener checks the connection's authorization, workspace/session, and exact action target before dispatch.

The initial remote operations are target description, authorized workspace/live-session listing, create, attach, detach, send, supported replies, cancel, close, and message-status lookup. Their names are application operations, not arbitrary bridge method strings. Listing is scoped to explicit authorized project IDs; raw `session.list` across all directories is unavailable. Saved open, forks, watches, manifests, settings, hooks, permissions editing, diagnostics, file operations, exports, and raw bridge dispatch are denied.

| Phone input | Allowed fields/behavior |
|---|---|
| Create | Host-issued workspace ID; no directory or settings path. A `read` grant refuses it. |
| Send | A `read` grant refuses it. Exact session target, message ID, and text. Use the host-selected model initially. Reject `files`, `dropped`, `attachments`, `composed`, `recall`, and arbitrary model/configuration overrides. |
| Write decision (`confirm.reply`) | Exact approval target and approve/reject, within the authorized effect scope. An optional `note` string goes to the planner with the answer ([PROMPT-12](../../specs/prompting.md#PROMPT-12)); the bridge makes it one line, cuts it at 500 characters, and treats a blank or non-string `note` as none. |
| Command decision (`run.reply`) | Exact target and approve-once/reject; host composes `remember: false`. Reject a supplied `remember` field, including `true`, unless it comes from an authenticated `control` device (decision 25). Show the full command and affected scope. An optional `note` string goes with the answer as for `confirm.reply`; the bridge drops it on a standing answer. |
| Startup trust (`trust.reply`) | A `control` device only ([decision 17](decisions-and-tradeoffs.md#17-a-control-device-answers-workspace-trust-and-may-keep-its-yes-for-its-pairing)). Yes for this session, yes kept for this phone, or no. A kept yes is held by the host with the device's pairing in memory and is never written to the kept record; a supplied `remember` field is rejected, and keeping is its own field. The host built today takes a one-session yes only. Show the directory and what each answer does before any button works. |
| Fetch decision (`fetch.reply`) | Exact target and approve-once/reject. Show the parsed destination host separately. |
| User question (`ask.reply`) | Exact question target and answers validated against the offered question schema. |
| Cancel/close | Only their typed identity and expected-state fields. Read-only grants cannot invoke them. |
| Answers that widen the session ([decision 25](decisions-and-tradeoffs.md#25-an-authenticated-control-phone-answers-as-the-person)) | An authenticated `control` device only. A vouch, a command-output admission, a vetted-content promotion, an exposure grant, a proxy host, an MCP server, tool, call or move, a language server, a manifest, `run.reply` or `trust.reply` with `remember`, a confirmation of a session past the device's ceiling, an approval of another device, a revocation, and a `session.mode` or `session.sandbox` looser than the one in force. Also a trust yes for the session, a line approved to run with no sandbox, and a fetch of a web host approved for the turn. The host accepts them only on a connection the owner's biometric opened (on Android, after the check key's signature over the connect challenge), and refuses any of these from a `read` device. The host built today denies all of them to a device except the trust yes for the session, the line approved to run with no sandbox and the fetch approved for the turn, which a `control` device gives today. |

Vouching, command-output admission, vetted-content promotion, credential-exposure approval, language-server startup, and the other kinds the bridge asks a person are answered by an authenticated `control` phone too, within a visit its owner's biometric opened ([decision 25](decisions-and-tradeoffs.md#25-an-authenticated-control-phone-answers-as-the-person)); a `read` device answers none, and the host built today offers a device only `confirm`, `run`, `fetch`, `ask` and `trust`. Some have session-lived authority even without `remember`; do not classify all replies as one-use. The phone advertises only the kinds it can actually render and answer. Host-only handling requires a capable host-local client under the [shared control rules](architecture.md#shared-control-across-devices); the initial local test client supports startup trust among those host-only kinds, and a `control` device answers startup trust, for the session or kept for its pairing ([decision 17](decisions-and-tradeoffs.md#17-a-control-device-answers-workspace-trust-and-may-keep-its-yes-for-its-pairing)). The phone cannot widen this set through capability advertisement. When nobody capable is ready, refusal applies; startup trust remains unanswered. Adding another phone kind is a small later contract/test change.

Reject unknown request fields. Unknown additive event fields may be ignored, but unknown labels/kinds must degrade safely and unsupported approval kinds cannot be answered. Keep content labels and paths needed for informed consent; sanitizing target metadata must not hide an approval's actual destination.

## Send identity and uncertain outcomes

Protect `send` with a client-generated message ID scoped to target, host instance, and live session. Every `turn.send` carries one, and a request without one is refused, so no caller is left unprotected by leaving it out. A client generates a new ID for each Send action. Before sending, the client saves that ID, original text, and target in a small protected pending-message record. This is not a generic mutation journal. Keep credentials separate; delete settled entries according to a defined retention rule and clear sensitive local pending data when revocation is learned, as best effort.

The host records the normalized submission before bridge dispatch. States distinguish dispatching, accepted with turn identity, rejected, terminal outcome, and unknown. A duplicate ID with the same content returns the recorded state without dispatch; different content under the same ID is rejected. A send acknowledgement means the bridge accepted the turn, not that an effect completed or its history was saved.

Message lookup is explicit and independent of truncated display history. Retain send outcomes for the live session's host-memory lifetime. Set a finite submission and metadata budget; at the limit reject new sends before dispatch rather than evicting IDs that may be retried. No retry epochs or expiry cache is needed. Revalidate the caller's current access when returning status; deduplication never bypasses authorization.

After host restart or loss of the live session, lookup returns unknown/stale, never “not sent” based solely on an absent record. Do not automatically resend to a new instance. After phone process recreation with the host still alive, query the persisted ID; the client may resend the same payload/ID only if the original instance/session remains valid. The host then deduplicates or records it once.

After a definite busy/rejected send, a later explicit Send action uses a new message ID; a retry of the rejected ID returns its original rejection. Keep the draft visible so the user can make that decision.

Other mutations are not automatically retried. Recover current state after a lost acknowledgement; if it cannot establish the outcome, show uncertainty and require an explicit new action. Create may leave an extra idle session; do not silently create another. Exact-target cancel/close and single-use replies remain necessary even without generic deduplication. An approval acknowledgement means its answer was consumed, not that its effect succeeded.

## Capabilities by milestone

| Milestone | Passing establishes | Does not establish |
|---|---|---|
| Local stdio client | The new typed client consumes the shared Rust view through a real process; legacy framing/correlation behavior is preserved. | Reconnect, shared control, retry recovery, or remote access. |
| Embedded device proof | Common session semantics cross the native/Rust boundary for selected capabilities. | Background survival, full host tools, offline inference, or support on an untested platform. |
| Persistent local host | Exact targets, isolated ownership, safe close, minimum control state, and loss handling. | Networking, full transcript history, or phone recovery. |
| Bounded recovery | Retained display state and send-ID lookup survive connection loss while the host lives. | Crash-safe acceptance, generic mutation retries, shared queues. |
| Shared control | Several clients see and act on one live session; the first answer counts, and each action names its client. | Shared queues or ordinary saved-session import. |
| Network and phone | The enabled contract works with authentication, scope checks, and tested device lifecycle limits. | Unattended approval while the phone is locked. |

## Evidence required

The client tests exercise the shared Rust view through interleaved events and the TypeScript adapter, and the recovery tests add snapshot-boundary fixtures. They rely on existing bridge tests for agent behavior and add evidence through the new client. Inventory `protocol.rs`, `refusal.rs`, `dispatch.rs`, `remembered_trust.rs`, `rules.rs`, and `fetch.rs` before writing overlapping tests. `make check-agent-client` runs the client tests; passing the bridge's existing suite alone does not prove the client.

Use a controllable byte/frame proxy to delay, split, combine, or drop transport messages, plus a model stub that blocks on test-controlled gates. Native-module runners consume the same domain fixtures without inventing socket semantics. Use narrow internal barriers for atomic dispatch/pending-state races and snapshot publication boundaries that a proxy cannot force. Bounded waits report failure; sleeps are not proof of reaching a state.

Critical scenarios are listed by capability in the [implementation plan](implementation-plan.md#required-acceptance-evidence). Include labelled sentinel content from the first test. Display it through live events, snapshots where supported, and the actual Compose and UIKit paths. Have the model stub distinguish planner requests from legitimate processor and vetting requests. Confirm captured planner requests exclude it, including after phone write/command/fetch decisions that do not promote content. Explicit promotion is outside that test, and from an authenticated `control` phone it is the person's answer (decision 25).

Preserve baseline stdio details: events may precede responses; malformed input with a recoverable ID gets an error; unanswerable input gets no invented response ID and does not prevent a later valid request; EOF ends the child and refuses pending questions. Do not require a final event after EOF unless intentionally added to the contract.
