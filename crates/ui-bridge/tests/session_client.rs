// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The phone's Rust client against the real host: it pairs with the certificate its core built,
//! keeps a paired connection through heartbeats and its own keepalive, joins a session from the
//! snapshot and settles a send whose answer the connection lost, and tells a refused join apart.
//!
//! The listener's test phone carries the lines over TLS and gives the exporter value, which a
//! phone's platform gives the client; it shows the certificate the client's core built. These tests
//! show the host's side, the client's framing, its certificate, its pairing proof and its grant.
//! They do not show the phone's pin check or a platform's TLS stack, which the phone apps test.

#![cfg(unix)]
#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]
#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use bravebot_listener::identity::{Identity, IdentityError};
use bravebot_listener::phone::{Connection, Phone};
use bravebot_session_client::link::{
    Attempt, Backoff, Connector, KeptOutcome, Link, LinkEvent, LinkOptions, LinkState, NotAccepted,
};
use bravebot_session_client::pairing::{
    self, EXPORTER_CONTEXT, EXPORTER_LABEL, KeptSend, PairingRecord, PairingRequest, Storage,
};
use bravebot_session_client::{
    Client, ClientError, Decision, JoinRefusal, Keepalive, MessageStatus, Options, RefusalReason,
    Timer, Transport, WeakClient, Workspace,
};
use std::ffi::OsStr;
use std::future::Future;
use std::io::Write;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::pin;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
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

/// A host listening on loopback, its one client connected, its startup question declined, and
/// `environment` beside what every host here is started with.
fn listening_host(scratch: &Scratch, kept: &Kept, environment: &[(&str, &OsStr)]) -> Host {
    host_on(
        scratch,
        kept,
        environment,
        support::ONE_CLIENT,
        "127.0.0.1:0",
    )
}

/// As [`listening_host`], listening on `listen` and with `clients` as its clients.
fn host_on(
    scratch: &Scratch,
    kept: &Kept,
    environment: &[(&str, &OsStr)],
    clients: &[(&str, &str)],
    listen: &str,
) -> Host {
    let mut host = Host::launch_with(
        Start {
            home: &scratch.path("home"),
            sessions_root: &scratch.path("root"),
            workspace: &scratch.path("project"),
            relay: &scratch.directory.path().join("relay.sock"),
            settings: None,
            current_dir: None,
            environment,
            stdout: Stdio::null(),
            stderr: Box::new(kept.clone()),
            clients,
        },
        &[],
        &[OsStr::new("--listen"), OsStr::new(listen)],
    );
    host.decline_at_startup();
    host
}

/// Run `future` on this thread, polling it again each time it is woken, within the test's patience.
fn block_on<F: Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    let until = Instant::now() + support::PATIENCE;
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        assert!(Instant::now() < until, "the client's answer did not come");
        std::thread::park_timeout(Duration::from_millis(50));
    }
}

/// The test phone's connection as the client's transport. A thread reads it and passes each line to
/// the client, answering nothing itself, until the host ends it or the test cuts it.
struct Wire {
    connection: Mutex<Connection>,
    /// Set to stop the thread reading, so a request goes out and its answer is never read.
    deaf: AtomicBool,
    /// The thread reading, until `stop_reading` has seen it return.
    reader: Mutex<Option<std::thread::JoinHandle<()>>>,
    /// The connection's socket, shut down to close it while the thread reads.
    socket: Option<std::net::TcpStream>,
}

impl Wire {
    /// Stop the thread reading and wait until it has returned, so no later line reaches the client.
    fn stop_reading(&self) {
        self.deaf.store(true, Ordering::SeqCst);
        let reader = self.reader.lock().unwrap().take().unwrap();
        let until = Instant::now() + support::PATIENCE;
        while !reader.is_finished() {
            assert!(Instant::now() < until, "the reading thread did not stop");
            std::thread::sleep(Duration::from_millis(5));
        }
        reader.join().unwrap();
    }
}

impl Transport for Wire {
    fn write_line(&self, line: &str) -> Result<(), String> {
        let mut connection = self.connection.lock().map_err(|_| "poisoned".to_owned())?;
        connection
            .send(line.trim_end_matches('\n'))
            .map_err(|error| error.to_string())
    }

    /// Shut the socket down, so the thread reading finds the end and tells the client.
    fn close(&self) {
        if let Some(socket) = &self.socket {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a socket the host already closed refuses the shutdown, and is closed either way"
            )]
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// A timer that runs each deadline on a thread of its own, after its time, unless it was cancelled.
struct Threads;

impl Timer for Threads {
    fn schedule(
        &self,
        after: Duration,
        fire: Box<dyn FnOnce() + Send>,
    ) -> Box<dyn FnOnce() + Send> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&cancelled);
        std::thread::spawn(move || {
            std::thread::sleep(after);
            if !seen.load(Ordering::SeqCst) {
                fire();
            }
        });
        Box::new(move || cancelled.store(true, Ordering::SeqCst))
    }
}

/// A pairing and sends kept in memory, as the platform's storage keeps them.
#[derive(Default)]
struct Memory(Mutex<Option<PairingRecord>>, Mutex<Vec<KeptSend>>);

impl Storage for Memory {
    fn keep_pairing(&self, record: &PairingRecord) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(record.clone());
        Ok(())
    }
    fn pairing(&self) -> Result<Option<PairingRecord>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn keep_send(&self, send: &KeptSend) -> Result<(), String> {
        let mut sends = self.1.lock().unwrap();
        sends.retain(|kept| kept.message_id != send.message_id);
        sends.push(send.clone());
        Ok(())
    }
    fn forget_send(&self, message_id: &str) -> Result<(), String> {
        self.1
            .lock()
            .unwrap()
            .retain(|kept| kept.message_id != message_id);
        Ok(())
    }
    fn kept_sends(&self) -> Result<Vec<KeptSend>, String> {
        Ok(self.1.lock().unwrap().clone())
    }
}

/// The client over `connection`, reading it on a thread of its own, with a keepalive of `every`.
fn client_over(
    connection: Connection,
    project: &std::path::Path,
    every: Option<Duration>,
) -> (Client, Arc<Wire>) {
    let wire = wire_for(connection);
    let options = Options {
        workspaces: vec![Workspace {
            id: "project".into(),
            name: "Project".into(),
            directory: project.display().to_string(),
        }],
        keepalive: every.map(|every| Keepalive {
            every,
            timer: Arc::new(Threads),
        }),
        ..Options::default()
    };
    let client = Client::new(wire.clone(), options);
    read_into(&wire, &client);
    (client, wire)
}

/// The test phone's connection as a transport, not yet read.
fn wire_for(connection: Connection) -> Arc<Wire> {
    let socket = connection.socket().ok();
    Arc::new(Wire {
        connection: Mutex::new(connection),
        deaf: AtomicBool::new(false),
        reader: Mutex::new(None),
        socket,
    })
}

/// Read `wire` on a thread of its own, passing each line to `client`, until the host ends the
/// connection or the test cuts it.
fn read_into(wire: &Arc<Wire>, client: &Client) {
    let (reading, weak): (Arc<Wire>, WeakClient) = (wire.clone(), client.downgrade());
    let reader = std::thread::spawn(move || {
        loop {
            if reading.deaf.load(Ordering::SeqCst) {
                return;
            }
            let heard = {
                let mut connection = reading.connection.lock().unwrap();
                connection.receive_within(Duration::from_millis(20))
            };
            let Some(client) = weak.upgrade() else { return };
            match heard {
                Ok(Some(line)) => client.receive(format!("{line}\n").as_bytes()),
                Ok(None) => {
                    client.transport_closed("the host ended the connection");
                    return;
                }
                // Nothing came: let a write in before reading again, since the lock is not fair.
                Err(_) => std::thread::sleep(Duration::from_millis(2)),
            }
        }
    });
    *wire.reader.lock().unwrap() = Some(reader);
}

/// A phone whose certificate the client's core built around the phone's key.
fn a_phone_the_core_certified() -> Phone {
    let identity = Identity::generate_with(|point, sign| {
        pairing::phone_certificate(point, sign).map_err(|_| IdentityError::Key)
    })
    .unwrap();
    Phone::with_identity(identity)
}

/// Pair a phone through the Rust client, as `name` with `grant`, and return it with what it kept.
fn paired_through_the_client(
    host: &mut Host,
    scratch: &Scratch,
    name: &str,
    grant: &str,
) -> (Phone, PairingRecord) {
    host.command(&format!(
        "pair {name} {grant} {}",
        scratch.path("project").display()
    ));
    let said = host.says("or type this link on the phone: ");
    let link = said
        .split("or type this link on the phone: ")
        .nth(1)
        .unwrap()
        .trim();
    let invitation = pairing::read_invitation(link).unwrap();
    let phone = a_phone_the_core_certified();
    let address = invitation.addresses[0];
    let connection = phone.connect(address, invitation.host).unwrap();
    let exporter = connection
        .exporter(EXPORTER_LABEL, Some(EXPORTER_CONTEXT))
        .unwrap();
    let host_certificate = connection.host_certificate().unwrap();
    let (client, _wire) = client_over(connection, &scratch.path("project"), None);
    let storage = Arc::new(Memory::default());
    let request = PairingRequest {
        invitation: &invitation,
        address,
        exporter,
        phone_certificate: phone.certificate(),
        host_certificate: &host_certificate,
        label: Some("a phone"),
        key_alias: "phone-key",
    };
    let pairing = client.begin_pairing(&request, storage.clone()).unwrap();
    host.says(&format!("is asking to pair as {name}"));
    host.command(&format!("confirm {}", pairing.code()));
    host.says(&format!("paired {name}"));
    let record = block_on(pairing.paired()).unwrap();
    assert_eq!(storage.pairing().unwrap(), Some(record.clone()));
    (phone, record)
}

/// Connect again as a paired phone, with the address and pin the pairing kept.
fn reconnect(
    phone: &Phone,
    record: &PairingRecord,
    scratch: &Scratch,
    every: Option<Duration>,
) -> (Client, Arc<Wire>) {
    let connection = phone.connect(record.address, record.pin).unwrap();
    client_over(connection, &scratch.path("project"), every)
}

/// The client pairs with the host using the proof and the code the host checks, and the certificate
/// its core built around the phone's key; the host pairs the phone under the name the person typed,
/// and the phone connects again with what it kept and is served as that device.
#[test]
fn the_client_pairs_with_the_host_and_is_served_with_the_certificate_its_core_built() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept, &[]);
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "read");
    assert_eq!(record.label.as_deref(), Some("a phone"));
    assert_eq!(record.key_alias, "phone-key");
    let (client, _wire) = reconnect(&phone, &record, &scratch, None);
    let instance = block_on(client.instance()).unwrap();
    assert!(
        instance.answers.is_empty(),
        "a read phone was given answers: {instance:?}"
    );
    host.command("devices");
    host.says("phone read");
}

/// A read phone that sends nothing but its answers to the host's heartbeats keeps its connection
/// through several heartbeat periods past the silence limit, which the host's test build shortens.
#[test]
fn a_phone_that_answers_the_hosts_heartbeats_keeps_its_connection() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let silence = [("BRAVEBOT_TEST_DEVICE_SILENCE_MS", OsStr::new("2000"))];
    let mut host = listening_host(&scratch, &kept, &silence);
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "read");
    let (client, _wire) = reconnect(&phone, &record, &scratch, None);
    std::thread::sleep(Duration::from_millis(6000));
    assert!(
        !client.closed(),
        "a phone that answered the heartbeats was ended"
    );
    assert!(block_on(client.instance()).is_ok());
}

/// Where the host sends no heartbeat before the silence is up, as it does not while a turn's events
/// keep it writing, the phone's own keepalive is what keeps its connection, and a phone without one
/// is ended when the silence is up.
#[test]
fn the_keepalive_keeps_a_phone_the_host_sends_no_heartbeat() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let silence = [("BRAVEBOT_TEST_DEVICE_SILENCE_MS", OsStr::new("2000,60000"))];
    let mut host = listening_host(&scratch, &kept, &silence);
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "read");
    let (kept_alive, _wire) =
        reconnect(&phone, &record, &scratch, Some(Duration::from_millis(200)));
    // A phone asks for what the host holds when it connects; its keepalive starts after that.
    assert!(block_on(kept_alive.instance()).is_ok());
    std::thread::sleep(Duration::from_millis(6000));
    assert!(
        !kept_alive.closed(),
        "a phone writing its keepalive was ended"
    );
    assert!(block_on(kept_alive.instance()).is_ok());
    let connected = Instant::now();
    let (silent, _wire) = reconnect(&phone, &record, &scratch, None);
    let until = connected + Duration::from_secs(15);
    while !silent.closed() {
        assert!(
            Instant::now() < until,
            "a phone that wrote nothing was kept past the silence"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // Ended by the silence limit, which is 2 seconds, and not at once for another reason.
    assert!(
        connected.elapsed() >= Duration::from_millis(1900),
        "ended after {:?}",
        connected.elapsed()
    );
}

/// A control phone opens a session and sends a turn, and the connection is cut before the send's
/// answer is read: the send fails naming its message id. Connected again, the phone joins the
/// session from the snapshot the host sends, and a lookup of the id says the host accepted it.
#[test]
fn a_phone_that_connects_again_joins_from_the_snapshot_and_settles_a_send_cut_off() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    // A model service no turn reaches, since only the host's taking of the send is read. Without
    // one, a build with no service built in refuses the send.
    let nowhere = OsStr::new("http://127.0.0.1:9");
    let mut host = listening_host(
        &scratch,
        &kept,
        &[
            ("BRAVE_AI_CHAT_ENDPOINT", nowhere),
            ("BRAVE_AI_CHAT_PREMIUM_ENDPOINT", nowhere),
            ("BRAVEBOT_DEFAULT_MODEL", OsStr::new("stub-model")),
        ],
    );
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    let (first, wire) = reconnect(&phone, &record, &scratch, None);
    let session = block_on(first.create_session("project")).unwrap();
    block_on(session.answer_trust(false, &[])).unwrap();
    let id = session.id().to_owned();

    wire.stop_reading();
    let sending = session.send("are you there");
    let mut sending = pin!(sending);
    let mut context = Context::from_waker(Waker::noop());
    assert!(sending.as_mut().poll(&mut context).is_pending());
    // The host's answer is read here, out of the client's sight, so the host has taken the send
    // before the phone connects again, which ends this connection.
    let until = Instant::now() + support::PATIENCE;
    loop {
        let heard = wire
            .connection
            .lock()
            .unwrap()
            .receive_within(Duration::from_millis(100));
        match heard {
            Ok(Some(line)) => {
                let answer: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
                if answer.get("id").is_some() {
                    assert!(
                        answer["ok"]["turn"].is_number(),
                        "the send was refused: {line}"
                    );
                    break;
                }
            }
            Ok(None) => panic!("the host ended the connection before it answered the send"),
            Err(_) => assert!(Instant::now() < until, "the host did not answer the send"),
        }
    }
    first.transport_closed("cut before the answer");
    let Poll::Ready(Err(ClientError::UnknownSend { message_id, .. })) =
        sending.as_mut().poll(&mut context)
    else {
        panic!("a send whose answer was cut off was not reported as unknown");
    };
    drop(wire);

    let (again, _wire) = reconnect(&phone, &record, &scratch, None);
    let instance = block_on(again.instance()).unwrap();
    assert!(
        instance.sessions.iter().any(|held| held.session == id),
        "{instance:?}"
    );
    let joined = block_on(again.attach(&id)).unwrap();
    let view = joined.view().unwrap();
    assert!(view.ended.is_none(), "{view:?}");
    let status = block_on(joined.message_status(&message_id)).unwrap();
    assert!(
        matches!(status, MessageStatus::Accepted { .. }),
        "{status:?}"
    );
}

/// A control phone's yes to the startup question widens its session past its ceiling and stops it
/// there. Connected again, its join is refused as stopped until the person approves it on the host,
/// and once the person types `approve` the phone's Join again succeeds.
#[test]
fn a_join_refused_as_stopped_succeeds_once_the_person_approves_it() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept, &[]);
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    let (first, _wire) = reconnect(&phone, &record, &scratch, None);
    let session = block_on(first.create_session("project")).unwrap();
    block_on(session.answer_trust(true, &[])).unwrap();
    let id = session.id().to_owned();

    let (again, _wire) = reconnect(&phone, &record, &scratch, None);
    let refused = block_on(again.attach(&id)).err().unwrap();
    assert!(
        matches!(
            refused,
            ClientError::JoinRefused {
                reason: JoinRefusal::StoppedUntilApproved,
                ..
            }
        ),
        "{refused:?}"
    );
    host.command(&format!("approve phone {id}"));
    host.says(&format!("approved phone for {id}"));
    let joined = block_on(again.attach(&id)).unwrap();
    assert!(joined.view().is_some());
}

/// Whether the host's `devices` command lists the paired phone as stopped in a session. The host
/// writes a device's `stopped in` line, if it has one, before the line of its ceiling that names the
/// project directory, so the listing is read to that line with a deadline, and a host that never
/// says it fails here with what it did say.
fn listed_as_stopped(host: &mut Host) -> bool {
    host.command("devices");
    host.says("phone control");
    let deadline = Instant::now() + support::PATIENCE;
    let mut heard = Vec::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match host.said.recv_timeout(left) {
            Ok(line) if line.contains(THE_PROJECT_LINE) => {
                return heard
                    .iter()
                    .any(|line: &String| line.contains("stopped in"));
            }
            Ok(line) => heard.push(line),
            Err(_) => break,
        }
    }
    panic!("the host never listed the phone's ceiling; it said {heard:?}")
}

/// The first line of a device's ceiling in the host's `devices` listing, after any `stopped in` line.
const THE_PROJECT_LINE: &str = "the project directory";

/// A control phone's yes to the startup question widens its session past its ceiling and stops it
/// there (HOST-15). The client is told what went past, a send is refused with the reason, and the
/// host's `devices` says where until the person approves the phone, when the host sends the view
/// again and the stop ends.
#[test]
fn a_phones_trust_yes_stops_it_and_the_person_approving_ends_the_stop() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = host_on(&scratch, &kept, &[], &[("test", "none")], "127.0.0.1:0");
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    let app = app(
        &Arc::new(phone),
        &record,
        Arc::new(Memory::default()),
        &scratch,
    );
    app.link.foreground();
    let client = app.served();
    let session = block_on(client.create_session("project")).unwrap();
    block_on(session.answer_trust(true, &[])).unwrap();

    app.until("told it was stopped", |_| {
        session.view().is_some_and(|view| view.stopped.is_some())
    });
    assert_eq!(
        session.view().unwrap().stopped,
        Some(vec!["the trusted paths".to_owned()])
    );
    assert!(listed_as_stopped(&mut host));
    let refused = block_on(session.send("anything")).err().unwrap();
    assert_eq!(
        refused.refusal_reason(),
        Some(RefusalReason::PastCeiling),
        "{refused:?}"
    );

    host.command(&format!("approve phone {}", session.id()));
    host.says("approved phone for");
    app.until("the stop ended", |_| {
        session.view().is_some_and(|view| view.stopped.is_none())
    });
    assert!(!listed_as_stopped(&mut host));
}

/// A control phone approves a write on its own session, whose workspace the host holds untrusted.
/// The write stops no connection, and neither does the turn that starts next: the file the person
/// approved is trusted because a write left it so, which is not a widening of the session's
/// trusted paths (HOST-15). A send after the write is accepted and the host's `devices` never
/// lists the phone as stopped.
#[test]
fn a_turn_started_after_a_write_the_phone_approved_does_not_stop_the_phone() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let endpoint = support::a_model_that_writes(std::path::Path::new("notes.md"));
    let service = [
        ("BRAVE_AI_CHAT_ENDPOINT", OsStr::new(&endpoint)),
        ("BRAVE_AI_CHAT_PREMIUM_ENDPOINT", OsStr::new(&endpoint)),
        ("BRAVEBOT_DEFAULT_MODEL", OsStr::new("stub-model")),
    ];
    let mut host = host_on(
        &scratch,
        &kept,
        &service,
        &[("test", "none")],
        "127.0.0.1:0",
    );
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    let app = app(
        &Arc::new(phone),
        &record,
        Arc::new(Memory::default()),
        &scratch,
    );
    app.link.foreground();
    let client = app.served();
    let session = block_on(client.create_session("project")).unwrap();
    block_on(session.answer_trust(false, &[])).unwrap();
    assert!(!listed_as_stopped(&mut host), "the trust no stopped it");

    block_on(app.link.send(&session, "write the notes")).unwrap();
    app.until("asked about the write", |_| {
        session.view().is_some_and(|view| {
            view.pending
                .as_ref()
                .is_some_and(|pending| pending.kind == "confirm")
        })
    });
    let request = session.view().unwrap().pending.as_ref().unwrap().request;
    block_on(session.decide(request, Decision::Approve, &[])).unwrap();
    app.until("the turn ended", |_| {
        session.view().is_some_and(|view| {
            view.pending.is_none() && format!("{:?}", view.status) == "Completed"
        })
    });
    assert!(scratch.path("project").join("notes.md").exists());
    assert!(
        !listed_as_stopped(&mut host),
        "the approved write stopped the phone"
    );

    let first_turn = session.view().unwrap().turn;
    block_on(app.link.send(&session, "write the notes again")).unwrap();
    // Whether the replace asks or not, the second turn ends and the phone is not stopped for it.
    app.until("the second turn ended", |_| {
        session.view().is_some_and(|view| {
            view.turn > first_turn
                && view.pending.is_none()
                && format!("{:?}", view.status) == "Completed"
        })
    });
    assert!(session.view().unwrap().stopped.is_none());
    assert!(
        !listed_as_stopped(&mut host),
        "the turn after the approved write stopped the phone"
    );
}

// ---------------------------------------------------------------- the link

/// The platform's side of a link: each attempt connects the test phone on a thread of its own,
/// with the link's pin check deciding the handshake, and reads the connection the link keeps.
struct Platform {
    phone: Arc<Phone>,
    attempts: AtomicUsize,
    wires: Mutex<Vec<Arc<Wire>>>,
}

impl Platform {
    fn attempts(&self) -> usize {
        self.attempts.load(Ordering::SeqCst)
    }

    fn wire(&self) -> Arc<Wire> {
        self.wires.lock().unwrap().last().unwrap().clone()
    }
}

/// The platform of a link, held weakly by the connector so a test can drop it with the link.
struct Connecting(std::sync::Weak<Platform>);

impl Connector for Connecting {
    fn connect(&self, address: SocketAddr, attempt: Attempt) {
        let Some(platform) = self.0.upgrade() else {
            return attempt.failed("the platform is gone");
        };
        platform.attempts.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let check = attempt.host_check();
            match platform.phone.connect_checked(address, Arc::new(check)) {
                Err(error) => attempt.failed(&error.to_string()),
                Ok(connection) => {
                    let wire = wire_for(connection);
                    if let Some(client) = attempt.connected(wire.clone()) {
                        // Kept before it is read, so a test that sees the host serve it finds it.
                        platform.wires.lock().unwrap().push(wire.clone());
                        read_into(&wire, &client);
                    }
                }
            }
        });
    }
}

/// A phone app: its link to the host the pairing names, what the link told it, and its storage.
struct App {
    link: Link,
    platform: Arc<Platform>,
    events: Arc<Mutex<Vec<LinkEvent>>>,
    storage: Arc<Memory>,
}

/// Waits short enough that a test sees several attempts in a second or two.
fn quick() -> Backoff {
    Backoff {
        first: Duration::from_millis(100),
        cap: Duration::from_millis(200),
        bound: Duration::from_millis(500),
    }
}

/// An app for `phone`, keeping what `storage` holds, with the pairing `record`.
fn app(phone: &Arc<Phone>, record: &PairingRecord, storage: Arc<Memory>, scratch: &Scratch) -> App {
    storage.keep_pairing(record).unwrap();
    let platform = Arc::new(Platform {
        phone: phone.clone(),
        attempts: AtomicUsize::new(0),
        wires: Mutex::new(Vec::new()),
    });
    let events = Arc::new(Mutex::new(Vec::new()));
    let told = events.clone();
    let link = Link::new(
        Arc::new(Connecting(Arc::downgrade(&platform))),
        storage.clone(),
        LinkOptions {
            client: Options {
                workspaces: vec![Workspace {
                    id: "project".into(),
                    name: "Project".into(),
                    directory: scratch.path("project").display().to_string(),
                }],
                ..Options::default()
            },
            timer: Arc::new(Threads),
            backoff: quick(),
            on_event: Some(Arc::new(move |event| told.lock().unwrap().push(event))),
        },
    );
    App {
        link,
        platform,
        events,
        storage,
    }
}

impl App {
    /// Wait, within the test's patience, until `holds` holds of the link.
    fn until(&self, what: &str, holds: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + support::PATIENCE;
        while !holds(self) {
            assert!(
                Instant::now() < deadline,
                "{what}: the link is {:?} after {} attempts",
                self.link.state(),
                self.platform.attempts()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Wait until the link holds a connection the host served.
    fn served(&self) -> Client {
        self.until("served", |app| {
            app.link.client().is_some_and(|client| client.ready())
        });
        self.link.client().unwrap()
    }

    fn states(&self) -> Vec<LinkState> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| match event {
                LinkEvent::State(state) => Some(*state),
                _ => None,
            })
            .collect()
    }
}

/// A phone the person revokes, while another device stays paired, is ended. Its link tries again,
/// completes the handshake, and is closed before the host sends `agent.ready`, as the host closes a
/// revoked device, so it stops trying on its own and keeps its pairing.
#[test]
fn a_revoked_phone_is_closed_after_its_handshake_and_not_tried_again_and_keeps_its_pairing() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept, &[]);
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    paired_through_the_client(&mut host, &scratch, "other", "read");
    let app = app(
        &Arc::new(phone),
        &record,
        Arc::new(Memory::default()),
        &scratch,
    );
    app.link.foreground();
    app.served();
    host.command("revoke phone");
    host.says("revoked phone");
    app.until("closed before it was served", |app| {
        app.link.state() == LinkState::NotAccepted(NotAccepted::NoLongerAccepted)
    });
    let attempts = app.platform.attempts();
    assert_eq!(attempts, 2, "{:?}", app.states());
    // Nothing signals an attempt the link does not make, so the test waits five of the longest
    // waits, in which a link that tried again on its own would have tried several times.
    std::thread::sleep(quick().cap * 5);
    assert_eq!(
        app.platform.attempts(),
        attempts,
        "a revoked phone tried again on its own"
    );
    assert_eq!(app.storage.pairing().unwrap(), Some(record));
    // The person asking makes one more attempt, which the host closes the same way, so the count
    // above would have seen an attempt.
    app.link.retry();
    app.until("tried once more when asked", |app| {
        app.platform.attempts() == attempts + 1
            && app.link.state() == LinkState::NotAccepted(NotAccepted::NoLongerAccepted)
    });
}

/// With the only paired phone revoked the host accepts nobody, so the phone's attempts are refused
/// before the handshake. Its link keeps trying on the growing wait and, past the bound, says the
/// host may have restarted or revoked it.
#[test]
fn the_only_phone_revoked_is_refused_before_the_handshake_retried_and_said_past_the_bound() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept, &[]);
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    let app = app(
        &Arc::new(phone),
        &record,
        Arc::new(Memory::default()),
        &scratch,
    );
    app.link.foreground();
    app.served();
    host.command("revoke phone");
    host.says("revoked phone");
    app.until("past the bound", |app| {
        matches!(
            app.link.state(),
            LinkState::Waiting {
                past_bound: true,
                ..
            }
        )
    });
    let states = app.states();
    assert!(
        !states
            .iter()
            .any(|state| matches!(state, LinkState::NotAccepted(_))),
        "{states:?}"
    );
    let attempts = app.platform.attempts();
    app.until("tried again past the bound", |app| {
        app.platform.attempts() > attempts
    });
    assert_eq!(app.storage.pairing().unwrap(), Some(record));
}

/// A host that stops is met as refusals before the handshake, tried again on the growing wait. A
/// host started again at the same address has a new key, so once it accepts connections, because
/// a pairing window is open there, the phone meets a host that is not the paired one and stops
/// trying on its own.
#[test]
fn a_restarted_host_is_refused_before_the_handshake_and_with_a_new_key_is_not_the_paired_host() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept, &[]);
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    let app = app(
        &Arc::new(phone),
        &record,
        Arc::new(Memory::default()),
        &scratch,
    );
    app.link.foreground();
    app.served();
    drop(_client);
    drop(host);
    app.until("refused after the host stopped", |app| {
        app.platform.attempts() >= 3
            && matches!(
                app.link.state(),
                LinkState::Waiting { .. } | LinkState::Connecting
            )
    });
    let kept_again = Kept::default();
    let listen = record.address.to_string();
    let mut again = host_on(&scratch, &kept_again, &[], support::ONE_CLIENT, &listen);
    let _client = again.client();
    again.says("listening on");
    again.command(&format!(
        "pair other read {}",
        scratch.path("project").display()
    ));
    again.says("or type this link on the phone: ");
    app.until("not the paired host", |app| {
        app.link.state() == LinkState::NotAccepted(NotAccepted::NotThePairedHost)
    });
    let attempts = app.platform.attempts();
    // Nothing signals an attempt the link does not make, so the test waits five of the longest
    // waits, in which a link that tried again on its own would have tried several times. The
    // person's retry below shows the count moves.
    std::thread::sleep(quick().cap * 5);
    assert_eq!(
        app.platform.attempts(),
        attempts,
        "a host with another key was tried again"
    );
    app.link.retry();
    app.until("tried once more when asked", |app| {
        app.platform.attempts() == attempts + 1
            && app.link.state() == LinkState::NotAccepted(NotAccepted::NotThePairedHost)
    });
}

/// A connection the host's limits close before its handshake, here because every handshake the
/// host allows at once is taken, is tried again, and connects once the limit leaves room.
#[test]
fn a_connection_the_hosts_limits_close_before_the_handshake_is_tried_again() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(&scratch, &kept, &[]);
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "read");
    let crowd: Vec<std::net::TcpStream> = (0..4)
        .map(|_| std::net::TcpStream::connect(record.address).unwrap())
        .collect();
    let app = app(
        &Arc::new(phone),
        &record,
        Arc::new(Memory::default()),
        &scratch,
    );
    app.link.foreground();
    app.until("refused", |app| {
        matches!(app.link.state(), LinkState::Waiting { .. })
    });
    drop(crowd);
    app.served();
    assert!(app.platform.attempts() >= 2);
}

/// A connection the host served and then ended, here because the phone sent nothing for the
/// host's silence limit, is tried again after the first wait, and the session it held is joined
/// again on the next connection.
#[test]
fn a_served_connection_the_host_ends_is_tried_again_and_its_session_joined_again() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let mut host = listening_host(
        &scratch,
        &kept,
        &[("BRAVEBOT_TEST_DEVICE_SILENCE_MS", OsStr::new("1500,60000"))],
    );
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    let app = app(
        &Arc::new(phone),
        &record,
        Arc::new(Memory::default()),
        &scratch,
    );
    app.link.foreground();
    let client = app.served();
    let session = block_on(client.create_session("project")).unwrap();
    block_on(session.answer_trust(false, &[])).unwrap();
    let id = session.id().to_owned();
    app.until("ended by the silence and joined again", |app| {
        app.platform.attempts() >= 2
            && app
                .events
                .lock()
                .unwrap()
                .iter()
                .any(|event| matches!(event, LinkEvent::Joined(joined) if joined.id() == id))
    });
    let states = app.states();
    assert!(
        states.contains(&LinkState::Waiting {
            after: quick().first,
            past_bound: false
        }),
        "{states:?}"
    );
}

/// A question that only the phone can answer, here a write the model asks for on a host whose own
/// client answers nothing, is refused by the host once the app leaves the foreground and the link
/// closes the connection, so nothing waits for a phone that cannot answer. Back in the foreground,
/// the phone joins the session again and finds no question waiting, and the file is not written.
#[test]
fn a_question_only_the_phone_can_answer_is_refused_when_the_app_leaves_the_foreground() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let written = scratch.path("project").join("notes.md");
    let endpoint = support::a_model_that_writes(std::path::Path::new("notes.md"));
    let service = [
        ("BRAVE_AI_CHAT_ENDPOINT", OsStr::new(&endpoint)),
        ("BRAVE_AI_CHAT_PREMIUM_ENDPOINT", OsStr::new(&endpoint)),
        ("BRAVEBOT_DEFAULT_MODEL", OsStr::new("stub-model")),
    ];
    let mut host = host_on(
        &scratch,
        &kept,
        &service,
        &[("test", "none")],
        "127.0.0.1:0",
    );
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    let app = app(
        &Arc::new(phone),
        &record,
        Arc::new(Memory::default()),
        &scratch,
    );
    app.link.foreground();
    let client = app.served();
    let session = block_on(client.create_session("project")).unwrap();
    block_on(session.answer_trust(false, &[])).unwrap();
    let id = session.id().to_owned();
    block_on(app.link.send(&session, "write the notes")).unwrap();
    app.until("asked about the write", |_| {
        session.view().is_some_and(|view| {
            view.pending
                .as_ref()
                .is_some_and(|pending| pending.kind == "confirm")
        })
    });
    app.link.background();
    app.until("closed", |app| {
        app.link.state() == LinkState::Background && client.closed()
    });
    app.link.foreground();
    app.until("joined again", |app| {
        app.events
            .lock()
            .unwrap()
            .iter()
            .any(|event| matches!(event, LinkEvent::Joined(joined) if joined.id() == id))
    });
    let joined = app
        .link
        .client()
        .unwrap()
        .sessions()
        .into_iter()
        .find(|held| held.id() == id)
        .unwrap();
    app.until("the question is gone", |_| {
        joined.view().is_some_and(|view| view.pending.is_none())
    });
    assert!(
        !written.exists(),
        "the write was made with nobody to answer it"
    );
}

/// The same question where the host's own test client is attached and answers writes. The question
/// is not refused when the phone leaves the foreground: it stays open on the test client. The
/// phone's connection is closed, so it cannot answer it, and the test client's yes writes the file.
#[test]
fn a_question_the_test_client_can_answer_stays_open_there_when_the_phone_leaves_the_foreground() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let written = scratch.path("project").join("notes.md");
    let endpoint = support::a_model_that_writes(std::path::Path::new("notes.md"));
    let service = [
        ("BRAVE_AI_CHAT_ENDPOINT", OsStr::new(&endpoint)),
        ("BRAVE_AI_CHAT_PREMIUM_ENDPOINT", OsStr::new(&endpoint)),
        ("BRAVEBOT_DEFAULT_MODEL", OsStr::new("stub-model")),
    ];
    let mut host = listening_host(&scratch, &kept, &service);
    let mut client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    let app = app(
        &Arc::new(phone),
        &record,
        Arc::new(Memory::default()),
        &scratch,
    );
    app.link.foreground();
    let served = app.served();
    let session = block_on(served.create_session("project")).unwrap();
    block_on(session.answer_trust(false, &[])).unwrap();
    let id = session.id().to_owned();
    client.call("session.attach", serde_json::json!({"session": id}));
    client.event("session.view.snapshot");
    block_on(app.link.send(&session, "write the notes")).unwrap();
    app.until("asked about the write", |_| {
        session.view().is_some_and(|view| {
            view.pending
                .as_ref()
                .is_some_and(|pending| pending.kind == "confirm")
        })
    });
    let request = session
        .view()
        .and_then(|view| view.pending.as_ref().map(|pending| pending.request))
        .unwrap();
    let seen = client.until(|message| {
        message["event"] == "session.view.update" && message["data"]["pending"]["kind"] == "confirm"
    });
    assert_eq!(seen["data"]["pending"]["request"], request);

    app.link.background();
    app.until("closed", |app| {
        app.link.state() == LinkState::Background && served.closed()
    });
    assert!(
        block_on(session.decide(request, Decision::Approve, &[])).is_err(),
        "the phone answered a question on a connection it had closed"
    );
    // An update the client was sent before the question came is held in its inbox, so only a later one counts.
    let asked_at = seen["data"]["sequence"].as_u64().unwrap();
    let question_cleared = |message: &serde_json::Value| {
        message["event"] == "session.view.update"
            && message["data"]["sequence"].as_u64() > Some(asked_at)
            && message["data"]["pending"].is_null()
    };
    // The host sends no event for a question that stays open, so a bounded wait is the only check there is. The
    // same update is waited for below once the client answers, which shows this wait could have seen it.
    let cleared = client.within(Duration::from_secs(3), question_cleared);
    assert!(
        cleared.is_none(),
        "the question was taken away from the client that could answer it: {cleared:?}"
    );
    assert!(!written.exists(), "the write was made with nobody's yes");

    client.call(
        "confirm.reply",
        serde_json::json!({"session": id, "request": request, "decision": "approve"}),
    );
    client.until(question_cleared);
    let until = Instant::now() + support::PATIENCE;
    while !written.exists() {
        assert!(
            Instant::now() < until,
            "the test client's yes did not write the file"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A control phone approves a fetch for its turn, which no ceiling covers. Connected again, its
/// join of that session is refused as closed while the grant holds, and the link does not try it
/// again on its own.
#[test]
fn a_join_after_a_fetch_approved_for_a_turn_is_refused_as_closed_while_the_grant_holds() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let endpoint = support::a_model_that_calls(
        "fetch_url",
        &serde_json::json!({"url": "https://docs.example.test/page"}),
    );
    let service = [
        ("BRAVE_AI_CHAT_ENDPOINT", OsStr::new(&endpoint)),
        ("BRAVE_AI_CHAT_PREMIUM_ENDPOINT", OsStr::new(&endpoint)),
        ("BRAVEBOT_DEFAULT_MODEL", OsStr::new("stub-model")),
    ];
    let mut host = host_on(
        &scratch,
        &kept,
        &service,
        &[("test", "none")],
        "127.0.0.1:0",
    );
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    let app = app(
        &Arc::new(phone),
        &record,
        Arc::new(Memory::default()),
        &scratch,
    );
    app.link.foreground();
    let client = app.served();
    // A session the phone may join, joined again on each connection, which shows the count of
    // joins below moves.
    let other = block_on(client.create_session("project")).unwrap();
    block_on(other.answer_trust(false, &[])).unwrap();
    let other = other.id().to_owned();
    let session = block_on(client.create_session("project")).unwrap();
    block_on(session.answer_trust(false, &[])).unwrap();
    let id = session.id().to_owned();
    block_on(app.link.send(&session, "read the page")).unwrap();
    app.until("asked about the fetch", |_| {
        session.view().is_some_and(|view| {
            view.pending
                .as_ref()
                .is_some_and(|pending| pending.kind == "fetch")
        })
    });
    let request = session.view().unwrap().pending.as_ref().unwrap().request;
    block_on(session.decide(request, Decision::Approve, &[])).unwrap();
    app.link.background();
    app.until("closed", |app| {
        app.link.state() == LinkState::Background && client.closed()
    });
    app.link.foreground();
    app.until("the join refused", |app| {
        app.events.lock().unwrap().iter().any(|event| {
            matches!(
                event,
                LinkEvent::JoinFailed {
                    session,
                    error: ClientError::JoinRefused { reason: JoinRefusal::ClosedWhileAGrantHolds, .. },
                } if *session == id
            )
        })
    });
    let refusals = || {
        app.events
            .lock()
            .unwrap()
            .iter()
            .filter(
                |event| matches!(event, LinkEvent::JoinFailed { session, .. } if *session == id),
            )
            .count()
    };
    let joins_of_the_other = |app: &App| {
        app.events
            .lock()
            .unwrap()
            .iter()
            .filter(|event| matches!(event, LinkEvent::Joined(joined) if joined.id() == other))
            .count()
    };
    app.until("the other session joined again", |app| {
        joins_of_the_other(app) == 1
    });
    // Nothing signals a join the link does not make, so the test waits as long as several
    // reconnects take here.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(refusals(), 1, "the refused join was tried again");
    // Connected again, the link joins the other session again and still not the refused one.
    app.link.background();
    app.link.foreground();
    app.until(
        "the other session joined again on the next connection",
        |app| joins_of_the_other(app) == 2,
    );
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        refusals(),
        1,
        "the refused join was tried on the next connection"
    );
}

/// A send is kept before its line is written. The host takes it, and the app is killed before the
/// answer is read. Started again with the same storage, the app connects, joins the session, looks
/// the send up, finds it accepted, and drops the record.
#[test]
fn a_send_kept_across_a_restart_of_the_app_is_looked_up_and_found_accepted() {
    let scratch = Scratch::new();
    let kept = Kept::default();
    let nowhere = OsStr::new("http://127.0.0.1:9");
    let service = [
        ("BRAVE_AI_CHAT_ENDPOINT", nowhere),
        ("BRAVE_AI_CHAT_PREMIUM_ENDPOINT", nowhere),
        ("BRAVEBOT_DEFAULT_MODEL", OsStr::new("stub-model")),
    ];
    let mut host = listening_host(&scratch, &kept, &service);
    let _client = host.client();
    host.says("listening on");
    let (phone, record) = paired_through_the_client(&mut host, &scratch, "phone", "control");
    let phone = Arc::new(phone);
    let storage = Arc::new(Memory::default());
    let (message_id, session_id) = {
        let first = app(&phone, &record, storage.clone(), &scratch);
        first.link.foreground();
        let client = first.served();
        let session = block_on(client.create_session("project")).unwrap();
        block_on(session.answer_trust(false, &[])).unwrap();
        block_on(first.link.instance()).unwrap();
        let wire = first.platform.wire();
        wire.stop_reading();
        let mut sending = Box::pin(first.link.send(&session, "are you there"));
        let mut context = Context::from_waker(Waker::noop());
        assert!(sending.as_mut().poll(&mut context).is_pending());
        let kept_sends = storage.kept_sends().unwrap();
        assert_eq!(
            kept_sends.len(),
            1,
            "the send was not kept before it was written"
        );
        // The host's answer is read here, out of the app's sight, so the host has taken the send.
        let until = Instant::now() + support::PATIENCE;
        loop {
            let heard = wire
                .connection
                .lock()
                .unwrap()
                .receive_within(Duration::from_millis(100));
            match heard {
                Ok(Some(line)) => {
                    let answer: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
                    if answer.get("id").is_some()
                        && answer.get("ok").is_some_and(|ok| ok.get("turn").is_some())
                    {
                        break;
                    }
                    assert!(answer.get("error").is_none(), "{line}");
                }
                Ok(None) => panic!("the host ended the connection before it answered the send"),
                Err(_) => assert!(Instant::now() < until, "the host did not answer the send"),
            }
        }
        // The app is killed: nothing more of it runs, and its connection goes.
        drop(sending);
        wire.close();
        (kept_sends[0].message_id.clone(), session.id().to_owned())
    };
    let again = app(&phone, &record, storage.clone(), &scratch);
    again.link.foreground();
    again.until("the kept send looked up", |app| {
        app.events.lock().unwrap().iter().any(|event| {
            matches!(event, LinkEvent::KeptSend { send, outcome: KeptOutcome::Looked(MessageStatus::Accepted { .. }) } if send.message_id == message_id)
        })
    });
    assert!(
        storage.kept_sends().unwrap().is_empty(),
        "a settled send stayed kept"
    );
    // The send was settled from its id and not sent again: the session holds the one turn.
    again.until("joined again", |app| {
        app.events
            .lock()
            .unwrap()
            .iter()
            .any(|event| matches!(event, LinkEvent::Joined(joined) if joined.id() == session_id))
    });
    let joined = again
        .link
        .client()
        .unwrap()
        .sessions()
        .into_iter()
        .find(|held| held.id() == session_id)
        .unwrap();
    let prompts = joined
        .view()
        .unwrap()
        .rows
        .iter()
        .filter(|row| row.kind == bravebot_session_client::RowKind::Prompt)
        .count();
    assert_eq!(prompts, 1, "the settled send made a second turn");
}
