// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! A plugin's hooks in the sessions a bridge holds (HOOK-11). A desktop session asks about one and
//! runs it after a yes. An editor over ACP and the local host run none, even with a yes saved.
//!
//! Each test installs a real plugin and reads what ran from a log its hook script writes.

#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test fails by panicking at the line that did"
)]

#[allow(
    dead_code,
    reason = "undo_endpoint.rs is shared by several test binaries, and this one does not use LIMIT"
)]
#[path = "../../tui/src/undo_endpoint.rs"]
mod endpoint;
#[path = "../test-support/message_ids.rs"]
mod message_ids;
#[path = "../../session/test-support/profile.rs"]
mod test_profile;

use bravebot_config::hooks_approved;
use bravebot_ui_bridge::allowlist::Answer;
use bravebot_ui_bridge::bridge::Bridge;
use bravebot_ui_bridge::host::{Host, Setup};
use bravebot_ui_bridge::protocol::{ErrorCode, Failure, Request};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(60);

/// Both ends of a session and of a turn.
const EVERY_END: [&str; 4] = [
    "session-started",
    "turn-started",
    "turn-finished",
    "session-ended",
];

fn home() -> PathBuf {
    bravebot_agent::home::directory().expect("the isolated state directory")
}

fn project(name: &str) -> PathBuf {
    let project = test_profile::project(name);
    std::fs::create_dir_all(&project).unwrap();
    std::fs::canonicalize(project).unwrap()
}

/// Install a plugin `demo` with one hook on each of `moments`, which appends `plugin <moment>` to
/// `log`, the file returned.
fn installed(project: &Path, moments: &[&str]) -> PathBuf {
    let log = project.with_extension("log");
    let source = project.with_extension("plugin");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nhooks = \"hooks.json\"\n",
    )
    .unwrap();
    let hooks: Vec<Value> = moments
        .iter()
        .map(|moment| json!({"on": moment, "run": ["${PLUGIN_ROOT}/hook.sh", moment]}))
        .collect();
    std::fs::write(
        source.join("hooks.json"),
        json!({ "hooks": hooks }).to_string(),
    )
    .unwrap();
    let script = source.join("hook.sh");
    std::fs::write(
        &script,
        format!("#!/bin/sh\necho plugin \"$1\" >> '{}'\n", log.display()),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    bravebot_agent::plugins::install(&source, &home()).expect("installed");
    log
}

/// The person's own hook on each of [`EVERY_END`], which appends `own <moment>` to `log`. It shows
/// that the moment was reached where a plugin's hook is expected not to run.
fn declare_own_hooks(log: &Path) {
    let hooks: Vec<Value> = EVERY_END
        .iter()
        .map(|moment| {
            json!({"on": moment, "run": ["/bin/sh", "-c",
                format!("echo own {moment} >> '{}'", log.display())]})
        })
        .collect();
    std::fs::create_dir_all(home()).unwrap();
    std::fs::write(
        bravebot_config::hooks::hooks_file(&home()),
        json!({ "hooks": hooks }).to_string(),
    )
    .unwrap();
}

/// Save a yes for every hook `demo` carries, as an earlier answer in the terminal would have.
fn saved_yes() {
    let tree = bravebot_agent::plugins::read_record(&home(), "demo")
        .expect("a record")
        .digest;
    let hooks = bravebot_agent::plugins::installed_hooks(&home(), "demo")
        .expect("a hooks file")
        .expect("readable");
    for hook in hooks.hooks.declared() {
        let digest = hooks_approved::Digest::of("demo", hook.moment().as_str(), hook.run(), &tree);
        hooks_approved::record(&home(), "demo", &digest).expect("recorded");
    }
}

/// The lines `hooks-approved` holds.
fn saved() -> Vec<String> {
    lines(&hooks_approved::approvals_file(&home()))
}

fn lines(file: &Path) -> Vec<String> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// The settings that point the agent at the scripted model service, beside the project and not in
/// it, so the file grants on every host (PERM-14).
fn settings_for(endpoint: &str, project: &Path) -> PathBuf {
    let settings = project.with_extension("settings.json");
    std::fs::write(
        &settings,
        json!({"model": "hooks-test/test", "provider": {"hooks-test": {
            "options": {"baseURL": endpoint}, "models": {"test": {}}
        }}})
        .to_string(),
    )
    .unwrap();
    settings
}

/// A desktop bridge in this process whose events are kept. `bravebot-rpc` builds one the same way.
struct Window {
    bridge: Bridge,
    events: Arc<Mutex<Vec<Value>>>,
    next: u64,
}

impl Window {
    fn on(endpoint: &str, project: &Path) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let bridge = Bridge::new(Box::new(move |event| {
            sink.lock().unwrap().push(event.to_value());
        }))
        .with_settings(Some(settings_for(endpoint, project)));
        Self {
            bridge,
            events,
            next: 0,
        }
    }

    fn dispatch(&mut self, method: &str, params: &Value) -> Result<Value, Failure> {
        self.next += 1;
        let line = json!({"id": self.next, "method": method, "params": params}).to_string();
        self.bridge
            .dispatch(&Request::parse(&line).expect("a well formed request"))
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        self.dispatch(method, &params)
            .unwrap_or_else(|failure| panic!("{method} was refused: {failure:?}"))
    }

    fn session(&mut self, project: &Path) -> String {
        let opened = self.call("session.new", json!({"directory": project}));
        let session = opened["session"].as_str().expect("a handle").to_string();
        // A yes an earlier session gave is kept, and settles this one without asking.
        if opened["remembered"].is_null() {
            self.call("trust.reply", json!({"session": session, "trusted": true}));
        }
        session
    }

    /// Send one turn, and return how many events came before it. Sent again while the worker that
    /// ended the last turn still holds the session.
    fn send(&mut self, session: &str) -> usize {
        let before = self.events.lock().unwrap().len();
        let until = Instant::now() + PATIENCE;
        loop {
            let params = message_ids::with_fresh(json!({"session": session, "prompt": "go"}));
            match self.dispatch("turn.send", &params) {
                Err(failure) if failure.code == ErrorCode::TurnInFlight => {
                    assert!(Instant::now() < until, "the last turn never finished");
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(failure) => panic!("turn.send was refused: {failure:?}"),
                Ok(_) => return before,
            }
        }
    }

    /// The first event after `skipped` that is named in `names`.
    fn next_of(&self, skipped: usize, names: &[&str]) -> Value {
        let until = Instant::now() + PATIENCE;
        loop {
            let events = self.events.lock().unwrap().clone();
            if let Some(found) = events.iter().skip(skipped).find(|event| {
                event["event"]
                    .as_str()
                    .is_some_and(|name| names.contains(&name))
            }) {
                return found.clone();
            }
            assert!(Instant::now() < until, "none of {names:?} came: {events:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Every event after `skipped` that is named in `names`, in order.
    fn named(&self, skipped: usize, names: &[&str]) -> Vec<Value> {
        let events = self.events.lock().unwrap();
        events
            .iter()
            .skip(skipped)
            .filter(|event| {
                event["event"]
                    .as_str()
                    .is_some_and(|name| names.contains(&name))
            })
            .cloned()
            .collect()
    }

    /// The question after `skipped`. A turn that ends without one fails the test.
    fn question(&self, skipped: usize) -> Value {
        let event = self.next_of(skipped, &["plugin-hook.request", "turn.done", "turn.error"]);
        assert_eq!(event["event"], "plugin-hook.request", "{event}");
        event["data"].clone()
    }

    fn answer(&mut self, session: &str, question: &Value, decision: &str) {
        self.call(
            "plugin-hook.reply",
            json!({"session": session, "request": question["request"], "decision": decision}),
        );
    }

    /// Wait for the turn to end with no question first, and return the event that ended it.
    fn ended_unasked(&self, skipped: usize) -> Value {
        let event = self.next_of(skipped, &["plugin-hook.request", "turn.done", "turn.error"]);
        assert_eq!(event["event"], "turn.done", "{event}");
        event
    }

    /// Wait for the turn to end, whatever came first.
    fn ended(&self, skipped: usize) -> Value {
        self.next_of(skipped, &["turn.done", "turn.error"])
    }

    fn close(&mut self, session: &str) {
        let workers = self.bridge.close(session).expect("the session was open");
        assert!(
            workers.wait_idle(PATIENCE),
            "the session's workers never ended"
        );
    }
}

/// A desktop session asks before a `turn-started` hook runs, runs it after the yes, and saves one
/// line. The same session and a later one ask nothing and run it.
///
/// Rejects: a session that never asks, one that runs the hook while the card waits, a yes saved
/// nowhere or twice, and a later session that asks again.
#[test]
fn a_yes_in_the_window_runs_the_hook_and_saves_one_line_a_later_session_finds() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("yes");
    let log = installed(&project, &["turn-started"]);
    let (config, _requests, _server) = endpoint::endpoint(vec![endpoint::answer(); 3], None);
    let mut window = Window::on(&config.endpoint, &project);
    let session = window.session(&project);

    let sent = window.send(&session);
    let question = window.question(sent);
    assert_eq!(question["plugin"], "demo");
    assert_eq!(question["moment"], "turn-started");
    let script = bravebot_agent::plugins::installed_dir(&home(), "demo").join("hook.sh");
    assert_eq!(question["argv"], json!([script, "turn-started"]));
    assert_eq!(question["records"], true);
    assert!(lines(&log).is_empty(), "the hook ran while the card waited");
    assert!(saved().is_empty(), "a line was saved before the answer");

    window.answer(&session, &question, "approve");
    window.ended(sent);
    assert_eq!(lines(&log), ["plugin turn-started"]);
    assert_eq!(saved().len(), 1, "{:?}", saved());
    assert!(saved()[0].ends_with(" demo"), "{:?}", saved());

    let sent = window.send(&session);
    window.ended_unasked(sent);
    assert_eq!(lines(&log).len(), 2, "the yes did not hold in the session");
    window.close(&session);

    let later = window.session(&project);
    let sent = window.send(&later);
    window.ended_unasked(sent);
    assert_eq!(lines(&log).len(), 3, "the saved yes did not hold");
    assert_eq!(saved().len(), 1, "{:?}", saved());
    window.close(&later);
}

/// A no runs nothing and saves nothing. The session does not ask again, and a new session does.
///
/// Rejects: a hook that runs after a no, a no that is saved, a question put every turn, and a no
/// that outlives its session.
#[test]
fn a_no_in_the_window_runs_nothing_and_is_asked_again_in_a_new_session() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("no");
    let log = installed(&project, &["turn-started"]);
    let (config, _requests, _server) = endpoint::endpoint(vec![endpoint::answer(); 3], None);
    let mut window = Window::on(&config.endpoint, &project);
    let session = window.session(&project);

    let sent = window.send(&session);
    let question = window.question(sent);
    window.answer(&session, &question, "reject");
    window.ended(sent);
    let sent = window.send(&session);
    window.ended_unasked(sent);
    window.close(&session);
    assert!(lines(&log).is_empty(), "the hook ran after a no");
    assert!(saved().is_empty(), "a no was saved");

    let later = window.session(&project);
    let sent = window.send(&later);
    let question = window.question(sent);
    window.answer(&later, &question, "reject");
    window.ended(sent);
    window.close(&later);
    assert!(lines(&log).is_empty(), "the hook ran after a no");
}

/// A plugin whose files changed after a yes runs nothing and is not asked about. One notice in the
/// session names it.
///
/// Rejects: a saved yes honoured for changed files, a question about them, a change nobody is told
/// of, and a notice repeated every turn.
#[test]
fn a_changed_plugin_file_gives_the_window_one_notice_and_no_question() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("changed");
    let log = installed(&project, &["turn-started"]);
    saved_yes();
    let script = bravebot_agent::plugins::installed_dir(&home(), "demo").join("hook.sh");
    let mut text = std::fs::read_to_string(&script).unwrap();
    text.push_str("# edited\n");
    std::fs::write(&script, text).unwrap();
    let (config, _requests, _server) = endpoint::endpoint(vec![endpoint::answer(); 2], None);
    let mut window = Window::on(&config.endpoint, &project);
    let session = window.session(&project);

    let sent = window.send(&session);
    let first = window.ended_unasked(sent);
    let sent = window.send(&session);
    let second = window.ended_unasked(sent);
    window.close(&session);

    let naming = |ended: &Value| {
        ended["data"]["notices"]
            .as_array()
            .expect("the notices")
            .iter()
            .filter(|notice| notice.to_string().contains("demo"))
            .count()
    };
    assert_eq!(naming(&first), 1, "{first}");
    assert_eq!(naming(&second), 0, "{second}");
    assert!(lines(&log).is_empty(), "a changed plugin's hook ran");
}

/// `tool-finished` and `turn-finished` ask in the window and run after the yes. `tool-finished` asks
/// through the confirmer the turn lends to its tools, and each moment is a question of its own.
///
/// Rejects: a lent confirmer that says nobody can be asked, and one yes taken for both hooks.
#[test]
fn a_tool_finished_and_a_turn_finished_hook_each_ask_the_window_and_run_after_a_yes() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("moments");
    let log = installed(&project, &["tool-finished", "turn-finished"]);
    let (config, _requests, _server) = endpoint::endpoint(
        vec![
            endpoint::tool("list_files", json!({"directory": "."})),
            endpoint::answer(),
        ],
        None,
    );
    let mut window = Window::on(&config.endpoint, &project);
    let session = window.session(&project);

    let sent = window.send(&session);
    let first = window.question(sent);
    assert_eq!(first["moment"], "tool-finished");
    assert!(lines(&log).is_empty(), "a hook ran while the card waited");
    let before = window.events.lock().unwrap().len();
    window.answer(&session, &first, "approve");
    let second = window.question(before);
    assert_eq!(second["moment"], "turn-finished");
    assert_eq!(lines(&log), ["plugin tool-finished"]);
    window.answer(&session, &second, "approve");
    window.ended(sent);
    window.close(&session);

    assert_eq!(
        lines(&log),
        ["plugin tool-finished", "plugin turn-finished"]
    );
    assert_eq!(saved().len(), 2, "{:?}", saved());
}

/// A `prompt-shown` hook runs in the window only with an earlier yes, and is never asked about,
/// since another question is on screen.
///
/// Rejects: a hook with no yes that runs, a question about it, and a window where a saved yes does
/// not count.
#[test]
fn a_prompt_shown_hook_runs_in_the_window_only_with_an_earlier_yes_and_never_asks() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("prompt-shown");
    let log = installed(&project, &["prompt-shown"]);
    // Two questions, since an answer already given settles a question put again.
    let ask = |question: &str| {
        endpoint::tool(
            "ask_user",
            json!({"questions": [{"header": "Which", "question": question,
                "options": [{"label": "One"}, {"label": "Two"}]}]}),
        )
    };
    let (config, _requests, _server) = endpoint::endpoint(
        vec![
            ask("Which first?"),
            endpoint::answer(),
            ask("Which second?"),
            endpoint::answer(),
        ],
        None,
    );
    let mut window = Window::on(&config.endpoint, &project);
    let session = window.session(&project);

    for (yes, ran) in [(false, 0), (true, 1)] {
        if yes {
            saved_yes();
        }
        let sent = window.send(&session);
        let prompt = window.next_of(
            sent,
            &[
                "ask.request",
                "plugin-hook.request",
                "turn.done",
                "turn.error",
            ],
        );
        assert_eq!(prompt["event"], "ask.request", "{prompt}");
        window.call(
            "ask.reply",
            json!({"session": session, "request": prompt["data"]["request"],
                "answers": [{"chosen": [0]}]}),
        );
        window.ended_unasked(sent);
        assert_eq!(lines(&log).len(), ran, "with a saved yes: {yes}");
    }
    window.close(&session);
}

/// A `session-started` hook is asked about as the first turn begins. The turn sends nothing while
/// the card waits. After the yes the hook is announced, runs once, and only then does the turn go on.
///
/// Rejects: a session start that never asks, a turn that goes on past the waiting card, a hook
/// announced or run before the answer, and a hook run again at the second turn.
#[test]
fn a_session_started_hook_asks_before_the_turn_sends_anything_and_is_announced_after_the_yes() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("session-started");
    let log = installed(&project, &["session-started"]);
    let (config, requests, _server) = endpoint::endpoint(vec![endpoint::answer(); 3], None);
    let mut window = Window::on(&config.endpoint, &project);
    let session = window.session(&project);

    let sent = window.send(&session);
    let question = window.question(sent);
    assert_eq!(question["moment"], "session-started");
    // Time for a turn that did not wait to reach the model service.
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        requests.try_recv().is_err(),
        "the turn sent a request while the card waited"
    );
    assert!(lines(&log).is_empty(), "the hook ran while the card waited");
    let early = window.named(sent, &["hook.started", "turn.done", "turn.error"]);
    assert!(early.is_empty(), "{early:?}");

    window.answer(&session, &question, "approve");
    window.next_of(sent, &["turn.done"]);
    assert_eq!(lines(&log), ["plugin session-started"]);
    assert_eq!(saved().len(), 1, "{:?}", saved());
    let order = window.named(
        sent,
        &[
            "plugin-hook.request",
            "hook.started",
            "hook.finished",
            "turn.done",
        ],
    );
    let names: Vec<&Value> = order.iter().map(|event| &event["event"]).collect();
    assert_eq!(
        names,
        [
            "plugin-hook.request",
            "hook.started",
            "hook.finished",
            "turn.done"
        ]
    );
    assert_eq!(order[1]["data"]["moment"], "session-started");
    assert!(requests.try_recv().is_ok(), "the turn never went on");

    let sent = window.send(&session);
    window.ended_unasked(sent);
    assert_eq!(lines(&log).len(), 1, "the session began twice");
    window.close(&session);

    let later = window.session(&project);
    let sent = window.send(&later);
    window.ended_unasked(sent);
    assert_eq!(lines(&log).len(), 2, "the saved yes did not hold");
    window.close(&later);
}

/// A no at `session-started` runs and saves nothing, and neither does stopping the turn or closing
/// the session while the card waits. The session does not ask again, and a new one does.
///
/// Rejects: a hook that runs after any of the three, a question put again at the next turn, and a
/// no that outlives its session.
#[test]
fn a_no_or_a_stop_at_session_started_runs_nothing_and_is_asked_again_in_a_new_session() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("session-started-no");
    let log = installed(&project, &["session-started"]);
    let (config, _requests, _server) = endpoint::endpoint(vec![endpoint::answer(); 3], None);
    let mut window = Window::on(&config.endpoint, &project);

    for stopped in [false, true] {
        let session = window.session(&project);
        let sent = window.send(&session);
        let question = window.question(sent);
        assert_eq!(question["moment"], "session-started");
        if stopped {
            window.call("turn.cancel", json!({"session": session}));
        } else {
            window.answer(&session, &question, "reject");
        }
        window.ended(sent);
        let sent = window.send(&session);
        window.ended_unasked(sent);
        window.close(&session);
    }

    let session = window.session(&project);
    let sent = window.send(&session);
    window.question(sent);
    window.close(&session);

    assert!(lines(&log).is_empty(), "the hook ran without a yes");
    assert!(saved().is_empty(), "a no was saved");
}

/// A `session-ended` hook runs when a desktop session is closed only with a yes already saved, and
/// is never asked about.
///
/// Rejects: a hook with no yes that runs, a question about it at either end, and a window where a
/// saved yes does not count.
#[test]
fn a_session_ended_hook_runs_in_a_desktop_session_only_with_an_earlier_yes_and_never_asks() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("session-ended");
    let log = installed(&project, &["session-ended"]);
    let (config, _requests, _server) = endpoint::endpoint(vec![endpoint::answer(); 2], None);
    let mut window = Window::on(&config.endpoint, &project);

    for (yes, ran) in [(false, 0), (true, 1)] {
        if yes {
            saved_yes();
        }
        let session = window.session(&project);
        let sent = window.send(&session);
        window.ended_unasked(sent);
        assert!(lines(&log).is_empty(), "the hook ran before the end");
        window.close(&session);
        assert_eq!(lines(&log).len(), ran, "with a saved yes: {yes}");
    }
    assert_eq!(lines(&log), ["plugin session-ended"]);
    let asked = window.named(0, &["plugin-hook.request"]);
    assert!(asked.is_empty(), "{asked:?}");
}

/// An editor over ACP runs no plugin hook, though its one client answers everything and a yes is
/// saved. The person's own hooks run, so the moments were reached.
///
/// Rejects: a switch that looks only at who answers, or that is on for every front end.
#[test]
fn an_editor_over_acp_runs_no_plugin_hook_even_with_a_saved_yes() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("editor");
    let log = installed(&project, &EVERY_END);
    declare_own_hooks(&log);
    saved_yes();
    let (config, _requests, _server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let (sent, written) = mpsc::channel::<Value>();
    let mut acp = bravebot_ui_bridge::acp::Acp::new(
        Box::new(move |message| {
            sent.send(message).ok();
        }),
        Box::new(|| {}),
        Some(settings_for(&config.endpoint, &project)),
    );
    acp.handle_line(
        &json!({"jsonrpc": "2.0", "id": 1, "method": "session/new",
            "params": {"cwd": project, "mcpServers": []}})
        .to_string(),
    );
    let session = loop {
        let message = written.recv_timeout(PATIENCE).expect("an answer");
        if message["id"] == 1 {
            break message["result"]["sessionId"].as_str().unwrap().to_string();
        }
    };
    acp.handle_line(
        &json!({"jsonrpc": "2.0", "id": 2, "method": "session/prompt",
            "params": {"sessionId": session, "prompt": [{"type": "text", "text": "go"}]}})
        .to_string(),
    );
    let until = Instant::now() + PATIENCE;
    loop {
        assert!(Instant::now() < until, "the prompt was never answered");
        acp.drain();
        let Ok(message) = written.recv_timeout(Duration::from_millis(10)) else {
            continue;
        };
        if message["method"] == "session/request_permission" {
            acp.handle_line(
                &json!({"jsonrpc": "2.0", "id": message["id"], "result": {"outcome":
                    {"outcome": "selected", "optionId": "allow-once"}}})
                .to_string(),
            );
        } else if message["id"] == 2 {
            break;
        }
    }
    assert!(acp.finish(PATIENCE), "work was still running");

    assert_eq!(lines(&log), EVERY_END.map(|moment| format!("own {moment}")));
}

/// The local host runs no plugin hook, though its sessions count as desktop ones, its client may
/// give every answer and a yes is saved. The person's own hooks run, so the moments were reached.
///
/// Rejects: a switch that looks only at the front end.
#[test]
fn the_local_host_runs_no_plugin_hook_even_with_a_saved_yes() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("host");
    let log = installed(&project, &EVERY_END);
    declare_own_hooks(&log);
    saved_yes();
    let (config, _requests, _server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let host = Host::new(Setup {
        workspaces: vec![project.clone()],
        settings: Some(settings_for(&config.endpoint, &project)),
        inspection: "refused",
    });
    let (mut near, far) = UnixStream::pair().unwrap();
    let serving = host.clone();
    std::thread::spawn(move || serving.serve(far, "test", &Answer::ALL).ok());
    let (heard, said) = mpsc::channel::<Value>();
    let reader = BufReader::new(near.try_clone().unwrap());
    std::thread::spawn(move || {
        for line in reader.lines().map_while(Result::ok) {
            if let Ok(message) = serde_json::from_str(&line) {
                heard.send(message).ok();
            }
        }
    });
    let wait_for = |wanted: &dyn Fn(&Value) -> bool| loop {
        let message = said.recv_timeout(PATIENCE).expect("the host says more");
        assert_ne!(message["event"], "plugin-hook.request", "{message}");
        if wanted(&message) {
            break message;
        }
    };
    let mut call = |id: u64, method: &str, params: Value| {
        writeln!(
            near,
            "{}",
            json!({"id": id, "method": method, "params": params})
        )
        .unwrap();
        let answer = wait_for(&|message| message["id"] == id);
        assert!(answer.get("error").is_none(), "{method}: {answer}");
        answer
    };
    let opened = call(1, "session.new", json!({"directory": project}));
    let session = opened["ok"]["session"].as_str().expect("a handle");
    call(
        2,
        "trust.reply",
        json!({"session": session, "trusted": true}),
    );
    call(
        3,
        "turn.send",
        message_ids::with_fresh(json!({"session": session, "prompt": "go"})),
    );
    let until = Instant::now() + PATIENCE;
    while lines(&log).last().map(String::as_str) != Some("own turn-finished") {
        assert!(
            Instant::now() < until,
            "the turn never ended: {:?}",
            lines(&log)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(host.shutdown(PATIENCE), "work was still running");

    assert_eq!(lines(&log), EVERY_END.map(|moment| format!("own {moment}")));
}
