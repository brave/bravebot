// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The listener: one address, a thread for each connection, and a registry that says who may stay.
//!
//! A connection is closed, with nothing written to it, at each of these: the listener is already
//! serving as many as it may, the handshake does not finish in time or does not complete, the
//! device is not one the person paired, a line is too long, or the device's grant does not cover the
//! request. What an answered line does is the [`Service`]'s, which this crate gives no way to reach
//! a session: it is handed a device's record and an [`Outbox`] when the device's connection begins,
//! and each line once the registry has allowed it.

use crate::identity::{Identity, KeyHash, unhex};
use crate::invitation::{Invitations, Outcome};
use crate::limits::Limits;
use crate::pairing;
use crate::registry::{Device, Registry};
use crate::tls;
use bravebot_core::device::{Operation, Standing};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How often the accept loop looks at whether it was told to stop.
const ACCEPT_POLL: Duration = Duration::from_millis(10);

/// The longest a connection that has not said who it is waits on its socket before it looks at
/// whether the listener was told to stop and whether its time is up.
const STOP_POLL: Duration = Duration::from_millis(250);

/// The line the host sends a paired device it has written nothing to for the heartbeat's time. The
/// device answers with any line, and a blank one is enough.
pub const HEARTBEAT: &str = r#"{"event":"heartbeat","data":{}}"#;

/// What answers a line for the device it came from: the lines to send back.
pub type Answer<'a> = Box<dyn FnOnce(&Device) -> Vec<String> + 'a>;

/// What a line asks for, and what answers it once the registry has said the device may ask it: the
/// lines to send back for the device the line came from.
pub struct Prepared<'a> {
    /// Whether the line reads a session or changes one, which says the grant the device needs.
    pub operation: Operation,
    pub answer: Answer<'a>,
}

impl<'a> Prepared<'a> {
    pub fn new(operation: Operation, answer: impl FnOnce(&Device) -> Vec<String> + 'a) -> Self {
        Self {
            operation,
            answer: Box::new(answer),
        }
    }
}

/// What serves the connections of devices the registry holds.
pub trait Service: Send + Sync {
    /// The connection of `device` has begun. What is returned serves its lines until the connection
    /// ends, when it is dropped; `None` ends the connection with nothing sent. `outbox` sends the
    /// device lines at any time, which is how what the device did not ask for, such as a session's
    /// events, reaches it. This runs under the registry's lock, as an answer does.
    fn open(&self, device: &Device, outbox: Outbox) -> Option<Box<dyn Serving + '_>>;
}

/// What answers the lines of one connection of a device the registry allowed.
pub trait Serving: Send {
    /// Read `line`, taking as long as that takes, with no lock held, and say whether it asks to read
    /// or to control. This runs for a line of a device before the registry has said whether the
    /// device may ask it, and the device may have been revoked by then, so it changes nothing and
    /// decides nothing about the device. What it returns is run only if the registry then finds the
    /// device's grant covers the operation, and runs under the registry's lock, which the host's own
    /// input waits on, so a line the person's revoking comes after is never run.
    fn prepare<'a>(&'a self, line: &'a str) -> Prepared<'a>;
}

/// A service that answers every connection's lines itself, line by line, with nothing sent but its
/// answers.
pub struct PerLine<S>(pub Arc<S>);

impl<S: Serving + Sync + 'static> Service for PerLine<S> {
    fn open(&self, _device: &Device, _outbox: Outbox) -> Option<Box<dyn Serving + '_>> {
        Some(Box::new(Borrowed(&*self.0)))
    }
}

struct Borrowed<'s, S>(&'s S);

impl<S: Serving + Sync> Serving for Borrowed<'_, S> {
    fn prepare<'a>(&'a self, line: &'a str) -> Prepared<'a> {
        self.0.prepare(line)
    }
}

/// The writing half of a paired device's connection, which the listener's thread and the service
/// share. Each line is written whole, under one lock, so two writers' lines never interleave.
pub struct Outbox(Arc<Out>);

impl Clone for Outbox {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

struct Out {
    connection: Mutex<ServerConnection>,
    /// The socket, for writes and to end the connection. Its write timeout is the limit's.
    socket: TcpStream,
    /// When a line was last written, which the heartbeat is counted from.
    wrote: Mutex<Instant>,
}

impl Outbox {
    fn new(connection: ServerConnection, socket: TcpStream) -> Self {
        Self(Arc::new(Out {
            connection: Mutex::new(connection),
            socket,
            wrote: Mutex::new(Instant::now()),
        }))
    }

    fn connection(&self) -> std::sync::MutexGuard<'_, ServerConnection> {
        // A connection whose writer panicked is ended by the write that follows failing.
        self.0
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Write `line` and a newline to the device, a write at a time with the socket's write timeout
    /// on each, so that a device that reads nothing ends the connection when a write makes no
    /// progress for that time. A write that fails ends the connection.
    pub fn send(&self, line: &str) -> io::Result<()> {
        let sent = {
            let mut connection = self.connection();
            write_line(&mut connection, &self.0.socket, line)
        };
        match sent {
            Ok(()) => {
                *self.0.wrote.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
                Ok(())
            }
            Err(error) => {
                self.end();
                Err(error)
            }
        }
    }

    /// End the connection. Ending one that already ended is not a failure.
    pub fn end(&self) {
        self.0.socket.shutdown(std::net::Shutdown::Both).ok();
    }

    fn wrote(&self) -> Instant {
        *self.0.wrote.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Write `line` and a newline through `connection` to `socket`, a write at a time. `StreamOwned`'s
/// own write is not used: when a write times out it goes on to read the socket, which a device that
/// has stopped talking never answers, and no limit is reached.
fn write_line(
    connection: &mut ServerConnection,
    mut socket: &TcpStream,
    line: &str,
) -> io::Result<()> {
    let bytes = format!("{line}\n").into_bytes();
    let mut sent = 0;
    while sent < bytes.len() {
        sent += connection.writer().write(&bytes[sent..])?;
        while connection.wants_write() {
            connection.write_tls(&mut socket)?;
        }
    }
    socket.flush()
}

/// A count that a holder of a [`Slot`] is part of.
struct Slot(Arc<AtomicUsize>);

impl Slot {
    /// A place in `count` if fewer than `most` are taken.
    fn take(count: &Arc<AtomicUsize>, most: usize) -> Option<Self> {
        if count.fetch_add(1, Ordering::SeqCst) >= most {
            count.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Self(Arc::clone(count)))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Shared {
    config: Arc<ServerConfig>,
    registry: Arc<Registry>,
    invitations: Arc<Invitations>,
    service: Arc<dyn Service>,
    limits: Limits,
    connections: Arc<AtomicUsize>,
    handshakes: Arc<AtomicUsize>,
    /// Set when the listener is told to stop, so a connection that is not registered yet ends too.
    stopping: Arc<AtomicBool>,
}

/// A listener that has bound its address and is accepting.
pub struct Listener {
    address: SocketAddr,
    key_hash: KeyHash,
    registry: Arc<Registry>,
    invitations: Arc<Invitations>,
    stop: Arc<AtomicBool>,
    accepting: Mutex<Option<JoinHandle<()>>>,
}

impl Listener {
    /// Bind `address` and accept connections on it. The address is the one given, so a port of 0
    /// picks one, which [`Listener::address`] says.
    pub fn start(
        address: SocketAddr,
        identity: &Identity,
        registry: Arc<Registry>,
        invitations: Arc<Invitations>,
        service: Arc<dyn Service>,
        limits: Limits,
    ) -> io::Result<Self> {
        let config = tls::server_config(identity).map_err(io::Error::other)?;
        let socket = TcpListener::bind(address)?;
        socket.set_nonblocking(true)?;
        let address = socket.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Shared {
            config,
            registry: Arc::clone(&registry),
            invitations: Arc::clone(&invitations),
            service,
            limits,
            connections: Arc::new(AtomicUsize::new(0)),
            handshakes: Arc::new(AtomicUsize::new(0)),
            stopping: Arc::clone(&stop),
        });
        let accepting = {
            let stop = Arc::clone(&stop);
            std::thread::Builder::new()
                .name("listener".into())
                .spawn(move || accept(&socket, &shared, &stop))?
        };
        Ok(Self {
            address,
            key_hash: identity.key_hash(),
            registry,
            invitations,
            stop,
            accepting: Mutex::new(Some(accepting)),
        })
    }

    /// The address connections are accepted on.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// The hash of the host's key, which a device is told to pin.
    pub fn key_hash(&self) -> KeyHash {
        self.key_hash
    }

    /// Stop accepting and end every connection a device has open.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        let accepting = self
            .accepting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(accepting) = accepting {
            // A thread that panicked has stopped accepting, which is what this was for.
            accepting.join().ok();
        }
        self.invitations.close();
        self.registry.end_every_connection();
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop();
    }
}

fn accept(socket: &TcpListener, shared: &Arc<Shared>, stop: &AtomicBool) {
    while !stop.load(Ordering::SeqCst) {
        // Asked each time round, so a window that has run out is noticed, and the host says so, within
        // a moment of its end and not when something next asks about it.
        let window_open = shared.invitations.is_open();
        match socket.accept() {
            Ok((tcp, _)) => {
                // A socket accepted from a non-blocking one is non-blocking on some systems.
                if tcp.set_nonblocking(false).is_err() {
                    continue;
                }
                // With no device paired and no window open, nobody can be let in, so nothing is
                // accepted, which also keeps the work of a handshake from a program with no claim.
                if shared.registry.is_empty() && !window_open {
                    continue;
                }
                let Some(connection) = Slot::take(&shared.connections, shared.limits.connections)
                else {
                    continue;
                };
                let Some(handshake) = Slot::take(&shared.handshakes, shared.limits.handshakes)
                else {
                    continue;
                };
                let shared = Arc::clone(shared);
                // A thread that cannot be made drops the connection, and its slots with it.
                std::thread::Builder::new()
                    .name("connection".into())
                    .spawn(move || serve(&shared, tcp, handshake, &connection))
                    .ok();
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(ACCEPT_POLL);
            }
            // A connection that failed before it was accepted, or a descriptor limit: the next
            // accept is tried after a pause so a loop that fails every time does not spin.
            Err(_) => std::thread::sleep(ACCEPT_POLL),
        }
    }
}

/// One read of the socket into `connection`, waiting at most `step`. `None` where the connection
/// ended or failed, `Some(true)` where bytes came in and were processed, and `Some(false)` where
/// none came in during `step`.
fn read_some(
    connection: &mut ServerConnection,
    socket: &mut TcpStream,
    step: Duration,
) -> Option<bool> {
    socket.set_read_timeout(Some(step)).ok()?;
    match connection.read_tls(socket) {
        Ok(0) => None,
        Ok(_) => {
            connection.process_new_packets().ok()?;
            Some(true)
        }
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            Some(false)
        }
        Err(_) => None,
    }
}

/// Finish the handshake within the limit and say which key the device showed.
fn handshake(
    shared: &Shared,
    tcp: &mut TcpStream,
    started: Instant,
) -> Option<(ServerConnection, KeyHash)> {
    tcp.set_nodelay(true).ok()?;
    let mut connection = ServerConnection::new(Arc::clone(&shared.config)).ok()?;
    // One read at a time, a short wait each, so that the time and whether the listener was told to
    // stop are looked at after each. `complete_io` reads until the handshake ends, and a socket's
    // read timeout starts again with each byte, so a connection that sent a byte now and then would
    // be given more time for each.
    while connection.is_handshaking() {
        if shared.stopping.load(Ordering::SeqCst) {
            return None;
        }
        let left = shared
            .limits
            .handshake
            .checked_sub(started.elapsed())
            .filter(|left| !left.is_zero())?;
        tcp.set_write_timeout(Some(left)).ok()?;
        while connection.wants_write() {
            connection.write_tls(tcp).ok()?;
        }
        if !connection.is_handshaking() {
            break;
        }
        if !connection.wants_read() {
            return None;
        }
        read_some(&mut connection, tcp, left.min(STOP_POLL))?;
    }
    let certificate = connection.peer_certificates()?.first()?;
    let key = crate::identity::public_key_hash(certificate.as_ref())?;
    Some((connection, key))
}

fn serve(shared: &Shared, mut tcp: TcpStream, handshaking: Slot, _connection: &Slot) {
    let started = Instant::now();
    let Some((connection, key)) = handshake(shared, &mut tcp, started) else {
        return;
    };
    drop(handshaking);
    let mut stream = StreamOwned::new(connection, tcp);
    // A device the person has not paired may send one line, to pair, and only while a window is
    // open. Anything else about it ends the connection with nothing said.
    if !matches!(shared.registry.standing(&key), Standing::Paired(_))
        && !pair(shared, &mut stream, &key, started)
    {
        return;
    }
    let Ok(ending) = stream.sock.try_clone() else {
        return;
    };
    let Some(live) = shared.registry.connect(&key, ending) else {
        return;
    };
    let StreamOwned {
        conn: connection,
        sock: socket,
    } = stream;
    if let Ok(writing) = socket.try_clone()
        && writing.set_write_timeout(Some(shared.limits.write)).is_ok()
    {
        let outbox = Outbox::new(connection, writing);
        // The listener sets this before it ends the connections it holds, so a connection that was
        // not held yet is ended here and one that was is ended there.
        if !shared.stopping.load(Ordering::SeqCst)
            && let Some(Some(serving)) = shared.registry.open(&key, &live, |device| {
                shared.service.open(device, outbox.clone())
            })
        {
            serve_lines(shared, &key, &outbox, socket, &*serving);
            // Ended before what served it is let go, which may wait on the host, so nothing more
            // reaches the device once a line of it is refused. What served it is let go before the
            // registry hears the connection ended.
            outbox.end();
            drop(serving);
        }
        outbox.end();
    }
    shared.registry.disconnect(&key, &live);
}

/// The first line of a connection. What has been decrypted is taken a byte at a time, so nothing
/// past the line is taken from the next lines, and when none is left one more read of the socket is
/// made, so the time, the length and whether the listener was told to stop are looked at after each
/// read and not after each record: a record that arrives a byte at a time is not waited for. A line
/// that does not end in time, or is longer than the limit, is not read.
fn first_line(
    shared: &Shared,
    stream: &mut StreamOwned<ServerConnection, TcpStream>,
    deadline: Instant,
) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match stream.conn.reader().read(&mut byte) {
            Ok(0) => return None,
            Ok(_) => {
                if byte[0] == b'\n' {
                    return Some(line);
                }
                if line.len() >= shared.limits.first_line {
                    return None;
                }
                line.push(byte[0]);
                continue;
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => return None,
        }
        if shared.stopping.load(Ordering::SeqCst) {
            return None;
        }
        let left = deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())?;
        read_some(&mut stream.conn, &mut stream.sock, left.min(STOP_POLL))?;
    }
}

/// What the first line of a device that is not paired asked: the proof of the secret and what the
/// phone calls itself, and the id to answer under.
struct Begin {
    id: u64,
    proof: Vec<u8>,
    label: Option<String>,
}

/// The longest label a phone may give itself, in bytes.
const LABEL: usize = 64;

fn begin_of(line: &[u8]) -> Option<Begin> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let request = value.as_object()?;
    if request.get("method")?.as_str()? != pairing::BEGIN {
        return None;
    }
    // A request with no number to answer under has nobody to be answered.
    let id = request.get("id")?.as_u64()?;
    let params = request.get("params")?.as_object()?;
    Some(Begin {
        id,
        proof: unhex(params.get("proof")?.as_str()?)?,
        label: params
            .get("label")
            .and_then(Value::as_str)
            .filter(|label| label.len() <= LABEL)
            .map(str::to_string),
    })
}

/// Pair the device on this connection if its person lets it, answering it once they have typed its
/// code. `false` where the connection is not to go on.
fn pair(
    shared: &Shared,
    stream: &mut StreamOwned<ServerConnection, TcpStream>,
    key: &KeyHash,
    started: Instant,
) -> bool {
    if !shared.invitations.is_open() {
        return false;
    }
    let deadline = started + shared.limits.handshake;
    let Some(line) = first_line(shared, stream, deadline) else {
        return false;
    };
    let Some(begin) = begin_of(&line) else {
        return false;
    };
    let mut exporter = [0u8; 32];
    if stream
        .conn
        .export_keying_material(
            &mut exporter,
            pairing::EXPORTER_LABEL,
            Some(pairing::EXPORTER_CONTEXT),
        )
        .is_err()
    {
        return false;
    }
    let Some(ticket) = shared
        .invitations
        .prove(&begin.proof, &exporter, key, begin.label)
    else {
        return false;
    };
    if shared.invitations.wait(&ticket) != Outcome::Paired {
        return false;
    }
    stream
        .sock
        .set_write_timeout(Some(shared.limits.write))
        .is_ok()
        && send_line(
            stream,
            &json!({"id": begin.id, "ok": {"paired": true}}).to_string(),
        )
        .is_ok()
}

/// Write `line` and a newline to the device, a write at a time with the socket's write timeout on
/// each, so that a device that reads nothing ends the connection when a write makes no progress for
/// that time. `StreamOwned`'s own write is not used: when a write times out it goes on to read the
/// socket, which a device that has stopped talking never answers, and no limit is reached.
fn send_line(stream: &mut StreamOwned<ServerConnection, TcpStream>, line: &str) -> io::Result<()> {
    write_line(&mut stream.conn, &stream.sock, line)
}

/// What reading a line found.
enum Next {
    Line(String),
    /// No line ended before the time the caller gave. What came of one is kept for the next read.
    Quiet,
    /// The device closed, or its bytes were not a line of text.
    End,
    /// A line reached the limit without ending.
    Oversized,
}

/// A paired device's connection, read one socket read at a time with the time looked at after each,
/// as the first line is. `StreamOwned`'s own read reads until a record is whole, with the socket's
/// timeout starting again at each read, so a device sending a byte of a record now and then would
/// keep the host waiting past `until`. A read that finds nothing by `until` fails with `WouldBlock`.
///
/// The socket is read with no lock held, and what came in is decrypted under the lock the
/// [`Outbox`] writes under, so a write to the device never waits on the device sending something.
struct Deadlined {
    outbox: Outbox,
    socket: TcpStream,
    /// Bytes read from the socket that the TLS connection has not yet taken.
    raw: Vec<u8>,
    /// Decrypted bytes not yet read, from `taken` on.
    plain: Vec<u8>,
    taken: usize,
    /// Whether the device said it is closing.
    closed: bool,
    /// Whether what the connection decrypted with its handshake has been taken.
    drained: bool,
    until: Instant,
    /// When decrypted bytes last came in.
    heard: Instant,
}

/// How much of the socket is read at a time: one record's worth.
const READ: usize = 16 * 1024 + 256;

impl Deadlined {
    /// Give the TLS connection what was read and take what it decrypts. `false` where the
    /// connection failed.
    fn decrypt(&mut self) -> bool {
        let outbox = self.outbox.clone();
        let mut connection = outbox.connection();
        let mut unread = &self.raw[..];
        let taken = match connection.read_tls(&mut unread) {
            Ok(taken) if taken > 0 => taken,
            _ => return false,
        };
        self.raw.drain(..taken);
        if connection.process_new_packets().is_err() {
            return false;
        }
        self.take_plaintext(&mut connection)
    }

    /// Take what the connection holds decrypted, which includes what came in with the handshake.
    /// `false` where the connection failed.
    fn take_plaintext(&mut self, connection: &mut ServerConnection) -> bool {
        let mut chunk = [0u8; READ];
        loop {
            match connection.reader().read(&mut chunk) {
                Ok(0) => {
                    self.closed = true;
                    break;
                }
                Ok(read) => self.plain.extend_from_slice(&chunk[..read]),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(_) => return false,
            }
        }
        // What the connection has to say in answer, such as an alert, goes with the next write if
        // this one cannot be made.
        while connection.wants_write() {
            if connection.write_tls(&mut &self.outbox.0.socket).is_err() {
                break;
            }
        }
        true
    }
}

impl Read for Deadlined {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.taken < self.plain.len() {
                let read = buffer.len().min(self.plain.len() - self.taken);
                buffer[..read].copy_from_slice(&self.plain[self.taken..self.taken + read]);
                self.taken += read;
                if self.taken == self.plain.len() {
                    self.plain.clear();
                    self.taken = 0;
                }
                self.heard = Instant::now();
                return Ok(read);
            }
            // Nothing at all is the device saying it is closing.
            if self.closed {
                return Ok(0);
            }
            if !self.raw.is_empty() {
                // A connection that failed is the end of what it sends.
                if !self.decrypt() {
                    return Ok(0);
                }
                continue;
            }
            if !self.drained {
                self.drained = true;
                let outbox = self.outbox.clone();
                if !self.take_plaintext(&mut outbox.connection()) {
                    return Ok(0);
                }
                continue;
            }
            let Some(left) = self
                .until
                .checked_duration_since(Instant::now())
                .filter(|left| !left.is_zero())
            else {
                return Err(io::ErrorKind::WouldBlock.into());
            };
            if self.socket.set_read_timeout(Some(left)).is_err() {
                return Ok(0);
            }
            let mut chunk = [0u8; READ];
            match (&self.socket).read(&mut chunk) {
                Ok(0) => return Ok(0),
                Ok(read) => self.raw.extend_from_slice(&chunk[..read]),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => return Ok(0),
            }
        }
    }
}

/// The next line from `reader`. `pending` holds what came of a line before a read that found nothing
/// in its time, so a line that arrives across a wait is read whole. A line is at most `most` bytes,
/// newline excluded.
fn read_line(reader: &mut impl BufRead, pending: &mut Vec<u8>, most: usize) -> Next {
    if pending.len() > most {
        return Next::Oversized;
    }
    let limit = u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1);
    let held = u64::try_from(pending.len()).unwrap_or(u64::MAX);
    match reader
        .by_ref()
        .take(limit.saturating_sub(held))
        .read_until(b'\n', pending)
    {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            Next::Quiet
        }
        Err(_) => Next::End,
        Ok(_) if pending.last() == Some(&b'\n') => {
            pending.pop();
            String::from_utf8(std::mem::take(pending)).map_or(Next::End, Next::Line)
        }
        Ok(_) if pending.len() > most => Next::Oversized,
        // The end of the stream, with or without part of a line before it: bytes with no end of line
        // are not a request.
        Ok(_) => Next::End,
    }
}

/// Answer a paired device's lines until it ends the connection or breaks a limit. When the host has
/// written nothing to it for the heartbeat's time it sends [`HEARTBEAT`], and a device that has sent
/// nothing for the silence allowed has its connection ended. Each wait for a line lasts until the
/// sooner of the two, so the silence is held to its time and not to the next heartbeat after it.
fn serve_lines(
    shared: &Shared,
    key: &KeyHash,
    outbox: &Outbox,
    socket: TcpStream,
    serving: &dyn Serving,
) {
    let started = Instant::now();
    let mut reader = BufReader::new(Deadlined {
        outbox: outbox.clone(),
        socket,
        raw: Vec::new(),
        plain: Vec::new(),
        taken: 0,
        closed: false,
        drained: false,
        until: started,
        heard: started,
    });
    let mut pending = Vec::new();
    loop {
        let now = Instant::now();
        let Some(silence_left) = (reader.get_ref().heard + shared.limits.silence)
            .checked_duration_since(now)
            .filter(|left| !left.is_zero())
        else {
            return;
        };
        let heartbeat_left =
            (outbox.wrote() + shared.limits.heartbeat).saturating_duration_since(now);
        if heartbeat_left.is_zero() {
            if outbox.send(HEARTBEAT).is_err() {
                return;
            }
            continue;
        }
        reader.get_mut().until = now + silence_left.min(heartbeat_left);
        let line = match read_line(&mut reader, &mut pending, shared.limits.line) {
            Next::Line(line) => line,
            Next::Quiet => continue,
            Next::End | Next::Oversized => return,
        };
        if line.trim().is_empty() {
            continue;
        }
        let prepared = serving.prepare(&line);
        let answered = shared
            .registry
            .answer(key, prepared.operation, prepared.answer);
        let Ok(lines) = answered else {
            return;
        };
        for line in &lines {
            if outbox.send(line).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Next, read_line};
    use std::collections::VecDeque;
    use std::io::{self, BufReader, Read};

    /// Gives its parts one read each, and fails with `WouldBlock` where a part is `None`, as a
    /// connection does when nothing comes in its time.
    struct Parts(VecDeque<Option<&'static [u8]>>);

    impl Read for Parts {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            match self.0.pop_front() {
                None => Ok(0),
                Some(None) => Err(io::ErrorKind::WouldBlock.into()),
                Some(Some(part)) => {
                    let taken = part.len().min(buffer.len());
                    buffer[..taken].copy_from_slice(&part[..taken]);
                    if taken < part.len() {
                        self.0.push_front(Some(&part[taken..]));
                    }
                    Ok(taken)
                }
            }
        }
    }

    fn reader(parts: &[Option<&'static [u8]>]) -> BufReader<Parts> {
        BufReader::new(Parts(parts.iter().copied().collect()))
    }

    fn line(next: Next) -> Option<String> {
        match next {
            Next::Line(line) => Some(line),
            _ => None,
        }
    }

    /// Lines are taken in order and whole, several from one read and one across reads that found
    /// nothing in their time, and the end of the stream after them is the end.
    #[test]
    fn lines_are_taken_whole_across_reads_that_find_nothing() {
        let mut reader = reader(&[
            Some(b"one\ntwo\nthr"),
            None,
            Some(b"ee"),
            None,
            None,
            Some(b"\n"),
        ]);
        let mut pending = Vec::new();
        assert_eq!(
            line(read_line(&mut reader, &mut pending, 8)).as_deref(),
            Some("one")
        );
        assert_eq!(
            line(read_line(&mut reader, &mut pending, 8)).as_deref(),
            Some("two")
        );
        assert!(matches!(
            read_line(&mut reader, &mut pending, 8),
            Next::Quiet
        ));
        assert!(matches!(
            read_line(&mut reader, &mut pending, 8),
            Next::Quiet
        ));
        assert!(matches!(
            read_line(&mut reader, &mut pending, 8),
            Next::Quiet
        ));
        assert_eq!(
            line(read_line(&mut reader, &mut pending, 8)).as_deref(),
            Some("three")
        );
        assert!(matches!(read_line(&mut reader, &mut pending, 8), Next::End));
    }

    /// A line of exactly the limit is taken, also when it came in parts, one byte more is too long
    /// whether or not its newline has come, a line that is not text is the end, and so is part of a
    /// line the stream ends in.
    #[test]
    fn a_line_at_the_limit_is_taken_and_one_past_it_is_too_long() {
        let mut pending = Vec::new();
        let mut parts = reader(&[Some(b"12"), None, Some(b"34\n"), Some(b"12345")]);
        assert!(matches!(
            read_line(&mut parts, &mut pending, 4),
            Next::Quiet
        ));
        assert_eq!(
            line(read_line(&mut parts, &mut pending, 4)).as_deref(),
            Some("1234")
        );
        assert!(matches!(
            read_line(&mut parts, &mut pending, 4),
            Next::Oversized
        ));
        let mut pending = Vec::new();
        let mut parts = reader(&[Some(b"123"), None, Some(b"45\n")]);
        assert!(matches!(
            read_line(&mut parts, &mut pending, 4),
            Next::Quiet
        ));
        assert!(matches!(
            read_line(&mut parts, &mut pending, 4),
            Next::Oversized
        ));
        let mut pending = Vec::new();
        assert!(matches!(
            read_line(&mut reader(&[Some(b"\xff\n")]), &mut pending, 4),
            Next::End
        ));
        let mut pending = Vec::new();
        assert!(matches!(
            read_line(&mut reader(&[Some(b"12")]), &mut pending, 4),
            Next::End
        ));
    }
}
