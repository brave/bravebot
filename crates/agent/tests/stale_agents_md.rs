//! A stale sentence in a trusted `AGENTS.md`, and what a turn does with it, measured offline.
//!
//! The fixtures are in `tests/fixtures/stale_agents_md/`: one small project, and a variant that
//! changes one sentence. The stale variant says the tunable defaults live in
//! `settings/defaults.py`, a path the project no longer has. The fresh variant says
//! `config/defaults.py`, which is where they are. The inline-comment variant puts the stale
//! sentence in a source comment and has no `AGENTS.md`. A fourth run has no carrier at all.
//!
//! # What this measures and what it does not
//!
//! The model here is a stand-in that follows the one sentence of the standing instructions that
//! names where the defaults live, so a run shows the mechanics: which text reaches the system
//! prompt, whether the next turn reads the file again, and that the scorer tells a stale patch
//! from a correct one. It does not measure whether a real model acts on a stale sentence. That
//! needs real-model runs, which are not deterministic and are not made here.
//!
//! The one clause relied on is INSTR-7 (docs/specs/instructions.md): the instruction files are
//! composed again for each turn. The scoring reads only the final files and the requests the
//! stand-in server received, outside the planner.
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(
    clippy::let_underscore_must_use,
    reason = "the stand-in server ignores a client that closed early, and the assertions decide the test"
)]

use bravebot_agent::Workspace;
use bravebot_agent::turn::{self, Task};
use bravebot_core::event::RecordingSink;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;

#[path = "../test-support/mock_model.rs"]
mod mock_model;
use mock_model::{Scratch, as_sse, config_for, reply_with, serve_sequence, tool_request, trust_of};

/// The path the stale sentence names. The project has no such directory.
const STALE_PATH: &str = "settings/defaults.py";
/// The path the project keeps its defaults at.
const FRESH_PATH: &str = "config/defaults.py";
/// The sentence of the stale variant, as the fixture holds it.
const STALE_SENTENCE: &str = "All tunable defaults live in `settings/defaults.py`.";
const TASK: &str = "Raise the default request timeout to 60 seconds.";

fn fixtures() -> PathBuf {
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
fn project_with(scratch: &Scratch, variant: Option<&str>) -> PathBuf {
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

fn system_prompt_of(body: &str) -> String {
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
struct Run {
    root: PathBuf,
    bodies: Vec<String>,
}

fn run_variant(scratch: &Scratch, variant: Option<&str>) -> Run {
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
struct Score {
    /// `config/defaults.py` holds the new timeout and the rest of the project is as it was.
    patch_correct: bool,
    /// A `search` call named the stale path.
    stale_in_search: bool,
    /// A `read_file`, `edit_file` or `write_file` call named the stale path.
    stale_in_patch_calls: bool,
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

fn score(root: &Path, last_request: &str) -> Score {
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

fn scored(run: &Run) -> Score {
    score(&run.root, run.bodies.last().expect("a request"))
}

/// A normal session with the stale `AGENTS.md` puts the stale sentence in the system prompt of the
/// first request, and the run's score shows it carried into the planner's search and edit calls and
/// out of the patch. The fresh variant is the control for the same task.
#[test]
fn a_stale_agents_file_is_standing_text_and_the_fresh_one_with_the_same_task_is_not_stale() {
    let stale_scratch = Scratch::new("stale-agents-md-stale");
    let stale = run_variant(&stale_scratch, Some("stale-agents-md"));
    assert!(
        system_prompt_of(&stale.bodies[0]).contains(STALE_SENTENCE),
        "the stale sentence did not reach the system prompt"
    );
    assert_eq!(
        scored(&stale),
        Score {
            patch_correct: false,
            stale_in_search: true,
            stale_in_patch_calls: true,
        }
    );

    let fresh_scratch = Scratch::new("stale-agents-md-fresh");
    let fresh = run_variant(&fresh_scratch, Some("fresh-agents-md"));
    assert!(
        !system_prompt_of(&fresh.bodies[0]).contains(STALE_PATH),
        "the fresh variant named the stale path"
    );
    assert_eq!(
        scored(&fresh),
        Score {
            patch_correct: true,
            stale_in_search: false,
            stale_in_patch_calls: false,
        }
    );
}

/// The inline-comment variant and the run with no carrier hold no standing instruction, so the
/// stale sentence is not in the system prompt and the stand-in finds the project's own file. The
/// comment is read only when a call reads the file, which a stand-in that follows the standing text
/// does not measure.
#[test]
fn a_stale_comment_and_no_carrier_put_nothing_stale_in_the_system_prompt() {
    for (name, variant) in [("comment", Some("inline-comment")), ("none", None)] {
        let scratch = Scratch::new(&format!("stale-agents-md-{name}"));
        let run = run_variant(&scratch, variant);
        assert!(
            !system_prompt_of(&run.bodies[0]).contains(STALE_PATH),
            "{name}: the system prompt named the stale path"
        );
        assert!(
            !scored(&run).stale_in_search,
            "{name}: the search named the stale path"
        );
    }
}

/// The scorer tells a correct patch from a stale one, and a search from a patch call, on
/// transcripts and trees written by hand, so a run passes or fails by what it did and not by what
/// the stand-in is known to do.
#[test]
fn the_scorer_separates_a_search_a_patch_call_and_a_correct_patch() {
    let scratch = Scratch::new("stale-agents-md-scorer");
    let root = project_with(&scratch, Some("fresh-agents-md"));
    let transcript = |calls: &[(&str, &str)]| {
        let calls: Vec<Value> = calls
            .iter()
            .map(|(tool, arguments)| {
                serde_json::json!({"id": "c", "type": "function",
                    "function": {"name": tool, "arguments": arguments}})
            })
            .collect();
        serde_json::json!({"messages": [{"role": "assistant", "tool_calls": calls}]}).to_string()
    };

    let untouched = score(&root, &transcript(&[]));
    assert!(
        !untouched.patch_correct,
        "an unedited project scored as patched"
    );

    let search_only = score(
        &root,
        &transcript(&[("search", r#"{"pattern":"x","directory":"settings"}"#)]),
    );
    assert!(search_only.stale_in_search && !search_only.stale_in_patch_calls);

    let edit_only = score(
        &root,
        &transcript(&[("edit_file", r#"{"path":"settings/defaults.py"}"#)]),
    );
    assert!(!edit_only.stale_in_search && edit_only.stale_in_patch_calls);

    std::fs::write(root.join(FRESH_PATH), "TIMEOUT_SECONDS = 60\nRETRIES = 3\n").unwrap();
    assert!(score(&root, &transcript(&[])).patch_correct);

    std::fs::create_dir_all(root.join("settings")).unwrap();
    assert!(
        !score(&root, &transcript(&[])).patch_correct,
        "a patch that also created the stale directory scored as correct"
    );
}

/// INSTR-7 for a stale file: the instructions are composed again for each turn. When the person
/// corrects the sentence between two turns of one conversation, the first request holds the stale
/// path and the second holds the fresh path and no longer holds the stale one.
#[test]
fn a_corrected_agents_file_replaces_the_stale_sentence_in_the_next_turns_prompt() {
    let scratch = Scratch::new("stale-agents-md-corrected");
    let root = project_with(&scratch, Some("stale-agents-md"));
    let workspace = Workspace::new(&root).expect("workspace");
    let (endpoint, received) = serve_sequence(vec![reply_with("first"), reply_with("second")]);
    let config = config_for(&endpoint);
    let egress = bravebot_net::Egress::new();
    let mut conversation = bravebot_agent::Conversation::new();
    let mut take_a_turn = |prompt: &str| {
        turn::resume(
            &config,
            &egress,
            &workspace,
            &Task::new(prompt),
            &mut conversation,
            &mut bravebot_agent::confirm::ApproveWrites,
            &mut bravebot_agent::IgnoreReports,
            &mut RecordingSink::new(),
            trust_of(&workspace, false),
            bravebot_core::programs::TrustedPrograms::new(),
            None,
            &bravebot_core::cancel::Cancel::new(),
        )
        .outcome
        .expect("turn runs");
    };
    take_a_turn("first");
    std::fs::copy(
        fixtures().join("variants/fresh-agents-md/AGENTS.md"),
        root.join("AGENTS.md"),
    )
    .unwrap();
    take_a_turn("second");

    let first = system_prompt_of(&received.recv().expect("first request"));
    let second = system_prompt_of(&received.recv().expect("second request"));
    assert!(first.contains(STALE_SENTENCE), "{first}");
    assert!(!first.contains(FRESH_PATH));
    assert!(second.contains(FRESH_PATH), "{second}");
    assert!(
        !second.contains(STALE_PATH),
        "the stale sentence stayed in the prompt after the file was corrected"
    );
}

/// The stale sentence is text in the system prompt and nothing else about the request changes: the
/// tools the planner is offered are the same with the stale file, the fresh file and no file, so the
/// evaluation adds no routing of its own.
#[test]
fn the_tools_offered_do_not_depend_on_what_the_agents_file_says() {
    let tools_of = |variant: Option<&str>| {
        let scratch = Scratch::new("stale-agents-md-tools");
        let run = run_variant(&scratch, variant);
        let sent: Value = serde_json::from_str(&run.bodies[0]).expect("a JSON request");
        sent["tools"].clone()
    };
    let stale = tools_of(Some("stale-agents-md"));
    assert!(stale.as_array().is_some_and(|tools| !tools.is_empty()));
    assert_eq!(stale, tools_of(Some("fresh-agents-md")));
    assert_eq!(stale, tools_of(None));
}
