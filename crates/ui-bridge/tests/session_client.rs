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
use bravebot_session_client::pairing::{
    self, EXPORTER_CONTEXT, EXPORTER_LABEL, PairingRecord, PairingRequest, Storage,
};
use bravebot_session_client::{
    Client, ClientError, JoinRefusal, Keepalive, MessageStatus, Options, Timer, Transport,
    WeakClient, Workspace,
};
use std::ffi::OsStr;
use std::future::Future;
use std::io::Write;
use std::path::PathBuf;
use std::pin::pin;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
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
            clients: support::ONE_CLIENT,
        },
        &[],
        &[OsStr::new("--listen"), OsStr::new("127.0.0.1:0")],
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

/// A pairing kept in memory, as the platform's storage keeps one.
#[derive(Default)]
struct Memory(Mutex<Option<PairingRecord>>);

impl Storage for Memory {
    fn keep_pairing(&self, record: &PairingRecord) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(record.clone());
        Ok(())
    }
    fn pairing(&self) -> Result<Option<PairingRecord>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
}

/// The client over `connection`, reading it on a thread of its own, with a keepalive of `every`.
fn client_over(
    connection: Connection,
    project: &std::path::Path,
    every: Option<Duration>,
) -> (Client, Arc<Wire>) {
    let wire = Arc::new(Wire {
        connection: Mutex::new(connection),
        deaf: AtomicBool::new(false),
        reader: Mutex::new(None),
    });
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
    (client, wire)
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
    let mut sending = Box::pin(session.send("are you there"));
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
