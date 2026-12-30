---
id: RPCVIEW
title: Shared session view
status: normative
governs:
  - crates/ui-bridge/src/view.rs
  - crates/view-wire/src/lib.rs
  - crates/ui-bridge/src/emit.rs
  - crates/ui-bridge/src/bridge.rs
  - crates/ui-bridge/src/running.rs
  - crates/ui-bridge/src/turn.rs
  - crates/ui-bridge/src/wire.rs
  - crates/ui-bridge/src/manifest.rs
  - crates/ui-bridge/src/control_link.rs
  - crates/sandbox/src/inspection.rs
  - packages/agent-client/src/common/wire.ts
  - packages/agent-client/src/common/interface.ts
  - packages/agent-client/src/common/view.ts
  - packages/agent-client/src/common/client.ts
documented-by: none (internal: the local RPC view is documented in ui/docs/phase-0-rpc-protocol.md for client authors)
---

## Scope

The opt-in Rust display view for fresh local bridge sessions, and the standalone TypeScript client
that applies it over stdio or as a client of the host that [local-host.md](local-host.md) describes. The view has no listener, native binding, recovery, or controller
model. The view does not grant authority. Exact action targets (RPCVIEW-6) apply to every client of
the bridge, and RPCVIEW-8 states what the local channel they arrive on is. A client that names no
turn in a cancel stops whatever is running.

## Clauses

<a id="RPCVIEW-1"></a>
### RPCVIEW-1: a client explicitly starts a supported view

`agent.info` and `agent.ready` advertise `capabilities.sessionView`: version 1, the
`session.view.start` operation, `fresh_session` scope, the four supported approval kinds
(`confirm`, `run`, `fetch`, `ask`), `resync: "session.view.resync"` and `retainedRows` (RPCVIEW-9). A runtime from before RPCVIEW-9 advertises `reconnect: false` in place of the last two. A client requiring the view checks this
field and refuses an absent or unsupported version; it must not infer the view from legacy events.

`session.view.start` requires a session handle and version 1. It works once, before a fresh
session's first turn. An unsupported version, repeated start, running session, saved resume, or
fork is refused. It emits `session.view.initial` before its successful response. The initial view
has sequence 0, turn 0, no rows or pending turn approval, and `idle` or `awaiting_trust` status.
Startup trust still uses the existing explicit local `trust.reply` operation; starting a view
never answers it. Manifest runs are unsupported on sessions with this view and are refused.

Legacy clients that do not start a view receive no view events. Their existing operations,
responses and event payloads retain their meaning.

`verified-by: bravebot_ui_bridge::fetch::a_session_view_cannot_start_during_a_turn`
`verified-by: bravebot_ui_bridge::fetch::a_session_view_cannot_start_after_completion_resume_or_fork`
`verified-by: bravebot_ui_bridge::fetch::the_session_view_orders_prompts_approvals_and_labelled_results`
`verified-by: bravebot_ui_bridge::fetch::session_views_keep_two_sessions_and_terminal_outcomes_separate`
`verified-by: bravebot_ui_bridge::fetch::a_legacy_session_emits_no_view_events`
`verified-by: bravebot_ui_bridge::fetch::a_view_started_after_trust_was_answered_opens_idle`

<a id="RPCVIEW-2"></a>
### RPCVIEW-2: Rust supplies ordered rows and authoritative status

Each `session.view.update` carries a consecutive per-session sequence number, current turn number,
status, pending approval or null, and replacement rows. Each row has a monotonically allocated
session-local ID, turn number, typed kind, original event name or null for a prompt, payload and
`resolved` flag. Replacements retain their ID and position. Clients replace the supplied rows and
status fields; they do not derive busy state or approval state from text or legacy events.

The connection lifetime, session handle, turn, and row ID identify a displayed item. These are
not durable identities. A request ID is unique within its session (RPCVIEW-6); the view adds no
stale-action protection beyond the targets that clause describes.

Accepted prompts produce rows before worker events. Rejected sends produce none. Composed prompts
use the same tag-only projection as saved history. Narration, quarantined previews, tool starts
and finishes, approvals, and terminal replies/errors produce rows. Other legacy events, including
audit, token counts, todos and phases, are outside version 1's transcript.

The engine gives each dispatch an id, `call`, from a counter, carried on both its start and its finish ([phase-0 Activity](../../ui/docs/phase-0-rpc-protocol.md)). A tool finish replaces the row of the running call with the same id, keeping its ID and position, so a call is one row in whichever order overlapping calls finish. No content of a call decides which row that is, because a call's target can be content from outside. A finish whose id names no running call, or that has no id, produces a row of its own. A turn's end forgets the calls it left running.

Status is `awaiting_trust`, `idle`, `running`, `waiting`, `completed`, `failed`, `cancelled`, or
`detached`. Terminal updates clear pending approvals. Completion publication and next-turn
eligibility share the emitter lock, so the next turn cannot publish ahead of the terminal update.
Closing a session detaches and removes its view; `detached` says nothing about worker termination,
save success, or rollback. EOF retains the existing process-ending behavior.

The bridge retains current view metadata, the pending payload and the most recent rows (RPCVIEW-9). A snapshot of them is sent on request and to a client that joins a session with the local host's `session.attach` ([HOST-11](local-host.md#HOST-11)). There is no incremental replay or late subscription. Connection loss ends the view, and a client must not claim recovered history.

`verified-by: bravebot_ui_bridge::fetch::the_session_view_orders_prompts_approvals_and_labelled_results`
`verified-by: bravebot_ui_bridge::fetch::session_views_keep_two_sessions_and_terminal_outcomes_separate`
`verified-by: bravebot_ui_bridge::emit::completion_is_eligible_before_publication_and_precedes_the_next_turn`
`verified-by: bravebot_ui_bridge::view::failures_have_authoritative_terminal_status`
`verified-by: bravebot_ui_bridge::view::a_finished_call_replaces_the_row_of_the_call_it_ends`
`verified-by: bravebot_agent::turn::each_call_is_announced_and_summarised_under_an_id_of_its_own`
`verified-by: bravebot_ui_bridge::wire::accepted_composed_prompts_cross_without_their_text`
`verified-by: bravebot_ui_bridge::view::a_terminal_update_clears_the_question_still_waiting`

<a id="RPCVIEW-3"></a>
### RPCVIEW-3: the existing approval implementation owns answers

The view reports a question's row ID, request ID, kind, supported flag and full existing wire
payload. Only `confirm`, `run`, `fetch` and `ask` are marked supported. Other question kinds remain
visible as unsupported; a client must use a capable local surface or cancel, never invent an
answer. This capability describes display support, not a remote authorization allowlist.

`Running` and `BridgeConfirmer` retain their ID/kind checks and single-use answers. Question
publication completes before an answer can consume it. A consumed question's resolved replacement
is published before waking the worker; cancellation also resolves the row. The resolved row keeps
its original payload and question kind. `resolved` means no answer is pending, not that the effect
was approved or succeeded. Wrong-kind and duplicate answers grant nothing.

`verified-by: bravebot_ui_bridge::view::approval_replacements_preserve_the_payload_and_kind`
`verified-by: bravebot_ui_bridge::fetch::the_session_view_orders_prompts_approvals_and_labelled_results`
`verified-by: bravebot_ui_bridge::fetch::session_views_keep_two_sessions_and_terminal_outcomes_separate`
`verified-by: bravebot_ui_bridge::fetch::a_yes_to_another_kind_of_question_does_not_send_a_fetch`

<a id="RPCVIEW-4"></a>
### RPCVIEW-4: display projection carries released payloads opaquely

The view copies complete released payloads, including labels, origin, reach, omissions and approval
fields. It selects transitions only from bridge-owned event names and identity/status metadata.
It neither inspects released text nor supplies display data to execution or planner input.

`view.rs` belongs beside the bridge under the [layering spec](layering.md)'s non-presentation constraint. Version 1 performs
no control-character or label-to-segment transform. A content-reading transform belongs in an allowed presentation module or crate, and placing it in this projection is forbidden. The phone's, `bravebot-session-presenter`, is such a crate, and lands with its tests and its layering rows ahead of the app that calls it. A rendering surface must still meet the [layering spec](layering.md)'s marking rules. The package's
terminal program escapes control, zero-width and bidirectional characters in its own diagnostic dump; it is not a
rendering surface and does not trigger extraction.

`verified-by: bravebot_ui_bridge::fetch::the_session_view_orders_prompts_approvals_and_labelled_results`
`verified-by: bravebot_ui_bridge::view::approval_replacements_preserve_the_payload_and_kind`

<a id="RPCVIEW-6"></a>
### RPCVIEW-6: an old answer or cancel cannot act on a later turn

A question's number is allocated from a counter that belongs to its session and is never reused,
so an answer meant for one question cannot match a later question in any turn or run of that
session. A session whose counter is spent asks no more questions, and a question not asked is
refused.

A turn or manifest run is stopped by the target it was started with, and a target is never handed
out twice. `turn.send` and `manifest.run` return it, and the session view carries the target of the
turn on screen. `turn.cancel` may name a target. A cancel that names a target other than the one
running, or one that has ended, stops nothing and answers `{ "cancelled": false }`; one that names
the running target answers `{ "cancelled": true }`. A cancel that names no target stops whatever is
running and answers `{}`. A `target` that is not a number is refused. A `turn` parameter is refused, because a cancel that ignored it would stop whatever is running. A target is unique within one bridge process; a restarted bridge counts again. A turn number could not do
this job: it repeats after `session.rewind`, so a delayed cancel for the old turn 3 would stop the
new turn 3, and a manifest run has no turn number of its own. A session with a view cannot start a run, so the view never has to carry a run's target; a bridge that lets one do so must report the run's target in the view.

`trust.reply` is taken once, while the session's startup question is waiting. A repeat, and any
answer to a session that was never asked, is refused with `no_such_request` before the session's
state is touched, so it neither replaces the trust already given nor waits behind a running turn.

`agent.info` and `agent.ready` advertise this as `capabilities.actionTargets`, version 1, with
`questionIds: session`, `cancel: expected_target` and `trust: once`. A bridge that does not
advertise it numbers questions per turn, takes a cancel for whatever is running, and accepts a
repeated trust answer, and a client talking to one must not claim the stronger protection.

`verified-by: bravebot_ui_bridge::targets_tests::a_cancel_naming_another_target_stops_nothing`
`verified-by: bravebot_ui_bridge::targets_tests::a_cancel_naming_the_running_target_stops_it`
`verified-by: bravebot_ui_bridge::targets_tests::a_cancel_naming_a_finished_target_stops_nothing`
`verified-by: bravebot_ui_bridge::targets_tests::a_cancel_naming_nothing_stops_whatever_is_running`
`verified-by: bravebot_ui_bridge::targets_tests::a_target_is_never_handed_out_twice`
`verified-by: bravebot_ui_bridge::targets_tests::a_target_that_is_not_a_number_is_refused_and_stops_nothing`
`verified-by: bravebot_ui_bridge::targets_tests::a_cancel_naming_a_turn_number_is_refused_and_stops_nothing`
`verified-by: bravebot_ui_bridge::rewind::a_turn_after_a_rewind_has_a_new_target_though_its_number_repeats`
`verified-by: bravebot_ui_bridge::targets_tests::a_repeated_trust_reply_does_not_wait_behind_a_running_turn`
`verified-by: bravebot_ui_bridge::manifest::a_run_is_stopped_by_its_own_target_and_by_no_other`
`verified-by: bravebot_ui_bridge::manifest::a_session_with_a_view_cannot_start_a_run`
`verified-by: bravebot_ui_bridge::targets_tests::the_bridge_advertises_what_it_promises_about_targets`
`verified-by: bravebot_ui_bridge::refusal::question_numbers_are_not_reused_by_a_later_turn_of_the_same_session`
`verified-by: bravebot_ui_bridge::refusal::a_session_with_no_question_numbers_left_refuses_to_ask`
`verified-by: bravebot_ui_bridge::fetch::a_later_turn_does_not_reuse_an_earlier_questions_number`
`verified-by: bravebot_ui_bridge::remembered_trust::a_repeated_trust_answer_is_refused_and_the_first_stands`
`verified-by: bravebot_ui_bridge::remembered_trust::a_trust_answer_cannot_be_changed_after_a_turn_has_used_it`

<a id="RPCVIEW-5"></a>
### RPCVIEW-5: the TypeScript client applies the view and decides nothing

`packages/agent-client` is the stdio client. It is an adapter over the Rust session client of
[session-client.md](session-client.md), built for WebAssembly ([session-wasm.md](session-wasm.md)): the
rules in the rest of this clause are that client's, and the package holds no second copy of them.
What the package adds is the connection and the clock, its own error classes, and
callbacks that cannot break the client. Its wire types are checked against the Rust types
through a contract file that a Rust test writes and compares. The client requires the advertised
capability and refuses a runtime that lacks version 1, before it creates a session. It starts the
view itself and never builds one from legacy events.

It applies each update by replacing the listed rows at their positions and replacing every status
field. A sequence that is not the next one asks for a snapshot (RPCVIEW-9) when the runtime offers one. Until the snapshot arrives, the view keeps its last received state, ignores updates, and refuses replies and sends without sending them. A gap the runtime cannot resynchronize, a refused resync, a resync answered before its snapshot, a malformed update, or the end of the connection ends that view at its last received state; it claims no recovery. It keeps at most `retainedRows` rows, the most recent, and counts the rest as omitted, as a snapshot does. It also leaves out the rows an update's `omitted` counts, and a lower count than it holds brings none back. A session that closed, or whose view ended, is let go of by the client: its subscription is dropped, and its view, startup question and devices stay readable as they were. It reports a close as a detached view
with worker termination and save success unknown. A failed close keeps the session registered for
view updates and connection-loss reporting, unless the bridge reports that the session is gone. Sessions open only in configured workspace ids, and a
request unanswered past its deadline ends the connection with its outcome unknown. A failed request
reports whether it was rejected, meaning refused with no effect, or unknown, meaning it may have
reached the bridge: a lost connection, a failed write, a deadline, or an internal bridge error. At
most 256 requests wait for an answer, with cancel and close exempt so a caller can always stop work,
and one request is at most 8 MiB; a request beyond either limit is refused before it is written.
Startup trust is sent only when a caller asks. No export of the package reaches raw dispatch or the connection, so these
rules hold for every caller. The client holds released payloads as received and branches on none of
them. Rust still decides every transition and every answer. Replies go to the displayed question:
the method comes from the pending kind Rust supplied, a stale request is refused without sending, a
question the client cannot answer is refused without being sent, and a run is answered once without
`remember`.

`verified-by: bravebot_ui_bridge::view::the_client_wire_contract_matches_the_rust_types`
`verified-by: by-construction (packages/agent-client/tests runs the shared scenarios under four chunkings, and drives a real bravebot-rpc against a model service of its own for accepted turns, trust deciding whether a write is asked about, approval and rejection of a write, a command and a fetch with different real effects, a typed and a declined answer to a question, cancellation, interleaved sessions, fetched bytes copied into a file, a write that lands when the session cannot be saved, close, EOF, malformed input and failing callbacks, with labelled rows carried whole in the scenarios, and runs the local program in scripts/local-client.ts against the same process; make check-agent-client runs it, and the Front end CI job runs that target)`

<a id="RPCVIEW-7"></a>
### RPCVIEW-7: the client names what Stop is for from values Rust reported

`AgentSession.cancel(target?)` names a target only when the runtime advertises
`cancel: expected_target`. The target is the one the caller gives, which is the `target` a send
returned, or else the target of the turn on screen. The only choice the client makes is which
reported value to send; it derives no target of its own. It names none, and so stops whatever is
running as Stop always has, in three cases: the runtime does not advertise it, a send has not been
answered so the target of the turn it starts is not yet known, or the view has ended and shows a
stale turn. A target the caller gives is never dropped: against a runtime that does not advertise it,
the cancel is refused with `UnsupportedError` and nothing is sent, since the runtime would stop
whatever is running instead. The result is `cancelled: true` or `false` as the bridge answered when a target was
named, and `null` when none was.

`verified-by: by-construction (packages/agent-client/test-fixtures/scenarios/cancel-names-the-target-on-screen.json, cancel-names-the-target-it-is-given.json, cancel-names-the-new-target-when-turn-numbers-go-back.json, cancel-while-a-send-is-unanswered-names-no-target.json and cancel-without-action-targets-names-no-target.json and send-with-a-target-that-is-not-a-count-is-refused.json run under four chunkings, and tests/real-rpc.test.ts drives a real bravebot-rpc through a delayed cancel for an earlier turn, a cancel after a rewind that numbers a turn again, and a cancel of the turn just sent)`

<a id="RPCVIEW-8"></a>
### RPCVIEW-8: the control channel has no name a tool could use

On Unix, a program that speaks to the bridge, or that a host launches to speak for a person, is started over an anonymous socket pair that the launcher creates (`control_link::launch`; Node's child processes make the same kind of pair for the existing clients). The launched program receives one end as its standard input and output, and the launcher keeps the other and closes its own copy of the first. No socket path, port, token or file names the channel. A program running as the same user, such as an approved command, a hook, or a process either of them left running after its parent exited, therefore has nothing to connect to, and nothing here tells a client from a tool by its user, its parent or its directory, because none of those differ.

The launcher takes the program and its arguments from the person's own configuration, never from a tool result, a workspace file or a program a tool can replace. A client that exits ends its channel, and a replacement is a new launch with a new pair chosen by the host. A program that was not launched this way cannot attach to a running host. `control_link::launch` is the Rust launcher for the persistent host, and its module is hidden from the crate's documentation. The Electron and TypeScript clients start the bridge through Node's child processes, which make the same kind of pair.

The bridge starts hooks, the `run` tool, shell-mode commands, MCP servers, language servers, the AWS CLI and its probes with null, piped or file standard streams, so none hands a program it starts the channel. A descriptor of the channel that reached a tool would let it read what the person sends or put lines into what the person reads, and is a defect.

Three limits belong to the launcher and the bridge. First, creating a socket pair is not one atomic step on every system: macOS marks the descriptors close-on-exec in a second step, so a process another thread starts in between inherits them and the bridge hands them on to its tools. The creation of a channel (`bravebot_sandbox::process::creating_a_channel`) and every start of a program by a crate the bridge links (`starting_a_program`) therefore take one gate, one at a time: a start creates the pipes of its own standard streams inside `spawn`, so two starts overlapping could leave one holding the other's pipe ends. The gate is held until the program has started, because the standard library offers no narrower point. Under the gate and immediately before the fork, a start completes the first-use initialisation of libSystem's notification state on macOS (`settle_libsystem`): a forked child runs that library's atfork handler, which aborts with "os_once_t is corrupt" when another thread is inside the first use at the moment of the fork, and the program ends with signal 9 before it reaches `exec`. The call waits for an initialisation another thread has under way, so the state is made for every later fork. Only that library's state is settled; another atfork handler with a once-initialiser of its own is not. The gate is not reentrant, and entering it again panics. The pipes the agent makes for a stage's standard streams are made under the same gate. A host that starts programs another way takes it too. `bravebot-rpc`, `bravebot-acp`, `bravebot-host` and `bravebot`, for every command including `bravebot acp`, mark every inherited descriptor other than standard input, output and error close-on-exec at startup, before any thread exists (`process::withhold_inherited_descriptors`), so a descriptor whoever started one left open, such as a socket a CI runner leaves open, reaches none of the programs it starts. Descriptors made in two steps outside the gate, such as the TCP and TLS sockets to a model endpoint, are not covered: a program started in the window can inherit one, and because the non-dumpable mark does not survive `execve`, a tool holding a leaked descriptor can be inspected. Second, on Linux a pipe can be reopened by path through `/proc/<pid>/fd` by the same user and a socket cannot, so a launcher uses a socket pair, as the child processes of Node do. Third, on Linux a process of the same user can copy a descriptor out of the bridge with `pidfd_getfd`, or attach with `ptrace`, when the kernel's ptrace policy allows it, so each binary that speaks over its own standard input and output (`bravebot-rpc` and `bravebot-acp`) marks itself non-dumpable at startup (`inspection::refuse_same_user_inspection`) and says on standard error when that fails. The protection takes effect when `main` begins, so a process already positioned to act before that is outside the claim. A host that enables control of real sessions reads that outcome and treats a failure to set the mark on Linux as the channel not being safe. The mark also stops the developer who started the bridge from attaching `strace` or `gdb` to it and makes its `/proc/<pid>` entries belong to root; a debugger has to be started with the bridge, or run with `CAP_SYS_PTRACE`. A debugger on macOS, or a process with the same user's rights to read another process's memory by other means, is outside this clause. Windows is not covered. The `pidfd_getfd` attack counts only where it also works against a process of the same user that did not refuse it and that, like the bridge, is not a descendant of the attacker. Where the kernel's ptrace policy refuses it against every such process (Yama `ptrace_scope` 1 or above), the test says the attack was not exercised, and passes. Where it does not (`ptrace_scope` 0, or no Yama), the test fails unless an attacker a hook started copied from that process and nothing from the bridge. An attacker an approved command started is confined, and on Linux the confinement refuses `pidfd_getfd` against every process, so its run is not held to this.

`verified-by: bravebot_ui_bridge::control_boundary::a_program_a_hook_leaves_running_cannot_reach_the_channel`
`verified-by: bravebot_ui_bridge::control_boundary::a_program_an_approved_command_leaves_running_cannot_reach_the_channel`
`verified-by: bravebot_ui_bridge::control_boundary::the_channel_has_no_name_and_each_launch_gets_its_own`
`verified-by: bravebot_ui_bridge::control_boundary::the_channel_ends_when_the_client_exits_and_a_replacement_gets_a_new_one`
`verified-by: bravebot_ui_bridge::control_boundary::a_program_started_afterwards_inherits_no_part_of_the_channel`
`verified-by: bravebot_ui_bridge::control_boundary::a_launch_waits_for_a_program_being_started`
`verified-by: bravebot_ui_bridge::control_boundary::programs_started_while_channels_are_created_hold_no_socket`
`verified-by: bravebot_ui_bridge::control_boundary::programs_a_host_starts_hold_no_end_of_the_channels_it_created`
`verified-by: bravebot_ui_bridge::control_boundary::an_mcp_server_a_host_starts_holds_no_end_of_the_channels_it_created`
`verified-by: bravebot_ui_bridge::control_boundary::a_socket_the_bridge_was_started_with_reaches_none_of_the_programs_it_starts`
`verified-by: bravebot_cli::acp::acp_gives_a_descriptor_it_was_started_with_to_none_of_the_programs_it_starts`
`verified-by: bravebot_agent::spawn_gate::a_hook_waits_for_a_channel_being_created`
`verified-by: bravebot_agent::spawn_gate::a_run_stage_waits_for_a_channel_being_created`
`verified-by: bravebot_agent::spawn_gate::a_shell_mode_command_waits_for_a_channel_being_created`
`verified-by: bravebot_sandbox::process::a_start_waits_for_a_channel_being_created`
`verified-by: bravebot_sandbox::process::a_start_settles_libsystem_once_with_the_gate_held_before_the_fork`
`verified-by: bravebot_sandbox::process::each_start_settles_libsystem_for_itself`
`verified-by: bravebot_sandbox::windows::a_stage_start_waits_for_a_channel_being_created`
`verified-by: bravebot_bedrock::credentials::a_start_of_the_cli_waits_for_a_channel_being_created`
`verified-by: bravebot_lsp::server::a_server_start_waits_for_a_channel_being_created`
`verified-by: bravebot_sandbox::inspection::the_kernel_marks_the_process_non_dumpable`
`verified-by: bravebot_ui_bridge::layering::every_binary_that_speaks_over_its_own_stdio_marks_itself_non_dumpable`
`verified-by: bravebot_ui_bridge::layering::every_binary_here_withholds_inherited_descriptors_at_startup`
`verified-by: bravebot_ui_bridge::layering::every_program_the_bridge_process_starts_goes_through_the_spawn_gate`
`verified-by: bravebot_agent::spawn_gate::a_usability_stage_waits_for_a_channel_being_created`
`verified-by: bravebot_agent::spawn_gate::the_login_probe_waits_for_a_channel_being_created`
`verified-by: bravebot_ui_bridge::control_boundary::copying_nothing_out_of_the_bridge_proves_nothing_where_the_attack_never_worked`
`verified-by: bravebot_ui_bridge::control_boundary::the_attack_must_work_where_the_kernel_lets_a_process_reach_its_peers`
`verified-by: bravebot_sandbox::inspection::a_failed_remedy_is_said_with_its_error`

<a id="RPCVIEW-9"></a>
### RPCVIEW-9: a snapshot holds the most recent rows and says how many it leaves out

The view keeps its current state and its most recent rows, at most `retainedRows` (256) and at most 4 MiB of them as serialized JSON. A row an update sends is kept whatever its length unless the rows kept that the update does not send already exceed 4 MiB, so a client keeps a long row it is sent, and one that asks straight after a long reply is sent it. A sent row that is older than more than 4 MiB of other rows is dropped with them and counted in `omitted`. The rows kept are therefore never more than 4 MiB and the rows of the latest update. Only each row's serialized length is measured: no payload is read, compared or altered to decide what is kept, and the length decides only how many of the oldest rows are dropped. Each update carries `omitted`, the count of rows from the first that the view no longer keeps, and a client leaves those out too, so it holds what a snapshot at the same sequence holds without measuring anything. A row that falls out of the bound is not kept again when it changes. The update that changes it is still sent, with its id. The pending question is kept whole outside the rows, so a question whose row has fallen out can still be shown and answered. Approval resolutions are kept as rows with `resolved` set, under the same bound.

`session.view.resync` takes a session handle and answers `{ "version": 1, "sequence": n, "omitted": k }` for an open session that has a view, after sending `session.view.snapshot`. A snapshot has the shape of an update, with the retained rows in id order, and `omitted`, how many rows before the first it leaves out. Because row ids count from 1, those are ids 1 to `omitted`. The snapshot is written under the lock every update takes, so each later update has the next sequence after the snapshot's, and applying them leaves a client holding what a later snapshot holds. A session whose startup question is unanswered sends `trust.request` again after the snapshot. A resync grants nothing and answers nothing: a question is answered only by its reply.

`verified-by: bravebot_ui_bridge::view::a_snapshot_keeps_the_most_recent_rows_and_the_question_waiting`
`verified-by: bravebot_ui_bridge::view::a_view_keeps_its_most_recent_rows_within_a_byte_budget_and_says_how_many_it_left_out`
`verified-by: bravebot_ui_bridge::view::a_row_larger_than_the_byte_budget_is_kept_only_while_it_is_the_newest`
`verified-by: bravebot_ui_bridge::view::a_row_larger_than_the_byte_budget_is_dropped_by_an_update_that_does_not_send_it`
`verified-by: bravebot_ui_bridge::view::a_row_replaced_by_a_later_state_counts_once_toward_the_byte_budget`
`verified-by: bravebot_ui_bridge::view::a_long_later_state_of_an_older_row_is_kept_by_the_update_that_sends_it`
`verified-by: bravebot_ui_bridge::view::rows_kept_stay_within_the_byte_budget_and_the_latest_update`
`verified-by: bravebot_ui_bridge::control_tests::a_client_that_applies_the_updates_after_a_snapshot_holds_what_a_later_snapshot_holds`
`verified-by: bravebot_ui_bridge::host_process::a_client_that_returns_is_sent_the_rows_it_missed_and_each_update_after_them`
`verified-by: bravebot_ui_bridge::view::the_client_wire_contract_matches_the_rust_types`
`verified-by: by-construction (packages/agent-client/tests/client.test.ts recovers a missed update from a snapshot, refuses actions while one is awaited, and ends the view when a resync is refused or the runtime offers none; the scenarios under packages/agent-client/test-fixtures/scenarios run through the adapter, and bravebot_session_client::view::tests holds the row bound, the rows left out and the omitted count an update carries)`

<a id="RPCVIEW-10"></a>
### RPCVIEW-10: every send carries a message id its client gave it

`turn.send` takes a required `messageId`: 1 to 64 ASCII letters, digits, `-` or `_`. A request without one, or with any other value, is refused with `bad_request` before a turn starts, and the model is sent nothing. A client gives each Send action a new id. An id needs to be new only within its session handle: the ACP adapter numbers each session's prompts from `acp-1`, and a new handle starts again. The desktop window, the desktop's own bot and summoned turns, and the TypeScript client generate random ids. The local host offers `messageId` on `turn.send`. A turn a watch starts has no client and carries no id. What the bridge does with an id it has been sent before is RPCVIEW-11.

`verified-by: bravebot_ui_bridge::host_process::a_send_without_a_message_id_is_refused_before_a_turn_starts`
`verified-by: bravebot_ui_bridge::wire::a_message_id_is_a_short_ascii_word_and_is_required`
`verified-by: by-construction (packages/agent-client/tests/client.test.ts checks that two sends carry two ids of the accepted shape; ui/scripts/summons.test.mjs checks the same for a summoned turn and ui/scripts/sanitise.test.mjs that a window's id reaches the agent unchanged; the ACP suite sends every prompt through the bridge, which refuses one without an id)`

<a id="RPCVIEW-11"></a>
### RPCVIEW-11: a send repeated under its id is given the first answer, and a lookup says what that was

The bridge records each `turn.send` of an open session under its `messageId`, with a SHA-256 digest of the request's parameters and the answer it was given: the `turn` and `target` it started, or the error that refused it. A send whose id is recorded starts no turn. When its parameters have the recorded digest it is given the recorded answer again, and when they differ it is refused with `bad_request`. A refusal is recorded as an acceptance is, `turn_in_flight` included, so a client that sends again after one gives the new send a new id. A send refused before its session is found, for a `messageId` that is not one or a handle the bridge does not have, is not recorded. Every refusal after that is recorded, except the refusal of other parameters under a recorded id and the refusal at the limit below, which leave the record as it was. Only the digest is kept, so a long prompt or a pasted picture holds no memory in the record. The parameters are the request the person's own client sent, the bytes the turn would start from, so comparing their digest is not a decision taken from untrusted content.

A session records at most 4096 sends. A send with a new id past that is refused with `bad_request` before a turn starts, and no record is dropped to make room, so an id a client may send again is never forgotten. A lookup of an id refused at the limit answers `not_received`. Records last while the session is open and are not saved: a resume or a fork is a new handle with none. A rewind keeps the handle and its records, so a lookup can answer with a turn number the rewind has since given to a later turn. Its `target` is never given out twice.

`turn.lookup` takes `session` and `messageId`. It answers `{ "state": "accepted", "turn": n, "target": t }`, `{ "state": "refused", "error": { "code": c, "message": m } }`, or `{ "state": "not_received" }` when the session has no record of the id. The answer does not depend on the view's rows, so a send whose row has been dropped is still found. It says whether a turn started, not how the turn ended, which the view and the turn's events say. A handle the bridge does not have is refused with `no_such_session`, which is what a lookup gets after the bridge restarts or the session closes, so a client takes that as unknown and never as not sent. The bridge serves one request at a time and records a send before its answer is written, so no lookup finds a send part-way through. A send still on its way when a lookup answers `not_received` is answered from the record of the retry that follows. The local host offers `turn.lookup` to every connection attached to the session. The records belong to the session, so a lookup from any of them finds a send another of them made.

`verified-by: bravebot_ui_bridge::host_process::a_send_repeated_under_its_id_runs_one_turn_and_a_lookup_says_what_it_was_given`
`verified-by: bravebot_ui_bridge::dispatch::a_send_refused_under_an_id_is_refused_again_under_it`
`verified-by: bravebot_ui_bridge::sends::an_accepted_send_answers_again_and_other_parameters_are_refused`
`verified-by: bravebot_ui_bridge::sends::a_refused_send_is_refused_again_and_looked_up_as_refused`
`verified-by: bravebot_ui_bridge::sends::a_new_send_past_the_limit_is_refused_and_no_record_is_dropped`
`verified-by: bravebot_ui_bridge::sends::a_repeat_with_its_keys_in_another_order_is_the_same_send`
`verified-by: bravebot_ui_bridge::host::an_attached_connection_acts_on_a_session_and_another_may_join_it_or_close_one_left`
`verified-by: by-construction (crates/ui-bridge/src/sends.rs holds no rows, and turn.lookup in crates/ui-bridge/src/bridge.rs reads the record alone and not the view)`

<a id="RPCVIEW-12"></a>
### RPCVIEW-12: the TypeScript client joins a session and starts its view from the snapshot

`instance()` asks the local host for `instance.info` and returns the instance and each session the host holds, with its state, whether it is working, and whether this connection is attached to it. A listing in another shape is refused with a protocol error. A caller that saved an instance compares it with the one returned; a different value means the host restarted and the sessions it knew are gone. The client compares none itself.

`attach(session)` sends `session.attach` ([HOST-11](local-host.md#HOST-11)) with only the handle. A session the client already holds is refused with `bad_request`, and nothing is sent. The client registers the session before it sends, because the host writes the snapshot before its answer, and starts the view from that snapshot: its sequence, turn, target, status, pending question, rows and `omitted`. Updates after it apply as RPCVIEW-5 says, and a startup question the host sends again is offered as `startupTrust` and answered only when a caller asks. A snapshot starts a view only while an attach is unanswered; one that arrives for a session with no view at any other time is a protocol error. An answer that arrives before the snapshot is a protocol error. A refusal leaves nothing registered, so a later attach is sent. After an answer without a valid snapshot the client drops the session, but the host has already attached this connection. A later attach from it is refused, and the session's events reach no session object, until the connection ends. The client does not close the session, because that would end the session the caller asked to join. The session object of the ended connection stays ended with `connection_lost`; `attach` returns a new one. `bravebot-rpc` without a host refuses both methods with `bad_request`. A view that arrives `detached` without a close of this client's own means another attached client closed the session: the view ends with `detached` and the client drops the session, so a later attach of that handle is sent. The client has no operation that takes a session over from another client, because every attached client may act.

`verified-by: by-construction (packages/agent-client/tests/client.test.ts starts a joined view from the snapshot at its sequence with its omitted count and applies the next update, offers a startup question sent after the snapshot, refuses a snapshot that arrives before the initial view of a session being created, refuses a second attach of a held session without sending, leaves nothing registered after an answer without a snapshot or a refusal, drops a session whose view arrives detached so a later attach is sent, and refuses an instance listing in another shape)`
`verified-by: bravebot_ui_bridge::session_client::a_phone_that_connects_again_joins_from_the_snapshot_and_settles_a_send_cut_off`

<a id="RPCVIEW-13"></a>
### RPCVIEW-13: the TypeScript client reports a send cut off with its id, looks it up, and resends it only when it was not received

A send whose failure leaves its outcome unknown (a lost connection, a failed write, a deadline or an `internal` error) fails with `UnknownSendError`, which carries the message id it went out under. A refused send fails with an `RpcError` whose outcome is `rejected`. `messageStatus(id)` sends `turn.lookup` (RPCVIEW-11) with the session handle and the id and returns `accepted` with its turn and target, `refused` with its error, or `not_received`. A send that failed with `internal` is recorded with that failure, so its lookup answers `refused` with the code `internal`, and the turn may have partly run. An answer in another shape is a protocol error. Any failure of the lookup, `no_such_session` included, leaves the outcome unknown.

`resend(id, text)` sends `turn.send` under the given id. It is refused locally with `StaleActionError`, and nothing is sent, unless the latest lookup of that id on this session object answered `not_received`. Each such answer allows one resend. A later lookup removes it unless it too answers `not_received`, including a lookup that fails. The client never resends on its own. Neither the client nor the bridge checks that the text is the one first sent: the bridge has no record of the id, so it starts a turn with the text it is given. To settle a send after reconnecting, a caller compares the instance from `instance()` with the one it saved, attaches, and looks the id up. A changed instance means the handle may name another session, so the caller does not look up or resend. Keeping a pending send across a restart of the app is not part of the client.

`verified-by: by-construction (packages/agent-client/tests/client.test.ts checks that a send cut off by the connection ending or answered with internal fails with UnknownSendError carrying the id on the wire and a refused send does not, that a lookup sends the handle and id, reads each of the three answers and refuses other shapes, and that a resend is refused without sending before any lookup, for another id, a second time after one not_received, and after a later lookup that answered accepted or refused, was refused, or answered in another shape)`
`verified-by: bravebot_ui_bridge::session_client::a_phone_that_connects_again_joins_from_the_snapshot_and_settles_a_send_cut_off`

<a id="RPCVIEW-14"></a>
### RPCVIEW-14: the view names the host client that acted last

Every update and snapshot carries `actor`: the name the person gave a host client on the host's command line ([HOST-1](local-host.md#HOST-1)), or null. A send that starts a turn, an answer that lands on a waiting question and a trust answer set it to the name of the client that sent them, in the update they cause. A cancel of a turn that is running or waiting sets it to the client that sent it, and the update that ends the turn carries it; a second cancel, and a cancel of a turn that has ended, change nothing, and an answer that arrives after a cancel is refused with `no_such_request` and credits nobody. An update that is not an action of a client, such as a row the turn adds, keeps the name. A question refused because no attached client that can answer its kind is left sets it to null, so the view does not credit the client that sent the turn with a refusal. A reply refused because the question was not waiting, a cancel of work that is over, and a request that fails change nothing. A bridge not run by the host has no client names, so its `actor` is always null. The name is chosen by the person on the host's command line and is never a word a session, a file or a server wrote. Clients show it or ignore it; the host does not read it back.

`verified-by: bravebot_ui_bridge::view::the_view_names_the_client_of_the_last_action_that_took_effect`
`verified-by: bravebot_ui_bridge::host_process::each_action_names_the_client_that_took_it`
`verified-by: bravebot_ui_bridge::host_process::a_cancel_names_the_client_that_stopped_the_turn`
`verified-by: bravebot_ui_bridge::host_process::a_cancel_while_a_question_waits_keeps_the_name_of_the_client_that_cancelled`
`verified-by: bravebot_ui_bridge::host_process::a_question_refused_because_its_answerer_left_names_no_client`
`verified-by: bravebot_ui_bridge::host_process::a_trust_answer_names_the_client_that_gave_it`
`verified-by: bravebot_ui_bridge::control_tests::an_answer_after_a_cancel_is_refused_and_credits_nobody`
`verified-by: by-construction (the shared scenarios cover an actor that is a string or null, and tests/client.test.ts holds the name through the updates that follow; the contract file packages/agent-client/test-fixtures/wire-contract.json is checked against the Rust types by the first test above)`
