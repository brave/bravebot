//! Renaming a chat over the bridge, as the terminal's `/rename` and its Sessions screen do.
//!
//! Driven through the binary against a stub service, because what matters is the record on disk:
//! the title it is saved under, the rewind points a rename gives up (SESSION-19), and the refusals
//! that keep the bridge from writing over a record something else holds.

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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(300);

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
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The prompt the stub service never answers.
const HELD: &str = "wait for the stop";

/// A model service that answers "done". While `hold` is set, a request whose conversation holds
/// [`HELD`] is answered only once the test sends on `release`, and `holding` hears of it first.
struct Stub {
    endpoint: String,
    holding: mpsc::Receiver<()>,
    hold: Arc<AtomicBool>,
    release: mpsc::Sender<()>,
}

impl Stub {
    /// Wait until the service is holding a request.
    fn held(&self) {
        self.holding
            .recv_timeout(PATIENCE)
            .expect("the service never received the held request");
    }

    /// Let the request being held be answered.
    fn release(&self) {
        self.release.send(()).expect("the service is running");
    }
}

fn stub_service() -> Stub {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let endpoint = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let (held, holding) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let released = Arc::new(Mutex::new(released));
    let hold = Arc::new(AtomicBool::new(true));
    let holds = Arc::clone(&hold);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let held = held.clone();
            let released = Arc::clone(&released);
            let holds = Arc::clone(&holds);
            std::thread::spawn(move || answer(stream, &held, &released, &holds));
        }
    });
    Stub {
        endpoint,
        holding,
        hold,
        release,
    }
}

fn answer(
    mut stream: std::net::TcpStream,
    held: &mpsc::Sender<()>,
    released: &Mutex<mpsc::Receiver<()>>,
    holds: &AtomicBool,
) {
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
        if holds.load(Ordering::SeqCst) && String::from_utf8_lossy(&body).contains(HELD) {
            let _ = held.send(());
            if released.lock().unwrap().recv_timeout(PATIENCE).is_err() {
                return;
            }
        }
        let chunk = json!({"id": "c1", "object": "chat.completion.chunk",
            "model": "stub-model",
            "choices": [{"index": 0, "delta": {"role": "assistant", "content": "done"},
                         "finish_reason": "stop"}],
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

/// The binary, in an environment the test wrote rather than the one it inherited.
fn front_end(home: &Path, endpoint: &str) -> Child {
    Command::new(env!("CARGO_BIN_EXE_bravebot-rpc"))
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
        .expect("the built binary runs")
}

/// Every line the front end writes, as it writes them.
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

/// The record of session `id` in the scratch home, as JSON.
fn record(home: &Path, id: &str) -> Value {
    let sessions = home.join(".bravebot/sessions");
    for project in std::fs::read_dir(&sessions)
        .expect("a sessions directory")
        .flatten()
    {
        let path = project.path().join(format!("{id}.json"));
        if let Ok(text) = std::fs::read_to_string(&path) {
            return serde_json::from_str(&text).expect("the record is JSON");
        }
    }
    panic!("no record of {id}");
}

/// A desktop window on one session, in a trusted directory. Closed when dropped.
struct Window {
    child: Child,
    said: mpsc::Receiver<Value>,
    /// What arrived while the test waited for something else.
    passed: Vec<Value>,
    session: String,
    asked: u64,
}

impl Window {
    /// A new session in `project`.
    fn open(home: &Path, project: &Path, endpoint: &str) -> Self {
        let mut child = front_end(home, endpoint);
        let said = lines(child.stdout.take().expect("the front end answers"));
        let mut window = Self {
            child,
            said,
            passed: Vec::new(),
            session: String::new(),
            asked: 0,
        };
        let opened = window.call(
            "session.new",
            json!({"directory": project.display().to_string()}),
        );
        window.session = opened["ok"]["session"]
            .as_str()
            .unwrap_or_else(|| panic!("no session was opened: {opened}"))
            .to_string();
        let session = window.session.clone();
        window.call("trust.reply", json!({"session": session, "trusted": true}));
        window
    }

    /// Send a request and wait for its answer.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "each caller builds its parameters with `json!` for this call alone"
    )]
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.asked += 1;
        let id = self.asked;
        let line = json!({"id": id, "method": method, "params": params}).to_string();
        let stdin = self
            .child
            .stdin
            .as_mut()
            .expect("the front end reads requests");
        writeln!(stdin, "{line}").expect("the request is written");
        stdin.flush().expect("the request is sent");
        self.until(|message| message["id"] == id)
    }

    fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        if let Some(at) = self.passed.iter().position(&wanted) {
            return self.passed.remove(at);
        }
        let deadline = std::time::Instant::now() + PATIENCE;
        while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
            match self.said.recv_timeout(left) {
                Ok(message) if wanted(&message) => return message,
                Ok(message) => self.passed.push(message),
                Err(_) => break,
            }
        }
        panic!(
            "the front end never said what the test was waiting for: {:?}",
            self.passed
        );
    }

    fn start(&mut self, prompt: &str) {
        let session = self.session.clone();
        self.call(
            "turn.send",
            message_ids::with_fresh(json!({"session": session, "prompt": prompt})),
        );
    }

    /// A whole turn that answered. Returns the session's id.
    fn turn(&mut self, prompt: &str) -> String {
        self.start(prompt);
        let ended = self
            .until(|message| message["event"] == "turn.done" || message["event"] == "turn.error");
        assert_eq!(ended["event"], "turn.done", "the turn failed: {ended}");
        ended["data"]["id"]
            .as_str()
            .expect("the turn names its session")
            .to_string()
    }

    fn rename(&mut self, name: &str) -> Value {
        let session = self.session.clone();
        self.call("session.rename", json!({"session": session, "name": name}))
    }

    fn rename_stored(&mut self, project: &Path, id: &str, name: &str) -> Value {
        self.call(
            "session.rename",
            json!({"directory": project.display().to_string(), "id": id, "name": name}),
        )
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn rewind_points(record: &Value) -> usize {
    record["rewind"].as_array().expect("a rewind list").len()
}

/// A chat with no turn running is renamed at once: the record has the trimmed title and no rewind
/// points, and the list shows the new name.
///
/// The faults this rejects: an untrimmed title, a rename that waits for the next save, and rewind
/// points kept under the new name.
#[test]
fn an_open_chat_is_renamed_at_once() {
    let scratch = Scratch::new("bridge-rename-idle");
    let endpoint = stub_service().endpoint;
    let home = scratch.home();
    let project = scratch.project();
    let mut window = Window::open(&home, &project, &endpoint);
    let id = window.turn("a first question");
    window.turn("a second question");
    assert!(
        rewind_points(&record(&home, &id)) > 0,
        "the turns opened no rewind points to give up"
    );

    let renamed = window.rename("  Parser work  ");

    assert_eq!(renamed["ok"]["renamed"], "now", "{renamed}");
    assert_eq!(renamed["ok"]["title"], "Parser work", "{renamed}");
    let saved = record(&home, &id);
    assert_eq!(saved["title"], "Parser work");
    assert_eq!(rewind_points(&saved), 0, "{saved}");
    let listed = window.call(
        "session.list",
        json!({"directory": project.display().to_string()}),
    );
    let row = listed["ok"]["sessions"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|session| session["id"] == id.as_str())
        .unwrap_or_else(|| panic!("the chat is not listed: {listed}"))
        .clone();
    assert_eq!(row["title"], "Parser work", "{row}");

    let undo = window.call(
        "session.rewind",
        json!({"session": window.session.clone(), "steps": 1}),
    );
    assert_eq!(undo["error"]["code"], "bad_request", "{undo}");
}

/// A name that trims to nothing is refused and changes nothing, rewind points included.
#[test]
fn an_empty_name_renames_nothing_and_keeps_the_rewind_points() {
    let scratch = Scratch::new("bridge-rename-empty");
    let endpoint = stub_service().endpoint;
    let home = scratch.home();
    let project = scratch.project();
    let mut window = Window::open(&home, &project, &endpoint);
    let id = window.turn("a question");
    let before = record(&home, &id);
    assert!(rewind_points(&before) > 0, "{before}");

    let refused = window.rename("   ");
    assert_eq!(refused["error"]["code"], "bad_request", "{refused}");
    let stored = window.rename_stored(&project, &id, " \t ");
    assert_eq!(stored["error"]["code"], "bad_request", "{stored}");

    let after = record(&home, &id);
    assert_eq!(after["title"], before["title"]);
    assert_eq!(after["rewind"], before["rewind"]);
    let undo = window.call(
        "session.rewind",
        json!({"session": window.session.clone(), "steps": 1}),
    );
    assert!(
        undo.get("ok").is_some(),
        "the rewind point was lost: {undo}"
    );
}

/// A stored chat this bridge does not have open is renamed by its directory and id.
#[test]
fn a_stored_chat_not_open_here_is_renamed() {
    let scratch = Scratch::new("bridge-rename-stored");
    let endpoint = stub_service().endpoint;
    let home = scratch.home();
    let project = scratch.project();
    let id = Window::open(&home, &project, &endpoint).turn("an earlier question");
    assert!(rewind_points(&record(&home, &id)) > 0);
    let mut window = Window::open(&home, &project, &endpoint);

    let renamed = window.rename_stored(&project, &id, " Old work ");

    assert_eq!(renamed["ok"]["renamed"], "now", "{renamed}");
    assert_eq!(renamed["ok"]["title"], "Old work", "{renamed}");
    let saved = record(&home, &id);
    assert_eq!(saved["title"], "Old work");
    assert_eq!(rewind_points(&saved), 0, "{saved}");
}

/// A chat this bridge has open is refused by directory and id, so the bridge does not write over
/// a record its own handle will save again.
#[test]
fn a_chat_this_window_holds_is_not_renamed_by_id() {
    let scratch = Scratch::new("bridge-rename-held");
    let endpoint = stub_service().endpoint;
    let home = scratch.home();
    let project = scratch.project();
    let mut window = Window::open(&home, &project, &endpoint);
    let id = window.turn("a question");
    let before = record(&home, &id);

    let refused = window.rename_stored(&project, &id, "Another name");

    assert_eq!(refused["error"]["code"], "bad_request", "{refused}");
    assert_eq!(record(&home, &id), before, "a held record was rewritten");
}

/// Wait for the turn running in `window` to end, and say that it answered.
fn turn_done(window: &mut Window) {
    let ended =
        window.until(|message| message["event"] == "turn.done" || message["event"] == "turn.error");
    assert_eq!(ended["event"], "turn.done", "the turn failed: {ended}");
}

/// A rename typed while a turn holds the chat is carried out as it is typed (CMD's mid-turn
/// table): answered `afterTurn`, and written when that turn saves, with no rewind point kept,
/// the running turn's included (SESSION-19).
///
/// The faults this rejects: refusing the rename as a turn in flight, a name kept and never
/// written, and a save that keeps the point the running turn opened.
#[test]
fn a_chat_renamed_mid_turn_is_renamed_when_the_turn_saves() {
    let scratch = Scratch::new("bridge-rename-mid-turn");
    let stub = stub_service();
    let home = scratch.home();
    let project = scratch.project();
    let mut window = Window::open(&home, &project, &stub.endpoint);
    let id = window.turn("a question");
    let before = record(&home, &id);
    assert!(rewind_points(&before) > 0, "{before}");

    window.start(HELD);
    stub.held();
    let renamed = window.rename("  Mid-turn name ");

    assert_eq!(renamed["ok"]["renamed"], "afterTurn", "{renamed}");
    assert_eq!(renamed["ok"]["title"], "Mid-turn name", "{renamed}");
    assert_eq!(
        record(&home, &id),
        before,
        "the record changed before the turn saved"
    );

    stub.release();
    turn_done(&mut window);
    let saved = record(&home, &id);
    assert_eq!(saved["title"], "Mid-turn name");
    assert_eq!(rewind_points(&saved), 0, "{saved}");
    let undo = window.call(
        "session.rewind",
        json!({"session": window.session.clone(), "steps": 1}),
    );
    assert_eq!(undo["error"]["code"], "bad_request", "{undo}");
}

/// Two renames during one turn leave the second.
#[test]
fn the_last_name_typed_mid_turn_wins() {
    let scratch = Scratch::new("bridge-rename-last-wins");
    let stub = stub_service();
    let home = scratch.home();
    let project = scratch.project();
    let mut window = Window::open(&home, &project, &stub.endpoint);
    let id = window.turn("a question");

    window.start(HELD);
    stub.held();
    assert_eq!(window.rename("First name")["ok"]["renamed"], "afterTurn");
    assert_eq!(window.rename("Second name")["ok"]["renamed"], "afterTurn");
    stub.release();
    turn_done(&mut window);

    assert_eq!(record(&home, &id)["title"], "Second name");
}

/// A fresh chat renamed before its first turn has no record to rewrite, and the first record
/// written has the name.
#[test]
fn a_chat_renamed_before_its_first_turn_keeps_the_name() {
    let scratch = Scratch::new("bridge-rename-before-first-turn");
    let endpoint = stub_service().endpoint;
    let home = scratch.home();
    let project = scratch.project();
    let mut window = Window::open(&home, &project, &endpoint);

    let renamed = window.rename(" Planned work ");
    assert_eq!(renamed["ok"]["renamed"], "now", "{renamed}");
    assert_eq!(renamed["ok"]["title"], "Planned work", "{renamed}");

    let id = window.turn("a question that would title the chat otherwise");
    assert_eq!(record(&home, &id)["title"], "Planned work");
}

/// A compaction does not hold the chat while its request runs, so a rename during `/compact` is
/// written at once, and the record the compaction saves keeps it.
///
/// The fault this rejects: the compaction's save writing the old title back.
#[test]
fn a_chat_renamed_during_a_compaction_keeps_the_name() {
    let scratch = Scratch::new("bridge-rename-compacting");
    let stub = stub_service();
    let home = scratch.home();
    let project = scratch.project();
    let mut window = Window::open(&home, &project, &stub.endpoint);
    stub.hold.store(false, Ordering::SeqCst);
    let long = format!("{HELD}: {}", "the parser drops a token. ".repeat(200));
    let id = window.turn(&long);
    window.turn(&long);
    window.turn("how does fetch_page handle errors?");
    window.turn("and the tests?");

    stub.hold.store(true, Ordering::SeqCst);
    let session = window.session.clone();
    let started = window.call("session.compact", json!({"session": session}));
    assert_eq!(started["ok"]["started"], true, "{started}");
    stub.held();
    let renamed = window.rename("Compacted work");
    assert_eq!(renamed["ok"]["renamed"], "now", "{renamed}");
    assert_eq!(record(&home, &id)["title"], "Compacted work");

    stub.release();
    window.until(|message| message["event"] == "compact.done");
    let saved = record(&home, &id);
    assert_eq!(saved["title"], "Compacted work", "{saved}");
    assert_eq!(rewind_points(&saved), 0, "{saved}");
}

/// A name that is not a session's, or a session that is not there, reaches nothing on disk.
#[test]
fn a_name_that_could_leave_the_store_is_a_bad_request() {
    let scratch = Scratch::new("bridge-rename-traversal");
    let endpoint = stub_service().endpoint;
    let home = scratch.home();
    let project = scratch.project();
    let id = Window::open(&home, &project, &endpoint).turn("a question");
    let before = record(&home, &id);
    let mut window = Window::open(&home, &project, &endpoint);

    for name in ["..", "../x", "a/b", ""] {
        let refused = window.rename_stored(&project, name, "A name");
        assert_eq!(
            refused["error"]["code"], "bad_request",
            "{name:?}: {refused}"
        );
    }
    let missing = window.rename_stored(&project, "20260101-000000-abcdef", "A name");
    assert!(missing.get("error").is_some(), "{missing}");
    assert_eq!(record(&home, &id), before);
}
