#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use super::*;

use bravebot_aichat::models::{Advertised, Model};
use bravebot_config::Settings;

fn test_config() -> Config {
    let raw = serde_json::json!({
        "imageModel": "openai/gpt-image-1",
        "provider": {
            "openai": {
                "options": { "baseURL": "https://api.openai.com/v1", "apiKey": "k" },
                "models": {
                    "gpt-image-1": {},
                    "gpt-4o": {},
                    "custom-artist": {},
                    "artist": { "modelID": "gpt-image-1" },
                    "gpt-image-lookalike": { "modelID": "gpt-4o" }
                }
            },
            "chatgpt": {
                "models": { "gpt-image-1": {} }
            },
            "anthropic": {
                "options": { "baseURL": "https://api.anthropic.com/v1", "apiKey": "k" },
                "models": { "claude-image": {} }
            }
        }
    })
    .to_string();
    let settings = Settings::parse(&raw);
    let mut config = Config::from_lookup(|key| match key {
        bravebot_config::env_var::SIGNING_KEY => Some("test-signing-key".to_string()),
        bravebot_config::env_var::KEY_ID => Some("test-key-id".to_string()),
        bravebot_config::env_var::ENDPOINT => Some("https://example.invalid".to_string()),
        _ => None,
    })
    .expect("config");
    config.providers = settings.providers().to_vec();
    config.chatgpt_models = settings.chatgpt_models().to_vec();
    config.image_model = settings.image_model().map(str::to_string);
    config
}

fn candidate(key: &str, provider: Option<&str>, inputs: &[&str], outputs: &[&str]) -> Model {
    Model {
        key: key.to_string(),
        display_name: key.to_string(),
        premium: false,
        provider: provider.map(str::to_string),
        conversation_tokens: None,
        reads_effort: false,
        advertised: Advertised {
            input_modalities: inputs.iter().map(|s| (*s).to_string()).collect(),
            output_modalities: outputs.iter().map(|s| (*s).to_string()).collect(),
            ..Advertised::default()
        },
    }
}

#[test]
fn image_model_picker_filters_to_image_capable_api_key_models() {
    let config = test_config();
    let roster = vec![
        candidate("openai/gpt-image-1", Some("openai"), &[], &[]),
        candidate(
            "openai/gpt-4o",
            Some("openai"),
            &["text", "image"],
            &["text"],
        ),
        candidate(
            "openai/custom-artist",
            Some("openai"),
            &["text"],
            &["text", "image"],
        ),
        candidate("chatgpt/gpt-image-1", Some("chatgpt"), &[], &["image"]),
        candidate("anthropic/claude-image", Some("anthropic"), &[], &["image"]),
        candidate(
            "amazon-bedrock/titan-image",
            Some("bedrock"),
            &[],
            &["image"],
        ),
        candidate("bravebot", None, &[], &[]),
        // An alias for an image model is offered under the alias, and an alias spelled like an image
        // model for a chat model is not: the family is the one of the id the request names.
        candidate("openai/artist", Some("openai"), &[], &[]),
        candidate(
            "openai/gpt-image-lookalike",
            Some("openai"),
            &[],
            &["image"],
        ),
    ];

    let filtered = filter_image_models(&config, roster);
    let keys: Vec<&str> = filtered.iter().map(|m| m.key.as_str()).collect();
    // `custom-artist` advertises image output but is in no family the request gets base64 from.
    assert_eq!(keys, vec!["openai/gpt-image-1", "openai/artist"]);

    // Verify slash-command dispatch for `/image-model` and `/image-model session`.
    let mut session = Session::new("test");
    let action = dispatch_command(
        &mut session,
        crate::state::Commanded {
            line: IMAGE_MODEL_COMMAND.to_string(),
            pasted: Vec::new(),
            attached: Vec::new(),
            typed_at: Instant::now(),
            names: Default::default(),
        },
    );
    assert_eq!(
        action,
        Action::ChooseImageModel(crate::model_prompt::Scope::EverySession)
    );

    let action = dispatch_command(
        &mut session,
        crate::state::Commanded {
            line: format!("{IMAGE_MODEL_COMMAND} {MODEL_SESSION_WORD}"),
            pasted: Vec::new(),
            attached: Vec::new(),
            typed_at: Instant::now(),
            names: Default::default(),
        },
    );
    assert_eq!(
        action,
        Action::ChooseImageModel(crate::model_prompt::Scope::ThisSession)
    );
}

#[test]
fn image_model_pick_persists_every_session_and_preserves_other_keys() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings_path = dir.path().join("settings.json");
    std::fs::write(
        &settings_path,
        r#"{
  "advisorModel": "anthropic/claude-opus-4-5",
  "download": {
    "maxBytes": 4096
  }
}
"#,
    )
    .expect("seed settings");

    // Exercise a real persisting EverySession pick through `carry_out_pick` against the temp file.
    let mut config = test_config();
    config.image_model = None;
    let mut session = Session::new("test").with_stored_history();
    assert!(session.persists());
    let picked = crate::picking::Picked::ImageModel(
        candidate("openai/gpt-image-1", Some("openai"), &[], &["image"]),
        crate::model_prompt::Scope::EverySession,
    );
    scripted_image_settings::with_path(settings_path.clone(), || {
        carry_out_pick(&mut session, &mut config, picked);
    });
    assert_eq!(session.image_model(), Some("openai/gpt-image-1"));
    assert_eq!(config.image_model(), Some("openai/gpt-image-1"));

    let raw = std::fs::read_to_string(&settings_path).expect("read settings");
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid json");
    assert_eq!(parsed["imageModel"], "openai/gpt-image-1");
    assert_eq!(parsed["advisorModel"], "anthropic/claude-opus-4-5");
    assert_eq!(parsed["download"]["maxBytes"], 4096);

    // A save failure keeps `config.image_model` unchanged and records the localized failure note.
    let broken_path = dir.path().join("broken-settings.json");
    std::fs::write(&broken_path, "{not valid json").expect("seed broken settings");
    let mut failing_config = test_config();
    failing_config.image_model = None;
    let mut failing_session = Session::new("test").with_stored_history();
    assert!(failing_session.persists());
    let picked_fail = crate::picking::Picked::ImageModel(
        candidate("openai/gpt-image-1", Some("openai"), &[], &["image"]),
        crate::model_prompt::Scope::EverySession,
    );
    scripted_image_settings::with_path(broken_path, || {
        carry_out_pick(&mut failing_session, &mut failing_config, picked_fail);
    });
    assert_eq!(
        failing_config.image_model(),
        None,
        "failed save must not claim config.image_model was updated"
    );
    let note = failing_session
        .transcript
        .iter()
        .rev()
        .find(|entry| entry.speaker == crate::state::Speaker::System)
        .map(|entry| entry.text.as_str())
        .expect("failure note");
    assert!(
        note.contains("openai/gpt-image-1")
            && note.contains("saving ~/.bravebot/settings.json failed"),
        "expected localized save failure note, got: {note}"
    );
}

#[test]
fn image_model_session_scope_does_not_write_settings() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings_path = dir.path().join("settings.json");
    let seeded = r#"{
  "advisorModel": "anthropic/claude-opus-4-5",
  "imageModel": "openai/dall-e-3"
}
"#;
    std::fs::write(&settings_path, seeded).expect("seed settings");

    let mut config = test_config();
    config.image_model = Some("openai/dall-e-3".to_string());
    // The session persists, so only the scope stands between the pick and the settings file.
    let mut session = Session::new("test").with_stored_history();
    assert!(session.persists());

    // Driven through the picker's Tab and Enter and not built as a `Picked`: the scope reaches the
    // pick only through the picker's toggle, so this shows that a Tab-chosen ThisSession writes
    // nothing.
    let (tx, rx) = std::sync::mpsc::channel();
    let model = candidate("openai/gpt-image-1", Some("openai"), &[], &["image"]);
    tx.send(Ok((vec![model.clone()], Vec::new())))
        .expect("send");
    open_image_model_picker_awaiting(
        &mut session,
        &config,
        rx,
        crate::model_prompt::Scope::EverySession,
    );
    assert!(session.settle_picking());
    assert!(matches!(
        session.picking(),
        Some(crate::picking::Picking::ImageModel(_))
    ));
    session.press_in_picking(KeyCode::Tab, KeyModifiers::NONE);
    session.press_in_picking(KeyCode::Enter, KeyModifiers::NONE);
    let picked = session.take_pick().expect("picked image model");
    assert_eq!(
        picked,
        crate::picking::Picked::ImageModel(model, crate::model_prompt::Scope::ThisSession)
    );

    scripted_image_settings::with_path(settings_path.clone(), || {
        carry_out_pick(&mut session, &mut config, picked);
    });
    assert_eq!(session.image_model(), Some("openai/gpt-image-1"));
    assert_eq!(
        config.image_model(),
        Some("openai/dall-e-3"),
        "ThisSession scope must not overwrite config.image_model"
    );
    assert_eq!(
        std::fs::read_to_string(&settings_path).expect("read settings"),
        seeded,
        "a ThisSession pick wrote the settings file"
    );
    let task = with_session_image_model(Task::new("draw a cat"), &session);
    assert_eq!(task.image_model.as_deref(), Some("openai/gpt-image-1"));
}

/// The task a turn is built with carries the session's image model, and carries the explicit off
/// value too, so an off session does not fall back to the model in settings. Built through
/// `the_turn_task`, the production builder, and not through the helper it calls.
#[test]
fn the_turn_task_carries_the_session_image_model_and_the_off_value() {
    let root = a_workspace_with_a_readme();
    let mut session = Session::new("test");
    assert_eq!(
        a_task_built_for(&mut session, root.path(), "draw a cat").image_model,
        None,
        "a session with no choice carries none, so the setting applies"
    );

    session.choose_image_model(Some("openai/custom-artist".to_string()));
    assert_eq!(
        a_task_built_for(&mut session, root.path(), "draw a cat")
            .image_model
            .as_deref(),
        Some("openai/custom-artist")
    );

    session.choose_image_model(Some(String::new()));
    assert_eq!(
        a_task_built_for(&mut session, root.path(), "draw a cat")
            .image_model
            .as_deref(),
        Some(""),
        "off must reach the task, or the saved model is used again"
    );
}

/// `/image-model <model>` and `/image-model off` typed during a turn answer under the turn and
/// change the session's choice, as the bare command's picker does not. Rejects: a dispatch that
/// leaves the named and off forms out of the commands answered during a turn, which queues the
/// line or hands it to the running turn.
#[test]
fn image_model_named_and_off_typed_mid_turn_answer_under_the_turn() {
    let mut config = test_config();
    config.image_model = None;
    let mut session = a_turn_running_on("first");

    beside_holding(&mut config, |beside| {
        typed_during_a_turn(
            &mut session,
            "/image-model openai/custom-artist",
            key(KeyCode::Enter),
            beside,
        )
    });
    assert_eq!(session.image_model(), Some("openai/custom-artist"));
    assert!(
        said_under_the_turn(&session)
            .iter()
            .any(|said| said.contains("openai/custom-artist")),
        "the answer was not put under the turn: {:?}",
        said_under_the_turn(&session)
    );
    assert!(session.queued.is_empty(), "the line waited for the turn");
    assert_eq!(
        session.interjections().take(),
        None,
        "the running turn was handed the command"
    );

    let before = said_under_the_turn(&session).len();
    beside_holding(&mut config, |beside| {
        typed_during_a_turn(
            &mut session,
            "/image-model off",
            key(KeyCode::Enter),
            beside,
        )
    });
    assert_eq!(session.image_model(), Some(""));
    assert!(
        said_under_the_turn(&session).len() > before,
        "the off answer was not put under the turn"
    );
    assert!(session.queued.is_empty(), "the line waited for the turn");
}

/// The bare `/image-model` and `/image-model session` typed during a turn open the image picker in
/// the scope each names, under the turn, which keeps running. Rejects: leaving
/// `Action::ChooseImageModel` out of the commands answered during a turn, which falls to the
/// catch-all that queues the line or hands it to the running turn.
#[test]
fn the_bare_image_model_command_typed_mid_turn_opens_the_picker_under_the_turn() {
    use crate::picking::Picking;
    for (line, scope) in [
        ("/image-model", crate::model_prompt::Scope::EverySession),
        (
            "/image-model session",
            crate::model_prompt::Scope::ThisSession,
        ),
    ] {
        let mut config = test_config();
        config.image_model = None;
        let mut session = a_turn_running_on("first");
        assert!(
            session.picking().is_none(),
            "{line}: a picker was already open"
        );

        beside_holding(&mut config, |beside| {
            typed_during_a_turn(&mut session, line, key(KeyCode::Enter), beside)
        });

        assert!(
            matches!(
                session.picking(),
                Some(Picking::ImageModel(picker)) if picker.scope() == scope
            ),
            "{line}: the image picker was not opened under the turn in {scope:?}"
        );
        assert!(session.a_turn_is_running(), "{line}: the turn was stopped");
        assert!(
            session.queued.is_empty(),
            "{line}: the line waited for the turn"
        );
        assert_eq!(
            session.interjections().take(),
            None,
            "{line}: the running turn was handed the command"
        );
    }
}

/// A `--settings` file that names another image model outranks the home file a pick is saved in.
/// The pick is saved there and applies to the session, the inherited default stays what the named
/// file says so sessions opened from this process and a restart read the same model, and the
/// person is told the saved choice is masked. Rejects: assigning `config.image_model` anyway,
/// which makes this process inherit a model a restart does not, and saying nothing about it.
#[test]
fn image_model_pick_masked_by_a_named_settings_file_keeps_its_precedence_and_says_so() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home_path = dir.path().join("settings.json");
    std::fs::write(
        &home_path,
        r#"{"advisorModel": "anthropic/claude-opus-4-5"}"#,
    )
    .expect("seed home settings");

    let mut config = test_config();
    config.image_model = Some("openai/custom-artist".to_string());
    config.named_image_model = Some("openai/custom-artist".to_string());
    let mut session = Session::new("test").with_stored_history();
    let picked = crate::picking::Picked::ImageModel(
        candidate("openai/gpt-image-1", Some("openai"), &[], &["image"]),
        crate::model_prompt::Scope::EverySession,
    );
    scripted_image_settings::with_path(home_path.clone(), || {
        carry_out_pick(&mut session, &mut config, picked);
    });
    assert_eq!(session.image_model(), Some("openai/gpt-image-1"));
    assert_eq!(
        config.image_model(),
        Some("openai/custom-artist"),
        "the pick replaced the named file's model as the inherited default"
    );
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&home_path).expect("read home"))
            .expect("valid json");
    assert_eq!(saved["imageModel"], "openai/gpt-image-1");
    let note = session
        .transcript
        .iter()
        .rev()
        .find(|entry| entry.speaker == crate::state::Speaker::System)
        .map(|entry| entry.text.as_str())
        .expect("a note");
    assert!(
        note.contains("--settings") && note.contains("openai/custom-artist"),
        "the person was not told the saved choice is masked: {note}"
    );

    // A named file that names the same model masks nothing: the pick is the inherited default.
    let mut config = test_config();
    config.image_model = None;
    config.named_image_model = Some("openai/gpt-image-1".to_string());
    let mut session = Session::new("test").with_stored_history();
    let picked = crate::picking::Picked::ImageModel(
        candidate("openai/gpt-image-1", Some("openai"), &[], &["image"]),
        crate::model_prompt::Scope::EverySession,
    );
    scripted_image_settings::with_path(home_path.clone(), || {
        carry_out_pick(&mut session, &mut config, picked);
    });
    assert_eq!(config.image_model(), Some("openai/gpt-image-1"));

    // A named file the settings loader did not admit (none, so `named_image_model` is `None`)
    // masks nothing, whatever the path holds: the pick is the inherited default, as a restart reads.
    let mut config = test_config();
    config.image_model = Some("openai/custom-artist".to_string());
    config.named_image_model = None;
    let mut session = Session::new("test").with_stored_history();
    let picked = crate::picking::Picked::ImageModel(
        candidate("openai/gpt-image-1", Some("openai"), &[], &["image"]),
        crate::model_prompt::Scope::EverySession,
    );
    scripted_image_settings::with_path(home_path, || {
        carry_out_pick(&mut session, &mut config, picked);
    });
    assert_eq!(
        config.image_model(),
        Some("openai/gpt-image-1"),
        "an inadmissible named file was treated as outranking the saved choice"
    );
}

/// The typed command saves through the same operation the picker does: with stored history it
/// writes `imageModel` to the settings file and keeps every other key, and a failed save leaves the
/// session's own choice in force and `config.image_model` as it was.
#[test]
fn image_model_command_saves_with_stored_history_and_keeps_config_on_a_failed_save() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings_path = dir.path().join("settings.json");
    std::fs::write(
        &settings_path,
        r#"{"advisorModel": "anthropic/claude-opus-4-5"}"#,
    )
    .expect("seed settings");

    let mut config = test_config();
    config.image_model = None;
    let mut session = Session::new("test").with_stored_history();
    assert!(session.persists());
    scripted_image_settings::with_path(settings_path.clone(), || {
        set_image_model(&mut session, &mut config, "openai/custom-artist");
    });
    assert_eq!(config.image_model(), Some("openai/custom-artist"));
    let raw = std::fs::read_to_string(&settings_path).expect("read settings");
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid json");
    assert_eq!(parsed["imageModel"], "openai/custom-artist");
    assert_eq!(parsed["advisorModel"], "anthropic/claude-opus-4-5");

    let broken_path = dir.path().join("broken.json");
    std::fs::write(&broken_path, "{not valid json").expect("seed broken settings");
    let mut failing_config = test_config();
    failing_config.image_model = None;
    let mut failing_session = Session::new("test").with_stored_history();
    scripted_image_settings::with_path(broken_path, || {
        set_image_model(
            &mut failing_session,
            &mut failing_config,
            "openai/gpt-image-1",
        );
    });
    assert_eq!(
        failing_config.image_model(),
        None,
        "a failed save must not update config.image_model"
    );
    assert_eq!(
        failing_session.image_model(),
        Some("openai/gpt-image-1"),
        "the session's own choice stays in force"
    );
    let note = failing_session
        .transcript
        .iter()
        .rev()
        .find(|entry| entry.speaker == crate::state::Speaker::System)
        .map(|entry| entry.text.as_str())
        .expect("failure note");
    assert!(
        note.contains("saving ~/.bravebot/settings.json failed"),
        "{note}"
    );
}

/// A pick saved to a settings path that is not UTF-8 reaches that file and no other. The file whose
/// name is the lossy rendering of the same bytes stays as it was, so a writer that converted the
/// path through text would write the wrong file and fail here. Linux-only: other filesystems refuse
/// the name (PATH-003).
#[cfg(target_os = "linux")]
#[test]
fn image_model_pick_saves_to_a_settings_path_that_is_not_utf8_and_not_its_lossy_lookalike() {
    use std::os::unix::ffi::OsStrExt as _;
    let dir = tempfile::tempdir().expect("tempdir");
    let invalid = dir
        .path()
        .join(std::ffi::OsStr::from_bytes(b"settings-\xff.json"));
    let lookalike = dir.path().join("settings-\u{fffd}.json");
    assert_ne!(invalid, lookalike, "the two names are one file");
    let seeded = r#"{"advisorModel": "anthropic/claude-opus-4-5"}"#;
    std::fs::write(&invalid, seeded).expect("seed the non-UTF-8 settings file");
    std::fs::write(&lookalike, seeded).expect("seed the lookalike settings file");

    let mut config = test_config();
    config.image_model = None;
    let mut session = Session::new("test").with_stored_history();
    let picked = crate::picking::Picked::ImageModel(
        candidate("openai/gpt-image-1", Some("openai"), &[], &["image"]),
        crate::model_prompt::Scope::EverySession,
    );
    scripted_image_settings::with_path(invalid.clone(), || {
        carry_out_pick(&mut session, &mut config, picked);
    });

    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&invalid).expect("read the chosen file"))
            .expect("valid json");
    assert_eq!(saved["imageModel"], "openai/gpt-image-1");
    assert_eq!(saved["advisorModel"], "anthropic/claude-opus-4-5");
    assert_eq!(
        std::fs::read_to_string(&lookalike).expect("read the lookalike"),
        seeded,
        "the pick was written to the file named by the lossy rendering of the path"
    );
}

/// The typed command tells the person when the saved choice is outranked by a model a `--settings`
/// file names, as the picker does, and leaves the inherited default as that file states it.
/// Rejects: a typed-command arm that reports ordinary success for a masked save.
#[test]
fn image_model_command_masked_by_a_named_settings_file_says_so_and_keeps_the_inherited_default() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home_path = dir.path().join("settings.json");
    std::fs::write(
        &home_path,
        r#"{"advisorModel": "anthropic/claude-opus-4-5"}"#,
    )
    .expect("seed home settings");

    let mut config = test_config();
    config.image_model = Some("openai/custom-artist".to_string());
    config.named_image_model = Some("openai/custom-artist".to_string());
    let mut session = Session::new("test").with_stored_history();
    scripted_image_settings::with_path(home_path.clone(), || {
        set_image_model(&mut session, &mut config, "openai/gpt-image-1");
    });

    assert_eq!(session.image_model(), Some("openai/gpt-image-1"));
    assert_eq!(
        config.image_model(),
        Some("openai/custom-artist"),
        "the typed choice replaced the named file's model as the inherited default"
    );
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&home_path).expect("read home"))
            .expect("valid json");
    assert_eq!(saved["imageModel"], "openai/gpt-image-1");
    let note = session
        .transcript
        .iter()
        .rev()
        .find(|entry| entry.speaker == crate::state::Speaker::System)
        .map(|entry| entry.text.as_str())
        .expect("a note");
    assert!(
        note.contains("--settings") && note.contains("openai/custom-artist"),
        "the person was not told the typed choice is masked: {note}"
    );
}

/// `/image-model` opened through the production opener lists only image-capable models an API-key
/// provider serves, does not ask the ChatGPT or xAI accounts, and lets the eligible row be picked.
#[test]
fn image_model_picker_opened_for_real_lists_only_eligible_rows() {
    scripted_account::offer(vec![candidate(
        "chatgpt/gpt-image-1",
        Some("chatgpt"),
        &[],
        &["image"],
    )]);
    scripted_xai::offer(vec![candidate(
        "xai/grok-imagine-image",
        Some("xai"),
        &[],
        &["image"],
    )]);

    let config = test_config();
    let mut session = Session::new("test");
    open_image_model_picker(
        &mut session,
        &config,
        crate::model_prompt::Scope::EverySession,
    );
    assert!(session.settle_picking());
    assert_eq!(
        scripted_account::asked(),
        0,
        "the image picker must not query the ChatGPT account"
    );
    assert_eq!(
        scripted_xai::asked(),
        0,
        "the image picker must not query the xAI account"
    );
    let expected = match session.picking() {
        Some(crate::picking::Picking::ImageModel(picker)) => {
            let keys: Vec<&str> = picker.matching().iter().map(|m| m.key.as_str()).collect();
            // The alias `artist` sends `gpt-image-1`, so it is offered under its alias; the alias
            // `gpt-image-lookalike` sends a chat model and is not.
            assert_eq!(
                keys,
                vec!["openai/artist", "openai/gpt-image-1"],
                "{keys:?}"
            );
            picker
                .matching()
                .iter()
                .find(|m| m.key == "openai/gpt-image-1")
                .map(|m| (*m).clone())
        }
        _ => None,
    }
    .expect("the image picker did not open");

    session.press_in_picking(KeyCode::Enter, KeyModifiers::NONE);
    let picked = session.take_pick().expect("picked eligible image model");
    assert_eq!(
        picked,
        crate::picking::Picked::ImageModel(expected, crate::model_prompt::Scope::EverySession)
    );
}

/// A person who types `/image-model` for a model and sees nothing change needs to know which of two
/// different things happened: the machine settings forbid the model (a policy they cannot work
/// around by configuring a provider) or no configured provider route serves it (which they can fix
/// in settings). Each gets its own note, and in both the model already in force stays in force, so
/// a refused attempt never leaves image generation pointed somewhere unusable.
#[test]
fn image_model_command_refuses_a_denied_model_and_an_unconfigured_provider() {
    let dir = tempfile::tempdir().expect("tempdir");
    let managed = dir.path().join("managed.json");
    std::fs::write(&managed, r#"{"models": {"deny": ["openai/gpt-image-1"]}}"#)
        .expect("write managed");
    let mut config = test_config();
    config.models = bravebot_config::Managed::at(&managed).models().clone();
    config.image_model = Some("openai/custom-artist".to_string());
    let mut session = Session::new("test");

    let last_note = |session: &Session| {
        session
            .transcript
            .iter()
            .rev()
            .find(|entry| entry.speaker == crate::state::Speaker::System)
            .map(|entry| entry.text.clone())
            .expect("a note")
    };

    set_image_model(&mut session, &mut config, "openai/gpt-image-1");
    assert_eq!(session.image_model(), None, "a denied model was accepted");
    assert_eq!(config.image_model(), Some("openai/custom-artist"));
    let denied = last_note(&session);
    assert!(
        denied.contains("no request is made for openai/gpt-image-1"),
        "expected the managed refusal note, got: {denied}"
    );

    set_image_model(&mut session, &mut config, "unknown-provider/foo");
    assert_eq!(
        session.image_model(),
        None,
        "an unserved model was accepted"
    );
    assert_eq!(config.image_model(), Some("openai/custom-artist"));
    let unserved = last_note(&session);
    assert!(
        unserved.contains("unknown-provider/foo")
            && unserved.contains("does not use an OpenAI-style API-key provider"),
        "expected the not-supported note, got: {unserved}"
    );
}

#[test]
fn image_model_command_sets_model_and_turns_off() {
    let mut config = test_config();
    let mut session = Session::new("test");

    // Unsupported routes are refused without changing session override.
    set_image_model(&mut session, &mut config, "chatgpt/gpt-image-1");
    assert_eq!(session.image_model(), None);
    set_image_model(&mut session, &mut config, "anthropic/claude-image");
    assert_eq!(session.image_model(), None);

    // Supported OpenAI-style API-key model is accepted and updates config.image_model.
    set_image_model(&mut session, &mut config, "openai/custom-artist");
    assert_eq!(session.image_model(), Some("openai/custom-artist"));
    assert_eq!(config.image_model(), Some("openai/custom-artist"));
    assert_eq!(
        session.image_model_in_force(&config),
        Some("openai/custom-artist")
    );

    // `/image-model off` disables image_generate for this session and reports the newly persisted
    // model in config.image_model.
    set_image_model(&mut session, &mut config, IMAGE_MODEL_OFF);
    assert_eq!(session.image_model(), Some(""));
    assert_eq!(session.image_model_in_force(&config), None);
    let last_note = session
        .transcript
        .iter()
        .rev()
        .find(|entry| entry.speaker == crate::state::Speaker::System)
        .map(|entry| entry.text.as_str())
        .expect("off note");
    assert!(
        last_note.contains("openai/custom-artist"),
        "expected /image-model off note to name the updated model, got: {last_note}"
    );
    let task = with_session_image_model(Task::new("draw a cat"), &session);
    assert_eq!(task.image_model.as_deref(), Some(""));
}

/// An image picker opened under a running turn with its rows still on the way is settled by the
/// step a turn takes on every frame, and not only by `settle_picking`. Rejects: leaving
/// `Picking::ImageModel` out of the loading check that step starts with, which keeps the picker on
/// "loading" for the rest of the turn.
#[test]
fn an_image_picker_opened_under_a_turn_is_settled_by_the_step_the_turn_takes_each_frame() {
    use crate::picking::Picking;
    let config = test_config();
    let (answer, listing) = std::sync::mpsc::channel();
    let mut session = a_turn_running_on("first");
    open_image_model_picker_awaiting(
        &mut session,
        &config,
        listing,
        crate::model_prompt::Scope::EverySession,
    );
    assert!(
        session.picking_is_loading(),
        "the image picker was not waiting on its rows"
    );
    assert!(
        !settle_picking_during_a_turn(&mut session),
        "the step reported rows before any arrived"
    );

    answer
        .send(Ok((
            vec![candidate(
                "openai/gpt-image-1",
                Some("openai"),
                &[],
                &["image"],
            )],
            Vec::new(),
        )))
        .expect("the picker dropped its listing");

    assert!(settle_picking_during_a_turn(&mut session));
    assert!(!session.picking_is_loading());
    let rows = match session.picking() {
        Some(Picking::ImageModel(picker)) => Some(picker.matching().len()),
        _ => None,
    };
    assert_eq!(
        rows,
        Some(1),
        "the image picker closed or did not take its rows"
    );
}
