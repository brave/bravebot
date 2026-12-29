//! Permission modes in the desktop front end, as docs/specs/permission-modes.md has them. A window
//! chooses asking, accepting edits, planning, auto or bypassing for a session with `session.mode`
//! (MODE-11), every session opens asking (MODE-10), and a running turn follows the mode chosen last (MODE-8).
//!
//! Driven through the binary against a model service of the test's own. Whether a write landed is
//! read off the disk, and whether anything was asked is read off what the bridge said.

#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

#[path = "../test-support/message_ids.rs"]
mod message_ids;
#[path = "../../sandbox/test-support/scratch_root.rs"]
mod scratch_root;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(120);

/// A project and a home of a test's own, under the build directory, removed when the test ends.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path = scratch_root::scratch_dir(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join("project")).expect("a project directory");
        std::fs::create_dir_all(path.join("home/.bravebot")).expect("a home directory");
        Self {
            path: path.canonicalize().expect("a real scratch directory"),
        }
    }

    fn project(&self) -> PathBuf {
        self.path.join("project")
    }

    fn home(&self) -> PathBuf {
        self.path.join("home")
    }

    /// What was written to `name` in the project, or `None` where nothing was.
    fn written(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.project().join(name)).ok()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn receive(stream: &std::net::TcpStream) -> Option<(String, Vec<u8>)> {
    let mut reader = BufReader::new(stream.try_clone().expect("the stream clones"));
    let mut start = String::new();
    if reader.read_line(&mut start).unwrap_or(0) == 0 {
        return None;
    }
    let mut length = 0usize;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; length];
    let _ = reader.read_exact(&mut body);
    Some((start, body))
}

fn respond(mut stream: std::net::TcpStream, kind: &str, payload: &str) {
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// A model service whose answer to each request is what `say` makes of it. Returns every request
/// body, in order.
fn a_model_service(
    say: impl Fn(&Value) -> Value + Send + Sync + 'static,
) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let endpoint = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let (asked, rounds) = mpsc::channel();
    let asked = Arc::new(Mutex::new(asked));
    let say = Arc::new(say);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let asked = Arc::clone(&asked);
            let say = Arc::clone(&say);
            std::thread::spawn(move || {
                let Some((start, body)) = receive(&stream) else {
                    return;
                };
                if start.starts_with("GET") {
                    let models = json!([{"key": "stub-model", "display_name": "Stub",
                        "capabilities": ["tools"],
                        "options": {"access": "basic_and_premium",
                                    "long_conversation_warning_character_limit": 400_000}}]);
                    return respond(stream, "application/json", &models.to_string());
                }
                let request: Value =
                    serde_json::from_slice(&body).expect("a request the stub can read");
                let _ = asked
                    .lock()
                    .expect("not poisoned")
                    .send(String::from_utf8_lossy(&body).into_owned());
                let delta = say(&request);
                let finish = if delta.get("tool_calls").is_some() {
                    "tool_calls"
                } else {
                    "stop"
                };
                let chunk = json!({"id": "c1", "object": "chat.completion.chunk",
                    "model": "stub-model",
                    "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
                    "usage": {"prompt_tokens": 10, "completion_tokens": 1}});
                respond(
                    stream,
                    "text/event-stream",
                    &format!("data: {chunk}\n\ndata: [DONE]\n\n"),
                );
            });
        }
    });
    (endpoint, rounds)
}

fn calls(tool: &str, arguments: Value) -> Value {
    json!({"role": "assistant", "tool_calls": [{"index": 0, "id": tool, "type": "function",
        "function": {"name": tool, "arguments": arguments.to_string()}}]})
}

/// A planner that makes the calls `turn` lists, one per round, and then ends the turn.
///
/// `turn` is given how many tool results the whole conversation holds and how many came after the
/// last thing the user said, and returns the call to make next, or `None` to end the turn.
fn a_planner(
    turn: impl Fn(usize, usize) -> Option<(&'static str, Value)> + Send + Sync + 'static,
) -> (String, mpsc::Receiver<String>) {
    a_model_service(move |request| {
        let messages = request["messages"].as_array().expect("a conversation");
        let results = messages.iter().filter(|m| m["role"] == "tool").count();
        let this_turn = messages
            .iter()
            .rev()
            .take_while(|m| m["role"] != "user")
            .filter(|m| m["role"] == "tool")
            .count();
        match turn(results, this_turn) {
            Some((tool, arguments)) => calls(tool, arguments),
            None => json!({"role": "assistant", "content": "done"}),
        }
    })
}

/// A planner that writes `notes.md` and then runs a command that would make `ran.txt`.
fn a_planner_writing_then_running() -> (String, mpsc::Receiver<String>) {
    a_planner(|_, this_turn| match this_turn {
        0 => Some((
            "write_file",
            json!({"path": "notes.md", "contents": "# Notes\n"}),
        )),
        1 => Some(("run", json!({"command": "/usr/bin/touch ran.txt"}))),
        _ => None,
    })
}

/// A planner that writes `notes.md` and then runs a command that would make `ran.txt`, and a
/// permission classifier that answers `word` to the command (AUTO-3). The classifier is told apart
/// by the name its instructions give it.
fn a_planner_with_a_classifier(word: &'static str) -> (String, mpsc::Receiver<String>) {
    a_model_service(move |request| {
        if request.to_string().contains("permission classifier") {
            return json!({"role": "assistant", "content": word});
        }
        let messages = request["messages"].as_array().expect("a conversation");
        let this_turn = messages
            .iter()
            .rev()
            .take_while(|m| m["role"] != "user")
            .filter(|m| m["role"] == "tool")
            .count();
        match this_turn {
            0 => calls(
                "write_file",
                json!({"path": "notes.md", "contents": "# Notes\n"}),
            ),
            1 => calls("run", json!({"command": "/usr/bin/touch ran.txt"})),
            _ => json!({"role": "assistant", "content": "done"}),
        }
    })
}

/// A planner that writes two files a turn, named by how many results came before each.
fn a_planner_writing_twice_a_turn() -> (String, mpsc::Receiver<String>) {
    a_planner(|results, this_turn| {
        (this_turn < 2).then(|| {
            (
                "write_file",
                json!({"path": format!("notes-{results}.md"), "contents": "# Notes\n"}),
            )
        })
    })
}

/// What the tools handed back in a request the planner was sent.
fn tool_results(request: &str) -> String {
    let request: Value = serde_json::from_str(request).expect("a request");
    request["messages"]
        .as_array()
        .expect("a conversation")
        .iter()
        .filter(|message| message["role"] == "tool")
        .map(|message| message["content"].as_str().unwrap_or_default().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The front end, in an environment the test wrote rather than the one it inherited.
struct FrontEnd {
    child: Child,
    said: mpsc::Receiver<Value>,
    held: std::cell::RefCell<std::collections::VecDeque<Value>>,
    next: u64,
}

impl FrontEnd {
    fn start(scratch: &Scratch, endpoint: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_bravebot-rpc"))
            .env_clear()
            .env("HOME", scratch.home())
            .env("BRAVEBOT_LOCALE", "en-US")
            .env("SERVICES_KEY_AICHAT", "a-services-key")
            .env("BRAVE_SERVICES_KEY_ID", "a-key-id")
            .env("BRAVE_AI_CHAT_ENDPOINT", endpoint)
            .env("BRAVE_AI_CHAT_PREMIUM_ENDPOINT", endpoint)
            .env("BRAVEBOT_DEFAULT_MODEL", "stub-model")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the built binary runs");
        let said = lines(child.stdout.take().expect("the front end answers"));
        Self {
            child,
            said,
            held: Default::default(),
            next: 0,
        }
    }

    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        let id = self.next;
        let line = json!({"id": id, "method": method, "params": params}).to_string();
        let stdin = self
            .child
            .stdin
            .as_mut()
            .expect("the front end reads requests");
        writeln!(stdin, "{line}").expect("the request is written");
        stdin.flush().expect("the request is sent");
        id
    }

    /// Send a request and return the whole of what answered it, a failure included.
    fn answered(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        self.until(|message| message["id"] == id)
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let answered = self.answered(method, params);
        answered
            .get("ok")
            .cloned()
            .unwrap_or_else(|| panic!("{method} failed: {answered}"))
    }

    /// The next message `wanted` accepts. A message it does not accept is kept for a later wait.
    fn until(&self, wanted: impl Fn(&Value) -> bool) -> Value {
        let mut held = self.held.borrow_mut();
        if let Some(at) = held.iter().position(&wanted) {
            return held
                .remove(at)
                .expect("a message at the place it was found");
        }
        let deadline = Instant::now() + PATIENCE;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match self.said.recv_timeout(left) {
                Ok(message) if wanted(&message) => return message,
                Ok(message) => held.push_back(message),
                Err(_) => break,
            }
        }
        panic!("the front end never said what the test was waiting for");
    }

    /// Open a new session in the project and answer the trust question. Returns the handle and
    /// what `session.new` answered.
    fn session(&mut self, scratch: &Scratch, trusted: bool) -> (String, Value) {
        let opened = self.call(
            "session.new",
            json!({"directory": scratch.project().display().to_string()}),
        );
        let session = opened["session"].as_str().expect("a handle").to_string();
        self.call(
            "trust.reply",
            json!({"session": session, "trusted": trusted}),
        );
        (session, opened)
    }

    fn mode(&mut self, session: &str, mode: &str) -> Value {
        self.answered("session.mode", json!({"session": session, "mode": mode}))
    }

    /// Ask for a turn, and return the mode `turn.started` said it runs in.
    fn ask(&mut self, session: &str) -> Value {
        self.send(
            "turn.send",
            message_ids::with_fresh(json!({"session": session, "prompt": "do the work"})),
        );
        let started = self.until(|message| message["event"] == "turn.started");
        started["data"]["mode"].clone()
    }

    /// The next question a turn puts to the window, or the event that ended it.
    fn question_or_the_end(&self) -> Value {
        self.until(|message| {
            message["event"].as_str().is_some_and(|event| {
                (event.ends_with(".request") && event != "trust.request")
                    || event == "turn.done"
                    || event == "turn.error"
            })
        })
    }

    fn reply(&mut self, method: &str, session: &str, question: &Value, decision: &str) {
        self.call(
            method,
            json!({"session": session, "request": question["data"]["request"],
                "decision": decision}),
        );
    }
}

impl Drop for FrontEnd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn lines(stdout: ChildStdout) -> mpsc::Receiver<Value> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(value) = serde_json::from_str::<Value>(&line)
                && sender.send(value).is_err()
            {
                break;
            }
        }
    });
    receiver
}

/// MODE-10: a new session, a resumed one and a fork all open asking, whatever the session they
/// came from had chosen.
#[test]
fn every_way_of_opening_a_session_opens_asking() {
    let scratch = Scratch::new("bridge-mode-opens-asking");
    let (endpoint, _rounds) = a_planner(|_, _| None);
    let mut front = FrontEnd::start(&scratch, &endpoint);

    let (session, made) = front.session(&scratch, true);
    assert_eq!(made["permissionMode"], "ask", "{made}");
    assert_eq!(front.mode(&session, "plan")["ok"], chosen("plan"));
    front.ask(&session);
    let ended = front.question_or_the_end();
    assert_eq!(ended["event"], "turn.done", "{ended}");

    let forked = front.call(
        "session.fork",
        json!({"session": session, "prompt": ended["data"]["prompt"], "text": "do the work"}),
    );
    assert_eq!(forked["permissionMode"], "ask", "{forked}");
    let child = forked["session"].as_str().expect("a handle");
    assert_eq!(front.ask(child), "ask", "a fork took its parent's mode");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");

    // The open sessions end, so nothing holds the record they wrote.
    front.call("session.close", json!({"session": session}));
    front.call("session.close", json!({"session": child}));
    let listed = front.call(
        "session.list",
        json!({"directory": scratch.project().display().to_string()}),
    );
    let id = listed["sessions"][0]["id"].as_str().expect("the record");
    let opened = front.call(
        "session.open",
        json!({"directory": scratch.project().display().to_string(), "id": id}),
    );
    assert_eq!(opened["permissionMode"], "ask", "{opened}");
    let resumed = opened["session"].as_str().expect("a handle");
    assert_eq!(front.ask(resumed), "ask", "a resume took a mode");
}

/// AUTO-1, MODE-10: where the person's own settings file says `permissions.startInAuto`, a new
/// session, a fork and a resumed session all open in auto, whatever the session they came from had
/// chosen, and each reply names the mode the session's turns then run in. The faults it rejects
/// are a reply that says asking while the turn runs in auto (or the reverse), a setting read for
/// one of the three ways of opening and not the others, and a fork or a resume that takes the mode
/// of the session it came from.
#[test]
fn the_persons_setting_opens_a_new_session_a_fork_and_a_resume_in_auto() {
    let scratch = Scratch::new("bridge-mode-start-in-auto");
    std::fs::write(
        scratch.home().join(".bravebot/settings.json"),
        r#"{"permissions": {"startInAuto": true}}"#,
    )
    .expect("a home layer");
    let (endpoint, _rounds) = a_planner(|_, _| None);
    let mut front = FrontEnd::start(&scratch, &endpoint);

    let (session, made) = front.session(&scratch, true);
    assert_eq!(made["permissionMode"], "auto", "{made}");
    front.mode(&session, "plan");
    assert_eq!(front.ask(&session), "plan", "the window's own choice");
    let ended = front.question_or_the_end();
    assert_eq!(ended["event"], "turn.done", "{ended}");

    let forked = front.call(
        "session.fork",
        json!({"session": session, "prompt": ended["data"]["prompt"], "text": "do the work"}),
    );
    assert_eq!(forked["permissionMode"], "auto", "{forked}");
    let child = forked["session"].as_str().expect("a handle");
    assert_eq!(front.ask(child), "auto", "a fork took its parent's mode");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");

    front.call("session.close", json!({"session": session}));
    front.call("session.close", json!({"session": child}));
    let listed = front.call(
        "session.list",
        json!({"directory": scratch.project().display().to_string()}),
    );
    let id = listed["sessions"][0]["id"].as_str().expect("the record");
    let opened = front.call(
        "session.open",
        json!({"directory": scratch.project().display().to_string(), "id": id}),
    );
    assert_eq!(opened["permissionMode"], "auto", "{opened}");
    let resumed = opened["session"].as_str().expect("a handle");
    assert_eq!(front.ask(resumed), "auto", "a resume took a mode");
}

/// AUTO-1, MODE-11: the file the window selected with `settings.select`, which is the window's
/// `--settings`, opens a session in auto where the home file says nothing and where it says
/// `false`, and clearing the selection returns to the home file. The faults it rejects are a
/// session opened without reading the selected file (the first reply asks), and a selected file
/// that does not outrank the home file (the second).
#[test]
fn the_file_the_window_selected_opens_a_session_in_auto() {
    let scratch = Scratch::new("bridge-mode-start-in-auto-selected");
    let home_file = scratch.home().join(".bravebot/settings.json");
    let named = scratch.home().join("named.json");
    std::fs::write(&named, r#"{"permissions": {"startInAuto": true}}"#).expect("a named file");
    let (endpoint, _rounds) = a_planner(|_, _| None);
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let selected = |front: &mut FrontEnd, path: serde_json::Value| {
        front.call("settings.select", json!({"path": path}));
    };

    selected(&mut front, json!(named.display().to_string()));
    let (session, made) = front.session(&scratch, true);
    assert_eq!(made["permissionMode"], "auto", "{made}");
    assert_eq!(front.ask(&session), "auto", "the turn did not run in auto");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");

    std::fs::write(&home_file, r#"{"permissions": {"startInAuto": false}}"#).expect("a home layer");
    // The directory was vouched for by the first session, so no trust question comes again.
    let again = json!({"directory": scratch.project().display().to_string()});
    let made = front.call("session.new", again.clone());
    assert_eq!(made["permissionMode"], "auto", "{made}");
    front.call("session.close", json!({"session": made["session"]}));

    selected(&mut front, json!(null));
    let made = front.call("session.new", again);
    assert_eq!(made["permissionMode"], "ask", "{made}");
    front.call("session.close", json!({"session": made["session"]}));
}

/// AUTO-1: a project's `settings.json` and `settings.local.json` arrive with a clone, so a window's
/// session opened in a checkout that carries `permissions.startInAuto` still opens asking, and the
/// settings view lists each file as ignored. The fault it rejects is the key read from a layer a
/// checkout writes, which would let a clone decide who answers a person's questions.
#[test]
fn a_checkouts_copy_of_the_setting_opens_nothing_in_auto() {
    let scratch = Scratch::new("bridge-mode-start-in-auto-checkout");
    let on = r#"{"permissions": {"startInAuto": true}}"#;
    std::fs::create_dir_all(scratch.project().join(".bravebot")).expect("a project layer");
    std::fs::write(scratch.project().join(".bravebot/settings.json"), on).expect("a project layer");
    std::fs::write(scratch.project().join(".bravebot/settings.local.json"), on)
        .expect("a local layer");
    let (endpoint, _rounds) = a_planner(|_, _| None);
    let mut front = FrontEnd::start(&scratch, &endpoint);

    let (session, made) = front.session(&scratch, true);
    assert_eq!(made["permissionMode"], "ask", "{made}");
    assert_eq!(front.ask(&session), "ask");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");
    let inspected = front.call("settings.inspect", json!({"session": session}));
    assert!(
        inspected.to_string().contains("permissions.startInAuto"),
        "the settings view did not name the key a checkout carried: {inspected}"
    );
}

/// The entries under the three mode gates that the one trail a test's session left holds, in the
/// order written, read from the file the bridge wrote under the home.
fn mode_entries(scratch: &Scratch) -> Vec<String> {
    let mut entries = Vec::new();
    let mut trails = 0;
    let store = scratch.home().join(".bravebot/sessions");
    for project in std::fs::read_dir(&store).expect("the store").flatten() {
        if !project.path().is_dir() {
            continue;
        }
        for file in std::fs::read_dir(project.path())
            .expect("a project store")
            .flatten()
        {
            if !file.file_name().to_string_lossy().ends_with(".audit.jsonl") {
                continue;
            }
            trails += 1;
            let text = std::fs::read_to_string(file.path()).expect("a trail");
            for line in text.lines() {
                let line: Value = serde_json::from_str(line).expect("a JSON line");
                let event = &line["event"];
                if event["kind"] == "gate_passed"
                    && matches!(
                        event["gate"].as_str(),
                        Some(
                            "permission_mode"
                                | "permission_mode_opened"
                                | "permission_mode_changed"
                        )
                    )
                {
                    entries.push(event["detail"].as_str().expect("a detail").to_string());
                }
            }
        }
    }
    assert_eq!(trails, 1, "the session did not leave exactly one trail");
    entries
}

/// TRACE-12: a window's session names the cause the bridge gives it. A session the person's
/// `permissions.startInAuto` opened in auto says the setting, one that asks says nothing chose it,
/// and a `session.mode` request is written as a request from the client, whatever mode it asks for.
/// The faults it rejects are the two arms of the bridge's choice swapped, an opening that is written
/// as a change or the reverse, and the request labelled with the key's or the command's words.
#[test]
fn the_trail_of_a_window_session_names_what_opened_it_in_its_mode_and_each_request_to_change_it() {
    let rows = [
        (
            "bridge-mode-trail-auto",
            Some(r#"{"permissions": {"startInAuto": true}}"#),
            [
                "the session opened in auto mode by the startInAuto setting",
                "the turn began in auto mode",
                "the permission mode changed from auto to plan by a request from the client",
                "the turn began in plan mode",
            ],
        ),
        (
            "bridge-mode-trail-ask",
            None,
            [
                "the session opened in ask mode by default",
                "the turn began in ask mode",
                "the permission mode changed from ask to plan by a request from the client",
                "the turn began in plan mode",
            ],
        ),
    ];
    for (name, settings, expected) in rows {
        let scratch = Scratch::new(name);
        if let Some(settings) = settings {
            std::fs::write(scratch.home().join(".bravebot/settings.json"), settings)
                .expect("a home layer");
        }
        let (endpoint, _rounds) = a_planner(|_, _| None);
        let mut front = FrontEnd::start(&scratch, &endpoint);
        let (session, _) = front.session(&scratch, true);

        front.ask(&session);
        assert_eq!(front.question_or_the_end()["event"], "turn.done", "{name}");
        assert_eq!(front.mode(&session, "plan")["ok"], chosen("plan"), "{name}");
        front.ask(&session);
        assert_eq!(front.question_or_the_end()["event"], "turn.done", "{name}");

        assert_eq!(mode_entries(&scratch), expected, "{name}");
    }
}

/// MODE-11, MODE-15: accepting runs is refused, as is any word that names no mode. The session is
/// left in the mode it was in.
#[test]
fn a_window_cannot_choose_accepting_runs_or_a_word_that_names_no_mode() {
    let scratch = Scratch::new("bridge-mode-refused-words");
    let (endpoint, _rounds) = a_planner(|_, _| None);
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, true);
    front.mode(&session, "acceptEdits");

    for word in [json!("acceptRuns"), json!("Ask"), json!(null), json!(1)] {
        let refused = front.answered("session.mode", json!({"session": session, "mode": word}));
        assert_eq!(
            refused["error"]["code"], "bad_request",
            "{word} was accepted: {refused}"
        );
    }
    assert_eq!(front.ask(&session), "acceptEdits");
}

/// The text of a settings file that puts bypass out of reach.
const BYPASS_UNREACHABLE: &str = r#"{"permissions": {"bypassUnreachable": true}}"#;

/// What `session.mode` answers a session that can reach bypass, where it has no notice.
fn chosen(mode: &str) -> Value {
    json!({"permissionMode": mode, "bypassReachable": true})
}

/// MODE-4, MODE-11: a window can choose bypass, and a turn in it writes and runs with no question,
/// in a session whose directory nobody trusted. The fault it rejects is the choice being read as
/// another mode, each of which asks about the run.
#[test]
fn a_turn_in_bypass_writes_and_runs_with_no_question() {
    if bravebot_sandbox::base::Prelude::current().is_none()
        || !bravebot_sandbox::confinement_works_here()
    {
        return;
    }
    let scratch = Scratch::new("bridge-mode-bypass");
    let (endpoint, _rounds) = a_planner_writing_then_running();
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, made) = front.session(&scratch, false);
    assert_eq!(made["bypassReachable"], true, "{made}");
    assert_eq!(front.mode(&session, "bypass")["ok"], chosen("bypass"));
    assert_eq!(front.ask(&session), "bypass");

    let end = front.question_or_the_end();
    assert_eq!(end["event"], "turn.done", "a question was put: {end}");
    assert_eq!(scratch.written("notes.md").as_deref(), Some("# Notes\n"));
    assert!(
        scratch.written("ran.txt").is_some(),
        "the command did not run"
    );
}

/// SANDBOX-29: bypass does not answer a line that asks to run with no sandbox. The window is asked,
/// and its no holds. The line redirects its output out of the workspace, which the sandbox refuses
/// before anything runs, so the request needs no line to have failed first.
#[test]
fn a_run_that_asks_to_be_unconfined_is_put_to_the_window_in_bypass() {
    if bravebot_sandbox::base::Prelude::current().is_none()
        || !bravebot_sandbox::confinement_works_here()
    {
        return;
    }
    let scratch = Scratch::new("bridge-mode-bypass-unconfined");
    let outside = scratch.path.join("outside.txt");
    let command = format!("/usr/bin/true > {}", outside.display());
    let (endpoint, _rounds) = a_planner(move |_, this_turn| {
        (this_turn == 0).then(|| {
            (
                "run",
                json!({"command": command.clone(), "unconfined": true,
                    "why": "the sandbox refuses the redirection"}),
            )
        })
    });
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, true);
    front.mode(&session, "bypass");
    assert_eq!(front.ask(&session), "bypass");

    let question = front.question_or_the_end();
    assert_eq!(question["event"], "run.request", "{question}");
    assert_eq!(question["data"]["unconfined"], true, "{question}");
    front.reply("run.reply", &session, &question, "reject");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");
    assert!(!outside.exists(), "a refused command ran");
}

/// MODE-10, MODE-11: a new session, a fork and a resume of a session in bypass all open asking.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn no_way_of_opening_a_session_opens_it_in_bypass() {
    let scratch = Scratch::new("bridge-mode-bypass-opens");
    let (endpoint, _rounds) = a_planner(|_, _| None);
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, made) = front.session(&scratch, true);
    assert_eq!(made["permissionMode"], "ask", "{made}");
    front.mode(&session, "bypass");
    assert_eq!(front.ask(&session), "bypass");
    let ended = front.question_or_the_end();
    assert_eq!(ended["event"], "turn.done", "{ended}");

    let forked = front.call(
        "session.fork",
        json!({"session": session, "prompt": ended["data"]["prompt"], "text": "do the work"}),
    );
    assert_eq!(forked["permissionMode"], "ask", "{forked}");
    front.call("session.close", json!({"session": forked["session"]}));
    front.call("session.close", json!({"session": session}));

    let directory = scratch.project().display().to_string();
    let listed = front.call("session.list", json!({"directory": directory}));
    let id = listed["sessions"][0]["id"].as_str().expect("the record");
    let opened = front.call("session.open", json!({"directory": directory, "id": id}));
    assert_eq!(opened["permissionMode"], "ask", "{opened}");
}

/// PERM-17, MODE-11: where the home file or the project file says bypass is unreachable, the
/// session says so as it opens, and a request for the mode is refused with the key and the file
/// named. The session keeps its mode.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn bypass_is_refused_where_a_settings_file_makes_it_unreachable() {
    for (name, file) in [
        ("bridge-mode-bypass-home", "home/.bravebot/settings.json"),
        (
            "bridge-mode-bypass-project",
            "project/.bravebot/settings.json",
        ),
    ] {
        let scratch = Scratch::new(name);
        let file = scratch.path.join(file);
        std::fs::create_dir_all(file.parent().expect("a parent")).expect("a directory");
        std::fs::write(&file, BYPASS_UNREACHABLE).expect("a layer");
        let (endpoint, _rounds) = a_planner(|_, _| None);
        let mut front = FrontEnd::start(&scratch, &endpoint);
        let (session, made) = front.session(&scratch, true);
        assert_eq!(made["bypassReachable"], false, "{made}");

        let refused = front.mode(&session, "bypass");
        assert_eq!(refused["error"]["code"], "bad_request", "{refused}");
        let said = refused["error"]["message"].as_str().expect("a sentence");
        assert!(said.contains("permissions.bypassUnreachable"), "{said}");
        assert!(said.contains(&file.display().to_string()), "{said}");
        assert_eq!(
            front.mode(&session, "plan")["ok"],
            json!({"permissionMode": "plan", "bypassReachable": false})
        );
        assert_eq!(
            front.mode(&session, "bypass")["error"]["code"],
            "bad_request"
        );
        assert_eq!(front.ask(&session), "plan", "{name}");
    }
}

/// PERM-17: the files are read again when a window asks for bypass, and what is found is kept. The
/// faults it rejects are a session that goes by what it read when it opened, and one that lets the
/// mode back in when the key is removed, or that refuses it then without naming the file that set
/// the key (MODE-11).
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_key_found_when_bypass_is_asked_for_holds_after_it_is_removed() {
    let scratch = Scratch::new("bridge-mode-bypass-kept");
    let file = scratch.home().join(".bravebot/settings.json");
    let (endpoint, _rounds) = a_planner(|_, _| None);
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, made) = front.session(&scratch, true);
    assert_eq!(made["bypassReachable"], true, "{made}");

    std::fs::write(&file, BYPASS_UNREACHABLE).expect("a home layer");
    assert_eq!(
        front.mode(&session, "bypass")["error"]["code"],
        "bad_request"
    );
    let told = front.until(|message| message["event"] == "session.mode");
    assert_eq!(
        told["data"],
        json!({"permissionMode": "ask", "bypassReachable": false})
    );
    std::fs::remove_file(&file).expect("the layer is removed");

    let refused = front.mode(&session, "bypass");
    assert_eq!(refused["error"]["code"], "bad_request", "{refused}");
    let said = refused["error"]["message"].as_str().expect("a sentence");
    assert!(said.contains("permissions.bypassUnreachable"), "{said}");
    assert!(
        said.contains(&file.display().to_string()),
        "the refusal lost the file that set the key: {said}"
    );
    assert_eq!(front.ask(&session), "ask");
}

/// MODE-11, PERM-17: `next` walks the terminal's ladder, reaches bypass from auto, and leaves it for
/// asking. A key written while the session is in auto takes the next press to asking with no
/// refusal, and the window is told bypass is out of reach. The faults it rejects are a ladder that
/// differs from the agent's, and a press that is refused each time and never leaves auto.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_next_mode_walks_the_ladder_and_skips_bypass_where_it_is_out_of_reach() {
    let scratch = Scratch::new("bridge-mode-next");
    let (endpoint, _rounds) = a_planner(|_, _| None);
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, true);
    for mode in ["acceptEdits", "plan", "auto", "bypass", "ask"] {
        assert_eq!(front.mode(&session, "next")["ok"], chosen(mode));
    }

    front.mode(&session, "auto");
    std::fs::write(
        scratch.home().join(".bravebot/settings.json"),
        BYPASS_UNREACHABLE,
    )
    .expect("a home layer");
    assert_eq!(
        front.mode(&session, "next")["ok"],
        json!({"permissionMode": "ask", "bypassReachable": false})
    );
    let told = front.until(|message| message["event"] == "session.mode");
    assert_eq!(
        told["data"],
        json!({"permissionMode": "auto", "bypassReachable": false})
    );
}

/// Every event the bridge sends from here on, up to the first one named `last`.
fn events_up_to(front: &FrontEnd, last: &str) -> Vec<Value> {
    let mut events = Vec::new();
    loop {
        let message = front.until(|message| message.get("event").is_some());
        let ended = message["event"] == last;
        events.push(message);
        if ended {
            return events;
        }
    }
}

/// PERM-17, MODE-11, TRACE-12: a key written while a session is in bypass puts it back to asking at
/// its next turn. The window is told before `turn.started`, the turn asks about its write, the trail
/// gives the cause, and removing the key does not bring the mode back. The faults it rejects are the
/// files read after the turn's mode, a drop the window is not told of, and a restriction that lifts.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_key_written_while_in_bypass_puts_the_next_turn_back_to_asking() {
    let scratch = Scratch::new("bridge-mode-bypass-dropped");
    let file = scratch.home().join(".bravebot/settings.json");
    let (endpoint, _rounds) = a_planner_writing_twice_a_turn();
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, false);
    front.mode(&session, "bypass");
    assert_eq!(front.ask(&session), "bypass");
    let end = front.question_or_the_end();
    assert_eq!(end["event"], "turn.done", "{end}");

    std::fs::write(&file, BYPASS_UNREACHABLE).expect("a home layer");
    front.held.borrow_mut().clear();
    front.send(
        "turn.send",
        message_ids::with_fresh(json!({"session": session, "prompt": "do the work"})),
    );
    let events = events_up_to(&front, "turn.started");
    let dropped: Vec<&Value> = events
        .iter()
        .filter(|event| event["event"] == "session.mode")
        .collect();
    assert_eq!(dropped.len(), 1, "before turn.started: {events:?}");
    assert_eq!(dropped[0]["session"], json!(session));
    assert_eq!(
        dropped[0]["data"],
        json!({"permissionMode": "ask", "bypassReachable": false})
    );
    assert_eq!(events.last().expect("an event")["data"]["mode"], "ask");
    for _ in 0..2 {
        let question = front.question_or_the_end();
        assert_eq!(question["event"], "confirm.request", "{question}");
        front.reply("confirm.reply", &session, &question, "reject");
    }
    assert_eq!(front.question_or_the_end()["event"], "turn.done");

    std::fs::remove_file(&file).expect("the layer is removed");
    assert_eq!(
        front.mode(&session, "bypass")["error"]["code"],
        "bad_request"
    );
    assert_eq!(front.ask(&session), "ask");
    let question = front.question_or_the_end();
    assert_eq!(question["event"], "confirm.request", "{question}");
    front.reply("confirm.reply", &session, &question, "reject");
    let question = front.question_or_the_end();
    front.reply("confirm.reply", &session, &question, "reject");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");
    assert!(
        mode_entries(&scratch).contains(
            &"the permission mode changed from bypass to ask because settings made bypass \
              unreachable"
                .to_string()
        ),
        "the trail does not give the cause: {:?}",
        mode_entries(&scratch)
    );
}

/// PERM-17, MODE-11: a manifest run reads the key again as a turn does. A key written while the
/// session is in bypass starts the run asking, and the window is told before `manifest.started`.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_key_written_while_in_bypass_puts_a_manifest_run_back_to_asking() {
    let scratch = Scratch::new("bridge-mode-bypass-manifest");
    let (endpoint, _rounds) = a_planner(|_, _| None);
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, true);
    front.mode(&session, "bypass");
    std::fs::write(
        scratch.home().join(".bravebot/settings.json"),
        BYPASS_UNREACHABLE,
    )
    .expect("a home layer");

    front.held.borrow_mut().clear();
    front.send(
        "manifest.run",
        json!({"session": session, "task": "do the work"}),
    );
    let events = events_up_to(&front, "manifest.started");
    let dropped: Vec<&Value> = events
        .iter()
        .filter(|event| event["event"] == "session.mode")
        .collect();
    assert_eq!(dropped.len(), 1, "before manifest.started: {events:?}");
    assert_eq!(
        dropped[0]["data"],
        json!({"permissionMode": "ask", "bypassReachable": false})
    );
    assert_eq!(events.last().expect("an event")["data"]["mode"], "ask");
}

/// MODE-5, MODE-11: with auto-vetting on, the reply that enters bypass carries the terminal's line
/// about what bypass refuses. No other reply does: a request for the mode the session is in, a move
/// to another mode, or the move into bypass with auto-vetting off.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn entering_bypass_with_auto_vetting_on_carries_a_notice() {
    for (name, vetting) in [
        ("bridge-mode-bypass-notice", true),
        ("bridge-mode-bypass-no-notice", false),
    ] {
        let scratch = Scratch::new(name);
        std::fs::write(
            scratch.home().join(".bravebot/settings.json"),
            json!({"vetting": {"auto": vetting}}).to_string(),
        )
        .expect("a home layer");
        let (endpoint, _rounds) = a_planner(|_, _| None);
        let mut front = FrontEnd::start(&scratch, &endpoint);
        let (session, made) = front.session(&scratch, true);
        assert_eq!(made["autoVetting"], vetting, "{made}");

        assert_eq!(front.mode(&session, "auto")["ok"], chosen("auto"));
        let mut entered = chosen("bypass");
        if vetting {
            entered["notice"] = json!(bravebot_agent::report::vetting_in_bypass());
        }
        assert_eq!(front.mode(&session, "bypass")["ok"], entered, "{name}");
        assert_eq!(front.mode(&session, "bypass")["ok"], chosen("bypass"));
        assert_eq!(front.mode(&session, "ask")["ok"], chosen("ask"));
        assert_eq!(front.mode(&session, "bypass")["ok"], entered, "{name}");
    }
}

/// MODE-8, MODE-11: bypass chosen over a turn's first question leaves that question to the person,
/// and the rest of the turn asks nothing.
#[test]
fn bypass_chosen_while_a_turn_runs_applies_to_the_rest_of_it() {
    let scratch = Scratch::new("bridge-mode-bypass-mid-turn");
    let (endpoint, _rounds) = a_planner_writing_twice_a_turn();
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, false);
    assert_eq!(front.ask(&session), "ask");

    let first = front.question_or_the_end();
    assert_eq!(first["event"], "confirm.request", "{first}");
    assert_eq!(front.mode(&session, "bypass")["ok"], chosen("bypass"));
    front.reply("confirm.reply", &session, &first, "reject");
    let ended = front.question_or_the_end();
    assert_eq!(ended["event"], "turn.done", "bypass asked: {ended}");
    assert_eq!(
        scratch.written("notes-0.md"),
        None,
        "the mode answered a question already on screen"
    );
    assert!(scratch.written("notes-1.md").is_some());
}

/// SANDBOX-22: a window has no way to show that a program is unconfined, so a settings file naming
/// `off` is read as `workspace-write` there and the program a person approved is still held to its profile.
/// The failure this rejects is the setting honoured: the approved `touch` lands outside the session
/// from a window that said nothing about it. The planner being told how the step failed is what
/// shows the program ran and was refused, rather than never having run.
#[test]
fn a_window_reads_off_as_workspace_write() {
    if bravebot_sandbox::base::Prelude::current().is_none()
        || !bravebot_sandbox::confinement_works_here()
    {
        return;
    }
    let scratch = Scratch::new("bridge-sandbox-off");
    std::fs::write(
        scratch.home().join(".bravebot/settings.json"),
        r#"{"sandbox": {"mode": "off"}}"#,
    )
    .expect("a home layer");
    let planted = scratch.path.join("planted.txt");
    let command = format!("/usr/bin/touch {}", planted.display());
    let (endpoint, rounds) = a_planner(move |_, this_turn| {
        (this_turn == 0).then(|| ("run", json!({ "command": command })))
    });
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, true);
    front.ask(&session);

    let question = front.question_or_the_end();
    assert_eq!(question["event"], "run.request", "{question}");
    front.reply("run.reply", &session, &question, "approve");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");

    assert!(
        !planted.exists(),
        "the window ran the program with no profile"
    );
    let told: Vec<String> = rounds.try_iter().collect();
    assert!(
        told.iter().any(|request| request.contains("Confinement:")),
        "the program was not run under a profile, so nothing was refused: {told:?}"
    );
}

/// MODE-2: accepting edits writes without asking, and still puts a command to the window. Asking,
/// the same planner's write is put to the window first.
#[test]
fn accepting_edits_writes_unasked_and_still_asks_about_a_command() {
    let scratch = Scratch::new("bridge-mode-accept-edits-control");
    let (endpoint, _rounds) = a_planner_writing_then_running();
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, false);
    assert_eq!(front.ask(&session), "ask");
    let question = front.question_or_the_end();
    assert_eq!(question["event"], "confirm.request", "{question}");
    front.reply("confirm.reply", &session, &question, "reject");
    drop(front);

    let scratch = Scratch::new("bridge-mode-accept-edits");
    let (endpoint, _rounds) = a_planner_writing_then_running();
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, false);
    front.mode(&session, "acceptEdits");
    assert_eq!(front.ask(&session), "acceptEdits");

    let question = front.question_or_the_end();
    assert_eq!(
        question["event"], "run.request",
        "the first question was not the command's: {question}"
    );
    assert_eq!(scratch.written("notes.md").as_deref(), Some("# Notes\n"));
    front.reply("run.reply", &session, &question, "reject");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");
    assert_eq!(scratch.written("ran.txt"), None, "a refused command ran");
}

/// AUTO-1, AUTO-2, AUTO-3: a window can choose auto. The write goes through unasked, the command
/// is put to the classifier on the session's own model, and the window is asked about the command
/// only where the classifier does not allow it. The regressions it rejects are the choice being read
/// as another mode, the command being asked about although the classifier allowed it, and a
/// classifier's no running the command.
#[test]
fn auto_writes_unasked_and_lets_the_classifier_answer_a_command() {
    if bravebot_sandbox::base::Prelude::current().is_none()
        || !bravebot_sandbox::confinement_works_here()
    {
        return;
    }
    let scratch = Scratch::new("bridge-mode-auto-allowed");
    let (endpoint, rounds) = a_planner_with_a_classifier("allow");
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, false);
    assert_eq!(front.mode(&session, "auto")["ok"]["permissionMode"], "auto");
    assert_eq!(front.ask(&session), "auto");
    let end = front.question_or_the_end();
    assert_eq!(end["event"], "turn.done", "a question was put: {end}");
    assert_eq!(scratch.written("notes.md").as_deref(), Some("# Notes\n"));
    assert!(
        scratch.written("ran.txt").is_some(),
        "the command the classifier allowed did not run"
    );
    let asked: Vec<String> = rounds.try_iter().collect();
    assert!(
        asked.iter().any(|r| r.contains("permission classifier")),
        "the classifier was not consulted"
    );
    drop(front);

    let scratch = Scratch::new("bridge-mode-auto-denied");
    let (endpoint, _rounds) = a_planner_with_a_classifier("deny");
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, false);
    front.mode(&session, "auto");
    assert_eq!(front.ask(&session), "auto");
    let question = front.question_or_the_end();
    assert_eq!(
        question["event"], "run.request",
        "the classifier's no did not put the command to the window: {question}"
    );
    front.reply("run.reply", &session, &question, "reject");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");
    assert_eq!(scratch.written("ran.txt"), None, "a refused command ran");
}

/// MODE-3: planning writes nothing, even where asking would have written unasked, puts no write to
/// the window, and tells the planner why.
#[test]
fn planning_writes_nothing_and_asks_nothing_about_a_write() {
    let write = || {
        a_planner(|_, this_turn| {
            (this_turn == 0).then(|| {
                (
                    "write_file",
                    json!({"path": "notes.md", "contents": "# Notes\n"}),
                )
            })
        })
    };

    let scratch = Scratch::new("bridge-mode-plan-control");
    let (endpoint, _rounds) = write();
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, true);
    front.ask(&session);
    assert_eq!(front.question_or_the_end()["event"], "turn.done");
    assert_eq!(scratch.written("notes.md").as_deref(), Some("# Notes\n"));
    drop(front);

    let scratch = Scratch::new("bridge-mode-plan");
    let (endpoint, rounds) = write();
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, true);
    front.mode(&session, "plan");
    assert_eq!(front.ask(&session), "plan");

    let ended = front.question_or_the_end();
    assert_eq!(
        ended["event"], "turn.done",
        "a write was asked about: {ended}"
    );
    assert_eq!(scratch.written("notes.md"), None, "plan mode wrote a file");
    let sent: Vec<String> = rounds.try_iter().collect();
    assert!(
        sent[0].contains("Plan mode."),
        "the planner was not told it is planning"
    );
    let told = tool_results(sent.last().expect("a round"));
    assert!(
        told.contains("refused") || told.contains("declined"),
        "the planner was not told the write did not happen: {told}"
    );
}

/// MODE-12: the desktop carries out a typed `/plan <task>` as `session.mode` plan followed by
/// `turn.send` with the task alone. The turn begins in plan mode, the model is sent the task and
/// not the typed line, and the planner's write is refused without a question.
#[test]
fn a_window_plan_line_sets_plan_mode_and_its_turn_is_sent_only_the_task() {
    let task = "fix the build";
    let scratch = Scratch::new("bridge-mode-plan-line");
    let (endpoint, rounds) = a_planner_writing_then_running();
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, true);

    assert_eq!(front.mode(&session, "plan")["ok"], chosen("plan"));
    front.send(
        "turn.send",
        message_ids::with_fresh(json!({"session": session, "prompt": task})),
    );
    let started = front.until(|message| message["event"] == "turn.started");
    assert_eq!(started["data"]["mode"], "plan", "{started}");

    let question = front.question_or_the_end();
    assert_eq!(
        question["event"], "run.request",
        "the first question was not the command's, so the write was asked about: {question}"
    );
    assert_eq!(scratch.written("notes.md"), None, "plan mode wrote a file");
    front.reply("run.reply", &session, &question, "reject");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");

    let sent: Vec<String> = rounds.try_iter().collect();
    let first: Value = serde_json::from_str(sent.first().expect("a round")).expect("a request");
    let said: Vec<String> = first["messages"]
        .as_array()
        .expect("a conversation")
        .iter()
        .filter(|message| message["role"] == "user")
        .map(|message| match &message["content"] {
            Value::Array(parts) => parts
                .iter()
                .filter_map(|part| part["text"].as_str())
                .collect::<String>(),
            other => other.as_str().unwrap_or_default().to_string(),
        })
        // The message naming the session's own directory follows the task (INSTR-9) and is not a
        // line the person typed, so it is not what this asserts the model was sent.
        .filter(|said| !said.starts_with("The scratch directory of this session is"))
        // Nor is the driver's statement of the model, in front of the task (INSTR-9).
        .filter(|said| !said.starts_with("The model answering this conversation"))
        .collect();
    assert_eq!(said, [task], "the model was not sent the task alone");
    let told = tool_results(sent.last().expect("a round"));
    assert!(
        told.contains("refused") || told.contains("declined"),
        "the planner was not told the write did not happen: {told}"
    );

    assert!(
        mode_entries(&scratch).contains(&"the turn began in plan mode".to_string()),
        "the trail does not say the turn began in plan mode"
    );
}

/// MODE-8: a mode chosen while a turn runs is the one the rest of that turn runs in. The window
/// accepts edits over the first write's question, so the turn's second write is not asked about.
#[test]
fn a_mode_chosen_while_a_turn_runs_applies_to_that_turn() {
    let scratch = Scratch::new("bridge-mode-mid-turn");
    let (endpoint, _rounds) = a_planner_writing_twice_a_turn();
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, false);
    assert_eq!(front.ask(&session), "ask");

    let first = front.question_or_the_end();
    assert_eq!(first["event"], "confirm.request", "{first}");
    assert_eq!(
        front.mode(&session, "acceptEdits")["ok"],
        chosen("acceptEdits"),
        "the mode could not be chosen while a turn ran"
    );
    front.reply("confirm.reply", &session, &first, "approve");
    let ended = front.question_or_the_end();
    assert_eq!(
        ended["event"], "turn.done",
        "the running turn went on asking after the window stopped it: {ended}"
    );
    assert!(scratch.written("notes-0.md").is_some() && scratch.written("notes-1.md").is_some());

    assert_eq!(front.ask(&session), "acceptEdits");
    let ended = front.question_or_the_end();
    assert_eq!(ended["event"], "turn.done", "the next turn asked: {ended}");
    assert!(scratch.written("notes-2.md").is_some() && scratch.written("notes-3.md").is_some());
}

/// MODE-8, toward planning: the window moves to plan mode over the first write's question, so the
/// turn's second write is refused and the planner is told plan mode applies.
#[test]
fn planning_chosen_while_a_turn_runs_refuses_the_rest_of_that_turn() {
    let scratch = Scratch::new("bridge-plan-mid-turn");
    let (endpoint, rounds) = a_planner_writing_twice_a_turn();
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, false);
    assert_eq!(front.ask(&session), "ask");

    let first = front.question_or_the_end();
    assert_eq!(first["event"], "confirm.request", "{first}");
    front.mode(&session, "plan");
    front.reply("confirm.reply", &session, &first, "approve");
    let ended = front.question_or_the_end();
    assert_eq!(ended["event"], "turn.done", "{ended}");
    assert!(
        scratch.written("notes-0.md").is_some(),
        "the approved write was lost"
    );
    assert_eq!(
        scratch.written("notes-1.md"),
        None,
        "plan mode did not hold"
    );
    let sent: Vec<String> = rounds.try_iter().collect();
    assert!(
        sent.last().is_some_and(|last| last.contains("Plan mode.")),
        "the planner was not told plan mode began"
    );
}

/// A planner that proposes a plan and then writes `notes.md`.
fn a_planner_proposing_then_writing() -> (String, mpsc::Receiver<String>) {
    a_planner(|_, this_turn| match this_turn {
        0 => Some(("propose_plan", json!({"plan": "1. write notes.md"}))),
        1 => Some((
            "write_file",
            json!({"path": "notes.md", "contents": "# Notes\n"}),
        )),
        _ => None,
    })
}

/// Start a turn in plan mode whose planner proposes a plan, answer the plan's question with
/// `chosen`, and return the event names the bridge sent from the answer to the end of the turn.
fn a_plan_answered(scratch: &Scratch, chosen: usize) -> (FrontEnd, String, Vec<String>) {
    a_plan_answered_for(scratch, chosen, "acceptEdits")
}

/// As [`a_plan_answered`], where the answer is meant to move the session to `moved_to`.
fn a_plan_answered_for(
    scratch: &Scratch,
    chosen: usize,
    moved_to: &str,
) -> (FrontEnd, String, Vec<String>) {
    let (endpoint, _rounds) = a_planner_proposing_then_writing();
    let mut front = FrontEnd::start(scratch, &endpoint);
    let (session, _) = front.session(scratch, false);
    front.mode(&session, "plan");
    assert_eq!(front.ask(&session), "plan");

    let question = front.question_or_the_end();
    assert_eq!(question["event"], "ask.request", "{question}");
    front.call(
        "ask.reply",
        json!({"session": session, "request": question["data"]["request"],
            "answers": [{"chosen": [chosen]}]}),
    );
    let mut events = Vec::new();
    loop {
        let message = front.until(|message| message.get("event").is_some());
        let event = message["event"].as_str().unwrap().to_string();
        assert!(
            !(event.ends_with(".request") && event != "trust.request"),
            "the turn asked something after the plan's answer: {message}"
        );
        if event == "session.mode" {
            assert_eq!(
                message["data"],
                json!({"permissionMode": moved_to}),
                "{message}"
            );
        }
        let ended = event == "turn.done" || event == "turn.error";
        events.push(event);
        if ended {
            break;
        }
    }
    (front, session, events)
}

/// MODE-14 with MODE-8: approving a plan with accept edits tells the window the new mode before the
/// turn ends, the planner's write after the approval lands without a question, and the next turn
/// starts accepting edits.
#[test]
fn approving_a_plan_tells_the_window_the_mode_before_the_turn_ends() {
    let scratch = Scratch::new("bridge-plan-approved");
    let (mut front, session, events) = a_plan_answered(&scratch, 0);
    assert_eq!(
        events.last().map(String::as_str),
        Some("turn.done"),
        "{events:?}"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| *event == "session.mode")
            .count(),
        1,
        "the window was not told the mode the approval chose once: {events:?}"
    );
    assert_eq!(
        scratch.written("notes.md").as_deref(),
        Some("# Notes\n"),
        "the write after the approval did not land"
    );
    assert_eq!(front.ask(&session), "acceptEdits");
}

/// MODE-14 with AUTO-1: the window offers auto as the third choice of the plan prompt, and choosing
/// it tells the window the new mode and leaves the session in auto. The fault it rejects is a
/// prompt with no third mode, where the index lands on keeping planning.
#[test]
fn approving_a_plan_with_auto_moves_the_window_to_auto() {
    let scratch = Scratch::new("bridge-plan-auto");
    let (mut front, session, events) = a_plan_answered_for(&scratch, 2, "auto");
    assert_eq!(
        events
            .iter()
            .filter(|event| *event == "session.mode")
            .count(),
        1,
        "the window was not told the mode the approval chose once: {events:?}"
    );
    assert_eq!(front.ask(&session), "auto");
}

/// MODE-14: keeping planning leaves the session in plan mode, so the window is told no new mode
/// and the planner's write is refused.
#[test]
fn keeping_planning_tells_the_window_no_new_mode() {
    let scratch = Scratch::new("bridge-plan-kept");
    let (mut front, session, events) = a_plan_answered(&scratch, 3);
    assert_eq!(
        events.last().map(String::as_str),
        Some("turn.done"),
        "{events:?}"
    );
    assert!(
        !events.iter().any(|event| event == "session.mode"),
        "the window was told a mode though planning was kept: {events:?}"
    );
    assert_eq!(scratch.written("notes.md"), None, "plan mode wrote a file");
    assert_eq!(front.ask(&session), "plan");
}

/// MODE-14 with MODE-11: the mode key moves on from the mode a plan's approval chose. The plan is
/// approved with accept edits, and `next` then answers plan, the rung after accept edits. The fault
/// it rejects is the key moving on from plan, which answers auto.
#[test]
fn the_next_mode_after_an_approved_plan_follows_from_the_mode_it_chose() {
    let scratch = Scratch::new("bridge-plan-approved-next");
    let (mut front, session, _) = a_plan_answered(&scratch, 0);
    assert_eq!(front.mode(&session, "next")["ok"], chosen("plan"));
}

/// RUN-5: a command vouched for in one turn runs unasked in the turns after it, and once the
/// grant is revoked between turns the next run of it is asked about again. The failures this
/// rejects are a vouch that lasts one turn, a vouched command refused without a question, and a
/// revocation the next turn does not see. The command prints `vouched-ran`, which its arguments do
/// not contain, so only a run that happened puts it in the tool result.
#[test]
fn a_command_vouched_for_holds_for_later_turns_until_it_is_revoked() {
    let scratch = Scratch::new("bridge-mode-command-grant");
    let (endpoint, rounds) = a_planner(|_, this_turn| {
        (this_turn == 0).then(|| ("run", json!({"command": "/usr/bin/printf vouched%sran -"})))
    });
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let (session, _) = front.session(&scratch, true);

    front.ask(&session);
    let question = front.question_or_the_end();
    assert_eq!(question["event"], "run.request", "{question}");
    front.call(
        "run.reply",
        json!({"session": session, "request": question["data"]["request"],
            "decision": "approve", "remember": true}),
    );
    assert_eq!(front.question_or_the_end()["event"], "turn.done");

    front.ask(&session);
    let ended = front.question_or_the_end();
    assert_eq!(
        ended["event"], "turn.done",
        "the vouched command was asked about: {ended}"
    );
    let sent: Vec<String> = rounds.try_iter().collect();
    let told = tool_results(sent.last().expect("a round of the second turn"));
    assert!(
        told.matches("vouched-ran").count() == 2,
        "the vouched command did not run in the second turn: {told}"
    );

    let listed = front.call("permissions.list", json!({"session": session}));
    let command = listed["commands"][0].clone();
    assert!(
        command["display"]
            .as_str()
            .is_some_and(|display| display.starts_with("/usr/bin/printf")),
        "{listed}"
    );
    front.call(
        "permissions.revoke",
        json!({"session": session, "kind": "command", "command": {
            "program": command["program"], "startedAs": command["startedAs"],
            "args": command["args"], "directory": command["directory"],
        }}),
    );

    front.ask(&session);
    let question = front.question_or_the_end();
    assert_eq!(
        question["event"], "run.request",
        "the revoked command ran unasked: {question}"
    );
    front.reply("run.reply", &session, &question, "reject");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");
}

/// SESSION-34, CMD-34: a chat a handoff opens holds none of what the source chat was given. The
/// source vouched for a command and had its trust answer withdrawn; the new chat, opened with
/// `handedOffFrom` naming it, lists no vouched command and no trust rule before its own trust
/// question is answered, and the command the source vouched for is put to the person again.
/// The quarantine of the new chat has no surface on the wire, so it is not read here.
///
/// Rejects a `session.new` that begins the new chat on the source chat's programs or trust map,
/// which would run the vouched command unasked in a chat whose person never answered for it.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_chat_opened_from_a_handoff_holds_none_of_the_source_chats_vouched_commands_or_trust() {
    let scratch = Scratch::new("bridge-handoff-holds-no-grants");
    let (endpoint, _rounds) = a_planner(|_, this_turn| {
        (this_turn == 0).then(|| ("run", json!({"command": "/usr/bin/printf vouched%sran -"})))
    });
    let mut front = FrontEnd::start(&scratch, &endpoint);
    let made = front.call(
        "session.new",
        json!({"directory": scratch.project().display().to_string()}),
    );
    let source = made["session"].as_str().expect("a handle").to_string();
    front.call("trust.reply", json!({"session": source, "trusted": true}));

    front.ask(&source);
    let question = front.question_or_the_end();
    assert_eq!(question["event"], "run.request", "{question}");
    front.call(
        "run.reply",
        json!({"session": source, "request": question["data"]["request"],
            "decision": "approve", "remember": true}),
    );
    assert_eq!(front.question_or_the_end()["event"], "turn.done");
    front.call(
        "permissions.revoke",
        json!({"session": source, "kind": "path", "path": ""}),
    );
    let held = front.call("permissions.list", json!({"session": source}));
    assert_eq!(
        held["commands"].as_array().map(Vec::len),
        Some(1),
        "the fixture's vouch was not held: {held}"
    );
    assert_eq!(
        held["paths"],
        json!([{"path": "", "shownPath": "\"\"", "integrity": "untrusted"}]),
        "the fixture's withdrawn trust was not held: {held}"
    );

    let opened = front.call(
        "session.new",
        json!({"directory": scratch.project().display().to_string(), "handedOffFrom": source}),
    );
    let next = opened["session"].as_str().expect("a handle").to_string();
    let before_the_answer = front.call("permissions.list", json!({"session": next}));
    assert_eq!(
        before_the_answer["commands"],
        json!([]),
        "a command vouched for in the source chat crossed: {before_the_answer}"
    );
    // The yes the person gave is remembered for the directory, so the new chat's map is the one
    // that yes writes (trusted), and the row the source chat's withdrawal left (untrusted) is the
    // one that could only have come from the source.
    assert_eq!(
        before_the_answer["paths"].as_array().map(|rows| rows
            .iter()
            .filter(|row| row["integrity"] == "untrusted")
            .count()),
        Some(0),
        "the trust map of the source chat crossed: {before_the_answer}"
    );

    front.ask(&next);
    let asked = front.question_or_the_end();
    assert_eq!(
        asked["event"], "run.request",
        "the command the source chat vouched for ran unasked in the new chat: {asked}"
    );
    front.reply("run.reply", &next, &asked, "reject");
    assert_eq!(front.question_or_the_end()["event"], "turn.done");
}
