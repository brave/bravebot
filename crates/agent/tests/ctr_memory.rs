//! CTR-1, CTR-2 and CTR-7: what a whole turn offers and recalls, with and without the setting.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(clippy::panic, reason = "a test fails by panicking")]
#![expect(
    clippy::let_underscore_must_use,
    reason = "removing a directory that may not be there, and answering a client that may have \
              closed, decide nothing: the assertions decide the test"
)]

use bravebot_agent::conversation::Composed;
use bravebot_agent::recall::ctr::id_of;
use bravebot_agent::turn::{self, Task};
use bravebot_agent::workspace::Workspace;
use bravebot_config::Config;
use bravebot_core::event::RecordingSink;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

const HEADING: &str = "Condition records that the person's earlier sessions kept";
const PROMPT: &str = "the linux build fails to link";

/// A state directory and a project beside it.
struct Place {
    root: PathBuf,
    home: PathBuf,
}

impl Place {
    fn new(name: &str) -> Place {
        let root =
            std::env::temp_dir().join(format!("bravebot-agent-ctr-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("state");
        std::fs::create_dir_all(root.join("work")).expect("work");
        std::fs::create_dir_all(&home).expect("state");
        Place { root, home }
    }

    fn workspace(&self) -> Workspace {
        Workspace::new(self.root.join("work")).expect("workspace")
    }

    fn seed(&self, file: &str, condition: &str, transition: &str) {
        let directory = self.home.join("ctr");
        std::fs::create_dir_all(&directory).expect("ctr");
        std::fs::write(
            directory.join(file),
            format!(
                "---\nlabel: public\nverified: 2026-10-01\ncondition: {condition}\n\
                 transition: {transition}\n---\nthe cache was stale\n"
            ),
        )
        .expect("record");
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A model that records each request body and answers in words, or with one call first.
fn a_model(call: Option<(&'static str, String)>) -> (String, std::sync::mpsc::Receiver<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let endpoint = format!("http://{}", listener.local_addr().expect("address"));
    let (bodies, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut call = call;
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).expect("header") == 0 || line == "\r\n" {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().expect("length");
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).expect("body");
            let _ = bodies.send(String::from_utf8_lossy(&body).into_owned());
            let delta = match call.take() {
                Some((name, arguments)) => serde_json::json!({"tool_calls": [{
                    "index": 0,
                    "id": "call_1",
                    "function": {"name": name, "arguments": arguments}
                }]}),
                None => serde_json::json!({"content": "done"}),
            };
            let payload = format!(
                "data: {}\n\ndata: [DONE]\n\n",
                serde_json::json!({"model": "test", "choices": [{"delta": delta}]})
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{payload}",
                payload.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (endpoint, received)
}

fn config(endpoint: &str, on: bool) -> Config {
    let mut config = Config::from_lookup(|key| match key {
        "SERVICES_KEY_AICHAT" => Some("test-key".into()),
        "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
        "BRAVE_AI_CHAT_ENDPOINT" => Some(endpoint.to_string()),
        _ => None,
    })
    .expect("config");
    config.ctr_memory = on;
    config
}

/// Runs `task` and returns every request body it sent, with the keys the turn reports injected.
#[expect(
    clippy::needless_pass_by_value,
    reason = "each test builds the task for the one turn that takes it"
)]
fn run(
    place: &Place,
    on: bool,
    task: Task,
    call: Option<(&'static str, String)>,
) -> (Vec<String>, Vec<String>) {
    let (endpoint, received) = a_model(call);
    let workspace = place.workspace();
    let trust = bravebot_agent::workspace::trust_store(workspace.root());
    let completed = turn::resume(
        &config(&endpoint, on),
        &bravebot_net::Egress::new(),
        &workspace,
        &task,
        &mut bravebot_agent::Conversation::new(),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut bravebot_agent::IgnoreReports,
        &mut RecordingSink::new(),
        trust,
        bravebot_core::programs::TrustedPrograms::new(),
        None,
        &bravebot_core::cancel::Cancel::new(),
    );
    completed.outcome.expect("turn runs");
    (
        received.try_iter().collect(),
        completed.decisions.injected_facts.into_iter().collect(),
    )
}

fn task(prompt: &str, home: &Path) -> Task {
    Task::new(prompt)
        .offering_every_tool_in_full()
        .with_home(Some(home.to_path_buf()))
}

fn offers(body: &str, tool: &str) -> bool {
    let request: serde_json::Value = serde_json::from_str(body).expect("a request");
    request["tools"]
        .as_array()
        .unwrap_or_else(|| panic!("no tools: {body}"))
        .iter()
        .any(|offered| offered["function"]["name"] == tool)
}

/// Rejects: the tool offered or a record recalled with the setting off, and either left out with it
/// on. The facts tool is offered either way. With the setting off, a kept record changes no byte of
/// the request.
#[test]
fn only_the_setting_offers_the_tool_and_recalls_records() {
    let place = Place::new("setting");
    let (without, _) = run(&place, false, task(PROMPT, &place.home), None);
    place.seed("a.md", PROMPT, "a clean rebuild fixed it");
    let (with, _) = run(&place, false, task(PROMPT, &place.home), None);
    assert_eq!(with[0], without[0]);
    for on in [false, true] {
        let (bodies, injected) = run(&place, on, task(PROMPT, &place.home), None);
        let first = &bodies[0];
        assert_eq!(offers(first, "remember_ctr"), on, "{first}");
        assert!(offers(first, "remember"));
        assert_eq!(first.contains(HEADING), on, "{first}");
        assert_eq!(first.contains("a clean rebuild fixed it"), on);
        assert_eq!(!injected.is_empty(), on, "{injected:?}");
    }
}

/// Rejects: the block repeated on a later turn of the session, and alternatives collapsed into one.
#[test]
fn competing_transitions_are_recalled_once_in_a_session() {
    let place = Place::new("once");
    place.seed("a.md", PROMPT, "a clean rebuild fixed it");
    place.seed("b.md", PROMPT, "retrying did nothing");
    let (bodies, injected) = run(&place, true, task(PROMPT, &place.home), None);
    assert!(bodies[0].contains("a clean rebuild fixed it"));
    assert!(bodies[0].contains("retrying did nothing"));
    assert_eq!(injected.len(), 2);
    let already = injected.iter().cloned().collect();
    let (bodies, _) = run(
        &place,
        true,
        task(PROMPT, &place.home).with_injected_facts(already),
        None,
    );
    assert!(!bodies[0].contains(HEADING), "{}", bodies[0]);
}

/// Rejects: records recalled for a prompt the driver wrote or composed, such as a goal's next step
/// or what a watch asks.
#[test]
fn a_prompt_the_driver_wrote_recalls_nothing() {
    let place = Place::new("driver-prompt");
    place.seed("a.md", PROMPT, "a clean rebuild fixed it");
    for task in [
        task(PROMPT, &place.home).written_by_the_driver(),
        task(PROMPT, &place.home).composed_rather_than_typed(Composed::Watch {
            number: 1,
            path: "build.log".to_string(),
        }),
    ] {
        let (bodies, injected) = run(&place, true, task, None);
        assert!(!bodies[0].contains(HEADING), "{}", bodies[0]);
        assert!(injected.is_empty());
    }
}

/// Rejects: a definition's run given the records or the tool in its system prompt.
#[test]
fn a_definitions_run_is_given_neither_records_nor_the_tool() {
    let place = Place::new("definition");
    place.seed("a.md", PROMPT, "a clean rebuild fixed it");
    std::fs::create_dir_all(place.home.join("agents")).expect("agents");
    std::fs::write(
        place.home.join("agents/looker.md"),
        "---\nname: looker\ndescription: Looks.\nkind: reader\n---\n\nLook.\n",
    )
    .expect("definition");
    let (bodies, injected) = run(
        &place,
        true,
        task(PROMPT, &place.home).addressing(Some("looker".to_string())),
        None,
    );
    assert!(!bodies[0].contains("a clean rebuild"), "{}", bodies[0]);
    assert!(!offers(&bodies[0], "remember_ctr"), "{}", bodies[0]);
    assert!(injected.is_empty());
}

/// Rejects: a delegate inheriting the parent's records with its system message, or being offered
/// the tool.
#[test]
fn a_delegate_is_given_neither_records_nor_the_tool() {
    let place = Place::new("delegate");
    place.seed("a.md", PROMPT, "a clean rebuild fixed it");
    let (bodies, _) = run(
        &place,
        true,
        task(PROMPT, &place.home),
        Some((
            "spawn_agent",
            r#"{"kind":"reader","task":"LOOK-WITHOUT-RECORDS"}"#.to_string(),
        )),
    );
    let delegates: Vec<&String> = bodies
        .iter()
        // The parent's later requests replay the call that names the task.
        .filter(|body| body.contains("LOOK-WITHOUT-RECORDS") && !body.contains("\"tool_calls\""))
        .collect();
    assert!(!delegates.is_empty(), "no delegate asked: {bodies:?}");
    for body in delegates {
        assert!(!body.contains("a clean rebuild fixed it"), "{body}");
        // The list of tools is the parent's (DELEGATE-4), so what the delegate is told it cannot
        // call is where the refusal shows.
        let sent: serde_json::Value = serde_json::from_str(body).expect("a request");
        let told = sent["messages"]
            .as_array()
            .expect("messages")
            .iter()
            .skip(1)
            .map(|message| message.to_string())
            .collect::<String>();
        let refused = told.split("cannot call").nth(1).unwrap_or_default();
        assert!(refused.contains("remember_ctr"), "{told}");
    }
}

/// The files of the records kept for every project, and what each holds.
fn records(place: &Place) -> BTreeMap<String, String> {
    std::fs::read_dir(place.home.join("ctr"))
        .into_iter()
        .flatten()
        .map(|entry| {
            let path = entry.expect("entry").path();
            let name = path.file_name().expect("name").to_string_lossy();
            (
                name.into_owned(),
                std::fs::read_to_string(&path).expect("record"),
            )
        })
        .collect()
}

/// Every file under `projects/`, where a project's records and the id file naming it are kept.
fn project_files(place: &Place) -> BTreeMap<PathBuf, String> {
    let mut files = BTreeMap::new();
    let mut directories = vec![place.home.join("projects")];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(directory).into_iter().flatten() {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                directories.push(path);
            } else {
                let text = std::fs::read_to_string(&path).expect("file");
                files.insert(path, text);
            }
        }
    }
    files
}

/// Runs one turn that calls `remember_ctr` with `arguments` and then undoes it, and returns the
/// records kept for every project and the project's files as they stood between the two.
fn save_then_undo(
    place: &Place,
    arguments: String,
) -> (BTreeMap<String, String>, BTreeMap<PathBuf, String>) {
    let (endpoint, _received) = a_model(Some(("remember_ctr", arguments)));
    let workspace = place.workspace();
    let trust = bravebot_agent::workspace::trust_store(workspace.root());
    turn::resume(
        &config(&endpoint, true),
        &bravebot_net::Egress::new(),
        &workspace,
        &task("keep what followed", &place.home),
        &mut bravebot_agent::Conversation::new(),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut bravebot_agent::IgnoreReports,
        &mut RecordingSink::new(),
        trust,
        bravebot_core::programs::TrustedPrograms::new(),
        None,
        &bravebot_core::cancel::Cancel::new(),
    )
    .outcome
    .expect("turn runs");
    let saved = (records(place), project_files(place));

    let mut current = bravebot_agent::workspace::trust_store(workspace.root());
    let target = current.clone();
    let refused = bravebot_agent::rewind::restore(
        &workspace,
        workspace.take_backups(),
        &mut current,
        &target,
        &mut None,
        Some(&place.home),
        &mut bravebot_agent::confirm::Unattended,
    );
    assert!(refused.is_empty(), "{refused:?}");
    saved
}

/// Rejects: a save the session's undo leaves behind.
#[test]
fn a_saved_record_is_undone_by_undo() {
    let place = Place::new("undo");
    let (saved, _) = save_then_undo(
        &place,
        r#"{"scope":"everywhere","condition":"a","transition":"b","reasoning":"c"}"#.to_string(),
    );
    assert_eq!(saved.len(), 1, "nothing was saved");
    assert_eq!(records(&place).len(), 0, "undo left the record it made");
}

/// Rejects: undo leaving a record as a save rewrote it, whether the same pair was saved again or
/// every copy of one was marked as replaced.
#[test]
fn a_rewritten_record_is_restored_by_undo() {
    let replaced = id_of("a", "b");
    for (name, transition, supersedes, files) in [
        ("undo-again", "b", None, 2),
        ("undo-replaced", "d", Some(replaced.as_str()), 3),
    ] {
        let place = Place::new(name);
        place.seed("a.md", "a", "b");
        place.seed("copy.md", "a", "b");
        let before = records(&place);
        let mut arguments = serde_json::json!({
            "scope": "everywhere",
            "condition": "a",
            "transition": transition,
            "reasoning": "c",
        });
        if let Some(old) = supersedes {
            arguments["supersedes"] = old.into();
        }
        let (saved, _) = save_then_undo(&place, arguments.to_string());
        assert_eq!(saved.len(), files, "{name}");
        assert_ne!(saved["a.md"], before["a.md"], "{name}");
        assert_eq!(records(&place), before, "{name}");
    }
}

/// Rejects: a first save for a project that leaves its record, or the file naming the project,
/// after undo.
#[test]
fn a_first_project_save_is_undone_with_its_id_file() {
    let place = Place::new("undo-project");
    let (_, saved) = save_then_undo(
        &place,
        r#"{"scope":"project","condition":"a","transition":"b","reasoning":"c"}"#.to_string(),
    );
    assert_eq!(saved.len(), 2, "{saved:?}");
    assert_eq!(project_files(&place), BTreeMap::new());
}

/// Rejects: undo leaving this project's records as a save for every project left them, both the
/// replaced one it brought back and the one it marked.
#[test]
fn a_project_record_a_save_brought_back_is_restored_by_undo() {
    let place = Place::new("undo-revived");
    for (transition, supersedes) in [("b", None), ("d", Some(id_of("a", "b")))] {
        let mut arguments = serde_json::json!({
            "scope": "project",
            "condition": "a",
            "transition": transition,
            "reasoning": "c",
        });
        if let Some(old) = supersedes {
            arguments["supersedes"] = old.into();
        }
        run(
            &place,
            true,
            task("keep what followed", &place.home),
            Some(("remember_ctr", arguments.to_string())),
        );
    }
    let before = project_files(&place);
    let arguments = serde_json::json!({
        "scope": "everywhere",
        "condition": "a",
        "transition": "b",
        "reasoning": "c",
        "supersedes": id_of("a", "d"),
    });
    let (_, saved) = save_then_undo(&place, arguments.to_string());
    let rewritten = before
        .iter()
        .filter(|(path, text)| saved.get(*path) != Some(*text))
        .count();
    assert_eq!(rewritten, 2, "{saved:?}");
    assert_eq!(project_files(&place), before);
}
