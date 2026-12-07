//! The model a window's new chat opens on and its catalogue reports: the pick `/model` records under
//! `~/.bravebot`, ranked against the settings layers as the terminal ranks it (BACKEND-11), and set
//! aside with the terminal's sentence where nothing configured serves it (BACKEND-47).
//!
//! Driven through the binary, because the record lives in the person's home.

#![allow(clippy::disallowed_methods, reason = "the test names its program")]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A gateway in the person's own settings file with two models, the `model` key naming one of them.
const A_GATEWAY_AND_ITS_MODEL: &str = r#"{
    "provider": {
        "openrouter": {
            "env": ["OPENROUTER_API_KEY"],
            "options": {"baseURL": "http://127.0.0.1:1/api/v1"},
            "models": {"z-ai/glm-4.6": {}, "z-ai/glm-4.5": {}}
        }
    },
    "model": "openrouter/z-ai/glm-4.6"
}"#;

/// The model the settings file names.
const CONFIGURED: &str = "openrouter/z-ai/glm-4.6";

/// The other model the gateway serves, which a test records as the pick.
const PICKED: &str = "openrouter/z-ai/glm-4.5";

/// A pick nothing configured serves: a name written for a service no `provider` block configures
/// (BACKEND-3).
const A_GONE_PICK: &str = "ollama/gone";

/// A home holding `settings` as the person's own file and `pick` as the record `/model` writes, and
/// a folder inside it to open chats in.
fn home(name: &str, settings: &str, pick: &str) -> (PathBuf, PathBuf) {
    let home = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-scratch/model-pick")
        .join(name);
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join(".bravebot")).expect("a home");
    std::fs::write(home.join(".bravebot/settings.json"), settings).expect("the person's settings");
    // Written as `store::save_model` writes it: the name and a newline.
    std::fs::write(home.join(".bravebot/model"), format!("{pick}\n")).expect("the pick");
    let project = home.join("project");
    std::fs::create_dir_all(&project).expect("a project");
    (home, project)
}

/// Answers to `requests`, in order, from one `bravebot-rpc` with `home`.
fn ask(home: &Path, requests: &[(&str, Value)]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bravebot-rpc"))
        .current_dir(home)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", home)
        .env("OPENROUTER_API_KEY", "a-token")
        .env_remove("BRAVEBOT_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("bravebot-rpc starts");
    let mut stdin = child.stdin.take().expect("stdin");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout"));
    let mut answers = Vec::new();
    for (id, (method, params)) in (1u64..).zip(requests) {
        let request = json!({"id": id, "method": method, "params": params});
        writeln!(stdin, "{request}").expect("the request is written");
        answers.push(loop {
            let mut line = String::new();
            assert_ne!(
                stdout.read_line(&mut line).expect("a line"),
                0,
                "bravebot-rpc ended without answering"
            );
            let message: Value = serde_json::from_str(&line).expect("a JSON line");
            if message["id"] == id {
                break message;
            }
        });
    }
    drop(stdin);
    let _ = child.wait();
    answers
}

/// A pick written to the file `/model` writes is the model a new chat in the window opens on, and
/// the catalogue reports it as recorded and in force over the person's own `model` key. The
/// regression it rejects is a window that reports the configured model, which is what `session.new`
/// did before it read the pick.
#[test]
fn a_pick_the_terminal_recorded_opens_a_new_window_chat() {
    let (home, project) = home("in-force", A_GATEWAY_AND_ITS_MODEL, PICKED);
    let answers = ask(
        &home,
        &[
            ("session.new", json!({"directory": project})),
            ("models.list", json!({"directory": project})),
        ],
    );
    assert_eq!(answers[0]["ok"]["model"], PICKED, "{}", answers[0]);
    assert_eq!(answers[0]["ok"]["modelSetAside"], Value::Null);
    let listed = &answers[1]["ok"];
    assert_eq!(listed["recorded"], PICKED, "{}", answers[1]);
    assert_eq!(listed["inForce"], PICKED);
    assert_eq!(listed["outranked"], false);
    assert_eq!(listed["defaultModel"], CONFIGURED);
    let _ = std::fs::remove_dir_all(&home);
}

/// The file `--settings` named outranks the pick, and a new chat opens on the model that file
/// names. A checkout's own `.bravebot/settings.json` cannot name a model (BACKEND-33), so it does
/// not outrank the pick and a chat in that checkout still opens on it.
#[test]
fn a_named_settings_files_model_outranks_the_windows_record_and_a_checkouts_does_not() {
    let (home, project) = home(
        "outranked",
        &A_GATEWAY_AND_ITS_MODEL.replace(r#""model": "openrouter/z-ai/glm-4.6""#, r#""x": 1"#),
        PICKED,
    );
    std::fs::create_dir_all(project.join(".bravebot")).expect("a checkout's folder");
    std::fs::write(
        project.join(".bravebot/settings.json"),
        format!(r#"{{"model": "{CONFIGURED}"}}"#),
    )
    .expect("the checkout's settings");
    let named = home.join("named.json");
    std::fs::write(&named, format!(r#"{{"model": "{CONFIGURED}"}}"#)).expect("a named file");

    let answers = ask(
        &home,
        &[
            ("session.new", json!({"directory": project})),
            ("models.list", json!({"directory": project})),
            ("settings.select", json!({"path": named})),
            ("session.new", json!({"directory": project})),
            ("models.list", json!({"directory": project})),
        ],
    );
    assert_eq!(answers[0]["ok"]["model"], PICKED, "{}", answers[0]);
    assert_eq!(answers[1]["ok"]["outranked"], false, "{}", answers[1]);
    assert_eq!(answers[1]["ok"]["inForce"], PICKED);

    assert!(answers[2]["ok"].is_object(), "{}", answers[2]);
    assert_eq!(answers[3]["ok"]["model"], CONFIGURED, "{}", answers[3]);
    assert_eq!(answers[3]["ok"]["modelSetAside"], Value::Null);
    let listed = &answers[4]["ok"];
    assert_eq!(listed["outranked"], true, "{}", answers[4]);
    assert_eq!(listed["recorded"], PICKED);
    assert_eq!(listed["inForce"], Value::Null);
    let _ = std::fs::remove_dir_all(&home);
}

/// A pick nothing configured serves is set aside for the configured model: a new chat opens on that
/// model and says so with the sentence the terminal prints, the catalogue carries the same sentence
/// as a warning naming no command, and the record is left as it was (BACKEND-47).
#[test]
fn a_recorded_pick_nothing_serves_is_set_aside_in_the_window() {
    let (home, project) = home("set-aside", A_GATEWAY_AND_ITS_MODEL, A_GONE_PICK);
    let sentence = format!(
        "ignoring {A_GONE_PICK}, picked with /model, because no configured service serves it"
    );
    let answers = ask(
        &home,
        &[
            ("session.new", json!({"directory": project})),
            ("models.list", json!({"directory": project})),
        ],
    );
    assert_eq!(answers[0]["ok"]["model"], CONFIGURED, "{}", answers[0]);
    assert_eq!(answers[0]["ok"]["modelSetAside"], sentence.as_str());
    let listed = &answers[1]["ok"];
    assert_eq!(listed["recorded"], A_GONE_PICK, "{}", answers[1]);
    assert_eq!(listed["inForce"], Value::Null);
    let warnings = listed["warnings"].as_array().expect("warnings");
    let at = warnings
        .iter()
        .position(|warning| warning == sentence.as_str())
        .unwrap_or_else(|| panic!("no warning named the pick: {}", answers[1]));
    assert_eq!(listed["warningCommands"][at], Value::Null);
    assert_eq!(
        std::fs::read_to_string(home.join(".bravebot/model")).ok(),
        Some(format!("{A_GONE_PICK}\n")),
        "the record was rewritten"
    );
    let _ = std::fs::remove_dir_all(&home);
}
