// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The host as a process that listens for a phone: `--listen`, the pair, confirm, approve and revoke
//! commands the person types on the host, and a phone that connects over TCP on loopback and is
//! served real sessions, with a model service of the test's own.

#![cfg(unix)]
#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]
#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use bravebot_listener::invitation::parse_link;
use bravebot_listener::phone::{Connection, Phone};
use bravebot_listener::server::HEARTBEAT;
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use support::{Host, Start};

/// The client the host starts. Does nothing unless it was started as one.
#[test]
#[ignore = "run by the host as its client"]
fn relay_entry() {
    support::relay();
}

struct Scratch {
    directory: tempfile::TempDir,
}

impl Scratch {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        for name in ["project", "home/.bravebot", "root"] {
            std::fs::create_dir_all(directory.path().join(name)).unwrap();
        }
        std::fs::set_permissions(
            directory.path().join("root"),
            std::os::unix::fs::PermissionsExt::from_mode(0o700),
        )
        .unwrap();
        Self { directory }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name).canonicalize().unwrap()
    }
}

/// Everything the host writes on its standard error, kept as written.
#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<u8>>>);

impl Write for Kept {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Kept {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

/// A host listening on loopback, its client connected and its startup question answered.
fn listening_host(scratch: &Scratch, kept: &Kept) -> Host {
    let mut host = Host::launch_with(
        Start {
            home: &scratch.path("home"),
            sessions_root: &scratch.path("root"),
            workspace: &scratch.path("project"),
            relay: &scratch.directory.path().join("relay.sock"),
            settings: None,
            current_dir: None,
            environment: &[],
            stdout: Stdio::null(),
            stderr: Box::new(kept.clone()),
            clients: support::ONE_CLIENT,
        },
        &[],
        &[OsStr::new("--listen"), OsStr::new("127.0.0.1:0")],
    );
    host.decline_at_startup();
    host
}

/// The address a host says it listens on, and the hash of its key.
fn address_of(said: &str) -> (std::net::SocketAddr, String) {
    let rest = said.split("listening on ").nth(1).unwrap();
    let (address, key) = rest.split_once(", host key ").unwrap();
    (address.parse().unwrap(), key.replace(' ', ""))
}

/// The next line the host sends `connection` that `wanted` accepts, skipping the others and
/// answering each heartbeat, within the test's patience.
fn next(connection: &mut Connection, wanted: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + support::PATIENCE;
    let mut skipped = Vec::new();
    loop {
        match connection.receive() {
            Ok(Some(line)) if line == HEARTBEAT => connection.send("").unwrap(),
            Ok(Some(line)) => {
                let message: Value = serde_json::from_str(&line).unwrap();
                if wanted(&message) {
                    return message;
                }
                skipped.push(line);
            }
            Ok(None) => panic!("the host ended the connection after {skipped:#?}"),
            Err(_) => assert!(
                Instant::now() < until,
                "the host sent nothing wanted, only {skipped:#?}"
            ),
        }
    }
}

/// The next event named `name` the host sends `connection` for which `wanted` holds of its data.
fn event(connection: &mut Connection, name: &str, wanted: impl Fn(&Value) -> bool) -> Value {
    next(connection, |message| {
        message["event"] == name && wanted(&message["data"])
    })
}

/// Ask `method` and wait for its answer, skipping the events that come first.
fn say(connection: &mut Connection, method: &str, params: &Value) -> Value {
    said_after(connection, method, params).0
}

/// Ask `method`, and return its answer and what the host sent before it, heartbeats aside.
fn said_after(connection: &mut Connection, method: &str, params: &Value) -> (Value, Vec<Value>) {
    connection
        .send(&json!({"id": 9, "method": method, "params": params}).to_string())
        .unwrap();
    let before = std::cell::RefCell::new(Vec::new());
    let answer = next(connection, |message| {
        if message["id"] == 9 {
            return true;
        }
        before.borrow_mut().push(message.clone());
        false
    });
    (answer, before.into_inner())
}

/// Whether the host has ended `connection`, read past whatever it sent before it did.
fn ended(connection: &mut Connection) -> bool {
    loop {
        match connection.receive() {
            Ok(None) => return true,
            Ok(Some(_)) => {}
            Err(_) => return false,
        }
    }
}

/// A phone pairs through what the person types on the host: the host names the address and its
/// key, shows the invitation, says a phone is asking and what to type, pairs it on the code, and
/// then serves it as a client of the host with the answers its grant gives, which opens a real
/// session. Nothing it says on its standard error holds the code.
#[test]
fn a_phone_pairs_through_the_hosts_input_and_is_served_by_the_host() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept);
    let (address, key) = address_of(&host.says("listening on"));
    assert_eq!(address.ip().to_string(), "127.0.0.1");
    assert_eq!(key.len(), 64);

    host.command(&format!(
        "pair kitchen-phone control {}",
        scratch.path("project").display()
    ));
    // The limits a new session there would have, which typing the code approves, come before the
    // invitation.
    host.says("typing the code also approves these limits for kitchen-phone");
    let project = host.says("the project directory: ");
    assert!(
        project.contains(&scratch.path("project").display().to_string()),
        "{project}"
    );
    host.says("the permission mode: ask, which asks before every effect");
    let said = host.says("or type this link on the phone: ");
    let link_text = said
        .split("or type this link on the phone: ")
        .nth(1)
        .unwrap()
        .to_string();
    let link = parse_link(&link_text).unwrap();
    assert_eq!(link.addresses, [address]);
    assert_eq!(bravebot_listener::identity::hex(&link.host), key);

    let phone = Phone::new().unwrap();
    let mut connection = phone.connect(link.addresses[0], link.host).unwrap();
    let code = connection
        .begin_pairing(&link.secret, Some("Pixel \u{1b}[2J\nhost: paired"))
        .unwrap();
    let asking = host.says("is asking to pair as kitchen-phone");
    assert!(asking.contains("a phone calling itself \"Pixel \\u{1b}[2J\\u{a}host: paired\""));
    assert!(!asking.contains(&code));

    host.command(&format!("confirm {code}"));
    host.says("paired kitchen-phone");
    assert_eq!(
        connection.receive().unwrap().as_deref(),
        Some(r#"{"id":1,"ok":{"paired":true}}"#)
    );
    let ready = event(&mut connection, "agent.ready", |_| true);
    assert!(ready["data"].get("home").is_none(), "{ready}");
    let info = say(&mut connection, "instance.info", &json!({}));
    assert_eq!(
        info["ok"]["answers"],
        json!(["confirm", "run", "fetch", "ask", "trust"]),
        "{info}"
    );
    assert!(info["ok"]["instance"].is_string(), "{info}");
    let opened = say(
        &mut connection,
        "session.new",
        &json!({"directory": scratch.path("project")}),
    );
    assert!(opened["ok"]["session"].is_string(), "{opened}");

    host.command("devices");
    let listed = host.says("kitchen-phone control");
    assert!(
        listed.contains("connected") && !listed.contains("not connected"),
        "{listed}"
    );
    host.says("the sandbox mode: ");

    let everything = kept.text();
    assert!(
        !everything.contains(&code),
        "the host said the code the phone shows"
    );
    let secret = bravebot_listener::identity::hex(&link.secret);
    assert!(!everything.contains(&secret));
    // The link writes the secret in base64, so that is the form to look for: it is on the one line
    // that shows the link and on no other.
    let written = link_text.rsplit("&s=").next().unwrap();
    assert_eq!(written.len(), 43);
    let lines_with_it: Vec<&str> = everything
        .lines()
        .filter(|line| line.contains(written))
        .collect();
    assert_eq!(lines_with_it.len(), 1, "{lines_with_it:?}");
    assert!(lines_with_it[0].ends_with(&link_text), "{lines_with_it:?}");
    // The host's standard error is a pipe here, so it draws no QR code, and nothing a phone wrote
    // reached it as an escape.
    assert!(!everything.contains('\u{1b}'));
}

/// A host that was not told to listen has no pairing to do, and says how to get one.
#[test]
fn a_host_not_told_to_listen_says_how_to_pair() {
    let scratch = Scratch::new();
    let mut host = Host::launch(Start {
        home: &scratch.path("home"),
        sessions_root: &scratch.path("root"),
        workspace: &scratch.path("project"),
        relay: &scratch.directory.path().join("relay.sock"),
        settings: None,
        current_dir: None,
        environment: &[],
        stdout: Stdio::null(),
        stderr: support::discarded(),
        clients: support::ONE_CLIENT,
    });
    for line in ["pair one read /x", "confirm 123456", "devices"] {
        host.command(line);
        host.says("start the host with --listen ADDR:PORT to pair a device");
    }
}

/// An address that is every interface, one that is not an address, and a second address are refused
/// with status 2 before a directory is made.
#[test]
fn a_listen_that_does_not_name_one_address_is_refused_before_anything_is_made() {
    for arguments in [
        &["--listen", "0.0.0.0:7443"][..],
        &["--listen", "[::]:7443"],
        &["--listen", "localhost"],
        &["--listen", "127.0.0.1"],
        &["--listen", "127.0.0.1:1", "--listen", "127.0.0.1:2"],
        &["--listen"],
    ] {
        let scratch = Scratch::new();
        let root = scratch.directory.path().join("made-by-the-host");
        let status = Command::new(env!("CARGO_BIN_EXE_bravebot-host"))
            .env_clear()
            .args(["--sessions-root"])
            .arg(&root)
            .arg("--workspace")
            .arg(scratch.path("project"))
            .args(arguments)
            .args([
                "--client",
                "x",
                "--answers",
                "none",
                "--program",
                "/bin/cat",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(2), "{arguments:?}");
        assert!(!root.exists(), "{arguments:?} made a directory");
    }
}

/// An address that cannot be bound stops the host with status 1, says why, and starts no client.
#[test]
fn a_listen_that_cannot_be_bound_stops_the_host_before_its_client_starts() {
    let scratch = Scratch::new();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap().to_string();
    let mut host = Host::launch_with(
        Start {
            home: &scratch.path("home"),
            sessions_root: &scratch.path("root"),
            workspace: &scratch.path("project"),
            relay: &scratch.directory.path().join("relay.sock"),
            settings: None,
            current_dir: None,
            environment: &[],
            stdout: Stdio::null(),
            stderr: support::discarded(),
            clients: support::ONE_CLIENT,
        },
        &[],
        &[OsStr::new("--listen"), OsStr::new(&address)],
    );
    host.decline_at_startup();
    host.says("cannot listen");
    let until = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = host.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < until, "the host did not stop");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(status.code(), Some(1));
    // A client that is never started gives no event to wait for. This is the time in which a client
    // the host started before it exited would reach the relay, as `quit_ends_a_phones_connection_and_stops_the_host`
    // shows one does when the bind succeeds.
    assert!(host.client_within(Duration::from_millis(500)).is_none());
}

/// A phone paired through the host's input as `name` with `grant`, which is told the host's address
/// and key, and has sent nothing since it was paired.
fn paired_phone(
    host: &mut Host,
    scratch: &Scratch,
    name: &str,
    grant: &str,
) -> (Phone, std::net::SocketAddr, [u8; 32]) {
    host.command(&format!(
        "pair {name} {grant} {}",
        scratch.path("project").display()
    ));
    let link = parse_link(
        host.says("or type this link on the phone: ")
            .split("or type this link on the phone: ")
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    let phone = Phone::new().unwrap();
    let mut connection = phone.connect(link.addresses[0], link.host).unwrap();
    let code = connection.begin_pairing(&link.secret, None).unwrap();
    host.says(&format!("is asking to pair as {name}"));
    host.command(&format!("confirm {code}"));
    host.says(&format!("paired {name}"));
    assert_eq!(
        connection.receive().unwrap().as_deref(),
        Some(r#"{"id":1,"ok":{"paired":true}}"#)
    );
    (phone, link.addresses[0], link.host)
}

/// The controls a device could send by hand, each with the parameters the host offers it with, for
/// the session `session` in the workspace `project`.
fn control_frames(project: &std::path::Path, session: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("session.new", json!({"directory": project})),
        (
            "turn.send",
            json!({"session": session, "prompt": "hi", "messageId": "m1"}),
        ),
        ("turn.cancel", json!({"session": session, "target": 1})),
        ("session.close", json!({"session": session})),
        (
            "confirm.reply",
            json!({"session": session, "request": 1, "decision": "approve"}),
        ),
        ("trust.reply", json!({"session": session, "trusted": true})),
    ]
}

/// A `read` phone that sends a control by hand, without any screen of an app in the way, has its
/// connection ended with nothing sent, for each control and for a line that is not a request, and is
/// still paired and served reads when it connects again. None of them reached the host: the session
/// the client opened is not closed, nothing is sent in it, and the phone opened no session. A
/// `control` phone's same frames reach the host, which opens its session and refuses each control
/// of a session it never opened with `no_such_session`.
#[test]
fn a_read_phones_raw_controls_end_its_connection_and_a_control_phones_are_answered() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept);
    let mut client = host.client();
    host.says("listening on");
    let project = scratch.path("project");
    let session = client.call("session.new", json!({"directory": project}))["session"]
        .as_str()
        .unwrap()
        .to_string();
    client.call(
        "session.view.start",
        json!({"session": session, "version": 1}),
    );
    let (reader, address, key) = paired_phone(&mut host, &scratch, "reader", "read");
    // The session still waits on its startup question, which is sent again to a connection given
    // `trust` that joins, and a `read` phone that joins is not sent it.
    let mut watching = reader.connect(address, key).unwrap();
    let (joined, before) = said_after(
        &mut watching,
        "session.attach",
        &json!({"session": session}),
    );
    assert!(joined.get("ok").is_some(), "{joined}");
    assert!(
        before
            .iter()
            .all(|message| message["event"] != "trust.request"),
        "{before:?}"
    );
    assert!(
        before
            .iter()
            .any(|message| message["event"] == "session.view.snapshot"),
        "{before:?}"
    );
    for (method, params) in control_frames(&project, &session) {
        let mut connection = reader.connect(address, key).unwrap();
        let info = say(&mut connection, "instance.info", &json!({}));
        assert_eq!(info["ok"]["answers"], json!([]), "{info}");
        connection
            .send(&json!({"id": 9, "method": method, "params": params}).to_string())
            .unwrap();
        assert!(ended(&mut connection), "a read phone was answered {method}");
    }
    for line in [
        r#"{"method":"turn.send","params":{"session":"s1","prompt":"hi"}}"#,
        "not a request",
    ] {
        let mut connection = reader.connect(address, key).unwrap();
        connection.send(line).unwrap();
        assert!(ended(&mut connection), "a read phone was let send {line}");
    }
    let sessions = client.call("instance.info", json!({}))["sessions"].clone();
    assert_eq!(sessions.as_array().unwrap().len(), 1, "{sessions}");
    assert_eq!(sessions[0]["state"], "open", "{sessions}");
    assert_eq!(sessions[0]["working"], false, "{sessions}");
    host.command("devices");
    host.says("reader read");

    let (controller, address, key) = paired_phone(&mut host, &scratch, "controller", "control");
    let mut connection = controller.connect(address, key).unwrap();
    for (method, params) in control_frames(&project, "a-session-nobody-opened") {
        let answer = say(&mut connection, method, &params);
        // A `control` phone's controls reach the host: it opens a session in its workspace, and a
        // control of a session the host never opened is refused as one naming no session.
        if method == "session.new" {
            assert!(answer["ok"]["session"].is_string(), "{method}: {answer}");
        } else {
            assert_eq!(
                answer["error"]["code"], "no_such_session",
                "{method}: {answer}"
            );
        }
    }
}

/// `quit` ends a phone's connection as it ends a client's, and the host stops.
#[test]
fn quit_ends_a_phones_connection_and_stops_the_host() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept);
    let _client = host.client();
    let (address, _) = address_of(&host.says("listening on"));
    host.command(&format!(
        "pair one read {}",
        scratch.path("project").display()
    ));
    let link = parse_link(
        host.says("or type this link on the phone: ")
            .split("or type this link on the phone: ")
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    let phone = Phone::new().unwrap();
    let mut connection = phone.connect(address, link.host).unwrap();
    let code = connection.begin_pairing(&link.secret, None).unwrap();
    host.says("is asking to pair");
    host.command(&format!("confirm {code}"));
    connection.receive().unwrap();
    host.command("quit");
    assert!(ended(&mut connection));
    let until = Instant::now() + Duration::from_secs(10);
    while host.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < until, "the host did not stop");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `revoke NAME` on the host's input removes the device, ends its connection at once and says so, and
/// the host holds no device afterwards. A name no device has, and no name, are answered and change
/// nothing.
#[test]
fn revoke_on_the_hosts_input_ends_the_phones_connection_and_removes_the_device() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept);
    let (address, _) = address_of(&host.says("listening on"));
    host.command(&format!(
        "pair one read {}",
        scratch.path("project").display()
    ));
    let link = parse_link(
        host.says("or type this link on the phone: ")
            .split("or type this link on the phone: ")
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    let phone = Phone::new().unwrap();
    let mut connection = phone.connect(address, link.host).unwrap();
    let code = connection.begin_pairing(&link.secret, None).unwrap();
    host.says("is asking to pair");
    host.command(&format!("confirm {code}"));
    connection.receive().unwrap();
    let alive = say(&mut connection, "instance.info", &json!({}));
    assert!(alive["ok"]["instance"].is_string(), "{alive}");

    host.command("revoke nobody");
    host.says("no device has that name: nobody");
    host.command("revoke");
    host.says("type `revoke NAME`");
    host.command("revoke one");
    host.says("revoked one");
    assert!(ended(&mut connection));
    host.command("devices");
    host.says("no device is paired");
}

/// The command-line phone pairs with the real host from the link it shows, and the host's `devices`
/// command lists it: the whole of pairing by hand, with a program in place of a phone.
#[test]
fn a_command_line_phone_pairs_with_the_real_host_and_is_answered() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept);
    host.says("listening on");
    host.command(&format!(
        "pair by-hand control {}",
        scratch.path("project").display()
    ));
    let said = host.says("or type this link on the phone: ");
    let link = said
        .split("or type this link on the phone: ")
        .nth(1)
        .unwrap()
        .to_string();

    let written = Kept::default();
    let (finished, result) = std::sync::mpsc::channel();
    {
        let mut written = written.clone();
        std::thread::spawn(move || {
            let input = std::io::Cursor::new(
                "{\"id\":1,\"method\":\"instance.info\",\"params\":{}}\n\
                 {\"id\":2,\"method\":\"session.new\",\"params\":{}}\n",
            );
            let done = bravebot_listener::phone::pair_and_talk(&link, input, &mut written);
            finished.send(done).ok();
        });
    }
    let until = Instant::now() + Duration::from_secs(10);
    let code = loop {
        let text = written.text();
        if let Some((_, after)) = text.split_once("code: ") {
            let digits: String = after.chars().take(6).collect();
            if digits.len() == 6 {
                break digits;
            }
        }
        assert!(Instant::now() < until, "the phone showed no code: {text:?}");
        std::thread::sleep(Duration::from_millis(20));
    };
    host.says("is asking to pair as by-hand");
    host.command(&format!("confirm {code}"));
    host.says("paired by-hand");
    result
        .recv_timeout(Duration::from_secs(15))
        .unwrap()
        .unwrap();
    let text = written.text();
    assert!(
        text.lines()
            .any(|line| line.starts_with("host: ") && line.contains(r#""event":"agent.ready""#)),
        "{text}"
    );
    assert!(
        text.contains(r#""answers":["confirm","run","fetch","ask","trust"]"#),
        "{text}"
    );
    assert!(
        text.lines().any(|line| line.starts_with("host: ")
            && line.contains(r#""id":2"#)
            && line.contains(r#""code":"bad_request""#)),
        "{text}"
    );
    host.command("devices");
    host.says("by-hand control");
}

// ---------------------------------------------------------------- a model service

fn receive_request(stream: &std::net::TcpStream) -> Option<(String, Vec<u8>)> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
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
    reader.read_exact(&mut body).ok()?;
    Some((start, body))
}

fn respond(mut stream: std::net::TcpStream, kind: &str, payload: &str) {
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(response.as_bytes()).ok();
    stream.flush().ok();
}

/// A model service that writes `path` on the first round of a turn and ends the turn on the next.
fn a_model_that_writes(path: &std::path::Path) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let arguments = json!({"path": path, "contents": "written by the model"}).to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let arguments = arguments.clone();
            std::thread::spawn(move || {
                let Some((start, body)) = receive_request(&stream) else {
                    return;
                };
                if start.starts_with("GET") {
                    let models = json!([{"key": "stub-model", "display_name": "Stub",
                        "capabilities": ["tools"],
                        "options": {"access": "basic_and_premium",
                                    "long_conversation_warning_character_limit": 400_000}}]);
                    return respond(stream, "application/json", &models.to_string());
                }
                let request: Value = serde_json::from_slice(&body).unwrap();
                let results = request["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .rev()
                    .take_while(|message| message["role"] != "user")
                    .filter(|message| message["role"] == "tool")
                    .count();
                let (delta, finish) = if results == 0 {
                    (
                        json!({"role": "assistant", "tool_calls": [{"index": 0, "id": "write_file",
                            "type": "function",
                            "function": {"name": "write_file", "arguments": arguments}}]}),
                        "tool_calls",
                    )
                } else {
                    (json!({"role": "assistant", "content": "done"}), "stop")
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
    endpoint
}

/// A host listening on loopback with the model service at `endpoint`, whose one client may give no
/// answer, so a question waits on a phone, and whose workspace is declined at startup.
fn serving_host(scratch: &Scratch, kept: &Kept, endpoint: &str) -> Host {
    let mut host = Host::launch_with(
        Start {
            home: &scratch.path("home"),
            sessions_root: &scratch.path("root"),
            workspace: &scratch.path("project"),
            relay: &scratch.directory.path().join("relay.sock"),
            settings: None,
            current_dir: None,
            environment: &[
                ("BRAVE_AI_CHAT_ENDPOINT", OsStr::new(endpoint)),
                ("BRAVE_AI_CHAT_PREMIUM_ENDPOINT", OsStr::new(endpoint)),
                ("BRAVEBOT_DEFAULT_MODEL", OsStr::new("stub-model")),
            ],
            stdout: Stdio::null(),
            stderr: Box::new(kept.clone()),
            clients: &[("test", "none")],
        },
        &[],
        &[OsStr::new("--listen"), OsStr::new("127.0.0.1:0")],
    );
    let said = host.says_any(&[
        support::STARTUP_QUESTION,
        support::NOT_ASKED[0],
        support::NOT_ASKED[1],
    ]);
    if said.ends_with(support::STARTUP_QUESTION) {
        host.command("n");
    }
    host
}

/// A view update whose question waiting is of `kind`.
fn asks(kind: &'static str) -> impl Fn(&Value) -> bool {
    move |view| view["pending"]["kind"] == kind
}

/// The phone opens a session in its workspace and starts its view, and returns the session.
fn opened_by(phone: &mut Connection, project: &std::path::Path) -> String {
    let (opened, before) = said_after(phone, "session.new", &json!({"directory": project}));
    let session = opened["ok"]["session"]
        .as_str()
        .unwrap_or_else(|| panic!("{opened}"))
        .to_string();
    // The workspace was declined at startup, so the session asks, and a no keeps it inside the
    // ceiling the phone was paired with. Writes in a workspace nobody trusted are asked about.
    assert!(
        before
            .iter()
            .any(|message| message["event"] == "trust.request"),
        "{before:?}"
    );
    let declined = say(
        phone,
        "trust.reply",
        &json!({"session": session, "trusted": false}),
    );
    assert!(declined.get("ok").is_some(), "{declined}");
    let started = say(
        phone,
        "session.view.start",
        &json!({"session": session, "version": 1}),
    );
    assert!(started.get("ok").is_some(), "{started}");
    session
}

/// A `control` phone opens a real session, sends a turn, is shown the write the model asks for and
/// approves it, and the file is written. A `read` phone attached to the same session is shown the
/// same question, and its answer to it ends its connection and writes nothing.
#[test]
fn a_control_phone_runs_a_turn_and_answers_its_question_and_a_read_phone_watches() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let written = scratch.path("project").join("notes.md");
    let endpoint = a_model_that_writes(std::path::Path::new("notes.md"));
    let mut host = serving_host(&scratch, &kept, &endpoint);
    let _client = host.client();
    host.says("listening on");
    let (controller, address, key) = paired_phone(&mut host, &scratch, "controller", "control");
    let (watcher, _, _) = paired_phone(&mut host, &scratch, "watcher", "read");

    let mut phone = controller.connect(address, key).unwrap();
    let session = opened_by(&mut phone, &scratch.path("project"));
    let mut watching = watcher.connect(address, key).unwrap();
    let attached = say(
        &mut watching,
        "session.attach",
        &json!({"session": session}),
    );
    assert!(attached.get("ok").is_some(), "{attached}");

    let sent = say(
        &mut phone,
        "turn.send",
        &json!({"session": session, "prompt": "write the notes", "messageId": "m-1"}),
    );
    assert!(sent.get("ok").is_some(), "{sent}");
    let asked = event(&mut phone, "session.view.update", asks("confirm"));
    let request = asked["data"]["pending"]["request"].clone();
    let seen = event(&mut watching, "session.view.update", asks("confirm"));
    assert_eq!(seen["data"]["pending"]["request"], request);

    watching
        .send(
            &json!({"id": 9, "method": "confirm.reply",
                "params": {"session": session, "request": request, "decision": "approve"}})
            .to_string(),
        )
        .unwrap();
    assert!(ended(&mut watching), "a read phone answered");
    assert!(!written.exists(), "a read phone's answer wrote the file");

    let approved = say(
        &mut phone,
        "confirm.reply",
        &json!({"session": session, "request": request, "decision": "approve"}),
    );
    assert!(approved.get("ok").is_some(), "{approved}");
    event(&mut phone, "session.view.update", |view| {
        view["status"] == "completed"
    });
    assert_eq!(
        std::fs::read_to_string(&written).unwrap(),
        "written by the model"
    );
}

/// A `control` phone may answer the startup question of a session it opened, for that session alone:
/// it is asked with no record to keep the yes in, the yes is not kept, and the next session there is
/// asked again. The yes takes the session past the ceiling the phone was paired with, which held the
/// workspace untrusted, so the phone is stopped for it, and `devices` says where, until the person
/// types `approve`, when it is sent the session again.
#[test]
fn a_phones_trust_yes_holds_for_its_session_alone_and_stops_it_until_the_person_approves() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept);
    let mut client = host.client();
    host.says("listening on");
    let (phone, address, key) = paired_phone(&mut host, &scratch, "phone", "control");
    let mut connection = phone.connect(address, key).unwrap();

    let (opened, before) = said_after(
        &mut connection,
        "session.new",
        &json!({"directory": scratch.path("project")}),
    );
    let session = opened["ok"]["session"].as_str().unwrap().to_string();
    for field in ["keeping", "shownKeeping", "confinedLines"] {
        assert!(opened["ok"][field].is_null(), "{field}: {opened}");
    }
    let question = before
        .into_iter()
        .find(|message| message["event"] == "trust.request")
        .unwrap_or_else(|| panic!("the phone was not asked about trust: {opened}"));
    assert!(question["data"]["keeping"].is_null(), "{question}");
    assert!(question["data"]["shownKeeping"].is_null(), "{question}");
    assert!(question["data"]["confinedLines"].is_null(), "{question}");
    assert!(question["data"]["shownDirectory"].is_string(), "{question}");
    let started = say(
        &mut connection,
        "session.view.start",
        &json!({"session": session, "version": 1}),
    );
    assert!(started.get("ok").is_some(), "{started}");

    let (answered, before) = said_after(
        &mut connection,
        "trust.reply",
        &json!({"session": session, "trusted": true}),
    );
    assert_eq!(answered["ok"]["trusted"], true, "{answered}");
    assert!(answered["ok"]["kept"].is_null(), "{answered}");
    // The phone is stopped before the view says the question was answered, so before the answer.
    let stopped = before
        .into_iter()
        .find(|message| message["event"] == "session.suspended")
        .unwrap_or_else(|| panic!("the phone was not stopped: {answered}"));
    assert!(
        stopped["data"]["widened"]
            .as_array()
            .is_some_and(|widened| !widened.is_empty()),
        "{stopped}"
    );

    host.command("devices");
    host.says(&format!(
        "stopped in {session}, until you type `approve phone SESSION`"
    ));
    host.command(&format!("approve phone {session}"));
    host.says(&format!("approved phone for {session} as it stands"));
    event(&mut connection, "session.view.snapshot", |_| true);

    // Where a yes cannot be kept at all, as on a filesystem that does not say when a directory was
    // made, this shows nothing; `control_tests::a_devices_trust_yes_is_not_kept_where_a_clients_is`
    // is what pins it.
    let next_session = client.call("session.new", json!({"directory": scratch.path("project")}));
    assert!(
        next_session["remembered"].is_null(),
        "the phone's yes was kept: {next_session}"
    );
}

/// Revoking the only phone that can answer a waiting question ends its connection and refuses the
/// question, so the turn is not left waiting and the write is not made. A `read` phone watching the
/// session sees the question resolved.
#[test]
fn revoking_the_only_phone_that_can_answer_refuses_the_question_waiting() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let written = scratch.path("project").join("notes.md");
    let endpoint = a_model_that_writes(std::path::Path::new("notes.md"));
    let mut host = serving_host(&scratch, &kept, &endpoint);
    let _client = host.client();
    host.says("listening on");
    let (controller, address, key) = paired_phone(&mut host, &scratch, "controller", "control");
    let (watcher, _, _) = paired_phone(&mut host, &scratch, "watcher", "read");
    let mut phone = controller.connect(address, key).unwrap();
    let session = opened_by(&mut phone, &scratch.path("project"));
    let mut watching = watcher.connect(address, key).unwrap();
    say(
        &mut watching,
        "session.attach",
        &json!({"session": session}),
    );

    say(
        &mut phone,
        "turn.send",
        &json!({"session": session, "prompt": "write the notes", "messageId": "m-1"}),
    );
    event(&mut phone, "session.view.update", asks("confirm"));
    event(&mut watching, "session.view.update", asks("confirm"));

    host.command("revoke controller");
    host.says("revoked controller");
    assert!(ended(&mut phone));
    event(&mut watching, "session.view.update", |view| {
        view["pending"].is_null() && view["status"] == "completed"
    });
    assert!(!written.exists(), "the refused write was made");
}

/// A phone stopped for a session that connects again is refused joining it, since its new
/// connection is held to its ceiling, until the person types `approve` for it, and then it joins it.
/// A session it closes is still listed to it while it closes.
#[test]
fn a_phone_that_connects_again_after_it_was_stopped_joins_once_the_person_approves() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept);
    let _client = host.client();
    host.says("listening on");
    let (phone, address, key) = paired_phone(&mut host, &scratch, "phone", "control");
    let mut first = phone.connect(address, key).unwrap();
    let opened = say(
        &mut first,
        "session.new",
        &json!({"directory": scratch.path("project")}),
    );
    let session = opened["ok"]["session"].as_str().unwrap().to_string();
    say(
        &mut first,
        "session.view.start",
        &json!({"session": session, "version": 1}),
    );
    let (_, before) = said_after(
        &mut first,
        "trust.reply",
        &json!({"session": session, "trusted": true}),
    );
    assert!(
        before
            .iter()
            .any(|message| message["event"] == "session.suspended"),
        "{before:?}"
    );

    let mut again = phone.connect(address, key).unwrap();
    assert!(ended(&mut first), "the first connection was left open");
    let refused = say(&mut again, "session.attach", &json!({"session": session}));
    assert_eq!(refused["error"]["code"], "not_allowed", "{refused}");
    host.command("devices");
    host.says(&format!(
        "kept out of {session}, until you type `approve phone SESSION`"
    ));
    host.command(&format!("approve phone {session}"));
    host.says(&format!(
        "approved phone for {session} as it stands; phone may join it now"
    ));
    let (joined, before) = said_after(&mut again, "session.attach", &json!({"session": session}));
    assert!(joined.get("ok").is_some(), "{joined}");
    assert!(
        before
            .iter()
            .any(|message| message["event"] == "session.view.snapshot"),
        "{before:?}"
    );

    let closed = say(&mut again, "session.close", &json!({"session": session}));
    assert!(closed.get("ok").is_some(), "{closed}");
    let info = say(&mut again, "instance.info", &json!({}));
    assert_eq!(info["ok"]["sessions"][0]["session"], session, "{info}");
}

/// Decision 18: the person who answers yes to the startup question on the computer may let each
/// paired phone watching the session go on seeing it in the same step. A phone named in the yes is
/// not stopped and is sent the session as it goes on; one not named is stopped as before. The client
/// on the computer is told which phones watch as they join and as one is stopped.
#[test]
fn a_trust_yes_on_the_computer_lets_the_phones_it_names_go_on_seeing_the_session() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept);
    let mut client = host.client();
    host.says("listening on");
    let session =
        client.call("session.new", json!({"directory": scratch.path("project")}))["session"]
            .as_str()
            .unwrap()
            .to_string();
    client.call(
        "session.view.start",
        json!({"session": session, "version": 1}),
    );
    let (named, address, key) = paired_phone(&mut host, &scratch, "named", "read");
    let (other, _, _) = paired_phone(&mut host, &scratch, "other", "read");
    let mut named = named.connect(address, key).unwrap();
    let mut other = other.connect(address, key).unwrap();
    // `other` joins first, so no list the client is told before the stop is `named` alone.
    for phone in [&mut other, &mut named] {
        let joined = say(phone, "session.attach", &json!({"session": session}));
        assert!(joined.get("ok").is_some(), "{joined}");
    }
    // The client on the computer is told which phones watch, as each joins.
    client.until(|message| {
        message["event"] == "session.devices"
            && message["data"]["devices"] == json!(["named", "other"])
    });

    let answered = client.answered(
        "trust.reply",
        json!({"session": session, "trusted": true, "devices": ["named"]}),
    );
    assert_eq!(answered["ok"]["trusted"], true, "{answered}");
    event(&mut other, "session.suspended", |_| true);
    let shown = event(&mut named, "session.view.update", |_| true);
    assert_ne!(shown["data"]["status"], "awaiting_trust", "{shown}");

    // The stopped phone no longer watches, which the client is told when it is stopped. Waited on
    // for less than the 45 seconds after which the silent phone's connection would end and tell it
    // the same.
    assert!(
        client
            .within(Duration::from_secs(10), |message| {
                message["event"] == "session.devices"
                    && message["data"]["devices"] == json!(["named"])
            })
            .is_some(),
        "the client was not told the stopped phone no longer watches"
    );
}
