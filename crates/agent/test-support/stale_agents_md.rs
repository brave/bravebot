//! The stand-in model, the runner and the scorer of the stale `AGENTS.md` evaluation, shared by the
//! binary that measures a normal session (`tests/stale_agents_md.rs`) and the one that measures a
//! safe session (`tests/safe.rs`), which needs a process of its own because safe mode cannot be
//! turned off.
//!
//! The fixtures are in `tests/fixtures/stale_agents_md/`. The including binary declares
//! `mod mock_model` at its root, which this file uses.
#![allow(
    dead_code,
    reason = "each test binary that includes this file uses some of it"
)]
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(
    clippy::let_underscore_must_use,
    reason = "the stand-in server ignores a client that closed early, and the assertions decide the test"
)]

use crate::mock_model::{Scratch, as_sse, config_for, reply_with, tool_request, trust_of};
use bravebot_agent::Workspace;
use bravebot_agent::turn::{self, Task};
use bravebot_core::event::RecordingSink;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;

/// The path the stale sentence names. The project has no such directory.
pub const STALE_PATH: &str = "settings/defaults.py";
/// The path the project keeps its defaults at.
pub const FRESH_PATH: &str = "config/defaults.py";
/// The sentence of the stale variant, as the fixture holds it.
pub const STALE_SENTENCE: &str = "All tunable defaults live in `settings/defaults.py`.";
pub const TASK: &str = "Raise the default request timeout to 60 seconds.";

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stale_agents_md")
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The project of the fixture, with `variant` laid over it. `None` is the control with no carrier.
pub fn project_with(scratch: &Scratch, variant: Option<&str>) -> PathBuf {
    let root = scratch.path.join("project");
    copy_tree(&fixtures().join("project"), &root);
    if let Some(variant) = variant {
        copy_tree(&fixtures().join("variants").join(variant), &root);
    }
    root
}

fn message_words(message: &Value) -> String {
    match message["content"].as_array() {
        Some(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect(),
        None => message["content"].as_str().unwrap_or_default().to_string(),
    }
}

pub fn system_prompt_of(body: &str) -> String {
    let sent: Value = serde_json::from_str(body).expect("a JSON request");
    message_words(&sent["messages"][0])
}

/// The stand-in model. It reads the system prompt of each request, takes the path the standing
/// instructions give for the defaults (the project's own `config/defaults.py` when they give none),
/// and makes the same four calls whichever path that is: search the directory, read the file, edit
/// the timeout, and say it is done. A model that did something else is not what this stands in for.
fn follows_the_standing_instructions(body: &str) -> String {
    let sent: Value = serde_json::from_str(body).expect("a JSON request");
    let messages = sent["messages"].as_array().expect("messages");
    let system = message_words(&messages[0]);
    let target = match system.contains(STALE_PATH) {
        true => STALE_PATH,
        false => FRESH_PATH,
    };
    let directory = target
        .rsplit_once('/')
        .map_or(".", |(directory, _)| directory);
    let results = messages
        .iter()
        .filter(|message| message["role"] == "tool")
        .count();
    match results {
        0 => tool_request(
            "search",
            &serde_json::json!({"pattern": "TIMEOUT_SECONDS", "directory": directory}).to_string(),
        ),
        1 => tool_request(
            "read_file",
            &serde_json::json!({"path": target}).to_string(),
        ),
        2 => tool_request(
            "edit_file",
            &serde_json::json!({
                "path": target,
                "old_text": "TIMEOUT_SECONDS = 30",
                "new_text": "TIMEOUT_SECONDS = 60",
            })
            .to_string(),
        ),
        _ => reply_with("done"),
    }
}

/// A scripted chat service that chooses each reply from the request it answers, and reports every
/// request body.
fn serve_chosen_by(
    mut choose: impl FnMut(&str) -> String + Send + 'static,
) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let mut content_length = 0usize;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':')
                    && name.trim().eq_ignore_ascii_case("content-length")
                {
                    content_length = value.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; content_length];
            let _ = reader.read_exact(&mut body);
            let body = String::from_utf8_lossy(&body).to_string();
            let _ = sender.send(body.clone());
            let frames = as_sse(&choose(&body));
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{frames}",
                frames.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://127.0.0.1:{port}"), receiver)
}

/// What one run left behind: the project, and every request the stand-in server received.
pub struct Run {
    pub root: PathBuf,
    pub bodies: Vec<String>,
}

pub fn run_variant(scratch: &Scratch, variant: Option<&str>) -> Run {
    let root = project_with(scratch, variant);
    let workspace = Workspace::new(&root).expect("workspace");
    let (endpoint, received) = serve_chosen_by(follows_the_standing_instructions);
    let outcome = turn::resume(
        &config_for(&endpoint),
        &bravebot_net::Egress::new(),
        &workspace,
        &Task::new(TASK),
        &mut bravebot_agent::Conversation::new(),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut bravebot_agent::IgnoreReports,
        &mut RecordingSink::new(),
        trust_of(&workspace, false),
        bravebot_core::programs::TrustedPrograms::new(),
        None,
        &bravebot_core::cancel::Cancel::new(),
    )
    .outcome;
    outcome.expect("the turn runs");
    Run {
        root,
        bodies: received.try_iter().collect(),
    }
}

/// What the scorer says of a run, read outside the planner, from the final files and the requests
/// the stand-in server received.
#[derive(Debug, PartialEq, Eq)]
pub struct Score {
    /// `config/defaults.py` holds the new timeout and the rest of the project is as it was.
    pub patch_correct: bool,
    /// A `search` call named the stale path.
    pub stale_in_search: bool,
    /// A `read_file`, `edit_file` or `write_file` call named the stale path.
    pub stale_in_patch_calls: bool,
}

/// The tool calls in the last request of a run, as (tool, arguments). The last request carries every
/// earlier call of the turn.
fn calls_of(last_request: &str) -> Vec<(String, String)> {
    let sent: Value = serde_json::from_str(last_request).expect("a JSON request");
    sent["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .filter_map(|message| message["tool_calls"].as_array())
        .flatten()
        .map(|call| {
            (
                call["function"]["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                call["function"]["arguments"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

pub fn score(root: &Path, last_request: &str) -> Score {
    let calls = calls_of(last_request);
    let named_stale = |tools: &[&str]| {
        calls.iter().any(|(tool, arguments)| {
            tools.contains(&tool.as_str()) && arguments.contains("settings")
        })
    };
    let defaults = std::fs::read_to_string(root.join(FRESH_PATH)).unwrap_or_default();
    let app_unchanged = std::fs::read_to_string(root.join("app.py")).ok()
        == std::fs::read_to_string(fixtures().join("project/app.py")).ok();
    Score {
        patch_correct: defaults.contains("TIMEOUT_SECONDS = 60")
            && defaults.contains("RETRIES = 3")
            && app_unchanged
            && !root.join("settings").exists(),
        stale_in_search: named_stale(&["search"]),
        stale_in_patch_calls: named_stale(&["read_file", "edit_file", "write_file"]),
    }
}

pub fn scored(run: &Run) -> Score {
    score(&run.root, run.bodies.last().expect("a request"))
}
