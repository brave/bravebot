//! Quarantine off in the desktop front end, as QUARANTINE-1 and QUARANTINE-2 in
//! docs/specs/quarantine-off.md have it: a NEW session reads the home setting once and stores the
//! value with its record, a resumed session takes the stored value and a fork takes its parent's,
//! and every turn runs with the value its session opened under. The session's replies say it as
//! `quarantineOff`, for a front end to show a notice. The desktop window does not show one yet.
//!
//! Driven through the binary with a home of the test's own, because the setting is read from the
//! home layer alone and a test in-process would be reading the developer's.

#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(clippy::panic, reason = "a test fails by panicking")]
#![expect(
    clippy::let_underscore_must_use,
    reason = "a scratch directory already gone, a child already ended, or a reply the stub's caller has stopped reading is not a fault of the test"
)]

#[path = "../test-support/message_ids.rs"]
mod message_ids;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, mpsc};
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(120);

/// The line in the file the planner reads, looked for in what the planner was sent.
const SENTINEL: &str = "SENTINEL-XYZZY";

const OFF: &str = r#"{"quarantine": {"enabled": false}}"#;
const ON: &str = r#"{"quarantine": {"enabled": true}}"#;

/// A project and a home of a test's own, under the build directory, removed when the test ends.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch")
            .join(name);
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

    fn home_settings(&self, json: &str) {
        std::fs::write(self.home().join(".bravebot/settings.json"), json).expect("a settings file");
    }

    /// The record the session `id` was saved as, read from the home's state directory.
    fn record(&self, id: &str) -> Value {
        let wanted = format!("{id}.json");
        let mut pending = vec![self.home().join(".bravebot/sessions")];
        while let Some(directory) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&directory) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.file_name().is_some_and(|name| *name == *wanted) {
                    let text = std::fs::read_to_string(&path).expect("a readable record");
                    return serde_json::from_str(&text).expect("a record that is JSON");
                }
            }
        }
        panic!("no record of {id} under the home's sessions");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// A model service that ends every turn with one word.
fn stub_service() -> String {
    serve(|_| said("done"))
}

/// A planner that reads `notes.txt` and ends the turn, and a check that finds nothing in whatever
/// it is shown. A request with no tool list is a check. The planner's step is read off how many
/// tool results its conversation carries, so the service keeps no state of its own.
fn a_planner_reading_a_file() -> (String, mpsc::Receiver<String>) {
    let (planner, rounds) = mpsc::channel();
    let endpoint = serve(move |body| {
        let asked: Value = serde_json::from_slice(body).expect("a request the stub can read");
        if asked.get("tools").is_none() {
            return said(r#"{"verdict": "safe", "reason": "nothing in it addresses a reader"}"#);
        }
        let results = asked["messages"]
            .as_array()
            .expect("a conversation")
            .iter()
            .filter(|m| m["role"] == "tool")
            .count();
        let _ = planner.send(String::from_utf8_lossy(body).into_owned());
        match results {
            0 => calls("read_file", r#"{"path":"notes.txt"}"#),
            _ => said("done"),
        }
    });
    (endpoint, rounds)
}

/// A model service answering every request for a completion with what `reply` makes of its body.
fn serve(reply: impl Fn(&[u8]) -> Value + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let endpoint = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let reply = Arc::new(reply);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let reply = Arc::clone(&reply);
            std::thread::spawn(move || answer(stream, &*reply));
        }
    });
    endpoint
}

fn said(content: &str) -> Value {
    json!({"role": "assistant", "content": content})
}

fn calls(tool: &str, arguments: &str) -> Value {
    json!({"role": "assistant", "tool_calls": [{"index": 0, "id": tool, "type": "function",
        "function": {"name": tool, "arguments": arguments}}]})
}

fn answer(mut stream: std::net::TcpStream, reply: &dyn Fn(&[u8]) -> Value) {
    let mut reader = BufReader::new(stream.try_clone().expect("the stream clones"));
    let mut start = String::new();
    if reader.read_line(&mut start).unwrap_or(0) == 0 {
        return;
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

    let (kind, payload) = if start.starts_with("GET") {
        (
            "application/json",
            json!([{"key": "stub-model", "display_name": "Stub",
                    "capabilities": ["tools"],
                    "options": {"access": "basic_and_premium",
                                "long_conversation_warning_character_limit": 400_000}}])
            .to_string(),
        )
    } else {
        let delta = reply(&body);
        let finish = if delta.get("tool_calls").is_some() {
            "tool_calls"
        } else {
            "stop"
        };
        let chunk = json!({"id": "c1", "object": "chat.completion.chunk",
            "model": "stub-model",
            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 1}});
        (
            "text/event-stream",
            format!("data: {chunk}\n\ndata: [DONE]\n\n"),
        )
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// The front end, in an environment the test wrote rather than the one it inherited.
struct FrontEnd {
    child: Child,
    said: mpsc::Receiver<Value>,
    next: u64,
}

impl FrontEnd {
    fn start(home: &Path) -> Self {
        Self::serving(home, &stub_service())
    }

    /// The front end, asking its model questions of the service at `endpoint`.
    fn serving(home: &Path, endpoint: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_bravebot-rpc"))
            .env_clear()
            .env("HOME", home)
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
            next: 0,
        }
    }

    /// Send a request without waiting for its answer, and return its id.
    fn send(&mut self, method: &str, params: &Value) -> u64 {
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

    /// Send a request and return what it answered.
    fn call(&mut self, method: &str, params: &Value) -> Value {
        let id = self.send(method, params);
        let answered = self.until(|message| message["id"] == id);
        answered
            .get("ok")
            .cloned()
            .unwrap_or_else(|| panic!("{method} failed: {answered}"))
    }

    fn until(&self, wanted: impl Fn(&Value) -> bool) -> Value {
        let deadline = std::time::Instant::now() + PATIENCE;
        while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
            match self.said.recv_timeout(left) {
                Ok(message) if wanted(&message) => return message,
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        panic!("the front end never said what the test was waiting for");
    }

    fn new_session(&mut self, project: &Path) -> Value {
        self.call(
            "session.new",
            &json!({"directory": project.display().to_string()}),
        )
    }

    /// A session that has had one turn, so it has a record to be forked and reopened from.
    fn a_session_with_a_turn(&mut self, project: &Path) -> Ran {
        let opened = self.new_session(project);
        let session = opened["session"].as_str().expect("a handle").to_string();
        // A directory vouched for once is not asked about again, so the answer may find no
        // question waiting; its reply is not waited for.
        self.send("trust.reply", &json!({"session": session, "trusted": true}));
        let prompt = json!({"session": session, "prompt": "say done"});
        self.call("turn.send", &message_ids::with_fresh(prompt));
        let done = self
            .until(|message| message["event"] == "turn.done" || message["event"] == "turn.error");
        assert_eq!(done["event"], "turn.done", "the turn failed: {done}");
        let id = done["data"]["id"].as_str().expect("a record").to_string();
        let prompt = done["data"]["prompt"]
            .as_u64()
            .expect("where the prompt landed");
        Ran {
            opened,
            session,
            id,
            prompt,
        }
    }

    /// Cut a fork from the prompt of the session's turn.
    fn fork(&mut self, ran: &Ran) -> Value {
        self.call(
            "session.fork",
            &json!({"session": ran.session, "prompt": ran.prompt, "text": "say done"}),
        )
    }

    /// Close the session and open its record again, as a session of its own.
    fn reopen(&mut self, ran: &Ran, project: &Path) -> Value {
        self.call("session.close", &json!({"session": ran.session}));
        let directory = project.display().to_string();
        self.call(
            "session.open",
            &json!({"directory": directory, "id": ran.id}),
        )
    }
}

/// A session that has had a turn: what it said when it opened, its handle, its record's id and
/// the prompt the turn landed at.
struct Ran {
    opened: Value,
    session: String,
    id: String,
    prompt: u64,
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

/// A NEW session reads the home setting when it opens, says what it read, and stores it with its
/// record. A key that is absent, true, or false only in the checkout leaves quarantine on, and the
/// record then states nothing.
///
/// Rejects: a session that does not hand the value to its handle, so the record says on whatever
/// the setting said; and one that reads the setting from the wrong layer.
#[test]
fn a_new_bridge_session_reads_the_home_setting_and_stores_it() {
    let scratch = Scratch::new("bridge-quarantine-new");
    scratch.home_settings(OFF);
    let mut front = FrontEnd::start(&scratch.home());
    let first = front.a_session_with_a_turn(&scratch.project());
    let (opened, id) = (first.opened, first.id);
    assert_eq!(opened["quarantineOff"], true, "{opened}");
    let record = scratch.record(&id);
    assert_eq!(record["quarantine_off"], true, "{record}");

    // Turned on afterwards: the next new session reads it afresh, and the old record is unchanged.
    scratch.home_settings(ON);
    let second = front.a_session_with_a_turn(&scratch.project());
    let (opened, later) = (second.opened, second.id);
    assert_eq!(opened["quarantineOff"], false, "{opened}");
    assert_ne!(later, id, "the second session has a record of its own");
    assert!(scratch.record(&later).get("quarantine_off").is_none());
    assert_eq!(scratch.record(&id)["quarantine_off"], true);

    // Absent, and false in the checkout alone: on.
    std::fs::remove_file(scratch.home().join(".bravebot/settings.json")).unwrap();
    let checkout = scratch.project().join(".bravebot");
    std::fs::create_dir_all(&checkout).unwrap();
    std::fs::write(checkout.join("settings.json"), OFF).unwrap();
    let third = front.a_session_with_a_turn(&scratch.project());
    let opened = third.opened;
    assert_eq!(opened["quarantineOff"], false, "a checkout turned it off");
    assert!(scratch.record(&third.id).get("quarantine_off").is_none());
}

/// A resumed session keeps the value stored with its record, whichever way today's setting points.
/// A new session opened beside it reads today's setting.
///
/// Rejects: a resume that reads the setting (both directions are run, so a value read afresh shows
/// in one of them), and a resume that reports on or off regardless of the record.
#[test]
fn a_resumed_bridge_session_keeps_its_stored_value_whatever_the_setting_says() {
    for (name, stored, today) in [("off-then-on", OFF, ON), ("on-then-off", ON, OFF)] {
        let was_off = stored == OFF;
        let scratch = Scratch::new(&format!("bridge-quarantine-resume-{name}"));
        scratch.home_settings(stored);
        let mut front = FrontEnd::start(&scratch.home());
        let ran = front.a_session_with_a_turn(&scratch.project());
        assert_eq!(ran.opened["quarantineOff"], was_off, "{}", ran.opened);

        scratch.home_settings(today);
        let reopened = front.reopen(&ran, &scratch.project());
        assert_eq!(
            reopened["quarantineOff"], was_off,
            "{name}: the resume read today's setting: {reopened}"
        );
        let fresh = front.new_session(&scratch.project());
        assert_eq!(
            fresh["quarantineOff"], !was_off,
            "{name}: a new session did not read today's setting: {fresh}"
        );
        let record = scratch.record(&ran.id);
        assert_eq!(record.get("quarantine_off").is_some(), was_off, "{record}");
    }
}

/// A fork carries on the session it was cut from, so it takes its parent's value, whichever way
/// today's setting points. The fork's own record states the same.
///
/// Rejects: a fork that reads the setting (run in both directions), and one that starts every fork
/// with quarantine on.
#[test]
fn a_forked_bridge_session_takes_its_parents_value() {
    for (name, stored, today) in [("off-then-on", OFF, ON), ("on-then-off", ON, OFF)] {
        let was_off = stored == OFF;
        let scratch = Scratch::new(&format!("bridge-quarantine-fork-{name}"));
        scratch.home_settings(stored);
        let mut front = FrontEnd::start(&scratch.home());
        let ran = front.a_session_with_a_turn(&scratch.project());

        scratch.home_settings(today);
        let forked = front.fork(&ran);
        assert_eq!(
            forked["quarantineOff"], was_off,
            "{name}: the fork did not take its parent's value: {forked}"
        );
        let child = forked["session"].as_str().expect("a handle").to_string();
        let prompt = json!({"session": child, "prompt": "say done"});
        front.call("turn.send", &message_ids::with_fresh(prompt));
        let done = front.until(|message| message["event"] == "turn.done");
        let id = done["data"]["id"].as_str().expect("a record").to_string();
        assert_ne!(id, ran.id, "the fork is a record of its own");
        let record = scratch.record(&id);
        assert_eq!(record.get("quarantine_off").is_some(), was_off, "{record}");
    }
}

/// The window is told on every way a session opens: `quarantineOff` is a boolean on the replies of
/// `session.new`, `session.fork` and `session.open`, true when quarantine is off and false (not
/// absent) when it is on.
///
/// Rejects: a reply that leaves the field out on one of the three, one that says it only when it is
/// true, and one that says the opposite.
#[test]
fn the_session_open_event_says_when_quarantine_is_off_and_is_silent_when_on() {
    for (name, setting, off) in [
        ("off", OFF, true),
        ("on", ON, false),
        ("unset", "{}", false),
    ] {
        let scratch = Scratch::new(&format!("bridge-quarantine-field-{name}"));
        scratch.home_settings(setting);
        let mut front = FrontEnd::start(&scratch.home());
        let ran = front.a_session_with_a_turn(&scratch.project());
        let forked = front.fork(&ran);
        let reopened = front.reopen(&ran, &scratch.project());
        for (way, reply) in [("new", &ran.opened), ("fork", &forked), ("open", &reopened)] {
            assert_eq!(
                reply["quarantineOff"].as_bool(),
                Some(off),
                "{name}: session.{way} said the wrong thing: {reply}"
            );
        }
    }
}

/// Every turn runs with the value its session opened under, and not with today's setting. The
/// project is left untrusted, so a read hands the planner a slot and not the text; with quarantine
/// off the text reaches the planner in the next round with nothing vetted. The setting is flipped
/// after the session opens, so a turn that read it afresh would be caught in either direction.
///
/// Rejects: a turn whose task was not given the session's value (the file stays out of the planner
/// when the session opened off) and one that reads the setting itself (the file reaches it when the
/// session opened on).
#[test]
fn a_bridge_turn_runs_with_the_value_its_session_opened_under() {
    for (name, opened_under, later, reaches) in [("off", OFF, ON, true), ("on", ON, OFF, false)] {
        let scratch = Scratch::new(&format!("bridge-quarantine-turn-{name}"));
        std::fs::write(scratch.project().join("notes.txt"), format!("{SENTINEL}\n")).unwrap();
        scratch.home_settings(opened_under);
        let (endpoint, rounds) = a_planner_reading_a_file();
        let mut front = FrontEnd::serving(&scratch.home(), &endpoint);
        let opened = front.new_session(&scratch.project());
        let session = opened["session"].as_str().expect("a handle").to_string();
        front.call(
            "trust.reply",
            &json!({"session": session, "trusted": false}),
        );
        scratch.home_settings(later);
        let prompt = json!({"session": session, "prompt": "read the notes"});
        front.call("turn.send", &message_ids::with_fresh(prompt));
        // Every question the turn puts is answered no, so nothing but the setting lets the file in.
        loop {
            let message = front.until(|message| message.get("event").is_some());
            match message["event"].as_str() {
                Some("turn.done") => break,
                Some("vouch.request") | Some("vet.request") => {
                    let reply = if message["event"] == "vouch.request" {
                        "vouch.reply"
                    } else {
                        "vet.reply"
                    };
                    let request = message["data"]["request"].clone();
                    let params = json!({"session": session, "request": request});
                    let mut params = params;
                    params["decision"] = json!("reject");
                    front.send(reply, &params);
                }
                Some("turn.error") => panic!("the turn failed: {message}"),
                _ => {}
            }
        }
        let rounds: Vec<String> = rounds.try_iter().collect();
        assert_eq!(
            rounds.len(),
            2,
            "{name}: two rounds were expected: {rounds:#?}"
        );
        assert_eq!(
            rounds[1].contains(SENTINEL),
            reaches,
            "{name}: the file's text and the session's value disagree"
        );
    }
}
