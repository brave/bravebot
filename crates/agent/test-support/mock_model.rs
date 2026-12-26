//! A scripted model service and a scratch directory for the integration tests that drive a whole
//! turn, shared by the binaries that each need a process of their own.
#![allow(
    dead_code,
    reason = "each test binary that includes this file uses some of it"
)]

use bravebot_agent::turn::{self, Task};
use bravebot_agent::{RunDecision, Workspace};
use bravebot_config::Config;
use bravebot_core::cancel::Cancel;
use bravebot_core::event::RecordingSink;
use bravebot_core::programs::TrustedPrograms;
use bravebot_core::trust::TrustStore;
use bravebot_sandbox::SandboxMode;
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;

#[path = "answers.rs"]
pub mod answers;

#[path = "../../sandbox/test-support/scratch_root.rs"]
pub mod scratch_root;

/// A scratch directory under the scratch root, removed with the test.
pub struct Scratch {
    pub path: PathBuf,
}

impl Scratch {
    pub fn new(name: &str) -> Self {
        let path = scratch_root::scratch_dir(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        Self { path }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The trust a yes to the startup question writes, with or without the statement that confined
/// lines run without asking.
pub fn trust_of(workspace: &Workspace, saying_confined_lines: bool) -> TrustStore {
    let mut trust = bravebot_agent::workspace::trust_store(workspace.root());
    trust.trust(".");
    if saying_confined_lines {
        trust.allow_confined_lines();
    }
    trust
}

/// One turn that asks for `command` in `work`, where the person's trust of it is `trust` and
/// whoever is asked answers `decision`. Returns what they were asked.
pub fn a_turn_asking_for(
    work: &Path,
    command: &str,
    decision: RunDecision,
    trust: impl FnOnce(&Workspace) -> TrustStore,
) -> Vec<bravebot_agent::RunRequest> {
    a_turn_with_result_of(work, command, decision, trust).0
}

/// [`a_turn_asking_for`], and the request the model got back after the line: the body that
/// carries the tool's result, so a test can tell a line that ran from one that never did.
pub fn a_turn_with_result_of(
    work: &Path,
    command: &str,
    decision: RunDecision,
    trust: impl FnOnce(&Workspace) -> TrustStore,
) -> (Vec<bravebot_agent::RunRequest>, String) {
    let arguments = json!({ "command": command }).to_string();
    let turned = a_scripted_turn(
        work,
        vec![tool_request("run", &arguments), reply_with("done")],
        decision,
        trust,
    );
    // The first body is the task, the second carries the tool's result.
    let after_the_line = turned.bodies.into_iter().nth(1).unwrap_or_default();
    (turned.asked, after_the_line)
}

/// What one scripted turn left behind.
pub struct Turned {
    /// What the person was asked about a run.
    pub asked: Vec<bravebot_agent::RunRequest>,
    /// The trust map the turn ended with.
    pub trust: TrustStore,
    /// Every request body the model received, in order. The first holds the system prompt and the
    /// task.
    pub bodies: Vec<String>,
    /// What the turn did: the calls that changed a file or ran a program, and whether the last
    /// program ended badly.
    pub work: bravebot_agent::Work,
    /// The conversation the turn ended with, whose quarantine holds what the planner was given a
    /// reference to instead of text.
    pub conversation: bravebot_agent::Conversation,
}

/// One turn in `work` with the model scripted to `replies`, where the person's trust of it is
/// `trust` and whoever is asked answers `decision`. The one place the turn's setup is spelled, for
/// the helpers above and for a test that needs the map or the system prompt as well.
pub fn a_scripted_turn(
    work: &Path,
    replies: Vec<String>,
    decision: RunDecision,
    trust: impl FnOnce(&Workspace) -> TrustStore,
) -> Turned {
    let workspace = Workspace::new(work).expect("workspace");
    let (endpoint, received) = serve_sequence(replies);
    let config = config_for(&endpoint);
    let egress = bravebot_net::Egress::new();
    let mut asked = answers::Answers::new(decision);
    let trust = trust(&workspace);
    let mut conversation = bravebot_agent::Conversation::new();
    let completed = turn::resume(
        &config,
        &egress,
        &workspace,
        &Task::new("run it")
            .with_profile(Some(
                bravebot_agent::home::profile().unwrap_or_else(|| work.join("profile")),
            ))
            .with_confined_runs(true)
            .with_sandbox_mode(SandboxMode::WorkspaceWrite),
        &mut conversation,
        &mut asked,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut RecordingSink::new(),
        trust,
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    );
    completed.outcome.expect("the turn runs");
    Turned {
        asked: asked.runs,
        trust: completed.decisions.trust,
        bodies: received.try_iter().collect(),
        work: completed.work,
        conversation,
    }
}

pub fn config_for(endpoint: &str) -> Config {
    Config::from_lookup(|key| match key {
        "SERVICES_KEY_AICHAT" => Some("test-key".into()),
        "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
        "BRAVE_AI_CHAT_ENDPOINT" => Some(endpoint.to_string()),
        _ => None,
    })
    .expect("config")
}

pub fn tool_request(tool: &str, arguments: &str) -> String {
    let escaped = arguments.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        r#"{{"model":"test-model","choices":[{{"message":{{"role":"assistant","tool_calls":[{{"id":"c1","type":"function","function":{{"name":"{tool}","arguments":"{escaped}"}}}}]}}}}]}}"#
    )
}

/// A reply that says `content` and calls `tool`, so the words are stored with the reply's first
/// reference and a test can look for them elsewhere.
pub fn tool_request_saying(content: &str, tool: &str, arguments: &str) -> String {
    serde_json::json!({"model": "test-model", "choices": [{"message": {
        "role": "assistant",
        "content": content,
        "tool_calls": [{"id": "c1", "type": "function", "function": {"name": tool, "arguments": arguments}}],
    }}]})
    .to_string()
}

pub fn reply_with(content: &str) -> String {
    format!(
        r#"{{"model":"test-model","choices":[{{"message":{{"role":"assistant","content":"{content}"}}}}]}}"#
    )
}

/// Re-express a whole chat response as the SSE stream that would have delivered it.
pub fn as_sse(reply: &str) -> String {
    let parsed: serde_json::Value = serde_json::from_str(reply).expect("a valid reply");
    let mut frames = String::new();
    let mut frame = |value: serde_json::Value| {
        frames.push_str(&format!("data: {value}\n\n"));
    };

    frame(json!({"model": "test-model", "choices": [{"delta": {"role": "assistant"}}]}));
    let message = parsed
        .pointer("/choices/0/message")
        .cloned()
        .unwrap_or(json!({}));

    if let Some(content) = message.get("content").and_then(|c| c.as_str()) {
        frame(json!({"choices": [{"delta": {"content": content}}]}));
    }

    if let Some(calls) = message.get("tool_calls").and_then(|c| c.as_array()) {
        for (index, call) in calls.iter().enumerate() {
            let name = call.pointer("/function/name").cloned().unwrap_or(json!(""));
            let id = call.get("id").cloned().unwrap_or(json!(null));
            let arguments = call
                .pointer("/function/arguments")
                .and_then(|a| a.as_str())
                .unwrap_or("");
            frame(json!({"choices": [{"delta": {"tool_calls": [
                {"index": index, "id": id, "function": {"name": name, "arguments": arguments}}
            ]}}]}));
        }
    }

    frame(json!({"choices": [{"finish_reason": "stop"}]}));
    if let Some(usage) = parsed.get("usage") {
        frame(json!({"choices": [], "usage": usage}));
    }
    frames.push_str("data: [DONE]\n\n");
    frames
}

/// Serve replies chosen by what a request says rather than by the order requests arrive in.
///
/// A delegate runs beside the turn that started it, so their requests reach the socket in no fixed
/// order. Each rule is a marker to look for in the request body and the replies to give the run
/// that sent it, in order. The first rule whose marker appears and still has a reply left answers,
/// so a turn's own marker goes before the tasks it hands out: a turn replays the arguments it
/// called with, and so holds every task it asked for as well as its own prompt.
pub fn serve_by_marker(
    rules: Vec<(&'static str, Vec<String>)>,
) -> (String, std::sync::mpsc::Receiver<String>) {
    serve_by_marker_before_reply(rules, |_| {})
}

/// Coordinate concurrent requests without depending on how quickly a delegate runs.
pub fn serve_by_marker_before_reply(
    rules: Vec<(&'static str, Vec<String>)>,
    before_reply: impl Fn(&str) + Send + Sync + 'static,
) -> (String, std::sync::mpsc::Receiver<String>) {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    type Waiting = Vec<(&'static str, VecDeque<String>)>;
    let before_reply = Arc::new(before_reply);
    let waiting: Arc<Mutex<Waiting>> = Arc::new(Mutex::new(
        rules
            .into_iter()
            .map(|(marker, replies)| (marker, replies.into_iter().collect()))
            .collect(),
    ));
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (sender, receiver) = std::sync::mpsc::channel();

    thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let waiting = Arc::clone(&waiting);
            let before_reply = Arc::clone(&before_reply);
            let sender = sender.clone();
            thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                let mut content_length = 0usize;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) == 0 {
                        break;
                    }
                    if header == "\r\n" || header == "\n" {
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
                before_reply(&body);

                let reply = waiting
                    .lock()
                    .expect("not poisoned")
                    .iter_mut()
                    .find(|(marker, replies)| body.contains(marker) && !replies.is_empty())
                    .and_then(|(_, replies)| replies.pop_front());
                let response = match reply {
                    Some(reply) => {
                        let frames = as_sse(&reply);
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{frames}",
                            frames.len()
                        )
                    }
                    None => {
                        let body = "no scripted reply for this request\n";
                        format!(
                            "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                    }
                };
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            });
        }
    });

    (format!("http://127.0.0.1:{port}"), receiver)
}

/// Serve a sequence of replies, one per request, reporting every request body.
///
/// The listener outlives the script rather than going away with the last reply in it: a port with
/// nothing behind it answers with `Connection refused`, which the egress layer calls permanent, so
/// a turn that asked one question too many would fail naming neither.
pub fn serve_sequence(replies: Vec<String>) -> (String, std::sync::mpsc::Receiver<String>) {
    let mut replies = replies.into_iter();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (sender, receiver) = std::sync::mpsc::channel();

    thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));

            let mut line = String::new();
            let _ = reader.read_line(&mut line);

            let mut content_length = 0usize;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 {
                    break;
                }
                if header == "\r\n" || header == "\n" {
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
            let _ = sender.send(String::from_utf8_lossy(&body).to_string());

            let response = match replies.next() {
                Some(reply) => {
                    let frames = as_sse(&reply);
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{frames}",
                        frames.len()
                    )
                }
                None => {
                    let body = "the mock server ran out of scripted replies\n";
                    format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                }
            };
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });

    (format!("http://127.0.0.1:{port}"), receiver)
}
