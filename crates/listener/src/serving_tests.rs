// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! A listener with a phone connecting to it over a real socket on loopback.

use crate::identity::Identity;
use crate::invitation::Invitations;
use crate::limits::Limits;
use crate::phone::Phone;
use crate::registry::{Device, Registry};
use crate::server::{HEARTBEAT, Listener, Outbox, PerLine, Prepared, Service, Serving};
use bravebot_core::device::{Grant, Operation};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Records each line and the device it came from, and answers with the line in a fixed frame, so a
/// test sees both what the service was given and what the phone was sent. A line that starts with
/// `control` asks to control, and any other asks to read.
#[derive(Default)]
struct Recorder {
    heard: Mutex<Vec<(String, String)>>,
}

impl Serving for Recorder {
    fn prepare<'a>(&'a self, line: &'a str) -> Prepared<'a> {
        let operation = if line.starts_with("control") {
            Operation::Control
        } else {
            Operation::Read
        };
        Prepared::new(operation, move |device| {
            self.heard
                .lock()
                .unwrap()
                .push((device.name.clone(), line.to_string()));
            vec![format!("heard:{line}"), "second".to_string()]
        })
    }
}

impl Recorder {
    fn heard(&self) -> Vec<(String, String)> {
        self.heard.lock().unwrap().clone()
    }
}

struct Host {
    listener: Listener,
    registry: Arc<Registry>,
    service: Arc<Recorder>,
}

fn loopback() -> SocketAddr {
    "127.0.0.1:0".parse().unwrap()
}

/// A listener with no device paired and no window open, which accepts nobody.
fn empty_host_with(limits: Limits) -> Host {
    let identity = Identity::generate("bravebot-host").unwrap();
    let registry = Arc::new(Registry::new());
    let invitations = Arc::new(Invitations::system(Arc::clone(&registry), Arc::new(|_| {})));
    let service = Arc::new(Recorder::default());
    let listener = Listener::start(
        loopback(),
        &identity,
        Arc::clone(&registry),
        Arc::clone(&invitations),
        Arc::new(PerLine(service.clone())),
        limits,
    )
    .unwrap();
    Host {
        listener,
        registry,
        service,
    }
}

/// A listener with one device paired, which is not one of the phones a test connects, so what a
/// test shows is what happens to a connection once the listener is accepting.
fn host_with(limits: Limits) -> Host {
    let host = empty_host_with(limits);
    pair(&host, &Phone::new().unwrap(), "placeholder", Grant::Read);
    host
}

fn host() -> Host {
    host_with(Limits::default())
}

fn pair(host: &Host, phone: &Phone, name: &str, grant: Grant) {
    host.registry
        .admit(
            phone.key_hash(),
            Device {
                name: name.into(),
                grant,
                workspace: PathBuf::from("/work"),
                ceiling: crate::registry::narrow_ceiling("/work"),
            },
        )
        .unwrap();
}

/// Wait until `done` holds, up to a few seconds, so a broken listener fails a test and does not
/// hang it.
fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(done(), "{what}");
}

/// Whether the host closed `stream` and sent nothing: the read ends or fails, and does not time out
/// and does not return a byte.
fn closed_with_nothing_sent(stream: &mut TcpStream) -> bool {
    let mut byte = [0u8; 1];
    match stream.read(&mut byte) {
        Ok(read) => read == 0,
        Err(error) => {
            error.kind() != std::io::ErrorKind::WouldBlock
                && error.kind() != std::io::ErrorKind::TimedOut
        }
    }
}

/// A paired phone is answered line by line over TLS 1.3 with a full handshake, and the service is
/// given the device the person paired.
#[test]
fn a_paired_phone_is_answered_and_the_service_is_given_its_record() {
    let host = host();
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    let mut connection = phone
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    assert_eq!(
        connection.protocol(),
        Some(rustls::ProtocolVersion::TLSv1_3)
    );
    assert!(connection.was_a_full_handshake());
    connection.send("one").unwrap();
    assert_eq!(connection.receive().unwrap().as_deref(), Some("heard:one"));
    assert_eq!(connection.receive().unwrap().as_deref(), Some("second"));
    connection.send("two").unwrap();
    assert_eq!(connection.receive().unwrap().as_deref(), Some("heard:two"));
    assert_eq!(
        host.service.heard(),
        [
            ("kitchen-phone".to_string(), "one".to_string()),
            ("kitchen-phone".to_string(), "two".to_string())
        ]
    );
}

/// The gate is asked about the operation the service says a line asks for. A `read` device that asks
/// to control has its connection ended with nothing sent, and its line is not answered, while it was
/// answered when it asked to read. A `control` device asking the same is answered. Asking the gate
/// about every line as a read, whatever it asks, lets the `read` device control.
#[test]
fn a_line_that_asks_to_control_is_answered_only_for_a_device_whose_grant_is_control() {
    let host = host();
    let reader = Phone::new().unwrap();
    pair(&host, &reader, "reader", Grant::Read);
    let controller = Phone::new().unwrap();
    pair(&host, &controller, "controller", Grant::Control);

    let mut reading = reader
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    reading.send("look").unwrap();
    assert_eq!(reading.receive().unwrap().as_deref(), Some("heard:look"));
    assert_eq!(reading.receive().unwrap().as_deref(), Some("second"));
    reading.send("control: send a turn").unwrap();
    assert!(
        reading.ended(),
        "a read device was answered when it asked to control"
    );

    let mut controlling = controller
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    controlling.send("control: send a turn").unwrap();
    assert_eq!(
        controlling.receive().unwrap().as_deref(),
        Some("heard:control: send a turn")
    );
    assert_eq!(
        host.service.heard(),
        [
            ("reader".to_string(), "look".to_string()),
            ("controller".to_string(), "control: send a turn".to_string())
        ]
    );
}

/// Short heartbeat limits, so a test sees several heartbeats and a silence run out in a moment. The
/// silence is ten heartbeats, so a test that waits a few heartbeats is far from it on a busy machine.
fn quick_heartbeats() -> Limits {
    Limits {
        heartbeat: Duration::from_millis(100),
        silence: Duration::from_secs(1),
        ..Limits::default()
    }
}

/// A paired device that sends nothing is sent a heartbeat whenever the host has written nothing to it
/// for the heartbeat's time, and its connection is ended once it has sent nothing for the silence
/// allowed, and not before. A phone that stopped running, lost its network or was put in the
/// background is such a device, and it would otherwise hold its connection and a place in the
/// listener's count for ever.
#[test]
fn a_paired_device_that_sends_nothing_is_ended_once_the_silence_allowed_has_passed() {
    let limits = quick_heartbeats();
    let host = host_with(limits);
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    // The host counts the silence from the end of the handshake, which can be before `connect`
    // returns here, so the clock starts first.
    let started = Instant::now();
    let mut connection = phone
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    let mut heartbeats = 0;
    while let Some(line) = connection.receive().unwrap() {
        assert_eq!(line, HEARTBEAT);
        heartbeats += 1;
        // A host that never ends the connection keeps sending heartbeats, so the test stops waiting.
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the connection was not ended after {heartbeats} heartbeats"
        );
    }
    let waited = started.elapsed();
    assert!(waited >= limits.silence, "ended after {waited:?}");
    assert!(waited < Duration::from_secs(5), "ended after {waited:?}");
    assert!(heartbeats >= 2, "{heartbeats} heartbeats");
    eventually("the device is no longer connected", || {
        !host.registry.is_connected(&phone.key_hash())
    });
}

/// A device that answers each heartbeat with a blank line keeps its connection for many times the
/// silence allowed, the blank lines reach no service, and it is answered when it asks something.
#[test]
fn a_device_that_answers_each_heartbeat_keeps_its_connection() {
    let limits = quick_heartbeats();
    let host = host_with(limits);
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    let mut connection = phone
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    let until = Instant::now() + limits.silence * 3;
    while Instant::now() < until {
        assert_eq!(connection.receive().unwrap().as_deref(), Some(HEARTBEAT));
        connection.send("").unwrap();
    }
    connection.send("one").unwrap();
    let answered = loop {
        let line = connection.receive().unwrap().unwrap();
        if line != HEARTBEAT {
            break line;
        }
    };
    assert_eq!(answered, "heard:one");
    assert_eq!(
        host.service.heard(),
        [("kitchen-phone".to_string(), "one".to_string())]
    );
}

/// A line that arrives in two parts with a pause between them, long enough that the host's wait on the
/// socket ends and it sends heartbeats, is read whole and answered: what came of it before the wait is
/// kept. A host that let go of it at each wait would answer only the second part.
#[test]
fn a_line_that_arrives_across_heartbeats_is_read_whole() {
    // The silence allowed is far past the pause below, which a busy machine can stretch.
    let limits = Limits {
        silence: Duration::from_secs(30),
        ..quick_heartbeats()
    };
    let host = host_with(limits);
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    let mut connection = phone
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    let line = "a line sent in two parts";
    connection.send_bytes(b"a line sent").unwrap();
    // The pause is what is under test: the host has to wait on the socket in the middle of a line.
    // It is four heartbeats.
    std::thread::sleep(limits.heartbeat * 4);
    connection.send_bytes(b" in two parts\n").unwrap();
    let mut heartbeats = 0;
    let answered = loop {
        let heard = connection.receive().unwrap().unwrap();
        if heard != HEARTBEAT {
            break heard;
        }
        heartbeats += 1;
    };
    assert_eq!(answered, format!("heard:{line}"));
    assert!(
        heartbeats >= 2,
        "{heartbeats} heartbeats while the line came"
    );
    assert_eq!(
        host.service.heard(),
        [("kitchen-phone".to_string(), line.to_string())]
    );
}

/// A paired device that sends the bytes of one record a few at a time, so that none of it can be
/// decrypted for longer than the silence allowed, has its connection ended when the silence is up and
/// not when the record would have been whole, and its line reaches no service. A host that waited for
/// the whole record on one read would wait as long as the device kept sending.
#[test]
fn a_device_that_trickles_a_record_is_ended_when_the_silence_is_up() {
    let limits = Limits {
        heartbeat: Duration::from_millis(100),
        silence: Duration::from_millis(600),
        ..Limits::default()
    };
    let host = host_with(limits);
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    // As above, the clock starts before the host's can.
    let started = Instant::now();
    let mut connection = phone
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    // About 520 bytes of record at 20 ms each, which is over 10 seconds.
    let sent = connection.send_slowly(&"x".repeat(500), Duration::from_millis(20));
    let took = started.elapsed();
    assert!(sent.is_err(), "the whole record was sent, in {took:?}");
    assert!(took < Duration::from_secs(8), "ended after {took:?}");
    assert!(took >= limits.silence, "ended after {took:?}");
    assert!(
        host.service.heard().is_empty(),
        "{:?}",
        host.service.heard()
    );
}

/// A phone told to expect another key refuses the host before it sends anything, so a program that
/// took the address cannot be talked to as the host.
#[test]
fn a_phone_pinned_to_another_key_refuses_the_host() {
    let host = host();
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    let mut other = host.listener.key_hash();
    other[0] ^= 0x01;
    assert!(phone.connect(host.listener.address(), other).is_err());
    assert!(host.service.heard().is_empty());
}

/// A key nobody paired finishes the handshake, since that is how the host learns the key, and is
/// then closed with nothing sent. What it writes reaches no service.
#[test]
fn an_unknown_phone_is_closed_with_nothing_sent_and_reaches_no_service() {
    let host = host();
    let stranger = Phone::new().unwrap();
    let mut connection = stranger
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    // The write may succeed or fail: the host has closed the connection either way.
    connection.send("anything").ok();
    assert_eq!(connection.receive().unwrap(), None);
    assert!(host.service.heard().is_empty());
}

/// A phone that shows no certificate is not asked what it wants: the handshake does not complete.
#[test]
fn a_phone_that_shows_no_certificate_reaches_no_service() {
    let host = host();
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    if let Ok(mut connection) =
        phone.connect_without_certificate(host.listener.address(), host.listener.key_hash())
    {
        connection.send("anything").ok();
        assert_eq!(connection.receive().unwrap(), None);
    }
    assert!(host.service.heard().is_empty());
}

/// Every connection is a full handshake, so a device that was paired is looked up again each time,
/// and a phone that kept what a resumed session needs is not resumed.
#[test]
fn a_second_connection_is_a_full_handshake_and_not_a_resumed_session() {
    let host = host();
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    for _ in 0..3 {
        let mut connection = phone
            .connect(host.listener.address(), host.listener.key_hash())
            .unwrap();
        assert!(connection.was_a_full_handshake());
        connection.send("hello").unwrap();
        assert_eq!(
            connection.receive().unwrap().as_deref(),
            Some("heard:hello")
        );
    }
}

/// A device has one connection: the next one it makes ends the first.
#[test]
fn a_new_connection_of_a_device_ends_its_old_one() {
    let host = host();
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    let mut first = phone
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    first.send("a").unwrap();
    assert_eq!(first.receive().unwrap().as_deref(), Some("heard:a"));
    assert_eq!(first.receive().unwrap().as_deref(), Some("second"));
    let mut second = phone
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    second.send("b").unwrap();
    assert_eq!(second.receive().unwrap().as_deref(), Some("heard:b"));
    assert!(first.ended());
}

/// A line that reaches the limit without ending ends the connection and is not answered. A line of
/// exactly the limit is read.
#[test]
fn a_line_past_the_limit_ends_the_connection_and_one_at_it_is_read() {
    let host = host_with(Limits {
        line: 64,
        ..Limits::default()
    });
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    let mut connection = phone
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    let at_limit = "x".repeat(64);
    connection.send(&at_limit).unwrap();
    assert_eq!(
        connection.receive().unwrap(),
        Some(format!("heard:{at_limit}"))
    );
    assert_eq!(connection.receive().unwrap().as_deref(), Some("second"));
    let past = "y".repeat(65);
    connection.send(&past).ok();
    assert!(connection.ended());
    assert_eq!(host.service.heard().len(), 1);
}

/// Bytes that are not text are not a request, and a blank line is skipped.
#[test]
fn a_line_that_is_not_text_ends_the_connection_and_a_blank_one_is_skipped() {
    let host = host();
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    let mut connection = phone
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    connection.send("").unwrap();
    connection.send("after-blank").unwrap();
    assert_eq!(
        connection.receive().unwrap().as_deref(),
        Some("heard:after-blank")
    );
    assert_eq!(connection.receive().unwrap().as_deref(), Some("second"));
    connection.send_bytes(&[0xff, 0xfe, b'\n']).unwrap();
    assert!(connection.ended());
    assert_eq!(host.service.heard().len(), 1);
}

/// An address already in use is reported by the call that starts the listener, so a host asked to
/// listen where it cannot says so.
#[test]
fn an_address_already_in_use_is_reported() {
    let taken = host();
    let identity = Identity::generate("bravebot-host").unwrap();
    let registry = Arc::new(Registry::new());
    let error = Listener::start(
        taken.listener.address(),
        &identity,
        Arc::clone(&registry),
        Arc::new(Invitations::system(registry, Arc::new(|_| {}))),
        Arc::new(PerLine(Arc::new(Recorder::default()))),
        Limits::default(),
    )
    .err()
    .unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
}

/// Connections that never say anything fill the places a handshake may use, the ones past them are
/// closed as they arrive, and a phone connects again once they are gone.
#[test]
fn a_flood_of_silent_connections_is_closed_past_the_limit_and_does_not_keep_a_phone_out() {
    let host = host_with(Limits {
        connections: 8,
        handshakes: 2,
        handshake: Duration::from_secs(30),
        ..Limits::default()
    });
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    let address = host.listener.address();
    let held: Vec<TcpStream> = (0..2)
        .map(|_| TcpStream::connect(address).unwrap())
        .collect();
    // The listener accepts in the order connections arrive, and takes a place for each as it
    // accepts, so these two have the places before any connection below is looked at.
    for _ in 0..5 {
        let mut past = TcpStream::connect(address).unwrap();
        past.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        // Closed by the host: end of file or a reset, and not a timeout.
        assert!(
            closed_with_nothing_sent(&mut past),
            "a connection past the limit was kept or sent a byte"
        );
    }
    drop(held);
    eventually(
        "a phone connects once the silent connections are gone",
        || {
            phone
                .connect(address, host.listener.key_hash())
                .and_then(|mut connection| {
                    connection.send("hello")?;
                    connection.receive()
                })
                .is_ok_and(|answer| answer.as_deref() == Some("heard:hello"))
        },
    );
}

/// Connections that are paired devices count against the limit of open connections too, and one
/// past it is closed as it arrives. It is let in once a place is free.
#[test]
fn a_connection_past_the_limit_of_open_connections_is_closed_as_it_arrives() {
    let host = host_with(Limits {
        connections: 2,
        ..Limits::default()
    });
    let address = host.listener.address();
    let key = host.listener.key_hash();
    let phones: Vec<Phone> = (0..3).map(|_| Phone::new().unwrap()).collect();
    for (number, phone) in phones.iter().enumerate() {
        pair(&host, phone, &format!("phone-{number}"), Grant::Read);
    }
    let mut first = phones[0].connect(address, key).unwrap();
    let mut second = phones[1].connect(address, key).unwrap();
    for connection in [&mut first, &mut second] {
        connection.send("hello").unwrap();
        assert_eq!(
            connection.receive().unwrap().as_deref(),
            Some("heard:hello")
        );
    }
    assert!(phones[2].connect(address, key).is_err());
    drop(first);
    eventually("a place is free once a connection is gone", || {
        phones[2].connect(address, key).is_ok()
    });
}

/// A connection that does not finish its handshake in time is closed.
#[test]
fn a_stalled_handshake_is_closed_when_its_time_is_up() {
    let host = host_with(Limits {
        handshake: Duration::from_millis(300),
        ..Limits::default()
    });
    let mut stalled = TcpStream::connect(host.listener.address()).unwrap();
    // Half of a record header, then nothing.
    stalled.write_all(&[0x16, 0x03]).unwrap();
    stalled
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let started = Instant::now();
    assert!(
        closed_with_nothing_sent(&mut stalled),
        "a stalled connection was kept or sent a byte"
    );
    assert!(started.elapsed() < Duration::from_secs(4));
}

/// The time a handshake is given is counted from the moment the connection is accepted, so a
/// connection that sends a byte now and then is closed when the time is up and does not hold a place
/// for as long as it keeps sending.
#[test]
fn a_handshake_that_trickles_bytes_is_closed_when_its_time_is_up() {
    let host = host_with(Limits {
        handshake: Duration::from_millis(400),
        ..Limits::default()
    });
    let mut slow = TcpStream::connect(host.listener.address()).unwrap();
    slow.set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    // The start of a handshake record that says it holds 200 bytes, and then one byte at a time.
    slow.write_all(&[0x16, 0x03, 0x01, 0x00, 0xc8]).unwrap();
    let started = Instant::now();
    let mut closed = false;
    while !closed && started.elapsed() < Duration::from_secs(4) {
        closed = slow.write_all(&[0x01]).is_err();
        let mut byte = [0u8; 1];
        closed |= match slow.read(&mut byte) {
            Ok(read) => read == 0,
            Err(error) => !matches!(
                error.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ),
        };
    }
    assert!(closed, "a connection that trickled bytes was never closed");
    assert!(started.elapsed() < Duration::from_secs(3));
}

/// Stopping the listener ends a connection that has not finished its handshake, and does not leave
/// it to run out its own time. The listener has one place for a handshake, and a second connection
/// is closed as it arrives only while the first holds it, which is how the test knows the first is
/// in its handshake before it stops the listener.
#[test]
fn stopping_ends_a_connection_still_in_its_handshake() {
    let host = host_with(Limits {
        handshake: Duration::from_secs(60),
        handshakes: 1,
        ..Limits::default()
    });
    let mut stalled = TcpStream::connect(host.listener.address()).unwrap();
    stalled.write_all(&[0x16, 0x03]).unwrap();
    stalled
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    eventually(
        "the stalled connection holds the place for a handshake",
        || {
            let mut probe = TcpStream::connect(host.listener.address()).unwrap();
            probe
                .set_read_timeout(Some(Duration::from_millis(200)))
                .unwrap();
            closed_with_nothing_sent(&mut probe)
        },
    );
    host.listener.stop();
    assert!(
        closed_with_nothing_sent(&mut stalled),
        "a connection in its handshake outlived the listener"
    );
}

/// A paired device that stops reading while it is sent more than the connection holds has its
/// connection ended when a write makes no progress for the time the limit gives, and the thread that
/// was writing to it is let go.
#[test]
fn a_device_that_stops_reading_has_its_connection_ended_when_a_write_makes_no_progress() {
    struct Big;
    impl Serving for Big {
        fn prepare<'a>(&'a self, _line: &'a str) -> Prepared<'a> {
            Prepared::new(Operation::Read, |_| vec!["x".repeat(48 << 20)])
        }
    }
    let identity = Identity::generate("bravebot-host").unwrap();
    let registry = Arc::new(Registry::new());
    let listener = Listener::start(
        loopback(),
        &identity,
        Arc::clone(&registry),
        Arc::new(Invitations::system(Arc::clone(&registry), Arc::new(|_| {}))),
        Arc::new(PerLine(Arc::new(Big))),
        Limits {
            write: Duration::from_millis(300),
            ..Limits::default()
        },
    )
    .unwrap();
    let phone = Phone::new().unwrap();
    registry
        .admit(
            phone.key_hash(),
            Device {
                name: "kitchen-phone".into(),
                grant: Grant::Read,
                workspace: PathBuf::from("/work"),
                ceiling: crate::registry::narrow_ceiling("/work"),
            },
        )
        .unwrap();
    let mut connection = phone
        .connect(listener.address(), listener.key_hash())
        .unwrap();
    eventually("the host holds the connection", || {
        registry.is_connected(&phone.key_hash())
    });
    connection.send("send it all").unwrap();
    // The phone does not read. The host gives up on the write, which ends the connection.
    eventually("the host gave up on a device that reads nothing", || {
        !registry.is_connected(&phone.key_hash())
    });
}

/// Stopping the listener ends the connections it holds and accepts no more.
#[test]
fn stopping_ends_every_connection_and_accepts_no_more() {
    let host = host();
    let phone = Phone::new().unwrap();
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    let address = host.listener.address();
    let key = host.listener.key_hash();
    let mut connection = phone.connect(address, key).unwrap();
    connection.send("hello").unwrap();
    assert_eq!(
        connection.receive().unwrap().as_deref(),
        Some("heard:hello")
    );
    assert_eq!(connection.receive().unwrap().as_deref(), Some("second"));
    host.listener.stop();
    assert!(connection.ended());
    assert!(phone.connect(address, key).is_err());
}

/// Keeps the outbox each connection is opened with, and answers each line with its name. What it
/// serves a connection with, once let go, waits until `release` is sent, as a service that ends its
/// side of the connection with a host might.
struct Pushing {
    outbox: Mutex<Option<Outbox>>,
    letting_go: Mutex<std::sync::mpsc::Sender<()>>,
    release: Arc<Mutex<std::sync::mpsc::Receiver<()>>>,
}

struct Echoing {
    letting_go: std::sync::mpsc::Sender<()>,
    release: Arc<Mutex<std::sync::mpsc::Receiver<()>>>,
}

impl Serving for Echoing {
    fn prepare<'a>(&'a self, line: &'a str) -> Prepared<'a> {
        let operation = if line.starts_with("control") {
            Operation::Control
        } else {
            Operation::Read
        };
        Prepared::new(operation, move |_| vec![format!("answer:{line}")])
    }
}

impl Drop for Echoing {
    fn drop(&mut self) {
        self.letting_go.send(()).ok();
        // Bounded, so a test that never releases it fails and does not hang.
        self.release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .ok();
    }
}

impl Service for Pushing {
    fn open(&self, _device: &Device, outbox: Outbox) -> Option<Box<dyn Serving + '_>> {
        *self.outbox.lock().unwrap() = Some(outbox);
        Some(Box::new(Echoing {
            letting_go: self.letting_go.lock().unwrap().clone(),
            release: Arc::clone(&self.release),
        }))
    }
}

/// A listener serving `Pushing` with `limits`, a `read` phone paired with it, the phone's
/// connection, the service, and what says it is being let go and lets it go.
fn pushing_to_a_phone(
    limits: Limits,
) -> (
    Host,
    crate::phone::Connection,
    Arc<Pushing>,
    std::sync::mpsc::Receiver<()>,
    std::sync::mpsc::Sender<()>,
) {
    let identity = Identity::generate("bravebot-host").unwrap();
    let registry = Arc::new(Registry::new());
    let (letting_go, let_go) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    let service = Arc::new(Pushing {
        outbox: Mutex::new(None),
        letting_go: Mutex::new(letting_go),
        release: Arc::new(Mutex::new(released)),
    });
    let listener = Listener::start(
        loopback(),
        &identity,
        Arc::clone(&registry),
        Arc::new(Invitations::system(Arc::clone(&registry), Arc::new(|_| {}))),
        Arc::clone(&service) as Arc<dyn Service>,
        limits,
    )
    .unwrap();
    let phone = Phone::new().unwrap();
    let host = Host {
        listener,
        registry,
        service: Arc::new(Recorder::default()),
    };
    pair(&host, &phone, "kitchen-phone", Grant::Read);
    let mut connection = phone
        .connect(host.listener.address(), host.listener.key_hash())
        .unwrap();
    connection.send("first").unwrap();
    assert_eq!(
        connection.receive().unwrap().as_deref(),
        Some("answer:first")
    );
    eventually("the service was given an outbox", || {
        service.outbox.lock().unwrap().is_some()
    });
    (host, connection, service, let_go, release)
}

/// A service sends a device lines it did not ask for through the outbox it was given, from two
/// threads at once, while the listener waits for the device to send something, so a write never
/// waits on the device. Each line reaches the device whole, none cut into another, and each
/// thread's lines in the order it sent them. A write through the outbox counts for the heartbeat,
/// so a device kept busy that way for longer than the heartbeat's time is sent none.
#[test]
fn a_service_sends_a_device_lines_it_did_not_ask_for_while_the_listener_waits_on_it() {
    let (_host, mut connection, service, _let_go, release) = pushing_to_a_phone(Limits {
        heartbeat: Duration::from_secs(1),
        ..Limits::default()
    });
    let outbox = service.outbox.lock().unwrap().clone().unwrap();
    // Twelve lines from each thread, one each 150 ms, take longer than the heartbeat's time, which
    // a heartbeat would interrupt if the writes did not count.
    let pushers: Vec<_> = ["a", "b"]
        .into_iter()
        .map(|who| {
            let outbox = outbox.clone();
            std::thread::spawn(move || {
                for at in 0..12 {
                    outbox
                        .send(&format!("{who}:{at}:{}", who.repeat(40_000)))
                        .unwrap();
                    std::thread::sleep(Duration::from_millis(150));
                }
            })
        })
        .collect();
    let mut next = std::collections::HashMap::from([("a", 0), ("b", 0)]);
    for _ in 0..24 {
        let line = connection.receive().unwrap().unwrap();
        let mut parts = line.splitn(3, ':');
        let (who, at, body) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap_or_default(),
        );
        assert!(
            who == "a" || who == "b",
            "{}",
            line.chars().take(20).collect::<String>()
        );
        assert_eq!(at.parse::<usize>().unwrap(), next[who]);
        assert_eq!(body, who.repeat(40_000), "a line was cut into");
        *next.get_mut(who).unwrap() += 1;
    }
    for pusher in pushers {
        pusher.join().unwrap();
    }
    connection.send("second").unwrap();
    // A heartbeat may come first where the machine is slow, since nothing was pushed since.
    let answer = loop {
        let line = connection.receive().unwrap().unwrap();
        if line != HEARTBEAT {
            break line;
        }
    };
    assert_eq!(answer, "answer:second");
    release.send(()).ok();
}

/// A line the gate refuses ends the connection before what served it is let go, which may wait,
/// so nothing the service sends after it reaches the device.
#[test]
fn nothing_reaches_a_device_once_a_line_of_it_is_refused() {
    let (_host, mut connection, service, let_go, release) = pushing_to_a_phone(Limits::default());
    let outbox = service.outbox.lock().unwrap().clone().unwrap();
    connection.send("control this").unwrap();
    let_go.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(
        outbox.send("after the refusal").is_err(),
        "the service could still write to the device"
    );
    release.send(()).unwrap();
    assert!(
        connection.ended(),
        "the device was sent a line after it was refused"
    );
}
