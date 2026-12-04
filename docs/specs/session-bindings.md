---
id: BIND
title: The session client's bindings for the phone apps
status: normative
governs:
  - crates/session-bindings/Cargo.toml
  - crates/session-bindings/src/lib.rs
  - crates/session-bindings/src/ffi.rs
  - crates/session-bindings/src/objects.rs
  - crates/session-bindings/src/bridge.rs
  - crates/session-bindings/src/tests.rs
  - contrib/check-bindings.py
documented-by: none (internal: no phone app calls the bindings yet, and nothing a person runs uses them)
---

## Scope

`bravebot-session-bindings` is the phone's session client as the Kotlin and Swift apps call it, through UniFFI: the client and the link of [session-client.md](session-client.md), the values the platform sees, and the interfaces the platform implements, which are its connection, its storage, its connector, its read queue, its signer and its listeners. Each rule of the client and the link is the core's; this spec covers what the bindings add to cross to the platform.

Not here: the Swift bindings, which are generated from the same library with the iOS app, and compiling the Kotlin, which needs the Android app's Gradle build. The release build compiles this crate with the rest of the workspace and ships none of it; building it beside the shipped binaries turns on no feature of a crate they link, which was measured when it was added, comparing the features a whole-workspace build resolves with and without it.

## Clauses

<a id="BIND-1"></a>
### BIND-1: the bindings add no rule of the client's or the link's

Each exported object wraps the core's own and passes each call through: a `Link` the core's link, a `Connection` the core's client, a `SessionHandle` the core's session, an `Attempt` the core's attempt, and a `PairingFlow` the core's pairing on a client of its own. Each interface the platform implements meets the core's through a bridge that converts values and nothing else, so what the core refuses, retries, keeps or tells is what the platform gets. An attempt is finished once: a second `failed` does nothing, and a `connected` after the attempt ended, or one the link no longer wants, returns none with its transport closed. One wait for a pairing's answer runs at a time, and a second while one is under way is refused; a wait the caller gives up leaves the answer to the next, and once the answer has come, asking again is refused.

`verified-by: bravebot_session_bindings::tests::the_platform_connects_through_the_link_and_is_told_its_states`
`verified-by: bravebot_session_bindings::tests::a_pairing_keeps_its_record_through_the_platforms_storage`
`verified-by: bravebot_session_bindings::tests::a_pairing_wait_given_up_leaves_the_answer_to_the_next`
`verified-by: bravebot_session_bindings::tests::a_second_wait_for_a_pairing_while_one_is_under_way_is_refused`

<a id="BIND-2"></a>
### BIND-2: a payload crosses as the JSON value the bridge sent, whole

A row's payload and a question's payload reach the platform as the JSON value the bridge sent, written out again in `data_json`, whole, though its keys may be in another order, and nothing in the bindings reads them or branches on them. The answers to a question cross the other way as a JSON array, which the core reads with its own reader of answers; text that is not a JSON array is refused as unsupported, and nothing is sent. A send through the link is kept through the platform's storage before its line is written, as the link keeps every send.

`verified-by: bravebot_session_bindings::tests::a_view_carries_its_payloads_whole_and_a_send_is_kept_before_it_is_written`
`verified-by: bravebot_session_bindings::tests::answers_that_are_not_a_json_array_are_refused_without_sending`

<a id="BIND-3"></a>
### BIND-3: a value keeps its meaning across, and one the client cannot use is refused

A failure reaches the platform with the core's kind, code, outcome and reason, as an error the platform's code catches, and in an event as a record with the same code, outcome and refusal. The other way, the platform's connection throws when it cannot write a line, and its storage when it cannot keep or read a record, and the bridge gives the core that failure, so a storage that cannot read the kept sends is a failure the link says, never an empty list. UniFFI makes a throw in any other of the platform's interfaces a panic, which the core catches where it calls its connector, its hooks and its listeners, the timer catches where it posts to the read queue, and the bridge catches where it closes a connection and where it asks the signer to sign: a connection whose close throws is taken as closed, and a signer that throws as one that did not sign, so the phone's certificate is refused as unsupported. No error's field is named `message`, which Kotlin's exceptions already have. A pairing record the platform's storage returns whose address is not an address and a port, or whose pin is not 32 bytes, is a failure of the storage: the link says it could not read the pairing and holds the phone as not paired. A pin of another length passed to the pin check never matches.

`verified-by: bravebot_session_bindings::tests::a_failure_keeps_its_code_and_outcome`
`verified-by: bravebot_session_bindings::tests::a_record_or_pin_in_a_shape_the_client_cannot_use_is_refused`
`verified-by: bravebot_session_bindings::tests::a_storage_that_cannot_read_the_kept_sends_is_told_as_a_failure`
`verified-by: bravebot_session_bindings::tests::a_pairing_record_the_client_cannot_use_leaves_the_phone_not_paired`
`verified-by: bravebot_session_bindings::tests::a_close_or_a_signature_that_throws_ends_as_one_that_failed`

<a id="BIND-4"></a>
### BIND-4: a deadline or a wait runs on the platform's read queue

The core runs a request's deadline, its keepalive and the link's waits on the thread that reads the connection. The bindings run each on the platform's read queue: the timer keeps the waits in the order they fall due, on one thread of its own per timer, and posts each onto the queue when it falls due, as a task the platform runs, which runs once however often it is run. A wait cancelled before it falls due is never posted, and one cancelled after it was posted does nothing when the platform runs it. A post the platform's queue throws on loses that wait, and the timer goes on posting the others. A wait too long to add to the clock never falls due, and the longest the platform can pass, `u64::MAX` milliseconds, falls due long after any app has stopped. Nothing the timer posts runs before the platform runs it, so a deadline, a keepalive tick or the link's next attempt runs one at a time with the reads.

`verified-by: bravebot_session_bindings::tests::a_wait_is_posted_onto_the_read_queue_when_due_and_a_cancelled_one_is_not`
`verified-by: bravebot_session_bindings::tests::a_queued_task_runs_once`
`verified-by: bravebot_session_bindings::tests::a_wait_cancelled_after_it_was_posted_does_nothing`
`verified-by: bravebot_session_bindings::tests::a_post_that_throws_does_not_stop_the_timer`
`verified-by: bravebot_session_bindings::tests::a_wait_too_long_for_the_clock_never_falls_due`
`verified-by: bravebot_session_bindings::tests::the_longest_wait_the_platform_can_pass_is_not_posted`
`verified-by: bravebot_session_bindings::tests::the_links_wait_after_a_refusal_runs_on_the_read_queue`

<a id="BIND-5"></a>
### BIND-5: UniFFI's unsafe code stays in three modules of this crate

The crate root denies unsafe code, so the compiler refuses it in any module that does not allow it. UniFFI's scaffolding, its derives and its exports write extern functions and unsafe impls, and the modules that hold them, `setup`, `ffi` and `objects`, are the ones that allow unsafe code, each by name with the reason.

`verified-by: bravebot_cli::unsafe_code::every_crate_root_says_what_it_does_about_unsafe`
`verified-by: bravebot_cli::unsafe_code::a_crate_that_exempts_nothing_forbids_rather_than_denies`

<a id="BIND-6"></a>
### BIND-6: the Kotlin is generated from the built library by the generator of the same release

The bindings depend on UniFFI with only `macro-scaffolding`, pinned exactly, and UniFFI's generator under `uniffi-bindgen/` reads what that release's macros wrote into the library. `make check-mobile`, which the Mobile app job runs, fails where the root lockfile and the generator's hold different releases of a UniFFI crate, then builds the library for the machine it runs on, generates the Kotlin from it with Cargo offline, and fails where the Kotlin does not declare each object and interface the crate exports, or holds a pattern known not to compile: a method named `close`, which every generated class already has for freeing the Rust object, or a field named `message` in an error.

`verified-by: by-construction (contrib/check-bindings.py, which make check-mobile runs after its own selftest of the comparison, the library's path and the declarations)`

## Known costs

- **The Kotlin is generated, not compiled.** `make check-mobile` rejects the patterns known not to compile, and compiling it waits for the Android app's Gradle build, so another pattern UniFFI writes that Kotlin refuses is found then.
- **A release build aborts on a panic.** The workspace's release profile sets `panic = "abort"`, so in a library built with it, a throw in one of the platform's interfaces that returns no error, which UniFFI makes a panic, ends the app where a test build catches it. The app's own build of the library decides its profile, with the Android app's Gradle build.
- **Each timer starts a thread.** The core keeps no timer of its own, so the bindings keep one thread per timer, the link's and each pairing's, which waits for the next wait to fall due and stops when the timer is dropped.
