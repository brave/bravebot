---
id: BIND
title: The session client's bindings for the phone apps
status: normative
governs:
  - crates/session-bindings/Cargo.toml
  - crates/session-bindings/src/lib.rs
  - crates/session-bindings/src/ffi.rs
  - crates/session-bindings/src/ffi/screens.rs
  - crates/session-bindings/src/ffi/pairing_screen.rs
  - crates/session-bindings/src/objects.rs
  - crates/session-bindings/src/objects/drawer.rs
  - crates/session-bindings/src/objects/presenter.rs
  - crates/session-bindings/src/bridge.rs
  - crates/session-bindings/src/tests.rs
  - contrib/check-bindings.py
documented-by: none (internal: no phone app calls the bindings yet, and nothing a person runs uses them)
---

## Scope

`bravebot-session-bindings` is the phone's session client as the Kotlin and Swift apps call it, through UniFFI: the client and the link of [session-client.md](session-client.md), the values the platform sees, the screens of [session-presenter.md](session-presenter.md) and the chat presenter that tells the platform each of them, and the interfaces the platform implements, which are its connection, its storage, its connector, its read queue, its signer and its listeners. Each rule of the client and the link is the core's; this spec covers what the bindings add to cross to the platform.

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

A row's payload and a question's payload reach the platform as the JSON value the bridge sent, written out again in `data_json`, whole, though its keys may be in another order, and the bindings' own code does not read them or branch on them: a payload is read only through the presenter crate, for the screens it works out. The answers to a question cross the other way as a JSON array, which the core reads with its own reader of answers; text that is not a JSON array is refused as unsupported, and nothing is sent. A send through the link is kept through the platform's storage before its line is written, as the link keeps every send.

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

The crate root denies unsafe code, so the compiler refuses it in any module that does not allow it. UniFFI's scaffolding, its derives and its exports write extern functions and unsafe impls, and the modules that hold them, `setup`, `ffi` and `objects`, are the ones that allow unsafe code, each by name with the reason. The screens' values are a module within `ffi`, and the chat presenter and the drawer object are modules within `objects`, so each is under its parent's allowance and no other module has one.

`verified-by: bravebot_cli::unsafe_code::every_crate_root_says_what_it_does_about_unsafe`
`verified-by: bravebot_cli::unsafe_code::a_crate_that_exempts_nothing_forbids_rather_than_denies`

<a id="BIND-6"></a>
### BIND-6: the Kotlin is generated from the built library by the generator of the same release

The bindings depend on UniFFI with only `macro-scaffolding`, pinned exactly, and UniFFI's generator under `uniffi-bindgen/` reads what that release's macros wrote into the library. `make check-mobile`, which the Mobile app job runs, fails where the root lockfile and the generator's hold different releases of a UniFFI crate, then builds the library for the machine it runs on, generates the Kotlin from it with Cargo offline, and fails where the Kotlin does not declare each object and interface the crate exports, or holds a pattern known not to compile: a method named `close`, which every generated class already has for freeing the Rust object, or a field named `message` in an error.

`verified-by: by-construction (contrib/check-bindings.py, which make check-mobile runs after its own selftest of the comparison, the library's path and the declarations)`

<a id="BIND-7"></a>
### BIND-7: the presenter tells the platform each chat screen in order, and acts on the view's request

The bindings export the presenter's screens as the platform sees them, each value converted from the presenter's with nothing added or decided: the chat screen, the sessions list and the connection screen, and the chat screen in each state its card and its composer can be in, for the apps' screenshot tests. A chat presenter holds the app's own state for one open session. It tells the platform the chat screen at once and each time the session's view or that state changes, with the rows as changes to the rows it told the platform last, one screen at a time and in the order the screens were made. It tells the platform outside every lock it holds, so the platform's listener may call back into it: a screen that call makes is told after the one being told, on the thread telling it. A screen the platform's listener throws on is lost, and the next is told as changes to the rows it would have held. The rows it gives a platform that draws the screen again are those of the last screen it told, never of one still queued. It is made knowing whether the app is in the foreground. An action whose call the platform gives up before it returns, as when a coroutine is cancelled, ends as one of unknown outcome, so the control it held back works again. The client may still hold an answer to a numbered question given up so, until its reply or its deadline, and refuses another to it until then: the card's answers to it are pending until then, a tap on it sends nothing and says nothing, and the screen is told when the client lets the first go, after which a tap is sent. A send, a cancel, a close on the host, a new session and a pick are not checked against the screen: the platform offers each only where the screen says it is offered, and the client and the host refuse one the connection may not make. A cancel names no turn of its own: the client names the turn on screen, or none while a send is unanswered or the view is not current. A send goes through the link, which keeps it before its line is written, and the presenter returns whether the host accepted it, so the platform takes the sent text off its field. An answer goes to the request the card showed, and how each action ended is held as the app's own state, so the next screen says it. A refusal's code and the client's reason for not sending cross as the runs the presenter made of them. The platform reports what only it can measure or hold: that a card has been read to its end, each choice taken, each change of the text typed for one of the agent's questions and each change of the text in the message field, which takes away the line about a send the host refused ([PRESENT-6](session-presenter.md#PRESENT-6)). The presenter builds the answers it sends from what the card shows as the reply starts, under the hold that starts it, so a draft changed a moment before is not sent as it was, and the platform builds no answer of its own. A sessions presenter asks the host for its sessions and opens or makes the one the person picks, holding the drawer's order of those requests, and tells the platform the drawer each time it changes, in order: the session on screen when it is made, and each session it opens, it watches, keeping the first prompt of each from the first view it sees, which it holds from before it subscribes so no view in between is lost, and it tells the drawer again when a fact the list shows of one of them changes. A session the client already holds, which the person left or whose pick was replaced, is opened again from the handle the client holds, since the client refuses to join one it holds. A pick of a session whose join is under way, which the client holds before its first snapshot, is answered by that join, and the join's answer goes to the newest pick. The join's answer goes to the highest numbered pick however the picks reach it. A join the platform gives up, or the host refuses, leaves that pick saying it failed. A session opened for a pick that a later pick replaced is followed in the drawer, and is not put on screen. It returns a session only where it goes on screen and is still the one on screen when the call returns, which a pick the platform's listener makes while the drawer is told does not change for the earlier pick it replaced, so the platform never decides which of two picks wins. A session the host stopped the phone for crosses as part of the chat screen, with what went past in the presenter's own kinds, the session's id and the composer's reason, and the sessions list marks the row, all as [PRESENT-18](session-presenter.md#PRESENT-18) works them out. A request the host refuses with a reason the client reads, and a join, cross as the presenter's problem for that reason, by what the request was about, and not as the host's code. Once the app leaves the session, the presenter tells it nothing more, not even the screen of an action that ends after it left.

`verified-by: bravebot_session_bindings::tests::the_presenter_tells_the_screen_with_its_rows_as_changes_and_sends_through_the_link`
`verified-by: bravebot_session_bindings::tests::an_answer_goes_to_the_request_the_card_showed_and_none_works_in_the_background`
`verified-by: bravebot_session_bindings::tests::an_answer_the_client_will_not_send_says_why_and_sends_nothing`
`verified-by: bravebot_session_bindings::tests::a_session_the_person_left_is_opened_again_by_picking_it`
`verified-by: bravebot_session_bindings::tests::a_second_pick_of_a_session_still_being_joined_is_answered_by_that_join`
`verified-by: bravebot_session_bindings::tests::a_join_given_up_says_so_to_the_pick_that_waited_on_it`
`verified-by: bravebot_session_bindings::tests::a_join_that_fails_says_so_to_the_pick_that_waited_on_it`
`verified-by: bravebot_session_bindings::tests::a_pick_that_registers_late_with_an_older_number_does_not_replace_a_newer_one`
`verified-by: bravebot_session_bindings::tests::a_newer_pick_that_owns_the_join_keeps_it_over_an_older_waiter`
`verified-by: bravebot_session_bindings::tests::a_prompt_seen_before_the_session_is_listed_is_kept`
`verified-by: bravebot_session_bindings::tests::a_session_opened_for_a_replaced_pick_is_followed`
`verified-by: bravebot_session_bindings::tests::a_pick_made_while_an_arrival_is_told_replaces_it`
`verified-by: bravebot_session_bindings::tests::a_screen_the_listener_throws_on_is_lost_and_the_next_is_told`
`verified-by: bravebot_session_bindings::tests::a_send_or_reply_the_host_refuses_says_why_and_its_control_works_again`
`verified-by: bravebot_session_bindings::tests::the_line_of_a_refused_send_goes_when_the_text_is_edited`
`verified-by: bravebot_session_bindings::tests::an_answer_begun_for_a_card_that_went_says_so`
`verified-by: bravebot_session_bindings::tests::the_fixtures_are_exported_whole`
`verified-by: bravebot_session_bindings::tests::a_run_or_fetch_card_says_whether_it_carries_a_private_value`
`verified-by: bravebot_session_bindings::tests::the_answers_sent_are_the_ones_the_card_shows`
`verified-by: bravebot_session_bindings::tests::the_answers_are_worked_out_as_the_reply_starts`
`verified-by: bravebot_session_bindings::tests::the_drawer_lists_opens_and_says_what_failed`
`verified-by: bravebot_session_bindings::tests::a_listener_may_call_back_into_the_presenter`
`verified-by: bravebot_session_bindings::tests::an_action_given_up_before_it_returns_leaves_its_control_working`
`verified-by: bravebot_session_bindings::tests::the_rows_drawn_again_are_those_of_the_last_screen_told`
`verified-by: bravebot_session_bindings::tests::each_answer_is_checked_against_the_card_when_the_platform_asks_for_it`
`verified-by: bravebot_session_bindings::tests::starting_an_answer_makes_the_cards_check_itself`
`verified-by: bravebot_session_bindings::tests::a_cancel_goes_as_the_client_names_it_and_says_what_it_did`
`verified-by: bravebot_session_bindings::tests::a_presenter_left_tells_nothing_more`
`verified-by: bravebot_session_bindings::tests::a_presenter_left_mid_call_or_mid_telling_tells_nothing_more`
`verified-by: bravebot_session_bindings::tests::the_drawer_follows_the_session_on_screen_from_the_start`
`verified-by: bravebot_session_bindings::tests::the_connection_screen_crosses_with_what_a_host_that_ended_the_connection_early_is_offered`
`verified-by: bravebot_session_bindings::tests::a_stopped_phone_is_told_so_and_is_freed_by_the_view_sent_again`
`verified-by: bravebot_session_bindings::tests::a_send_refused_as_past_the_ceiling_says_the_phone_is_stopped`
`verified-by: bravebot_session_bindings::tests::a_refusal_past_the_ceiling_reads_by_what_it_was_about`
`verified-by: bravebot_session_bindings::tests::the_list_and_a_refused_join_say_the_phone_is_stopped`

<a id="BIND-8"></a>
### BIND-8: only a debug build carries the recorded session

The library the Android app calls is built with the `replay` feature in a debug build and without it in a release build. With it the library exports a phone's link over the recorded session, made with the same options as a real link and connecting once the app is in the foreground, with a way to play the recording's next unasked lines, and the debug app's Kotlin, written from a host build with the same feature, can call it, so a developer or an agent can see the app run with no host. The release app's Kotlin is written from a host build without the feature, as the release library is built, and names nothing that library lacks. Without the feature the library holds no recording and no transport that plays one, and the client refuses to compile the feature outside a debug build at all, so a release build cannot be made to carry them. The Android build's check reads the debug and the release APK and fails where the release one holds the recording. Each row of the recording has the shape the bridge writes for its kind, so the debug app shows every row and the question it asks is one the phone can answer once the card is read to its end.

**Why.** A release build that could play a session no host sent would show a person words and an approval card nothing real asked for.

`verified-by: bravebot_session_bindings::tests::the_replay_build_carries_the_recorded_session`
`verified-by: bravebot_session_bindings::tests::the_recorded_session_reads_completely_and_each_of_its_questions_can_be_answered`
`verified-by: by-construction (crates/session-client/src/lib.rs stops the build with compile_error! when the replay feature is asked for without debug assertions, and contrib/check-android-apk.py, which make check-android runs, reads the release APK for the recording)`

<a id="BIND-9"></a>
### BIND-9: each state is told with the message that says it

For each state the presenter gives, and for the words that stand by themselves, the bindings give the words that say it, in the language of the tag the platform passes first. Each function gives the state to the presenter's own, which names the message and the values for its holes, and says that message with the phone's words ([LOCALE-9](localization.md#LOCALE-9)), so the bindings choose no message and no value, and each message the presenter names is joined to the phone's message of the same name by a match with no catch-all arm. The words come back as pieces: the catalog's words with each number written into them, and the content from the agent or from outside as the segments the presenter marked, in the place the message holds them, so an app draws each mark and never has the words and the content in one string. A variant of a state, or a label, that the presenter adds and the bindings lack does not compile, and a message of the presenter's that no function gives fails a test. The app draws the pieces and holds no words of its own.

**Why.** An app that chose its own words, or its own plural forms, would write the same rules twice. The ids and values come from one place, the presenter, the words from one place, the catalogs, and both are said in Rust, so Kotlin and Swift draw the same text ([PRESENT-16](session-presenter.md#PRESENT-16)).

`verified-by: bravebot_session_bindings::tests::every_message_given_is_one_of_the_catalog_with_the_values_for_its_holes`
`verified-by: bravebot_session_bindings::tests::a_state_is_said_in_the_language_the_platform_names`
`verified-by: bravebot_session_bindings::tests::content_from_outside_is_kept_apart_from_the_words_with_its_marks`
`verified-by: bravebot_session_bindings::tests::every_message_given_is_said_in_every_catalog`
`verified-by: bravebot_session_bindings::tests::every_message_given_is_joined_to_the_message_of_its_own_id`
`verified-by: by-construction (the phones! macro in crates/session-bindings/src/ffi/messages.rs is a match over the presenter's message names with no catch-all arm, and each arm names a message of the phone's own list, so a message either side lacks does not compile)`
`verified-by: bravebot_session_bindings::tests::each_exported_function_gives_the_message_of_its_own_state`
`verified-by: bravebot_session_bindings::tests::each_exported_function_says_the_message_of_its_own_state`
`verified-by: bravebot_session_bindings::tests::every_message_of_the_presenter_is_given_by_some_function`
`verified-by: by-construction (crates/session-bindings/src/ffi/messages.rs maps each variant of each state's type to the presenter's by a match with no catch-all arm, and each label in both directions)`
<a id="BIND-10"></a>
### BIND-10: the platform takes the exporter's label and context from the core

The value pairing needs from a connection is the TLS exporter value for a label and a context that the host reads its pairing proof with ([LISTEN-5](device-listener.md#LISTEN-5)). The bindings give the platform that label and that context, which are the host's own constants, so no app writes them again and an app that did could not drift from the host unseen.

**Why.** A label or a context written twice, once in Rust and once in Kotlin, makes every pairing fail with a proof the host refuses, and the failure shows nothing about which of the two changed.

`verified-by: bravebot_session_bindings::tests::the_exporter_label_and_context_are_the_hosts`
<a id="BIND-11"></a>
### BIND-11: an address crosses as numbers, and the key hash start as the host speaks it

An address the platform is given, for a connection to make and for each address of an invitation, and the address it passes back to pair, is a record of the bytes of the IP address (4 or 16) and the port, and never text. The platform builds its own address from the bytes, so it holds no rule for what an address looks like and a name cannot reach it; bytes that are not 4 or 16 are refused. An invitation also gives the start of the host's key hash, the first two groups of the hash as the host speaks it with its own function, which the person compares with what the host prints after `host key`.

**Why.** The core already parsed each address, so a second parser in Kotlin or Swift is a second rule that can accept what the first refuses, such as an address that only looks numeric and is looked up as a name. The hash start is for a person to compare with another screen, so one formatting of it, the host's, keeps the two the same.

`verified-by: bravebot_session_bindings::tests::an_address_crosses_as_bytes_and_a_port`
`verified-by: bravebot_session_bindings::tests::a_pairing_keeps_its_record_through_the_platforms_storage`
`verified-by: bravebot_session_bindings::tests::the_platform_connects_through_the_link_and_is_told_its_states`
<a id="BIND-12"></a>
### BIND-12: the pairing screen crosses as the presenter works it out

The platform gives the presenter what it knows about the pairing screen (whether something is typed and reads as an invitation, where the pairing is, whether the phone has a secure lock screen, and whether it holds a pairing) and is given what to draw and what a tap on Pair and a yes to the question do ([PRESENT-17](session-presenter.md#PRESENT-17)). Each value is the presenter's, converted, and the bindings choose no line, tone or step.

`verified-by: bravebot_session_bindings::tests::the_pairing_screen_crosses_as_the_presenter_gives_it`

## Known costs

- **A trust answer given up is not held.** The client keeps no record of a trust reply in flight, so a second tap on the trust card sends a second reply. The host takes the first answer to a question and refuses a later one, so the second is refused and said, and decides nothing.
- **The Kotlin is compiled only by the Android build.** `make check-mobile` rejects the patterns known not to compile, and compiling it is the Android app's Gradle build, which `make check-android` runs, so another pattern UniFFI writes that Kotlin refuses is found then.
- **A release build aborts on a panic.** The workspace's release profile sets `panic = "abort"`, so in a library built with it, a throw in one of the platform's interfaces that returns no error, which UniFFI makes a panic, ends the app where a test build catches it. The app's own build of the library decides its profile, with the Android app's Gradle build.
- **A drawer keeps each session it opens watched.** The list shows a held session as its live view says, so every session the drawer opens or is given stays subscribed, with its handle, until the drawer is dropped. A drawer kept for a long time with many sessions opened holds that many.
- **Each timer starts a thread.** The core keeps no timer of its own, so the bindings keep one thread per timer, the link's and each pairing's, which waits for the next wait to fall due and stops when the timer is dropped.
