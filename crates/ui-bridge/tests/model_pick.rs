//! The model a window's new chat opens on and its catalogue reports: the pick `/model` records under
//! `~/.bravebot`, ranked against the settings layers as the terminal ranks it (BACKEND-11), and set
//! aside with the terminal's sentence where nothing configured serves it (BACKEND-47).
//!
//! Driven through the binary, because the record lives in the person's home.

#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a test fails by panicking"
)]
#![expect(
    clippy::needless_pass_by_value,
    reason = "a request's params are built in the call that sends them"
)]
#![expect(
    clippy::let_underscore_must_use,
    reason = "a scratch directory or a child that is already gone needs no cleaning"
)]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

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
    ask_with(home, &[], requests)
}

/// [`ask`], with `variables` set in the program's environment as well.
fn ask_with(home: &Path, variables: &[(&str, &str)], requests: &[(&str, Value)]) -> Vec<Value> {
    let mut rpc = Rpc::start(home, variables);
    requests
        .iter()
        .map(|(method, params)| rpc.call(method, params.clone()))
        .collect()
}

/// How long a request waits for its answer before the test fails.
const PATIENCE: Duration = Duration::from_secs(60);

/// One `bravebot-rpc` with `home`, for a test whose later requests name what an earlier one
/// answered. Ended when dropped.
struct Rpc {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    /// The lines the program writes, read on a thread of their own so a wait can have a deadline.
    said: mpsc::Receiver<String>,
    asked: u64,
}

impl Rpc {
    fn start(home: &Path, variables: &[(&str, &str)]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_bravebot-rpc"))
            .current_dir(home)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", home)
            .env("OPENROUTER_API_KEY", "a-token")
            .envs(variables.iter().copied())
            .env_remove("BRAVEBOT_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("bravebot-rpc starts");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout");
        let (sender, said) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            stdin,
            said,
            asked: 0,
        }
    }

    /// Send a request and wait for its answer, for at most [`PATIENCE`]. A program that ends or
    /// stays silent fails the test with the method that got no answer, and is killed so that
    /// dropping it does not wait on it.
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.asked += 1;
        let id = self.asked;
        let request = json!({"id": id, "method": method, "params": params});
        let stdin = self.stdin.as_mut().expect("stdin");
        writeln!(stdin, "{request}").expect("the request is written");
        let deadline = Instant::now() + PATIENCE;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = match self.said.recv_timeout(left) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => {
                    let _ = self.child.kill();
                    panic!("bravebot-rpc did not answer {method} within {PATIENCE:?}");
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let _ = self.child.kill();
                    panic!("bravebot-rpc ended without answering {method}");
                }
            };
            let message: Value = serde_json::from_str(&line).expect("a JSON line");
            if message["id"] == id {
                return message;
            }
        }
    }
}

impl Drop for Rpc {
    fn drop(&mut self) {
        drop(self.stdin.take());
        // A program still running once its input has closed is not waited on past the patience a
        // request has: it is killed, so a test never hangs here.
        let deadline = Instant::now() + PATIENCE;
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A pick written to the file `/model` writes is the model a new chat in the window opens on, and
/// the catalogue reports it as recorded and in force over the person's own `model` key. The
/// regression it rejects is a window that reports the configured model whatever was recorded.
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

/// The record `/model` writes and reads, as the file holds it.
fn the_record(home: &Path) -> Option<String> {
    std::fs::read_to_string(home.join(".bravebot/model")).ok()
}

/// `model.set` writes the name to the file `/model` writes, as `store::save_model` writes it, and a
/// later process reads it back as the pick: a new chat there opens on it and its catalogue reports
/// it in force. The regression it rejects is a window pick kept only by the window, which a later
/// `bravebot` would not read.
#[test]
fn a_model_the_window_records_is_the_file_model_writes() {
    let (home, project) = home("recorded", A_GATEWAY_AND_ITS_MODEL, CONFIGURED);
    let answers = ask(
        &home,
        &[("model.set", json!({"directory": project, "model": PICKED}))],
    );
    let answer = &answers[0]["ok"];
    assert_eq!(answer["recorded"], PICKED, "{}", answers[0]);
    assert_eq!(answer["inForce"], PICKED);
    assert_eq!(answer["outranked"], false);
    let file = the_record(&home).expect("the record");
    assert_eq!(file, format!("{PICKED}\n"));
    assert_eq!(
        bravebot_session::store::parse_model(&file).as_deref(),
        Some(PICKED)
    );

    let later = ask(
        &home,
        &[
            ("session.new", json!({"directory": project})),
            ("models.list", json!({"directory": project})),
        ],
    );
    assert_eq!(later[0]["ok"]["model"], PICKED, "{}", later[0]);
    assert_eq!(later[1]["ok"]["inForce"], PICKED, "{}", later[1]);
    let _ = std::fs::remove_dir_all(&home);
}

/// A model a tier variable names is recorded as the tier word, as the terminal's picker records it,
/// so the next session opens on whatever the variable names by then (BACKEND-47). A model no tier
/// names is recorded as it is.
#[test]
fn a_tier_the_window_records_is_written_as_its_word() {
    let (home, project) = home("tier", "{}", "");
    let bedrock = [
        ("BRAVEBOT_USE_BEDROCK", "1"),
        ("AWS_REGION", "us-west-2"),
        ("ANTHROPIC_DEFAULT_SONNET_MODEL", "sonnet-arn-1"),
    ];
    let answers = ask_with(
        &home,
        &bedrock,
        &[(
            "model.set",
            json!({"directory": project, "model": "sonnet-arn-1"}),
        )],
    );
    assert_eq!(answers[0]["ok"]["recorded"], "sonnet", "{}", answers[0]);
    assert_eq!(the_record(&home).as_deref(), Some("sonnet\n"));

    let answers = ask_with(
        &home,
        &bedrock,
        &[(
            "model.set",
            json!({"directory": project, "model": "claude-3-haiku"}),
        )],
    );
    assert_eq!(
        answers[0]["ok"]["recorded"], "claude-3-haiku",
        "{}",
        answers[0]
    );
    assert_eq!(the_record(&home).as_deref(), Some("claude-3-haiku\n"));
    let _ = std::fs::remove_dir_all(&home);
}

/// A model that is not a string, a blank or missing name, a name written for a service no
/// `provider` block configures (BACKEND-3), and a name longer than the record holds are each a
/// `bad_request`, and the record is left as it was. A model the machine's managed file refuses is
/// checked in `models.rs`, because that file is at a fixed path a test cannot redirect.
///
/// The over-long name is the regression of a `model.set` that writes before it checks: the record
/// reads back as no pick, so the pick it held is lost though the request was refused.
#[test]
fn a_refused_or_malformed_pick_is_not_recorded() {
    let (home, project) = home("refused", A_GATEWAY_AND_ITS_MODEL, PICKED);
    let too_long = "m".repeat(129);
    let answers = ask(
        &home,
        &[
            ("model.set", json!({"directory": project, "model": 3})),
            ("model.set", json!({"directory": project, "model": "   "})),
            ("model.set", json!({"directory": project, "model": null})),
            ("model.set", json!({"directory": project})),
            (
                "model.set",
                json!({"directory": project, "model": A_GONE_PICK}),
            ),
            (
                "model.set",
                json!({"directory": project, "model": too_long}),
            ),
        ],
    );
    for answer in &answers {
        assert_eq!(answer["error"]["code"], "bad_request", "{answer}");
    }
    let said = answers[4]["error"]["message"].as_str().unwrap_or_default();
    assert!(said.contains(A_GONE_PICK), "{}", answers[4]);
    assert_eq!(the_record(&home), Some(format!("{PICKED}\n")));
    let _ = std::fs::remove_dir_all(&home);
}

/// `session.report.status`, the window's `/status`, names the model a chat naming none is asked on,
/// which is the recorded pick where it is in force (BACKEND-11). The regression it rejects is a
/// status that names the configured model while the chat's turns ask for the pick.
#[test]
fn the_status_of_a_chat_naming_no_model_names_the_recorded_pick() {
    let (home, project) = home("status", A_GATEWAY_AND_ITS_MODEL, PICKED);
    let mut rpc = Rpc::start(&home, &[]);
    let opened = rpc.call("session.new", json!({"directory": project}));
    let session = opened["ok"]["session"].clone();
    assert!(session.is_string(), "{opened}");
    let status = rpc.call("session.report.status", json!({"session": session}));
    assert_eq!(status["ok"]["model"], PICKED, "{status}");
    drop(rpc);
    let _ = std::fs::remove_dir_all(&home);
}

/// The status of a chat the window names a model for names that model, which its next turn sends,
/// even where the terminal has recorded a different pick since the chat opened. The regression it
/// rejects is a status that reads the record again and names a model the chat's turns do not ask for.
#[test]
fn the_status_of_a_chat_names_the_model_the_window_says_it_is_on() {
    let (home, project) = home("status-held", A_GATEWAY_AND_ITS_MODEL, PICKED);
    let mut rpc = Rpc::start(&home, &[]);
    let opened = rpc.call("session.new", json!({"directory": project}));
    let session = opened["ok"]["session"].clone();
    assert_eq!(opened["ok"]["model"], PICKED, "{opened}");
    // The terminal records another pick while the chat is open.
    std::fs::write(home.join(".bravebot/model"), format!("{CONFIGURED}\n")).expect("a new pick");
    let status = rpc.call(
        "session.report.status",
        json!({"session": session, "model": PICKED}),
    );
    assert_eq!(status["ok"]["model"], PICKED, "{status}");
    drop(rpc);
    let _ = std::fs::remove_dir_all(&home);
}

/// A third model the gateway serves, so a project's pick, the global pick and the configured model
/// can each be told apart.
const ANOTHER: &str = "openrouter/z-ai/glm-4-32b";

/// The record `/model` keeps for `project` under `home`, as `store::save_project_model` files it.
fn the_project_record_path(home: &Path, project: &Path) -> PathBuf {
    let resolved = project.canonicalize().expect("the project exists");
    home.join(".bravebot/project-model")
        .join(bravebot_agent::home::exact_key_for(&resolved))
}

/// Where the window's folder has a pick of its own, `session.new`, `models.list`, `model.set` and
/// `/status` each answer for that folder's pick and not the global one, and `model.set` writes the
/// folder's record and leaves the global one as it was (BACKEND-11). The regression it rejects is a
/// bridge call site that drops the window's directory and so reads or writes only the global pick.
#[test]
fn a_folders_own_pick_decides_every_window_call_that_names_the_folder() {
    let settings = A_GATEWAY_AND_ITS_MODEL.replace(
        r#""z-ai/glm-4.5": {}"#,
        r#""z-ai/glm-4.5": {}, "z-ai/glm-4-32b": {}"#,
    );
    let (home, project) = home("project-pick", &settings, ANOTHER);
    let record = the_project_record_path(&home, &project);
    std::fs::create_dir_all(record.parent().expect("a parent")).expect("the records' folder");
    std::fs::write(&record, format!("{PICKED}\n")).expect("the folder's pick");

    let mut rpc = Rpc::start(&home, &[]);
    let opened = rpc.call("session.new", json!({"directory": project}));
    assert_eq!(opened["ok"]["model"], PICKED, "{opened}");
    let listed = rpc.call("models.list", json!({"directory": project}));
    assert_eq!(listed["ok"]["recorded"], PICKED, "{listed}");
    assert_eq!(listed["ok"]["inForce"], PICKED, "{listed}");
    let status = rpc.call(
        "session.report.status",
        json!({"session": opened["ok"]["session"]}),
    );
    assert_eq!(status["ok"]["model"], PICKED, "{status}");

    let set = rpc.call(
        "model.set",
        json!({"directory": project, "model": CONFIGURED}),
    );
    assert_eq!(set["ok"]["recorded"], CONFIGURED, "{set}");
    assert_eq!(set["ok"]["inForce"], CONFIGURED, "{set}");
    assert_eq!(
        std::fs::read_to_string(&record).ok(),
        Some(format!("{CONFIGURED}\n")),
        "model.set did not write the folder's record"
    );
    assert_eq!(
        the_record(&home),
        Some(format!("{ANOTHER}\n")),
        "model.set wrote the global record though the folder's decides"
    );
    let reopened = rpc.call("session.new", json!({"directory": project}));
    assert_eq!(reopened["ok"]["model"], CONFIGURED, "{reopened}");
    drop(rpc);
    let _ = std::fs::remove_dir_all(&home);
}

/// A pick `model.set` could not write under `~/.bravebot` is an error saying it could not be saved,
/// and is not answered as recorded, so the picker does not claim the pick was kept for new chats.
/// The regression it rejects is a `model.set` that trusts a best-effort write.
#[test]
fn a_pick_that_could_not_be_saved_is_reported_and_not_claimed() {
    let home = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-scratch/model-pick/unwritable");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a home");
    // A file where the directory should be: nothing can be recorded beneath it.
    std::fs::write(home.join(".bravebot"), "not a directory").expect("a file in the way");
    // The service is configured by the environment, since the person's own settings cannot exist.
    let answers = ask_with(
        &home,
        &[
            ("BRAVE_AI_CHAT_ENDPOINT", "https://example.invalid"),
            ("BRAVE_SERVICES_KEY_ID", "a-key-id"),
            ("SERVICES_KEY_AICHAT", "a-signing-key"),
            ("BRAVEBOT_DEFAULT_MODEL", "a-configured-model"),
        ],
        &[(
            "model.set",
            json!({"directory": home, "model": "a-picked-model"}),
        )],
    );
    assert!(answers[0]["ok"].is_null(), "{}", answers[0]);
    assert_eq!(answers[0]["error"]["code"], "internal", "{}", answers[0]);
    assert!(
        answers[0]["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("could not be saved")),
        "{}",
        answers[0]
    );
    let _ = std::fs::remove_dir_all(&home);
}
