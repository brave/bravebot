//! `models.startOn`: the window asks which of the stored accounts' models a conversation uses only
//! where the terminal's start would ([BACKEND-39](../../../docs/specs/backends.md#BACKEND-39)).
//!
//! What serves a model and what the accounts list are scripted on the test's thread
//! ([`crate::models::scripted_serving`], [`crate::models::scripted_account`]), so the answer is not
//! decided by the sign-in files and keys of whoever runs the test.

use super::*;
use crate::models::{scripted_account, scripted_serving};
use bravebot_agent::backend::Serving;
use bravebot_agent::chatgpt::AccountFile;
use bravebot_aichat::models::{Advertised, Model};

const DEFAULT: &str = "start-test/default";

/// A bridge with one session open on a settings file whose default is [`DEFAULT`], the session's
/// recorded model being `recorded`, and the directories that have to outlive it.
///
/// The file configures a gateway so that it loads on a build with no Brave key. What serves the
/// model is scripted, so the gateway decides nothing here.
fn opened(recorded: Option<&str>) -> (Bridge, String, [tempfile::TempDir; 2]) {
    let project = tempfile::tempdir().unwrap();
    // Beside the project and not in it, so the file is read as the person's own (PERM-14).
    let settings = tempfile::tempdir().unwrap();
    let file = settings.path().join("settings.json");
    std::fs::write(
        &file,
        json!({ "model": DEFAULT, "provider": { "start-test": {
            "options": { "baseURL": "http://127.0.0.1:9/v1" }, "models": { "default": {} }
        }}})
        .to_string(),
    )
    .unwrap();
    let mut bridge = Bridge::new(Box::new(|_| {}));
    bridge.settings = Some(file);
    let handle = bridge.mint(Open {
        model: recorded.map(str::to_string),
        ..Open::opened(
            project.path().to_path_buf(),
            State::fresh(TrustStore::new(project.path())),
            true,
            None,
            false,
        )
    });
    (bridge, handle, [project, settings])
}

fn start_on(bridge: &mut Bridge, params: Value) -> Value {
    let line = json!({ "id": 1, "method": "models.startOn", "params": params }).to_string();
    bridge
        .dispatch(&Request::parse(&line).unwrap())
        .expect("answered")
}

/// What a stored ChatGPT sign-in with nothing else configured is, for a model nothing serves.
fn only_a_stored_sign_in() -> Serving {
    Serving::NothingConfigured {
        a_service_is_configured: true,
        chatgpt: AccountFile::Stored,
        xai: AccountFile::NotStored,
    }
}

fn offered(key: &str) -> Model {
    Model {
        key: key.to_string(),
        display_name: key.to_string(),
        premium: false,
        reads_effort: true,
        provider: Some("ChatGPT".into()),
        conversation_tokens: Some(272_000),
        advertised: Advertised::default(),
    }
}

/// A conversation whose model is served is not asked about, and no account is asked for its
/// listing, which can renew or remove the sign-in file.
#[test]
fn a_served_model_is_not_asked_about_and_no_account_is_asked() {
    let (mut bridge, handle, _held) = opened(None);
    scripted_account::offer(vec![offered("chatgpt/gpt-5.5")]);
    scripted_serving::script(Serving::Configured);

    let answer = start_on(&mut bridge, json!({ "session": handle }));

    assert_eq!(answer, json!({ "asks": false }));
    assert_eq!(scripted_account::asked(), 0, "the account was asked");
    assert_eq!(
        scripted_serving::asked_about().as_deref(),
        Some(DEFAULT),
        "the model in force is the configured default"
    );
}

/// A model the window picked for the conversation is a model named, which the terminal's start
/// never asks about either, however unserved it is.
#[test]
fn a_named_model_is_never_asked_about() {
    let (mut bridge, handle, _held) = opened(None);
    scripted_account::offer(vec![offered("chatgpt/gpt-5.5")]);
    scripted_serving::script(only_a_stored_sign_in());

    let answer = start_on(
        &mut bridge,
        json!({ "session": handle, "model": "a-picked-model" }),
    );

    assert_eq!(answer, json!({ "asks": false }));
    assert_eq!(scripted_account::asked(), 0, "the account was asked");
    assert_eq!(
        scripted_serving::asked_about().as_deref(),
        Some("a-picked-model"),
        "the picked model is the one in force"
    );
}

/// The session's recorded model is named as well, and outranks the configured default.
#[test]
fn a_recorded_model_is_never_asked_about() {
    let (mut bridge, handle, _held) = opened(Some("the-recorded-model"));
    scripted_account::offer(vec![offered("chatgpt/gpt-5.5")]);
    scripted_serving::script(only_a_stored_sign_in());

    let answer = start_on(&mut bridge, json!({ "session": handle }));

    assert_eq!(answer, json!({ "asks": false }));
    assert_eq!(scripted_account::asked(), 0, "the account was asked");
    assert_eq!(
        scripted_serving::asked_about().as_deref(),
        Some("the-recorded-model")
    );
}

/// A session that recorded the configured default ran on it without a model being named, so it
/// still asks, as a session that recorded nothing does.
#[test]
fn a_recorded_default_model_is_not_a_model_named() {
    let (mut bridge, handle, _held) = opened(Some(DEFAULT));
    scripted_account::offer(vec![offered("chatgpt/gpt-5.5")]);
    scripted_serving::script(only_a_stored_sign_in());

    let answer = start_on(&mut bridge, json!({ "session": handle }));

    assert_eq!(answer["asks"], true, "{answer}");
    assert_eq!(scripted_account::asked(), 1);
    assert_eq!(scripted_serving::asked_about().as_deref(), Some(DEFAULT));
}

/// A stored sign-in on an unserved default, with no model named, asks with the account's rows.
#[test]
fn a_stored_sign_in_on_an_unserved_default_asks_with_the_accounts_rows() {
    let (mut bridge, handle, _held) = opened(None);
    scripted_account::offer(vec![offered("chatgpt/gpt-5.5")]);
    scripted_serving::script(only_a_stored_sign_in());

    let answer = start_on(&mut bridge, json!({ "session": handle }));

    assert_eq!(answer["asks"], true, "{answer}");
    assert_eq!(scripted_account::asked(), 1);
    let ids: Vec<&str> = answer["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| row["id"].as_str().expect("an id"))
        .collect();
    assert_eq!(ids, ["chatgpt/gpt-5.5"]);
    assert!(answer["heading"].as_str().is_some_and(|h| !h.is_empty()));
}

/// A session the bridge does not hold is refused, not answered for some other project.
#[test]
fn an_unknown_session_is_refused() {
    let (mut bridge, _handle, _held) = opened(None);
    let line =
        json!({ "id": 1, "method": "models.startOn", "params": { "session": "nope" } }).to_string();
    let failure = bridge
        .dispatch(&Request::parse(&line).unwrap())
        .expect_err("refused");
    assert_eq!(failure.code, ErrorCode::NoSuchSession);
}
