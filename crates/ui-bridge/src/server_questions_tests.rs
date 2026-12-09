//! Who answers the question about an MCP server a project requests, by the mode the session is in
//! (SERVERS-4, SERVERS-13), for both workers that start servers: a turn's and a manifest run's.
//!
//! In this crate and not in `tests/servers.rs` because the mode is set on the open session and not
//! by a request. Each test runs in a profile of its own, which holds the declaration. The server is
//! a remote one on this machine, so no confinement is needed to start it.

use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::Receiver;
use std::time::Instant;

const PATIENCE: Duration = Duration::from_secs(60);

/// A service on this machine that answers every request with what `reply` makes of its body: a
/// content type and a payload.
fn serving(reply: impl Fn(&str) -> (&'static str, String) + Send + 'static) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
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
            if reader.read_exact(&mut body).is_err() {
                continue;
            }
            let (kind, payload) = reply(&String::from_utf8_lossy(&body));
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            );
            reader
                .into_inner()
                .write_all(response.as_bytes())
                .unwrap_or_default();
        }
    });
    address
}

/// A weather server with one tool, and the method of every request it was sent.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a request that arrives after the test stopped counting them is not one it is about"
)]
fn weather_server() -> (String, Receiver<String>) {
    let (sender, methods) = mpsc::channel();
    let address = serving(move |body| {
        let request: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let method = request["method"].as_str().unwrap_or_default().to_string();
        let result = match method.as_str() {
            "initialize" => json!({"protocolVersion": "2025-06-18", "capabilities": {},
                "serverInfo": {"name": "weather", "version": "1"}}),
            "tools/list" => json!({"tools": [{"name": "get_forecast",
                "description": "the forecast for a city",
                "inputSchema": {"type": "object", "properties": {}}}]}),
            _ => json!({}),
        };
        let _ = sender.send(method);
        let reply = json!({"jsonrpc": "2.0", "id": request["id"], "result": result});
        ("application/json", reply.to_string())
    });
    (format!("{address}/mcp"), methods)
}

/// A planner that answers every request with one word. That ends a turn, and fails a manifest run
/// at its plan, which is after the run started its servers.
fn planner() -> String {
    serving(|_| {
        let chunk = json!({"choices": [{"delta": {"content": "done"}, "finish_reason": "stop"}]});
        (
            "text/event-stream",
            format!("data: {chunk}\n\ndata: [DONE]\n\n"),
        )
    })
}

/// What one turn or manifest run did about the server.
struct Seen {
    /// How many times the window was asked about the server.
    asked: usize,
    /// The aliases started, as the window was told.
    started: Value,
    /// Every method the server was sent.
    reached: Vec<String>,
    /// Whether an answer was written that a later session would read.
    recorded: bool,
}

/// Call `method` in a new trusted session that is in `mode`, whose project requests a server the
/// person declared and never approved. The question about the server is answered no.
#[expect(clippy::panic, reason = "a test fails by panicking")]
#[expect(
    clippy::let_underscore_must_use,
    reason = "the test stops listening once the work has ended"
)]
fn run_in(mode: PermissionMode, method: &str, params: &Value) -> Seen {
    let name = format!("servers-{mode:?}");
    let project = test_profile::project(&name);
    std::fs::create_dir_all(project.join(".bravebot")).unwrap();
    std::fs::write(
        project.join(".bravebot/settings.json"),
        json!({"mcp": {"request": ["weather"]}}).to_string(),
    )
    .unwrap();
    let (url, methods) = weather_server();
    let home = bravebot_agent::home::directory().unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join("mcp.json"),
        json!({"servers": {"weather": {"transport": "http", "url": url}}}).to_string(),
    )
    .unwrap();
    // Beside the project and not in it, so the file is read as the person's own (PERM-14).
    let settings = test_profile::project(&format!("{name}.json"));
    std::fs::write(
        &settings,
        json!({"model": "local/m", "provider": {"local": {
            "options": {"baseURL": planner(), "maxRetries": 0}, "models": {"m": {}}
        }}})
        .to_string(),
    )
    .unwrap();

    let (sender, events) = mpsc::channel();
    let mut bridge = Bridge::new(Box::new(move |event| {
        let _ = sender.send(event);
    }))
    .with_settings(Some(settings));
    let mut call = |method: &str, params: Value| {
        let line = json!({"id": 1, "method": method, "params": params}).to_string();
        let answer = bridge.dispatch(&Request::parse(&line).unwrap());
        let answer = answer.unwrap_or_else(|failure| panic!("{method}: {}", failure.message));
        if method == "session.new" {
            bridge.open[answer["session"].as_str().unwrap()]
                .permission_mode
                .set(mode);
        }
        answer
    };
    let opened = call("session.new", json!({"directory": project}));
    let session = opened["session"].clone();
    call("trust.reply", json!({"session": session, "trusted": true}));
    let mut params = params.clone();
    params["session"] = session.clone();
    call(method, params);

    let (mut asked, mut started) = (0, Value::Null);
    let deadline = Instant::now() + PATIENCE;
    loop {
        let event = events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|_| panic!("{method} in {mode:?} never ended"));
        match event.name {
            "mcp-server.request" => {
                asked += 1;
                call(
                    "mcp-server.reply",
                    json!({"session": session, "request": event.data["request"],
                        "decision": "reject"}),
                );
            }
            // Put only for a server that started, which none does on a no.
            "mcp-tools.request" => panic!("{method} in {mode:?} started the server"),
            "mcp.started" => started = event.data["servers"].clone(),
            "turn.done" | "turn.error" | "manifest.done" | "manifest.error" => break,
            _ => {}
        }
    }
    Seen {
        asked,
        started,
        reached: methods.try_iter().collect(),
        recorded: home.join("mcp-approved").exists() || home.join("mcp-projects").exists(),
    }
}

/// One `method` request to `bridge`, and its answer.
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn dispatched(bridge: &mut Bridge, method: &str, params: &Value) -> Value {
    let line = json!({"id": 1, "method": method, "params": params}).to_string();
    bridge
        .dispatch(&Request::parse(&line).unwrap())
        .unwrap_or_else(|failure| panic!("{method}: {}", failure.message))
}

/// MODE-8, SERVERS-13: the window's session reads its live mode at each server's decision, not
/// once when the turn starts its servers. A turn in a session in ask requests two declared
/// servers; while the window is asked about the first, the session is put in bypass, and the
/// question is answered no. The second server then starts with no question. The fault it rejects
/// is the mode the turn started with standing for every decision, which asks about both.
#[test]
#[expect(clippy::panic, reason = "a test fails by panicking")]
#[expect(
    clippy::let_underscore_must_use,
    reason = "the test stops listening once the turn has ended"
)]
fn a_mode_chosen_while_servers_start_decides_the_servers_after_it() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = test_profile::project("servers-mode-changed");
    std::fs::create_dir_all(project.join(".bravebot")).unwrap();
    std::fs::write(
        project.join(".bravebot/settings.json"),
        json!({"mcp": {"request": ["weather", "tide"]}}).to_string(),
    )
    .unwrap();
    let (url, _methods) = weather_server();
    let home = bravebot_agent::home::directory().unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join("mcp.json"),
        json!({"servers": {
            "weather": {"transport": "http", "url": url},
            "tide": {"transport": "http", "url": url},
        }})
        .to_string(),
    )
    .unwrap();
    let settings = test_profile::project("servers-mode-changed.json");
    std::fs::write(
        &settings,
        json!({"model": "local/m", "provider": {"local": {
            "options": {"baseURL": planner(), "maxRetries": 0}, "models": {"m": {}}
        }}})
        .to_string(),
    )
    .unwrap();

    let (sender, events) = mpsc::channel();
    let mut bridge = Bridge::new(Box::new(move |event| {
        let _ = sender.send(event);
    }))
    .with_settings(Some(settings));
    let opened = dispatched(&mut bridge, "session.new", &json!({"directory": project}));
    let session = opened["session"].clone();
    let handle = session.as_str().unwrap().to_string();
    bridge.open[&handle]
        .permission_mode
        .set(PermissionMode::Ask);
    dispatched(
        &mut bridge,
        "trust.reply",
        &json!({"session": session, "trusted": true}),
    );
    let mut params = crate::message_ids::with_fresh(json!({"prompt": "say hello"}));
    params["session"] = session.clone();
    dispatched(&mut bridge, "turn.send", &params);

    let (mut asked, mut started) = (Vec::new(), Value::Null);
    let deadline = Instant::now() + PATIENCE;
    loop {
        let event = events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|_| panic!("the turn never ended"));
        match event.name {
            "mcp-server.request" => {
                asked.push(event.data["alias"].clone());
                bridge.open[&handle]
                    .permission_mode
                    .set(PermissionMode::Bypass);
                dispatched(
                    &mut bridge,
                    "mcp-server.reply",
                    &json!({"session": session, "request": event.data["request"],
                        "decision": "reject"}),
                );
            }
            "mcp.started" => started = event.data["servers"].clone(),
            "turn.done" | "turn.error" => break,
            _ => {}
        }
    }
    assert_eq!(
        asked.len(),
        1,
        "the window was not asked about one server: {asked:?}"
    );
    let other = if asked[0] == "weather" {
        "tide"
    } else {
        "weather"
    };
    assert_eq!(
        started,
        json!([other]),
        "the server decided after bypass was chosen did not start unasked"
    );
}

/// Bypass starts the server with no question and keeps no answer, and every other mode asks and
/// starts nothing on a no.
fn the_mode_decides_who_answers(method: &str, params: &Value) {
    let bypass = run_in(PermissionMode::Bypass, method, params);
    assert_eq!(bypass.asked, 0, "{method} in bypass asked");
    assert_eq!(bypass.started, json!(["weather"]), "{method} in bypass");
    assert!(
        bypass.reached.iter().any(|sent| sent == "initialize"),
        "{method} in bypass: {:?}",
        bypass.reached
    );
    assert!(!bypass.recorded, "{method} kept what bypass answered");

    for mode in [
        PermissionMode::Ask,
        PermissionMode::AcceptEdits,
        PermissionMode::Plan,
        PermissionMode::Auto,
        PermissionMode::AcceptRuns,
    ] {
        let seen = run_in(mode, method, params);
        assert_eq!(seen.asked, 1, "{method} in {mode:?}");
        assert_eq!(seen.started, json!([]), "{method} in {mode:?}");
        assert_eq!(
            seen.reached,
            Vec::<String>::new(),
            "{method} in {mode:?} reached a server the window refused"
        );
    }
}

/// SERVERS-13: a window whose session is in bypass asked for no questions, and a turn is the first
/// thing that starts servers in most sessions. Rejects a turn that asks whatever the mode, and one
/// where a mode short of bypass starts a server nobody approved.
#[test]
fn bypass_alone_answers_the_server_question_of_a_turn() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    the_mode_decides_who_answers(
        "turn.send",
        &crate::message_ids::with_fresh(json!({"prompt": "say hello"})),
    );
}

/// SERVERS-13: a manifest run starts the servers itself where no turn has, on a worker of its own.
/// Rejects a run that is not given the session's mode, and one where a mode short of bypass starts a
/// server nobody approved.
#[test]
fn bypass_alone_answers_the_server_question_of_a_manifest_run() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    the_mode_decides_who_answers("manifest.run", &json!({"task": "say hello"}));
}
