//! Driving the bridge the way a transport does, without one.
//!
//! Events are collected into a vector instead of being written anywhere, which is the
//! point of the callback: the library has no opinion about where they go.
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

#[path = "../test-support/message_ids.rs"]
mod message_ids;
#[path = "../../session/test-support/profile.rs"]
mod test_profile;

use bravebot_ui_bridge::bridge::Bridge;
use bravebot_ui_bridge::protocol::{ErrorCode, Event, Request};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

/// A bridge whose events land in a vector we can read.
fn harness() -> (Bridge, Arc<Mutex<Vec<Event>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let bridge = Bridge::new(Box::new(move |event| {
        sink.lock().expect("not poisoned").push(event);
    }));
    (bridge, events)
}

fn call(bridge: &mut Bridge, method: &str, params: Value) -> Result<Value, ErrorCode> {
    let line = json!({ "id": 1, "method": method, "params": params }).to_string();
    let request = Request::parse(&line).expect("well formed");
    bridge.dispatch(&request).map_err(|failure| failure.code)
}

#[test]
fn ready_announces_the_build_before_anything_is_asked() {
    let (mut bridge, events) = harness();
    bridge.ready();

    let events = events.lock().expect("not poisoned");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].name, "agent.ready");
    assert!(events[0].session.is_none(), "no session exists yet");
    assert!(
        !events[0].data["build"]
            .as_str()
            .expect("a build")
            .is_empty(),
        "the build a record would be stamped with"
    );
}

#[test]
fn an_unknown_method_is_refused_rather_than_fatal() {
    let (mut bridge, _) = harness();
    // A newer front-end against an older bridge will happen. It should degrade.
    assert_eq!(
        call(&mut bridge, "session.teleport", json!({})),
        Err(ErrorCode::BadRequest)
    );
    // ...and the bridge still works afterwards.
    assert!(call(&mut bridge, "agent.info", json!({})).is_ok());
}

/// HOOK-8: a front end asks the agent what the hooks file says instead of reading it, so this is a
/// method the bridge answers rather than one it refuses.
#[test]
fn the_hooks_file_is_read_through_the_bridge() {
    let (mut bridge, _) = harness();
    match call(&mut bridge, "hooks.inspect", json!({})) {
        Ok(read) => {
            assert!(
                read["path"]
                    .as_str()
                    .expect("where the declarations live")
                    .ends_with("hooks.json")
            );
            assert!(read["hooks"].is_array(), "what the agent read");
            assert!(read["entire"].is_boolean(), "whether it read all of it");
            assert!(
                read["timeoutSeconds"]["max"].is_u64(),
                "what a timeout may be"
            );
        }
        // A machine naming no state directory declares no hooks, and is told which of the two
        // this is rather than being handed an empty file to edit.
        Err(code) => assert_eq!(code, ErrorCode::NoHome),
    }
}

#[test]
fn listing_sessions_never_fails_however_little_is_on_disk() {
    let (mut bridge, _) = harness();
    let listed =
        call(&mut bridge, "session.list", json!({})).expect("listing degrades, never errors");
    assert!(listed["sessions"].is_array());

    // A project that has certainly never had a session is an empty list, not an error.
    let none = call(
        &mut bridge,
        "session.list",
        json!({ "directory": "/nonexistent/never/had/a/session" }),
    )
    .expect("still fine");
    assert_eq!(none["sessions"], json!([]));
}

#[test]
fn opening_something_that_is_not_there_says_so() {
    let (mut bridge, _) = harness();
    assert_eq!(
        call(
            &mut bridge,
            "session.open",
            json!({ "directory": "/nonexistent", "id": "nope" })
        ),
        Err(ErrorCode::NoSuchSession)
    );
}

#[test]
fn a_new_session_must_be_given_a_real_directory() {
    let (mut bridge, _) = harness();
    assert_eq!(
        call(
            &mut bridge,
            "session.new",
            json!({ "directory": "/nonexistent/dir" })
        ),
        Err(ErrorCode::NotADirectory)
    );
    assert_eq!(
        call(&mut bridge, "session.new", json!({})),
        Err(ErrorCode::BadRequest)
    );
}

/// Opening a fresh session asks about trust and writes nothing.
///
/// In a directory made for it: this runs in the developer's home, where a yes kept about the system
/// temporary directory would settle it, and none can be kept about a directory made since.
#[test]
fn a_new_session_asks_about_trust_and_leaves_no_trace() {
    let (mut bridge, events) = harness();
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-scratch/bravebot-ui-bridge-dispatch-asks");
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    let directory = directory.canonicalize().expect("a real scratch directory");

    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": directory.display().to_string() }),
    )
    .expect("a real directory");
    let handle = opened["session"].as_str().expect("a handle");

    let events = events.lock().expect("not poisoned");
    let asked = events
        .iter()
        .find(|e| e.name == "trust.request")
        .expect("must ask");
    assert_eq!(asked.session.as_deref(), Some(handle));

    // Nothing is written until the first turn, so an abandoned window leaves nothing.
    let after = bravebot_ui_bridge::store::list_project(&directory);
    assert!(after.is_empty(), "session.new must not write a record");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn a_handle_is_only_good_while_it_is_open() {
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();

    assert!(call(&mut bridge, "session.close", json!({ "session": &handle })).is_ok());
    assert_eq!(
        call(&mut bridge, "session.close", json!({ "session": &handle })),
        Err(ErrorCode::NoSuchSession),
        "closing twice is not closing something else"
    );
}

/// Handles are per-process and must not collide within one.
#[test]
fn each_open_session_gets_its_own_handle() {
    let (mut bridge, _) = harness();
    let directory = std::env::temp_dir().display().to_string();
    let first = call(
        &mut bridge,
        "session.new",
        json!({ "directory": &directory }),
    )
    .expect("one");
    let second = call(
        &mut bridge,
        "session.new",
        json!({ "directory": &directory }),
    )
    .expect("two");
    assert_ne!(first["session"], second["session"]);
}

/// A turn cannot run before somebody has answered the trust question.
///
/// Not a default in either direction. Defaulting to trusted vouches for a directory on
/// behalf of a user who was never asked; defaulting to untrusted quietly makes every
/// write need approval in a session the user would have trusted. So it is refused, and
/// the interface has to ask.
#[test]
fn a_turn_is_refused_until_trust_has_been_answered() {
    // A shared skill directory in the runner's home would leave a question pending (INSTR-18).
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();

    assert_eq!(
        call(
            &mut bridge,
            "turn.send",
            message_ids::with_fresh(json!({ "session": &handle, "prompt": "hello" }))
        ),
        Err(ErrorCode::BadRequest),
        "no turn before the question is answered"
    );

    assert!(
        call(
            &mut bridge,
            "trust.reply",
            json!({ "session": &handle, "trusted": false })
        )
        .is_ok()
    );

    // Now it gets far enough to need configuration, which is past the trust gate. On a
    // machine with credentials it would start; either way it is no longer refused for
    // want of an answer.
    let after = call(
        &mut bridge,
        "turn.send",
        message_ids::with_fresh(json!({ "session": &handle, "prompt": "hello" })),
    );
    assert_ne!(
        after,
        Err(ErrorCode::BadRequest),
        "the trust gate should be passed"
    );
}

/// A refusal is recorded under the send's id as an acceptance is. Sent again once the trust question
/// is answered, the send is refused the same way, and a lookup says it was refused.
#[test]
fn a_send_refused_under_an_id_is_refused_again_under_it() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();
    let send = json!({ "session": &handle, "prompt": "hello", "messageId": "early" });

    assert_eq!(
        call(&mut bridge, "turn.send", send.clone()),
        Err(ErrorCode::BadRequest)
    );
    call(
        &mut bridge,
        "trust.reply",
        json!({ "session": &handle, "trusted": false }),
    )
    .expect("answered");
    assert_eq!(
        call(&mut bridge, "turn.send", send),
        Err(ErrorCode::BadRequest)
    );
    let looked = call(
        &mut bridge,
        "turn.lookup",
        json!({ "session": &handle, "messageId": "early" }),
    )
    .expect("looked up");
    assert_eq!(looked["state"], "refused", "{looked}");
    assert_eq!(looked["error"]["code"], "bad_request", "{looked}");
    assert_eq!(
        call(
            &mut bridge,
            "turn.lookup",
            json!({ "session": "s-none", "messageId": "early" })
        ),
        Err(ErrorCode::NoSuchSession)
    );

    // A tag the bridge refuses is a refusal of the send like any other, and recorded.
    let tagged =
        json!({ "session": &handle, "prompt": "hello", "messageId": "tagged", "composed": 7 });
    assert_eq!(
        call(&mut bridge, "turn.send", tagged),
        Err(ErrorCode::BadRequest)
    );
    let looked = call(
        &mut bridge,
        "turn.lookup",
        json!({ "session": &handle, "messageId": "tagged" }),
    )
    .expect("looked up");
    assert_eq!(looked["state"], "refused", "{looked}");
}

#[test]
fn trust_reply_needs_an_actual_boolean() {
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();

    for wrong in [json!("yes"), json!(1), json!(null)] {
        assert_eq!(
            call(
                &mut bridge,
                "trust.reply",
                json!({ "session": &handle, "trusted": wrong })
            ),
            Err(ErrorCode::BadRequest)
        );
    }
}

/// Answering a write nobody is waiting for changes nothing.
#[test]
fn a_confirmation_for_no_running_turn_is_refused() {
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();

    assert_eq!(
        call(
            &mut bridge,
            "confirm.reply",
            json!({ "session": &handle, "request": 1, "decision": "approve" })
        ),
        Err(ErrorCode::NoSuchRequest)
    );
}

/// PROMPT-12: a `note` beside a write's, a run's or a call's answer is read as part of the answer,
/// so a reply that carries one, or carries a note that is not a string, is routed as any answer is
/// and refused only as an answer to nothing.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_answer_with_a_note_is_routed_as_an_answer() {
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();

    for method in ["confirm.reply", "run.reply", "mcp-call.reply"] {
        for note in [json!("use config.toml"), json!(7), json!({ "text": "x" })] {
            assert_eq!(
                call(
                    &mut bridge,
                    method,
                    json!({
                        "session": &handle,
                        "request": 1,
                        "decision": "reject",
                        "note": note,
                    })
                ),
                Err(ErrorCode::NoSuchRequest),
                "{method} with note {note}"
            );
        }
    }
}

/// `host.reply` is a method the bridge routes. With no host question waiting it is refused as an
/// answer to nothing, which tells it apart from a method the bridge does not know.
#[test]
fn a_host_answer_for_no_waiting_question_is_refused_as_an_answer_to_nothing() {
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();

    assert_eq!(
        call(
            &mut bridge,
            "host.reply",
            json!({ "session": &handle, "request": 1, "decision": "approve" })
        ),
        Err(ErrorCode::NoSuchRequest)
    );
}

/// `plugin-hook.reply` is a method the bridge routes, and with no hook question waiting it answers
/// nothing.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_plugin_hook_answer_for_no_waiting_question_is_refused_as_an_answer_to_nothing() {
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();

    assert_eq!(
        call(
            &mut bridge,
            "plugin-hook.reply",
            json!({ "session": &handle, "request": 1, "decision": "approve" })
        ),
        Err(ErrorCode::NoSuchRequest)
    );
}

/// Cancelling something that is not running is not an error: a turn can finish between
/// the key being pressed and the request arriving.
#[test]
fn cancelling_an_idle_session_is_not_an_error() {
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle");
    assert!(call(&mut bridge, "turn.cancel", json!({ "session": handle })).is_ok());
}

#[test]
fn doctor_reports_the_bundled_agent_without_an_external_cli() {
    let (mut bridge, _) = harness();
    let report = call(&mut bridge, "doctor", json!({})).expect("doctor never errors");
    assert!(report["found"].is_boolean());
    assert_eq!(
        report["structured"],
        json!(true),
        "diagnostics come from the linked agent"
    );
    assert!(report["text"].is_string());
}

// ------------------------------------------------------------------------------- forking

#[test]
fn forking_an_unknown_session_says_so() {
    let (mut bridge, _) = harness();
    assert_eq!(
        call(
            &mut bridge,
            "session.fork",
            json!({ "session": "s99", "prompt": 0, "text": "x" })
        ),
        Err(ErrorCode::NoSuchSession),
    );
}

/// A session that has never been written down has no history to fork and no id to point back
/// at. Refused rather than answered with a session that came from nowhere.
#[test]
fn forking_a_session_that_has_said_nothing_is_refused() {
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();

    assert_eq!(
        call(
            &mut bridge,
            "session.fork",
            json!({ "session": handle, "prompt": 0, "text": "x" })
        ),
        Err(ErrorCode::BadRequest),
    );
}

#[test]
fn forking_needs_a_numeric_prompt_and_the_words_that_go_with_it() {
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();

    assert_eq!(
        call(
            &mut bridge,
            "session.fork",
            json!({ "session": &handle, "text": "x" })
        ),
        Err(ErrorCode::BadRequest),
        "an ordinal is not optional",
    );
    assert_eq!(
        call(
            &mut bridge,
            "session.fork",
            json!({ "session": &handle, "prompt": "0", "text": "x" })
        ),
        Err(ErrorCode::BadRequest),
        "and it is a number, not the word for one",
    );
    assert_eq!(
        call(
            &mut bridge,
            "session.fork",
            json!({ "session": &handle, "prompt": 0 })
        ),
        Err(ErrorCode::BadRequest),
        "the prompt's own words are how the ordinal is checked, so they are required too",
    );
}

/// The two lists of paths a turn can carry, and what a turn without them means.
///
/// `dropped` is new beside `files`, and the pair is what lets a front-end put a standing
/// briefing in front of a session that has been compacted: a named file is read inside the
/// workspace, a dropped one may sit anywhere. Neither is required, and a turn that names
/// neither must behave exactly as every turn did before either existed — which is what the
/// first half of this asserts, since a `dropped` that defaulted to anything but nothing
/// would attach a file to every turn in the app.
#[test]
fn a_turn_may_name_files_or_none_and_none_is_the_default() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();
    assert!(
        call(
            &mut bridge,
            "trust.reply",
            json!({ "session": &handle, "trusted": false })
        )
        .is_ok()
    );

    // Past the trust gate in both shapes. What stops it after that is configuration, which is
    // not what this is about — the assertion is that naming paths is not itself a refusal, and
    // that leaving them out is not one either.
    let bare = call(
        &mut bridge,
        "turn.send",
        message_ids::with_fresh(json!({ "session": &handle, "prompt": "hello" })),
    );
    assert_ne!(
        bare,
        Err(ErrorCode::BadRequest),
        "a turn naming nothing is still a turn"
    );

    // A file that is really there, because DROP-10 has the bridge refuse a dropped path that is
    // not: a literal under `/tmp` would pass here on a machine that happened to have one and fail
    // on every other, which is a fixture that decides nothing.
    let held = tempfile::tempdir().expect("a directory");
    let briefing = held.path().join("briefing.md");
    std::fs::write(&briefing, "you are a bot\n").expect("written");

    let named = call(
        &mut bridge,
        "turn.send",
        message_ids::with_fresh(json!({
            "session": &handle,
            "prompt": "hello",
            "files": ["README.md"],
            "dropped": [briefing.display().to_string()],
        })),
    );
    assert_ne!(
        named,
        Err(ErrorCode::BadRequest),
        "naming paths is not a refusal"
    );
}

/// DROP-10: a path in `dropped` that names nothing is refused, rather than the turn running on.
///
/// The grant a dropped path gets is the reason: an unconfined read and a rule in the session's
/// trust map, minted from a string a separate process chose. The gesture behind it is not visible
/// from here, so what the bridge holds the caller to is the half a string can be held to, and a
/// path pointing at nothing is a caller that has not got one. Refused rather than left out, for
/// the reason the front end refuses a turn whose briefing it could not write: a turn that lost the
/// file it was sent with reports success for work it could not do.
#[test]
fn a_dropped_path_that_names_no_file_is_refused() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (mut bridge, _) = harness();
    let held = tempfile::tempdir().expect("a directory");
    let handle = a_trusting_session(&mut bridge);

    let missing = held.path().join("never-written.md");
    assert_eq!(
        call(
            &mut bridge,
            "turn.send",
            message_ids::with_fresh(json!({
                "session": &handle,
                "prompt": "hello",
                "dropped": [missing.display().to_string()],
            }))
        ),
        Err(ErrorCode::BadRequest),
        "nothing is at that path, so nobody dropped it",
    );

    // DROP-5: dropping a directory attaches nothing, so naming one is a caller's slip rather than
    // a turn that carries a directory.
    assert_eq!(
        call(
            &mut bridge,
            "turn.send",
            message_ids::with_fresh(json!({
                "session": &handle,
                "prompt": "hello",
                "dropped": [held.path().display().to_string()],
            }))
        ),
        Err(ErrorCode::BadRequest),
        "a directory is not a file anybody dropped",
    );
}

/// DROP-10: a relative path is refused, because `files` is the list for one inside the project.
///
/// The two lists differ in nothing a caller can see except the reach they grant, and a relative
/// entry in `dropped` resolves against the workspace root exactly as an entry in `files` does. So
/// admitting one would mean the unconfined grant being minted for a path the caller meant as an
/// ordinary project file, told apart from a real drop by nothing at all. An operating system
/// reports a drop as an absolute path, so requiring one costs a front end nothing.
#[test]
fn a_relative_dropped_path_is_refused() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (mut bridge, _) = harness();
    let handle = a_trusting_session(&mut bridge);

    assert_eq!(
        call(
            &mut bridge,
            "turn.send",
            message_ids::with_fresh(json!({
                "session": &handle,
                "prompt": "hello",
                "dropped": ["Cargo.toml"],
            }))
        ),
        Err(ErrorCode::BadRequest),
        "a path inside the project belongs in `files`",
    );
}

/// A session past the trust gate, for the tests whose subject is what comes after it.
fn a_trusting_session(bridge: &mut Bridge) -> String {
    let opened = call(
        bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();
    call(
        bridge,
        "trust.reply",
        json!({ "session": &handle, "trusted": false }),
    )
    .expect("answered");
    handle
}

/// A `dropped` that is not a list of strings is ignored rather than fatal.
///
/// The same treatment `files` beside it has always had. These arrive from a front-end that may
/// be newer or older than this bridge, and a malformed list is a turn that carries no briefing
/// — which is a worse turn, not a refused one.
#[test]
fn a_malformed_dropped_list_costs_the_files_and_not_the_turn() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (mut bridge, _) = harness();
    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": std::env::temp_dir().display().to_string() }),
    )
    .expect("opens");
    let handle = opened["session"].as_str().expect("a handle").to_string();
    assert!(
        call(
            &mut bridge,
            "trust.reply",
            json!({ "session": &handle, "trusted": false })
        )
        .is_ok()
    );

    for wrong in [json!("a string"), json!(7), json!(null), json!([1, 2])] {
        let sent = call(
            &mut bridge,
            "turn.send",
            message_ids::with_fresh(
                json!({ "session": &handle, "prompt": "hello", "dropped": wrong }),
            ),
        );
        assert_ne!(
            sent,
            Err(ErrorCode::BadRequest),
            "a bad list is not a bad request"
        );
    }
}

/// AUTO-1, ACP-7, HOST-2: a bridge built with `opening_in_ask` opens a new session, an opened one
/// and a fork asking where the person's settings say `permissions.startInAuto`, and says so in each
/// reply, and one built without it opens all three in auto. The faults it rejects are an option the
/// bridge does not read for one of the three ways of opening, and a bridge that asks whatever the
/// option says.
#[test]
fn a_bridge_opening_in_ask_opens_every_session_asking_where_the_setting_says_auto() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = test_profile::project("opening-in-ask");
    std::fs::create_dir_all(&project).expect("a project directory");
    let settings = project.with_extension("settings.json");
    std::fs::write(&settings, r#"{"permissions": {"startInAuto": true}}"#)
        .expect("a settings file");
    let store = bravebot_session::sessions::project_directory(&project).expect("a store");
    std::fs::create_dir_all(&store).expect("a store directory");
    let record = json!({
        "id": "20260101T000000-aaaa", "directory": project, "title": "fix it",
        "started": 1, "updated": 2, "turns": 1,
        "conversation": {"context": "trusted", "messages": [
            {"role": "user", "content": "fix it"},
            {"role": "assistant", "content": "fixed"},
        ]},
    });
    std::fs::write(store.join("20260101T000000-aaaa.json"), record.to_string()).expect("a record");

    for (asking, expected) in [(true, "ask"), (false, "auto")] {
        let (bridge, _) = harness();
        let mut bridge = bridge.with_settings(Some(settings.clone()));
        if asking {
            bridge = bridge.opening_in_ask();
        }
        let made = call(&mut bridge, "session.new", json!({"directory": project})).unwrap();
        assert_eq!(
            made["permissionMode"], expected,
            "new, asking {asking}: {made}"
        );
        let opened = call(
            &mut bridge,
            "session.open",
            json!({"directory": project, "id": "20260101T000000-aaaa"}),
        )
        .unwrap();
        assert_eq!(
            opened["permissionMode"], expected,
            "opened, asking {asking}: {opened}"
        );
        let forked = call(
            &mut bridge,
            "session.fork",
            json!({"session": opened["session"], "prompt": 0, "text": "fix it"}),
        )
        .unwrap();
        assert_eq!(
            forked["permissionMode"], expected,
            "forked, asking {asking}: {forked}"
        );
    }
}

/// A project with a stored session in it, for [`reaching`].
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_project_with_a_record(name: &str) -> std::path::PathBuf {
    let project = test_profile::project(name);
    std::fs::create_dir_all(project.join(".bravebot")).expect("a project directory");
    let store = bravebot_session::sessions::project_directory(&project).expect("a store");
    std::fs::create_dir_all(&store).expect("a store directory");
    let record = json!({
        "id": "20260101T000000-aaaa", "directory": project, "title": "fix it",
        "started": 1, "updated": 2, "turns": 1,
        "conversation": {"context": "trusted", "messages": [
            {"role": "user", "content": "fix it"},
            {"role": "assistant", "content": "fixed"},
        ]},
    });
    std::fs::write(store.join("20260101T000000-aaaa.json"), record.to_string()).expect("a record");
    project
}

/// The `bypassReachable` of a new session, an opened one and a fork of the opened one, in order.
/// `before_fork` is given the bridge and the parent's handle once the parent is open.
fn reaching(
    bridge: &mut Bridge,
    project: &std::path::Path,
    before_fork: impl FnOnce(&mut Bridge, &Value),
) -> [Value; 3] {
    let made = call(bridge, "session.new", json!({"directory": project})).unwrap();
    let opened = call(
        bridge,
        "session.open",
        json!({"directory": project, "id": "20260101T000000-aaaa"}),
    )
    .unwrap();
    before_fork(bridge, &opened["session"]);
    let forked = call(
        bridge,
        "session.fork",
        json!({"session": opened["session"], "prompt": 0, "text": "fix it"}),
    )
    .unwrap();
    for reply in [&made, &opened, &forked] {
        call(
            bridge,
            "session.close",
            json!({"session": reply["session"]}),
        )
        .unwrap();
    }
    [made, opened, forked].map(|reply| reply["bypassReachable"].clone())
}

const BYPASS_UNREACHABLE: &str = r#"{"permissions": {"bypassUnreachable": true}}"#;

/// PERM-17: a new session, an opened one and a fork each say bypass is reachable where no file says
/// otherwise, and out of reach where the home, project or managed file does, or where the bridge was
/// built with `opening_in_ask`. The faults it rejects are a reply that leaves the field out, a layer
/// that is not read for one of the three ways of opening, and an option that is not consulted.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn each_way_of_opening_a_session_says_whether_bypass_is_reachable() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = a_project_with_a_record("bypass-reachable");
    let home = bravebot_agent::home::directory().expect("a state directory");
    std::fs::create_dir_all(&home).expect("a state directory");
    let home_file = home.join("settings.json");
    let project_file = project.join(".bravebot/settings.json");
    let managed_file = project.with_extension("managed.json");
    let _machine = bravebot_config::managed_file_on_this_thread(&managed_file);

    let (mut bridge, _) = harness();
    assert_eq!(reaching(&mut bridge, &project, |_, _| {}), [true; 3]);
    let (bridge, _) = harness();
    let mut asking = bridge.opening_in_ask();
    assert_eq!(
        reaching(&mut asking, &project, |_, _| {}),
        [false; 3],
        "opening_in_ask"
    );

    for file in [&home_file, &project_file, &managed_file] {
        std::fs::write(file, BYPASS_UNREACHABLE).expect("a settings file");
        let (mut bridge, _) = harness();
        assert_eq!(
            reaching(&mut bridge, &project, |_, _| {}),
            [false; 3],
            "{}",
            file.display()
        );
        std::fs::remove_file(file).expect("the file is removed");
    }
}

/// PERM-17: a fork has its parent's value, whatever the settings files say when it is cut. The fault
/// it rejects is a fork that reads the files again.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_fork_has_its_parents_answer_about_bypass() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = a_project_with_a_record("bypass-reachable-fork");
    let file = project.join(".bravebot/settings.json");
    let managed_file = project.with_extension("managed.json");
    let _machine = bravebot_config::managed_file_on_this_thread(&managed_file);
    let (mut bridge, _) = harness();

    let forked_after_adding = reaching(&mut bridge, &project, |_, _| {
        std::fs::write(&file, BYPASS_UNREACHABLE).expect("a settings file");
    });
    assert_eq!(forked_after_adding, [true; 3]);

    let forked_after_removing = reaching(&mut bridge, &project, |_, _| {
        std::fs::remove_file(&file).expect("the file is removed");
    });
    assert_eq!(forked_after_removing, [false; 3]);

    // Answering the trust question reads the managed file again for the parent's rules.
    let forked_after_answering = reaching(&mut bridge, &project, |bridge, parent| {
        std::fs::write(&managed_file, BYPASS_UNREACHABLE).expect("a managed file");
        call(
            bridge,
            "trust.reply",
            json!({"session": parent, "trusted": true}),
        )
        .unwrap();
    });
    assert_eq!(forked_after_answering, [true; 3]);
}

/// In a profile of its own: a yes is kept for later sessions in the directory, and none of this
/// belongs in the developer's home.
#[test]
fn permission_review_can_only_remove_existing_grants() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let directory = test_profile::project("permission-review");
    std::fs::create_dir_all(&directory).expect("a project directory");
    let (mut bridge, _) = harness();
    let made = call(&mut bridge, "session.new", json!({"directory": directory})).unwrap();
    let session = made["session"].as_str().unwrap();
    call(
        &mut bridge,
        "trust.reply",
        json!({"session": session, "trusted": true}),
    )
    .unwrap();
    let before = call(&mut bridge, "permissions.list", json!({"session": session})).unwrap();
    assert_eq!(
        before["paths"],
        json!([{"path": "", "shownPath": "\"\"", "integrity": "trusted"}])
    );
    assert_eq!(before["commands"], json!([]));
    assert_eq!(
        call(
            &mut bridge,
            "permissions.revoke",
            json!({"session": session, "kind": "path", "path": "not-granted"})
        ),
        Err(ErrorCode::BadRequest)
    );
    assert_eq!(
        call(
            &mut bridge,
            "permissions.revoke",
            json!({"session": session, "kind": "command", "command": {
                "program": "/bin/sh", "startedAs": "/bin/sh", "args": [], "directory": directory,
            }})
        ),
        Err(ErrorCode::BadRequest)
    );
    let after = call(
        &mut bridge,
        "permissions.revoke",
        json!({"session": session, "kind": "path", "path": ""}),
    )
    .unwrap();
    assert_eq!(
        after["paths"],
        json!([{"path": "", "shownPath": "\"\"", "integrity": "untrusted"}])
    );
    assert_eq!(
        call(
            &mut bridge,
            "permissions.revoke",
            json!({"session": session, "kind": "grant"})
        ),
        Err(ErrorCode::BadRequest)
    );
    let again = call(&mut bridge, "permissions.list", json!({"session": session})).unwrap();
    assert_eq!(again, after);
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one test walks a watch from the trust question to a new session in order"
)]
fn watches_require_trust_are_bounded_and_are_not_inherited_by_new_sessions() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut builder = tempfile::Builder::new();
    builder.prefix("bravebot-ui-watch-test-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let directory = builder.tempdir().unwrap();
    let project = directory.path().to_path_buf();
    let (mut bridge, _) = harness();
    let session =
        call(&mut bridge, "session.new", json!({"directory": project})).unwrap()["session"].clone();
    std::fs::write(project.join("one"), "original").unwrap();
    assert_eq!(
        call(
            &mut bridge,
            "watches.add",
            json!({"session": session, "path": "one"})
        ),
        Err(ErrorCode::BadRequest)
    );
    call(
        &mut bridge,
        "trust.reply",
        json!({"session": session, "trusted": false}),
    )
    .unwrap();
    for i in 0..8 {
        std::fs::write(project.join(format!("file-{i}")), "text").unwrap();
        call(
            &mut bridge,
            "watches.add",
            json!({"session": session, "path": format!("file-{i}")}),
        )
        .unwrap();
    }
    assert_eq!(
        call(
            &mut bridge,
            "watches.add",
            json!({"session": session, "path": "one"})
        ),
        Err(ErrorCode::BadRequest)
    );
    let rows = call(&mut bridge, "watches.list", json!({"session": session})).unwrap();
    assert_eq!(rows["watches"].as_array().unwrap().len(), 8);
    call(
        &mut bridge,
        "watches.stop",
        json!({"session": session, "all": true}),
    )
    .unwrap();
    assert_eq!(
        call(
            &mut bridge,
            "watches.add",
            json!({"session": session, "path": "../escape"})
        ),
        Err(ErrorCode::BadRequest)
    );
    assert_eq!(
        call(
            &mut bridge,
            "watches.add",
            json!({"session": session, "path": "line\nbreak"})
        ),
        Err(ErrorCode::BadRequest)
    );
    let armed = call(
        &mut bridge,
        "watches.add",
        json!({"session": session, "path": "not-yet"}),
    )
    .unwrap();
    assert_eq!(armed["watches"][0]["path"], "not-yet");
    // The same file asked for again, spelled the same or another way the project resolves to it,
    // is the watch already on it and not a second one.
    for again in ["not-yet", "./not-yet"] {
        let rows = call(
            &mut bridge,
            "watches.add",
            json!({"session": session, "path": again}),
        )
        .unwrap();
        assert_eq!(
            rows["watches"].as_array().unwrap().len(),
            1,
            "{again} armed a second watch on one file"
        );
    }
    let fresh =
        call(&mut bridge, "session.new", json!({"directory": project})).unwrap()["session"].clone();
    assert_eq!(
        call(&mut bridge, "watches.list", json!({"session": fresh})).unwrap()["watches"],
        json!([])
    );
    call(&mut bridge, "session.close", json!({"session": session})).unwrap();
    assert_eq!(
        call(&mut bridge, "watches.list", json!({"session": session})),
        Err(ErrorCode::NoSuchSession)
    );
}

#[test]
fn settings_override_is_validated_and_diagnostics_use_the_linked_agent() {
    let mut builder = tempfile::Builder::new();
    builder.prefix("bravebot-ui-settings-test-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let directory = builder.tempdir().unwrap();
    let project = directory.path().to_path_buf();
    let file = project.join("settings.json");
    let (mut bridge, _) = harness();
    std::fs::write(&file, "[]").unwrap();
    assert_eq!(
        call(&mut bridge, "settings.select", json!({"path": file})),
        Err(ErrorCode::BadRequest)
    );
    std::fs::write(&file, r#"{"provider":{"local":{"options":{"baseURL":"http://localhost:11434/v1","apiKey":"NEVER-SHOW-THIS"},"models":{"test":{}}}},"model":"local/test"}"#).unwrap();
    let selected = call(&mut bridge, "settings.select", json!({"path": file})).unwrap();
    assert_eq!(selected["selected"], file.to_str().unwrap());
    assert!(!selected.to_string().contains("NEVER-SHOW-THIS"));
    let doctor = call(&mut bridge, "doctor", json!({})).unwrap();
    assert_eq!(doctor["found"], true);
    assert!(
        doctor["text"]
            .as_str()
            .unwrap()
            .contains(bravebot_ui_bridge::agent_build())
    );
    let cleared = call(&mut bridge, "settings.select", json!({"path": null})).unwrap();
    assert!(cleared["selected"].is_null());
}

/// DIAG-5: with a fresh state directory the settings report names `<state>/logs` and says this
/// process writes there, before any log exists, and asking creates nothing (DIAG-3, DIAG-6).
#[test]
fn the_settings_report_names_the_log_directory_before_any_log_exists() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let home = bravebot_agent::home::directory().expect("a state directory");
    let logs = home.join(bravebot_diag::DIRECTORY);
    assert!(
        !logs.exists(),
        "{} existed before the test asked",
        logs.display()
    );

    let (mut bridge, _) = harness();
    let report = call(&mut bridge, "settings.inspect", json!({})).unwrap();

    assert_eq!(
        report["logs"]["directory"],
        logs.to_str().expect("a text path"),
        "{report}"
    );
    assert_eq!(report["logs"]["writing"], true, "{report}");
    assert!(
        !logs.exists(),
        "asking for the report created {}",
        logs.display()
    );
}

/// TRUST-14: a desktop session is given a directory of its own outside the project, says where it
/// is, and the directory goes when the session is closed.
#[test]
fn a_desktop_session_is_given_a_directory_of_its_own() {
    let (mut bridge, _) = harness();
    let project = tempfile::Builder::new()
        .prefix("bravebot-ui-scratch-test-")
        .tempdir()
        .expect("a project directory");

    let opened = call(
        &mut bridge,
        "session.new",
        json!({ "directory": project.path().display().to_string() }),
    )
    .expect("a real directory");

    let reported = opened["scratch"]["directory"]
        .as_str()
        .unwrap_or_else(|| panic!("the session reported no directory of its own: {opened}"));
    let directory = std::path::Path::new(reported);
    assert!(directory.is_dir(), "{reported} was not made");
    assert!(
        !directory.starts_with(project.path().canonicalize().expect("the project")),
        "{reported} is inside the project"
    );
    assert!(opened["scratch"]["unavailable"].is_null());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(directory)
            .expect("its metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700, "mode was {:o}", mode & 0o777);
    }

    let handle = opened["session"].as_str().expect("a handle").to_string();
    call(&mut bridge, "session.close", json!({ "session": &handle })).expect("closes");
    drop(bridge);
    assert!(
        !directory.exists(),
        "{reported} outlived the session that was given it"
    );
}

/// `schedule.command` reaches the shared function through the dispatcher: a session that is not
/// open is refused, and a form with no such subcommand is answered as a refusal in lines to draw.
/// The line is one that reads nothing from the schedule store.
#[test]
fn schedule_command_is_dispatched_to_the_shared_function() {
    let (mut bridge, _) = harness();
    let missing = call(
        &mut bridge,
        "schedule.command",
        json!({ "session": "nobody", "argument": "list" }),
    );
    assert_eq!(missing, Err(ErrorCode::NoSuchSession));

    let handle = a_trusting_session(&mut bridge);
    let answer = call(
        &mut bridge,
        "schedule.command",
        json!({ "session": &handle, "argument": "no-such-subcommand" }),
    )
    .expect("answered");
    assert_eq!(answer["refused"], true, "{answer}");
    assert_eq!(answer["running"], false, "{answer}");
    assert!(
        answer["lines"]
            .as_array()
            .is_some_and(|lines| !lines.is_empty()),
        "{answer}"
    );

    let unclosed = call(
        &mut bridge,
        "schedule.command",
        json!({ "session": &handle, "argument": "add \"never closed" }),
    )
    .expect("answered");
    assert_eq!(unclosed["refused"], true, "{unclosed}");
}

/// Rejects a `/schedule` line that reaches the shared function with a dropped file's or a pasted
/// picture's marker in it, or that is carried out when its `files` is not a list (DROP-4).
///
/// The line removes a schedule no entry is named by, so the shared function refuses it with the
/// name it was given and nothing is written.
#[test]
fn a_file_dropped_onto_a_schedule_line_is_carried_out_as_its_name() {
    let (mut bridge, _) = harness();
    let handle = a_trusting_session(&mut bridge);
    let shown = |answer: &Value| {
        answer["lines"]
            .as_array()
            .expect("lines")
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    };

    let named = call(
        &mut bridge,
        "schedule.command",
        json!({
            "session": &handle,
            "argument": "remove [Image #1]",
            "files": [{ "marker": "[Image #1]", "name": "shot.png" }],
        }),
    )
    .expect("answered");
    assert_eq!(named["refused"], true, "{named}");
    assert!(shown(&named).contains("shot.png"), "{named}");
    assert!(!shown(&named).contains("[Image #1]"), "{named}");

    let pictured = call(
        &mut bridge,
        "schedule.command",
        json!({
            "session": &handle,
            "argument": "remove '[Image #2]'",
            "pictures": ["[Image #2]"],
        }),
    )
    .expect("answered");
    assert!(
        shown(&pictured).contains(bravebot_filetype::markers::A_PICTURE_CANNOT_JOIN_A_COMMAND),
        "{pictured}"
    );

    let malformed = call(
        &mut bridge,
        "schedule.command",
        json!({ "session": &handle, "argument": "list", "files": "shot.png" }),
    );
    assert_eq!(malformed, Err(ErrorCode::BadRequest));
}
