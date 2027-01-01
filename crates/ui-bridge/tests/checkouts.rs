//! A checkout a desktop turn's delegate was given outlives the turn that made it, is written into
//! the session's record, and is taken back when the session is opened again (CHECKOUT-16).

#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

#[allow(
    dead_code,
    reason = "undo_endpoint.rs is shared by several test binaries, and checkouts does not use endpoint"
)]
#[path = "../../tui/src/undo_endpoint.rs"]
mod endpoint;
#[path = "../test-support/message_ids.rs"]
mod message_ids;
#[path = "../../session/test-support/profile.rs"]
mod test_profile;

use bravebot_ui_bridge::bridge::Bridge;
use bravebot_ui_bridge::protocol::{Event, Failure, Request};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, mpsc};

struct Window {
    bridge: Bridge,
    events: mpsc::Receiver<Event>,
    settings: PathBuf,
    /// The write questions the turns so far put, as they were put.
    asked: Vec<Value>,
}

impl Window {
    /// A bridge whose model is the scripted endpoint, on a project the person trusted.
    fn on(project: &Path, endpoint: &str) -> (Self, String) {
        let (mut window, session) = Self::unanswered(project, endpoint);
        window.call("trust.reply", json!({"session": session, "trusted": true}));
        (window, session)
    }

    /// [`Window::on`] before the person has answered about trust.
    fn unanswered(project: &Path, endpoint: &str) -> (Self, String) {
        // Beside the project and not in it, so the file grants on every host (PERM-14).
        let settings = project.with_file_name(format!(
            "{}-test-settings.json",
            project
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("project")
        ));
        std::fs::write(
            &settings,
            json!({"model": "checkout-test/test", "provider": {"checkout-test": {
                "options": {"baseURL": endpoint}, "models": {"test": {}}
            }}})
            .to_string(),
        )
        .unwrap();
        let mut window = Self::with_settings(settings);
        let made = window.call("session.new", json!({"directory": project}));
        let session = made["session"].as_str().unwrap().to_string();
        (window, session)
    }

    fn with_settings(settings: PathBuf) -> Self {
        let (sent, events) = mpsc::channel();
        let bridge = Bridge::new(Box::new(move |event| {
            let _ = sent.send(event);
        }))
        .with_settings(Some(settings.clone()));
        Self {
            bridge,
            events,
            settings,
            asked: Vec::new(),
        }
    }

    fn dispatch(&mut self, method: &str, params: Value) -> Result<Value, Failure> {
        let line = json!({"id": 1, "method": method, "params": params}).to_string();
        self.bridge.dispatch(&Request::parse(&line).unwrap())
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        self.dispatch(method, params)
            .unwrap_or_else(|failure| panic!("{method}: {failure:?}"))
    }

    /// Send `prompt`, approve every question, and return the turn's final event.
    fn turn(&mut self, session: &str, prompt: &str) -> Event {
        self.call(
            "turn.send",
            message_ids::with_fresh(json!({"session": session, "prompt": prompt})),
        );
        let until = std::time::Instant::now() + endpoint::LIMIT;
        loop {
            assert!(std::time::Instant::now() < until, "the turn never ended");
            let Ok(event) = self
                .events
                .recv_timeout(std::time::Duration::from_millis(10))
            else {
                continue;
            };
            match event.name {
                "confirm.request" => {
                    self.asked.push(event.data.clone());
                    self.call(
                        "confirm.reply",
                        json!({"session": session, "request": event.data["request"], "decision": "approve"}),
                    );
                }
                "turn.done" | "turn.error" => return event,
                _ => {}
            }
        }
    }
}

/// A project that is a git repository with one commit, so a delegate can be given a checkout of it.
fn repository(name: &str) -> PathBuf {
    let project = test_profile::project(name);
    std::fs::create_dir_all(&project).unwrap();
    let project = std::fs::canonicalize(project).unwrap();
    std::fs::write(project.join("README"), "committed\n").unwrap();
    let git = |arguments: &[&str]| {
        let status = Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(arguments)
            .current_dir(&project)
            .status()
            .expect("git runs");
        assert!(status.success(), "git {arguments:?} failed");
    };
    git(&["init", "--quiet"]);
    git(&["add", "README"]);
    git(&["commit", "--quiet", "-m", "first"]);
    project
}

/// Serves the planner and the delegates it starts from one endpoint. A planner does not wait for the
/// worker it asks for, so the order the requests arrive in is not the order the replies were
/// written in; each request is told apart by the marker in its body instead.
///
/// The first rule whose marker is in the body and that has a reply left answers. A planner replays
/// the task it handed out, so a turn's own marker goes before the markers of its workers' tasks.
fn serve(rules: Vec<(&'static str, Vec<String>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let waiting = Arc::new(Mutex::new(
        rules
            .into_iter()
            .map(|(marker, replies)| (marker, VecDeque::from(replies)))
            .collect::<Vec<_>>(),
    ));
    std::thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            let waiting = Arc::clone(&waiting);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                let _ = reader.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).to_string();
                let reply = if body.contains("You are a prompt-injection classifier.") {
                    Some(endpoint::answer())
                } else {
                    waiting
                        .lock()
                        .unwrap()
                        .iter_mut()
                        .filter(|(marker, _)| body.contains(marker))
                        .find_map(|(_, replies)| replies.pop_front())
                };
                let mut stream = reader.into_inner();
                let response = match reply {
                    Some(reply) => format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                        reply.len()
                    ),
                    None => "HTTP/1.1 418 Teapot\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .into(),
                };
                let _ = stream.write_all(response.as_bytes());
            });
        }
    });
    address
}

/// What one turn takes from the endpoint: a planner that asks for a worker in a checkout, waits for
/// it and ends, and a worker that writes `file` there. `ask` is in the prompt the person types and
/// `task` in the worker's, and neither is in the other's.
fn a_worker_writing(
    ask: &'static str,
    task: &'static str,
    file: &str,
) -> Vec<(&'static str, Vec<String>)> {
    vec![
        (
            ask,
            vec![
                endpoint::tool(
                    "spawn_agent",
                    json!({"kind": "worker", "task": task, "isolation": "checkout"}),
                ),
                endpoint::answer(),
                endpoint::answer(),
            ],
        ),
        (
            task,
            vec![
                endpoint::tool(
                    "write_file",
                    json!({"path": file, "contents": format!("from the delegate: {file}")}),
                ),
                endpoint::answer(),
            ],
        ),
    ]
}

/// What the record at `project` lists as kept checkouts: each one's number and the names written in
/// it.
fn kept(project: &Path, id: &str) -> Vec<(String, Vec<String>)> {
    let record = bravebot_ui_bridge::store::load(project, id).expect("the session's record");
    record
        .checkouts
        .iter()
        .map(|one| (one.id.clone(), one.written.clone()))
        .collect()
}

/// Where the session's state directory puts checkout `id` of `project`.
fn standing(project: &Path, id: &str) -> PathBuf {
    bravebot_agent::home::directory()
        .expect("a state directory")
        .join("checkouts")
        .join(bravebot_agent::home::key_for(project))
        .join(id)
}

fn session_id(done: &Event) -> String {
    assert_eq!(done.name, "turn.done", "{:?}", done.data);
    done.data["id"]
        .as_str()
        .expect("the record's id")
        .to_string()
}

/// CHECKOUT-16: the checkout a worker wrote in is in the record the turn saved, with the name it
/// wrote and the commit it holds, and its files are where the record says.
#[test]
fn a_checkout_a_worker_wrote_in_is_in_the_record_the_turn_saved() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-kept-by-a-turn");
    let endpoint = serve(a_worker_writing(
        "ASK-FOR-OUT",
        "WORKER-WRITES-OUT",
        "out.txt",
    ));
    let (mut window, session) = Window::on(&project, &endpoint);

    let done = window.turn(&session, "ASK-FOR-OUT");

    let id = session_id(&done);
    assert_eq!(
        std::fs::read_to_string(standing(&project, "c1").join("out.txt")).unwrap(),
        "from the delegate: out.txt",
        "the worker's file is not in the checkout"
    );
    assert_eq!(
        kept(&project, &id),
        [("c1".to_string(), vec!["out.txt".to_string()])],
        "the record does not list the checkout the worker wrote in"
    );
    let record = bravebot_ui_bridge::store::load(&project, &id).unwrap();
    let one = &record.checkouts[0];
    assert!(one.worked_in);
    assert_eq!(one.commit.len(), 40, "the commit is a full object id");
    assert_eq!(
        std::fs::read_to_string(Path::new(&one.path).join("out.txt")).unwrap(),
        "from the delegate: out.txt"
    );
}

/// CHECKOUT-16: a second turn's worker is given a checkout of its own beside the first turn's. The
/// workspace a turn reads through is built per turn, so without the first one's number carried
/// forward the second would be asked to make `c1` where `c1` already stands.
#[test]
fn a_second_turns_worker_gets_the_next_checkout_and_the_first_stays_listed() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-kept-across-turns");
    let mut rules = a_worker_writing("ASK-FOR-ONE", "WORKER-WRITES-ONE", "one.txt");
    rules.extend(a_worker_writing(
        "ASK-FOR-TWO",
        "WORKER-WRITES-TWO",
        "two.txt",
    ));
    let endpoint = serve(rules);
    let (mut window, session) = Window::on(&project, &endpoint);

    let first = window.turn(&session, "ASK-FOR-ONE");
    let second = window.turn(&session, "ASK-FOR-TWO");

    let id = session_id(&first);
    assert_eq!(session_id(&second), id, "both turns are one session");
    assert_eq!(
        kept(&project, &id),
        [
            ("c1".to_string(), vec!["one.txt".to_string()]),
            ("c2".to_string(), vec!["two.txt".to_string()]),
        ]
    );
}

/// CHECKOUT-16: a session opened again takes its record's checkouts back, so the worker it starts
/// next is given the next number and the record goes on listing the first.
#[test]
fn a_reopened_session_keeps_its_checkout_and_numbers_the_next_after_it() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-kept-across-a-reopen");
    let mut rules = a_worker_writing("ASK-FOR-ONE", "WORKER-WRITES-ONE", "one.txt");
    rules.extend(a_worker_writing(
        "ASK-FOR-TWO",
        "WORKER-WRITES-TWO",
        "two.txt",
    ));
    let endpoint = serve(rules);
    let (mut window, session) = Window::on(&project, &endpoint);
    let first = window.turn(&session, "ASK-FOR-ONE");
    let id = session_id(&first);

    let settings = window.settings.clone();
    // The first window closes and waits for what it was still doing, so the record it held is free.
    assert!(
        window.bridge.shut_down(std::time::Duration::from_secs(10)),
        "the first window's work did not end"
    );
    drop(window);
    let mut reopened = Window::with_settings(settings);
    let opened = reopened.call("session.open", json!({"directory": project, "id": id}));
    let session = opened["session"].as_str().unwrap().to_string();
    let second = reopened.turn(&session, "ASK-FOR-TWO");

    assert_eq!(
        session_id(&second),
        id,
        "the reopened session writes the same record"
    );
    assert_eq!(
        kept(&project, &id),
        [
            ("c1".to_string(), vec!["one.txt".to_string()]),
            ("c2".to_string(), vec!["two.txt".to_string()]),
        ]
    );
}

/// OPEN-1, OPEN-6: a reopened session counts a kept checkout it has not applied as left open for
/// the person, and does not count one it applied. The worker turns make `c1` and `c2`, a third turn
/// applies `c1`, and the reopen names one kept checkout.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_reopened_session_counts_the_kept_checkout_it_did_not_apply() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-open-loops-on-reopen");
    let mut rules = a_worker_writing("ASK-FOR-ONE", "WORKER-WRITES-ONE", "one.txt");
    rules.extend(a_worker_writing(
        "ASK-FOR-TWO",
        "WORKER-WRITES-TWO",
        "two.txt",
    ));
    rules.push((
        "ASK-TO-APPLY",
        vec![
            endpoint::tool(
                "load_tool",
                json!({"name": "apply_checkout", "why": "to bring the checkout back"}),
            ),
            endpoint::tool("apply_checkout", json!({"checkout": "c1"})),
            endpoint::answer(),
        ],
    ));
    let endpoint = serve(rules);
    let (mut window, session) = Window::on(&project, &endpoint);
    let id = session_id(&window.turn(&session, "ASK-FOR-ONE"));
    session_id(&window.turn(&session, "ASK-FOR-TWO"));
    session_id(&window.turn(&session, "ASK-TO-APPLY"));
    assert_eq!(
        std::fs::read_to_string(project.join("one.txt")).unwrap(),
        "from the delegate: one.txt"
    );

    let settings = window.settings.clone();
    // The first window closes and waits for what it was still doing, so the record it held is free.
    assert!(
        window.bridge.shut_down(std::time::Duration::from_secs(10)),
        "the first window's work did not end"
    );
    drop(window);
    let mut reopened = Window::with_settings(settings);
    let opened = reopened.call("session.open", json!({"directory": project, "id": id}));

    let line = opened["openLoops"].as_str().expect("an open-loops line");
    assert!(line.contains("1 kept checkout"), "{line}");
    assert!(line.contains("for you to act on"), "{line}");
    assert!(!line.contains("2 kept checkouts"), "{line}");
}

/// CHECKOUT-16: a record naming a checkout whose directory is gone opens, and the records the
/// session saves from then on go on naming it, so a session that can reach it finds it. The
/// worker the next turn starts is given a number of its own, and the record names both.
#[test]
fn a_reopened_session_keeps_a_checkout_it_cannot_place_in_the_record_and_numbers_past_it() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-gone-before-a-reopen");
    let mut rules = a_worker_writing("ASK-FOR-ONE", "WORKER-WRITES-ONE", "one.txt");
    rules.extend(a_worker_writing(
        "ASK-FOR-TWO",
        "WORKER-WRITES-TWO",
        "two.txt",
    ));
    let endpoint = serve(rules);
    let (mut window, session) = Window::on(&project, &endpoint);
    let first = window.turn(&session, "ASK-FOR-ONE");
    let id = session_id(&first);
    std::fs::remove_dir_all(standing(&project, "c1")).unwrap();

    let settings = window.settings.clone();
    // The first window closes and waits for what it was still doing, so the record it held is free.
    assert!(
        window.bridge.shut_down(std::time::Duration::from_secs(10)),
        "the first window's work did not end"
    );
    drop(window);
    let mut reopened = Window::with_settings(settings);
    let opened = reopened.call("session.open", json!({"directory": project, "id": id}));
    let session = opened["session"].as_str().unwrap().to_string();
    let second = reopened.turn(&session, "ASK-FOR-TWO");

    assert_eq!(session_id(&second), id);
    let mut recorded = kept(&project, &id);
    recorded.sort();
    assert_eq!(
        recorded,
        [
            ("c1".to_string(), vec!["one.txt".to_string()]),
            ("c2".to_string(), vec!["two.txt".to_string()]),
        ],
        "the record lost the checkout that could not be placed, or the new worker was given its number"
    );
    // CHECKOUT-16: a fork takes no rule copied for a checkout, placed or not.
    let forked = reopened.call(
        "session.fork",
        json!({"session": session, "prompt": 0, "text": "ASK-FOR-ONE"}),
    );
    let rules = forked["trust"]["rules"].to_string();
    for number in ["c1", "c2"] {
        let copied = standing(&project, number).display().to_string();
        assert!(
            !rules.contains(&copied),
            "the fork carries the rules copied for {number}: {rules}"
        );
    }
}

/// CHECKOUT-16: a fork made in the window starts with no checkouts, and the session it was cut from
/// goes on listing the one its worker made. Two records listing one directory would each be a
/// reason to keep it, and neither session would know the other still used it.
#[expect(
    clippy::expect_used,
    reason = "without the source's record the test has nothing to compare"
)]
#[test]
fn a_fork_starts_with_no_checkout_and_the_session_it_was_cut_from_keeps_its_own() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-fork");
    let mut rules = a_worker_writing("ASK-FOR-ONE", "WORKER-WRITES-ONE", "one.txt");
    rules.push(("SAY-HELLO", vec![endpoint::answer()]));
    let endpoint = serve(rules);
    let (mut window, session) = Window::on(&project, &endpoint);
    let first = window.turn(&session, "ASK-FOR-ONE");
    let parent = session_id(&first);

    let forked = window.call(
        "session.fork",
        json!({"session": session, "prompt": 0, "text": "ASK-FOR-ONE"}),
    );
    let child = forked["session"].as_str().unwrap().to_string();
    let copied = standing(&project, "c1").display().to_string();
    let rules = forked["trust"]["rules"].to_string();
    assert!(
        !rules.contains(&copied),
        "the fork carries the rules copied for a checkout it was not given: {rules}"
    );
    // ACP-28: the fork of the whole conversation, which an editor asks for, takes none either. The
    // source holds rules for the checkout, or their absence from the fork would say nothing.
    let sources = format!(
        "{:?}",
        bravebot_ui_bridge::store::load(&project, &parent)
            .expect("the source's record")
            .trust
    );
    assert!(
        sources.contains(&copied),
        "the source holds no rule for its checkout: {sources}"
    );
    let whole = window
        .bridge
        .fork_whole(&session, project.to_str().unwrap(), Vec::new())
        .unwrap();
    let rules = whole["trust"]["rules"].to_string();
    assert!(
        !rules.contains(&copied),
        "the whole fork carries the rules copied for a checkout: {rules}"
    );
    let second = window.turn(&child, "SAY-HELLO");

    let fork = session_id(&second);
    assert_ne!(fork, parent, "the fork wrote the parent's record");
    assert_eq!(
        kept(&project, &fork),
        [],
        "the fork lists a checkout it was not given"
    );
    assert_eq!(
        kept(&project, &parent),
        [("c1".to_string(), vec!["one.txt".to_string()])],
        "forking took the checkout from the session it was cut from"
    );
}

/// CHECKOUT-14: the note that the working directory's file was written since the checkout was made
/// survives the end of the turn the checkout was made in. A checkout brought back by a later turn
/// is judged against every write the session made, so the question about `out.txt` says the planner
/// wrote it after the worker's checkout existed.
#[test]
fn a_later_turn_is_told_the_working_directory_was_written_since_the_checkout() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-written-since-across-turns");
    let mut rules = a_worker_writing("ASK-FOR-OUT", "WORKER-WRITES-OUT", "out.txt");
    rules[0].1.insert(
        2,
        endpoint::tool(
            "write_file",
            json!({"path": "out.txt", "contents": "written by the planner"}),
        ),
    );
    rules.push((
        "ASK-TO-APPLY",
        vec![
            endpoint::tool(
                "load_tool",
                json!({"name": "apply_checkout", "why": "to bring the checkout back"}),
            ),
            endpoint::tool("apply_checkout", json!({"checkout": "c1"})),
            endpoint::answer(),
        ],
    ));
    let endpoint = serve(rules);
    let (mut window, session) = Window::on(&project, &endpoint);
    let first = window.turn(&session, "ASK-FOR-OUT");
    assert_eq!(first.name, "turn.done", "{:?}", first.data);
    window.asked.clear();

    let second = window.turn(&session, "ASK-TO-APPLY");

    assert_eq!(second.name, "turn.done", "{:?}", second.data);
    let applies: Vec<&Value> = window
        .asked
        .iter()
        .filter(|question| question["path"] == "out.txt")
        .collect();
    assert_eq!(applies.len(), 1, "the apply asked {:?}", window.asked);
    assert_eq!(
        applies[0]["writtenSinceCheckout"], true,
        "the question does not say the working directory's file was written since the checkout"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("out.txt")).unwrap(),
        "from the delegate: out.txt"
    );
}

/// CHECKOUT-16: between turns the session still holds the lock on a checkout, so another session's
/// opening sweep does not take it even when no record lists it.
#[cfg(unix)]
#[test]
fn a_checkout_stays_locked_between_turns() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-locked-between-turns");
    let endpoint = serve(a_worker_writing(
        "ASK-FOR-OUT",
        "WORKER-WRITES-OUT",
        "out.txt",
    ));
    let (mut window, session) = Window::on(&project, &endpoint);
    let done = window.turn(&session, "ASK-FOR-OUT");
    assert_eq!(done.name, "turn.done", "{:?}", done.data);

    let sweeper = bravebot_agent::Workspace::new(&project).unwrap();
    let removed = sweeper.sweep_checkouts(&bravebot_agent::home::directory().unwrap(), &|_| false);

    assert!(removed.is_empty(), "a sweep took {removed:?}");
    assert!(standing(&project, "c1").join("out.txt").exists());
}

/// Send `checkouts.apply` for `c1`, answer its questions with `decide`, and return the questions
/// and the event it ended with.
fn apply(
    window: &mut Window,
    session: &str,
    decide: impl Fn(&Value) -> &'static str,
) -> (Vec<Value>, Event) {
    window.call("checkouts.apply", json!({"session": session, "id": "c1"}));
    let until = std::time::Instant::now() + endpoint::LIMIT;
    let mut asked = Vec::new();
    loop {
        assert!(std::time::Instant::now() < until, "the apply never ended");
        let Ok(event) = window
            .events
            .recv_timeout(std::time::Duration::from_millis(10))
        else {
            continue;
        };
        match event.name {
            "confirm.request" => {
                asked.push(event.data.clone());
                window.call(
                    "confirm.reply",
                    json!({"session": session, "request": event.data["request"], "decision": decide(&event.data)}),
                );
            }
            "checkouts.done" | "checkouts.error" => return (asked, event),
            _ => {}
        }
    }
}

/// A window on a session whose one turn had a worker write `files` in checkout `c1`.
fn with_a_kept_checkout(name: &str, files: &[&str]) -> (PathBuf, Window, String) {
    let project = repository(name);
    let mut rules = a_worker_writing("ASK-FOR-OUT", "WORKER-WRITES-OUT", files[0]);
    for (at, file) in files.iter().enumerate().skip(1) {
        rules[1].1.insert(
            at,
            endpoint::tool(
                "write_file",
                json!({"path": file, "contents": format!("from the delegate: {file}")}),
            ),
        );
    }
    let endpoint = serve(rules);
    let (mut window, session) = Window::on(&project, &endpoint);
    session_id(&window.turn(&session, "ASK-FOR-OUT"));
    (project, window, session)
}

/// The releases of bytes in checkout `c1` that the audit records under the state directory hold.
fn releases_on_record() -> Vec<String> {
    let mut found = Vec::new();
    let store = bravebot_agent::home::directory().unwrap().join("sessions");
    for project in std::fs::read_dir(store).unwrap().flatten() {
        for file in std::fs::read_dir(project.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            if !file.file_name().to_string_lossy().ends_with(".audit.jsonl") {
                continue;
            }
            for line in std::fs::read_to_string(file.path()).unwrap().lines() {
                let line: Value = serde_json::from_str(line).unwrap();
                let event = &line["event"];
                if event["gate"] == "declassify"
                    && let Some(detail) = event["detail"].as_str()
                    && detail.starts_with("c1/")
                {
                    found.push(detail.to_string());
                }
            }
        }
    }
    found
}

/// CHECKOUT-24: the window is told what the session keeps and what bringing it back would ask,
/// and neither writes to the working directory or puts a question. The bytes released for the
/// person's screen are in the audit record.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_window_lists_a_kept_checkout_and_shows_its_diff_without_writing() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (project, mut window, session) = with_a_kept_checkout("checkout-window-diff", &["out.txt"]);

    let listed = window.call("checkouts.list", json!({"session": session}));
    assert_eq!(releases_on_record(), Vec::<String>::new());
    let looked = window.call("checkouts.diff", json!({"session": session, "id": "c1"}));

    let released = releases_on_record();
    assert!(
        released
            .iter()
            .any(|detail| detail.starts_with("c1/out.txt")),
        "the look's release is not on record: {released:?}"
    );
    let row = &listed["checkouts"][0];
    assert_eq!(row["id"], "c1", "{listed}");
    assert_eq!(row["written"], json!(["out.txt"]), "{listed}");
    assert_eq!(row["applied"], false);
    assert_eq!(row["workedIn"], true);
    assert_eq!(row["commit"].as_str().map(str::len), Some(40));
    let files = looked["files"].as_array().expect("files");
    assert_eq!(files.len(), 1, "{looked}");
    assert_eq!(files[0]["path"], "out.txt");
    assert!(
        files[0]["changes"]
            .to_string()
            .contains("from the delegate: out.txt"),
        "{looked}"
    );
    assert!(!project.join("out.txt").exists(), "a look wrote the file");
    assert!(
        window
            .events
            .try_iter()
            .all(|event| event.name != "confirm.request"),
        "a look put a question to the person"
    );
}

/// CHECKOUT-24, CHECKOUT-14, CHECKOUT-17: the window brings a checkout back through the question a
/// write asks, and a rewind takes the file away again.
#[test]
fn an_apply_from_the_window_writes_what_was_approved_and_a_rewind_takes_it_back() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (project, mut window, session) =
        with_a_kept_checkout("checkout-window-apply", &["out.txt"]);

    let (asked, done) = apply(&mut window, &session, |_| "approve");

    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(done.name, "checkouts.done", "{:?}", done.data);
    assert_eq!(done.data["applied"], true, "{:?}", done.data);
    assert_eq!(done.data["rewindable"], true, "{:?}", done.data);
    assert!(
        done.data["rewind"][0]["paths"]
            .to_string()
            .contains("out.txt"),
        "the points sent do not name the applied file: {:?}",
        done.data
    );
    assert_eq!(
        std::fs::read_to_string(project.join("out.txt")).unwrap(),
        "from the delegate: out.txt"
    );
    let listed = window.call("checkouts.list", json!({"session": session}));
    assert_eq!(listed["checkouts"][0]["applied"], true, "{listed}");

    window.call("session.rewind", json!({"session": session, "steps": 1}));

    assert!(
        !project.join("out.txt").exists(),
        "the rewind left what the apply wrote"
    );
}

/// CHECKOUT-24, CHECKOUT-14: a file the person declines is not written.
#[test]
fn a_declined_file_of_an_apply_from_the_window_is_not_written() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (project, mut window, session) =
        with_a_kept_checkout("checkout-window-declined", &["out.txt"]);

    let (asked, done) = apply(&mut window, &session, |_| "reject");

    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(done.name, "checkouts.done", "{:?}", done.data);
    assert_eq!(done.data["applied"], false, "{:?}", done.data);
    assert!(!project.join("out.txt").exists());
}

/// CHECKOUT-24: while an apply waits on its question the session takes no other checkout method,
/// and stopping it there writes nothing and asks about no further file.
#[test]
fn a_stopped_apply_from_the_window_asks_about_no_further_file() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (project, mut window, session) =
        with_a_kept_checkout("checkout-window-stopped", &["one.txt", "two.txt"]);

    window.call("checkouts.apply", json!({"session": session, "id": "c1"}));
    let until = std::time::Instant::now() + endpoint::LIMIT;
    let mut asked = 0;
    let mut stopped = false;
    let done = loop {
        assert!(std::time::Instant::now() < until, "the apply never ended");
        let Ok(event) = window
            .events
            .recv_timeout(std::time::Duration::from_millis(10))
        else {
            continue;
        };
        match event.name {
            "confirm.request" => {
                asked += 1;
                if !stopped {
                    for (method, params) in [
                        ("checkouts.list", json!({"session": session})),
                        ("checkouts.diff", json!({"session": session, "id": "c1"})),
                        ("checkouts.apply", json!({"session": session, "id": "c1"})),
                    ] {
                        let answer = window.dispatch(method, params);
                        assert!(answer.is_err(), "{method} was taken: {answer:?}");
                    }
                    window.call("turn.cancel", json!({"session": session}));
                    stopped = true;
                }
            }
            "checkouts.done" | "checkouts.error" => break event,
            _ => {}
        }
    };

    assert_eq!(asked, 1);
    assert_eq!(done.name, "checkouts.done", "{:?}", done.data);
    assert!(
        done.data["text"].as_str().unwrap().contains("Stopped"),
        "{:?}",
        done.data
    );
    assert!(!project.join("one.txt").exists());
    assert!(!project.join("two.txt").exists());
}

/// PERM-17, CHECKOUT-24: a setting that forbids bypass, written after the session entered it, is
/// read before an apply, so the file is asked about. Rejects an apply that runs under bypass.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_apply_from_the_window_asks_once_settings_have_made_bypass_unreachable() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (project, mut window, session) =
        with_a_kept_checkout("checkout-window-bypass", &["out.txt"]);
    let entered = window.call(
        "session.mode",
        json!({"session": session, "mode": "bypass"}),
    );
    assert_eq!(entered["permissionMode"], "bypass", "{entered}");
    std::fs::write(
        bravebot_agent::home::directory()
            .expect("a state directory")
            .join("settings.json"),
        r#"{"permissions": {"bypassUnreachable": true}}"#,
    )
    .unwrap();

    let (asked, done) = apply(&mut window, &session, |_| "reject");

    assert_eq!(
        asked.len(),
        1,
        "the apply ran under bypass: {:?}",
        done.data
    );
    assert!(!project.join("out.txt").exists());
}

/// CHECKOUT-24, MODE-4, MODE-10: a session that enters bypass after its last turn and applies a
/// checkout is saved as one the mode answered in. Rejects a save that records only what the turns
/// ran under.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_apply_under_bypass_is_recorded_as_answered_by_the_mode() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-window-bypass-recorded");
    let endpoint = serve(a_worker_writing(
        "ASK-FOR-OUT",
        "WORKER-WRITES-OUT",
        "out.txt",
    ));
    let (mut window, session) = Window::on(&project, &endpoint);
    let id = session_id(&window.turn(&session, "ASK-FOR-OUT"));
    let entered = window.call(
        "session.mode",
        json!({"session": session, "mode": "bypass"}),
    );
    assert_eq!(entered["permissionMode"], "bypass", "{entered}");

    let (_, done) = apply(&mut window, &session, |_| "reject");

    assert_eq!(done.name, "checkouts.done", "{:?}", done.data);
    let record = bravebot_ui_bridge::store::load(&project, &id).expect("the session's record");
    assert!(record.trust_answered_by_mode);
}

/// CHECKOUT-16, CHECKOUT-24: the record saved after an apply holds its applied mark and its rewind
/// point, so a session opened again lists the checkout as applied and takes the file away.
#[test]
fn a_session_reopened_after_an_apply_from_the_window_can_rewind_it() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-window-reopened");
    let endpoint = serve(a_worker_writing(
        "ASK-FOR-OUT",
        "WORKER-WRITES-OUT",
        "out.txt",
    ));
    let (mut window, session) = Window::on(&project, &endpoint);
    let id = session_id(&window.turn(&session, "ASK-FOR-OUT"));
    let (_, done) = apply(&mut window, &session, |_| "approve");
    assert_eq!(done.data["applied"], true, "{:?}", done.data);

    let settings = window.settings.clone();
    assert!(
        window.bridge.shut_down(std::time::Duration::from_secs(10)),
        "the first window's work did not end"
    );
    drop(window);
    let mut reopened = Window::with_settings(settings);
    let opened = reopened.call("session.open", json!({"directory": project, "id": id}));
    let session = opened["session"].as_str().unwrap().to_string();

    let listed = reopened.call("checkouts.list", json!({"session": session}));
    assert_eq!(listed["checkouts"][0]["applied"], true, "{listed}");
    reopened.call("session.rewind", json!({"session": session, "steps": 1}));
    assert!(
        !project.join("out.txt").exists(),
        "the saved point did not name the applied file"
    );
}

/// CHECKOUT-17, CHECKOUT-24: an apply in a session with no rewind point, here one whose rename gave
/// them up, is answered as one no rewind can take back.
#[test]
fn an_apply_from_the_window_with_no_rewind_point_is_not_rewindable() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (project, mut window, session) =
        with_a_kept_checkout("checkout-window-no-point", &["out.txt"]);
    // A turn can still hold the state just after it ends, and a rename then waits for it.
    let until = std::time::Instant::now() + endpoint::LIMIT;
    while window.call(
        "session.rename",
        json!({"session": session, "name": "renamed"}),
    )["renamed"]
        != "now"
    {
        assert!(std::time::Instant::now() < until, "the rename never landed");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let (_, done) = apply(&mut window, &session, |_| "approve");

    assert_eq!(done.data["applied"], true, "{:?}", done.data);
    assert_eq!(done.data["rewindable"], false, "{:?}", done.data);
    assert!(project.join("out.txt").exists());
}

/// CHECKOUT-24: `paths` limits an apply to the files it names, and a `paths` that is not a list of
/// strings is refused, since reading it as empty would ask about every file.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_apply_from_the_window_is_limited_to_the_paths_it_names() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (project, mut window, session) =
        with_a_kept_checkout("checkout-window-paths", &["out.txt", "other.txt"]);

    for paths in [json!(["out.txt", 1]), json!("out.txt")] {
        let refused = window.dispatch(
            "checkouts.apply",
            json!({"session": session, "id": "c1", "paths": paths}),
        );
        assert!(refused.is_err(), "{paths}: {refused:?}");
    }
    assert!(
        window
            .events
            .try_iter()
            .all(|event| event.name != "checkouts.started"),
        "an apply was started"
    );

    window.call(
        "checkouts.apply",
        json!({"session": session, "id": "c1", "paths": ["other.txt"]}),
    );
    let until = std::time::Instant::now() + endpoint::LIMIT;
    loop {
        assert!(std::time::Instant::now() < until, "the apply never ended");
        let Ok(event) = window
            .events
            .recv_timeout(std::time::Duration::from_millis(10))
        else {
            continue;
        };
        match event.name {
            "confirm.request" => {
                window.call(
                    "confirm.reply",
                    json!({"session": session, "request": event.data["request"], "decision": "approve"}),
                );
            }
            "checkouts.done" => break,
            name => assert_ne!(name, "checkouts.error", "{:?}", event.data),
        }
    }
    assert!(!project.join("out.txt").exists(), "an unnamed file");
    std::fs::read_to_string(project.join("other.txt")).expect("the named file");
}

/// CHECKOUT-24: all three checkout methods are refused before the person has answered about trust.
#[test]
fn the_checkout_methods_are_refused_before_the_trust_answer() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-window-unanswered");
    let (mut window, session) = Window::unanswered(&project, &serve(Vec::new()));

    for (method, params) in [
        ("checkouts.list", json!({"session": session})),
        ("checkouts.diff", json!({"session": session, "id": "c1"})),
        ("checkouts.apply", json!({"session": session, "id": "c1"})),
    ] {
        let refused = window.dispatch(method, params);
        assert!(
            refused
                .as_ref()
                .is_err_and(|failure| failure.message.contains("trust.reply")),
            "{method}: {refused:?}"
        );
    }
}

/// CHECKOUT-24, CHECKOUT-14: a removal approved from the window leaves the path distrusted, in
/// the map the window is sent and in the one the reopened session holds.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_removal_from_the_window_leaves_the_path_distrusted() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = repository("checkout-window-removal");
    let endpoint = serve(a_worker_writing(
        "ASK-TO-REMOVE",
        "WORKER-REMOVES",
        "out.txt",
    ));
    let (mut window, session) = Window::on(&project, &endpoint);
    let id = session_id(&window.turn(&session, "ASK-TO-REMOVE"));
    let listed = window.call("checkouts.list", json!({"session": session}));
    let checkout = listed["checkouts"][0]["path"]
        .as_str()
        .expect("the checkout's path");
    // As a program run in the checkout would.
    std::fs::remove_file(Path::new(checkout).join("README")).expect("delete in the checkout");

    let (asked, done) = apply(&mut window, &session, |_| "approve");

    assert_eq!(asked.len(), 2, "{asked:?} {:?}", done.data);
    assert_eq!(done.data["applied"], true, "{:?}", done.data);
    assert!(!project.join("README").exists(), "{:?}", done.data);
    let distrusts = |sent: &Value| {
        sent["trust"]["rules"]
            .as_array()
            .expect("the rules")
            .iter()
            .any(|rule| rule["path"] == "README" && rule["integrity"] == "untrusted")
    };
    assert!(distrusts(&done.data), "{:?}", done.data);

    let settings = window.settings.clone();
    assert!(
        window.bridge.shut_down(std::time::Duration::from_secs(10)),
        "the first window's work did not end"
    );
    drop(window);
    let mut reopened = Window::with_settings(settings);
    let opened = reopened.call("session.open", json!({"directory": project, "id": id}));
    assert!(distrusts(&opened), "{opened}");
}

/// CHECKOUT-24: an apply the agent refuses once it has started ends in `checkouts.error`, and the
/// session takes the next method. Rejects a refusal that leaves the session held.
#[test]
fn an_apply_from_the_window_the_agent_refuses_ends_in_an_error() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (project, mut window, session) =
        with_a_kept_checkout("checkout-window-refused", &["out.txt"]);

    window.call(
        "checkouts.apply",
        json!({"session": session, "id": "c1", "paths": ["never-written.txt"]}),
    );
    let until = std::time::Instant::now() + endpoint::LIMIT;
    let ended = loop {
        assert!(std::time::Instant::now() < until, "the apply never ended");
        let Ok(event) = window
            .events
            .recv_timeout(std::time::Duration::from_millis(10))
        else {
            continue;
        };
        match event.name {
            "checkouts.done" | "checkouts.error" => break event,
            _ => {}
        }
    };

    assert_eq!(ended.name, "checkouts.error", "{:?}", ended.data);
    assert!(
        ended.data["message"]
            .as_str()
            .is_some_and(|message| message.contains("never-written.txt")),
        "{:?}",
        ended.data
    );
    assert!(!project.join("out.txt").exists());
    window.call("checkouts.list", json!({"session": session}));
}

/// CHECKOUT-24: an id the session does not keep is refused before anything starts.
#[test]
fn an_apply_of_a_checkout_the_session_does_not_keep_is_refused() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (_, mut window, session) = with_a_kept_checkout("checkout-window-unknown", &["out.txt"]);

    let refused = window.dispatch("checkouts.apply", json!({"session": session, "id": "c9"}));

    assert!(refused.is_err(), "{refused:?}");
    assert!(
        window
            .events
            .try_iter()
            .all(|event| event.name != "checkouts.started"),
        "an apply was started"
    );
}
