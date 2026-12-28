//! Pure-Rust RFC 6455 WebSocket client (and loopback test server) over `bravebot-net`'s policy
//! gate, trust roots, and proxy configuration.
//!
//! Keeps all outbound network connections inside `bravebot-net` with zero extra third-party
//! dependencies (using `rustls`, `webpki-roots`, `ring`, and `base64` already in the workspace).
//! Every outbound connection passes `Policy::before_network` (NET-1), trusts the roots
//! `Transport` resolved from `SSL_CERT_FILE`/`SSL_CERT_DIR` (NET-7), and tunnels through the
//! proxy `Transport` resolved from `ALL_PROXY`/`HTTPS_PROXY`/`HTTP_PROXY` and `NO_PROXY` (NET-8).
//! A plain (unencrypted) `ws` connection is permitted only for loopback hosts (`127.0.0.1`, `localhost`, `[::1]`), only
//! when every address the host resolves to is loopback, and never through a proxy (NET-13).

use crate::transport::{ProxyHop, Transport};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bravebot_core::event::Sink;
use bravebot_core::paging::within;
use bravebot_core::policy::{Denial, Policy};
use bravebot_core::url::{host_of, socket_of};
use ring::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY};
use ring::rand::{SecureRandom, SystemRandom};
use rustls::pki_types::ServerName;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// Maximum time to wait for the remainder of a frame once its first byte has arrived.
const MID_FRAME_DEADLINE: Duration = Duration::from_secs(15);

/// RFC 6455 §1.3 WebSocket handshake GUID.
const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Hard limit (16 MiB) on the payload of one WebSocket frame. A connection's message cap is never
/// above it.
const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Default cap (4 MiB) on one assembled message. An event of the realtime voice protocol is far
/// smaller, so a connection holds a message to this unless [`WebSocket::set_max_message_bytes`]
/// changes it, and never above [`MAX_FRAME_BYTES`].
const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

/// Most bytes of a payload that are allocated and asked of the socket at once. A payload is read in
/// pieces this size, so the buffer grows with what has arrived and a frame that states a length it
/// never sends allocates little.
const PAYLOAD_CHUNK_BYTES: usize = 64 * 1024;

/// Maximum HTTP upgrade response/request header block size.
const MAX_HANDSHAKE_BYTES: usize = 32 * 1024;

/// How long the whole HTTP head of an upgrade request, an upgrade response or a proxy's answer to
/// CONNECT may take to arrive, from the first read. The socket's own read timeout restarts at each
/// byte, so without this a peer that sends one byte just inside it holds the handshake for as long
/// as 32 KiB of such bytes take. No other constant bounds a handshake.
const HANDSHAKE_HEAD_DEADLINE: Duration = Duration::from_secs(15);

/// How long a client's whole handshake may take from the connected socket: for a `wss` target the
/// TLS handshake, then the upgrade request and the head of the answer. A TLS read keeps reading the
/// socket until a record is whole, and the socket's read timeout restarts at each read, so a peer
/// that sends a byte now and then keeps one call inside the TLS library for as long as it likes.
/// The deadline is therefore enforced on the socket and not between reads.
const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(15);

const OP_CONT: u8 = 0x0;
const OP_TEXT: u8 = 0x1;
const OP_BINARY: u8 = 0x2;
const OP_CLOSE: u8 = 0x8;
const OP_PING: u8 = 0x9;
const OP_PONG: u8 = 0xA;

/// Not an opcode: [`WsReader::read_frame`] reports the end of the TCP connection, with no close frame
/// before it, as a frame with this value. A real opcode has four bits, so the peer cannot send it.
const OP_EOF: u8 = 0xFF;

/// Most bytes of a close frame's reason that are read. RFC 6455 section 5.5 limits a control frame
/// to 125 bytes, two of them the status code.
const MOST_CLOSE_REASON_BYTES: usize = 123;

/// How long a reader waits to answer a close frame. The answer is a courtesy to a peer that is
/// ending the connection, so a socket that cannot take it is given up on quickly.
const CLOSE_ECHO_DEADLINE: Duration = Duration::from_millis(250);

/// How the connection ended, as far as the peer said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseInfo {
    /// The status code (RFC 6455 section 7.4) the close frame carried, if it carried one.
    pub code: Option<u16>,
    /// The reason text the close frame carried, cut to 123 bytes and with control characters
    /// removed, so it can be shown on a terminal.
    pub reason: String,
    /// False when the TCP connection ended with no close frame, so there is no code or reason.
    pub frame_received: bool,
}

/// A WebSocket message read from the connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsMessage {
    Text(String),
    Binary(Vec<u8>),
    Close(CloseInfo),
}

/// Read the payload of a close frame: a two byte status code, then the reason. A payload shorter
/// than a code has neither.
fn parse_close(payload: &[u8]) -> CloseInfo {
    let (code, rest) = match payload {
        [hi, lo, rest @ ..] => (Some(u16::from_be_bytes([*hi, *lo])), rest),
        _ => (None, &[][..]),
    };
    let rest = rest.get(..MOST_CLOSE_REASON_BYTES).unwrap_or(rest);
    let reason = String::from_utf8_lossy(rest)
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    CloseInfo {
        code,
        reason,
        frame_received: true,
    }
}

/// Errors from connecting or speaking over a WebSocket.
#[derive(Debug)]
pub enum WsError {
    Policy(Denial),
    InvalidUrl(String),
    SchemeRefused(String),
    Connect(String),
    Tls(String),
    Handshake(String),
    Io(String),
    /// The peer sent a frame, or frames in an order, that RFC 6455 does not allow. A new connection
    /// to the same peer would be refused the same way, so a caller does not retry on it as it does
    /// on [`WsError::Io`].
    Protocol(String),
    Closed,
    /// The peer answered none of the keepalive pings sent to it.
    KeepaliveTimeout,
}

impl fmt::Display for WsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Policy(denial) => write!(f, "WebSocket denied by policy: {denial}"),
            Self::InvalidUrl(msg) => write!(f, "invalid WebSocket URL: {msg}"),
            Self::SchemeRefused(msg) => write!(f, "WebSocket scheme refused: {msg}"),
            Self::Connect(msg) => write!(f, "WebSocket connect failed: {msg}"),
            Self::Tls(msg) => write!(f, "WebSocket TLS error: {msg}"),
            Self::Handshake(msg) => write!(f, "WebSocket handshake failed: {msg}"),
            Self::Io(msg) => write!(f, "WebSocket I/O error: {msg}"),
            Self::Protocol(msg) => write!(f, "WebSocket protocol error: {msg}"),
            Self::Closed => write!(f, "WebSocket closed"),
            Self::KeepaliveTimeout => write!(f, "WebSocket peer did not answer a keepalive ping"),
        }
    }
}

impl std::error::Error for WsError {}

enum WsStream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl WsStream {
    fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Plain(tcp) => tcp.set_read_timeout(timeout),
            Self::Tls(tls) => tls.sock.set_read_timeout(timeout),
        }
    }

    fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Plain(tcp) => tcp.set_write_timeout(timeout),
            Self::Tls(tls) => tls.sock.set_write_timeout(timeout),
        }
    }
}

impl Read for WsStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(tcp) => tcp.read(buf),
            Self::Tls(tls) => tls.read(buf),
        }
    }
}

impl Write for WsStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(tcp) => tcp.write(buf),
            Self::Tls(tls) => tls.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(tcp) => tcp.flush(),
            Self::Tls(tls) => tls.flush(),
        }
    }
}

/// The socket shared by the read side and the write side of one connection.
///
/// A read and a write each hold `io` for one call, so a reader waiting out its poll timeout delays
/// a writer by at most that timeout. `closer` is a second handle to the same socket that is used
/// without taking `io`, so a thread can end the connection while another is blocked in a call on
/// it. `broken` is set by the first failure that leaves the byte stream in an unknown position (a
/// write that failed part way through a frame, or a frame cut off mid-read) and by [`Shared::close`].
/// Every later read and write is refused, so the stream is never used again after it may be corrupt.
struct Shared {
    io: Mutex<WsStream>,
    closer: TcpStream,
    broken: std::sync::atomic::AtomicBool,
    /// Held for the whole of one frame, so two frames never interleave on the wire.
    gate: Mutex<()>,
    /// A ping's answer, sent by the writer after its next frame or by [`WsWriter::flush_pong`].
    pending_pong: Mutex<Option<Vec<u8>>>,
    /// Why a write closed the connection. Set before the socket is shut down, so a thread that
    /// sees the connection closed can already read the reason.
    failure: Mutex<Option<String>>,
    /// Writers waiting for `io`. `Mutex` does not hand the lock to a thread that is waiting for it,
    /// so a thread that releases `io` and takes it again at once, as a polling reader or a writer
    /// retrying a blocked write does, can keep the other side out indefinitely. Each side counts
    /// itself while it waits and the other side waits for the count to drop before it takes `io`.
    writers_waiting: std::sync::atomic::AtomicUsize,
    /// Readers waiting for `io`; see `writers_waiting`.
    readers_waiting: std::sync::atomic::AtomicUsize,
    /// When the reader last read a whole frame of any kind, which shows the peer is there.
    heard: Mutex<Instant>,
    /// When the keepalive ping that nothing has answered yet was sent.
    ping_sent: Mutex<Option<Instant>>,
}

impl Shared {
    fn new(stream: WsStream) -> Result<Arc<Self>, WsError> {
        let closer = match &stream {
            WsStream::Plain(tcp) => tcp.try_clone(),
            WsStream::Tls(tls) => tls.sock.try_clone(),
        }
        .map_err(|err| WsError::Io(err.to_string()))?;
        Ok(Arc::new(Self {
            io: Mutex::new(stream),
            closer,
            broken: std::sync::atomic::AtomicBool::new(false),
            gate: Mutex::new(()),
            pending_pong: Mutex::new(None),
            failure: Mutex::new(None),
            writers_waiting: std::sync::atomic::AtomicUsize::new(0),
            readers_waiting: std::sync::atomic::AtomicUsize::new(0),
            heard: Mutex::new(Instant::now()),
            ping_sent: Mutex::new(None),
        }))
    }

    fn note_heard(&self) {
        *self.heard.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, WsStream> {
        self.io.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Take `io` for a write. If a reader is waiting for `io`, wait a millisecond at a time, up to
    /// [`YIELD_LIMIT`] times, so the reader takes it first, then count as a waiting writer.
    fn lock_for_write(&self) -> std::sync::MutexGuard<'_, WsStream> {
        Self::yield_to(&self.readers_waiting);
        self.writers_waiting
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        let guard = self.lock();
        self.writers_waiting
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
        guard
    }

    /// Take `io` for a read. If a writer is waiting for `io`, wait a millisecond at a time, up to
    /// [`YIELD_LIMIT`] times, so the writer takes it first, then count as a waiting reader.
    fn lock_for_read(&self) -> std::sync::MutexGuard<'_, WsStream> {
        Self::yield_to(&self.writers_waiting);
        self.readers_waiting
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        let guard = self.lock();
        self.readers_waiting
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
        guard
    }

    /// Wait while `other` is above zero, a millisecond at a time and at most [`YIELD_LIMIT`] times.
    /// Each side counts itself only while it is blocked on `io`, so two sides that retry in turn
    /// hand `io` back and forth and neither starves the other.
    fn yield_to(other: &std::sync::atomic::AtomicUsize) {
        for _ in 0..YIELD_LIMIT {
            if other.load(std::sync::atomic::Ordering::Acquire) == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn is_broken(&self) -> bool {
        self.broken.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Mark the connection unusable and close the socket in both directions.
    fn close(&self) {
        self.broken
            .store(true, std::sync::atomic::Ordering::Release);
        drop(self.closer.shutdown(Shutdown::Both));
    }
}

/// Parsed target of a `ws://` or `wss://` URL, derived once through `bravebot_core::url`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedTarget {
    tls: bool,
    /// Equivalent `https://` or `http://` URL for `Policy::before_network`.
    policy_url: String,
    host: String,
    port: u16,
    host_header: String,
    request_target: String,
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

/// Verify that `peer` is a loopback address before accepting a test WebSocket handshake.
#[cfg(any(test, feature = "test-server"))]
fn check_loopback_peer(peer: SocketAddr) -> Result<(), WsError> {
    if !peer.ip().is_loopback() {
        return Err(WsError::SchemeRefused(
            "accept_loopback only accepts loopback peers".to_string(),
        ));
    }
    Ok(())
}

/// Parse a `wss://` or loopback `ws://` URL once via `bravebot_core::url::{host_of, socket_of}`.
fn parse_target(url: &str) -> Result<ParsedTarget, WsError> {
    let (tls, http_url, rest) = if let Some(rest) = url.strip_prefix("wss://") {
        (true, format!("https://{rest}"), rest)
    } else if let Some(rest) = url.strip_prefix("ws://") {
        (false, format!("http://{rest}"), rest)
    } else {
        return Err(WsError::SchemeRefused(
            "only wss:// (and ws:// on loopback) are supported".to_string(),
        ));
    };

    // Reject userinfo in authority before handing off.
    let split_at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (raw_authority, tail) = rest.split_at(split_at);
    if raw_authority.contains('@') {
        return Err(WsError::InvalidUrl(
            "userinfo is not permitted in WebSocket URLs".to_string(),
        ));
    }

    // Use `bravebot_core::url` helpers once for host and socket (CMP-001).
    let Some(host) = host_of(&http_url) else {
        return Err(WsError::InvalidUrl("missing or invalid host".to_string()));
    };
    let Some(socket) = socket_of(&http_url) else {
        return Err(WsError::InvalidUrl(
            "missing or invalid socket/port".to_string(),
        ));
    };

    let (_, host_port) = socket
        .split_once("://")
        .ok_or_else(|| WsError::InvalidUrl("malformed socket".to_string()))?;
    let (_, port_str) = host_port
        .rsplit_once(':')
        .ok_or_else(|| WsError::InvalidUrl("missing port".to_string()))?;
    let port = port_str
        .parse::<u16>()
        .map_err(|_| WsError::InvalidUrl("invalid port".to_string()))?;

    let bare_host = host.trim_matches(['[', ']']).to_string();
    if !tls && !is_loopback_host(&bare_host) {
        return Err(WsError::SchemeRefused(
            "ws:// is permitted only for loopback hosts; use wss://".to_string(),
        ));
    }

    let default_port = if tls { 443 } else { 80 };
    let path_and_query = tail.split('#').next().unwrap_or("");
    let request_target = if path_and_query.is_empty() {
        "/".to_string()
    } else if path_and_query.starts_with('?') {
        format!("/{path_and_query}")
    } else {
        path_and_query.to_string()
    };

    let host_header = if port == default_port {
        if bare_host.contains(':') {
            format!("[{bare_host}]")
        } else {
            bare_host.clone()
        }
    } else if bare_host.contains(':') {
        format!("[{bare_host}]:{port}")
    } else {
        format!("{bare_host}:{port}")
    };

    Ok(ParsedTarget {
        tls,
        policy_url: http_url,
        host: bare_host,
        port,
        host_header,
        request_target,
    })
}

fn compute_accept_key(client_key: &str) -> String {
    let mut ctx = Context::new(&SHA1_FOR_LEGACY_USE_ONLY);
    ctx.update(client_key.trim().as_bytes());
    ctx.update(WS_GUID.as_bytes());
    BASE64.encode(ctx.finish().as_ref())
}

fn random_bytes<const N: usize>(rng: &SystemRandom) -> Result<[u8; N], WsError> {
    let mut buf = [0u8; N];
    rng.fill(&mut buf)
        .map_err(|_| WsError::Io("system CSPRNG failed".to_string()))?;
    Ok(buf)
}

/// How a handshake watched by [`bound_handshake`] stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HandshakeState {
    Running,
    Done,
    TimedOut,
}

/// Run `handshake`, and shut down `socket` if it has not returned within `deadline`, which ends a
/// call blocked in it on that socket, whatever the peer sends. `socket` is a second handle to the
/// one `handshake` uses. A handshake that the deadline ended returns an error that says so, in
/// place of the error the shut down socket gave it. One that returned first is never cut off: the
/// state is decided under a lock by whichever of the two gets there first.
fn bound_handshake<T>(
    socket: TcpStream,
    deadline: Duration,
    handshake: impl FnOnce() -> Result<T, WsError>,
) -> Result<T, WsError> {
    let state = Arc::new((Mutex::new(HandshakeState::Running), Condvar::new()));
    let watch = Arc::clone(&state);
    let watchdog = std::thread::Builder::new()
        .name("websocket-handshake-deadline".to_string())
        .spawn(move || {
            let (lock, changed) = &*watch;
            let guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
            let (mut guard, _) = changed
                .wait_timeout_while(guard, deadline, |s| *s == HandshakeState::Running)
                .unwrap_or_else(PoisonError::into_inner);
            if *guard == HandshakeState::Running {
                *guard = HandshakeState::TimedOut;
                drop(socket.shutdown(Shutdown::Both));
            }
        })
        .map_err(|err| WsError::Io(err.to_string()))?;
    let result = handshake();
    let timed_out = {
        let (lock, changed) = &*state;
        let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        if *guard == HandshakeState::Running {
            *guard = HandshakeState::Done;
        }
        changed.notify_all();
        *guard == HandshakeState::TimedOut
    };
    drop(watchdog.join());
    if timed_out {
        return Err(WsError::Handshake(format!(
            "WebSocket handshake not complete within {deadline:?}"
        )));
    }
    result
}

/// Read HTTP headers until `\r\n\r\n`, returning the header text, within
/// [`HANDSHAKE_HEAD_DEADLINE`] of the first read. Public for the fuzz targets, which read a head
/// from a byte slice. The client and `accept_loopback` both read a head with it.
#[doc(hidden)]
pub fn read_http_head(stream: &mut impl Read) -> Result<String, WsError> {
    read_http_head_within(stream, HANDSHAKE_HEAD_DEADLINE, &Instant::now)
}

/// [`read_http_head`] with the whole-head `deadline` and the clock handed in, so a test drives
/// the deadline without waiting. The bytes are read one at a time and never past `\r\n\r\n`, since
/// what follows the head is the frame stream. The deadline is checked after every read, so a peer
/// that sends one byte per read timeout is cut off when it passes.
fn read_http_head_within(
    stream: &mut impl Read,
    deadline: Duration,
    now: &dyn Fn() -> Instant,
) -> Result<String, WsError> {
    let mut buf = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    let started = now();
    while buf.len() < MAX_HANDSHAKE_BYTES {
        let n = stream
            .read(&mut byte)
            .map_err(|err| WsError::Handshake(err.to_string()))?;
        if n == 0 {
            return Err(WsError::Handshake(
                "EOF during WebSocket handshake".to_string(),
            ));
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            return String::from_utf8(buf)
                .map_err(|_| WsError::Handshake("non-UTF-8 handshake headers".to_string()));
        }
        if now().saturating_duration_since(started) >= deadline {
            return Err(WsError::Handshake(format!(
                "handshake headers not complete within {deadline:?}"
            )));
        }
    }
    Err(WsError::Handshake(
        "handshake headers too large".to_string(),
    ))
}

/// Check the head of a server's answer to the upgrade request: status 101, a
/// `Sec-WebSocket-Accept` header equal to `expected_accept`, `Upgrade: websocket` and a
/// `Connection` header that lists `upgrade` (RFC 6455 section 4.1). Header names and the values
/// of `Upgrade` and `Connection` are compared without case. Public for the fuzz targets.
#[doc(hidden)]
pub fn check_upgrade_response(head: &str, expected_accept: &str) -> Result<(), WsError> {
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    if !status_line.starts_with("HTTP/1.1 101") {
        return Err(WsError::Handshake(format!(
            "server refused WebSocket upgrade: {status_line}"
        )));
    }

    let mut accept_ok = false;
    let mut upgrade_ok = false;
    let mut connection_ok = false;
    for line in lines {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let name = k.trim();
        if name.eq_ignore_ascii_case("sec-websocket-accept") {
            accept_ok |= v.trim() == expected_accept;
        } else if name.eq_ignore_ascii_case("upgrade") {
            upgrade_ok |= v.trim().eq_ignore_ascii_case("websocket");
        } else if name.eq_ignore_ascii_case("connection") {
            connection_ok |= v
                .split(',')
                .any(|token| token.trim().eq_ignore_ascii_case("upgrade"));
        }
    }
    if !accept_ok {
        return Err(WsError::Handshake(
            "missing or invalid Sec-WebSocket-Accept header".to_string(),
        ));
    }
    if !upgrade_ok {
        return Err(WsError::Handshake(
            "missing or invalid Upgrade header: expected websocket".to_string(),
        ));
    }
    if !connection_ok {
        return Err(WsError::Handshake(
            "missing or invalid Connection header: expected upgrade".to_string(),
        ));
    }
    Ok(())
}

/// Turns a host and port into the addresses to connect to. [`system_resolver`] in the product; a
/// test hands in its own, since the system resolver cannot be made to answer with a chosen address.
type Resolver<'a> = &'a dyn Fn(&str, u16) -> io::Result<Vec<SocketAddr>>;

fn system_resolver(host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
    let addr_str = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    addr_str.to_socket_addrs().map(Iterator::collect)
}

/// Refuse `addrs` unless every one is a loopback address (NET-13). An IPv4 address carried in an
/// IPv6 one (`::ffff:a.b.c.d`) is judged as the IPv4 address it carries, so `::ffff:127.0.0.1` is
/// loopback and `::ffff:198.51.100.10` is not. One address that is not loopback refuses the lot,
/// whatever its place in the list, since a connect to the others could be followed by a retry that
/// reaches it.
fn check_resolved_loopback(addrs: &[SocketAddr]) -> Result<(), WsError> {
    if addrs
        .iter()
        .all(|addr| crate::address::is_loopback(addr.ip()))
    {
        return Ok(());
    }
    Err(WsError::SchemeRefused(
        // nosemgrep: javascript.lang.security.detect-insecure-websocket.detect-insecure-websocket
        "ws:// is permitted only where the host resolves to loopback addresses; use wss://"
            .to_string(),
    ))
}

/// Connect to `host`, which resolves through `resolve`. With `loopback_only`, no connection is
/// attempted unless every address it resolved to is loopback.
fn dial_tcp(
    host: &str,
    port: u16,
    timeout: Duration,
    loopback_only: bool,
    resolve: Resolver<'_>,
) -> Result<TcpStream, WsError> {
    let mut addrs = resolve(host, port)
        .map_err(|err| WsError::Connect(err.to_string()))?
        .into_iter();
    let Some(first_addr) = addrs.next() else {
        return Err(WsError::Connect(
            "host resolved to no addresses".to_string(),
        ));
    };
    let addrs: Vec<SocketAddr> = std::iter::once(first_addr).chain(addrs).collect();
    if loopback_only {
        check_resolved_loopback(&addrs)?;
    }

    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(tcp) => {
                drop(tcp.set_nodelay(true));
                drop(tcp.set_read_timeout(Some(timeout)));
                drop(tcp.set_write_timeout(Some(timeout)));
                return Ok(tcp);
            }
            Err(err) => last_err = Some(err),
        }
    }
    Err(WsError::Connect(
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "could not connect".to_string()),
    ))
}

/// The TCP stream to `target`. A plain `ws` target is dialed directly and only when every address its
/// host resolves to is loopback: it never goes through a proxy, whatever `NO_PROXY` says, because a
/// proxy would be sent a cleartext request that is meant to stay on this machine (NET-13). A
/// `wss://` target goes through the proxy `transport` names unless `NO_PROXY` excludes its host
/// (NET-8).
fn open_tcp(
    target: &ParsedTarget,
    transport: &Transport,
    timeout: Duration,
    resolve: Resolver<'_>,
) -> Result<TcpStream, WsError> {
    if !target.tls {
        return dial_tcp(&target.host, target.port, timeout, true, resolve);
    }
    match transport.proxy_for(&target.host) {
        Some(proxy) => open_proxy_tunnel(&proxy, &target.host, target.port, timeout),
        None => dial_tcp(&target.host, target.port, timeout, false, resolve),
    }
}

fn open_proxy_tunnel(
    proxy: &ProxyHop,
    target_host: &str,
    target_port: u16,
    timeout: Duration,
) -> Result<TcpStream, WsError> {
    if proxy.tls {
        return Err(WsError::Connect(
            "HTTPS proxy tunneling for WebSockets is not supported; use an HTTP proxy".to_string(),
        ));
    }
    let mut tcp = dial_tcp(&proxy.host, proxy.port, timeout, false, &system_resolver)?;
    let authority = if target_host.contains(':') {
        format!("[{target_host}]:{target_port}")
    } else {
        format!("{target_host}:{target_port}")
    };
    // Holds the Proxy-Authorization line, so it is cleared on drop.
    let mut req = Zeroizing::new(format!(
        "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n"
    ));
    if let Some(auth) = &proxy.auth_header {
        req.push_str("Proxy-Authorization: ");
        req.push_str(auth);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    tcp.write_all(req.as_bytes())
        .map_err(|err| WsError::Connect(err.to_string()))?;
    tcp.flush()
        .map_err(|err| WsError::Connect(err.to_string()))?;

    let head = read_http_head(&mut tcp)?;
    let status = head.split("\r\n").next().unwrap_or("");
    if !status.starts_with("HTTP/1.1 200") && !status.starts_with("HTTP/1.0 200") {
        return Err(WsError::Connect(format!(
            "proxy refused CONNECT tunnel: {status}"
        )));
    }
    Ok(tcp)
}

/// How long one blocked write call holds the socket before it lets a read in. A write that
/// cannot make progress is retried in slices of this length, so a reader polling the same TLS
/// connection is delayed by at most one slice and not by the whole write deadline.
const WRITE_SLICE: Duration = Duration::from_millis(20);

/// Most 1 ms waits one side makes for the other side that is waiting for the socket.
const YIELD_LIMIT: u32 = 50;

/// Maximum time one frame may take to leave. Past it the connection is closed.
const WRITE_DEADLINE: Duration = Duration::from_secs(15);

fn would_block(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

impl Shared {
    /// Write all of `bytes` and flush, giving up and closing the connection after `deadline`.
    ///
    /// A write that fails after part of a frame is out leaves the peer's parser in the middle of a
    /// frame, so every failure here closes the connection and no later frame is written on it.
    fn write_fully(&self, bytes: &[u8], deadline: Duration) -> Result<(), WsError> {
        let started = Instant::now();
        let mut sent = 0;
        while sent < bytes.len() {
            if self.is_broken() {
                return Err(WsError::Closed);
            }
            let step = self.lock_for_write().write(&bytes[sent..]);
            match step {
                Ok(0) => return Err(self.fail("connection accepted no bytes".to_string())),
                Ok(n) => sent += n,
                Err(err) if would_block(&err) => {
                    if started.elapsed() >= deadline {
                        return Err(
                            self.fail("WebSocket write timed out; connection closed".to_string())
                        );
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => return Err(self.fail(err.to_string())),
            }
        }
        loop {
            if self.is_broken() {
                return Err(WsError::Closed);
            }
            let step = self.lock_for_write().flush();
            match step {
                Ok(()) => return Ok(()),
                Err(err) if would_block(&err) => {
                    if started.elapsed() >= deadline {
                        return Err(
                            self.fail("WebSocket write timed out; connection closed".to_string())
                        );
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => return Err(self.fail(err.to_string())),
            }
        }
    }

    /// Record why, close the connection, and report why. The reason is recorded first, so no
    /// thread can see the closed connection without it.
    fn fail(&self, reason: String) -> WsError {
        self.failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(|| reason.clone());
        self.close();
        WsError::Io(reason)
    }
}

/// The sending half of a connection. Frames are written whole and one at a time.
#[derive(Clone)]
pub struct WsWriter {
    shared: Arc<Shared>,
    is_client: bool,
    rng: SystemRandom,
    write_deadline: Duration,
}

impl WsWriter {
    /// Send a UTF-8 text frame.
    pub fn send_text(&self, text: &str) -> Result<(), WsError> {
        self.write_frame(OP_TEXT, text.as_bytes())
    }

    /// Send a close frame, then close the socket. Never fails.
    pub fn send_close(&self) -> Result<(), WsError> {
        drop(self.write_frame(OP_CLOSE, &[]));
        self.shared.close();
        Ok(())
    }

    /// Close the socket in both directions without a close frame, so a thread blocked reading or
    /// writing it returns at once. Every later send fails.
    pub fn abort(&self) {
        self.shared.close();
    }

    /// Send a close frame carrying `code` and `reason` and leave the socket open, so the stand-in
    /// server can read the answer. Compiled only where the stand-in server is, since the client
    /// never ends a connection with a code.
    #[cfg(any(test, feature = "test-server"))]
    pub fn send_close_with(&self, code: u16, reason: &str) {
        let mut payload = code.to_be_bytes().to_vec();
        let reason = reason.as_bytes();
        payload.extend_from_slice(reason.get(..MOST_CLOSE_REASON_BYTES).unwrap_or(reason));
        drop(self.write_frame(OP_CLOSE, &payload));
    }

    /// Whether a failure or [`WsWriter::abort`] has closed the connection.
    pub fn is_closed(&self) -> bool {
        self.shared.is_broken()
    }

    /// Why a write closed the connection, if one did. A thread that finds the connection closed
    /// can use this to report the write failure instead of a plain close.
    pub fn failure(&self) -> Option<WsError> {
        self.shared
            .failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .map(WsError::Io)
    }

    /// Queue the answer to a ping. The reader never writes to the socket, so it never waits on a
    /// peer that is not reading: the writer sends the pong after its next frame, or when it calls
    /// [`WsWriter::flush_pong`].
    fn send_pong(&self, payload: &[u8]) {
        *self
            .shared
            .pending_pong
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(payload.to_vec());
    }

    /// Send the answer to a ping that has not been sent yet, if there is one. Call it from the
    /// thread that writes, between frames.
    pub fn flush_pong(&self) {
        let pending = self
            .shared
            .pending_pong
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(pong) = pending {
            let _gate = self
                .shared
                .gate
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            drop(self.write_encoded(OP_PONG, &pong));
        }
    }

    fn write_frame(&self, opcode: u8, payload: &[u8]) -> Result<(), WsError> {
        let _gate = self
            .shared
            .gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let result = self.write_encoded(opcode, payload);
        let pending = self
            .shared
            .pending_pong
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let (Ok(()), Some(pong)) = (&result, pending) {
            drop(self.write_encoded(OP_PONG, &pong));
        }
        result
    }

    /// Encode one frame into a single buffer and write it. The caller holds the gate.
    fn write_encoded(&self, opcode: u8, payload: &[u8]) -> Result<(), WsError> {
        self.write_encoded_within(opcode, payload, self.write_deadline)
    }

    /// Answer a close frame the peer sent, with the status code it sent, then close the socket
    /// (RFC 6455 section 5.5.1). The answer is skipped when another frame is being written, and is
    /// given up on after [`CLOSE_ECHO_DEADLINE`], so a peer that is not reading never holds the
    /// reader.
    fn echo_close(&self, info: &CloseInfo) {
        if let Ok(_gate) = self.shared.gate.try_lock() {
            let payload: Vec<u8> = info
                .code
                .map_or_else(Vec::new, |code| code.to_be_bytes().to_vec());
            if self
                .write_encoded_within(OP_CLOSE, &payload, CLOSE_ECHO_DEADLINE)
                .is_err()
            {
                // The session ended because the peer closed it, and that is what is reported. A
                // peer that has already gone cannot take the answer, and that is not the reason.
                *self
                    .shared
                    .failure
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = None;
            }
        }
        self.shared.close();
    }

    /// Keep the connection alive and notice a peer that is gone. Call it from the thread that
    /// writes, between frames.
    ///
    /// When nothing has been read for `interval`, this sends a ping. When a ping has gone
    /// `timeout` with nothing read since, the peer is treated as gone and
    /// [`WsError::KeepaliveTimeout`] is returned. The connection is not closed by this call: the
    /// caller reports why it ended and then calls [`WsWriter::abort`]. Any frame counts as a sign
    /// of life, not only the pong, so a peer that is busy sending audio is never pinged.
    pub fn keepalive(&self, interval: Duration, timeout: Duration) -> Result<(), WsError> {
        let heard = *self
            .shared
            .heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let outstanding = {
            let mut sent = self
                .shared
                .ping_sent
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if sent.is_some_and(|at| heard > at) {
                *sent = None;
            }
            *sent
        };
        if let Some(at) = outstanding {
            // The connection is left open: the caller reports why, then aborts it, so no other
            // thread can see the close before the reason.
            return if at.elapsed() >= timeout {
                Err(WsError::KeepaliveTimeout)
            } else {
                Ok(())
            };
        }
        if heard.elapsed() < interval {
            return Ok(());
        }
        // Recorded before the write, so an answer that arrives at once is read after it.
        *self
            .shared
            .ping_sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        self.write_frame(OP_PING, b"bravebot")
    }

    fn write_encoded_within(
        &self,
        opcode: u8,
        payload: &[u8],
        deadline: Duration,
    ) -> Result<(), WsError> {
        let mut frame = Vec::with_capacity(payload.len() + 14);
        frame.push(0x80 | (opcode & 0x0F));

        let mask_bit: u8 = if self.is_client { 0x80 } else { 0x00 };
        let len = payload.len();
        if let Ok(len7) = u8::try_from(len)
            && len7 < 126
        {
            frame.push(mask_bit | len7);
        } else if let Ok(len16) = u16::try_from(len) {
            frame.push(mask_bit | 126);
            frame.extend_from_slice(&len16.to_be_bytes());
        } else {
            frame.push(mask_bit | 127);
            frame.extend_from_slice(&(len as u64).to_be_bytes());
        }

        if self.is_client {
            let mask: [u8; 4] = random_bytes(&self.rng)?;
            frame.extend_from_slice(&mask);
            frame.extend(
                payload
                    .iter()
                    .enumerate()
                    .map(|(i, byte)| byte ^ mask[i & 3]),
            );
        } else {
            frame.extend_from_slice(payload);
        }
        self.shared.write_fully(&frame, deadline)
    }
}

/// The receiving half of a connection.
pub struct WsReader {
    shared: Arc<Shared>,
    mid_frame_deadline: Duration,
    /// Most bytes one assembled message may hold. At most [`MAX_FRAME_BYTES`].
    max_message_bytes: usize,
    /// Answers pings on the connection this reads.
    pong: WsWriter,
}

/// An active RFC 6455 WebSocket connection. [`WebSocket::split`] separates its two directions so
/// each can run on a thread of its own.
pub struct WebSocket {
    reader: WsReader,
    writer: WsWriter,
    read_timeout: Option<Duration>,
}

impl WsReader {
    /// Read the next message, returning `Ok(None)` if the read timed out (`WouldBlock`/`TimedOut`).
    ///
    /// A failure other than that timeout closes the connection: the position in the byte stream is
    /// then unknown, so it is never read or written again.
    pub fn read(&mut self) -> Result<Option<WsMessage>, WsError> {
        let result = self.read_message();
        if matches!(&result, Err(err) if !matches!(err, WsError::Closed)) {
            self.shared.close();
        }
        result
    }

    /// Close the socket so a thread blocked in [`WsReader::read`] or a write returns.
    pub fn abort(&self) {
        self.shared.close();
    }

    fn read_message(&mut self) -> Result<Option<WsMessage>, WsError> {
        let mut fragmented_op: Option<u8> = None;
        let mut assembled: Vec<u8> = Vec::new();

        loop {
            let room = Room {
                held: assembled.len(),
                most: self.max_message_bytes,
            };
            let Some((fin, opcode, payload)) = self.read_frame(fragmented_op.is_none(), room)?
            else {
                return Ok(None);
            };
            match opcode {
                OP_PING => self.pong.send_pong(&payload),
                OP_PONG => {}
                OP_CLOSE => {
                    let info = parse_close(&payload);
                    self.pong.echo_close(&info);
                    return Ok(Some(WsMessage::Close(info)));
                }
                OP_EOF => {
                    return Ok(Some(WsMessage::Close(CloseInfo {
                        code: None,
                        reason: String::new(),
                        frame_received: false,
                    })));
                }
                OP_TEXT | OP_BINARY => {
                    if fragmented_op.is_some() {
                        return Err(protocol_error(
                            "data frame began while a fragmented message was open",
                        ));
                    }
                    if fin {
                        return decode_data_message(opcode, payload);
                    }
                    fragmented_op = Some(opcode);
                    append_within(&mut assembled, &payload, self.max_message_bytes)?;
                }
                OP_CONT => {
                    if fragmented_op.is_none() {
                        return Err(protocol_error("continuation frame with no message open"));
                    }
                    append_within(&mut assembled, &payload, self.max_message_bytes)?;
                    if fin && let Some(op) = fragmented_op.take() {
                        return decode_data_message(op, assembled);
                    }
                }
                other => {
                    return Err(protocol_error(&format!("reserved opcode {other}")));
                }
            }
        }
    }

    fn read_frame(
        &mut self,
        allow_initial_timeout: bool,
        room: Room,
    ) -> Result<Option<(bool, u8, Vec<u8>)>, WsError> {
        let peer = if self.pong.is_client {
            FramePeer::Server
        } else {
            FramePeer::Client
        };
        let frame = read_frame_from(
            &mut SharedRead(&self.shared),
            peer,
            allow_initial_timeout,
            self.mid_frame_deadline,
            room,
        )?;
        if let Some((_, opcode, _)) = &frame
            && *opcode != OP_EOF
        {
            self.shared.note_heard();
        }
        Ok(frame)
    }
}

/// The read side of [`Shared`] as a [`Read`]: each call takes `io` for that call alone, and a
/// connection that is already broken reads as the end of the stream.
struct SharedRead<'a>(&'a Shared);

impl Read for SharedRead<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.0.is_broken() {
            return Ok(0);
        }
        self.0.lock_for_read().read(buf)
    }
}

/// Fill `buf` from `src`. Returns `Ok(false)` when `src` timed out before the first byte and
/// `allow_initial_timeout` is set, and an error when it times out later than `mid_frame_deadline`
/// after the call began or ends before `buf` is full.
fn read_exact_within(
    src: &mut impl Read,
    buf: &mut [u8],
    allow_initial_timeout: bool,
    mid_frame_deadline: Duration,
) -> Result<bool, WsError> {
    let mut offset = 0;
    let started = Instant::now();
    while offset < buf.len() {
        match src.read(&mut buf[offset..]) {
            Ok(0) => return Err(WsError::Closed),
            Ok(n) => offset += n,
            Err(err) if would_block(&err) => {
                if offset == 0 && allow_initial_timeout {
                    return Ok(false);
                }
                if started.elapsed() >= mid_frame_deadline {
                    return Err(WsError::Io(
                        "WebSocket timed out mid-frame waiting for peer".to_string(),
                    ));
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(WsError::Io(err.to_string())),
        }
    }
    Ok(true)
}

/// Who sent the frames being read. RFC 6455 section 5.1 has a client mask every frame it sends and a
/// server mask none, so the sender decides whether a frame is well formed.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramePeer {
    Client,
    Server,
}

/// The error for a frame or a sequence of frames that RFC 6455 does not allow. The connection is
/// closed after it, since the position in the byte stream no longer means anything.
fn protocol_error(what: &str) -> WsError {
    WsError::Protocol(what.to_string())
}

/// How much of a message is already held, and the most it may hold, as a frame is about to be
/// read. A data frame whose payload would take the message past `most` is refused before the
/// payload is read.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// Bytes of the message in the frames already read.
    pub held: usize,
    /// Most bytes the message may hold. Never taken as more than [`MAX_FRAME_BYTES`].
    pub most: usize,
}

impl Room {
    /// A message with nothing held, at the cap of one frame. Public for the fuzz targets.
    pub const EMPTY: Room = Room {
        held: 0,
        most: MAX_FRAME_BYTES,
    };
}

/// Append `payload` to `message` unless the message would hold more than `most` bytes. The sum is
/// taken by [`within`], so a length from outside cannot overflow it, and nothing is allocated
/// before the answer.
fn append_within(message: &mut Vec<u8>, payload: &[u8], most: usize) -> Result<(), WsError> {
    if within(message.len(), payload.len(), most).is_none() {
        return Err(message_cap_error());
    }
    message.extend_from_slice(payload);
    Ok(())
}

fn message_cap_error() -> WsError {
    WsError::Io("WebSocket message exceeds size cap".to_string())
}

/// Read `len` bytes of payload from `src`, in pieces of at most [`PAYLOAD_CHUNK_BYTES`]. The buffer
/// grows as bytes arrive, so a peer that states a length and sends less makes the reader allocate
/// what arrived and one piece more, not the length it stated. The deadline is for the whole payload.
fn read_payload(
    src: &mut impl Read,
    len: usize,
    mid_frame_deadline: Duration,
) -> Result<Vec<u8>, WsError> {
    let started = Instant::now();
    let mut payload: Vec<u8> = Vec::new();
    while payload.len() < len {
        let held = payload.len();
        let piece = (len - held).min(PAYLOAD_CHUNK_BYTES);
        payload.resize(held + piece, 0);
        let remaining = mid_frame_deadline.saturating_sub(started.elapsed());
        read_exact_within(src, &mut payload[held..], false, remaining)?;
    }
    Ok(payload)
}

/// Read one frame from `src`: `(fin, opcode, unmasked payload)`. `Ok(None)` is a timeout before the
/// first byte, which `allow_initial_timeout` permits. The end of `src` before the first byte is the
/// frame `(true, OP_EOF, [])`. A frame with a reserved bit set or a reserved opcode, one whose
/// masking is not what `peer` must send, and a control frame that is fragmented or longer than 125
/// bytes are refused from the two header bytes, before the length or the payload is read. A frame
/// that states more than [`MAX_FRAME_BYTES`], and a data frame that would take the message past
/// `room`, are refused
/// from the stated length, before any payload is allocated or read. The payload is then read in
/// pieces, so what is allocated follows what arrives. Public for the fuzz targets, which read
/// frames from a byte slice.
#[doc(hidden)]
pub fn read_frame_from(
    src: &mut impl Read,
    peer: FramePeer,
    allow_initial_timeout: bool,
    mid_frame_deadline: Duration,
    room: Room,
) -> Result<Option<(bool, u8, Vec<u8>)>, WsError> {
    let mut head = [0u8; 2];
    match read_exact_within(
        src,
        &mut head[..1],
        allow_initial_timeout,
        mid_frame_deadline,
    ) {
        Ok(false) => return Ok(None),
        Ok(true) => {}
        Err(WsError::Closed) => return Ok(Some((true, OP_EOF, Vec::new()))),
        Err(err) => return Err(err),
    }
    read_exact_within(src, &mut head[1..2], false, mid_frame_deadline)?;

    let fin = (head[0] & 0x80) != 0;
    let opcode = head[0] & 0x0F;
    let masked = (head[1] & 0x80) != 0;
    let len_code = head[1] & 0x7F;

    if head[0] & 0x70 != 0 {
        return Err(protocol_error(
            "reserved bits set and no extension negotiated",
        ));
    }
    match (peer, masked) {
        (FramePeer::Server, true) => {
            return Err(protocol_error("masked frame from the server"));
        }
        (FramePeer::Client, false) => {
            return Err(protocol_error("unmasked frame from the client"));
        }
        (FramePeer::Server, false) | (FramePeer::Client, true) => {}
    }
    if matches!(opcode, 0x3..=0x7 | 0xB..=0xF) {
        return Err(protocol_error(&format!("reserved opcode {opcode}")));
    }
    if opcode & 0x08 != 0 {
        if !fin {
            return Err(protocol_error("fragmented control frame"));
        }
        if len_code > 125 {
            return Err(protocol_error("control frame longer than 125 bytes"));
        }
    }

    let payload_len: usize = match len_code {
        0..=125 => usize::from(len_code),
        126 => {
            let mut ext = [0u8; 2];
            read_exact_within(src, &mut ext, false, mid_frame_deadline)?;
            usize::from(u16::from_be_bytes(ext))
        }
        127 => {
            let mut ext = [0u8; 8];
            read_exact_within(src, &mut ext, false, mid_frame_deadline)?;
            let len64 = u64::from_be_bytes(ext);
            usize::try_from(len64)
                .map_err(|_| WsError::Io("WebSocket frame too large".to_string()))?
        }
        _ => return Err(WsError::Io("invalid WebSocket length code".to_string())),
    };

    if payload_len > MAX_FRAME_BYTES {
        return Err(WsError::Io("WebSocket frame exceeds size cap".to_string()));
    }
    if opcode & 0x08 == 0
        && within(room.held, payload_len, room.most.min(MAX_FRAME_BYTES)).is_none()
    {
        return Err(message_cap_error());
    }

    let mask = if masked {
        let mut m = [0u8; 4];
        read_exact_within(src, &mut m, false, mid_frame_deadline)?;
        Some(m)
    } else {
        None
    };

    let mut payload = read_payload(src, payload_len, mid_frame_deadline)?;
    if let Some(m) = mask {
        for (i, byte) in payload.iter_mut().enumerate() {
            *byte ^= m[i & 3];
        }
    }

    Ok(Some((fin, opcode, payload)))
}

impl WebSocket {
    fn from_stream(
        stream: WsStream,
        is_client: bool,
        rng: SystemRandom,
        read_timeout: Option<Duration>,
    ) -> Result<Self, WsError> {
        // A write call returns after one slice, so a blocked write never holds the socket against
        // the reader for longer than that. The frame's own deadline is `WRITE_DEADLINE`.
        stream
            .set_write_timeout(Some(WRITE_SLICE))
            .map_err(|err| WsError::Io(err.to_string()))?;
        let shared = Shared::new(stream)?;
        let writer = WsWriter {
            shared: Arc::clone(&shared),
            is_client,
            rng,
            write_deadline: WRITE_DEADLINE,
        };
        let reader = WsReader {
            shared,
            mid_frame_deadline: MID_FRAME_DEADLINE,
            max_message_bytes: MAX_MESSAGE_BYTES,
            pong: writer.clone(),
        };
        Ok(Self {
            reader,
            writer,
            read_timeout,
        })
    }

    /// Separate the two directions. The reader and the writer may then be moved to different
    /// threads: a write blocked on a stalled peer never stops a read, and the other way round.
    /// Either half can close the connection ([`WsWriter::abort`]), which ends a call the other half
    /// is blocked in.
    pub fn split(self) -> (WsReader, WsWriter) {
        (self.reader, self.writer)
    }

    /// Open a policy-gated WebSocket connection to `url` using the shared [`Transport`]
    /// (honouring NET-1, NET-7, and NET-8).
    pub fn connect<S: Sink>(
        policy: &mut Policy<'_, S>,
        url: &str,
        headers: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<Self, WsError> {
        Self::connect_with_transport(policy, Transport::shared(), url, headers, timeout)
    }

    /// Open a policy-gated WebSocket connection to `url` against an explicit [`Transport`].
    pub fn connect_with_transport<S: Sink>(
        policy: &mut Policy<'_, S>,
        transport: &Transport,
        url: &str,
        headers: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<Self, WsError> {
        Self::connect_within(policy, transport, url, headers, timeout, HANDSHAKE_DEADLINE)
    }

    /// [`WebSocket::connect_with_transport`] with the deadline for the handshake handed in, so a
    /// test drives it without waiting.
    fn connect_within<S: Sink>(
        policy: &mut Policy<'_, S>,
        transport: &Transport,
        url: &str,
        headers: &[(&str, &str)],
        timeout: Duration,
        handshake_deadline: Duration,
    ) -> Result<Self, WsError> {
        let target = parse_target(url)?;
        policy
            .before_network(&target.policy_url)
            .map_err(WsError::Policy)?;

        let tcp = open_tcp(&target, transport, timeout, &system_resolver)?;
        let closer = tcp
            .try_clone()
            .map_err(|err| WsError::Io(err.to_string()))?;

        let mut stream = if target.tls {
            let tls_config = transport.rustls_client_config().map_err(WsError::Tls)?;
            let server_name = ServerName::try_from(target.host.clone())
                .map_err(|err| WsError::Tls(err.to_string()))?;
            let conn = rustls::ClientConnection::new(tls_config, server_name)
                .map_err(|err| WsError::Tls(err.to_string()))?;
            WsStream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp)))
        } else {
            WsStream::Plain(tcp)
        };

        let rng = SystemRandom::new();
        let nonce: [u8; 16] = random_bytes(&rng)?;
        let ws_key = BASE64.encode(nonce);
        let expected_accept = compute_accept_key(&ws_key);

        // Holds the caller's headers, which can include Authorization, so it is cleared on drop.
        let mut req = Zeroizing::new(format!(
            "GET {} HTTP/1.1\r\n\
             Host: {}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {}\r\n\
             Sec-WebSocket-Version: 13\r\n",
            target.request_target, target.host_header, ws_key
        ));
        for (name, value) in headers {
            if name.contains(['\r', '\n']) || value.contains(['\r', '\n']) {
                return Err(WsError::Handshake(
                    "CR/LF not permitted in WebSocket header".to_string(),
                ));
            }
            req.push_str(name);
            req.push_str(": ");
            req.push_str(value);
            req.push_str("\r\n");
        }
        req.push_str("\r\n");

        // The TLS handshake runs inside the first write, so the deadline starts before it.
        let head = bound_handshake(closer, handshake_deadline, || {
            stream
                .write_all(req.as_bytes())
                .map_err(|err| WsError::Handshake(err.to_string()))?;
            stream
                .flush()
                .map_err(|err| WsError::Handshake(err.to_string()))?;
            read_http_head(&mut stream)
        })?;
        check_upgrade_response(&head, &expected_accept)?;

        Self::from_stream(stream, true, rng, Some(timeout))
    }

    /// Accept a plain WebSocket server handshake on a loopback TCP stream.
    ///
    /// Used by integration tests to exercise the full RFC 6455 wire protocol against a local
    /// stand-in server. Compiled only for this crate's own tests and for a build that turns on the
    /// `test-server` feature, which only a dev-dependency may do (NET-13).
    #[cfg(any(test, feature = "test-server"))]
    pub fn accept_loopback(stream: TcpStream) -> Result<(Self, Vec<(String, String)>), WsError> {
        let peer = stream
            .peer_addr()
            .map_err(|err| WsError::Io(err.to_string()))?;
        check_loopback_peer(peer)?;
        drop(stream.set_nodelay(true));
        let mut ws_stream = WsStream::Plain(stream);
        let head = read_http_head(&mut ws_stream)?;

        let mut captured_headers = Vec::new();
        let mut ws_key = None;
        for line in head.split("\r\n").skip(1) {
            if let Some((name, value)) = line.split_once(':') {
                let lower = name.trim().to_ascii_lowercase();
                let val = value.trim().to_string();
                if lower == "sec-websocket-key" {
                    ws_key = Some(val.clone());
                }
                captured_headers.push((lower, val));
            }
        }
        let Some(key) = ws_key else {
            return Err(WsError::Handshake(
                "missing Sec-WebSocket-Key in client upgrade".to_string(),
            ));
        };
        let accept = compute_accept_key(&key);
        let response = format!(
            "HTTP/1.1 101 Switching Protocols\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        ws_stream
            .write_all(response.as_bytes())
            .map_err(|err| WsError::Handshake(err.to_string()))?;
        ws_stream
            .flush()
            .map_err(|err| WsError::Handshake(err.to_string()))?;

        Ok((
            Self::from_stream(ws_stream, false, SystemRandom::new(), None)?,
            captured_headers,
        ))
    }

    #[cfg(test)]
    fn set_mid_frame_deadline(&mut self, deadline: Duration) {
        self.reader.mid_frame_deadline = deadline;
    }

    /// Set the most bytes one assembled message may hold on this connection. A larger value is
    /// lowered to the 16 MiB hard limit of one frame, so no setting lets a peer send more than that.
    /// The default is 4 MiB. A message over the cap ends the connection with an error, and the
    /// frame that crosses it is refused before its payload is read.
    pub fn set_max_message_bytes(&mut self, most: usize) {
        self.reader.max_message_bytes = most.min(MAX_FRAME_BYTES);
    }

    /// Set how long one frame may take to leave before the connection is closed.
    pub fn set_write_deadline(&mut self, deadline: Duration) {
        self.writer.write_deadline = deadline;
    }

    /// Write raw bytes to the socket, bypassing framing, to stage a malformed or partial frame.
    #[cfg(test)]
    fn write_raw(&self, bytes: &[u8]) {
        let mut stream = self.writer.shared.lock();
        drop(stream.write_all(bytes));
        drop(stream.flush());
    }

    /// Set the read timeout on the underlying socket so polling can yield cleanly.
    pub fn set_read_timeout(&mut self, timeout: Option<Duration>) -> Result<(), WsError> {
        self.read_timeout = timeout;
        self.reader
            .shared
            .lock()
            .set_read_timeout(timeout)
            .map_err(|err| WsError::Io(err.to_string()))
    }

    /// Send a UTF-8 text frame.
    pub fn send_text(&mut self, text: &str) -> Result<(), WsError> {
        self.writer.send_text(text)
    }

    /// Send a close frame, then close the socket.
    pub fn send_close(&mut self) -> Result<(), WsError> {
        self.writer.send_close()
    }

    /// Send a close frame carrying `code` and `reason`, leaving the socket open.
    #[cfg(any(test, feature = "test-server"))]
    pub fn send_close_with(&self, code: u16, reason: &str) {
        self.writer.send_close_with(code, reason);
    }

    /// Read the next message, returning `Ok(None)` if the read timed out (`WouldBlock`/`TimedOut`).
    /// A ping that arrived is answered before this returns.
    pub fn read(&mut self) -> Result<Option<WsMessage>, WsError> {
        let result = self.reader.read();
        self.writer.flush_pong();
        result
    }
}

fn decode_data_message(opcode: u8, payload: Vec<u8>) -> Result<Option<WsMessage>, WsError> {
    if opcode == OP_TEXT {
        let text = String::from_utf8(payload)
            .map_err(|err| WsError::Io(format!("invalid UTF-8 in WebSocket text frame: {err}")))?;
        Ok(Some(WsMessage::Text(text)))
    } else {
        Ok(Some(WsMessage::Binary(payload)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::TrustRoots;
    use bravebot_core::capability::CapabilitySet;
    use std::net::{IpAddr, Ipv4Addr};
    use std::path::PathBuf;

    #[test]
    fn parses_wss_default_and_explicit_ports() {
        let target = parse_target("wss://api.openai.com/v1/realtime?model=gpt-realtime").unwrap();
        assert_eq!(
            target,
            ParsedTarget {
                tls: true,
                policy_url: "https://api.openai.com/v1/realtime?model=gpt-realtime".to_string(),
                host: "api.openai.com".to_string(),
                port: 443,
                host_header: "api.openai.com".to_string(),
                request_target: "/v1/realtime?model=gpt-realtime".to_string(),
            }
        );

        let custom = parse_target("wss://example.com:8443/ws").unwrap();
        assert_eq!(custom.port, 8443);
        assert_eq!(custom.host_header, "example.com:8443");
        assert!(custom.tls);
    }

    #[test]
    fn permits_ws_only_on_loopback() {
        let local = parse_target("ws://127.0.0.1:9001/realtime").unwrap();
        assert!(!local.tls);
        assert_eq!(local.host, "127.0.0.1");
        assert_eq!(local.port, 9001);

        let ipv6 = parse_target("ws://[::1]:9002/realtime").unwrap();
        assert!(!ipv6.tls);
        assert_eq!(ipv6.host, "::1");
        assert_eq!(ipv6.port, 9002);

        let remote = parse_target("ws://api.openai.com/v1/realtime");
        assert!(matches!(remote, Err(WsError::SchemeRefused(_))));

        let http = parse_target("https://api.openai.com/v1/realtime");
        assert!(matches!(http, Err(WsError::SchemeRefused(_))));
    }

    #[test]
    fn rejects_userinfo_in_websocket_url() {
        let err = parse_target("wss://user:secret@api.openai.com/v1/realtime");
        assert!(matches!(err, Err(WsError::InvalidUrl(_))));
    }

    #[test]
    fn rfc6455_accept_key_matches_spec_vector() {
        assert_eq!(
            compute_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn accept_loopback_refuses_non_loopback_peer() {
        let remote = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10)), 12345);
        assert!(matches!(
            check_loopback_peer(remote),
            Err(WsError::SchemeRefused(_))
        ));
        let local = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 12345);
        assert!(check_loopback_peer(local).is_ok());
    }

    #[test]
    fn connect_without_fetch_capability_is_refused() {
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "voice connect");
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            CapabilitySet::none(),
            &mut sink,
        )
        .unwrap();
        let transport = Transport::stated(TrustRoots::Bundled, None, None);
        let err = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            "wss://api.openai.com/v1/realtime",
            &[],
            Duration::from_secs(1),
        );
        assert!(matches!(err, Err(WsError::Policy(_))));
    }

    #[test]
    fn transport_roots_refuse_when_named_roots_trust_nothing() {
        let empty_named = Transport::stated(
            TrustRoots::Named {
                file: Some(PathBuf::from("/nonexistent/ca-bundle.pem")),
                directory: None,
            },
            None,
            None,
        );
        assert!(empty_named.trusts_nothing());
        assert!(empty_named.rustls_client_config().is_err());

        let bundled = Transport::stated(TrustRoots::Bundled, None, None);
        assert!(bundled.rustls_client_config().is_ok());
    }

    #[test]
    fn transport_proxy_selection_honours_no_proxy() {
        let transport = Transport::stated(
            TrustRoots::Bundled,
            Some("http://proxy.internal:8080"),
            Some("127.0.0.1,.corp.local,::1,[::1]:9,[fe80::1]:8080"),
        );
        let external = transport.proxy_for("api.openai.com").unwrap();
        assert_eq!(external.host, "proxy.internal");
        assert_eq!(external.port, 8080);

        assert!(transport.proxy_for("127.0.0.1").is_none());
        assert!(transport.proxy_for("voice.corp.local").is_none());
        assert!(transport.proxy_for("::1").is_none());
        assert!(transport.proxy_for("[::1]").is_none());
        assert!(transport.proxy_for("fe80::1").is_none());

        // Bracketed IPv6 with port alone also matches bare IPv6 host.
        let bracketed_only = Transport::stated(
            TrustRoots::Bundled,
            Some("http://proxy.internal:8080"),
            Some("[::1]:9"),
        );
        assert!(bracketed_only.proxy_for("::1").is_none());
        assert!(bracketed_only.proxy_for("api.openai.com").is_some());

        // Bare IPv6 literal alone (without bracketed form) matches both bare and bracketed hosts.
        let bare_ipv6_only = Transport::stated(
            TrustRoots::Bundled,
            Some("http://proxy.internal:8080"),
            Some("::1"),
        );
        assert!(bare_ipv6_only.proxy_for("::1").is_none());
        assert!(bare_ipv6_only.proxy_for("[::1]").is_none());
        assert!(bare_ipv6_only.proxy_for("api.openai.com").is_some());
    }

    /// The stand-in server is compiled only for this crate's tests and for a build that turns on
    /// `test-server`, so a build that ships has no way to accept a WebSocket connection (NET-13).
    /// An implementation that leaves `accept_loopback` or its peer check ungated fails here.
    #[test]
    fn the_stand_in_server_is_compiled_only_for_tests_and_the_test_server_feature() {
        let source = include_str!("websocket.rs");
        let gate = "#[cfg(any(test, feature = \"test-server\"))]";
        for item in ["\n    pub fn accept_loopback(", "\nfn check_loopback_peer("] {
            let at = source.find(item).unwrap();
            let before = source
                .get(..at)
                .unwrap()
                .trim_end()
                .lines()
                .last()
                .unwrap()
                .trim();
            assert_eq!(before, gate, "{item:?} must follow the gate directly");
            assert_eq!(source.matches(item).count(), 1, "{item:?}");
        }
    }

    fn v4(a: u8, b: u8, c: u8, d: u8, port: u16) -> SocketAddr {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(a, b, c, d)), port)
    }

    /// A name that passes the literal check (`localhost`) but resolves to a routable address is
    /// refused before any connection is attempted. An implementation that checks only the spelling
    /// of the host in the URL connects, and reports `Connect` rather than `SchemeRefused`.
    #[test]
    fn a_ws_host_that_resolves_off_loopback_is_refused_without_connecting() {
        let resolver = |_: &str, port: u16| Ok(vec![v4(198, 51, 100, 10, port)]);
        let err = dial_tcp("localhost", 9, Duration::from_millis(200), true, &resolver);
        assert!(matches!(err, Err(WsError::SchemeRefused(_))), "{err:?}");
    }

    /// One routable address among loopback ones refuses the lot, wherever it sits in the list and
    /// however the address is spelled. A live loopback listener first in the list stays unaccepted,
    /// so the check runs before any connect. An implementation that filters the list down to its
    /// loopback members, or checks only the first address, connects to it.
    #[test]
    fn a_ws_host_that_resolves_partly_off_loopback_is_refused_whole() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let mapped: SocketAddr = format!("[::ffff:198.51.100.10]:{port}").parse().unwrap();
        for list in [
            vec![v4(127, 0, 0, 1, port), v4(198, 51, 100, 10, port)],
            vec![v4(198, 51, 100, 10, port), v4(127, 0, 0, 1, port)],
            vec![v4(127, 0, 0, 1, port), mapped],
        ] {
            let resolver = |_: &str, _: u16| Ok(list.clone());
            let err = dial_tcp(
                "localhost",
                port,
                Duration::from_millis(200),
                true,
                &resolver,
            );
            assert!(
                matches!(err, Err(WsError::SchemeRefused(_))),
                "{list:?}: {err:?}"
            );
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                io::ErrorKind::WouldBlock,
                "{list:?}: the loopback listener was dialed"
            );
        }
    }

    /// Every spelling of loopback is accepted, an IPv4 address carried in an IPv6 one included, so
    /// the check does not refuse what the host rule permits. An implementation that tests only
    /// `is_loopback` on the raw address refuses `::ffff:127.0.0.1`.
    #[test]
    fn resolved_loopback_addresses_are_accepted_in_every_spelling() {
        let accepted = [
            "127.0.0.1:9",
            "127.1.2.3:9",
            "[::1]:9",
            "[::ffff:127.0.0.1]:9",
        ];
        for text in accepted {
            let addr: SocketAddr = text.parse().unwrap();
            assert!(check_resolved_loopback(&[addr]).is_ok(), "{text}");
        }
        for text in ["198.51.100.10:9", "[2001:db8::1]:9", "[::]:9", "0.0.0.0:9"] {
            let addr: SocketAddr = text.parse().unwrap();
            assert!(
                matches!(
                    check_resolved_loopback(&[addr]),
                    Err(WsError::SchemeRefused(_))
                ),
                "{text}"
            );
        }
    }

    /// The resolved-address rule belongs to plain `ws` alone: a `wss://` host that resolves to a
    /// routable address is dialed (the connection to the documentation-range address fails or times
    /// out, which is a `Connect` error). An implementation that applies the rule to every target
    /// refuses it with `SchemeRefused`.
    #[test]
    fn a_wss_host_may_resolve_off_loopback() {
        let target = parse_target("wss://voice.example.test/rt").unwrap();
        let transport = Transport::stated(TrustRoots::Bundled, None, None);
        let resolver = |_: &str, port: u16| Ok(vec![v4(198, 51, 100, 10, port)]);
        let err = open_tcp(&target, &transport, Duration::from_millis(200), &resolver);
        assert!(matches!(err, Err(WsError::Connect(_))), "{err:?}");
    }

    /// A plain `ws` connection goes straight to its loopback server whatever proxy is configured and
    /// whatever `NO_PROXY` holds, empty included. The proxy is a live listener that must stay
    /// unaccepted. An implementation that asks `proxy_for` (today's behaviour, which sends the
    /// connection through the proxy unless `NO_PROXY` happens to name the host) dials it.
    #[test]
    fn a_ws_connection_never_uses_a_proxy() {
        use std::net::TcpListener;

        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let proxy_uri = format!("http://127.0.0.1:{}", proxy.local_addr().unwrap().port());
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = fetch_policy(&mut sink);
        for no_proxy in [None, Some(""), Some("unrelated.example.test")] {
            let transport = Transport::stated(TrustRoots::Bundled, Some(&proxy_uri), no_proxy);
            assert!(
                transport.proxy_for("127.0.0.1").is_some(),
                "{no_proxy:?}: the fixture must configure a proxy for the host"
            );
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = server.local_addr().unwrap().port();
            let thread = std::thread::spawn(move || {
                let (tcp, _) = server.accept().unwrap();
                WebSocket::accept_loopback(tcp).map(|_| ())
            });
            let client = WebSocket::connect_with_transport(
                &mut policy,
                &transport,
                &format!("ws://127.0.0.1:{port}/rt"),
                &[],
                Duration::from_secs(2),
            );
            assert!(client.is_ok(), "{no_proxy:?}: {:?}", client.err());
            thread.join().unwrap().unwrap();
            assert_eq!(
                proxy.accept().unwrap_err().kind(),
                io::ErrorKind::WouldBlock,
                // nosemgrep: javascript.lang.security.detect-insecure-websocket.detect-insecure-websocket
                "{no_proxy:?}: the proxy was dialed for a ws:// connection"
            );
        }
    }

    /// The plain `ws` rule applies on the path a connection takes, not only inside `dial_tcp`: a
    /// `ws` target on `localhost` whose name resolves off loopback is refused by `open_tcp`. An
    /// implementation whose `open_tcp` dials a plain `ws` target without asking for the check connects.
    #[test]
    fn a_ws_target_that_resolves_off_loopback_is_refused_on_the_connection_path() {
        let target = parse_target("ws://localhost:9/rt").unwrap();
        let transport = Transport::stated(TrustRoots::Bundled, None, None);
        let resolver = |_: &str, port: u16| Ok(vec![v4(198, 51, 100, 10, port)]);
        let err = open_tcp(&target, &transport, Duration::from_millis(200), &resolver);
        assert!(matches!(err, Err(WsError::SchemeRefused(_))), "{err:?}");
    }

    /// A `wss://` connection keeps the proxy of NET-8: the tunnel goes to the proxy, and the
    /// proxy's refusal is what comes back. An implementation that drops the proxy for every scheme
    /// to satisfy the plain `ws` rule never dials it, so the proxy's wait for a connection times out.
    #[test]
    fn a_wss_connection_still_uses_the_configured_proxy() {
        use std::net::TcpListener;

        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let proxy_uri = format!("http://127.0.0.1:{}", proxy.local_addr().unwrap().port());
        let thread = std::thread::spawn(move || {
            let give_up = Instant::now() + Duration::from_secs(5);
            loop {
                match proxy.accept() {
                    Ok((mut tcp, _)) => {
                        tcp.set_nonblocking(false).unwrap();
                        let head = read_http_head(&mut tcp).unwrap();
                        drop(tcp.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n"));
                        return Some(head);
                    }
                    Err(_) if Instant::now() < give_up => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => return None,
                }
            }
        });
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = fetch_policy(&mut sink);
        let transport = Transport::stated(TrustRoots::Bundled, Some(&proxy_uri), None);
        let err = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            "wss://voice.example.test/rt",
            &[],
            Duration::from_secs(2),
        );
        assert!(matches!(err, Err(WsError::Connect(_))), "{:?}", err.err());
        let head = thread.join().unwrap();
        assert!(
            head.as_deref()
                .is_some_and(|h| h.starts_with("CONNECT voice.example.test:443 ")),
            "{head:?}"
        );
    }

    fn fetch_policy(
        sink: &mut bravebot_core::event::NullSink,
    ) -> Policy<'_, bravebot_core::event::NullSink> {
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "websocket test");
        Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            CapabilitySet::from_iter([bravebot_core::capability::Capability::WebFetch]),
            sink,
        )
        .unwrap()
    }

    #[test]
    fn refuses_crlf_headers_non_101_bad_accept_and_oversized_frame() {
        use std::net::TcpListener;

        // 1. CR/LF in header value is refused before any bytes are sent.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        let accept_once = std::thread::spawn(move || {
            if let Ok((mut tcp, _)) = listener.accept() {
                drop(tcp.set_read_timeout(Some(Duration::from_millis(200))));
                let mut buf = Vec::new();
                drop(tcp.read_to_end(&mut buf));
                drop(tx.send(buf));
            }
        });
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = fetch_policy(&mut sink);
        let transport = Transport::stated(TrustRoots::Bundled, None, None);
        let crlf_err = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            &format!("ws://127.0.0.1:{port}/rt"),
            &[("X-Test", "bad\r\nInjected: 1")],
            Duration::from_secs(2),
        );
        assert!(
            matches!(&crlf_err, Err(WsError::Handshake(msg)) if msg.contains("CR/LF")),
            "expected CR/LF handshake refusal, got {:?}",
            crlf_err.err()
        );
        drop(accept_once.join());
        if let Ok(received) = rx.try_recv() {
            assert!(
                !String::from_utf8_lossy(&received).contains("Injected:"),
                "injected header must never reach the wire"
            );
        }

        // 2. Non-101 HTTP response is refused.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut tcp, _) = listener.accept().unwrap();
            drop(read_http_head(&mut tcp));
            drop(tcp.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n"));
        });
        let err = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            &format!("ws://127.0.0.1:{port}/rt"),
            &[],
            Duration::from_secs(2),
        );
        assert!(matches!(err, Err(WsError::Handshake(_))));
        server.join().unwrap();

        // 3. Wrong Sec-WebSocket-Accept is refused.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut tcp, _) = listener.accept().unwrap();
            drop(read_http_head(&mut tcp));
            drop(tcp.write_all(
                b"HTTP/1.1 101 Switching Protocols\r\n\
                  Upgrade: websocket\r\n\
                  Connection: Upgrade\r\n\
                  Sec-WebSocket-Accept: wrong-accept-value\r\n\r\n",
            ));
        });
        let err = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            &format!("ws://127.0.0.1:{port}/rt"),
            &[],
            Duration::from_secs(2),
        );
        assert!(matches!(err, Err(WsError::Handshake(_))));
        server.join().unwrap();

        // 4. Frame declaring payload > MAX_FRAME_BYTES is refused on read.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let (ws, _) = WebSocket::accept_loopback(tcp).unwrap();
            // Write a raw frame header claiming 32 MiB payload (> 16 MiB cap).
            let mut bad_header = [0u8; 10];
            bad_header[0] = 0x81; // FIN | TEXT
            bad_header[1] = 127; // 64-bit length
            bad_header[2..10].copy_from_slice(&(32_u64 * 1024 * 1024).to_be_bytes());
            ws.write_raw(&bad_header);
        });
        let mut client = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            &format!("ws://127.0.0.1:{port}/rt"),
            &[],
            Duration::from_secs(2),
        )
        .unwrap();
        let read_err = client.read();
        assert!(matches!(read_err, Err(WsError::Io(_))));
        server.join().unwrap();
    }

    #[test]
    fn refuses_proxy_connect_non_200_https_proxy_and_broken_client_cert() {
        use std::net::TcpListener;

        // 1. HTTPS proxy tunneling is refused before dialing the live proxy listener.
        let live_https_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let live_port = live_https_listener.local_addr().unwrap().port();
        live_https_listener.set_nonblocking(true).unwrap();
        let https_proxy = ProxyHop {
            host: "127.0.0.1".to_string(),
            port: live_port,
            tls: true,
            auth_header: None,
        };
        let tls_err =
            open_proxy_tunnel(&https_proxy, "api.openai.com", 443, Duration::from_secs(1));
        assert!(
            matches!(&tls_err, Err(WsError::Connect(msg)) if msg.contains("HTTPS proxy tunneling")),
            "expected HTTPS proxy refusal, got {:?}",
            tls_err.err()
        );
        assert_eq!(
            live_https_listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock,
            "HTTPS proxy hop must not be dialed"
        );

        // 2. HTTP proxy replying non-200 to CONNECT is refused.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut tcp, _) = listener.accept().unwrap();
            drop(read_http_head(&mut tcp));
            drop(tcp.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n"));
        });
        let http_proxy = ProxyHop {
            host: "127.0.0.1".to_string(),
            port,
            tls: false,
            auth_header: None,
        };
        let connect_err =
            open_proxy_tunnel(&http_proxy, "api.openai.com", 443, Duration::from_secs(2));
        assert!(matches!(connect_err, Err(WsError::Connect(_))));
        server.join().unwrap();

        // 3. Transport whose client certificate pair failed to load refuses TLS config.
        let broken_client = Transport::stated_with_client_pair(
            Some(std::path::Path::new("/nonexistent/client.crt")),
            Some(std::path::Path::new("/nonexistent/client.key")),
        );
        assert!(!broken_client.client_problems().is_empty());
        assert!(broken_client.rustls_client_config().is_err());
    }

    /// A peer that accepts the connection and never reads it, so the socket buffers fill once
    /// enough is written. The server thread sends whatever text it is handed until the channel
    /// closes.
    fn connect_to_a_peer_that_never_reads(
        write_deadline: Duration,
    ) -> (
        WebSocket,
        std::sync::mpsc::Sender<String>,
        std::thread::JoinHandle<()>,
    ) {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (to_server, from_client) = std::sync::mpsc::channel::<String>();
        let server = std::thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let (ws, _) = WebSocket::accept_loopback(tcp).unwrap();
            while let Ok(text) = from_client.recv_timeout(Duration::from_secs(10)) {
                ws.writer.send_text(&text).unwrap();
            }
        });
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = fetch_policy(&mut sink);
        let transport = Transport::stated(TrustRoots::Bundled, None, None);
        let mut client = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            &format!("ws://127.0.0.1:{port}/rt"),
            &[],
            Duration::from_secs(2),
        )
        .unwrap();
        client.set_write_deadline(write_deadline);
        (client, to_server, server)
    }

    /// Frames of this size fill the loopback socket buffers within a few sends.
    const BIG_FRAME: usize = 8 * 1024 * 1024;

    /// A write that stops making progress after part of a frame is out closes the connection and
    /// reports an error, and a later frame is refused instead of being written after the partial
    /// one, so the peer never parses a second frame out of the middle of the first.
    #[test]
    fn write_timeout_mid_frame_closes_the_connection_and_refuses_later_frames() {
        let (client, to_server, server) =
            connect_to_a_peer_that_never_reads(Duration::from_millis(300));
        let big = "a".repeat(BIG_FRAME);
        let mut failure = None;
        for _ in 0..16 {
            if let Err(err) = client.writer.send_text(&big) {
                failure = Some(err);
                break;
            }
        }
        assert!(
            failure.is_some(),
            "a peer that reads nothing stalls a write"
        );
        let failure = failure.unwrap();
        assert!(
            matches!(&failure, WsError::Io(msg) if msg.contains("timed out")),
            "expected a write timeout, got {failure:?}"
        );
        assert!(client.writer.is_closed(), "the connection is closed");

        let later = client.writer.send_text("later");
        assert!(matches!(later, Err(WsError::Closed)), "got {later:?}");
        drop(to_server);
        server.join().unwrap();
    }

    /// A write blocked on a peer that reads nothing does not stop the same connection from
    /// delivering a message the peer sent, so microphone audio waiting on the network cannot hold
    /// back playback or barge-in events. Aborting then frees the blocked writer at once.
    #[test]
    fn stalled_write_does_not_delay_a_read_of_what_the_peer_sent() {
        let (mut client, to_server, server) =
            connect_to_a_peer_that_never_reads(Duration::from_secs(60));
        client
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let (mut reader, writer) = client.split();
        let (progress_tx, progress_rx) = std::sync::mpsc::channel();
        let sender = {
            let writer = writer.clone();
            std::thread::spawn(move || {
                let big = "b".repeat(BIG_FRAME);
                loop {
                    progress_tx.send(()).ok();
                    if let Err(err) = writer.send_text(&big) {
                        return err;
                    }
                }
            })
        };
        // The writer reports before each send. No signal says that a send is blocked inside the
        // socket write, so the test takes one second without a report as the stall (TS-005) and then
        // checks after the read that no later report arrived and the sender is still running: the
        // same send was blocked while the read completed.
        let mut started = 0;
        while progress_rx.recv_timeout(Duration::from_secs(1)).is_ok() {
            started += 1;
        }
        assert!(started >= 1, "the writer started sending");

        to_server.send("barge-in".to_string()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut received = None;
        while Instant::now() < deadline && received.is_none() {
            received = reader.read().unwrap();
        }
        assert_eq!(
            received,
            Some(WsMessage::Text("barge-in".to_string())),
            "the read completes while the write is blocked"
        );
        assert!(
            matches!(
                progress_rx.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Empty)
            ),
            "the writer started another send, so it was not blocked when the read returned"
        );
        assert!(
            !sender.is_finished(),
            "the blocked send ended before the read returned"
        );
        assert!(
            !writer.is_closed(),
            "the write is still waiting, not failed"
        );

        let aborted_at = Instant::now();
        writer.abort();
        let outcome = sender.join().unwrap();
        assert!(
            aborted_at.elapsed() < Duration::from_secs(5),
            "abort ends the blocked write promptly"
        );
        assert!(matches!(outcome, WsError::Closed | WsError::Io(_)));
        drop(to_server);
        server.join().unwrap();
    }

    /// After a write failure closes the connection, the reader reports the connection closed too.
    #[test]
    fn read_after_a_failed_write_reports_the_connection_closed() {
        let (mut client, to_server, server) =
            connect_to_a_peer_that_never_reads(Duration::from_millis(200));
        client
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let (mut reader, writer) = client.split();
        let big = "c".repeat(BIG_FRAME);
        while writer.send_text(&big).is_ok() {}
        let after = reader.read();
        assert!(
            matches!(after, Ok(Some(WsMessage::Close(_))) | Err(WsError::Closed)),
            "got {after:?}"
        );
        drop(to_server);
        server.join().unwrap();
    }

    /// A writer that sends small frames while the reader polls a peer that sends nothing is not
    /// kept waiting by the reader re-taking the socket after each poll timeout. Each send takes a
    /// few poll intervals at most.
    #[test]
    fn a_polling_reader_does_not_hold_back_a_writer() {
        let (mut client, to_server, server) =
            connect_to_a_peer_that_never_reads(Duration::from_secs(60));
        client
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let (mut reader, writer) = client.split();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let polling = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::Acquire) {
                    assert_eq!(reader.read().unwrap(), None);
                }
            })
        };
        let mut slowest = Duration::ZERO;
        for _ in 0..50 {
            let started = Instant::now();
            writer.send_text("x").unwrap();
            slowest = slowest.max(started.elapsed());
            std::thread::sleep(Duration::from_millis(7));
        }
        stop.store(true, std::sync::atomic::Ordering::Release);
        polling.join().unwrap();
        drop(to_server);
        server.join().unwrap();
        assert!(
            slowest < Duration::from_millis(200),
            "a send waited {slowest:?} behind the polling reader"
        );
    }

    /// A reader waiting for a message the peer sent is not kept off the socket by a writer that is
    /// blocked on a peer that reads nothing and retakes `io` after each write slice.
    #[test]
    fn a_blocked_writer_does_not_hold_back_a_reader() {
        let (mut client, to_server, server) =
            connect_to_a_peer_that_never_reads(Duration::from_secs(60));
        client
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let (mut reader, writer) = client.split();
        let sender = {
            let writer = writer.clone();
            std::thread::spawn(move || {
                let big = "d".repeat(BIG_FRAME);
                while writer.send_text(&big).is_ok() {}
            })
        };
        // Let the writer fill the socket buffers and block.
        std::thread::sleep(Duration::from_secs(1));
        to_server.send("first".to_string()).unwrap();
        let started = Instant::now();
        let mut received = None;
        while started.elapsed() < Duration::from_secs(8) && received.is_none() {
            received = reader.read().unwrap();
        }
        let waited = started.elapsed();
        writer.abort();
        sender.join().unwrap();
        drop(to_server);
        server.join().unwrap();
        assert_eq!(received, Some(WsMessage::Text("first".to_string())));
        assert!(
            waited < Duration::from_secs(3),
            "the reader waited {waited:?} behind the blocked writer"
        );
    }

    /// A ping read while the socket cannot take a write is answered by the writer, never by the
    /// reader, so the reader never waits on a peer that is not reading. The peer receives the pong
    /// after the writer flushes it.
    #[test]
    fn reader_queues_the_pong_and_the_writer_sends_it() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let (mut ws, _) = WebSocket::accept_loopback(tcp).unwrap();
            // An unmasked ping with a one byte payload.
            ws.write_raw(&[0x89, 0x01, b'p']);
            // `read` drops pongs, so the frame is read directly. It arrives only if the client wrote
            // it, and the read fails at the 5 s deadline otherwise.
            ws.set_read_timeout(Some(Duration::from_millis(20)))
                .unwrap();
            ws.set_mid_frame_deadline(Duration::from_secs(5));
            ws.reader.read_frame(false, Room::EMPTY).unwrap()
        });
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = fetch_policy(&mut sink);
        let transport = Transport::stated(TrustRoots::Bundled, None, None);
        let client = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            &format!("ws://127.0.0.1:{port}/rt"),
            &[],
            Duration::from_secs(2),
        )
        .unwrap();
        let (mut reader, writer) = client.split();
        reader
            .shared
            .lock()
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let pending = |reader: &WsReader| {
            reader
                .shared
                .pending_pong
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        };
        while Instant::now() < deadline && pending(&reader).is_none() {
            assert_eq!(reader.read().unwrap(), None);
        }
        assert_eq!(
            pending(&reader),
            Some(b"p".to_vec()),
            "the reader queued the pong for the writer"
        );
        writer.flush_pong();
        assert_eq!(pending(&reader), None, "the writer took the pong");
        assert_eq!(
            server.join().unwrap(),
            Some((true, OP_PONG, b"p".to_vec())),
            "the peer received the pong frame"
        );
    }

    #[test]
    fn refuses_stalled_mid_frame_peer_after_deadline() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let (ws, _) = WebSocket::accept_loopback(tcp).unwrap();
            // Send only the first byte of a text frame header and then stall without closing.
            ws.write_raw(&[0x81]);
            done_rx.recv_timeout(Duration::from_secs(5)).ok();
        });

        let mut sink = bravebot_core::event::NullSink;
        let mut policy = fetch_policy(&mut sink);
        let transport = Transport::stated(TrustRoots::Bundled, None, None);
        let mut client = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            &format!("ws://127.0.0.1:{port}/rt"),
            &[],
            Duration::from_secs(2),
        )
        .unwrap();
        client
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        client.set_mid_frame_deadline(Duration::from_millis(100));

        let started = Instant::now();
        let err = client.read();
        let elapsed = started.elapsed();
        done_tx.send(()).ok();
        server.join().unwrap();

        assert!(
            matches!(&err, Err(WsError::Io(msg)) if msg.contains("mid-frame")),
            "expected mid-frame timeout error, got {err:?}"
        );
        assert!(
            elapsed < Duration::from_secs(2),
            "mid-frame timeout took too long: {elapsed:?}"
        );
    }

    /// A client connected to a stand-in server that runs `serve` on its own thread. The client's
    /// read timeout is short so a poll returns.
    fn connect_to<T: Send + 'static>(
        serve: impl FnOnce(WebSocket) -> T + Send + 'static,
    ) -> (WebSocket, std::thread::JoinHandle<T>) {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let (ws, _) = WebSocket::accept_loopback(tcp).unwrap();
            serve(ws)
        });
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = fetch_policy(&mut sink);
        let transport = Transport::stated(TrustRoots::Bundled, None, None);
        let mut client = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            &format!("ws://127.0.0.1:{port}/rt"),
            &[],
            Duration::from_secs(2),
        )
        .unwrap();
        client
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        (client, server)
    }

    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn read_until_message(client: &mut WebSocket) -> WsMessage {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(message) = client.read().unwrap() {
                return message;
            }
        }
        panic!("no message arrived within five seconds");
    }

    /// The status code and reason of a close frame reach the caller, and the frame is marked as
    /// received. An implementation that reports a close as a bare close, as the reader did, gives
    /// the person nothing to say about why the server ended the session.
    #[test]
    fn a_close_frame_reaches_the_caller_with_its_code_and_reason() {
        let (mut client, server) = connect_to(|ws| ws.send_close_with(1011, "server restarting"));
        let message = read_until_message(&mut client);
        server.join().unwrap();
        assert_eq!(
            message,
            WsMessage::Close(CloseInfo {
                code: Some(1011),
                reason: "server restarting".to_string(),
                frame_received: true,
            })
        );
    }

    /// A connection that ends with no close frame is reported as one that sent none, so a dropped
    /// connection is not shown as a server's decision. An implementation that turns the end of the
    /// stream into a close frame with an empty payload reports `frame_received` as true.
    #[test]
    fn the_end_of_the_connection_with_no_close_frame_is_not_a_close_frame() {
        let (mut client, server) = connect_to(drop);
        let message = read_until_message(&mut client);
        server.join().unwrap();
        assert_eq!(
            message,
            WsMessage::Close(CloseInfo {
                code: None,
                reason: String::new(),
                frame_received: false,
            })
        );
    }

    /// A close frame is answered with the status code it carried before the socket is closed
    /// (RFC 6455 section 5.5.1). An implementation that closes the socket without answering leaves
    /// the peer to see a reset, and one that answers with no code reports a normal end for an
    /// abnormal one.
    #[test]
    fn a_close_frame_is_echoed_with_its_status_code() {
        let (mut client, server) = connect_to(|mut ws| {
            // An unmasked close frame with code 1001 and no reason.
            ws.write_raw(&[0x88, 0x02, 0x03, 0xE9]);
            ws.set_read_timeout(Some(Duration::from_millis(20)))
                .unwrap();
            ws.set_mid_frame_deadline(Duration::from_secs(5));
            ws.reader.read_frame(false, Room::EMPTY).unwrap()
        });
        assert!(matches!(
            read_until_message(&mut client),
            WsMessage::Close(CloseInfo {
                code: Some(1001),
                ..
            })
        ));
        assert_eq!(
            server.join().unwrap(),
            Some((true, OP_CLOSE, vec![0x03, 0xE9]))
        );
    }

    /// What a close frame holds is read defensively: a payload too short for a code has none, the
    /// reason is cut at the limit for a control frame, and control characters are removed so a
    /// server cannot move the cursor or recolour the terminal that shows it.
    #[test]
    fn a_close_payload_is_read_without_trusting_its_length_or_characters() {
        assert_eq!(parse_close(&[]).code, None);
        assert_eq!(parse_close(&[0x03]).code, None);
        assert_eq!(parse_close(&[0x03, 0xE8]).code, Some(1000));

        let mut payload = vec![0x03, 0xE8];
        payload.extend_from_slice(b"ok\n\x1b[31mred\x07");
        assert_eq!(parse_close(&payload).reason, "ok[31mred");

        let mut long = vec![0x03, 0xE8];
        long.extend(std::iter::repeat_n(b'a', 4000));
        assert_eq!(parse_close(&long).reason.len(), MOST_CLOSE_REASON_BYTES);
    }

    /// A connection that has been silent for the interval is pinged, and one that was heard from
    /// recently is not. An implementation that never pings leaves a dead peer to the mid-frame
    /// deadline, and one that pings on every call sends a ping for each frame of audio.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_silent_connection_is_pinged_and_a_recently_heard_one_is_not() {
        let (client, server) = connect_to(|mut ws| {
            ws.set_read_timeout(Some(Duration::from_millis(20)))
                .unwrap();
            ws.set_mid_frame_deadline(Duration::from_secs(5));
            ws.reader.read_frame(false, Room::EMPTY).unwrap()
        });
        let (_reader, writer) = client.split();
        writer
            .keepalive(Duration::from_secs(60), Duration::from_secs(60))
            .unwrap();
        assert!(
            writer.shared.ping_sent.lock().unwrap().is_none(),
            "a connection heard from just now was pinged"
        );

        let deadline = Instant::now() + Duration::from_secs(5);
        while !server.is_finished() && Instant::now() < deadline {
            writer
                .keepalive(Duration::from_millis(30), Duration::from_secs(60))
                .unwrap();
            std::thread::sleep(Duration::from_millis(10));
        }
        let frame = server.join().unwrap().expect("the peer was sent a ping");
        assert_eq!(frame.1, OP_PING);
    }

    /// A ping nothing answers ends the connection with its own error, after the timeout and not
    /// before it. An implementation that never gives up, or gives up when the ping is sent, fails.
    #[test]
    fn an_unanswered_ping_is_a_keepalive_timeout_once_the_timeout_has_passed() {
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let (client, server) = connect_to(move |ws| {
            // Reads nothing, so no pong is ever sent.
            release_rx.recv_timeout(Duration::from_secs(30)).ok();
            drop(ws);
        });
        let (_reader, writer) = client.split();
        let timeout = Duration::from_millis(300);
        let started = Instant::now();
        let deadline = started + Duration::from_secs(10);
        let outcome = loop {
            match writer.keepalive(Duration::from_millis(10), timeout) {
                Ok(()) => assert!(Instant::now() < deadline, "no timeout within ten seconds"),
                Err(err) => break err,
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let elapsed = started.elapsed();
        drop(release_tx);
        server.join().unwrap();
        assert!(matches!(outcome, WsError::KeepaliveTimeout), "{outcome:?}");
        assert!(
            elapsed >= timeout,
            "the peer was given up on after {elapsed:?}, before the timeout"
        );
    }

    /// A peer that answers each ping is never timed out, so a healthy idle session is not ended.
    /// An implementation that does not count the pong, or any frame, as a sign of life fails.
    #[test]
    fn a_peer_that_answers_pings_is_never_timed_out() {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let server_stop = Arc::clone(&stop);
        let (mut client, server) = connect_to(move |mut ws| {
            ws.set_read_timeout(Some(Duration::from_millis(20)))
                .unwrap();
            ws.set_mid_frame_deadline(Duration::from_secs(5));
            let mut pings = 0;
            while !server_stop.load(std::sync::atomic::Ordering::Acquire) {
                if let Ok(Some((_, OP_PING, payload))) = ws.reader.read_frame(true, Room::EMPTY) {
                    pings += 1;
                    drop(ws.writer.write_frame(OP_PONG, &payload));
                }
            }
            pings
        });
        client
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let (mut reader, writer) = client.split();
        let polling_stop = Arc::clone(&stop);
        let polling = std::thread::spawn(move || {
            while !polling_stop.load(std::sync::atomic::Ordering::Acquire) {
                drop(reader.read());
            }
        });
        let until = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < until {
            writer
                .keepalive(Duration::from_millis(50), Duration::from_millis(400))
                .unwrap();
            std::thread::sleep(Duration::from_millis(10));
        }
        stop.store(true, std::sync::atomic::Ordering::Release);
        polling.join().unwrap();
        let pings = server.join().unwrap();
        assert!(
            pings >= 2,
            "the fixture sent {pings} pings, too few to show anything"
        );
    }

    /// The error text of a refused frame, or `None` for a frame that was read.
    fn frame_refusal(peer: FramePeer, bytes: &[u8]) -> Option<String> {
        let mut src = bytes;
        match read_frame_from(
            &mut src,
            peer,
            false,
            Duration::from_millis(50),
            Room::EMPTY,
        ) {
            Err(WsError::Protocol(msg)) => Some(msg),
            Err(other) => Some(format!("unexpected error {other:?}")),
            Ok(_) => None,
        }
    }

    /// A protocol violation is its own error, with the text it had as an I/O error, so a caller
    /// tells it from a failure of the network by the variant and a person still reads the cause.
    /// An implementation that returns it as `WsError::Io` fails the match below.
    #[test]
    fn a_protocol_violation_is_its_own_error_and_reads_as_before() {
        let err = read_frame_from(
            &mut &[0xC1, 0x01, b'x'][..],
            FramePeer::Server,
            false,
            Duration::ZERO,
            Room::EMPTY,
        )
        .unwrap_err();
        assert!(matches!(err, WsError::Protocol(_)), "{err:?}");
        assert_eq!(
            err.to_string(),
            "WebSocket protocol error: reserved bits set and no extension negotiated"
        );
    }

    /// A frame RFC 6455 does not allow is refused from its two header bytes, so a length the peer
    /// states for it is neither read nor allocated. Every case here is only the two header bytes, so
    /// an implementation that reads the extended length or the payload first fails with the end of
    /// the stream and not with the protocol error. A reserved bit is refused whichever of the three
    /// it is. A masked frame from a server and an unmasked one from a client are each refused, and
    /// the frames the other direction sends are read. A control frame of 125 bytes is read, and one
    /// that states 126 or more is refused.
    #[test]
    fn a_frame_the_peer_may_not_send_is_refused_from_its_header() {
        let refused = [
            (FramePeer::Server, vec![0xC1, 0x00], "reserved bits"),
            (FramePeer::Server, vec![0xA1, 0x00], "reserved bits"),
            (FramePeer::Server, vec![0x91, 0x00], "reserved bits"),
            (FramePeer::Client, vec![0xC1, 0x80], "reserved bits"),
            (
                FramePeer::Server,
                vec![0x81, 0x80],
                "masked frame from the server",
            ),
            (
                FramePeer::Client,
                vec![0x81, 0x00],
                "unmasked frame from the client",
            ),
            (FramePeer::Server, vec![0x83, 0x7F], "reserved opcode 3"),
            (FramePeer::Server, vec![0x07, 0x00], "reserved opcode 7"),
            (FramePeer::Server, vec![0x8B, 0x7E], "reserved opcode 11"),
            (FramePeer::Server, vec![0x8F, 0x00], "reserved opcode 15"),
            (FramePeer::Client, vec![0x84, 0x80], "reserved opcode 4"),
            (FramePeer::Server, vec![0x89, 0x7E], "longer than 125"),
            (FramePeer::Server, vec![0x89, 0x7F], "longer than 125"),
            (FramePeer::Server, vec![0x88, 0x7E], "longer than 125"),
            (FramePeer::Client, vec![0x8A, 0xFE], "longer than 125"),
            (
                FramePeer::Server,
                vec![0x09, 0x00],
                "fragmented control frame",
            ),
            (
                FramePeer::Server,
                vec![0x08, 0x00],
                "fragmented control frame",
            ),
            (
                FramePeer::Server,
                vec![0x0A, 0x00],
                "fragmented control frame",
            ),
        ];
        for (peer, bytes, expected) in refused {
            let refusal = frame_refusal(peer, &bytes);
            assert!(
                refusal.as_deref().is_some_and(|msg| msg.contains(expected)),
                "{peer:?} {bytes:02x?} was answered {refusal:?}, not a refusal for {expected}"
            );
        }

        let masked = [0x81, 0x81, 1, 2, 3, 4, b'x' ^ 1];
        let read = read_frame_from(
            &mut &masked[..],
            FramePeer::Client,
            false,
            Duration::ZERO,
            Room::EMPTY,
        );
        assert_eq!(read.unwrap(), Some((true, OP_TEXT, b"x".to_vec())));
        let read = read_frame_from(
            &mut &[0x81, 0x01, b'x'][..],
            FramePeer::Server,
            false,
            Duration::ZERO,
            Room::EMPTY,
        );
        assert_eq!(read.unwrap(), Some((true, OP_TEXT, b"x".to_vec())));
        let mut ping = vec![0x89, 125];
        ping.extend_from_slice(&[7; 125]);
        let read = read_frame_from(
            &mut &ping[..],
            FramePeer::Server,
            false,
            Duration::ZERO,
            Room::EMPTY,
        );
        assert_eq!(read.unwrap(), Some((true, OP_PING, vec![7; 125])));
    }

    /// A server that sends a frame it must not, or frames in an order RFC 6455 does not allow, ends
    /// the session: the read fails with a protocol error, the connection is closed, and the peer
    /// sees the end of the stream. An implementation that reports the error and leaves the socket
    /// open lets the server keep sending into a stream whose position means nothing, and the peer
    /// would read no end. A data frame begun while a fragmented message is open and a continuation
    /// with no message open are each refused, which a reader that joins every frame it is sent into
    /// one message accepts.
    #[test]
    fn a_frame_sequence_that_breaks_the_protocol_ends_the_session_and_closes_the_socket() {
        let cases: Vec<(&str, Vec<u8>, &str)> = vec![
            ("reserved bit", vec![0xC1, 0x01, b'x'], "reserved bits"),
            (
                "masked server frame",
                vec![0x81, 0x81, 1, 2, 3, 4, b'x' ^ 1],
                "masked frame from the server",
            ),
            (
                "oversized ping",
                vec![0x89, 0x7E, 0x00, 0x7E],
                "longer than 125",
            ),
            (
                "fragmented ping",
                vec![0x09, 0x00],
                "fragmented control frame",
            ),
            (
                "reserved data opcode",
                vec![0x83, 0x01, b'x'],
                "reserved opcode 3",
            ),
            (
                "reserved control opcode",
                vec![0x8B, 0x00],
                "reserved opcode 11",
            ),
            (
                "text inside an open message",
                vec![0x01, 0x01, b'a', 0x81, 0x01, b'b'],
                "while a fragmented message was open",
            ),
            (
                "binary inside an open message",
                vec![0x01, 0x01, b'a', 0x82, 0x01, b'b'],
                "while a fragmented message was open",
            ),
            (
                "continuation with nothing open",
                vec![0x80, 0x01, b'a'],
                "continuation frame with no message open",
            ),
            (
                "continuation after a finished message",
                vec![0x81, 0x01, b'a', 0x80, 0x01, b'b'],
                "continuation frame with no message open",
            ),
        ];
        for (name, bytes, expected) in cases {
            let (mut client, server) = connect_to(move |mut ws| {
                ws.write_raw(&bytes);
                ws.set_read_timeout(Some(Duration::from_millis(20)))
                    .unwrap();
                ws.set_mid_frame_deadline(Duration::from_secs(5));
                ws.reader.read_frame(false, Room::EMPTY).unwrap()
            });
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut outcome = Ok(None);
            while Instant::now() < deadline
                && matches!(outcome, Ok(None | Some(WsMessage::Text(_))))
            {
                outcome = client.read();
            }
            assert!(
                matches!(&outcome, Err(WsError::Protocol(msg)) if msg.contains(expected)),
                "{name}: expected a protocol error for {expected}, got {outcome:?}"
            );
            assert!(
                client.writer.is_closed(),
                "{name}: the socket was left open"
            );
            assert_eq!(
                server.join().unwrap(),
                Some((true, OP_EOF, Vec::new())),
                "{name}: the peer did not see the connection end"
            );
        }
    }

    /// A message sent in fragments is read whole, with a ping between its fragments answered and
    /// not mistaken for a new message. An implementation that refuses every control frame inside a
    /// fragmented message, or any continuation, fails here.
    #[test]
    fn a_fragmented_message_with_a_ping_between_its_fragments_is_read_whole() {
        let (mut client, server) = connect_to(|ws| {
            ws.write_raw(&[
                0x01, 0x01, b'a', 0x89, 0x01, b'p', 0x00, 0x01, b'b', 0x80, 0x01, b'c',
            ]);
            ws
        });
        assert_eq!(
            read_until_message(&mut client),
            WsMessage::Text("abc".to_string())
        );
        drop(server.join().unwrap());
    }

    /// The stand-in server reads the frames of a client, which are masked, and refuses one that is
    /// not, so the server side of the same check is held as the client side is. An implementation
    /// that applies the client's rule to both ends refuses the masked frames every client sends.
    #[test]
    fn the_stand_in_server_reads_a_masked_client_frame_and_refuses_an_unmasked_one() {
        let (mut client, server) = connect_to(|mut ws| {
            ws.set_read_timeout(Some(Duration::from_millis(20)))
                .unwrap();
            ws.set_mid_frame_deadline(Duration::from_secs(5));
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut first = None;
            while first.is_none() && Instant::now() < deadline {
                first = ws.read().unwrap();
            }
            let mut second = Ok(None);
            while Instant::now() < deadline && matches!(second, Ok(None)) {
                second = ws.read();
            }
            (first, second)
        });
        client.send_text("masked").unwrap();
        client.write_raw(&[0x81, 0x01, b'u']);
        let (first, second) = server.join().unwrap();
        assert_eq!(first, Some(WsMessage::Text("masked".to_string())));
        assert!(
            matches!(&second, Err(WsError::Protocol(msg)) if msg.contains("unmasked frame from the client")),
            "{second:?}"
        );
    }

    /// A reader over `data` that records the longest buffer it was asked to fill and how many
    /// bytes it handed out, and reports the end of the stream after `data`.
    struct Recording<'a> {
        data: &'a [u8],
        largest_buffer: usize,
        handed_out: usize,
    }

    impl<'a> Recording<'a> {
        fn new(data: &'a [u8]) -> Self {
            Self {
                data,
                largest_buffer: 0,
                handed_out: 0,
            }
        }
    }

    impl Read for Recording<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.largest_buffer = self.largest_buffer.max(buf.len());
            let n = buf.len().min(self.data.len());
            buf[..n].copy_from_slice(&self.data[..n]);
            self.data = &self.data[n..];
            self.handed_out += n;
            Ok(n)
        }
    }

    /// The header of an unmasked frame from a server that states `len` bytes of payload.
    fn header_stating(opcode: u8, fin: bool, len: usize) -> Vec<u8> {
        let mut header = vec![if fin { 0x80 } else { 0 } | opcode, 127];
        header.extend_from_slice(&(len as u64).to_be_bytes());
        header
    }

    /// NET-16. A frame that states more than the message may still hold is refused from its stated
    /// length, before any payload is read: the reader is handed the header and nothing more, and
    /// has read none of the bytes after it. An implementation that reads the payload and then
    /// compares ends with the end of the stream here, and not with the cap error. A frame that
    /// states exactly what fits is read, and one byte more is refused, so the comparison is
    /// neither `>=` nor off by one. The room left by the fragments already held counts, so a frame
    /// that fits alone and not beside them is refused.
    #[test]
    fn a_frame_that_states_more_than_the_message_may_hold_is_refused_before_its_payload_is_read() {
        let most = 1000;
        let over = header_stating(OP_BINARY, true, most + 1);
        let mut trailing = over.clone();
        trailing.extend_from_slice(&vec![9; most + 1]);
        let mut src = Recording::new(&trailing);
        let refused = read_frame_from(
            &mut src,
            FramePeer::Server,
            false,
            Duration::from_millis(50),
            Room { held: 0, most },
        );
        assert!(
            matches!(&refused, Err(WsError::Io(msg)) if msg.contains("message exceeds size cap")),
            "{refused:?}"
        );
        assert_eq!(
            src.handed_out,
            over.len(),
            "payload bytes were read before the length was checked"
        );

        let mut exact = header_stating(OP_BINARY, true, most);
        exact.extend_from_slice(&vec![7; most]);
        let read = read_frame_from(
            &mut &exact[..],
            FramePeer::Server,
            false,
            Duration::from_millis(50),
            Room { held: 0, most },
        );
        assert_eq!(read.unwrap(), Some((true, OP_BINARY, vec![7; most])));

        let beside = read_frame_from(
            &mut &exact[..],
            FramePeer::Server,
            false,
            Duration::from_millis(50),
            Room { held: 1, most },
        );
        assert!(
            matches!(&beside, Err(WsError::Io(msg)) if msg.contains("message exceeds size cap")),
            "{beside:?}"
        );

        let huge = read_frame_from(
            &mut &header_stating(OP_BINARY, true, usize::MAX)[..],
            FramePeer::Server,
            false,
            Duration::from_millis(50),
            Room::EMPTY,
        );
        assert!(
            matches!(&huge, Err(WsError::Io(msg)) if msg.contains("frame exceeds size cap")),
            "{huge:?}"
        );
    }

    /// NET-16. Fragments whose sum is over the cap are refused at the fragment that crosses it, with
    /// the message error and not the frame error, since each fragment is far below the 16 MiB frame
    /// limit. With the default cap of 4 MiB, two fragments of 3 MiB are refused; an implementation
    /// that holds the message to the frame limit reads both and returns a 6 MiB message.
    #[test]
    fn fragments_whose_sum_is_over_the_message_cap_are_refused_at_the_one_that_crosses_it() {
        const THREE_MIB: usize = 3 * 1024 * 1024;
        let (mut client, server) = connect_to(|ws| {
            let mut bytes = header_stating(OP_TEXT, false, THREE_MIB);
            bytes.extend_from_slice(&vec![b'a'; THREE_MIB]);
            bytes.extend_from_slice(&header_stating(OP_CONT, true, THREE_MIB));
            bytes.extend_from_slice(&vec![b'a'; THREE_MIB]);
            ws.write_raw(&bytes);
            ws
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut outcome = Ok(None);
        while Instant::now() < deadline && matches!(outcome, Ok(None)) {
            outcome = client.read();
        }
        assert!(
            matches!(&outcome, Err(WsError::Io(msg)) if msg.contains("message exceeds size cap")),
            "{outcome:?}"
        );
        assert!(client.writer.is_closed(), "the socket was left open");
        drop(server.join().unwrap());
    }

    /// NET-16. A message of exactly the cap is read, in one frame or in fragments, and the cap
    /// itself is 4 MiB by default. An implementation that refuses a message that reaches the cap
    /// (`>=`), or one whose default is lower than 4 MiB, fails here.
    #[test]
    fn a_message_of_exactly_the_cap_is_read() {
        const TWO_MIB: usize = 2 * 1024 * 1024;
        let (mut client, server) = connect_to(|ws| {
            let mut bytes = header_stating(OP_TEXT, false, TWO_MIB);
            bytes.extend_from_slice(&vec![b'a'; TWO_MIB]);
            bytes.extend_from_slice(&header_stating(OP_CONT, true, TWO_MIB));
            bytes.extend_from_slice(&vec![b'b'; TWO_MIB]);
            ws.write_raw(&bytes);
            ws
        });
        let message = read_until_message(&mut client);
        let expected = format!("{}{}", "a".repeat(TWO_MIB), "b".repeat(TWO_MIB));
        assert!(
            message == WsMessage::Text(expected),
            "the 4 MiB message differs"
        );
        drop(server.join().unwrap());

        let (mut client, server) = connect_to(|ws| {
            ws.write_raw(&[
                0x81, 10, b'0', b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9',
            ]);
            ws.write_raw(&[
                0x81, 11, b'0', b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'x',
            ]);
            ws
        });
        client.set_max_message_bytes(10);
        assert_eq!(
            read_until_message(&mut client),
            WsMessage::Text("0123456789".to_string())
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut outcome = Ok(None);
        while Instant::now() < deadline && matches!(outcome, Ok(None)) {
            outcome = client.read();
        }
        assert!(
            matches!(&outcome, Err(WsError::Io(msg)) if msg.contains("message exceeds size cap")),
            "{outcome:?}"
        );
        drop(server.join().unwrap());
    }

    /// NET-16. The per-connection setter lowers the cap and cannot raise it past the 16 MiB frame
    /// limit. An implementation that stores the value as given lets a caller remove the hard limit.
    #[test]
    fn the_message_cap_setter_is_clamped_to_the_frame_limit() {
        let (mut client, server) = connect_to(|ws| ws);
        assert_eq!(client.reader.max_message_bytes, 4 * 1024 * 1024);
        client.set_max_message_bytes(10);
        assert_eq!(client.reader.max_message_bytes, 10);
        client.set_max_message_bytes(usize::MAX);
        assert_eq!(client.reader.max_message_bytes, MAX_FRAME_BYTES);
        client.set_max_message_bytes(MAX_FRAME_BYTES + 1);
        assert_eq!(client.reader.max_message_bytes, MAX_FRAME_BYTES);
        drop(server.join().unwrap());
    }

    /// NET-16. A payload is read in pieces that grow with what arrived. A header that states 15 MiB
    /// and is followed by the end of the stream fails with the connection closed, and no read was
    /// asked to fill more than one piece, so nothing near 15 MiB was allocated. An implementation
    /// that allocates the stated length and reads into it asks for a 15 MiB buffer. A payload that
    /// does arrive, across several pieces, is returned whole.
    #[test]
    fn a_payload_is_read_in_pieces_that_grow_with_what_arrived() {
        let claimed = 15 * 1024 * 1024;
        let header = header_stating(OP_BINARY, true, claimed);
        let mut src = Recording::new(&header);
        let read = read_frame_from(
            &mut src,
            FramePeer::Server,
            false,
            Duration::from_millis(50),
            Room::EMPTY,
        );
        assert!(matches!(read, Err(WsError::Closed)), "{read:?}");
        assert!(
            src.largest_buffer <= PAYLOAD_CHUNK_BYTES,
            "a read was asked to fill {} bytes",
            src.largest_buffer
        );

        let sent: Vec<u8> = (0..3 * PAYLOAD_CHUNK_BYTES + 5)
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect();
        let mut whole = header_stating(OP_BINARY, true, sent.len());
        whole.extend_from_slice(&sent);
        let mut src = Recording::new(&whole);
        let read = read_frame_from(
            &mut src,
            FramePeer::Server,
            false,
            Duration::from_millis(50),
            Room::EMPTY,
        );
        assert_eq!(read.unwrap(), Some((true, OP_BINARY, sent)));
        assert!(src.largest_buffer <= PAYLOAD_CHUNK_BYTES);
    }

    /// A reader that hands out one byte per read and moves a test clock on by `step` at each
    /// read, standing in for a peer that sends a byte just inside the socket's read timeout.
    struct Dribble<'a> {
        data: &'a [u8],
        clock: &'a std::cell::Cell<Instant>,
        step: Duration,
        reads: usize,
    }

    impl Read for Dribble<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.reads += 1;
            self.clock.set(self.clock.get() + self.step);
            let n = buf.len().min(self.data.len()).min(1);
            buf[..n].copy_from_slice(&self.data[..n]);
            self.data = &self.data[n..];
            Ok(n)
        }
    }

    /// NET-16. A head that does not finish within the deadline is refused with an error that says
    /// so, however slowly each byte arrives, and the reads stop at the deadline. An implementation
    /// with no overall deadline reads the whole head and returns it, or reads on until the 32 KiB
    /// limit. A head that finishes in time is read whole, and the bytes after `\r\n\r\n` are left
    /// in the stream for the frame reader: an implementation that reads past the head takes them.
    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_head_that_dribbles_in_past_the_deadline_is_refused_and_one_in_time_is_read_to_its_end() {
        let head = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n";
        let clock = std::cell::Cell::new(Instant::now());
        let now = || clock.get();

        let mut slow = Dribble {
            data: head,
            clock: &clock,
            step: Duration::from_secs(1),
            reads: 0,
        };
        let err = read_http_head_within(&mut slow, Duration::from_secs(5), &now);
        let Err(WsError::Handshake(message)) = err else {
            panic!("a head that took longer than the deadline was returned: {err:?}");
        };
        assert!(message.contains("not complete within"), "{message}");
        assert_eq!(slow.reads, 5, "the reads continued past the deadline");

        let mut framed = head.to_vec();
        framed.extend_from_slice(b"\x81\x02hi");
        let mut quick = Dribble {
            data: &framed,
            clock: &clock,
            step: Duration::from_millis(1),
            reads: 0,
        };
        let read = read_http_head_within(&mut quick, Duration::from_secs(5), &now).unwrap();
        assert_eq!(read.as_bytes(), head);
        assert_eq!(quick.data, b"\x81\x02hi", "bytes after the head were read");
    }

    const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

    fn response(headers: &str) -> String {
        format!("HTTP/1.1 101 Switching Protocols\r\n{headers}\r\n")
    }

    /// NET-16. A 101 with the right accept value is refused when `Upgrade: websocket` or a
    /// `Connection` that lists `upgrade` is missing or says something else. An implementation that
    /// checks the accept value alone passes each of these. Header names and the two values are
    /// compared without case and `Connection` is a comma separated list, so an implementation that
    /// compares the whole `Connection` value to `Upgrade` refuses `keep-alive, Upgrade`, and one
    /// that compares case-sensitively refuses `WebSocket`.
    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_101_without_upgrade_websocket_and_connection_upgrade_is_refused() {
        let accept = format!("Sec-WebSocket-Accept: {ACCEPT}\r\n");
        for (what, headers, named) in [
            (
                "no Upgrade",
                format!("Connection: Upgrade\r\n{accept}"),
                "Upgrade header",
            ),
            (
                "no Connection",
                format!("Upgrade: websocket\r\n{accept}"),
                "Connection header",
            ),
            (
                "Upgrade of another protocol",
                format!("Upgrade: h2c\r\nConnection: Upgrade\r\n{accept}"),
                "Upgrade header",
            ),
            (
                "Connection without the token",
                format!("Upgrade: websocket\r\nConnection: keep-alive\r\n{accept}"),
                "Connection header",
            ),
            (
                "Connection naming a longer token",
                format!("Upgrade: websocket\r\nConnection: upgraded\r\n{accept}"),
                "Connection header",
            ),
        ] {
            let err = check_upgrade_response(&response(&headers), ACCEPT);
            let Err(WsError::Handshake(message)) = err else {
                panic!("{what}: a response missing a required header was accepted: {err:?}");
            };
            assert!(message.contains(named), "{what}: {message}");
        }
        for headers in [
            format!("Upgrade: websocket\r\nConnection: Upgrade\r\n{accept}"),
            format!("upgrade: WebSocket\r\nCONNECTION: keep-alive, Upgrade\r\n{accept}"),
        ] {
            check_upgrade_response(&response(&headers), ACCEPT).unwrap();
        }
    }

    /// NET-16. The client refuses a server that answers a real upgrade with the accept value
    /// computed from the key it sent and no `Connection` header. The stand-in reads the request
    /// with `read_http_head`, as `accept_loopback` does. An implementation that does not check
    /// the header in the connect path completes the handshake.
    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn the_client_refuses_an_upgrade_answered_without_a_connection_header() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut tcp, _) = listener.accept().unwrap();
            let head = read_http_head(&mut tcp).unwrap();
            let key = head
                .split("\r\n")
                .find_map(|line| line.strip_prefix("Sec-WebSocket-Key: "))
                .unwrap()
                .to_string();
            let reply = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
                 Sec-WebSocket-Accept: {}\r\n\r\n",
                compute_accept_key(&key)
            );
            drop(tcp.write_all(reply.as_bytes()));
        });
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = fetch_policy(&mut sink);
        let transport = Transport::stated(TrustRoots::Bundled, None, None);
        let err = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            &format!("ws://127.0.0.1:{port}/rt"),
            &[],
            Duration::from_secs(2),
        );
        let Err(WsError::Handshake(message)) = err else {
            panic!(
                "an upgrade without a Connection header was accepted: {:?}",
                err.err()
            );
        };
        assert!(message.contains("Connection header"), "{message}");
        server.join().unwrap();
    }

    /// NET-16. A binary message in three fragments is joined in order, with a ping between the
    /// fragments answered with its own payload ([RFC 6455 section 5.4]). An implementation that
    /// drops the fragments of a binary message, joins them out of order, or treats the ping as the
    /// end of the message fails here.
    ///
    /// [RFC 6455 section 5.4]: https://www.rfc-editor.org/rfc/rfc6455#section-5.4
    #[test]
    fn a_binary_message_in_three_fragments_is_joined_with_a_ping_between_them_answered() {
        let (mut client, server) = connect_to(|mut ws| {
            ws.write_raw(&[
                0x02, 0x02, 1, 2, 0x89, 0x01, b'p', 0x00, 0x02, 3, 4, 0x80, 0x01, 5,
            ]);
            ws.set_read_timeout(Some(Duration::from_millis(20)))
                .unwrap();
            ws.set_mid_frame_deadline(Duration::from_secs(5));
            ws.reader.read_frame(false, Room::EMPTY).unwrap()
        });
        assert_eq!(
            read_until_message(&mut client),
            WsMessage::Binary(vec![1, 2, 3, 4, 5])
        );
        client.writer.flush_pong();
        assert_eq!(
            server.join().unwrap(),
            Some((true, OP_PONG, b"p".to_vec())),
            "the ping between the fragments was not answered with its payload"
        );
    }

    /// NET-16. A text message is decoded after its fragments are joined, so a character whose bytes
    /// are split across two fragments is read whole. An implementation that decodes each fragment
    /// as it arrives refuses the first fragment here as invalid UTF-8.
    #[test]
    fn a_character_split_across_text_fragments_is_decoded_after_the_fragments_are_joined() {
        let euro = "\u{20ac}".as_bytes();
        assert_eq!(euro.len(), 3);
        let (mut client, server) = connect_to(move |ws| {
            ws.write_raw(&[0x01, 0x02, euro[0], euro[1], 0x80, 0x01, euro[2]]);
            ws
        });
        assert_eq!(
            read_until_message(&mut client),
            WsMessage::Text("\u{20ac}".to_string())
        );
        drop(server.join().unwrap());
    }

    /// What the server half of a `wss` test saw: the request head and the first frame.
    type WssServed = Result<(String, Option<(bool, u8, Vec<u8>)>), String>;

    /// The server half of one connection over TLS: reads the upgrade request, answers it, reads the
    /// first frame the client sends, answers it with a text frame, and returns the request head and
    /// that frame. A handshake that fails returns the error text.
    fn serve_one_wss_connection(
        listener: std::net::TcpListener,
    ) -> std::thread::JoinHandle<WssServed> {
        std::thread::spawn(move || {
            let (tcp, _) = listener.accept().map_err(|err| err.to_string())?;
            tcp.set_read_timeout(Some(Duration::from_secs(5)))
                .map_err(|err| err.to_string())?;
            let conn = rustls::ServerConnection::new(crate::fixtures::server_config(false))
                .map_err(|err| err.to_string())?;
            let mut tls = rustls::StreamOwned::new(conn, tcp);
            let head = read_http_head(&mut tls).map_err(|err| err.to_string())?;
            let key = head
                .split("\r\n")
                .find_map(|line| line.strip_prefix("Sec-WebSocket-Key: "))
                .ok_or("no Sec-WebSocket-Key")?;
            let reply = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
                 Connection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                compute_accept_key(key)
            );
            tls.write_all(reply.as_bytes())
                .map_err(|err| err.to_string())?;
            let frame = read_frame_from(
                &mut tls,
                FramePeer::Client,
                false,
                Duration::from_secs(5),
                Room::EMPTY,
            )
            .map_err(|err| err.to_string())?;
            tls.write_all(&[0x81, 5, b'r', b'e', b'p', b'l', b'y'])
                .map_err(|err| err.to_string())?;
            tls.flush().map_err(|err| err.to_string())?;
            // Held open until the client has read its answer and closed, or five seconds pass.
            drop(read_frame_from(
                &mut tls,
                FramePeer::Client,
                false,
                Duration::from_secs(5),
                Room::EMPTY,
            ));
            Ok((head, frame))
        })
    }

    /// NET-16. A `wss://` connection to a TLS server on loopback whose certificate the transport
    /// trusts completes the upgrade and carries frames in both directions: the client's masked text
    /// frame reaches the server unmasked correctly and the server's frame is read. The certificate
    /// is trusted through `TrustRoots::Named`, so an implementation that ignores the named roots and
    /// uses the bundled ones refuses the server's certificate, and one that sends the upgrade in the
    /// clear never reaches a TLS server.
    #[test]
    fn a_wss_connection_to_a_tls_server_it_trusts_carries_frames_both_ways() {
        let dir = tempfile::tempdir().unwrap();
        let authority = dir.path().join("authority.pem");
        crate::fixtures::write_authority(&authority);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = serve_one_wss_connection(listener);

        let mut sink = bravebot_core::event::NullSink;
        let mut policy = fetch_policy(&mut sink);
        let transport = Transport::stated(
            TrustRoots::Named {
                file: Some(authority),
                directory: None,
            },
            None,
            None,
        );
        let mut client = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            &format!("wss://127.0.0.1:{port}/rt"),
            &[],
            Duration::from_secs(5),
        )
        .unwrap();
        client
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        client.send_text("hello over tls").unwrap();
        assert_eq!(
            read_until_message(&mut client),
            WsMessage::Text("reply".to_string())
        );
        drop(client);
        let (head, frame) = server.join().unwrap().unwrap();
        assert!(head.starts_with("GET /rt HTTP/1.1\r\n"), "{head}");
        assert_eq!(frame, Some((true, OP_TEXT, b"hello over tls".to_vec())));
    }

    /// NET-16. A `wss://` connection to a TLS server whose certificate the transport does not trust
    /// is refused before any upgrade request is sent. An implementation that does not verify the
    /// server's certificate completes the upgrade, and the server reads the request.
    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_wss_connection_to_a_certificate_it_does_not_trust_is_refused_before_the_upgrade() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = serve_one_wss_connection(listener);

        let mut sink = bravebot_core::event::NullSink;
        let mut policy = fetch_policy(&mut sink);
        let transport = Transport::stated(TrustRoots::Bundled, None, None);
        let err = WebSocket::connect_with_transport(
            &mut policy,
            &transport,
            &format!("wss://127.0.0.1:{port}/rt"),
            &[],
            Duration::from_secs(5),
        );
        let Err(WsError::Handshake(message)) = err else {
            panic!(
                "a certificate no root vouches for was accepted: {:?}",
                err.err()
            );
        };
        assert!(message.contains("UnknownIssuer"), "{message}");
        let served = server.join().unwrap();
        assert!(served.is_err(), "the server read an upgrade: {served:?}");
    }

    /// NET-16. A `wss://` peer that starts a TLS record and then sends a byte now and then, each
    /// inside the socket's read timeout, is cut off at the handshake deadline. The TLS read waits for
    /// the whole record, so a deadline checked between reads never runs. An implementation that
    /// checks the clock only between reads of the head keeps the call here for as long as the
    /// record takes, which at one byte per 20 ms is minutes, and the test fails on the elapsed time.
    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_wss_peer_that_dribbles_a_tls_record_is_cut_off_at_the_handshake_deadline() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut tcp, _) = listener.accept().unwrap();
            // A handshake record that states 16384 bytes, then one byte every 20 ms until the
            // client closes the connection. Returns whether the client closed it.
            let started = Instant::now();
            tcp.write_all(&[0x16, 0x03, 0x03, 0x40, 0x00]).unwrap();
            while started.elapsed() < Duration::from_secs(30) {
                std::thread::sleep(Duration::from_millis(20));
                if tcp.write_all(&[0]).is_err() {
                    return true;
                }
            }
            false
        });
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = fetch_policy(&mut sink);
        let transport = Transport::stated(TrustRoots::Bundled, None, None);
        let started = Instant::now();
        let err = WebSocket::connect_within(
            &mut policy,
            &transport,
            &format!("wss://127.0.0.1:{port}/rt"),
            &[],
            Duration::from_secs(5),
            Duration::from_millis(400),
        );
        let elapsed = started.elapsed();
        let Err(WsError::Handshake(message)) = err else {
            panic!(
                "a handshake that never finished was not refused: {:?}",
                err.err()
            );
        };
        assert!(message.contains("not complete within"), "{message}");
        assert!(
            elapsed >= Duration::from_millis(400),
            "the handshake was refused after {elapsed:?}, before its deadline of 400 ms"
        );
        assert!(
            elapsed < Duration::from_secs(3),
            "the handshake took {elapsed:?} against a deadline of 400 ms"
        );
        let closed_by_client = server.join().unwrap();
        assert!(
            closed_by_client,
            "the client left the connection open after it gave up on the handshake"
        );
    }

    /// A handshake that finishes before its deadline returns its own result and leaves the socket
    /// open. An implementation whose timer shuts the socket down whether or not the handshake is
    /// over breaks the connection that was just opened.
    #[test]
    fn a_handshake_that_finishes_in_time_leaves_the_socket_open() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        let closer = client.try_clone().unwrap();
        let result = bound_handshake(closer, Duration::from_millis(200), || Ok(7));
        assert_eq!(result.unwrap(), 7);
        std::thread::sleep(Duration::from_millis(400));
        client.write_all(b"x").unwrap();
        let mut byte = [0u8; 1];
        server.read_exact(&mut byte).unwrap();
        assert_eq!(byte, *b"x");
    }
}
