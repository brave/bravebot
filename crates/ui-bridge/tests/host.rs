// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The host over a channel, without a model or a home: what it refuses, who it says it is, and
//! what it does with a line that is too long or a client that returns.
//!
//! Sessions, the store and a turn are in `host_process.rs`, which gives the host a home of its own.

#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

use bravebot_ui_bridge::allowlist::Answer;
use bravebot_ui_bridge::host::{Ended, Host, MAX_LINE, Setup};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(30);

/// How long a client's reader waits in one read before it looks at whether the client has left.
const LOOK: Duration = Duration::from_millis(20);

fn a_host(workspaces: Vec<std::path::PathBuf>) -> Host {
    Host::new(Setup {
        workspaces,
        settings: None,
        inspection: "refused",
    })
}

/// A client of a host running on a thread, and the host back when the client has gone.
struct Client {
    stream: UnixStream,
    said: mpsc::Receiver<Value>,
    reading: JoinHandle<()>,
    leaving: Arc<AtomicBool>,
    served: JoinHandle<(Host, Ended)>,
    next: u64,
}

impl Client {
    /// A client that may give every answer.
    fn attach(host: Host) -> Self {
        Self::attach_giving(host, &Answer::ALL)
    }

    /// A client that may give only `answers`.
    fn attach_giving(host: Host, answers: &'static [Answer]) -> Self {
        let (near, far) = UnixStream::pair().unwrap();
        // The reader ends by looking at `leaving` between reads. A read that waits for the
        // socket to be shut down can stay blocked on macOS.
        near.set_read_timeout(Some(LOOK)).unwrap();
        let mut reader = BufReader::new(near.try_clone().unwrap());
        let (sender, said) = mpsc::channel();
        let leaving = Arc::new(AtomicBool::new(false));
        let gone = Arc::clone(&leaving);
        let reading = std::thread::spawn(move || {
            let mut line = Vec::new();
            while !gone.load(Ordering::SeqCst) {
                match reader.read_until(b'\n', &mut line) {
                    Ok(0) => return,
                    Ok(_) if line.ends_with(b"\n") => {
                        if let Ok(value) = serde_json::from_slice::<Value>(&line) {
                            let _ = sender.send(value);
                        }
                        line.clear();
                    }
                    // The connection ended inside a line; the next read says so.
                    Ok(_) => {}
                    // The wait is over. What has come of a line is kept for the next read.
                    Err(error)
                        if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    Err(_) => return,
                }
            }
        });
        let served = std::thread::spawn(move || {
            let ended = host
                .serve(far, "test", answers)
                .expect("the channel serves");
            (host, ended)
        });
        Self {
            stream: near,
            said,
            reading,
            leaving,
            served,
            next: 0,
        }
    }

    fn answered(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        let line = json!({"id": id, "method": method, "params": params});
        writeln!(self.stream, "{line}").unwrap();
        loop {
            let message = self.said.recv_timeout(PATIENCE).expect("an answer");
            if message["id"] == id {
                return message;
            }
        }
    }

    /// What the host said to this client before it answered a request, the answer last.
    fn said_before_answering(&mut self, method: &str, params: Value) -> Vec<Value> {
        self.next += 1;
        let id = self.next;
        let line = json!({"id": id, "method": method, "params": params});
        writeln!(self.stream, "{line}").unwrap();
        let mut said = Vec::new();
        loop {
            let message = self.said.recv_timeout(PATIENCE).expect("an answer");
            let answered = message["id"] == id;
            said.push(message);
            if answered {
                return said;
            }
        }
    }

    /// The client goes away, and the host comes back with how the connection ended.
    ///
    /// The client closes its end and does not shut it down: on macOS a shutdown can leave the host
    /// blocked in its read, and then this wait never ends. The reader thread holds another
    /// descriptor for the same socket, so it stops first and the connection closes with the last.
    fn leave(self) -> (Host, Ended) {
        self.leaving.store(true, Ordering::SeqCst);
        self.reading.join().expect("the reader did not panic");
        drop(self.stream);
        let waited = Instant::now();
        while !self.served.is_finished() {
            assert!(
                waited.elapsed() < PATIENCE,
                "the host did not see the client close its end"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        self.served.join().expect("the host did not panic")
    }
}

/// Which host a client reaches is something it can tell, and a host that starts again is another.
#[test]
fn each_host_has_an_instance_of_its_own_and_says_it_without_its_state_directory() {
    let mut client = Client::attach(a_host(Vec::new()));
    let info = client.answered("agent.info", json!({}));
    let first = info["ok"]["instance"].as_str().expect("an instance");
    assert!(!first.is_empty());
    assert_eq!(info["ok"]["inspection"], "refused");
    assert!(
        info["ok"].get("home").is_none(),
        "the state directory leaked: {info}"
    );
    let listed = client.answered("instance.info", json!({}));
    assert_eq!(listed["ok"]["instance"], first);
    assert_eq!(listed["ok"]["sessions"], json!([]));
    let (host, _) = client.leave();
    assert_eq!(host.instance(), first);

    let other = a_host(Vec::new());
    assert_ne!(other.instance(), first, "two hosts shared an instance");
}

/// The ready event is the first thing a client reads. It carries the same facts, and no path.
#[test]
fn the_ready_event_names_the_instance_and_not_the_state_directory() {
    let mut client = Client::attach(a_host(Vec::new()));
    let ready = loop {
        let message = client.said.recv_timeout(PATIENCE).expect("a message");
        if message["event"] == "agent.ready" {
            break message;
        }
    };
    assert!(ready["data"].get("home").is_none(), "{ready}");
    client.answered("instance.info", json!({}));
    client.leave();
}

#[test]
fn a_method_the_host_does_not_offer_is_refused_and_does_nothing() {
    let mut client = Client::attach(a_host(Vec::new()));
    for (method, params) in [
        ("session.list", json!({})),
        ("settings.select", json!({"path": "/tmp/anything.json"})),
        ("session.open", json!({"directory": "/", "id": "x"})),
        ("doctor", json!({})),
        ("a.method.nobody.has", json!({})),
    ] {
        let answered = client.answered(method, params);
        assert_eq!(
            answered["error"]["code"], "not_allowed",
            "{method}: {answered}"
        );
        assert!(
            answered.get("ok").is_none(),
            "{method} was served: {answered}"
        );
    }
    client.leave();
}

/// The Tip of the Day preference is the person's at the window: a client of the host is refused
/// both methods through the host's request gate, the setter with the value that turns tips off
/// too, and is answered with no result. The faults this rejects are a method moved to the offered
/// list and one dropped from the denied list, which `host_allowlist.rs` reads as a table and does
/// not send.
#[test]
fn the_tip_of_the_day_methods_are_refused_to_a_client_of_the_host() {
    let mut client = Client::attach(a_host(Vec::new()));
    for (method, params) in [
        ("tip_of_the_day.get", json!({})),
        ("tip_of_the_day.set", json!({"enabled": false})),
        ("tip_of_the_day.set", json!({"enabled": true})),
    ] {
        let answered = client.answered(method, params.clone());
        assert_eq!(
            answered["error"]["code"], "not_allowed",
            "{method} {params}: {answered}"
        );
        assert!(
            answered.get("ok").is_none(),
            "{method} {params} was served: {answered}"
        );
    }
    client.leave();
}

/// A reply that gives an answer the person did not let this client give is refused before the
/// bridge sees it, whatever it names. One the client may give goes on to the bridge, which finds
/// no such session. A host that checked only the method would let a client without `trust`
/// answer the startup question.
#[test]
fn a_reply_the_client_may_not_give_is_refused_before_the_bridge_reads_it() {
    let mut client = Client::attach_giving(a_host(Vec::new()), &[Answer::Confirm]);
    for (method, params) in [
        ("trust.reply", json!({"session": "s1", "trusted": true})),
        (
            "run.reply",
            json!({"session": "s1", "request": 1, "decision": "approve"}),
        ),
        (
            "fetch.reply",
            json!({"session": "s1", "request": 1, "decision": "approve"}),
        ),
        (
            "ask.reply",
            json!({"session": "s1", "request": 1, "answers": []}),
        ),
    ] {
        let answered = client.answered(method, params);
        assert_eq!(
            answered["error"]["code"], "not_allowed",
            "{method}: {answered}"
        );
    }
    let allowed = client.answered(
        "confirm.reply",
        json!({"session": "s1", "request": 1, "decision": "approve"}),
    );
    assert_eq!(allowed["error"]["code"], "no_such_session", "{allowed}");
    client.leave();
}

/// `instance.info` tells a client which answers it may give, so it can show only the questions it
/// can answer. Two clients of one host with different answers are told their own.
#[test]
fn instance_info_names_the_answers_of_the_client_that_asks() {
    let mut first = Client::attach_giving(a_host(Vec::new()), &[Answer::Confirm, Answer::Trust]);
    let said = first.answered("instance.info", json!({}));
    assert_eq!(said["ok"]["answers"], json!(["confirm", "trust"]), "{said}");
    let (host, _) = first.leave();
    let mut second = Client::attach_giving(host, &[]);
    let said = second.answered("instance.info", json!({}));
    assert_eq!(said["ok"]["answers"], json!([]), "{said}");
    second.leave();
}

#[test]
fn a_session_cannot_be_opened_outside_the_workspaces() {
    let configured = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let link = configured.path().join("to-elsewhere");
    std::os::unix::fs::symlink(elsewhere.path(), &link).unwrap();
    let mut client = Client::attach(a_host(vec![configured.path().to_path_buf()]));

    for directory in [
        elsewhere.path().to_path_buf(),
        link,
        configured
            .path()
            .join("..")
            .join(elsewhere.path().file_name().unwrap()),
        configured.path().join("does-not-exist"),
        std::path::PathBuf::from("/"),
    ] {
        let answered = client.answered("session.new", json!({"directory": directory}));
        assert_eq!(
            answered["error"]["code"],
            "not_allowed",
            "{}: {answered}",
            directory.display()
        );
    }
    let listed = client.answered("instance.info", json!({}));
    assert_eq!(
        listed["ok"]["sessions"],
        json!([]),
        "a refused open left a session"
    );
    client.leave();
}

/// A `directory` that spells a network path is refused for being one before the host asks the file
/// system about it, since on Windows `canonicalize` of a share connects to the host it names. The
/// last spelling is the configured workspace behind a second leading separator, which a Unix file
/// system resolves to that workspace, so a host that canonicalized first would open a session in
/// it. The message names the network path, which the refusal for a directory that is not a
/// workspace does not.
#[test]
fn a_session_directory_that_spells_a_network_path_is_refused_before_the_file_system_is_asked() {
    let configured = tempfile::tempdir().unwrap();
    let workspace = configured.path().canonicalize().unwrap();
    let mut client = Client::attach(a_host(vec![workspace.clone()]));

    for directory in [
        r"\\host\share\x".to_string(),
        "//host/share/x".to_string(),
        r"\\?\UNC\host\share\x".to_string(),
        r"\\.\pipe\x".to_string(),
        format!("/{}", workspace.display()),
    ] {
        let answered = client.answered("session.new", json!({"directory": directory}));
        assert_eq!(
            answered["error"]["code"], "not_allowed",
            "{directory}: {answered}"
        );
        assert!(
            answered["error"]["message"]
                .as_str()
                .unwrap()
                .contains("network path"),
            "{directory}: {answered}"
        );
    }
    let listed = client.answered("instance.info", json!({}));
    assert_eq!(
        listed["ok"]["sessions"],
        json!([]),
        "a refused open left a session"
    );
    client.leave();
}

/// A client that sends a line that never ends cannot make the host buffer it without bound. The
/// connection ends, and a request that fits is not affected by an earlier one that did not.
#[test]
fn a_line_that_does_not_end_ends_the_connection() {
    let mut client = Client::attach(a_host(Vec::new()));
    client.answered("instance.info", json!({}));
    let chunk = vec![b'a'; 1024 * 1024];
    // One byte past the limit, with no newline. The peer may close its end while this is still
    // being written, so a failed write is the host having stopped reading.
    for _ in 0..=(MAX_LINE / chunk.len()) {
        if client.stream.write_all(&chunk).is_err() {
            break;
        }
    }
    let _ = client.stream.write_all(b"a");
    let (_, ended) = client.leave();
    assert_eq!(ended, Ended::Oversized);
}

/// A line of the largest size is read, so the limit is not met by a request that fits.
#[test]
fn a_request_at_the_limit_is_read() {
    let mut client = Client::attach(a_host(Vec::new()));
    let padding = "x".repeat(MAX_LINE - 100);
    let answered = client.answered("instance.info", json!({ "padding": padding }));
    assert_eq!(answered["error"]["code"], "not_allowed");
    assert!(
        answered["error"]["message"]
            .as_str()
            .unwrap()
            .contains("padding"),
        "the request was not read whole: {answered}"
    );
    let (_, ended) = client.leave();
    assert_eq!(ended, Ended::Closed);
}

/// The host is what persists: a client that leaves and one that comes after it reach the same
/// instance.
#[test]
fn a_second_client_reaches_the_host_the_first_left() {
    let mut first = Client::attach(a_host(Vec::new()));
    let instance = first.answered("instance.info", json!({}))["ok"]["instance"].clone();
    let (host, ended) = first.leave();
    assert_eq!(ended, Ended::Closed);

    let mut second = Client::attach(host);
    let again = second.answered("instance.info", json!({}))["ok"]["instance"].clone();
    assert_eq!(again, instance);
    second.leave();
}

/// Clients connected at once are each served, and each is told once that the host is ready: the
/// ready event of a client that connects later does not reach one already connected.
#[test]
fn clients_connected_at_once_are_each_served_and_each_told_once_that_the_host_is_ready() {
    let host = a_host(Vec::new());
    let mut first = Client::attach_giving(host.clone(), &[Answer::Confirm]);
    let before = first.said_before_answering("instance.info", json!({}));
    assert!(
        before
            .iter()
            .any(|message| message["event"] == "agent.ready"),
        "{before:?}"
    );
    let mut second = Client::attach_giving(host.clone(), &[Answer::Trust]);
    let said = second.answered("instance.info", json!({}));
    assert_eq!(said["ok"]["answers"], json!(["trust"]), "{said}");
    let before = first.said_before_answering("instance.info", json!({}));
    assert!(
        before
            .iter()
            .all(|message| message["event"] != "agent.ready"),
        "the first client was told again that the host is ready: {before:?}"
    );
    first.leave();
    second.leave();
}

/// A client that leaves takes none of the others with it.
#[test]
fn a_client_leaving_leaves_the_others_served() {
    let host = a_host(Vec::new());
    let first = Client::attach(host.clone());
    let mut second = Client::attach(host.clone());
    second.answered("instance.info", json!({}));
    let (_, ended) = first.leave();
    assert_eq!(ended, Ended::Closed);
    let said = second.answered("instance.info", json!({}));
    assert_eq!(said["ok"]["instance"], host.instance(), "{said}");
    second.leave();
}

/// A client that stops reading must not stop the host: the host is blocked writing to it, so it
/// would never read the client's end of the connection or see it go. Here the client sends more
/// than the replies can fit in the socket, reads none of them, and closes its sending side.
///
/// The host gives up on the client when its write waits too long, and the thread reading the
/// channel finds the connection no longer attached the next time its read waits out the poll. The
/// wait is bounded by that, and does not depend on the shutdown of the channel waking the read.
#[test]
fn a_client_that_never_reads_does_not_wedge_the_host() {
    let (near, far) = UnixStream::pair().unwrap();
    let host = a_host(Vec::new());
    let (ended, ending) = mpsc::channel();
    std::thread::spawn(move || {
        let outcome = host
            .serve(far, "test", &Answer::ALL)
            .expect("the channel serves");
        let _ = ended.send(outcome);
    });
    let mut writer = near.try_clone().unwrap();
    std::thread::spawn(move || {
        let line = json!({"id": 1, "method": "instance.info", "params": {}}).to_string();
        for _ in 0..20_000 {
            if writeln!(writer, "{line}").is_err() {
                return;
            }
        }
        let _ = writer.shutdown(std::net::Shutdown::Write);
    });
    let outcome = ending
        .recv_timeout(Duration::from_secs(40))
        .expect("the host never got past writing to a client that does not read");
    assert_eq!(
        outcome,
        Ended::Unwritable,
        "requests went on being executed with nobody able to hear the answers"
    );
    drop(near);
}

/// A request cut off by the client going away is not run, whether or not what arrived happens to
/// parse: nobody is left to hear the answer, and a half-sent request must not behave differently
/// from one that does not parse.
///
/// The client ends with a half-close, so the host sees the end of its input and the client's own
/// end stays open. Both waits are bounded: the host ends the connection as closed by looking at its
/// channel again after each wait, and does not need the half-close to wake a read that is blocked.
#[test]
fn a_last_line_with_no_newline_is_not_run() {
    let (near, far) = UnixStream::pair().unwrap();
    near.set_read_timeout(Some(PATIENCE)).unwrap();
    let host = a_host(Vec::new());
    let (ended, ending) = mpsc::channel();
    std::thread::spawn(move || {
        let outcome = host
            .serve(far, "test", &Answer::ALL)
            .expect("the channel serves");
        ended.send(outcome).ok();
    });
    let mut writer = near.try_clone().unwrap();
    write!(
        writer,
        r#"{{"id": 7, "method": "instance.info", "params": {{}}}}"#
    )
    .unwrap();
    writer.shutdown(std::net::Shutdown::Write).unwrap();

    let said: Vec<Value> = BufReader::new(&near)
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str(&line).ok())
        .collect();
    assert_eq!(
        ending.recv_timeout(PATIENCE),
        Ok(Ended::Closed),
        "the host did not end the connection of a client that closed its sending side"
    );
    assert!(
        said.iter().all(|message| message["id"] != 7),
        "a request with no end of line was answered: {said:?}"
    );
}
