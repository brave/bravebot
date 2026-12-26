// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! `session.goal`: the goal slot an open chat holds, driven through the bridge's dispatch.

use super::*;
use bravebot_i18n::t;

/// A bridge with one open chat on `root`, and the events it sends.
fn a_chat(root: &Path) -> (Bridge, String, Arc<Mutex<Vec<Event>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let held = Arc::clone(&events);
    let mut bridge = Bridge::new(Box::new(move |e| held.lock().unwrap().push(e)));
    let handle = bridge.mint(Open::opened(
        root.to_path_buf(),
        State::fresh(TrustStore::new(root)),
        true,
        None,
        false,
    ));
    (bridge, handle, events)
}

/// `/goal <argument>` typed in the chat `handle`.
fn goal(bridge: &mut Bridge, handle: &str, argument: &str) -> Value {
    let request = Request::parse(
        &json!({"id": 1, "method": "session.goal", "params": {
            "session": handle, "argument": argument
        }})
        .to_string(),
    )
    .unwrap();
    bridge.dispatch(&request).unwrap()
}

/// The names of the events sent so far, which are then forgotten.
fn taken(events: &Arc<Mutex<Vec<Event>>>) -> Vec<Event> {
    std::mem::take(&mut *events.lock().unwrap())
}

/// GOAL-2, GOAL-13: setting a goal answers with the goal as it now stands and sends
/// `goal.changed` with the same, and starts no turn: nothing is added to the conversation and no
/// request goes out. The regression it rejects: a `/goal` that turns its condition into a prompt.
#[test]
fn setting_a_goal_starts_no_turn_and_says_the_goal_changed() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, handle, events) = a_chat(directory.path());

    let answer = goal(&mut bridge, &handle, "  cargo test exits 0 ");

    assert_eq!(answer["changed"], true);
    assert_eq!(answer["goal"]["condition"], "cargo test exits 0");
    assert_eq!(answer["goal"]["rounds"], 0);
    assert_eq!(answer["goal"]["left"], bravebot_agent::goal::MAX_ROUNDS);
    assert_eq!(answer["goal"]["paused"], false);
    assert_eq!(answer["goal"]["stalled"], false);
    assert_eq!(answer["goal"]["spentTokens"], 0);
    assert!(
        answer["lines"][0]
            .as_str()
            .unwrap()
            .contains("cargo test exits 0"),
        "{answer}"
    );
    let events = taken(&events);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].name, "goal.changed");
    assert_eq!(events[0].data["goal"], answer["goal"]);
    let open = bridge.open.get(&handle).unwrap();
    assert!(open.running.is_none());
    assert!(open.state.lock().unwrap().conversation.is_empty());
}

/// GOAL-18, GOAL-10: pause, resume and clear each say when they changed nothing, and send no
/// `goal.changed` then. The regression it rejects: a second pause reported as a pause, or a clear
/// of nothing announced as a clear.
#[test]
fn pause_resume_and_clear_say_when_they_changed_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, handle, events) = a_chat(directory.path());
    let none = t!(desktop_goal_none).to_string();

    for argument in ["pause", "resume", "clear", ""] {
        let answer = goal(&mut bridge, &handle, argument);
        assert_eq!(answer["changed"], false, "{argument}");
        assert_eq!(answer["goal"], Value::Null, "{argument}");
        assert_eq!(answer["lines"], json!([none]), "{argument}");
    }
    assert!(taken(&events).is_empty());

    goal(&mut bridge, &handle, "a.txt exists");
    taken(&events);
    let answer = goal(&mut bridge, &handle, "resume");
    assert_eq!(answer["changed"], false);
    assert_eq!(
        answer["lines"],
        json!([t!(desktop_goal_not_paused).to_string()])
    );
    assert!(taken(&events).is_empty());

    let answer = goal(&mut bridge, &handle, "pause");
    assert_eq!(answer["changed"], true);
    assert_eq!(answer["goal"]["paused"], true);
    assert_eq!(taken(&events).len(), 1);
    let answer = goal(&mut bridge, &handle, "pause");
    assert_eq!(answer["changed"], false);
    assert_eq!(
        answer["lines"],
        json!([t!(desktop_goal_already_paused).to_string()])
    );
    assert!(taken(&events).is_empty());

    let answer = goal(&mut bridge, &handle, "resume");
    assert_eq!(answer["changed"], true);
    assert_eq!(answer["goal"]["paused"], false);
    let report = goal(&mut bridge, &handle, "");
    assert_eq!(report["changed"], false);
    assert_eq!(report["goal"]["condition"], "a.txt exists");
    taken(&events);

    let answer = goal(&mut bridge, &handle, "clear");
    assert_eq!(answer["changed"], true);
    assert_eq!(answer["goal"], Value::Null);
    let events = taken(&events);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].name, "goal.changed");
    assert_eq!(events[0].data["goal"], Value::Null);
    let answer = goal(&mut bridge, &handle, "clear");
    assert_eq!(answer["changed"], false);
    assert_eq!(answer["lines"], json!([none]));
}

/// GOAL-11: setting a goal stops every live watch, says each ended with reason `goal`, and says
/// the watches were stopped. Pausing a goal ends none. The regression it rejects: a goal set
/// beside watches that keep firing turns of their own.
#[test]
fn setting_a_goal_ends_the_watches() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    std::fs::write(root.join("a.txt"), "one").unwrap();
    let (mut bridge, handle, events) = a_chat(&root);
    {
        let open = bridge.open.get(&handle).unwrap();
        let workspace = Workspace::new(root.clone()).unwrap();
        let mut watches = open.watches.lock().unwrap();
        let looked = workspace.look("a.txt", workspace.root());
        watches
            .arm(
                "a.txt".into(),
                workspace.root().to_path_buf(),
                bravebot_agent::watch::BY_THE_PERSON,
                looked,
                std::time::Instant::now(),
            )
            .unwrap();
    }

    let answer = goal(&mut bridge, &handle, "a.txt says two");

    let events = taken(&events);
    let names: Vec<String> = events.iter().map(|e| e.name.to_string()).collect();
    assert_eq!(names, ["watch.ended", "goal.changed"]);
    assert_eq!(events[0].data["reason"], "goal");
    assert!(
        bridge
            .open
            .get(&handle)
            .unwrap()
            .watches
            .lock()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        answer["lines"][0],
        t!(desktop_goal_replaces_watches).to_string()
    );
}

/// GOAL-13: the desktop's `/status` says the goal's condition, the rounds gone and left, whether
/// it is paused, how long it has been set and what the chat has spent since, the running turn's
/// tokens counted. A chat with no goal says nothing about one. The regressions it rejects: a
/// `/status` that leaves the goal out, one that mentions a goal nobody set, and a spend that
/// misses the turn in flight.
#[test]
fn the_status_report_says_the_goal_and_nothing_without_one() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, handle, _events) = a_chat(directory.path());
    let status = |bridge: &mut Bridge| {
        let request = Request::parse(
            &json!({"id": 2, "method": "session.report.status", "params": {"session": handle}})
                .to_string(),
        )
        .unwrap();
        bridge.dispatch(&request).unwrap()
    };

    let without = status(&mut bridge);
    assert!(without.get("goal").is_none(), "{without}");
    assert!(!without.to_string().contains("goal"), "{without}");

    goal(&mut bridge, &handle, "cargo test exits 0");
    // A turn in flight that has spent 42 tokens so far.
    crate::reports::hold(&bridge.open.get(&handle).unwrap().reports).spent(
        &bravebot_agent::Spent {
            tokens: 42,
            ..Default::default()
        },
    );
    let with = status(&mut bridge);
    assert_eq!(with["goal"]["condition"], "cargo test exits 0", "{with}");
    assert_eq!(with["goal"]["rounds"], 0, "{with}");
    assert_eq!(
        with["goal"]["left"],
        bravebot_agent::goal::MAX_ROUNDS,
        "{with}"
    );
    assert_eq!(with["goal"]["paused"], false, "{with}");
    assert_eq!(with["goal"]["spentTokens"], 42, "{with}");
    assert!(with["goal"]["elapsedSeconds"].is_u64(), "{with}");

    goal(&mut bridge, &handle, "pause");
    assert_eq!(status(&mut bridge)["goal"]["paused"], true);

    goal(&mut bridge, &handle, "clear");
    assert!(status(&mut bridge).get("goal").is_none());
}

/// GOAL-12: a goal is never written down. A chat with a goal set, saved, leaves a record that
/// says nothing of the condition. The regression it rejects: the goal kept in the session's state,
/// which is what the record is written from.
#[test]
fn the_saved_record_says_nothing_of_the_goal() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let directory = test_profile::project("goal-not-recorded");
    std::fs::create_dir_all(&directory).unwrap();
    let root = directory.canonicalize().unwrap();
    let (mut bridge, handle, _events) = a_chat(&root);
    let condition = "the-goal-condition-that-is-never-recorded";
    goal(&mut bridge, &handle, condition);

    let open = bridge.open.get(&handle).unwrap();
    let mut state = open.state.lock().unwrap();
    state
        .conversation
        .push(bravebot_aichat::protocol::Message::user("work"));
    save(
        &root,
        &mut state,
        1,
        &bravebot_session::audit::Trail::default(),
    );
    let id = state.handle.as_ref().unwrap().id().to_string();
    let loaded = bravebot_session::sessions::load(&root, &id).unwrap();
    let written = serde_json::to_string(&loaded).unwrap();
    assert!(!written.contains(condition), "{written}");
    let fields = serde_json::to_value(&loaded).unwrap();
    assert!(
        fields
            .as_object()
            .unwrap()
            .keys()
            .all(|key| !key.contains("goal")),
        "{written}"
    );
    state.handle.as_mut().unwrap().discard_unwritten("");
}

/// How the scripted planner service answers a request.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answers {
    /// Every request ends the turn with a reply.
    Done,
    /// The first request of a turn asks to watch `a.txt`, and the one after its result ends it.
    Watch,
    /// Every request is refused with a 500, so the turn fails.
    Refuse,
    /// Every request is answered after a few seconds, so a cancel arrives first.
    Slowly,
    /// The first request of a turn asks, with `schedule_next`, to be asked again in a minute, and
    /// the one after its result ends the turn.
    Look,
    /// As `Look`, with the first request answered after a couple of seconds, so a person can type
    /// while the turn is still running.
    LookSlowly,
    /// The first request of a turn loads `repo_map` with `load_tool`, and the one after its result
    /// ends the turn. A turn that starts with the tool already loaded loads it again, which
    /// changes nothing.
    Load,
    /// The first request of a turn runs `./gh pr create` where no earlier turn did, and runs
    /// `./gh pr view 4376` where one did. The request after the result ends the turn.
    #[cfg_attr(
        not(unix),
        allow(dead_code, reason = "only a test with a shell stub asks for it")
    )]
    Link,
}

/// The bodies of the planner's requests a [`service`] received, in order.
type Bodies = Arc<Mutex<Vec<String>>>;

/// How the scripted service answers the goal's judge, whose request is the one that offers no
/// tools.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Judge {
    /// The judge answers with this text.
    Says(&'static str),
    /// The judge answers after a few seconds, so a cancel arrives first.
    Slowly,
}

/// What the scripted planner says to a request of the turn, given how many tool results the end
/// of its conversation already holds. `schedule_next` and `watch_file` are held back for
/// `load_tool`, so the model loads each before it calls it.
fn the_turns_answer(
    answers: Answers,
    answered: usize,
    created_earlier: bool,
) -> (Value, &'static str) {
    let call = |id: &str, tool: &str, arguments: Value| {
        json!({"role": "assistant", "tool_calls": [{"index": 0, "id": id,
            "type": "function", "function": {"name": tool,
            "arguments": arguments.to_string()}}]})
    };
    let (tool, arguments) = match (answers, answered) {
        (Answers::Look | Answers::LookSlowly, 0) => (
            "load_tool",
            json!({"name": "schedule_next", "why": "to look again"}),
        ),
        (Answers::Look | Answers::LookSlowly, 1) => {
            ("schedule_next", json!({"delay_seconds": 60, "noop": false}))
        }
        (Answers::Watch, 0) => (
            "load_tool",
            json!({"name": "watch_file", "why": "to watch a.txt"}),
        ),
        (Answers::Watch, 1) => ("watch_file", json!({"path": "a.txt"})),
        (Answers::Load, 0) => (
            "load_tool",
            json!({"name": "repo_map", "why": "to map the code"}),
        ),
        (Answers::Link, 0) => (
            "run",
            json!({"command": if created_earlier {
                "./gh pr view 4376 --repo brave/bravebot"
            } else {
                "./gh pr create --title x"
            }, "directory": "."}),
        ),
        _ => return (json!({"role": "assistant", "content": "done"}), "stop"),
    };
    let id = match answered {
        0 => "l1",
        _ => "s1",
    };
    (call(id, tool, arguments), "tool_calls")
}

/// A local service in the shape the `local` provider speaks, answering a turn's requests as
/// `answers` says and the judge's as `judge` says, and keeping each request's body. No real model
/// or account is involved.
fn service_judging(answers: Answers, judge: Judge) -> (u16, Bodies) {
    use std::io::{BufRead, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let bodies = Bodies::default();
    let kept = Arc::clone(&bodies);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some((key, value)) = line.split_once(':')
                    && key.eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            if reader.read_exact(&mut body).is_err() {
                continue;
            }
            let request: Value = serde_json::from_slice(&body).unwrap_or_default();
            if request["messages"].is_array() {
                kept.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&body).into_owned());
            }
            if answers == Answers::Refuse {
                stream
                    .write_all(
                        b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .ok();
                continue;
            }
            let judging = request["messages"].is_array() && request.get("tools").is_none();
            let answered = request["messages"].as_array().map_or(0, |messages| {
                messages
                    .iter()
                    .rev()
                    .take_while(|message| {
                        message["role"] == "tool" || message["role"] == "assistant"
                    })
                    .filter(|message| message["role"] == "tool")
                    .count()
            });
            if (judging && judge == Judge::Slowly)
                || (!judging && answers == Answers::Slowly)
                || (!judging && answered == 0 && answers == Answers::LookSlowly)
            {
                std::thread::sleep(if answers == Answers::LookSlowly {
                    Duration::from_secs(2)
                } else {
                    Duration::from_secs(3)
                });
            }
            let (delta, finish) = if judging {
                let verdict = match judge {
                    Judge::Says(text) => text,
                    Judge::Slowly => "MET",
                };
                (json!({"role": "assistant", "content": verdict}), "stop")
            } else {
                // Whether an earlier turn ran the creation, read from the calls the planner made
                // and not from anything a program printed.
                let created_earlier = request["messages"].as_array().is_some_and(|messages| {
                    messages.iter().any(|message| {
                        message["role"] == "assistant"
                            && message["tool_calls"].to_string().contains("pr create")
                    })
                });
                the_turns_answer(answers, answered, created_earlier)
            };
            let chunk = json!({"model": "m",
                "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
                "usage": {"prompt_tokens": 10, "completion_tokens": 1, "total_tokens": 11}});
            let body = format!("data: {chunk}\n\ndata: [DONE]\n\n");
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .ok();
        }
    });
    (port, bodies)
}

/// A chat in a trusted project whose turns go to a [`service`], the bodies it received and the
/// events sent so far. The directory holds the project and the settings.
struct Served {
    bridge: Bridge,
    handle: String,
    events: Arc<Mutex<Vec<Event>>>,
    bodies: Bodies,
    _directory: tempfile::TempDir,
}

/// A [`Served`] chat whose service answers as `answers` says.
fn served(answers: Answers) -> Served {
    served_judging(answers, Judge::Says("MET"))
}

/// The same, with the judge answering as `judge` says.
fn served_judging(answers: Answers, judge: Judge) -> Served {
    let (port, bodies) = service_judging(answers, judge);
    let directory = tempfile::tempdir().unwrap();
    let settings = directory.path().join("settings.json");
    std::fs::write(
        &settings,
        format!(
            r#"{{"provider":{{"local":{{"options":{{"baseURL":"http://127.0.0.1:{port}/v1","maxRetries":0}},"models":{{"m":{{}}}}}}}},"model":"local/m"}}"#
        ),
    )
    .unwrap();
    let project = directory.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let project = project.canonicalize().unwrap();
    std::fs::write(project.join("a.txt"), "one").unwrap();
    std::fs::write(project.join("secret.txt"), SECRET).unwrap();
    let mut trust = TrustStore::new(&project);
    trust.trust(".");
    let events = Arc::new(Mutex::new(Vec::new()));
    let held = Arc::clone(&events);
    let mut bridge =
        Bridge::new(Box::new(move |e| held.lock().unwrap().push(e))).with_settings(Some(settings));
    let handle = bridge.mint(Open::opened(
        project,
        State::fresh(trust),
        true,
        None,
        false,
    ));
    Served {
        bridge,
        handle,
        events,
        bodies,
        _directory: directory,
    }
}

impl Served {
    /// A `method` call on the bridge, as the window sends it.
    fn call(&mut self, method: &str, params: Value) -> Result<Value, Failure> {
        let request = Request {
            id: 5,
            method: method.to_string(),
            params,
        };
        self.bridge.dispatch(&request)
    }

    /// The numbers of the loops the chat holds, in the order `loops.list` gives them.
    fn loop_numbers(&mut self) -> Vec<u64> {
        let handle = self.handle.clone();
        let listed = self.call("loops.list", json!({"session": handle})).unwrap();
        listed["loops"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["number"].as_u64().unwrap())
            .collect()
    }

    /// `/goal <argument>` typed in the chat.
    fn goal(&mut self, argument: &str) -> Value {
        let handle = self.handle.clone();
        goal(&mut self.bridge, &handle, argument)
    }

    /// Send `prompt` as the person, once the chat is free for it.
    fn send(&mut self, prompt: &str) {
        let line = json!({"id": 1, "method": "turn.send", "params":
            crate::message_ids::with_fresh(json!({"session": self.handle, "prompt": prompt}))})
        .to_string();
        let request = Request::parse(&line).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            match self.bridge.dispatch(&request) {
                Err(failure)
                    if failure.code == ErrorCode::TurnInFlight
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(20));
                }
                other => {
                    let sent = other.map_err(|failure| failure.message);
                    assert!(sent.is_ok(), "turn.send: {sent:?}");
                    return;
                }
            }
        }
    }

    /// Wait until `count` turns have ended and the last has let go of the chat's state, and
    /// answer the name of the event the last one ended with. The bound only stops a turn that
    /// never ends: a turn that runs a confined program can take over half a minute on a busy
    /// machine.
    fn ended(&self, count: usize) -> String {
        let deadline = std::time::Instant::now() + Duration::from_secs(120);
        let ends = || {
            self.events
                .lock()
                .unwrap()
                .iter()
                .filter(|e| e.name == "turn.done" || e.name == "turn.error")
                .map(|e| e.name.to_string())
                .collect::<Vec<_>>()
        };
        while ends().len() < count && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let state = Arc::clone(&self.bridge.open.get(&self.handle).unwrap().state);
        while state.try_lock().is_err() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let ends = ends();
        assert_eq!(ends.len(), count, "{ends:?}");
        ends.last().cloned().unwrap()
    }

    /// Answer the `count`th question to run a line with an approval, once the turn has asked it.
    /// The turn waits for the answer, so nothing else ends it.
    #[cfg_attr(
        not(unix),
        allow(dead_code, reason = "only a test with a shell stub asks for it")
    )]
    fn approve_the_run(&mut self, count: usize) {
        let deadline = std::time::Instant::now() + Duration::from_secs(120);
        let asked = |chat: &Self| {
            chat.events
                .lock()
                .unwrap()
                .iter()
                .filter(|e| e.name == "run.request")
                .map(|e| e.data["request"].clone())
                .collect::<Vec<_>>()
        };
        while asked(self).len() < count && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let asked = asked(self);
        assert_eq!(asked.len(), count, "the run was not asked about: {asked:?}");
        let session = self.handle.clone();
        self.call(
            "run.reply",
            json!({"session": session, "request": asked[count - 1], "decision": "approve"}),
        )
        .unwrap();
    }

    /// `session.goal.continue`, as the window sends it once a turn has ended.
    fn proceed(&mut self) -> Value {
        let request = Request::parse(
            &json!({"id": 3, "method": "session.goal.continue", "params": {
                "session": self.handle
            }})
            .to_string(),
        )
        .unwrap();
        let answer = self
            .bridge
            .dispatch(&request)
            .map_err(|failure| failure.message);
        assert!(answer.is_ok(), "session.goal.continue: {answer:?}");
        answer.unwrap_or_default()
    }

    /// The events sent so far with this name.
    fn named(&self, name: &str) -> Vec<Event> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.name == name)
            .cloned()
            .collect()
    }

    /// Wait until the check out to the judge has been settled, and answer the `goal.judged`
    /// events sent so far.
    fn settled(&self) -> Vec<Event> {
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while self.slot().is_judging() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!self.slot().is_judging(), "the check never ended");
        self.named("goal.judged")
    }

    /// The chat's goal slot.
    fn slot(&self) -> MutexGuard<'_, crate::goal::GoalSlot> {
        self.bridge
            .open
            .get(&self.handle)
            .unwrap()
            .goal
            .lock()
            .unwrap()
    }
}

/// DELEGATE-41: a desktop turn checkpoints a running task before committing its messages.
/// Losing the handle on return would leave that record unfinished and save under another id.
#[test]
fn a_swarm_turn_checkpoints_and_then_saves_and_reuses_the_same_record() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut chat = served(Answers::Done);
    let settings = chat.bridge.settings.as_ref().unwrap();
    let mut config: Value = serde_json::from_slice(&std::fs::read(settings).unwrap()).unwrap();
    config["swarm"] = json!(true);
    std::fs::write(settings, config.to_string()).unwrap();

    let open = &chat.bridge.open[&chat.handle];
    let project = open.project.clone();
    let state = Arc::clone(&open.state);
    let id = {
        let mut state = state.lock().unwrap();
        let mut saved = state.conversation.snapshot();
        saved.board.push(
            serde_json::from_value(json!({
                "id": "check", "kind": "reader", "title": "Check", "instruction": "Report back",
                "status": "waiting"
            }))
            .unwrap(),
        );
        state.conversation = bravebot_agent::Conversation::restored(saved);
        state.handle_or_begin(&project).id().to_string()
    };
    // The listener runs on the worker before it can finish the turn.
    let events = chat.bridge.emitter.clone();
    let (send, checkpoints) = mpsc::channel();
    let root = project.clone();
    let record = id.clone();
    chat.bridge.emitter = Emitter::new(Box::new(move |event| {
        if event.name == "board" {
            send.send(bravebot_session::sessions::load(&root, &record))
                .unwrap();
        }
        events.send(event);
    }));

    chat.send("finish the task");
    assert_eq!(chat.ended(1), "turn.done");
    let running = checkpoints.try_recv().unwrap().unwrap();
    assert_eq!(running.turns, 0);
    assert!(running.conversation.messages.is_empty());
    assert_eq!(running.conversation.board[0].id, "check");
    assert_eq!(running.conversation.board[0].status, "running");
    let first = bravebot_session::sessions::load(&project, &id).unwrap();
    assert_eq!(first.turns, 1);
    assert!(!first.conversation.messages.is_empty());
    assert_eq!(first.conversation.board[0].status, "finished");

    chat.send("what happened?");
    assert_eq!(chat.ended(2), "turn.done");
    assert_eq!(state.lock().unwrap().handle.as_ref().unwrap().id(), id);
    let second = bravebot_session::sessions::load(&project, &id).unwrap();
    assert_eq!(second.turns, 2);
    assert!(second.conversation.messages.len() > first.conversation.messages.len());
    assert_eq!(second.conversation.board, first.conversation.board);
}

/// GOAL-14: a turn under a goal in force tells the planner the condition, and a turn while the
/// goal is paused does not. A turn that ended normally under the goal makes the check due, and
/// one under a paused goal does not. The regression it rejects: a desktop turn that never hears
/// what it works towards, or a paused goal that keeps steering the planner.
#[test]
fn a_turn_under_a_goal_is_told_the_condition_and_a_paused_goals_is_not() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let condition = "the-desktop-goal-condition-told-to-the-planner";
    let mut chat = served(Answers::Done);
    chat.goal(condition);

    chat.send("work on it");
    assert_eq!(chat.ended(1), "turn.done");
    let bodies = chat.bodies.lock().unwrap().clone();
    assert_eq!(bodies.len(), 1);
    assert!(bodies[0].contains(condition), "{}", bodies[0]);
    {
        let slot = chat.slot();
        assert!(slot.due);
        assert!(slot.running.is_some());
    }

    chat.goal("pause");
    chat.send("more");
    assert_eq!(chat.ended(2), "turn.done");
    let bodies = chat.bodies.lock().unwrap().clone();
    assert_eq!(bodies.len(), 2);
    assert!(!bodies[1].contains(condition), "{}", bodies[1]);
    let slot = chat.slot();
    assert!(!slot.due);
    assert!(slot.running.as_ref().is_some_and(|r| r.is_paused()));
}

/// GOAL-10: a turn that fails is not judged. It leaves the check undue and the goal set. The
/// regression it rejects: a failed turn sent to the judge, or the goal dropped with it.
#[test]
fn a_failed_turn_leaves_the_check_undue_and_the_goal_set() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut chat = served(Answers::Refuse);
    chat.goal("a.txt says two");

    chat.send("work on it");
    assert_eq!(chat.ended(1), "turn.error");
    let slot = chat.slot();
    assert!(!slot.due);
    assert!(slot.running.is_some());
}

/// GOAL-10: a turn the person stopped is not judged. It leaves the check undue and the goal set.
/// The regression it rejects: a stopped turn whose end makes the check due.
#[test]
fn a_stopped_turn_leaves_the_check_undue_and_the_goal_set() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut chat = served(Answers::Slowly);
    chat.goal("a.txt says two");

    chat.send("work on it");
    let cancel = Request::parse(
        &json!({"id": 2, "method": "turn.cancel", "params": {"session": chat.handle}}).to_string(),
    )
    .unwrap();
    chat.bridge.dispatch(&cancel).unwrap();
    chat.ended(1);
    let slot = chat.slot();
    assert!(!slot.due);
    assert!(slot.running.is_some());
}

/// GOAL-11, GOAL-20: a turn under a goal is refused a watch, as the terminal's is, and the slot
/// counts the tool call the turn made. The regression it rejects: a desktop turn under a goal
/// arming a watch that fires turns of its own, or a call count that never reaches the check.
#[test]
fn a_turn_under_a_goal_arms_no_watch_and_its_calls_are_counted() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut chat = served(Answers::Watch);
    chat.goal("a.txt says two");

    chat.send("watch a.txt");
    assert_eq!(chat.ended(1), "turn.done");
    let bodies = chat.bodies.lock().unwrap().clone();
    assert_eq!(bodies.len(), 3, "{bodies:?}");
    assert!(
        bodies[2].contains("working towards a goal"),
        "{}",
        bodies[2]
    );
    let open = chat.bridge.open.get(&chat.handle).unwrap();
    assert!(open.watches.lock().unwrap().is_empty());
    let slot = chat.slot();
    assert_eq!(slot.calls, 2);
    assert!(slot.due);
}

/// BG-2, GOAL-11: `/bg` is refused while a goal is set, paused or not, since the background
/// session would not carry the goal on. The regression it rejects: a chat handed over with its
/// goal dropped on the way.
#[test]
fn a_chat_with_a_goal_is_not_handed_to_the_background() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, handle, _events) = a_chat(directory.path());
    let background = |bridge: &mut Bridge| {
        let request = Request::parse(
            &json!({"id": 1, "method": "session.background", "params": {"session": handle}})
                .to_string(),
        )
        .unwrap();
        bridge.dispatch(&request).unwrap_err().message
    };
    let without = background(&mut bridge);
    assert!(!without.contains("goal"), "{without}");

    goal(&mut bridge, &handle, "a.txt exists");
    let refused = background(&mut bridge);
    assert!(refused.contains("clear its goal"), "{refused}");
    goal(&mut bridge, &handle, "pause");
    let refused = background(&mut bridge);
    assert!(refused.contains("clear its goal"), "{refused}");
}

/// OPEN-1, GOAL-20: a goal that stopped after rounds with no tool call, and is still set, is an
/// open loop of the chat's. The regression it rejects: a stalled desktop goal never counted.
#[test]
fn a_stalled_goal_is_an_open_loop() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let (mut bridge, handle, _events) = a_chat(&root);
    goal(&mut bridge, &handle, "a.txt exists");
    let open = bridge.open.get(&handle).unwrap();
    assert!(!goal_stalled(open));
    {
        let mut slot = open.goal.lock().unwrap();
        for _ in 0..bravebot_agent::goal::MAX_IDLE_ROUNDS {
            bravebot_agent::goal::settle(
                &mut slot.running,
                Ok(bravebot_agent::goal::Verdict::NotMet {
                    reason: "not yet".into(),
                }),
                0,
            );
        }
        assert!(slot.stalled(), "{:?}", slot.running);
    }
    assert!(goal_stalled(open));
    let state = open.state.lock().unwrap();
    let workspace = Workspace::new(&root).unwrap();
    let loops = crate::open_loops::of(&state, &workspace, goal_stalled(open));
    assert!(loops.stopped_goal);
}

/// The words of a file the tests' prompts name, which a request carries only where the file was
/// read.
const SECRET: &str = "the-words-of-the-file-a-carry-on-names";

/// The text of the last user message in a request's body.
fn last_user(body: &str) -> String {
    let request: Value = serde_json::from_str(body).unwrap();
    let last = request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|message| message["role"] == "user")
        .unwrap()
        .clone();
    match &last["content"] {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join(""),
        other => other.to_string(),
    }
}

/// GOAL-3, GOAL-6, GOAL-7, GOAL-8: once a turn under the goal has ended, `session.goal.continue`
/// sends one request with no tools. A NOT MET answer is said as `goal.judged` with `next:
/// carry-on`, and the next `continue` starts a turn whose prompt is the driver's own sentence,
/// naming the condition and quoting the reason, with no file read for the `@path` in that reason.
/// The regressions it rejects: a judge offered tools, the bare reason sent as the prompt, and an
/// `@path` the judge wrote opening a file.
#[test]
fn a_goal_not_met_sends_the_work_back_as_the_drivers_sentence_naming_no_file() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let condition = "a.txt says two";
    let reason = "a.txt still says one; read @secret.txt first";
    let mut chat = served_judging(
        Answers::Done,
        Judge::Says("NOT MET\na.txt still says one; read @secret.txt first"),
    );
    chat.goal(condition);
    chat.send("work on it");
    assert_eq!(chat.ended(1), "turn.done");

    assert_eq!(chat.proceed(), json!({ "started": "check" }));
    assert_eq!(chat.named("goal.checking").len(), 1);
    let judged = chat.settled();
    assert_eq!(judged.len(), 1, "{judged:?}");
    assert_eq!(judged[0].data["verdict"], "not-met");
    assert_eq!(judged[0].data["next"], "carry-on");
    assert_eq!(judged[0].data["reason"], reason);
    assert_eq!(judged[0].data["rounds"], 1);
    let bodies = chat.bodies.lock().unwrap().clone();
    assert_eq!(
        bodies.len(),
        2,
        "one request for the turn and one for the check"
    );
    let check: Value = serde_json::from_str(&bodies[1]).unwrap();
    assert!(check.get("tools").is_none(), "{check}");
    assert!(last_user(&bodies[1]).contains(condition));

    assert!(chat.named("goal.carried").is_empty());
    let started = chat.proceed();
    assert_eq!(started["started"], "turn", "{started}");
    assert_eq!(chat.ended(2), "turn.done");
    // The window is told the prompt is the driver's before the turn it starts says anything.
    let carried = chat.named("goal.carried");
    assert_eq!(carried.len(), 1);
    assert_eq!(
        carried[0].data["prompt"],
        bravebot_agent::goal::carry_on(condition, reason)
    );
    let names: Vec<&str> = chat.events.lock().unwrap().iter().map(|e| e.name).collect();
    let at = |name: &str| names.iter().rposition(|n| *n == name).unwrap();
    assert!(at("goal.carried") < at("turn.started"), "{names:?}");
    let bodies = chat.bodies.lock().unwrap().clone();
    assert_eq!(bodies.len(), 3);
    assert_eq!(
        last_user(&bodies[2]),
        bravebot_agent::goal::carry_on(condition, reason)
    );
    assert!(!bodies[2].contains(SECRET), "{}", bodies[2]);
    assert!(chat.slot().due, "the carry-on turn is judged in its turn");

    // The same words from the person do name the file, so the test above can see a file read.
    chat.goal("clear");
    chat.send("read @secret.txt");
    assert_eq!(chat.ended(3), "turn.done");
    let bodies = chat.bodies.lock().unwrap().clone();
    assert!(bodies[3].contains(SECRET), "{}", bodies[3]);
}

/// GOAL-6: a MET answer ends the goal, says so, and leaves nothing for the next `continue`. The
/// regression it rejects: a goal that carries on after it was met.
#[test]
fn a_goal_that_is_met_ends() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut chat = served_judging(Answers::Done, Judge::Says("MET\na.txt says two"));
    chat.goal("a.txt says two");
    chat.send("work on it");
    chat.ended(1);

    assert_eq!(chat.proceed(), json!({ "started": "check" }));
    let judged = chat.settled();
    assert_eq!(judged.len(), 1);
    assert_eq!(judged[0].data["verdict"], "met");
    assert_eq!(judged[0].data["next"], "ended");
    assert_eq!(judged[0].data["goal"], Value::Null);
    // The turn and the check, at the 11 tokens the service reports for each.
    assert_eq!(judged[0].data["spentTokens"], 22);
    let line = judged[0].data["line"].as_str().unwrap();
    assert!(line.contains("22 tokens"), "{line}");
    assert!(chat.slot().running.is_none());
    let changed = chat.named("goal.changed");
    assert_eq!(changed.last().unwrap().data["goal"], Value::Null);
    assert_eq!(chat.proceed(), json!({ "started": false }));
    assert_eq!(chat.bodies.lock().unwrap().len(), 2);
}

/// GOAL-10: `turn.cancel` while the check is out stops the request and takes the goal off, and
/// no `goal.judged` follows. While the check is out no turn starts. The regressions it rejects: a
/// stop that leaves the goal armed, and a verdict reported about a goal already taken off.
#[test]
fn a_stop_during_the_check_takes_the_goal_off_and_no_verdict_follows() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut chat = served_judging(Answers::Done, Judge::Slowly);
    chat.goal("a.txt says two");
    chat.send("work on it");
    chat.ended(1);

    assert_eq!(chat.proceed(), json!({ "started": "check" }));
    let refused = Request::parse(
        &json!({"id": 4, "method": "turn.send", "params":
            crate::message_ids::with_fresh(json!({"session": chat.handle, "prompt": "more"}))})
        .to_string(),
    )
    .unwrap();
    let failure = chat.bridge.dispatch(&refused).unwrap_err();
    assert_eq!(failure.code, ErrorCode::TurnInFlight);

    let cancel = Request::parse(
        &json!({"id": 2, "method": "turn.cancel", "params": {"session": chat.handle}}).to_string(),
    )
    .unwrap();
    chat.bridge.dispatch(&cancel).unwrap();
    assert!(chat.slot().running.is_none());
    assert_eq!(
        chat.named("goal.changed").last().unwrap().data["goal"],
        Value::Null
    );
    assert!(chat.settled().is_empty());
    // The service answers MET after its delay, on the check's worker, which is the only place a
    // `goal.judged` is sent from. Once that worker has ended, nothing has come of it.
    assert!(
        chat.bridge.workers[&chat.handle].wait_idle(Duration::from_secs(30)),
        "the check's worker never ended"
    );
    assert!(chat.named("goal.judged").is_empty());
    assert_eq!(chat.proceed(), json!({ "started": false }));
}

/// GOAL-9: the work goes back ten times, and the eleventh NOT MET ends the goal as spent, keeping
/// the reason and saying it on the notice's last line. Each turn makes a tool call, so no stall
/// comes first (GOAL-20). The regressions it rejects: a desktop goal that sends the work back
/// without bound, and one that gives up without saying what was missing.
#[test]
fn the_eleventh_not_met_ends_the_goal_as_spent() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut chat = served_judging(Answers::Watch, Judge::Says("NOT MET\nstill one"));
    chat.goal("a.txt says two");
    chat.send("work on it");
    for round in 1..=bravebot_agent::goal::MAX_ROUNDS + 1 {
        assert_eq!(chat.ended(round), "turn.done");
        assert_eq!(
            chat.proceed(),
            json!({ "started": "check" }),
            "round {round}"
        );
        let judged = chat.settled();
        assert_eq!(judged.len(), round);
        let last = &judged[round - 1].data;
        if round <= bravebot_agent::goal::MAX_ROUNDS {
            assert_eq!(last["next"], "carry-on", "round {round}: {last}");
            assert_eq!(chat.proceed()["started"], "turn");
        } else {
            assert_eq!(last["outcome"], "spent", "{last}");
            assert_eq!(last["next"], "ended");
            assert_eq!(last["reason"], "still one");
            assert_eq!(last["rounds"], bravebot_agent::goal::MAX_ROUNDS);
            assert_eq!(
                last["line"].as_str().unwrap().lines().last(),
                Some(&*t!(desktop_goal_last_check, reason = "still one")),
                "{last}"
            );
        }
    }
    assert!(chat.slot().running.is_none());
    assert_eq!(chat.proceed(), json!({ "started": false }));
}

/// SCHED-6: a line the person sends while the chat works towards a goal, or holds a standing
/// watch, is told that the goal or the watch starts the next turn, and not that nothing will ask
/// again. A line under a paused goal and the goal's own carry-on are told nothing will ask again.
/// None of them is offered `schedule_next`, since the wait would be dropped. A line under no goal
/// or watch arranges its own later look, which starts a loop over it (LOOP-14). The regression it
/// rejects: a desktop turn under a live goal or watch telling the person no later look is coming
/// while the goal or the watch is about to start one.
#[test]
fn a_line_typed_under_a_goal_or_a_watch_is_told_which_one_takes_the_next_look() {
    const NOTHING: &str = "Nothing asks about this line again";
    const ARRANGES: &str = "The next look is yours to arrange";
    const GOAL: &str = "This session's goal sends the work back";
    const WATCH: &str = "This session's standing watches start a turn";
    if !test_profile::in_isolated_profile() {
        return;
    }
    let told = |body: &str, expected: &str, case: &str| {
        for said in [NOTHING, ARRANGES, GOAL, WATCH] {
            assert_eq!(
                body.contains(said),
                said == expected,
                "{case}: the request says {said:?} is {}: {body}",
                body.contains(said)
            );
        }
        // The tool table, not the descriptions: `watch_file`'s description names `schedule_next`
        // wherever `watch_file` is offered. A turn that may arrange a look holds `schedule_next`
        // back and lists it under `load_tool`; the others neither offer nor list it.
        assert!(
            !body.contains(r#""name":"schedule_next""#),
            "{case}: schedule_next is offered in full: {body}"
        );
        let listed = body
            .split_once("Tools of this program: ")
            .and_then(|(_, after)| after.split_once('.'))
            .is_some_and(|(list, _)| list.split(", ").any(|name| name == "schedule_next"));
        assert_eq!(listed, expected == ARRANGES, "{case}: {body}");
        assert!(body.contains(r#""name":"read_file""#), "{case}: {body}");
    };

    let mut chat = served_judging(Answers::Done, Judge::Says("NOT MET\nnot yet"));
    chat.send("tell me when the CI check changes");
    chat.ended(1);
    chat.goal("a.txt says two");
    chat.send("tell me when the CI check changes");
    chat.ended(2);
    assert_eq!(chat.proceed(), json!({ "started": "check" }));
    chat.settled();
    assert_eq!(chat.proceed()["started"], "turn");
    chat.ended(3);
    chat.goal("pause");
    chat.send("tell me when the CI check changes");
    chat.ended(4);
    let bodies = chat.bodies.lock().unwrap().clone();
    assert_eq!(bodies.len(), 5, "three typed turns, a check and a carry-on");
    told(&bodies[0], ARRANGES, "no goal or watch");
    told(&bodies[1], GOAL, "typed under a goal");
    told(&bodies[3], NOTHING, "the goal's carry-on");
    told(&bodies[4], NOTHING, "typed under a paused goal");

    let mut chat = served(Answers::Done);
    {
        let open = chat.bridge.open.get(&chat.handle).unwrap();
        let workspace = Workspace::new(open.project.clone()).unwrap();
        let looked = workspace.look("a.txt", workspace.root());
        open.watches
            .lock()
            .unwrap()
            .arm(
                "a.txt".into(),
                workspace.root().to_path_buf(),
                bravebot_agent::watch::BY_THE_PERSON,
                looked,
                std::time::Instant::now(),
            )
            .unwrap();
    }
    chat.send("tell me when the CI check changes");
    chat.ended(1);
    let bodies = chat.bodies.lock().unwrap().clone();
    told(&bodies[0], WATCH, "typed under a watch");
}

/// A prompt the person sends after a turn ends goes before the goal's check: it clears the check
/// that was due, and its own end makes the check due again. The regression it rejects: a judge
/// asked about an exchange missing what the person said next.
#[test]
fn a_prompt_the_person_sends_goes_before_the_check() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut chat = served_judging(Answers::Done, Judge::Says("MET"));
    chat.goal("a.txt says two");
    chat.send("work on it");
    chat.ended(1);
    chat.send("and then this");
    assert_eq!(chat.ended(2), "turn.done");
    assert_eq!(
        chat.bodies.lock().unwrap().len(),
        2,
        "no check went out between the turns"
    );
    assert_eq!(chat.proceed(), json!({ "started": "check" }));
    chat.settled();
    let bodies = chat.bodies.lock().unwrap().clone();
    assert!(bodies[2].contains("and then this"));
}

/// TOOL-8: a tool the planner loads in one desktop turn is offered in full from the first request of
/// the next turn. The first turn loads `repo_map`, so its first request is the control that the tool
/// is held back, and its second request is the control that a load offers it. The next turn's first
/// request offers it only if the turn handed its loaded tools to the chat's record and the next turn
/// was begun from the record.
///
/// Rejects: a turn that does not keep the tools it loaded (the `keep_the_loaded_tools_of` call after
/// the turn), and a turn that does not begin with the tools the record holds (the
/// `with_loaded_tools` call before it).
#[test]
fn a_tool_loaded_in_one_desktop_turn_is_offered_in_full_from_the_first_request_of_the_next() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut chat = served(Answers::Load);
    chat.send("map the code");
    chat.ended(1);
    chat.send("and again");
    chat.ended(2);
    let bodies = chat.bodies.lock().unwrap().clone();
    assert_eq!(bodies.len(), 4, "two requests for each of two turns");
    let offers = |at: usize| {
        let request: Value = serde_json::from_str(&bodies[at]).unwrap();
        request["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["function"]["name"] == "repo_map")
    };
    assert!(
        !offers(0),
        "the control: the first request offered repo_map before it was loaded"
    );
    assert!(
        offers(1),
        "the control: the request after the load did not offer repo_map"
    );
    assert!(
        offers(2),
        "the next turn's first request did not offer the tool the first turn loaded"
    );
}

/// PANEL-18: a pull request a command creates in one desktop turn is linked by a later turn's
/// command that names it. The first turn runs a stubbed `gh pr create` and the second runs
/// `gh pr view 4376`, so the record holds the pull request's link only if the first turn handed its
/// wait to the chat's record (the `keep_the_awaited_link_of` call after the turn) and the second
/// turn was begun from the record (the `with_awaited_link` call before it).
///
/// Rejects: a turn that does not keep the wait it ended with, and a turn that does not begin with
/// the wait the record holds. Either leaves the record with no link after the second turn.
#[cfg(unix)]
#[test]
fn a_pull_request_created_in_one_desktop_turn_is_linked_by_a_command_of_the_next() {
    use std::os::unix::fs::PermissionsExt;

    if !test_profile::in_isolated_profile() {
        return;
    }
    // The stub runs confined, as every program of a window's turn does, so the test needs a
    // machine that can confine one (the same check `tests/permission_mode.rs` makes).
    if bravebot_sandbox::base::Prelude::current().is_none()
        || !bravebot_sandbox::confinement_works_here()
    {
        return;
    }
    let mut chat = served(Answers::Link);
    let project = chat.bridge.open.get(&chat.handle).unwrap().project.clone();
    let stub = project.join("gh");
    std::fs::write(&stub, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    // The chat stays in ask mode and the test approves each run. In bypass mode the macOS runner
    // refused the stub's profile (`sandbox-exec: data object length 93424 exceeds maximum
    // (65535)`), so the stub never ran.
    let link = |chat: &Served| {
        let state = Arc::clone(&chat.bridge.open.get(&chat.handle).unwrap().state);
        let state = state.lock().unwrap();
        let stored = state.handle.as_ref()?;
        Some((
            stored.awaited_link(),
            stored
                .link(bravebot_session::sessions::Link::PullRequest)
                .map(str::to_string),
        ))
    };

    chat.send("open a pull request");
    chat.approve_the_run(1);
    chat.ended(1);
    let after_the_first = link(&chat);
    assert_eq!(
        after_the_first,
        Some((Some(bravebot_agent::links::LinkKind::PullRequest), None)),
        "the control: the first turn did not end waiting for the pull request it created; the \
         events: {:?}",
        chat.events
            .lock()
            .unwrap()
            .iter()
            .map(|event| (
                event.name,
                event.data.to_string().chars().take(300).collect::<String>()
            ))
            .collect::<Vec<_>>()
    );

    chat.send("look at it");
    chat.approve_the_run(2);
    chat.ended(2);
    assert_eq!(
        link(&chat),
        Some((
            None,
            Some("https://github.com/brave/bravebot/pull/4376".to_string())
        )),
        "the second turn's command did not link the pull request the first created"
    );
}

/// A `/loop` typed in the chat, as the window sends it.
fn typed_loop(chat: &mut Served, argument: &str) -> Value {
    let session = chat.handle.clone();
    chat.call(
        "loop.command",
        json!({"session": session, "argument": argument}),
    )
    .unwrap()
}

/// A `/after` typed in the chat, as the window sends it.
fn typed_after(chat: &mut Served, argument: &str) -> Value {
    let session = chat.handle.clone();
    chat.call(
        "after.command",
        json!({"session": session, "argument": argument}),
    )
    .unwrap()
}

/// GOAL-11, LOOP-11: setting a goal ends every loop the chat holds, says each ended with its
/// number and the reason `goal`, says so in its answer, and leaves nothing for the loop clock to
/// send. A bare `/goal`, `/goal pause` and `/goal clear` end none, and a goal set where no loop is
/// live does not say loops were stopped. The regressions it rejects: a goal set beside loops that
/// go on sending their tick and the goal's carry-on, a goal that ends the loops silently, one that
/// ends them on any `/goal` word, and an answer that always says loops were stopped.
#[test]
fn setting_a_goal_ends_every_loop_and_says_so() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut chat = served(Answers::Done);
    for (turns, line) in ["5m one", "5m two"].iter().enumerate() {
        assert_eq!(typed_loop(&mut chat, line)["refused"], false);
        chat.ended(turns + 1);
    }
    assert_eq!(chat.loop_numbers(), [1, 2]);

    // None of these ends a loop: no goal is set yet, and a pause or a clear of nothing sets none.
    for argument in ["", "pause", "resume", "clear"] {
        chat.goal(argument);
    }
    assert_eq!(chat.loop_numbers(), [1, 2]);
    assert!(chat.named("loop.ended").is_empty());

    let answer = chat.goal("a.txt says two");

    assert!(chat.loop_numbers().is_empty());
    let ended: Vec<Value> = chat
        .named("loop.ended")
        .into_iter()
        .map(|event| event.data)
        .collect();
    assert_eq!(
        ended,
        [
            json!({"number": 1, "reason": "goal"}),
            json!({"number": 2, "reason": "goal"})
        ]
    );
    let lines = answer["lines"].as_array().unwrap();
    assert!(
        lines.contains(&json!(t!(desktop_goal_replaces_loops).to_string())),
        "{answer}"
    );
    assert_eq!(answer["goal"]["condition"], "a.txt says two");
    // Past every interval, nothing is due and nothing is sent.
    let ticks = chat.named("loop.tick").len();
    chat.bridge
        .poll_loops_at(std::time::Instant::now() + Duration::from_secs(3_600));
    assert_eq!(chat.named("loop.tick").len(), ticks);

    // A goal that replaces a goal, with no loop live, says nothing of loops.
    let again = chat.goal("a.txt says three");
    assert!(
        !again["lines"]
            .as_array()
            .unwrap()
            .contains(&json!(t!(desktop_goal_replaces_loops).to_string())),
        "{again}"
    );
    assert_eq!(chat.named("loop.ended").len(), 2);
}

/// GOAL-11: a person's `/loop` takes a goal off, paused or not, says so, sends `goal.changed` with
/// a null goal, and the loop's turn is not told of the goal. A `/loop` where no goal is set says
/// nothing of one and sends no `goal.changed`. The regressions it rejects: a loop started beside
/// a goal that goes on judging, a replaced goal that is not announced to the window, and a paused
/// goal left set.
#[test]
fn a_persons_loop_replaces_a_goal_paused_or_not_and_says_so() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    for paused in [false, true] {
        let mut chat = served(Answers::Done);
        let condition = "the-goal-a-loop-replaces";
        chat.goal(condition);
        if paused {
            chat.goal("pause");
        }
        let before = chat.named("goal.changed").len();

        let answer = typed_loop(&mut chat, "5m check the deploy");

        assert_eq!(answer["refused"], false, "{answer}");
        assert_eq!(answer["number"], 1);
        assert_eq!(
            answer["lines"][0],
            t!(desktop_loop_replaces_goal).to_string(),
            "paused: {paused}"
        );
        assert!(chat.slot().running.is_none(), "paused: {paused}");
        let changed = chat.named("goal.changed");
        assert_eq!(changed.len(), before + 1, "paused: {paused}");
        assert_eq!(changed.last().unwrap().data["goal"], Value::Null);
        assert_eq!(chat.ended(1), "turn.done");
        let bodies = chat.bodies.lock().unwrap().clone();
        assert!(!bodies[0].contains(condition), "{}", bodies[0]);
        assert_eq!(chat.proceed(), json!({ "started": false }));

        // With no goal left, another loop says nothing of one.
        let second = typed_loop(&mut chat, "5m another");
        assert_eq!(chat.named("goal.changed").len(), before + 1);
        assert!(
            !second["lines"]
                .as_array()
                .unwrap()
                .contains(&json!(t!(desktop_loop_replaces_goal).to_string())),
            "{second}"
        );
    }
}

/// GOAL-11, LOOP-18: a person's `/after` takes a goal off, paused or not, says so and sends
/// `goal.changed` with a null goal, as `/loop` does. The regressions it rejects: an `/after` line
/// held beside a goal, and a goal replaced without the window being told.
#[test]
fn a_persons_after_replaces_a_goal_paused_or_not_and_says_so() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    for paused in [false, true] {
        let mut chat = served(Answers::Done);
        chat.goal("a.txt says two");
        if paused {
            chat.goal("pause");
        }
        let before = chat.named("goal.changed").len();

        let answer = typed_after(&mut chat, "5m check the deploy");

        assert_eq!(answer["refused"], false, "{answer}");
        assert_eq!(answer["number"], 1);
        assert_eq!(
            answer["lines"][0],
            t!(desktop_loop_replaces_goal).to_string(),
            "paused: {paused}"
        );
        assert!(chat.slot().running.is_none(), "paused: {paused}");
        let changed = chat.named("goal.changed");
        assert_eq!(changed.len(), before + 1, "paused: {paused}");
        assert_eq!(changed.last().unwrap().data["goal"], Value::Null);
        assert_eq!(chat.loop_numbers(), [1]);

        // With no goal left, another line says nothing of one.
        let second = typed_after(&mut chat, "5m another");
        assert_eq!(chat.named("goal.changed").len(), before + 1);
        assert!(
            !second["lines"]
                .as_array()
                .unwrap()
                .contains(&json!(t!(desktop_loop_replaces_goal).to_string())),
            "{second}"
        );
    }
}

/// GOAL-11: a `/loop` or `/after` that is refused leaves the goal as it was, and the goal is cleared
/// only where the loop starts. The refusals: an argument with nothing to send, a session that
/// could not start a turn, a turn in flight, and five loops already held. The regression it
/// rejects: a command that takes the goal off before it knows whether it starts anything.
#[test]
fn a_refused_loop_or_after_leaves_the_goal_as_it_was() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let condition = "the-goal-a-refusal-leaves";
    let holds = |chat: &Served| {
        chat.slot()
            .running
            .as_ref()
            .is_some_and(|goal| goal.condition() == condition)
    };
    let mut chat = served(Answers::Done);
    chat.goal(condition);
    let changes = chat.named("goal.changed").len();

    assert_eq!(typed_loop(&mut chat, "5m")["refused"], true);
    assert_eq!(typed_after(&mut chat, "5m")["refused"], true);
    assert_eq!(typed_after(&mut chat, "check the deploy")["refused"], true);
    assert!(holds(&chat));

    // No turn could start, so no loop is recorded.
    let handle = chat.handle.clone();
    chat.bridge.open.get_mut(&handle).unwrap().answered_trust = false;
    let session = chat.handle.clone();
    let failure = chat
        .call(
            "loop.command",
            json!({"session": session, "argument": "5m one"}),
        )
        .unwrap_err();
    assert_ne!(failure.code, ErrorCode::TurnInFlight);
    assert!(holds(&chat));
    chat.bridge.open.get_mut(&handle).unwrap().answered_trust = true;

    // The set is full.
    {
        let open = chat.bridge.open.get(&handle).unwrap();
        let mut loops = open.loops.lock().unwrap();
        for _ in 0..bravebot_agent::repeat::MAX_LIVE {
            loops.start(bravebot_agent::repeat::Running::begin(
                bravebot_agent::repeat::parse("5m held").started().unwrap(),
            ));
        }
    }
    assert_eq!(typed_loop(&mut chat, "5m one more")["refused"], true);
    assert_eq!(typed_after(&mut chat, "5m one more")["refused"], true);
    assert!(holds(&chat));
    assert_eq!(chat.named("goal.changed").len(), changes);

    // A turn is in flight.
    let mut chat = served(Answers::Slowly);
    chat.goal(condition);
    chat.send("work on it");
    let session = chat.handle.clone();
    let failure = chat
        .call(
            "loop.command",
            json!({"session": session, "argument": "5m one"}),
        )
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::TurnInFlight);
    assert!(holds(&chat));
}

/// GOAL-11, GOAL-10: a goal whose check is out to the judge when a person's `/after` replaces it
/// leaves the check out, so the chat takes no turn and the loop clock sends no tick until its
/// worker has settled. The verdict is then neither reported nor acted on, no step is stored, and
/// the loop `/after` started is still live and sends its tick. The regressions it rejects: a
/// replacement that frees the chat while the request is out, a verdict reported for a goal that
/// is gone, and a loop ended or a step stored by the stale verdict.
#[test]
fn a_goal_check_out_when_after_replaces_the_goal_neither_ends_nor_starts_a_loop() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let mut chat = served_judging(Answers::Done, Judge::Slowly);
    chat.goal("a.txt says two");
    chat.send("work on it");
    chat.ended(1);
    assert_eq!(chat.proceed(), json!({ "started": "check" }));
    assert!(chat.slot().is_judging());

    let answer = typed_after(&mut chat, "5m check the deploy");
    assert_eq!(answer["refused"], false, "{answer}");
    assert!(chat.slot().running.is_none());
    assert!(chat.slot().is_judging(), "the replacement freed the chat");
    assert_eq!(chat.loop_numbers(), [1]);

    // Nothing starts while the check is out: not the person's turn, and not the loop's tick.
    let refused = Request::parse(
        &json!({"id": 4, "method": "turn.send", "params":
            crate::message_ids::with_fresh(json!({"session": chat.handle, "prompt": "more"}))})
        .to_string(),
    )
    .unwrap();
    assert_eq!(
        chat.bridge.dispatch(&refused).unwrap_err().code,
        ErrorCode::TurnInFlight
    );
    chat.bridge
        .poll_loops_at(std::time::Instant::now() + Duration::from_secs(3_600));
    assert!(chat.named("loop.tick").is_empty());

    // The verdict, MET, arrives for a goal that is gone.
    assert!(chat.settled().is_empty());
    assert!(
        chat.bridge.workers[&chat.handle].wait_idle(Duration::from_secs(30)),
        "the check's worker never ended"
    );
    assert!(chat.named("goal.judged").is_empty());
    assert!(chat.named("loop.ended").is_empty());
    {
        let slot = chat.slot();
        assert!(slot.running.is_none());
        assert!(!slot.due);
        assert!(slot.carry_on.is_none());
    }
    assert_eq!(chat.proceed(), json!({ "started": false }));
    assert_eq!(chat.loop_numbers(), [1]);

    // The loop goes on and sends its tick.
    chat.bridge
        .poll_loops_at(std::time::Instant::now() + Duration::from_secs(3_600));
    assert_eq!(chat.named("loop.tick").len(), 1);
    chat.ended(2);
}

/// GOAL-11, LOOP-14: a turn under a goal, paused or not, starts no loop, whether the goal was set
/// before the turn or while it ran. A typed turn with no goal that asks to look again starts one,
/// which shows the scripted planner does ask. The regressions it rejects: a loop started under
/// the goal, and a turn's end that reads the goal as it stood when the turn began.
#[test]
fn a_turn_under_a_goal_starts_no_loop_even_when_the_goal_was_set_while_it_ran() {
    const LINE: &str = "tell me when the CI check changes";
    if !test_profile::in_isolated_profile() {
        return;
    }

    let mut control = served(Answers::Look);
    control.send(LINE);
    control.ended(1);
    assert_eq!(control.loop_numbers(), [1]);
    assert_eq!(control.named("loop.armed").len(), 1);

    for paused in [false, true] {
        // Set before the turn.
        let mut chat = served(Answers::Look);
        chat.goal("a.txt says two");
        if paused {
            chat.goal("pause");
        }
        chat.send(LINE);
        chat.ended(1);
        assert!(
            chat.loop_numbers().is_empty(),
            "set before, paused: {paused}"
        );
        assert!(chat.named("loop.armed").is_empty());
        assert!(chat.slot().running.is_some());

        // Set while the turn runs, which was offered a later look when it began.
        let mut chat = served(Answers::LookSlowly);
        chat.send(LINE);
        chat.goal("a.txt says two");
        assert!(
            chat.named("turn.done").is_empty(),
            "the turn ended before the goal was set, so the goal was not set while it ran"
        );
        if paused {
            chat.goal("pause");
        }
        chat.ended(1);
        assert!(
            chat.loop_numbers().is_empty(),
            "set during, paused: {paused}"
        );
        assert!(chat.named("loop.armed").is_empty());
        assert!(chat.slot().running.is_some());
    }
}

/// A slot whose goal was set with 100 tokens on the chat, and has been sent back `sent_back` times
/// by turns that made a tool call.
fn a_slot(sent_back: usize) -> crate::goal::GoalSlot {
    let mut running = bravebot_agent::goal::Running::begin("a.txt says two".into(), 100, false);
    for _ in 0..sent_back {
        running.not_met("earlier".into(), 1);
    }
    crate::goal::GoalSlot {
        running: Some(running),
        ..Default::default()
    }
}

/// The `goal.judged` data of a check that came back `seconds` after the goal in `slot` was set,
/// with `tokens` on the chat.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn judged_in(
    slot: &mut crate::goal::GoalSlot,
    judged: Result<bravebot_agent::goal::Verdict, String>,
    seconds: u64,
    tokens: u64,
) -> Value {
    let goal_started = slot.running.as_ref().unwrap().started();
    slot.judging = Some(crate::goal::Judging {
        cancel: Cancel::new(),
        goal_started,
    });
    let now = goal_started + Duration::from_secs(seconds);
    slot.judged(judged, false, tokens, now)
        .expect("a verdict for the goal in force is reported")
}

/// The `line` a fresh goal's check is told with.
fn line_of(
    judged: Result<bravebot_agent::goal::Verdict, String>,
    seconds: u64,
    tokens: u64,
) -> String {
    let data = judged_in(&mut a_slot(0), judged, seconds, tokens);
    data["line"].as_str().unwrap().to_string()
}

fn met(reason: &str) -> Result<bravebot_agent::goal::Verdict, String> {
    Ok(bravebot_agent::goal::Verdict::Met {
        reason: reason.into(),
    })
}

fn not_met(reason: &str) -> Result<bravebot_agent::goal::Verdict, String> {
    Ok(bravebot_agent::goal::Verdict::NotMet {
        reason: reason.into(),
    })
}

/// GOAL-13: a goal that is met, can never be met or runs out of rounds says, under its verdict, how
/// long it was set and what was spent since. The regressions it rejects: no figures, one ending
/// left out, and the chat's whole token total in place of the goal's spend.
#[test]
fn a_goal_that_ends_says_how_long_it_was_set_and_what_was_spent() {
    let usage = t!(
        desktop_goal_usage,
        elapsed = "2m 05s",
        tokens = "4.2k tokens"
    );
    let impossible = Ok(bravebot_agent::goal::Verdict::Impossible {
        reason: "no a.txt".into(),
    });
    for (judged, verdict) in [
        (met("it does"), t!(desktop_goal_met, reason = "it does")),
        (met(""), t!(desktop_goal_met_unsaid).to_string()),
        (impossible, t!(desktop_goal_impossible, reason = "no a.txt")),
    ] {
        assert_eq!(line_of(judged, 125, 4_300), format!("{verdict}\n{usage}"));
    }

    let rounds = bravebot_agent::goal::MAX_ROUNDS;
    let mut slot = a_slot(rounds);
    slot.calls = 1;
    let data = judged_in(&mut slot, not_met(""), 125, 4_300);
    assert_eq!(data["outcome"], "spent", "{data}");
    let verdict = t!(desktop_goal_spent, rounds = rounds);
    assert_eq!(data["line"], format!("{verdict}\n{usage}"));
}

/// GOAL-13: every other outcome says its sentence alone. The regression it rejects: figures under a
/// goal that carries on or is stalled, which is still set, or under a check that gave no verdict.
#[test]
fn a_check_that_does_not_end_the_goal_on_a_verdict_gives_no_figures() {
    use bravebot_agent::goal::Verdict;
    for (judged, expected) in [
        (
            not_met("still one"),
            t!(desktop_goal_not_met, reason = "still one"),
        ),
        (not_met(""), t!(desktop_goal_not_met_unsaid).to_string()),
        (
            Ok(Verdict::Unreadable),
            t!(desktop_goal_unreadable).to_string(),
        ),
        (
            Ok(Verdict::Quarantined),
            t!(desktop_goal_quarantined).to_string(),
        ),
        (
            Err("no answer".to_string()),
            t!(desktop_goal_failed, problem = "no answer"),
        ),
    ] {
        assert_eq!(line_of(judged, 125, 4_300), expected);
    }

    let mut slot = a_slot(0);
    let mut data = Value::Null;
    for _ in 0..=bravebot_agent::goal::MAX_IDLE_ROUNDS {
        data = judged_in(&mut slot, not_met(""), 125, 4_300);
        if data["outcome"] == "stalled" {
            break;
        }
    }
    assert_eq!(data["outcome"], "stalled", "{data}");
    assert_eq!(data["line"], t!(desktop_goal_stalled));
}

/// GOAL-13: the figures read as the terminal's do, at the edges of a minute and of a thousand
/// tokens. The regression it rejects: a unit that changes one too early or one too late.
#[test]
fn the_figures_a_goal_ends_with_change_unit_at_a_minute_and_at_a_thousand_tokens() {
    for (seconds, elapsed) in [(0, "0s"), (59, "59s"), (60, "1m 00s"), (3_725, "62m 05s")] {
        let usage = t!(desktop_goal_usage, elapsed = elapsed, tokens = "0 tokens");
        assert_eq!(
            line_of(met(""), seconds, 100).lines().last(),
            Some(&*usage),
            "{seconds} seconds"
        );
    }
    for (spent, tokens) in [(1, "1 token"), (999, "999 tokens"), (1_000, "1.0k tokens")] {
        let usage = t!(desktop_goal_usage, elapsed = "5s", tokens = tokens);
        assert_eq!(
            line_of(met(""), 5, 100 + spent).lines().last(),
            Some(&*usage),
            "{spent} tokens"
        );
    }
}

/// The lines of the notice for the check that spends a goal, whose reason is `reason`. The checks
/// before it gave another reason.
fn spent_lines(reason: &str) -> Vec<String> {
    let mut slot = a_slot(bravebot_agent::goal::MAX_ROUNDS);
    slot.calls = 1;
    lines_of(&judged_in(&mut slot, not_met(reason), 125, 4_300), "spent")
}

/// The lines of the notice for the check that stalls a goal, whose reason is `reason`. The checks
/// before it gave another reason.
fn stalled_lines(reason: &str) -> Vec<String> {
    let mut slot = a_slot(0);
    for _ in 1..bravebot_agent::goal::MAX_IDLE_ROUNDS {
        judged_in(&mut slot, not_met("earlier"), 125, 4_300);
    }
    lines_of(
        &judged_in(&mut slot, not_met(reason), 125, 4_300),
        "stalled",
    )
}

/// The lines in `data`, which has to be for `outcome`.
fn lines_of(data: &Value, outcome: &str) -> Vec<String> {
    assert_eq!(data["outcome"], outcome, "{data}");
    let line = data["line"].as_str().unwrap();
    line.split('\n').map(str::to_string).collect()
}

/// GOAL-9: a goal that runs out of rounds says its sentence, the figures, then the last check's
/// reason, and stops at the figures where that check gave none. The regressions it rejects: no
/// reason, the reason before the figures, an earlier check's reason, and a line with no reason in
/// it.
#[test]
fn a_spent_goal_says_the_last_reason_after_its_figures() {
    let verdict = t!(
        desktop_goal_spent,
        rounds = bravebot_agent::goal::MAX_ROUNDS
    );
    let usage = t!(
        desktop_goal_usage,
        elapsed = "2m 05s",
        tokens = "4.2k tokens"
    );
    let last = t!(desktop_goal_last_check, reason = "still one");
    assert_eq!(spent_lines("still one"), [&*verdict, &*usage, &*last]);
    assert_eq!(spent_lines(""), [&*verdict, &*usage]);
}

/// GOAL-20: a goal that stalls says its sentence, then the last check's reason, with no figures
/// since it is still set, and the sentence alone where that check gave none. The regressions it
/// rejects: no reason, figures, an earlier check's reason, and a line with no reason in it.
#[test]
fn a_stalled_goal_says_the_last_reason_and_no_figures() {
    let verdict = t!(desktop_goal_stalled).to_string();
    let last = t!(desktop_goal_last_check, reason = "still one").to_string();
    assert_eq!(stalled_lines("still one"), [verdict.clone(), last]);
    assert_eq!(stalled_lines(""), [verdict]);
}

/// GOAL-9, GOAL-20: a control character in the last reason is drawn as a symbol, and the breaks
/// between the lines stay real ones. The regressions it rejects: the joined text cleaned, which
/// draws the breaks as symbols, and a reason that adds a line of its own.
#[test]
fn a_line_break_in_the_last_reason_adds_no_line_to_the_notice() {
    let last = t!(desktop_goal_last_check, reason = "still␊one␛two").to_string();
    let reason = "still\none\u{1b}two";
    for (lines, count) in [(spent_lines(reason), 3), (stalled_lines(reason), 2)] {
        assert_eq!(lines.len(), count, "{lines:?}");
        assert_eq!(lines.last(), Some(&last));
    }
}

/// GOAL-13: a control character in the judge's reason is drawn as a symbol, and the break between
/// the verdict and the figures stays a real one. The regressions it rejects: the joined text
/// cleaned, which draws the break as a symbol, and a reason that adds a line of its own.
#[test]
fn a_reason_with_a_line_break_adds_no_line_to_the_goals_notice() {
    let line = line_of(met("it does\nsay\u{1b}two"), 125, 4_300);
    assert_eq!(
        line.split('\n').collect::<Vec<_>>(),
        [
            t!(desktop_goal_met, reason = "it does␊say␛two"),
            t!(
                desktop_goal_usage,
                elapsed = "2m 05s",
                tokens = "4.2k tokens"
            )
        ]
    );
}
