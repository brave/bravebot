---
id: CLIENT
title: The session client in Rust
status: normative
governs:
  - crates/session-client/Cargo.toml
  - crates/session-client/src/lib.rs
  - crates/session-client/src/client.rs
  - crates/session-client/src/framing.rs
  - crates/session-client/src/view.rs
  - crates/session-client/src/wire.rs
  - crates/session-client/src/reply.rs
  - crates/session-client/src/error.rs
  - crates/session-client/src/replay.rs
  - crates/session-client/src/pairing.rs
  - crates/session-client/src/link.rs
  - crates/session-client/src/link_tests.rs
  - contrib/check-mobile.py
  - contrib/check-wasm-graph.py
  - crates/ui-bridge/tests/session_client.rs
  - crates/session-client/recordings/one-turn.json
  - crates/session-client/src/scenarios.rs
  - crates/session-client/src/tests.rs
  - packages/agent-client/test-fixtures/README.md
documented-by: none (internal: no phone app links the client yet, and nothing a person runs uses it)
---

## Scope

The client of a bridge session or of the local host, in Rust, that the phone apps link: reading and writing the newline-delimited JSON the bridge speaks, matching each answer to its request, applying the session view the bridge computes ([session-view.md](session-view.md)), joining a session the host holds ([local-host.md](local-host.md)), and a message id on every send with its lookup. It does what the TypeScript client in `packages/agent-client` does, and both play the same scenarios in `packages/agent-client/test-fixtures/scenarios`. This crate is to be the one implementation of those rules: [item 6 of the mobile plan](../design/mobile/implementation-plan.md#6-move-the-desktop-and-the-host-test-client-onto-the-rust-client) makes the TypeScript client an adapter that calls it, and until then the second copy is a known cost below.

The phone's side of a connection to the host is here too: checking the host's key against the pin, the phone's certificate, reading an invitation and pairing, answering the host's heartbeat and writing a blank line at each tick of a keepalive, and telling apart why the host refused a join. Each is computed with the functions the host checks the same thing with, from `bravebot-listener`. So is the paired phone's connection over the life of the app, the link: when it connects, what it does when a connection ends, joining again the sessions it held, and keeping a send through a restart of the app.

Not here: the bindings the platforms call the client through, which [session-bindings.md](session-bindings.md) covers, and the screens, which decide when to offer the person a Join again, a retry or a discard.

## Clauses

<a id="CLIENT-1"></a>
### CLIENT-1: the client opens no connection and calls nothing while it holds its state

The client is given a transport, which writes one line, and the platform passes it the bytes it reads. It opens no connection, starts no task and keeps no timer. A request's deadline is run by a timer the platform gives it, and with none a request waits until its answer or the end of the connection. Each operation is a future that settles when its answer is read, and can be started and run on any thread. The client lets go of its state before it writes a line, calls a listener, a diagnostic hook or the close hook, sets or cancels a deadline, or wakes a task, so a transport may answer from inside its write and a listener may read the view or act on it. Lines are applied in the order they were read: a read that arrives while another call is applying lines, from another thread or from a transport answering inside a write, adds its lines after the ones before them and leaves them to that call. So a listener may start an operation but does not wait for its answer, which is read after the listener returns, and a panic that unwinds out of applying lines leaves the lines still queued to the next read. A listener or hook that panics, in a build that unwinds, is reported to the diagnostic hook, and the writes and wake-ups queued with it go ahead. An operation does its part of the work as each answer is read, so a caller that stops waiting leaves no session half joined and no new session open with no view.

The connection's own work is the platform's to do from one thread at a time, the one that reads the connection: passing the bytes it reads, saying the transport ended, and running a deadline the timer set. A platform does this from the loop that reads its socket, a single coroutine dispatcher on Android or a serial dispatch queue on iOS. One exception is part of the contract: a transport may read the answer to a line inside its write and pass it to the client then, from whichever thread wrote the line, and that read is applied after the lines read before it, as the paragraph above says. The bytes it passes are the next bytes of the stream, after every byte passed before them, since the client splits lines from one stream. The replay transport answers this way. Beyond that, the client holds to the rules above when two of these arrive from different threads, but a platform does not rely on it. Starting an operation, reading the view, subscribing and unsubscribing, and polling an operation's future may be done from any thread, beside the connection's. A session's listeners are told its view again when a reply settles, since what the client holds as being answered then changes.

`verified-by: bravebot_session_client::tests::a_missed_update_is_recovered_and_the_updates_after_it_leave_what_a_later_snapshot_holds`
`verified-by: bravebot_session_client::tests::a_listener_may_read_the_view_while_it_is_told_of_a_change`
`verified-by: bravebot_session_bindings::tests::an_action_given_up_before_it_returns_leaves_its_control_working`
`verified-by: bravebot_session_client::replay::lines_answered_inside_a_write_are_applied_after_the_lines_read_before_them`
`verified-by: bravebot_session_client::tests::a_read_from_another_thread_while_lines_are_applied_is_applied_after_them`
`verified-by: bravebot_session_client::tests::a_panic_while_lines_are_applied_leaves_later_reads_applied`
`verified-by: bravebot_session_client::tests::a_view_replaced_before_a_listener_is_told_of_it_is_not_told`
`verified-by: bravebot_session_client::tests::a_view_another_thread_sets_while_a_listener_is_busy_is_told_after_it`
`verified-by: bravebot_session_client::tests::the_operations_are_futures_another_thread_can_run`
`verified-by: by-construction (the connection's own work comes from one thread by the platform's contract, which crates/session-client/src/client.rs states on Transport, Timer, Client::receive and Client::transport_closed; the tests that pass reads and ends from a second thread hold the client to the same rules beyond it)`
`verified-by: bravebot_session_client::tests::a_listener_that_panics_is_reported_and_the_resync_queued_with_it_is_still_written`
`verified-by: bravebot_session_client::tests::a_join_whose_caller_stopped_waiting_is_dropped_when_the_host_refuses_it`
`verified-by: bravebot_session_client::tests::a_new_session_whose_caller_stopped_waiting_is_started_or_closed`
`verified-by: bravebot_session_client::reply::a_reply_waits_until_its_answer_is_set_and_hands_back_the_waiting_tasks_waker`

<a id="CLIENT-2"></a>
### CLIENT-2: lines are split on the newline byte, and a line that cannot be read is reported without its text

A read is not a message. Lines end at a newline byte, so a read that ends inside a line, or inside a character, leaves the rest for the next read. Blank lines are skipped. A line that is not JSON, or JSON that is not an event or an answer, is reported to the diagnostic hook by its length or its fault, never by its text, and the lines after it are read. A response that matches no request is reported and dropped. More than 16 MiB without a newline ends the connection.

`verified-by: bravebot_session_client::framing::a_line_split_across_reads_is_delivered_once_whole`
`verified-by: bravebot_session_client::framing::several_lines_in_one_read_arrive_in_order_and_a_trailing_fragment_waits`
`verified-by: bravebot_session_client::framing::a_character_split_across_reads_is_whole_in_its_line`
`verified-by: bravebot_session_client::framing::a_line_past_the_limit_without_a_newline_is_refused_and_forgotten`
`verified-by: bravebot_session_client::tests::unreadable_lines_and_unmatched_responses_are_reported_without_their_text_and_do_not_disturb_later_ones`
`verified-by: bravebot_session_client::tests::an_unterminated_flood_ends_the_connection`

<a id="CLIENT-3"></a>
### CLIENT-3: answers are matched by id, within limits, and a failure says whether the request may have acted

Each request carries the next id, and its answer is matched by that id in whatever order answers arrive. An event written before the answer to the request that caused it is applied first, and what an answer must register before the lines after it are read, such as the session `session.new` opened, is registered as the answer is read. A request longer than 8 MiB of UTF-8, the length the host itself allows a line, is refused, and so is one past 256 waiting at once, apart from a cancel, a close and a resync; both are refused without sending, as rejected, and the size is checked first. A failed write fails its request alone, as unknown. A bridge error is a rejection, except `internal`, which is unknown. A request with no answer within its deadline ends the connection, since a later answer could not be trusted to be its own; a deadline that passes while lines read before it wait to be applied waits behind them, and ends nothing if they answer the request, and one that passes with no line waiting ends the connection at once, even while another thread is busy applying lines. The end of the connection fails every waiting request as unknown, writes none it has failed whose line had not yet gone out (with the one exception under Known costs), ends every view with `connection_lost`, and refuses later requests; nothing is retried. An end the transport reports while lines read before it wait to be applied, on any thread, waits until they are applied, so an answer read before the end still settles its request.

`verified-by: bravebot_session_client::tests::responses_are_matched_by_id_not_by_the_order_requests_were_made`
`verified-by: bravebot_session_client::tests::a_request_past_the_size_limit_or_the_waiting_limit_is_refused_without_sending`
`verified-by: bravebot_session_client::tests::a_cancel_and_a_close_are_sent_while_the_waiting_limit_is_reached`
`verified-by: bravebot_session_client::tests::a_resync_refused_before_it_is_written_is_the_last_view_a_listener_is_told_of`
`verified-by: bravebot_session_client::tests::a_failed_write_fails_that_request_alone_with_an_unknown_outcome`
`verified-by: bravebot_session_client::tests::a_request_with_no_answer_within_its_deadline_ends_the_connection_and_an_answered_one_leaves_none`
`verified-by: bravebot_session_client::tests::a_deadline_passed_while_its_answer_waits_to_be_applied_ends_nothing`
`verified-by: bravebot_session_client::tests::a_deadline_passed_with_no_line_waiting_ends_the_connection_while_the_applier_is_stuck`
`verified-by: bravebot_session_client::tests::a_deadline_is_run_or_taken_back_when_its_request_ends_however_it_ends`
`verified-by: bravebot_session_client::tests::a_request_whose_write_failed_leaves_no_deadline_behind_to_close_the_connection_later`
`verified-by: bravebot_session_client::tests::ending_the_connection_fails_every_request_in_flight_and_refuses_new_ones`
`verified-by: bravebot_session_client::tests::a_request_failed_by_the_connections_end_before_it_is_written_is_not_written`
`verified-by: bravebot_session_client::tests::a_request_failed_while_its_deadline_is_set_is_not_written`
`verified-by: bravebot_session_client::tests::an_end_read_while_another_thread_applies_lines_waits_behind_the_lines_before_it`
`verified-by: bravebot_session_client::tests::an_end_reported_inside_a_write_on_the_applying_thread_waits_behind_the_lines_it_read`
`verified-by: bravebot_session_client::scenarios::the_shared_scenarios_pass_under_every_chunking`

<a id="CLIENT-4"></a>
### CLIENT-4: the client carries every payload whole and reads none

A row's `data`, the pending question's `data` and the startup question are kept as the bridge sent them, with their labels, and handed to whoever reads the view. The client reads the fields of a row, an update and a question that the view's shape defines, and nothing inside a payload: no payload decides what it sends, what it keeps or whether it tells a listener. A view is replaced, never changed in place. A listener is told when the view is replaced and when the devices watching the session change. A session's listeners are told of its views in the order they were set, by one thread at a time, and not of a view already replaced by the time its turn comes, so the last view a listener is told of is the session's own.

`verified-by: bravebot_session_client::wire::a_rows_payload_is_carried_whole`
`verified-by: bravebot_session_client::tests::a_listener_is_told_when_the_devices_watching_change`
`verified-by: bravebot_session_client::scenarios::the_shared_scenarios_pass_under_every_chunking`
`verified-by: by-construction (crates/session-client/src/wire.rs reads a row and a question into the shape's fields and keeps data as a JSON value; no code outside the tests in crates/session-client/src indexes into a row's data, the question's data or the startup question)`

<a id="CLIENT-5"></a>
### CLIENT-5: the view starts at sequence 0 and each update applies in order

A created session's view starts from `session.view.initial` at sequence 0, with no repeated row id. Each update must have the next sequence. It replaces each row it sends at that row's position, appends a new one, and replaces every status field. It leaves out the rows its `omitted` counts, and a lower count than the view holds brings none back. At most the runtime's `retainedRows` are kept, the most recent, and the rest are counted as omitted. A view that arrives `detached` ends. A malformed update, one without a `pending` field among them, ends the view at its last state with `protocol_error`. An update from a runtime that sends no `target` or `omitted` reads as target 0 and nothing omitted.

`verified-by: bravebot_session_client::view::a_row_is_replaced_at_its_position_and_a_new_one_is_appended`
`verified-by: bravebot_session_client::view::a_sequence_that_is_not_the_next_ends_the_view_at_its_last_state`
`verified-by: bravebot_session_client::view::the_rows_are_bounded_to_the_most_recent_and_the_rest_counted_as_omitted`
`verified-by: bravebot_session_client::view::the_omitted_count_an_update_carries_is_followed_and_a_lower_one_brings_nothing_back`
`verified-by: bravebot_session_client::view::a_detached_status_ends_the_view_and_a_start_that_is_not_sequence_0_is_refused`
`verified-by: bravebot_session_client::wire::an_update_from_an_older_runtime_reads_with_no_target_and_no_omitted_count`
`verified-by: bravebot_session_client::wire::a_field_of_the_wrong_kind_is_a_protocol_fault`
`verified-by: bravebot_session_client::wire::a_row_without_data_or_with_an_unknown_kind_is_a_protocol_fault`
`verified-by: bravebot_session_client::scenarios::the_shared_scenarios_pass_under_every_chunking`

<a id="CLIENT-6"></a>
### CLIENT-6: a missed update asks for a snapshot, and until it arrives the view acts on nothing

When the runtime offers a snapshot on request, an update whose sequence is not the next one sends `session.view.resync`. Until the snapshot arrives the view keeps its last state, ignores updates, and refuses sends and answers as stale without sending them. The snapshot replaces the view, and the updates after it apply to it; one older than the view ends it. A resync the runtime refuses, or answers before its snapshot, ends the view as a sequence gap. A gap found after a snapshot asks again, and the answer to the earlier resync does not end the view waiting for the later one. A runtime that offers no snapshot ends the view at a gap without asking for one.

`verified-by: bravebot_session_client::tests::a_missed_update_is_recovered_and_the_updates_after_it_leave_what_a_later_snapshot_holds`
`verified-by: bravebot_session_client::tests::a_runtime_from_before_snapshots_ends_the_view_at_a_gap_without_asking_for_one`
`verified-by: bravebot_session_client::view::a_resyncing_view_ignores_updates_and_a_snapshot_replaces_it`
`verified-by: bravebot_session_client::view::a_snapshot_older_than_the_view_is_refused`
`verified-by: bravebot_session_client::scenarios::the_shared_scenarios_pass_under_every_chunking`

<a id="CLIENT-7"></a>
### CLIENT-7: the client joins a session the host holds and starts its view from the snapshot

`instance()` asks the host for `instance.info` and returns its instance, each session it holds with its state, whether it is working and whether this connection is attached, and the answers this connection may give. A listing in another shape is a protocol error. `attach(session)` sends `session.attach` with only the handle, and refuses a session the client already holds as a bad request without sending. The session is registered before the request, because the host writes the snapshot before its answer, and the view starts from that snapshot: its sequence, turn, target, status, question, rows and omitted count. A snapshot starts a view only while a join is unanswered. An answer before the snapshot is a protocol error, and it and a refusal leave nothing registered, so a later join is sent. A startup question the host sends after the snapshot is offered and answered only when a caller asks. A view that arrives `detached` without a close of this client's own, or a join whose snapshot is already detached, ends, and the session is dropped so it can be joined again. `sessions()` lists the sessions the client holds with a view, so one a caller stopped waiting for is still reached, and a close sent from a handle of an earlier join drops nothing a later join of the same id holds.

`verified-by: bravebot_session_client::scenarios::the_shared_scenarios_pass_under_every_chunking`
`verified-by: bravebot_session_client::replay::a_recording_played_through_the_client_shows_its_session_and_takes_an_answer`
`verified-by: bravebot_session_client::tests::a_session_whose_caller_stopped_waiting_and_that_opened_is_among_the_clients_sessions`
`verified-by: bravebot_ui_bridge::session_client::a_phone_that_connects_again_joins_from_the_snapshot_and_settles_a_send_cut_off`

<a id="CLIENT-8"></a>
### CLIENT-8: every send carries a new message id, a send cut off names it, and a resend goes out only after a lookup that found nothing

Each send carries a message id of 1 to 64 ASCII letters, digits, `-` and `_` that no other send of the client carried. A send whose failure leaves its outcome unknown (the connection ending, a failed write, a deadline or an `internal` error) fails naming the id it went out under, and a refused send is a rejection. `message_status(id)` sends `turn.lookup` with the handle and the id and returns accepted with its turn and target, refused with its error, or not received; another shape is a protocol error, and a failure of the lookup leaves the outcome unknown. `resend(id, text)` sends `turn.send` under that id. It is refused as stale without sending unless the latest lookup of that id on this session answered not received, each such answer allows one resend, and any later lookup removes it unless it too answers not received. The client never resends on its own.

`verified-by: bravebot_session_client::scenarios::the_shared_scenarios_pass_under_every_chunking`
`verified-by: bravebot_ui_bridge::session_client::a_phone_that_connects_again_joins_from_the_snapshot_and_settles_a_send_cut_off`

<a id="CLIENT-9"></a>
### CLIENT-9: an answer goes only to the question on screen, once at a time

A decision or an answer names the request of the question the view shows, of a kind this client supports: a decision for `confirm`, `run` and `fetch`, answers for `ask`. Anything else is refused without sending, as stale when the question on screen is another, and as unsupported for a kind or a value the bridge does not take. A second reply to a request while the first is being sent is refused as stale. An answer that names devices sends them as given, for the host to decide which count, and one that names none carries no `devices` field. A cancel names the target it is given, or else the turn on screen, unless a send is unanswered or the view is not current, when it names nothing; a runtime that cannot name a target refuses a cancel given one.

`verified-by: bravebot_session_client::scenarios::the_shared_scenarios_pass_under_every_chunking`

<a id="CLIENT-10"></a>
### CLIENT-10: a recorded session plays only in a test build

The replay transport plays a recording through the real client: it answers each request from the recording's next step for that method and plays the unasked lines when the test says, and refuses a request the recording has no answer for. It and its recordings, which hold synthetic data only, are built for the crate's tests and for a build that asks for the `replay` feature, and the crate refuses to compile with that feature in a build without debug assertions, which the release profile is, so a release build has no way to show a session that no pinned host sent. The phone's own link can be made over a recording as well: it connects once the app is in the foreground, to a host that serves the recording and says it is ready, keeps its sends in memory, and plays the recording's unasked lines when the app says.

`verified-by: bravebot_session_client::replay::a_recording_played_through_the_client_shows_its_session_and_takes_an_answer`
`verified-by: bravebot_session_client::replay::a_request_the_recording_does_not_answer_before_its_next_batch_is_refused`
`verified-by: bravebot_session_client::replay::a_link_over_the_recording_connects_serves_its_session_and_plays_on`
`verified-by: bravebot_session_client::replay::a_recording_that_is_not_a_list_of_steps_is_refused`
`verified-by: by-construction (crates/session-client/src/lib.rs compiles the replay module only for tests or the replay feature, and stops the build with compile_error! when that feature is asked for without debug assertions)`

<a id="CLIENT-11"></a>
### CLIENT-11: the host's key is checked against the pin with the host's own hash

The platform's TLS stack hands the client the certificate the host showed, and the client compares the hash of its key, made with the function the host names its own key by, with the pin the phone kept. It answers that the key matches, that it is another key, or that the certificate holds no key it reads, and the platform ends the handshake on either of the last two. The comparison is the client's alone, so it is written once for both platforms.

`verified-by: bravebot_session_client::pairing::the_pin_check_tells_the_pinned_key_from_another_and_from_an_unreadable_certificate`
`verified-by: bravebot_ui_bridge::session_client::a_restarted_host_is_refused_before_the_handshake_and_with_a_new_key_is_not_the_paired_host`

<a id="CLIENT-12"></a>
### CLIENT-12: the phone's certificate is the host's encoding around a key the platform holds

The phone's key is held by its platform, which signs with it and never gives it out. The client builds the phone's self-signed certificate around the key's public point with the encoding the host's own certificate uses, a random serial number among its fields, and has the platform sign it. It checks the signature against the point before it returns the certificate, so a platform that signed with another key, or did not sign, gets no certificate rather than a handshake the host refuses. The certificate names the key by the hash the host keeps a paired device by.

`verified-by: bravebot_session_client::pairing::the_phones_certificate_names_the_platforms_key_and_needs_its_signature`
`verified-by: bravebot_listener::identity::a_certificate_built_around_a_key_held_elsewhere_names_that_key`
`verified-by: bravebot_listener::identity::a_certificate_is_not_made_with_a_wrong_signature_a_failed_signer_or_a_wrong_key`
`verified-by: bravebot_ui_bridge::session_client::the_client_pairs_with_the_host_and_is_served_with_the_certificate_its_core_built`

<a id="CLIENT-13"></a>
### CLIENT-13: the phone pairs with the host's own proof and code, and keeps the pairing only once the host pairs it

The client reads an invitation from the link the host shows, which names the host's key, its addresses and the secret, and never writes the secret out. To pair, the platform connects to one of the invitation's addresses with the host's key pinned, and gives the client the value both ends take from the connection's TLS session, the certificate the host showed on it, which the client refuses unless it holds the invitation's key, and the certificate the phone showed on it, from which the client takes the phone's key hash, refusing a certificate that holds no key the host reads. A pairing on a connection that has ended fails as the connection's loss. While a pairing waits for the host's answer, every other request is refused without sending, since the host reads nothing but the pairing on a connection until it pairs it. The storage keeps the new pairing in place of any other, so the app asks the person before it pairs a phone that already has one, which decision 21 of the plan's decisions requires. A new pairing also drops every kept send ([CLIENT-19](#CLIENT-19)), which no host after it can settle; a send that cannot be dropped, or a storage that panics while it drops them, does not fail the pairing. The client sends `pair.begin` as the connection's first line, refused without sending if any line, a blank one included, went out before it, with the proof the host checks and a label of at most 64 bytes, and shows at once the six-digit code the host's own function gives, for the person to type on the host. The request has no deadline, since the host ends the pairing window itself. Only when the host answers that the phone is paired does the client keep the pairing, through the platform's storage: the address, the host's key hash as the pin, the label and the platform's name for the phone's key, never the key. A pairing the host ends, an answer in another shape, and a record the storage cannot keep, or a storage that panics, each fail, and nothing is kept.

`verified-by: bravebot_session_client::pairing::an_invitation_is_read_from_the_hosts_link_and_hides_its_secret`
`verified-by: bravebot_session_client::pairing::pairing_sends_the_hosts_proof_and_shows_the_hosts_code`
`verified-by: bravebot_session_client::tests::pairing_sends_the_proof_first_shows_the_code_and_keeps_the_record_once_paired`
`verified-by: bravebot_session_client::tests::a_pairing_the_host_does_not_confirm_or_that_cannot_be_kept_keeps_nothing`
`verified-by: bravebot_session_client::tests::pairing_is_refused_after_any_line_and_a_keepalive_does_not_get_in_first`
`verified-by: bravebot_session_client::tests::a_storage_that_panics_fails_the_pairing`
`verified-by: bravebot_session_client::tests::a_tick_while_the_pairing_line_is_written_writes_nothing_ahead_of_it`
`verified-by: bravebot_session_client::tests::a_new_pairing_drops_the_sends_kept_for_the_host_before_it`
`verified-by: bravebot_session_client::tests::a_storage_that_panics_while_dropping_kept_sends_does_not_fail_the_pairing`
`verified-by: bravebot_ui_bridge::session_client::the_client_pairs_with_the_host_and_is_served_with_the_certificate_its_core_built`

<a id="CLIENT-14"></a>
### CLIENT-14: the phone answers the host's heartbeat, and writes a blank line at each tick of its keepalive

The client answers the host's `heartbeat` with a blank line, which reaches no service on the host. Given a keepalive, it also writes a blank line at each of its ticks once it has sent a request, whatever else it wrote, at an interval the platform makes shorter than the host's silence limit and the client raises to at least 100 milliseconds, so the host never goes longer than one tick without a line from it and a phone watching a turn whose events keep the host from sending a heartbeat is not taken for one that went quiet. It writes none until a request's line has gone out, since the host reads a connection's first line as a request to pair. The ticks are run by the platform's timer on the thread that reads the connection, and stop when the connection ends. A blank line grants nothing and answers no request.

`verified-by: bravebot_session_client::tests::a_heartbeat_is_answered_with_a_blank_line`
`verified-by: bravebot_session_client::tests::the_phone_writes_a_blank_line_at_every_tick_once_it_has_sent_a_request`
`verified-by: bravebot_session_client::tests::a_keepalive_interval_below_the_floor_is_raised_to_it`
`verified-by: bravebot_ui_bridge::session_client::a_phone_that_answers_the_hosts_heartbeats_keeps_its_connection`
`verified-by: bravebot_ui_bridge::session_client::the_keepalive_keeps_a_phone_the_host_sends_no_heartbeat`

<a id="CLIENT-15"></a>
### CLIENT-15: a refusal says which of its two reasons holds, and a refused join is not tried again

A join the host refuses with `not_allowed` and a reason is told apart by that reason, never by the message, which is for a person: `past_ceiling` is a session the phone is stopped for until the person approves it on the host, and `one_turn_grant` is a session a grant for one turn holds in, which keeps out a phone not already approved for it. Each is a refusal of its own kind, which the screen shows with a Join again the person presses. A refusal with no reason the client reads stays the host's error. A `not_allowed` refusal of any other request is told apart by its reason the same way, so a send refused with `past_ceiling` is known as one the person's approval on the host ends, and not read from its message. Nothing is retried on the client's own.

`verified-by: bravebot_session_client::tests::a_refused_join_says_which_of_the_two_reasons_holds`
`verified-by: bravebot_session_client::wire::a_refusal_keeps_the_reason_it_gives`
`verified-by: bravebot_session_client::tests::a_refusal_outside_a_join_says_why_by_its_reason`
`verified-by: bravebot_ui_bridge::session_client::a_join_refused_as_stopped_succeeds_once_the_person_approves_it`
`verified-by: bravebot_ui_bridge::session_client::a_join_after_a_fetch_approved_for_a_turn_is_refused_as_closed_while_the_grant_holds`

<a id="CLIENT-16"></a>
### CLIENT-16: the link holds a connection only while the app is in the foreground, and makes one attempt at a time

A link is made for the pairing the platform's storage keeps, and connects only once the platform says the app is in the foreground. With no pairing kept, or one the storage cannot read, it says the phone is not paired and makes no attempt. The platform opens each connection through its connector: it makes the connection and the TLS handshake, asks the link whether the host's certificate holds the pinned key ([CLIENT-11](#CLIENT-11)) and ends the handshake where it does not, and then tells the link the connection is open, with its transport, or that the attempt failed. An attempt the platform drops without saying is taken as failed. When the platform says the app left the foreground, the link closes the connection, so the host refuses a question that no other client can answer rather than leave it waiting ([decision 8](../design/mobile/decisions-and-tradeoffs.md#8-foreground-approvals)); where another client that can answer it is attached, the question stays open there, and the phone, with its connection closed, cannot answer it. The link also cancels a wait for the next attempt. When the app returns, the link connects again to the kept address with the kept pin. The link makes one attempt at a time: one asked for while another is in flight is answered by that one, and a connection that opens after the app left the foreground is closed and not kept, so an attempt of the link's own that a newer one replaced ([LISTEN-1](device-listener.md#LISTEN-1)) is never taken for a refusal. The platform's close may be asked for from any thread, the one that reads the connection included, and for a connection that has already ended, so it asks for the close without waiting for its read loop and does nothing on a connection already closed. A link that is dropped closes the connection it held, also while it waits on the host for what it does once the connection is served. The app is told of the link's states one at a time, in the order the link took them. The link starts no thread: its waits are run by the platform's timer, and what it does once a connection is served runs on whichever thread settles the requests it makes, the one that reads the host's answers or the platform's timer when a deadline passes.

`verified-by: bravebot_session_client::link_tests::leaving_the_foreground_closes_the_connection_and_stops_trying_and_returning_connects`
`verified-by: bravebot_session_client::link_tests::one_attempt_is_made_at_a_time`
`verified-by: bravebot_session_client::link_tests::the_app_is_told_of_states_in_the_order_the_link_took_them`
`verified-by: bravebot_session_client::link_tests::with_no_pairing_the_link_makes_no_attempt`
`verified-by: bravebot_session_client::link_tests::a_dropped_link_closes_its_connection`
`verified-by: bravebot_session_client::link_tests::a_link_dropped_while_it_waits_on_the_host_closes_its_connection`
`verified-by: bravebot_ui_bridge::session_client::a_question_only_the_phone_can_answer_is_refused_when_the_app_leaves_the_foreground`
`verified-by: bravebot_ui_bridge::session_client::a_question_the_test_client_can_answer_stays_open_there_when_the_phone_leaves_the_foreground`

<a id="CLIENT-17"></a>
### CLIENT-17: an ended connection is told apart by when it ended, and only some are tried again

The host gives no reason when it closes a connection, so the link tells the cases apart by when the connection ended, as [decision 21](../design/mobile/decisions-and-tradeoffs.md#21-the-phones-core-reads-bytes-from-the-platforms-connection-and-sends-each-screen-its-changes) says. It learns that the host served a connection from the host's `agent.ready`, which the host sends a device it serves as soon as it connects and never sends a revoked one ([LISTEN-6](device-listener.md#LISTEN-6), [LISTEN-7](device-listener.md#LISTEN-7)).

- An attempt that fails before its handshake completes, which is what the host's limits give and what a host with no device paired and no pairing window open gives, is tried again after a wait. The wait doubles with each failure in a row, up to a cap. Once the waits through failures in a row add up to more than a bound, the link says the host may have restarted or revoked this phone, and keeps trying on the wait.
- A connection on which the host served the phone and said which run it is ([CLIENT-18](#CLIENT-18)), and that then ended, is tried again after the first wait, and ends the run of failures. A served connection the link ends because the host did not say which run it is counts as a failure in a row, and so does a connection the client ended itself, because a request's deadline passed or the host sent a line too long to read, before the link had taken up its sessions and kept sends ([CLIENT-18](#CLIENT-18)), whether or not the host had served it or said which run it is, so the wait keeps growing; one the client ends after that starts a new run at the first wait; the link closes the transport of such a connection, which the client's own end leaves open.
- A host whose key is not the pinned one, as a host that restarted with a new key or a program holding its port shows, and a connection closed after its handshake and before `agent.ready`, as the host closes a revoked device, are not tried again on the link's own. The link tries once more when the person asks or the app returns to the foreground.

A connection the link closed because the app left the foreground is none of these. Failures in a row are counted across the app leaving the foreground and coming back, since the host may still be refusing, and only a connection the host serves ends the run; a return to the foreground tries at once, whatever wait was set. Nothing the link infers deletes the pairing record.

`verified-by: bravebot_session_client::link_tests::a_refusal_before_the_handshake_is_tried_again_on_a_growing_wait_and_said_past_the_bound`
`verified-by: bravebot_session_client::link_tests::a_host_whose_key_is_not_the_pin_is_tried_again_only_when_asked_or_on_return`
`verified-by: bravebot_session_client::link_tests::a_host_that_keeps_failing_to_say_its_run_is_tried_on_the_growing_wait`
`verified-by: bravebot_session_client::link_tests::a_connection_the_client_ends_itself_is_closed_and_tried_again`
`verified-by: bravebot_session_client::link_tests::a_rejoin_that_times_out_keeps_the_wait_growing`
`verified-by: bravebot_session_client::link_tests::a_request_that_times_out_after_the_link_took_up_the_connection_waits_the_first_wait`
`verified-by: bravebot_session_client::link_tests::a_connection_closed_before_the_host_served_it_is_not_tried_again_and_the_pairing_is_kept`
`verified-by: bravebot_session_client::link_tests::a_close_for_the_background_reported_after_the_app_returned_is_the_links_own`
`verified-by: bravebot_ui_bridge::session_client::a_revoked_phone_is_closed_after_its_handshake_and_not_tried_again_and_keeps_its_pairing`
`verified-by: bravebot_ui_bridge::session_client::the_only_phone_revoked_is_refused_before_the_handshake_retried_and_said_past_the_bound`
`verified-by: bravebot_ui_bridge::session_client::a_restarted_host_is_refused_before_the_handshake_and_with_a_new_key_is_not_the_paired_host`
`verified-by: bravebot_ui_bridge::session_client::a_connection_the_hosts_limits_close_before_the_handshake_is_tried_again`
`verified-by: bravebot_ui_bridge::session_client::a_served_connection_the_host_ends_is_tried_again_and_its_session_joined_again`

<a id="CLIENT-18"></a>
### CLIENT-18: once a connection is served, the sessions the last one held are joined again

When the host serves a connection, the link asks it for `instance.info`; an answer that fails or is in another shape ends the connection, which is tried again on the growing wait ([CLIENT-17](#CLIENT-17)). With the host's run, the link joins each session the last connection held with a view, and the session of each kept send to the same run of the host ([CLIENT-19](#CLIENT-19)), from the snapshot the host sends ([CLIENT-7](#CLIENT-7)). A session the connection already holds, or that the app is joining itself, is left to it, and nothing is told of it; the kept sends of a session the app is joining are left to it too, and the app looks them up once its join is done, through the link, which looks up only the sends it left to the app on that connection, each once, given a session of that connection, and tells each outcome as it tells its own. A join the app makes of a session the link is joining is refused by the client as already held, and the app takes the session from the link's `Joined`. A session the host no longer holds, whether `instance.info` leaves it out or the join is answered `no_such_session`, is said to be gone. A join the host refuses is told to the app with its reason ([CLIENT-15](#CLIENT-15)), and a join that fails another way is told to the app with its error; neither is tried again on the link's own. A session leaves the list to join once it is joined, refused or found gone, so a join is never tried twice; one the connection's end cut off is tried on the next connection. A session whose join failed is not joined again for a kept send either, until a connection holds it again, as after the person joins it. The kept sends are read when the host serves the connection, before anything is asked of it, so a send made on that connection is never taken for one kept before it.

`verified-by: bravebot_session_client::link_tests::the_sessions_the_last_connection_held_are_joined_again_on_the_next`
`verified-by: bravebot_session_client::link_tests::a_session_closed_before_its_join_is_gone_and_not_refused`
`verified-by: bravebot_session_client::link_tests::a_refused_join_is_not_tried_again_on_the_next_connection`
`verified-by: bravebot_session_client::link_tests::a_session_the_app_joins_itself_is_not_told_as_a_failed_join`
`verified-by: bravebot_session_client::link_tests::a_kept_send_in_a_session_the_app_joins_itself_is_looked_up_once_the_app_asks`
`verified-by: bravebot_session_client::link_tests::a_session_of_an_earlier_connection_looks_up_none_of_the_sends_left_to_the_app`
`verified-by: bravebot_session_client::link_tests::a_connection_whose_host_run_cannot_be_learned_is_ended_and_tried_again`
`verified-by: bravebot_ui_bridge::session_client::a_served_connection_the_host_ends_is_tried_again_and_its_session_joined_again`
`verified-by: bravebot_ui_bridge::session_client::a_join_after_a_fetch_approved_for_a_turn_is_refused_as_closed_while_the_grant_holds`

<a id="CLIENT-19"></a>
### CLIENT-19: a send is kept before its line is written, and settled after a restart only against the same run and session

A send through the link is kept through the platform's storage before its line is written ([decision 7](../design/mobile/decisions-and-tradeoffs.md#7-retain-narrow-send-id-recovery)): its message id, the text, the run of the host the connection serves and the session. A storage that cannot keep it, or panics, fails the send, and nothing is written. A send the session would refuse, such as one while the view waits for a snapshot, is refused before anything is kept. The record is dropped once the host accepts or refuses the send, or the client refuses it before its line is written, and kept where its outcome is unknown, as after the connection ended before the answer or the app was killed, or where the host's answer could not be read. Once a connection is served, each kept send is settled like this:

- A kept send to another run of the host is dropped and told to the app as unknown, since nothing can be learned of it.
- A kept send whose session the link could not join stays kept and unknown, with no lookup, since the host answers a lookup only for a session the connection is attached to ([HOST-7](local-host.md#HOST-7)).
- Each other kept send is looked up with `turn.lookup` ([CLIENT-8](#CLIENT-8)). A send the host accepted or refused has its record dropped. One it did not receive keeps its record and may be sent again once under its message id, after which the record is dropped once the host answers; a resend the client refuses before writing it, as on a connection that has ended or past the client's limits on a request's size and on requests waiting, keeps the record; so does a refusal with one of the codes the client gives those refusals, from whichever end it came. A lookup that fails leaves it kept and unknown.

The link never sends a kept send again on its own. A kept send stays until it is settled, the host's run changes, the person discards it, or a new pairing drops it ([CLIENT-13](#CLIENT-13)).

`verified-by: bravebot_session_client::link_tests::a_send_is_kept_before_its_line_is_written_and_dropped_once_answered`
`verified-by: bravebot_session_client::link_tests::a_send_refused_before_its_line_is_written_is_not_kept`
`verified-by: bravebot_session_client::link_tests::a_send_cut_off_is_looked_up_after_a_restart_and_not_sent_again`
`verified-by: bravebot_session_client::link_tests::a_kept_send_for_another_run_of_the_host_is_dropped_as_unknown`
`verified-by: bravebot_session_client::link_tests::a_kept_send_whose_session_cannot_be_joined_stays_unknown_and_is_not_sent_again`
`verified-by: bravebot_session_client::link_tests::a_kept_send_the_host_did_not_receive_may_be_sent_again_once`
`verified-by: bravebot_session_client::link_tests::a_resend_refused_before_it_is_written_keeps_the_send`
`verified-by: bravebot_session_client::link_tests::a_resend_past_the_waiting_limit_keeps_the_send`
`verified-by: bravebot_ui_bridge::session_client::a_send_kept_across_a_restart_of_the_app_is_looked_up_and_found_accepted`

<a id="CLIENT-20"></a>
### CLIENT-20: a stop the host tells is kept in the session's view until the host sends the view again

When the host stops this connection for a session ([HOST-15](local-host.md#HOST-15)) it sends `session.suspended` with `widened`, its words for what went past the ceiling. The client keeps those words in the session's view as `stopped` and tells the listeners, and keeps every other part of the view as it was. A `widened` that cannot be read is a stop that names nothing: the connection is stopped all the same. A stop told before the session's view starts, whether from its first view or from the snapshot of a join, is kept for the view, which starts stopped. The host sends the session's view again when the person approves the connection, and the snapshot replaces the view, so the stop ends; an update never ends it. A resync the host refuses because of the stop does not end the view: the view keeps waiting for the snapshot the host sends on approval. The client does not end the stop itself, does not stop sends and answers that the host would refuse, and reads no word of `widened`.

`verified-by: bravebot_session_client::tests::a_stop_the_host_tells_is_kept_in_the_view_until_the_view_is_sent_again`
`verified-by: bravebot_session_client::tests::a_stop_told_before_the_view_starts_is_in_the_view_that_starts`
`verified-by: bravebot_session_client::tests::a_stop_told_before_a_joins_snapshot_is_in_the_view_it_starts`
`verified-by: bravebot_session_client::view::an_update_leaves_a_stop_and_only_a_snapshot_ends_it`
`verified-by: bravebot_session_client::tests::a_stop_while_a_snapshot_is_awaited_is_not_ended_by_the_refused_resync`
`verified-by: bravebot_ui_bridge::session_client::a_phones_trust_yes_stops_it_and_the_person_approving_ends_the_stop`

<a id="CLIENT-21"></a>
### CLIENT-21: the phone's pairing and link are a feature, and a client built without it needs none of their crates

The pairing ([CLIENT-13](#CLIENT-13)) and the link ([CLIENT-17](#CLIENT-17) to [CLIENT-19](#CLIENT-19)) are behind the `link` feature, which is on by default and which `replay` needs. They use the host's own functions for the key hash, the invitation and the pairing proof, from `bravebot-listener`, and so `ring` and `rustls`. A client built without `link` has the rest: framing, matching answers to requests, the session view, joining a session, sending, answering and cancelling. Its dependency graph for `wasm32-unknown-unknown` holds none of `bravebot-listener`, `bravebot-core`, `ring`, `rustls`, `cc` or `getrandom` 0.2, and `make check-session-wasm` fails where it does.

**Why.** A client that pairs with no one, such as the desktop's, would otherwise link a C build of `ring` and the whole agent core to read lines of JSON, and could not be built for a target with no C compiler and no operating system. The phone's build is unchanged, since the feature is on by default.

`verified-by: by-construction (contrib/check-wasm-graph.py reads the WebAssembly build's graph for the one package and fails on a link crate, its selftest shows a graph holding each is refused, and make check-session-wasm builds, lints and tests the client without the link feature)`

<a id="CLIENT-22"></a>
### CLIENT-22: on a target with no operating system the time and the random bits of a message id come from JavaScript

The id of a send is made of the time in milliseconds, the count of sends, and 64 random bits ([CLIENT-8](#CLIENT-8)). On `wasm32-unknown-unknown`, which has no operating system, the time is `Date.now()` and the random bits are `crypto.getRandomValues`, through `js-sys` and `getrandom`. Elsewhere they are the system clock and the standard library's randomly keyed hasher. A client with no random source on that target stops, since an id that repeats could make a second send read as the first.

**Why.** The standard library's hasher keys are the same in every process on that target, so two clients that start in the same millisecond with the same count would make the same id. The system clock panics when it is read there.

`verified-by: bravebot_session_client::client::random_bits_for_the_same_count_and_time_differ_between_calls`
`verified-by: by-construction (the WebAssembly binding's smoke test starts two processes and compares the random part of their ids)`

<a id="CLIENT-23"></a>
### CLIENT-23: a request of any method can be sent for diagnosis, and it gives no authority the host does not

`Client::raw` sends a request of any method and returns the host's answer or its error. It is public for the bindings and is hidden from the documentation, since it exists for tests and diagnostics. The host answers a method that is not on its allowlist with `not_allowed` ([HOST-3](local-host.md#HOST-3)), so `raw` can do no more than the typed calls and the host allow. The WebAssembly binding exports it so the TypeScript package can send a method in its tests, and the package keeps it in a private field and out of its exports, so no caller of the package reaches it.

`verified-by: bravebot_session_client::scenarios::the_shared_scenarios_pass_under_every_chunking`
`verified-by: by-construction (packages/agent-client/tests/public-surface.test.ts checks that no client of the package has a raw method or a connection and that the package exports neither, and the host's refusal of a method it does not offer is the allowlist of local-host.md)`

## Known costs

- **A close on another thread can come between the client's last look and a write.** The client checks that a request still waits before it writes the request's line, and writes it with its state let go of, because a transport may answer from inside the write. A close the read thread makes in that gap fails the request as unknown while its line still goes out, so the host can act on a request whose caller was told it may not have happened. A caller treats an unknown outcome as unknown and looks at the current state before trying again, which is what the outcome already asks of it.
- **The TypeScript client holds a second copy of the rules until it calls this crate.** The desktop's host-client window and the host test client use `packages/agent-client`, which applies the view, matches answers to requests, identifies and looks up sends, checks an answer against the question on screen and names a cancel's target with its own code. The shared scenarios hold both copies to the same transcripts, and a change to a rule they cover changes both clients in the same pull request, or marks the scenario as expected to fail for TypeScript, until [item 6 of the mobile plan](../design/mobile/implementation-plan.md#6-move-the-desktop-and-the-host-test-client-onto-the-rust-client) makes the TypeScript client an adapter over this one and removes its copy.
