//! A turn in a desktop bot's conversation is addressed to the bot's definition (MEMORY-10), and one
//! in a session whose record names a definition is addressed to that one (ADDRESS-3).
//!
//! Driven through the binary against a stub service that records what it was asked, because what
//! addressing changes is the request a turn makes: the definition's body goes in, and the tools
//! its kind does not hold come out. A turn that was not addressed is identical until the request.

#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

#[path = "../test-support/message_ids.rs"]
mod message_ids;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(120);

/// What the definition's body says, so a request carrying it was made under the definition.
const PURPOSE: &str = "KEEP-THE-HARBOUR-LIGHTS-LIT";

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
        std::fs::create_dir_all(path.join("home/.bravebot/agents")).expect("a home directory");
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

    /// The definition a bot's conversation is addressed to: a reader, so it holds no write.
    fn define(&self, name: &str) {
        self.define_for(name, PURPOSE);
    }

    /// A reader whose body is `purpose`, so a request says which of two definitions it ran under.
    fn define_for(&self, name: &str, purpose: &str) {
        std::fs::write(
            self.home().join(format!(".bravebot/agents/{name}.md")),
            format!(
                "---\nname: {name}\ndescription: Keeps the lights.\nkind: reader\n---\n\n{purpose}\n"
            ),
        )
        .expect("a definition");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// A model service that answers every chat request with "done" and hands the request bodies to the
/// test as they arrive.
fn stub_service() -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let endpoint = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let (asked, received) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let asked = asked.clone();
            std::thread::spawn(move || answer(stream, &asked));
        }
    });
    (endpoint, received)
}

fn answer(mut stream: std::net::TcpStream, asked: &mpsc::Sender<String>) {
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
        let _ = asked.send(String::from_utf8_lossy(&body).into_owned());
        let chunk = json!({"id": "c1", "object": "chat.completion.chunk",
            "model": "stub-model",
            "choices": [{"index": 0,
                         "delta": {"role": "assistant", "content": "done"},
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

fn requests(received: &mpsc::Receiver<String>) -> Vec<String> {
    received.try_iter().collect()
}

fn offers(request: &str, tool: &str) -> bool {
    request.contains(&format!(r#""name":"{tool}""#))
}

/// A running front end with one trusted session open in the scratch project.
struct Window {
    child: Child,
    said: mpsc::Receiver<Value>,
    /// What was said while waiting for something else, kept so an event is not lost to a request
    /// made just before it arrived.
    unread: Vec<Value>,
    session: String,
    next: u64,
}

impl Window {
    fn open(scratch: &Scratch, endpoint: &str) -> Self {
        let mut child = front_end(&scratch.home(), endpoint);
        let said = lines(child.stdout.take().expect("the front end answers"));
        let mut window = Self {
            child,
            said,
            unread: Vec::new(),
            session: String::new(),
            next: 0,
        };
        let opened = window.call(
            "session.new",
            json!({"directory": scratch.project().display().to_string()}),
        );
        window.session = opened["ok"]["session"]
            .as_str()
            .unwrap_or_else(|| panic!("no session was opened: {opened}"))
            .to_string();
        let session = window.session.clone();
        window.call("trust.reply", json!({"session": session, "trusted": true}));
        window
    }

    /// The next thing said that `wanted` accepts, looking at what was set aside first.
    fn wait(&mut self, wanted: impl Fn(&Value) -> bool, patience: Duration) -> Option<Value> {
        if let Some(at) = self.unread.iter().position(&wanted) {
            return Some(self.unread.remove(at));
        }
        let deadline = std::time::Instant::now() + patience;
        while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
            match self.said.recv_timeout(left) {
                Ok(message) if wanted(&message) => return Some(message),
                Ok(message) => self.unread.push(message),
                Err(_) => break,
            }
        }
        None
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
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
        self.wait(|message| message["id"] == id, PATIENCE)
            .unwrap_or_else(|| panic!("no answer to {method}"))
    }

    /// Wait for a turn to end, answering with how it ended.
    fn ended(&mut self) -> Value {
        self.wait(
            |message| message["event"] == "turn.done" || message["event"] == "turn.error",
            PATIENCE,
        )
        .expect("the turn never ended")
    }

    /// Send a prompt and wait for the turn to end, answering with how it ended.
    fn turn(&mut self, params: Value) -> Value {
        let mut params = params;
        params["session"] = json!(self.session);
        let sent = self.call("turn.send", message_ids::with_fresh(params));
        assert!(sent.get("ok").is_some(), "the turn was refused: {sent}");
        self.ended()
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// MEMORY-10: a turn naming a bot's definition runs under it: the definition's body is in the
/// request, and a reader is offered no write. The same prompt with no name runs as the session's
/// own planner, which is what tells an addressed turn from one that merely mentions the word.
#[test]
fn a_turn_naming_a_bots_definition_runs_under_it() {
    let scratch = Scratch::new("bridge-addressing-named");
    scratch.define("harbour");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let plain = window.turn(json!({"prompt": "PLAIN-TURN"}));
    assert_eq!(plain["event"], "turn.done", "{plain}");
    let addressed = window.turn(json!({"prompt": "BOT-TURN", "definition": "harbour"}));
    assert_eq!(addressed["event"], "turn.done", "{addressed}");

    let asked = requests(&received);
    let plain = asked
        .iter()
        .find(|body| body.contains("PLAIN-TURN"))
        .expect("the plain turn reached the service");
    let bot = asked
        .iter()
        .find(|body| body.contains("BOT-TURN"))
        .expect("the bot's turn reached the service");
    assert!(
        !plain.contains(PURPOSE) && offers(plain, "write_file"),
        "the control turn was addressed, so this says nothing: {plain}"
    );
    assert!(
        bot.contains(PURPOSE) && bot.contains("addressed this turn to harbour"),
        "the turn did not run under its definition: {bot}"
    );
    assert!(
        !offers(bot, "write_file") && offers(bot, "read_file"),
        "the turn held more than a reader does: {bot}"
    );
}

/// A turn on the session's model says which service answered it, and one on a definition's own
/// model says nothing, the service of that model being one the window was not asked about.
#[test]
fn a_turn_names_its_service_only_when_it_ran_on_the_sessions_model() {
    let scratch = Scratch::new("bridge-addressing-service");
    std::fs::write(
        scratch.home().join(".bravebot/agents/keeper.md"),
        format!(
            "---\nname: keeper\ndescription: Keeps the lights.\nkind: reader\nmodel: other-model\n---\n\n{PURPOSE}\n"
        ),
    )
    .expect("a definition");
    let (endpoint, _received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let plain = window.turn(json!({"prompt": "PLAIN-TURN"}));
    assert_eq!(plain["event"], "turn.done", "{plain}");
    assert_eq!(plain["data"]["service"], "Brave", "{plain}");
    assert_eq!(plain["data"]["sessionModel"], true, "{plain}");

    let addressed = window.turn(json!({"prompt": "BOT-TURN", "definition": "keeper"}));
    assert_eq!(addressed["event"], "turn.done", "{addressed}");
    assert_eq!(addressed["data"]["sessionModel"], false, "{addressed}");
    assert!(addressed["data"]["service"].is_null(), "{addressed}");
}

/// MEMORY-10: the session remembers the name, so the turn that follows with no name in its request
/// is addressed too. The desktop's own turns go out that way when its row is not consulted again,
/// and a turn sent unaddressed would hold the session's whole reach.
#[test]
fn a_later_turn_in_the_conversation_is_addressed_without_naming_the_definition_again() {
    let scratch = Scratch::new("bridge-addressing-remembered");
    scratch.define("harbour");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    window.turn(json!({"prompt": "FIRST-TURN", "definition": "harbour"}));
    let second = window.turn(json!({"prompt": "SECOND-TURN", "recall": false}));
    assert_eq!(second["event"], "turn.done", "{second}");

    let asked = requests(&received);
    let second = asked
        .iter()
        .find(|body| body.contains("SECOND-TURN"))
        .expect("the second turn reached the service");
    assert!(
        second.contains("addressed this turn to harbour") && !offers(second, "write_file"),
        "a turn that named nothing lost the conversation's definition: {second}"
    );
}

/// Session status names the definition a bot's conversation stands under, and no definition before
/// a turn has said so. A turn addressed to another definition does not change the name.
#[test]
fn status_names_a_bots_definition_and_not_one_summoned_for_a_turn() {
    let scratch = Scratch::new("bridge-addressing-status");
    scratch.define("harbour");
    scratch.define("lantern");
    let (endpoint, _received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);
    let session = window.session.clone();
    let named = |window: &mut Window| {
        let answer = window.call("session.report.status", json!({"session": session}));
        assert!(answer.get("ok").is_some(), "status was refused: {answer}");
        answer["ok"]["definition"].clone()
    };

    window.turn(json!({"prompt": "PLAIN-TURN"}));
    assert_eq!(named(&mut window), Value::Null);
    window.turn(json!({"prompt": "PLAIN-GUEST-TURN", "address": "lantern"}));
    assert_eq!(named(&mut window), Value::Null);
    window.turn(json!({"prompt": "BOT-TURN", "definition": "harbour"}));
    assert_eq!(named(&mut window), "harbour");
    window.turn(json!({"prompt": "GUEST-TURN", "definition": "harbour", "address": "lantern"}));
    assert_eq!(named(&mut window), "harbour");
    window.turn(json!({"prompt": "LATER-TURN"}));
    assert_eq!(named(&mut window), "harbour");
}

/// ADDRESS-13: status says where the settled definition was named, for each source, and gives the
/// model the definition names in place of the session's. A definition that names none leaves the
/// session's model, and so does one addressed for a single turn. No source is said before a turn.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn status_says_where_the_definition_was_named_and_gives_its_model() {
    let scratch = Scratch::new("bridge-addressing-status-source");
    scratch.define("harbour");
    std::fs::write(
        scratch.home().join(".bravebot/agents/lantern.md"),
        format!(
            "---\nname: lantern\ndescription: Keeps the lights.\nkind: reader\nmodel: lantern-model\n---\n\n{PURPOSE}\n"
        ),
    )
    .expect("a definition");
    let (endpoint, _received) = stub_service();
    let said = |window: &mut Window| {
        let session = window.session.clone();
        let answer = window.call("session.report.status", json!({"session": session}));
        assert!(answer.get("ok").is_some(), "status was refused: {answer}");
        let status = &answer["ok"];
        // `get`, so a key the answer leaves out is told from one it gives as null.
        ["definition", "definitionSource", "model"].map(|key| status.get(key).cloned())
    };
    let is = |definition: Value, source: Value, model: &Value| {
        [Some(definition), Some(source), Some(model.clone())]
    };
    let close = |mut window: Window| {
        let session = window.session.clone();
        window.call("session.close", json!({"session": session}));
    };

    // Under no definition, then under a bot's. One addressed for its own turn changes neither.
    let mut window = Window::open(&scratch, &endpoint);
    let plain = json!("stub-model");
    let own = json!("lantern-model");
    assert_eq!(said(&mut window), is(Value::Null, Value::Null, &plain));
    window.turn(json!({"prompt": "GUEST-TURN", "address": "lantern"}));
    assert_eq!(said(&mut window), is(Value::Null, Value::Null, &plain));
    window.turn(json!({"prompt": "BOT-TURN", "definition": "harbour"}));
    assert_eq!(
        said(&mut window),
        is(json!("harbour"), json!("bot"), &plain)
    );
    close(window);

    // Under the setting's, which names a model.
    set_agent_in(&scratch.home(), "lantern");
    let mut window = Window::open(&scratch, &endpoint);
    assert_eq!(said(&mut window), is(Value::Null, Value::Null, &plain));
    let done = window.turn(json!({"prompt": "SETTING-TURN"}));
    let id = done["data"]["id"].as_str().expect("an id").to_string();
    assert_eq!(
        said(&mut window),
        is(json!("lantern"), json!("setting"), &own)
    );
    close(window);

    // Under the one the record names, which is the one the setting chose.
    let mut window = Window::reopen(&scratch, &endpoint, &id);
    window.turn(json!({"prompt": "RECORDED-TURN"}));
    assert_eq!(
        said(&mut window),
        is(json!("lantern"), json!("recorded"), &own)
    );
    close(window);

    // Under a picked one, which names no model.
    let mut window = Window::open(&scratch, &endpoint);
    window.agent(json!({"name": "harbour"}));
    window.turn(json!({"prompt": "PICKED-TURN"}));
    assert_eq!(
        said(&mut window),
        is(json!("harbour"), json!("chosen"), &plain)
    );
}

/// MEMORY-10: a definition that does not resolve runs nothing and says so, naming it. The service
/// is never asked, so the session's own planner did not quietly take the turn.
#[test]
fn a_definition_that_no_longer_resolves_runs_nothing_and_is_named() {
    let scratch = Scratch::new("bridge-addressing-gone");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let ended = window.turn(json!({"prompt": "ORPHAN-TURN", "definition": "removed-bot"}));

    assert_eq!(ended["event"], "turn.error", "{ended}");
    assert!(
        ended.to_string().contains("removed-bot"),
        "the refusal does not name the definition: {ended}"
    );
    assert!(
        requests(&received)
            .iter()
            .all(|body| !body.contains("ORPHAN-TURN")),
        "a turn whose definition did not resolve was sent to the model anyway"
    );
}

/// MEMORY-10: only a name a definition can carry is taken. A path, or anything that is not a
/// string, is refused when the turn is asked for, so nothing is made into a path or run unaddressed.
#[test]
fn a_definition_that_is_no_slug_is_refused_before_a_turn_starts() {
    let scratch = Scratch::new("bridge-addressing-no-slug");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    for named in [json!("../harbour"), json!("Harbour"), json!(""), json!(7)] {
        let session = window.session.clone();
        let refused = window.call(
            "turn.send",
            message_ids::with_fresh(
                json!({"session": session, "prompt": "SLUG-TURN", "definition": named}),
            ),
        );
        assert!(
            refused.get("error").is_some(),
            "{named} was accepted: {refused}"
        );
    }
    assert!(
        requests(&received)
            .iter()
            .all(|body| !body.contains("SLUG-TURN")),
        "a refused name still started a turn"
    );
}

/// What a second definition's body says, so a request can be told apart from one under the first.
const OTHER_PURPOSE: &str = "SWEEP-THE-LANTERN-ROOM";

/// The request whose prompt is `prompt`.
fn asked_with<'a>(asked: &'a [String], prompt: &str) -> &'a str {
    asked
        .iter()
        .find(|body| body.contains(prompt))
        .unwrap_or_else(|| panic!("{prompt} never reached the service"))
}

/// MEMORY-14: a bot summoned in a project's chat answers that turn under its definition, and the
/// turn after it, which names nothing, runs as the session's own planner again. A bridge that kept
/// the summoned name on the session would address the second turn too.
#[test]
fn a_summoned_turn_runs_under_the_summoned_definition_and_the_next_does_not() {
    let scratch = Scratch::new("bridge-addressing-summoned");
    scratch.define("harbour");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let summoned = window.turn(json!({"prompt": "SUMMONED-TURN", "address": "harbour"}));
    assert_eq!(summoned["event"], "turn.done", "{summoned}");
    let after = window.turn(json!({"prompt": "AFTER-TURN"}));
    assert_eq!(after["event"], "turn.done", "{after}");

    let asked = requests(&received);
    let summoned = asked_with(&asked, "SUMMONED-TURN");
    assert!(
        summoned.contains(PURPOSE) && summoned.contains("addressed this turn to harbour"),
        "the summoned turn did not run under its definition: {summoned}"
    );
    assert!(
        !offers(summoned, "write_file"),
        "the summoned turn held more than a reader does: {summoned}"
    );
    let after = asked_with(&asked, "AFTER-TURN");
    assert!(
        !after.contains(PURPOSE) && offers(after, "write_file"),
        "the turn after a summon was still addressed: {after}"
    );
}

/// MEMORY-14: summoning another bot in a bot's conversation addresses that turn to the summoned
/// bot, and leaves the conversation's own definition standing for the turn after. Distinct bodies
/// tell the two definitions apart in each request.
#[test]
fn a_summon_in_a_bots_conversation_leaves_the_bots_own_definition_standing() {
    let scratch = Scratch::new("bridge-addressing-summon-in-bot");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    window.turn(json!({"prompt": "OWN-TURN", "definition": "harbour"}));
    window.turn(json!({"prompt": "GUEST-TURN", "definition": "harbour", "address": "lantern"}));
    let back = window.turn(json!({"prompt": "BACK-TURN"}));
    assert_eq!(back["event"], "turn.done", "{back}");

    let asked = requests(&received);
    let guest = asked_with(&asked, "GUEST-TURN");
    assert!(
        guest.contains(OTHER_PURPOSE)
            && guest.contains("addressed this turn to lantern")
            && !guest.contains(PURPOSE),
        "the summoned bot did not answer the turn: {guest}"
    );
    let back = asked_with(&asked, "BACK-TURN");
    assert!(
        back.contains("addressed this turn to harbour") && !back.contains(OTHER_PURPOSE),
        "the conversation's own definition did not come back after the summon: {back}"
    );
}

/// MEMORY-14: a summon that is the first turn of a bot's conversation still stands the bot's own
/// definition up, so a turn that names nothing, as a watch's does, is the bot's and not the
/// session's whole reach.
#[test]
fn a_summon_as_the_first_turn_of_a_bots_conversation_still_leaves_its_definition_standing() {
    let scratch = Scratch::new("bridge-addressing-summon-first");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    window
        .turn(json!({"prompt": "FIRST-GUEST-TURN", "definition": "harbour", "address": "lantern"}));
    let back = window.turn(json!({"prompt": "FIRST-BACK-TURN"}));
    assert_eq!(back["event"], "turn.done", "{back}");

    let asked = requests(&received);
    let back = asked_with(&asked, "FIRST-BACK-TURN");
    assert!(
        back.contains("addressed this turn to harbour") && !offers(back, "write_file"),
        "the turn after a first-turn summon was not the bot's own: {back}"
    );
}

/// MEMORY-14: a summoned name is held to the terms the conversation's own name is. A path, or
/// anything that is not a slug, is refused before a turn starts rather than sent unaddressed.
#[test]
fn an_address_that_is_no_slug_is_refused_before_a_turn_starts() {
    let scratch = Scratch::new("bridge-addressing-summon-no-slug");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    for named in [json!("../harbour"), json!("Harbour"), json!(""), json!(7)] {
        let session = window.session.clone();
        let refused = window.call(
            "turn.send",
            message_ids::with_fresh(
                json!({"session": session, "prompt": "ADDRESS-SLUG-TURN", "address": named}),
            ),
        );
        assert!(
            refused.get("error").is_some(),
            "{named} was accepted: {refused}"
        );
    }
    assert!(
        requests(&received)
            .iter()
            .all(|body| !body.contains("ADDRESS-SLUG-TURN")),
        "a refused name still started a turn"
    );
}

/// ADDRESS-12 and MEMORY-14: `turn.done` names the definition the driver matched for the turn and
/// says whether it was the conversation's own or one named for that turn alone, and the same two
/// facts come back on the prompt rows of a reopened session. A turn nobody addressed carries
/// neither, so the label of one reply is not drawn on its neighbours.
#[test]
fn a_turn_and_a_reopened_session_say_which_definition_was_addressed_and_whether_it_stands() {
    let scratch = Scratch::new("bridge-addressing-says-which");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    let (endpoint, _received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let plain = window.turn(json!({"prompt": "PLAIN-TURN"}));
    let summoned_alone = window.turn(json!({"prompt": "SUMMONED-ALONE", "address": "lantern"}));
    let own = window.turn(json!({"prompt": "OWN-TURN", "definition": "harbour"}));
    let guest =
        window.turn(json!({"prompt": "GUEST-TURN", "definition": "harbour", "address": "lantern"}));
    for done in [&plain, &summoned_alone, &own, &guest] {
        assert_eq!(done["event"], "turn.done", "{done}");
    }

    assert_eq!(plain["data"]["address"], Value::Null, "{plain}");
    assert_eq!(
        summoned_alone["data"]["address"],
        json!({"definition": "lantern", "standing": false}),
        "a bot summoned in a project's chat was recorded as the conversation's own: {summoned_alone}"
    );
    assert_eq!(
        own["data"]["address"],
        json!({"definition": "harbour", "standing": true}),
        "{own}"
    );
    assert_eq!(
        guest["data"]["address"],
        json!({"definition": "lantern", "standing": false}),
        "a definition named for the turn was recorded as the conversation's own: {guest}"
    );

    let id = guest["data"]["id"].as_str().unwrap().to_string();
    let session = window.session.clone();
    window.call("session.close", json!({"session": session}));
    let reopened = window.call(
        "session.open",
        json!({"directory": scratch.project().display().to_string(), "id": id}),
    );
    let said = reopened["ok"]["said"].as_array().unwrap_or_else(|| {
        panic!("a reopened session returned no transcript: {reopened}");
    });
    let prompts: Vec<(&str, Value, bool)> = said
        .iter()
        .filter(|row| row["kind"] == "user")
        .map(|row| {
            let mut address = row["address"].clone();
            let said_at = address
                .as_object_mut()
                .and_then(|fields| fields.remove("at"))
                .is_some_and(|at| at.as_u64().is_some_and(|at| at > 0));
            (row["text"].as_str().unwrap(), address, said_at)
        })
        .collect();
    assert_eq!(
        prompts,
        vec![
            ("PLAIN-TURN", Value::Null, false),
            (
                "SUMMONED-ALONE",
                json!({"definition": "lantern", "standing": false}),
                true
            ),
            (
                "OWN-TURN",
                json!({"definition": "harbour", "standing": true}),
                true
            ),
            (
                "GUEST-TURN",
                json!({"definition": "lantern", "standing": false}),
                true
            ),
        ],
        "a reopened prompt row names its definition and, for an addressed turn, when it was said: {said:?}"
    );
}

/// SESSION-39: `session.addressed` lists the turns addressed to a definition for that turn alone,
/// with the rows of each exchange as `session.open` sends them. A plain turn, and every turn of a
/// conversation that belongs to the definition, are not listed, and a name that is no slug is
/// refused.
#[test]
fn the_turns_addressed_to_a_definition_for_one_turn_are_listed_with_their_reply() {
    let scratch = Scratch::new("bridge-addressing-listed");
    scratch.define("harbour");
    let (endpoint, _received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);
    window.turn(json!({"prompt": "PLAIN-TURN"}));
    let done = window.turn(json!({"prompt": "SUMMONED-TURN", "address": "harbour"}));
    let id = done["data"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no record id: {done}"))
        .to_string();
    window.turn(json!({"prompt": "AFTER-TURN"}));
    drop(window);
    let mut owned = Window::open(&scratch, &endpoint);
    owned.turn(json!({"prompt": "OWN-TURN", "definition": "harbour"}));
    owned.turn(json!({"prompt": "OWN-AGAIN", "definition": "harbour", "address": "harbour"}));

    let directory = scratch.project().display().to_string();
    for params in [
        json!({"definition": "harbour", "directory": directory}),
        json!({"definition": "harbour"}),
    ] {
        let listed = owned.call("session.addressed", params);
        let exchanges = listed["ok"]["exchanges"]
            .as_array()
            .unwrap_or_else(|| panic!("nothing listed: {listed}"));
        assert_eq!(exchanges.len(), 1, "{listed}");
        let exchange = &exchanges[0];
        assert_eq!(exchange["id"], json!(id), "{listed}");
        assert_eq!(exchange["prompt"], json!(1), "{listed}");
        assert!(exchange["at"].as_u64().is_some(), "{listed}");
        let said: Vec<(Value, Value)> = exchange["said"]
            .as_array()
            .unwrap_or_else(|| panic!("no rows: {listed}"))
            .iter()
            .map(|row| (row["kind"].clone(), row["text"].clone()))
            .collect();
        assert_eq!(
            said,
            vec![
                (json!("user"), json!("SUMMONED-TURN")),
                (json!("assistant"), json!("done")),
            ],
            "{listed}"
        );
    }

    let refused = owned.call("session.addressed", json!({"definition": "../harbour"}));
    assert!(refused.get("error").is_some(), "{refused}");
}

/// MEMORY-10: the turn a watch fires in a bot's conversation is addressed, though no request
/// carries the name. A person armed the watch and the run did not choose the turn, so it is the
/// bot's turn, and unaddressed it would hold the session's whole reach.
#[test]
fn the_turn_a_watch_fires_in_a_bots_conversation_is_addressed() {
    let scratch = Scratch::new("bridge-addressing-watch");
    scratch.define("harbour");
    std::fs::write(scratch.project().join("watched.txt"), "before").expect("a file to watch");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    window.turn(json!({"prompt": "OPENING-TURN", "definition": "harbour"}));
    let session = window.session.clone();
    let armed = window.call(
        "watches.add",
        json!({"session": session, "path": "watched.txt"}),
    );
    assert!(
        armed.get("ok").is_some(),
        "the watch was not armed: {armed}"
    );
    std::fs::write(scratch.project().join("watched.txt"), "after, and longer").expect("a change");

    // The clock that looks at watches is the front end's, so ask it to, until the change is seen.
    // A watch looks at a file at most every few seconds, so a poll right away sees nothing.
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let fired = loop {
        let session = window.session.clone();
        window.call("watches.poll", json!({"session": session}));
        if let Some(message) = window.wait(
            |message| message["event"] == "watch.fired",
            Duration::from_secs(1),
        ) {
            break message;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the watch never fired"
        );
    };
    assert_eq!(fired["event"], "watch.fired");
    window.ended();

    let asked = requests(&received);
    let fire = asked
        .iter()
        .find(|body| body.contains("watched.txt"))
        .expect("the fire reached the service");
    assert!(
        fire.contains("addressed this turn to harbour") && !offers(fire, "write_file"),
        "the fired turn held the session's whole reach: {fire}"
    );
}

/// ADDRESS-2: the `@` list offers the definitions a person has, with what each is for, ahead of the
/// files; a word that holds no name offers none; and a client that does not ask is offered none.
#[test]
fn the_at_list_offers_the_definitions_ahead_of_the_files() {
    let scratch = Scratch::new("bridge-addressing-offer");
    scratch.define("lantern");
    scratch.define("harbour");
    std::fs::write(scratch.project().join("lantern-notes.md"), "notes").expect("a file");
    let (endpoint, _received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);
    let session = window.session.clone();

    let offered = window.call(
        "mentions.offer",
        json!({"session": session, "line": "ask @lan", "definitions": true}),
    );
    let rows = offered["ok"]["entries"].as_array().expect("rows");
    let seen: Vec<(&str, &str)> = rows
        .iter()
        .map(|row| (row["kind"].as_str().unwrap(), row["path"].as_str().unwrap()))
        .collect();
    assert_eq!(
        seen,
        [("definition", "lantern"), ("file", "lantern-notes.md")],
        "{offered}"
    );
    assert_eq!(rows[0]["description"], "Keeps the lights.");
    assert_eq!(offered["ok"]["completes"], true);

    let none = window.call(
        "mentions.offer",
        json!({"session": session, "line": "ask @zzz", "definitions": true}),
    );
    assert!(
        none["ok"]["entries"].as_array().unwrap().is_empty(),
        "{none}"
    );
}

/// ADDRESS-2: the bridge offers only the definitions a per-turn `address` can name. One whose name
/// is not a slug resolves for `/agent` but would be refused at send, so it is not listed.
#[test]
fn the_at_list_leaves_out_a_definition_whose_name_is_no_slug() {
    let scratch = Scratch::new("bridge-addressing-offer-slug");
    scratch.define("lantern");
    scratch.define("Lantern-Big");
    let (endpoint, _received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);
    let session = window.session.clone();

    let offered = window.call(
        "mentions.offer",
        json!({"session": session, "line": "ask @lan", "definitions": true}),
    );
    let names: Vec<&str> = offered["ok"]["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["kind"] == "definition")
        .map(|row| row["path"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["lantern"], "{offered}");
}

/// ADDRESS-14: the bridge offers only the definitions a person may address. One kept for a planner
/// (`mode: subagent`) resolves but has no row, and one kept for a person (`mode: primary`) does.
///
/// Rejects: an `@` list built from every definition that resolves.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[test]
fn the_at_list_leaves_out_a_definition_kept_for_a_planner() {
    let scratch = Scratch::new("bridge-addressing-offer-mode");
    scratch.define("lantern");
    scratch.define("lantern-planner");
    scratch.define("lantern-person");
    for (name, mode) in [
        ("lantern-planner", "subagent"),
        ("lantern-person", "primary"),
    ] {
        std::fs::write(
            scratch.home().join(format!(".bravebot/agents/{name}.md")),
            format!(
                "---\nname: {name}\ndescription: Keeps the lights.\nkind: reader\nmode: {mode}\n---\n\n{PURPOSE}\n"
            ),
        )
        .expect("a definition");
    }
    let (endpoint, _received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);
    let session = window.session.clone();

    let offered = window.call(
        "mentions.offer",
        json!({"session": session, "line": "ask @lan", "definitions": true}),
    );
    let mut names: Vec<&str> = offered["ok"]["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["kind"] == "definition")
        .map(|row| row["path"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["lantern", "lantern-person"], "{offered}");
}

/// ADDRESS-3: a per-turn `address` may name any definition that resolves, not only a bot's. The
/// bridge knows nothing of bots, so a plain definition is addressed for that turn as a bot's is:
/// its body is in the request, `turn.done` records it as not standing, and the next turn, which
/// names nothing, runs as the session's own planner.
#[test]
fn an_address_to_a_definition_that_is_no_bot_runs_under_it_for_one_turn() {
    let scratch = Scratch::new("bridge-addressing-any-definition");
    scratch.define_for("lantern", OTHER_PURPOSE);
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let addressed = window.turn(json!({"prompt": "ADDRESSED-TURN", "address": "lantern"}));
    assert_eq!(addressed["event"], "turn.done", "{addressed}");
    assert_eq!(
        addressed["data"]["address"],
        json!({"definition": "lantern", "standing": false}),
        "{addressed}"
    );
    let after = window.turn(json!({"prompt": "UNADDRESSED-TURN"}));
    assert_eq!(after["event"], "turn.done", "{after}");
    assert_eq!(after["data"]["address"], Value::Null, "{after}");

    let asked = requests(&received);
    let addressed = asked_with(&asked, "ADDRESSED-TURN");
    assert!(
        addressed.contains(OTHER_PURPOSE) && addressed.contains("addressed this turn to lantern"),
        "the addressed turn did not run under its definition: {addressed}"
    );
    assert!(
        !offers(addressed, "write_file"),
        "the addressed turn held more than a reader does: {addressed}"
    );
    let after = asked_with(&asked, "UNADDRESSED-TURN");
    assert!(
        !after.contains(OTHER_PURPOSE)
            && !after.contains("addressed this turn to")
            && offers(after, "write_file"),
        "the turn after an addressed one was still addressed: {after}"
    );
}

/// The file holding the record `id`.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn record_file(scratch: &Scratch, id: &str) -> PathBuf {
    std::fs::read_dir(scratch.home().join(".bravebot/sessions"))
        .expect("the store")
        .flatten()
        .map(|project| project.path().join(format!("{id}.json")))
        .find(|file| file.is_file())
        .expect("the record")
}

/// The definition the record `id` names.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn recorded_agent(scratch: &Scratch, id: &str) -> Value {
    let text = std::fs::read_to_string(record_file(scratch, id)).expect("a record");
    serde_json::from_str::<Value>(&text).expect("a JSON record")["agent"].clone()
}

/// The id of a session of one turn whose record names `agent`, as `--agent` in the terminal leaves
/// one. The window that wrote it has closed.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn started_under(scratch: &Scratch, endpoint: &str, agent: &str) -> String {
    let mut window = Window::open(scratch, endpoint);
    let done = window.turn(json!({"prompt": "TERMINAL-TURN"}));
    let id = done["data"]["id"].as_str().expect("an id").to_string();
    let session = window.session.clone();
    window.call("session.close", json!({"session": session}));
    drop(window);
    let file = record_file(scratch, &id);
    let text = std::fs::read_to_string(&file).expect("a record");
    let mut record: Value = serde_json::from_str(&text).expect("a JSON record");
    record["agent"] = json!(agent);
    std::fs::write(&file, record.to_string()).expect("the record is rewritten");
    id
}

impl Window {
    /// A front end with the stored session `id` open.
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn reopen(scratch: &Scratch, endpoint: &str, id: &str) -> Self {
        let mut window = Window::open(scratch, endpoint);
        let opened = window.call(
            "session.open",
            json!({"directory": scratch.project().display().to_string(), "id": id}),
        );
        window.session = opened["ok"]["session"]
            .as_str()
            .unwrap_or_else(|| panic!("the session was not opened: {opened}"))
            .to_string();
        window
    }

    /// What the window has been told of the session's definition and has not read yet.
    fn told_of_agent(&mut self) -> Vec<Value> {
        let mut told = Vec::new();
        while let Some(event) = self.wait(
            |message| message["event"] == "session.agent",
            Duration::from_millis(1),
        ) {
            told.push(event["data"].clone());
        }
        told
    }
}

/// ADDRESS-3: every turn of a session whose record names a definition runs under it here, a loop's
/// tick included, which no request names one for. The person is told once, status names it, and the
/// record still does. A definition named for one turn does not replace it.
#[test]
fn a_session_started_under_a_definition_runs_its_turns_here_under_it() {
    let scratch = Scratch::new("bridge-addressing-recorded");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    let (endpoint, received) = stub_service();
    let id = started_under(&scratch, &endpoint, "harbour");
    requests(&received);

    let mut window = Window::reopen(&scratch, &endpoint, &id);
    // The guest turn is first, so the session is settled by a turn that does not run under it.
    let guest = window.turn(json!({"prompt": "GUEST-TURN", "address": "lantern"}));
    assert_eq!(
        guest["data"]["address"],
        json!({"definition": "lantern", "standing": false}),
        "{guest}"
    );
    let told = window.told_of_agent();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["definition"], "harbour");
    assert_eq!(told[0]["source"], "recorded");
    assert_eq!(
        told[0]["notice"],
        "Every turn runs under harbour. Type @ and a name to use another agent for one turn."
    );

    let own = window.turn(json!({"prompt": "DESKTOP-TURN"}));
    assert_eq!(
        own["data"]["address"],
        json!({"definition": "harbour", "standing": true}),
        "{own}"
    );
    let session = window.session.clone();
    let looped = window.call(
        "loop.command",
        json!({"session": session, "argument": "5m TICKED-TURN"}),
    );
    assert_eq!(looped["ok"]["refused"], false, "{looped}");
    let tick = window.ended();
    assert_eq!(tick["event"], "turn.done", "{tick}");
    assert!(
        window.told_of_agent().is_empty(),
        "the definition was said more than once"
    );

    let asked = requests(&received);
    for prompt in ["DESKTOP-TURN", "TICKED-TURN"] {
        let body = asked_with(&asked, prompt);
        assert!(
            body.contains("addressed this turn to harbour")
                && !offers(body, "write_file")
                && offers(body, "read_file"),
            "{prompt} did not run under the recorded definition: {body}"
        );
    }
    assert!(asked_with(&asked, "GUEST-TURN").contains("addressed this turn to lantern"));
    let status = window.call("session.report.status", json!({"session": session}));
    assert_eq!(status["ok"]["definition"], "harbour", "{status}");
    assert_eq!(recorded_agent(&scratch, &id), "harbour");
}

/// ADDRESS-3: a fork works under the name its parent's record carries and records it, whether or
/// not the parent has taken a turn here to settle it.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_fork_of_a_session_started_under_a_definition_keeps_the_name() {
    let scratch = Scratch::new("bridge-addressing-fork");
    scratch.define("harbour");
    let (endpoint, received) = stub_service();
    let id = started_under(&scratch, &endpoint, "harbour");
    let mut window = Window::reopen(&scratch, &endpoint, &id);
    let parent = window.session.clone();

    for prompt in ["UNSETTLED-FORK", "SETTLED-FORK"] {
        window.session = parent.clone();
        if prompt == "SETTLED-FORK" {
            window.turn(json!({"prompt": "PARENT-TURN"}));
        }
        let forked = window.call(
            "session.fork",
            json!({"session": parent, "prompt": 0, "text": "TERMINAL-TURN"}),
        );
        window.session = forked["ok"]["session"]
            .as_str()
            .unwrap_or_else(|| panic!("no fork: {forked}"))
            .to_string();
        let child = forked["ok"]["id"].as_str().expect("an id").to_string();
        requests(&received);
        let done = window.turn(json!({"prompt": prompt}));
        assert_eq!(done["event"], "turn.done", "{done}");
        let asked = requests(&received);
        let body = asked_with(&asked, prompt);
        assert!(
            body.contains("addressed this turn to harbour") && !offers(body, "write_file"),
            "the fork did not run under its parent's definition: {body}"
        );
        assert_ne!(child, id);
        assert_eq!(recorded_agent(&scratch, &child), "harbour", "{prompt}");
    }
}

/// ADDRESS-3: a recorded name that matches nothing is said once, with the definition named. The
/// turn runs as the session's own and the record stops naming it.
#[test]
fn a_recorded_definition_that_is_gone_is_reported_and_no_longer_recorded() {
    let scratch = Scratch::new("bridge-addressing-recorded-gone");
    let (endpoint, received) = stub_service();
    let id = started_under(&scratch, &endpoint, "deleted-since");
    requests(&received);

    let mut window = Window::reopen(&scratch, &endpoint, &id);
    let done = window.turn(json!({"prompt": "DESKTOP-TURN"}));
    assert_eq!(done["event"], "turn.done", "{done}");
    assert_eq!(done["data"]["address"], Value::Null, "{done}");
    let told = window.told_of_agent();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["definition"], Value::Null);
    assert_eq!(told[0]["source"], Value::Null);
    assert_eq!(
        told[0]["notice"],
        "The agent deleted-since no longer exists, so this chat runs without an agent."
    );

    window.turn(json!({"prompt": "LATER-TURN"}));
    assert!(window.told_of_agent().is_empty(), "the loss was said twice");
    let asked = requests(&received);
    assert!(
        offers(asked_with(&asked, "DESKTOP-TURN"), "write_file"),
        "the turn did not go on as the session's own"
    );
    assert_eq!(recorded_agent(&scratch, &id), Value::Null);
}

/// The sentence for a definition whose model is for a service no provider block configures.
const UNUSABLE: &str = "harbour uses ollama/some-model, and no provider named ollama is set up. \
                        Pick another agent or add the provider in Settings.";

/// ADDRESS-11: a recorded definition whose model cannot be used refuses the turn and sends nothing,
/// since going on would substitute the session's model. The record keeps the name, and the next
/// turn runs under the definition once its file is fixed.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_recorded_definition_whose_model_cannot_be_used_refuses_the_turn_until_it_is_fixed() {
    let scratch = Scratch::new("bridge-addressing-recorded-refused");
    std::fs::write(
        scratch.home().join(".bravebot/agents/harbour.md"),
        format!(
            "---\nname: harbour\ndescription: Keeps the lights.\nkind: reader\nmodel: ollama/some-model\n---\n\n{PURPOSE}\n"
        ),
    )
    .expect("a definition");
    let (endpoint, received) = stub_service();
    let id = started_under(&scratch, &endpoint, "harbour");
    requests(&received);

    let mut window = Window::reopen(&scratch, &endpoint, &id);
    let session = window.session.clone();
    let refused = window.call(
        "turn.send",
        message_ids::with_fresh(json!({"session": session, "prompt": "REFUSED-TURN"})),
    );
    assert_eq!(
        refused["error"]["code"], "agent_model_unusable",
        "{refused}"
    );
    assert_eq!(refused["error"]["message"], UNUSABLE, "{refused}");
    assert!(
        requests(&received).is_empty(),
        "a refused turn asked the model"
    );
    assert_eq!(recorded_agent(&scratch, &id), "harbour");

    scratch.define("harbour");
    let done = window.turn(json!({"prompt": "FIXED-TURN"}));
    assert_eq!(done["event"], "turn.done", "{done}");
    let asked = requests(&received);
    assert!(asked_with(&asked, "FIXED-TURN").contains("addressed this turn to harbour"));
}

/// ADDRESS-3: a bot's turn runs under the bot's definition and not the one the record names, and
/// the record then names neither, since a bot's name is its row's.
#[test]
fn a_bots_definition_wins_over_the_recorded_one_and_is_not_recorded() {
    let scratch = Scratch::new("bridge-addressing-recorded-bot");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    let (endpoint, received) = stub_service();
    let id = started_under(&scratch, &endpoint, "harbour");
    let mut window = Window::reopen(&scratch, &endpoint, &id);

    let done = window.turn(json!({"prompt": "BOT-TURN", "definition": "lantern"}));
    assert_eq!(done["event"], "turn.done", "{done}");
    let asked = requests(&received);
    assert!(asked_with(&asked, "BOT-TURN").contains("addressed this turn to lantern"));
    assert!(window.told_of_agent().is_empty());
    assert_eq!(recorded_agent(&scratch, &id), Value::Null);
}

/// Make `agent` the definition the settings file in `folder` names.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn set_agent_in(folder: &Path, agent: &str) {
    std::fs::create_dir_all(folder.join(".bravebot")).expect("a settings directory");
    std::fs::write(
        folder.join(".bravebot/settings.json"),
        json!({"agent": agent}).to_string(),
    )
    .expect("a settings file");
}

/// Make one bot whose home folder is `home` and whose row lists the chats `conversations`.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn make_bot(scratch: &Scratch, home: &Path, conversations: &[&str]) {
    let listed: Vec<Value> = conversations
        .iter()
        .map(|id| json!({"id": id, "directory": scratch.project()}))
        .collect();
    std::fs::write(
        scratch.home().join(".bravebot/bots.json"),
        json!({"bots": [{
            "slug": "lantern",
            "name": "Lantern",
            "purpose": "Lights the way.",
            "avatar": "",
            "home": home,
            "definition": "lantern",
            "conversations": listed,
            "created": 1,
            "updated": 1,
        }]})
        .to_string(),
    )
    .expect("a bots file");
}

/// Start a `/loop` in the window's chat and wait for its first tick to end.
fn first_tick(window: &mut Window, prompt: &str) {
    let session = window.session.clone();
    let looped = window.call(
        "loop.command",
        json!({"session": session, "argument": format!("5m {prompt}")}),
    );
    assert_eq!(looped["ok"]["refused"], false, "{looped}");
    let tick = window.ended();
    assert_eq!(tick["event"], "turn.done", "{tick}");
}

/// ADDRESS-13: every turn of a fresh chat runs under the definition the person's `agent` setting
/// names. The person is told once that the setting chose it, and the record names it, so a resume
/// follows the session and not a setting edited since.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_fresh_chat_works_under_the_agent_setting() {
    let scratch = Scratch::new("bridge-addressing-setting");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    set_agent_in(&scratch.home(), "harbour");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let done = window.turn(json!({"prompt": "FIRST-TURN"}));
    assert_eq!(
        done["data"]["address"],
        json!({"definition": "harbour", "standing": true}),
        "{done}"
    );
    let id = done["data"]["id"].as_str().expect("an id").to_string();
    let told = window.told_of_agent();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["definition"], "harbour");
    assert_eq!(told[0]["source"], "setting");
    // The window has no `--agent` and no `/agent`, so its sentence names its own controls.
    assert_eq!(
        told[0]["notice"],
        "Every turn runs under harbour, chosen by the agent setting. Type @ and a name to use another \
         agent for one turn, or pick one in the message box before a new chat's first turn."
    );
    assert_eq!(recorded_agent(&scratch, &id), "harbour");

    window.turn(json!({"prompt": "SECOND-TURN"}));
    assert!(window.told_of_agent().is_empty(), "it was said twice");
    let asked = requests(&received);
    for prompt in ["FIRST-TURN", "SECOND-TURN"] {
        let body = asked_with(&asked, prompt);
        assert!(
            body.contains("addressed this turn to harbour") && !offers(body, "write_file"),
            "{prompt} did not run under the setting's definition: {body}"
        );
    }

    let session = window.session.clone();
    window.call("session.close", json!({"session": session}));
    drop(window);
    set_agent_in(&scratch.home(), "lantern");
    let mut window = Window::reopen(&scratch, &endpoint, &id);
    window.turn(json!({"prompt": "RESUMED-TURN"}));
    let asked = requests(&received);
    assert!(asked_with(&asked, "RESUMED-TURN").contains("addressed this turn to harbour"));
}

/// ADDRESS-13: a loop's tick runs under the setting's definition when it is the chat's first turn,
/// though the request the bridge makes for it names none.
#[test]
fn a_loops_tick_settles_a_fresh_chat_on_the_agent_setting() {
    let scratch = Scratch::new("bridge-addressing-setting-tick");
    scratch.define("harbour");
    set_agent_in(&scratch.home(), "harbour");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    first_tick(&mut window, "TICKED-TURN");
    let asked = requests(&received);
    let body = asked_with(&asked, "TICKED-TURN");
    assert!(
        body.contains("addressed this turn to harbour") && !offers(body, "write_file"),
        "the tick did not run under the setting's definition: {body}"
    );
    assert_eq!(window.told_of_agent().len(), 1);
}

/// ADDRESS-13: a checkout's settings file names no definition, even in a trusted project, so the
/// chat runs as the session's own.
#[test]
fn a_project_files_agent_does_not_address_a_chat() {
    let scratch = Scratch::new("bridge-addressing-setting-project");
    scratch.define("harbour");
    set_agent_in(&scratch.project(), "harbour");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let done = window.turn(json!({"prompt": "PROJECT-TURN"}));
    assert_eq!(done["event"], "turn.done", "{done}");
    assert_eq!(done["data"]["address"], Value::Null, "{done}");
    assert!(window.told_of_agent().is_empty());
    let asked = requests(&received);
    assert!(offers(asked_with(&asked, "PROJECT-TURN"), "write_file"));
}

/// ADDRESS-13: the record's definition outranks the setting's, and a recorded name that is gone is
/// not replaced by the setting's.
#[test]
fn a_recorded_definition_outranks_the_agent_setting() {
    let scratch = Scratch::new("bridge-addressing-setting-record");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    let (endpoint, received) = stub_service();
    let kept = started_under(&scratch, &endpoint, "harbour");
    let gone = started_under(&scratch, &endpoint, "deleted-since");
    set_agent_in(&scratch.home(), "lantern");
    requests(&received);

    let mut window = Window::reopen(&scratch, &endpoint, &kept);
    window.turn(json!({"prompt": "KEPT-TURN"}));
    let told = window.told_of_agent();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["source"], "recorded");
    drop(window);
    let mut window = Window::reopen(&scratch, &endpoint, &gone);
    let done = window.turn(json!({"prompt": "GONE-TURN"}));
    assert_eq!(done["data"]["address"], Value::Null, "{done}");

    let asked = requests(&received);
    assert!(asked_with(&asked, "KEPT-TURN").contains("addressed this turn to harbour"));
    assert!(offers(asked_with(&asked, "GONE-TURN"), "write_file"));
    assert_eq!(recorded_agent(&scratch, &kept), "harbour");
}

/// ADDRESS-13: a setting that names no definition is said once, with the name. The turn runs as the
/// session's own and nothing is recorded.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_agent_setting_naming_nothing_is_said_and_the_chat_goes_on() {
    let scratch = Scratch::new("bridge-addressing-setting-gone");
    scratch.define("harbour");
    set_agent_in(&scratch.home(), "misspelled");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let done = window.turn(json!({"prompt": "FIRST-TURN"}));
    assert_eq!(done["event"], "turn.done", "{done}");
    assert_eq!(done["data"]["address"], Value::Null, "{done}");
    let id = done["data"]["id"].as_str().expect("an id").to_string();
    let told = window.told_of_agent();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["definition"], Value::Null);
    assert_eq!(
        told[0]["notice"],
        "The agent misspelled, named by the agent setting, does not exist, so this chat runs without an agent."
    );

    window.turn(json!({"prompt": "SECOND-TURN"}));
    assert!(window.told_of_agent().is_empty(), "it was said twice");
    let asked = requests(&received);
    assert!(offers(asked_with(&asked, "FIRST-TURN"), "write_file"));
    assert_eq!(recorded_agent(&scratch, &id), Value::Null);
}

/// ADDRESS-13: a setting whose definition's model cannot be used refuses the turn and sends
/// nothing, since going on would substitute the session's model. The turn is taken once the
/// definition is fixed.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_agent_setting_whose_definitions_model_cannot_be_used_refuses_the_turn() {
    let scratch = Scratch::new("bridge-addressing-setting-refused");
    std::fs::write(
        scratch.home().join(".bravebot/agents/harbour.md"),
        format!(
            "---\nname: harbour\ndescription: Keeps the lights.\nkind: reader\nmodel: ollama/some-model\n---\n\n{PURPOSE}\n"
        ),
    )
    .expect("a definition");
    set_agent_in(&scratch.home(), "harbour");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let session = window.session.clone();
    let refused = window.call(
        "turn.send",
        message_ids::with_fresh(json!({"session": session, "prompt": "REFUSED-TURN"})),
    );
    assert_eq!(
        refused["error"]["code"], "agent_model_unusable",
        "{refused}"
    );
    assert_eq!(refused["error"]["message"], UNUSABLE, "{refused}");
    assert!(
        requests(&received).is_empty(),
        "a refused turn asked the model"
    );

    scratch.define("harbour");
    let done = window.turn(json!({"prompt": "FIXED-TURN"}));
    assert_eq!(done["event"], "turn.done", "{done}");
    let asked = requests(&received);
    assert!(asked_with(&asked, "FIXED-TURN").contains("addressed this turn to harbour"));
}

/// MEMORY-10: a bot's turn runs under the bot's definition and not the setting's, and the record
/// names neither. The bot's name still wins in a chat the setting has already settled.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_bots_definition_wins_over_the_agent_setting_and_is_not_recorded() {
    let scratch = Scratch::new("bridge-addressing-setting-bot");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    set_agent_in(&scratch.home(), "harbour");
    let (endpoint, received) = stub_service();

    for (first, prompt) in [
        (None, "FRESH-BOT-TURN"),
        (Some("OWN-TURN"), "LATER-BOT-TURN"),
    ] {
        let mut window = Window::open(&scratch, &endpoint);
        if let Some(first) = first {
            window.turn(json!({"prompt": first}));
            assert_eq!(window.told_of_agent().len(), 1);
        }
        let done = window.turn(json!({"prompt": prompt, "definition": "lantern"}));
        assert_eq!(done["event"], "turn.done", "{done}");
        assert!(window.told_of_agent().is_empty());
        let id = done["data"]["id"].as_str().expect("an id").to_string();
        assert_eq!(recorded_agent(&scratch, &id), Value::Null, "{prompt}");
        let asked = requests(&received);
        assert!(
            asked_with(&asked, prompt).contains("addressed this turn to lantern"),
            "{prompt} did not run under the bot's definition"
        );
    }
}

/// MEMORY-10: a loop's tick that is the first turn of a bot's chat does not take the setting's
/// definition, in the bot's home folder or in a chat its row lists elsewhere. The bot's next turn
/// is the bot's. A chat that is no bot's takes the setting while a bot exists.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_first_tick_in_a_bots_chat_does_not_take_the_agent_setting() {
    let scratch = Scratch::new("bridge-addressing-setting-bot-tick");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    let elsewhere = scratch.path.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("a folder");
    let (endpoint, received) = stub_service();
    let listed = {
        let mut window = Window::open(&scratch, &endpoint);
        let done = window.turn(json!({"prompt": "EARLIER-TURN"}));
        let session = window.session.clone();
        window.call("session.close", json!({"session": session}));
        done["data"]["id"].as_str().expect("an id").to_string()
    };
    set_agent_in(&scratch.home(), "harbour");

    make_bot(&scratch, &scratch.project(), &[]);
    let mut at_home = Window::open(&scratch, &endpoint);
    first_tick(&mut at_home, "HOME-TICK");
    assert!(at_home.told_of_agent().is_empty());
    let done = at_home.turn(json!({"prompt": "HOME-TURN", "definition": "lantern"}));
    assert_eq!(done["event"], "turn.done", "{done}");
    drop(at_home);

    make_bot(&scratch, &elsewhere, &[&listed]);
    let mut reopened = Window::reopen(&scratch, &endpoint, &listed);
    first_tick(&mut reopened, "LISTED-TICK");
    assert!(reopened.told_of_agent().is_empty());
    drop(reopened);

    let mut own = Window::open(&scratch, &endpoint);
    own.turn(json!({"prompt": "PROJECT-TURN"}));

    let asked = requests(&received);
    for prompt in ["HOME-TICK", "LISTED-TICK"] {
        assert!(
            !asked_with(&asked, prompt).contains("addressed this turn to harbour"),
            "{prompt} ran under the setting's definition"
        );
    }
    assert!(asked_with(&asked, "HOME-TURN").contains("addressed this turn to lantern"));
    assert!(asked_with(&asked, "PROJECT-TURN").contains("addressed this turn to harbour"));
}

impl Window {
    /// Ask `session.agent`, to read where `params` is empty and to pick or clear where it has a name.
    fn agent(&mut self, params: Value) -> Value {
        let mut params = params;
        params["session"] = json!(self.session);
        self.call("session.agent", params)
    }
}

/// ADDRESS-3, ADDRESS-10: every turn of a chat runs under the definition a person picked for it, a
/// loop's tick included. It beats the `agent` setting, the record names it, the person is told once,
/// and a resume keeps it.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_picked_definition_runs_every_turn_and_is_recorded() {
    let scratch = Scratch::new("bridge-addressing-picked");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    scratch.define("Lantern-Big");
    set_agent_in(&scratch.home(), "lantern");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let before = window.agent(json!({}));
    // Beside the definitions that come with the program.
    let offered: Vec<&Value> = before["ok"]["offered"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|name| {
            ["harbour", "lantern", "Lantern-Big"]
                .iter()
                .any(|n| name == n)
        })
        .collect();
    assert_eq!(offered, ["harbour", "lantern"], "{before}");
    assert_eq!(before["ok"]["definition"], "lantern", "{before}");
    assert_eq!(before["ok"]["source"], "setting", "{before}");
    assert_eq!(before["ok"]["fixed"], false, "{before}");
    let picked = window.agent(json!({"name": "harbour"}));
    assert_eq!(picked["ok"]["definition"], "harbour", "{picked}");
    assert_eq!(picked["ok"]["source"], "chosen", "{picked}");
    assert_eq!(picked["ok"]["fixed"], false, "{picked}");
    assert_eq!(picked["ok"]["offered"], before["ok"]["offered"], "{picked}");

    let done = window.turn(json!({"prompt": "FIRST-TURN"}));
    assert_eq!(
        done["data"]["address"],
        json!({"definition": "harbour", "standing": true}),
        "{done}"
    );
    let id = done["data"]["id"].as_str().expect("an id").to_string();
    let told = window.told_of_agent();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["definition"], "harbour");
    assert_eq!(told[0]["source"], "chosen");
    assert_eq!(
        told[0]["notice"],
        "Every turn runs under harbour. Type @ and a name to use another agent for one turn."
    );
    window.turn(json!({"prompt": "SECOND-TURN"}));
    first_tick(&mut window, "TICKED-TURN");
    assert!(window.told_of_agent().is_empty(), "it was said twice");
    let after = window.agent(json!({}));
    assert_eq!(after["ok"]["definition"], "harbour", "{after}");
    assert_eq!(after["ok"]["source"], "chosen", "{after}");
    assert_eq!(after["ok"]["fixed"], true, "{after}");
    assert_eq!(recorded_agent(&scratch, &id), "harbour");

    let session = window.session.clone();
    window.call("session.close", json!({"session": session}));
    drop(window);
    let mut window = Window::reopen(&scratch, &endpoint, &id);
    window.turn(json!({"prompt": "RESUMED-TURN"}));
    let asked = requests(&received);
    for prompt in ["FIRST-TURN", "SECOND-TURN", "TICKED-TURN", "RESUMED-TURN"] {
        let body = asked_with(&asked, prompt);
        assert!(
            body.contains("addressed this turn to harbour") && !offers(body, "write_file"),
            "{prompt} did not run under the picked definition: {body}"
        );
    }
}

/// ADDRESS-3: a loop's tick that is the chat's first turn settles it on the pick, though the request
/// the bridge makes for the tick names no definition.
#[test]
fn a_loops_tick_settles_a_fresh_chat_on_the_picked_definition() {
    let scratch = Scratch::new("bridge-addressing-picked-tick");
    scratch.define("harbour");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);
    let picked = window.agent(json!({"name": "harbour"}));
    assert!(picked.get("ok").is_some(), "{picked}");

    first_tick(&mut window, "TICKED-TURN");
    let asked = requests(&received);
    let body = asked_with(&asked, "TICKED-TURN");
    assert!(
        body.contains("addressed this turn to harbour") && !offers(body, "write_file"),
        "the tick did not run under the picked definition: {body}"
    );
}

/// ADDRESS-3: a reopened chat may pick before its next turn, and the pick replaces the recorded
/// name, as `--agent` with a resume does. A cleared pick gives the recorded name back.
#[test]
fn a_pick_on_a_reopened_chat_replaces_the_recorded_definition() {
    let scratch = Scratch::new("bridge-addressing-picked-record");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    let (endpoint, received) = stub_service();
    let id = started_under(&scratch, &endpoint, "harbour");
    let mut window = Window::reopen(&scratch, &endpoint, &id);

    let read = window.agent(json!({}));
    assert_eq!(read["ok"]["definition"], "harbour", "{read}");
    assert_eq!(read["ok"]["source"], "recorded", "{read}");
    window.agent(json!({"name": "lantern"}));
    let cleared = window.agent(json!({"name": null}));
    assert_eq!(cleared["ok"]["definition"], "harbour", "{cleared}");
    assert_eq!(cleared["ok"]["source"], "recorded", "{cleared}");
    let picked = window.agent(json!({"name": "lantern"}));
    assert_eq!(picked["ok"]["source"], "chosen", "{picked}");

    window.turn(json!({"prompt": "PICKED-TURN"}));
    let asked = requests(&received);
    assert!(asked_with(&asked, "PICKED-TURN").contains("addressed this turn to lantern"));
    assert_eq!(recorded_agent(&scratch, &id), "lantern");
}

/// ADDRESS-3: a pick is refused once the first turn has settled the chat, whether the chat stands
/// under a definition or under none, and the turns after it are unchanged.
#[test]
fn a_pick_after_the_first_turn_is_refused() {
    let scratch = Scratch::new("bridge-addressing-picked-late");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    let (endpoint, received) = stub_service();

    for (first, prompt) in [(Some("harbour"), "UNDER-ONE"), (None, "UNDER-NONE")] {
        let mut window = Window::open(&scratch, &endpoint);
        if let Some(first) = first {
            window.agent(json!({"name": first}));
        }
        window.turn(json!({"prompt": "SETTLING-TURN"}));
        // The worker clears the running turn just after it says it ended, so that refusal, which is
        // another code, is waited out.
        for name in [json!("lantern"), Value::Null] {
            let deadline = std::time::Instant::now() + PATIENCE;
            let refused = loop {
                let refused = window.agent(json!({"name": name}));
                if refused["error"]["code"] != "turn_in_flight"
                    || std::time::Instant::now() > deadline
                {
                    break refused;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(refused["error"]["code"], "bad_request", "{refused}");
        }
        let read = window.agent(json!({}));
        assert_eq!(read["ok"]["definition"], json!(first), "{read}");
        assert_eq!(read["ok"]["fixed"], true, "{read}");
        let done = window.turn(json!({"prompt": prompt}));
        let address = first.map_or(
            Value::Null,
            |name| json!({"definition": name, "standing": true}),
        );
        assert_eq!(done["data"]["address"], address, "{done}");
    }
    assert!(
        requests(&received)
            .iter()
            .all(|body| !body.contains("addressed this turn to lantern"))
    );
}

/// ADDRESS-5: a name no definition has is refused with the name and the names there are, and the
/// pick already made stands. A name that is no string is refused, and so is a session not open.
#[test]
fn a_pick_naming_nothing_is_refused_and_changes_nothing() {
    let scratch = Scratch::new("bridge-addressing-picked-unknown");
    scratch.define("harbour");
    let (endpoint, _received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);
    window.agent(json!({"name": "harbour"}));

    let refused = window.agent(json!({"name": "misspelled"}));
    assert_eq!(refused["error"]["code"], "bad_request", "{refused}");
    assert_eq!(
        refused["error"]["message"],
        "The agent misspelled no longer exists. Pick another agent."
    );
    for name in [json!(""), json!(3), json!(["harbour"])] {
        let refused = window.agent(json!({"name": name}));
        assert_eq!(refused["error"]["code"], "bad_request", "{refused}");
    }
    let read = window.agent(json!({}));
    assert_eq!(read["ok"]["definition"], "harbour", "{read}");
    let missing = window.call("session.agent", json!({"session": "no-such-session"}));
    assert_eq!(missing["error"]["code"], "no_such_session", "{missing}");
}

/// ADDRESS-3, ADDRESS-11: a picked definition that is gone by the first turn, or whose model cannot
/// be used, refuses the turn and sends nothing. The chat is not settled, so another can be picked.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_picked_definition_that_cannot_be_used_refuses_the_turn_until_it_is_fixed() {
    for (name, model) in [("gone", None), ("refused", Some("ollama/some-model"))] {
        let scratch = Scratch::new(&format!("bridge-addressing-picked-{name}"));
        scratch.define("harbour");
        scratch.define_for("lantern", OTHER_PURPOSE);
        let (endpoint, received) = stub_service();
        let mut window = Window::open(&scratch, &endpoint);
        let file = scratch.home().join(".bravebot/agents/harbour.md");
        if let Some(model) = model {
            std::fs::write(
                &file,
                format!(
                    "---\nname: harbour\ndescription: Keeps the lights.\nkind: reader\nmodel: {model}\n---\n\n{PURPOSE}\n"
                ),
            )
            .expect("a definition");
        }
        let picked = window.agent(json!({"name": "harbour"}));
        assert_eq!(picked["ok"]["definition"], "harbour", "{picked}");
        if model.is_none() {
            std::fs::remove_file(&file).expect("the definition is removed");
        }

        let session = window.session.clone();
        let refused = window.call(
            "turn.send",
            message_ids::with_fresh(json!({"session": session, "prompt": "REFUSED-TURN"})),
        );
        let (code, message) = match model {
            None => (
                "agent_missing",
                "The agent harbour no longer exists. Pick another agent.",
            ),
            Some(_) => ("agent_model_unusable", UNUSABLE),
        };
        assert_eq!(refused["error"]["code"], code, "{refused}");
        assert_eq!(refused["error"]["message"], message, "{refused}");
        assert!(
            requests(&received).is_empty(),
            "a refused turn asked the model"
        );

        let again = window.agent(json!({"name": "lantern"}));
        assert_eq!(again["ok"]["fixed"], false, "{again}");
        window.turn(json!({"prompt": "FIXED-TURN"}));
        let asked = requests(&received);
        assert!(asked_with(&asked, "FIXED-TURN").contains("addressed this turn to lantern"));
    }
}

/// MEMORY-10: no definition is picked for a bot's chat, in the bot's home folder or in a chat its
/// row lists elsewhere, and the setting is not answered for one. A chat that is no bot's takes a
/// pick while a bot exists.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_pick_in_a_bots_chat_is_refused() {
    let scratch = Scratch::new("bridge-addressing-picked-bot");
    scratch.define("harbour");
    scratch.define_for("lantern", OTHER_PURPOSE);
    let elsewhere = scratch.path.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("a folder");
    let (endpoint, _received) = stub_service();
    let listed = {
        let mut window = Window::open(&scratch, &endpoint);
        let done = window.turn(json!({"prompt": "EARLIER-TURN"}));
        let session = window.session.clone();
        window.call("session.close", json!({"session": session}));
        done["data"]["id"].as_str().expect("an id").to_string()
    };
    set_agent_in(&scratch.home(), "harbour");

    for at_home in [true, false] {
        let mut window = if at_home {
            make_bot(&scratch, &scratch.project(), &[]);
            Window::open(&scratch, &endpoint)
        } else {
            make_bot(&scratch, &elsewhere, &[&listed]);
            Window::reopen(&scratch, &endpoint, &listed)
        };
        let refused = window.agent(json!({"name": "harbour"}));
        assert_eq!(refused["error"]["code"], "bad_request", "{refused}");
        let read = window.agent(json!({}));
        assert_eq!(read["ok"]["definition"], Value::Null, "{read}");
        assert_eq!(read["ok"]["fixed"], false, "{read}");
    }
    let mut own = Window::open(&scratch, &endpoint);
    let picked = own.agent(json!({"name": "lantern"}));
    assert_eq!(picked["ok"]["definition"], "lantern", "{picked}");
}

/// ADDRESS-5: an `address` naming a definition that does not resolve runs nothing and ends in a
/// `turn.error` naming it. The service is never asked, so the session's own planner did not take
/// the turn in its place.
#[test]
fn an_address_naming_nothing_resolved_sends_nothing_and_names_it() {
    let scratch = Scratch::new("bridge-addressing-address-gone");
    let (endpoint, received) = stub_service();
    let mut window = Window::open(&scratch, &endpoint);

    let ended = window.turn(json!({"prompt": "UNRESOLVED-TURN", "address": "no-such-definition"}));

    assert_eq!(ended["event"], "turn.error", "{ended}");
    assert!(
        ended.to_string().contains("no-such-definition"),
        "the refusal does not name the definition: {ended}"
    );
    assert!(
        requests(&received)
            .iter()
            .all(|body| !body.contains("UNRESOLVED-TURN")),
        "a turn whose definition did not resolve was sent to the model anyway"
    );
}
