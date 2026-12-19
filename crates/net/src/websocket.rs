//! Pure-Rust RFC 6455 WebSocket client (and loopback test server) over `bravebot-net`'s policy
//! gate, trust roots, and proxy configuration.
//!
//! Keeps all outbound network connections inside `bravebot-net` with zero extra third-party
//! dependencies (using `rustls`, `webpki-roots`, `ring`, and `base64` already in the workspace).
//! Every outbound connection passes `Policy::before_network` (NET-1), trusts the roots
//! `Transport` resolved from `SSL_CERT_FILE`/`SSL_CERT_DIR` (NET-7), and tunnels through the
//! proxy `Transport` resolved from `ALL_PROXY`/`HTTPS_PROXY`/`HTTP_PROXY` and `NO_PROXY` (NET-8).
//! Plain `ws://` is permitted only for loopback hosts (`127.0.0.1`, `localhost`, `[::1]`).

use crate::transport::{ProxyHop, Transport};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bravebot_core::event::Sink;
use bravebot_core::policy::{Denial, Policy};
use bravebot_core::url::{host_of, socket_of};
use ring::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY};
use ring::rand::{SecureRandom, SystemRandom};
use rustls::pki_types::ServerName;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// Maximum time to wait for the remainder of a frame once its first byte has arrived.
const MID_FRAME_DEADLINE: Duration = Duration::from_secs(15);

/// RFC 6455 §1.3 WebSocket handshake GUID.
const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Maximum WebSocket message size (16 MiB) to bound memory on malformed frames.
const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Maximum HTTP upgrade response/request header block size.
const MAX_HANDSHAKE_BYTES: usize = 32 * 1024;

const OP_CONT: u8 = 0x0;
const OP_TEXT: u8 = 0x1;
const OP_BINARY: u8 = 0x2;
const OP_CLOSE: u8 = 0x8;
const OP_PING: u8 = 0x9;
const OP_PONG: u8 = 0xA;

/// A WebSocket message read from the connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsMessage {
    Text(String),
    Binary(Vec<u8>),
    Close,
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
    Closed,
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
            Self::Closed => write!(f, "WebSocket closed"),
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

/// Read HTTP headers until `\r\n\r\n`, returning the header text.
fn read_http_head(stream: &mut impl Read) -> Result<String, WsError> {
    let mut buf = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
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
    }
    Err(WsError::Handshake(
        "handshake headers too large".to_string(),
    ))
}

fn dial_tcp(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, WsError> {
    let addr_str = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let mut addrs = addr_str
        .to_socket_addrs()
        .map_err(|err| WsError::Connect(err.to_string()))?;
    let Some(first_addr) = addrs.next() else {
        return Err(WsError::Connect(
            "host resolved to no addresses".to_string(),
        ));
    };

    let mut last_err = None;
    for addr in std::iter::once(first_addr).chain(addrs) {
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
    let mut tcp = dial_tcp(&proxy.host, proxy.port, timeout)?;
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

/// An active blocking RFC 6455 WebSocket connection.
pub struct WebSocket {
    stream: WsStream,
    is_client: bool,
    rng: SystemRandom,
    read_timeout: Option<Duration>,
    mid_frame_deadline: Duration,
}

impl WebSocket {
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
        let target = parse_target(url)?;
        policy
            .before_network(&target.policy_url)
            .map_err(WsError::Policy)?;

        let tcp = match transport.proxy_for(&target.host) {
            Some(proxy) => open_proxy_tunnel(&proxy, &target.host, target.port, timeout)?,
            None => dial_tcp(&target.host, target.port, timeout)?,
        };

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

        stream
            .write_all(req.as_bytes())
            .map_err(|err| WsError::Handshake(err.to_string()))?;
        stream
            .flush()
            .map_err(|err| WsError::Handshake(err.to_string()))?;

        let head = read_http_head(&mut stream)?;
        let mut lines = head.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        if !status_line.starts_with("HTTP/1.1 101") {
            return Err(WsError::Handshake(format!(
                "server refused WebSocket upgrade: {status_line}"
            )));
        }

        let mut accept_ok = false;
        for line in lines {
            if let Some((k, v)) = line.split_once(':')
                && k.trim().eq_ignore_ascii_case("sec-websocket-accept")
                && v.trim() == expected_accept
            {
                accept_ok = true;
            }
        }
        if !accept_ok {
            return Err(WsError::Handshake(
                "missing or invalid Sec-WebSocket-Accept header".to_string(),
            ));
        }

        Ok(Self {
            stream,
            is_client: true,
            rng,
            read_timeout: Some(timeout),
            mid_frame_deadline: MID_FRAME_DEADLINE,
        })
    }

    /// Accept a plain WebSocket server handshake on a loopback TCP stream.
    ///
    /// Used by integration tests to exercise the full RFC 6455 wire protocol against a local
    /// stand-in server.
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
            Self {
                stream: ws_stream,
                is_client: false,
                rng: SystemRandom::new(),
                read_timeout: None,
                mid_frame_deadline: MID_FRAME_DEADLINE,
            },
            captured_headers,
        ))
    }

    #[cfg(test)]
    fn set_mid_frame_deadline(&mut self, deadline: Duration) {
        self.mid_frame_deadline = deadline;
    }

    /// Set the read timeout on the underlying socket so polling can yield cleanly.
    pub fn set_read_timeout(&mut self, timeout: Option<Duration>) -> Result<(), WsError> {
        self.read_timeout = timeout;
        self.stream
            .set_read_timeout(timeout)
            .map_err(|err| WsError::Io(err.to_string()))
    }

    /// Set the write timeout on the underlying socket.
    pub fn set_write_timeout(&mut self, timeout: Option<Duration>) -> Result<(), WsError> {
        self.stream
            .set_write_timeout(timeout)
            .map_err(|err| WsError::Io(err.to_string()))
    }

    /// Send a UTF-8 text frame.
    pub fn send_text(&mut self, text: &str) -> Result<(), WsError> {
        self.write_frame(OP_TEXT, text.as_bytes())
    }

    /// Send a close frame cleanly.
    pub fn send_close(&mut self) -> Result<(), WsError> {
        drop(self.write_frame(OP_CLOSE, &[]));
        Ok(())
    }

    /// Read the next message, returning `Ok(None)` if the read timed out (`WouldBlock`/`TimedOut`).
    pub fn read(&mut self) -> Result<Option<WsMessage>, WsError> {
        let mut fragmented_op: Option<u8> = None;
        let mut assembled: Vec<u8> = Vec::new();

        loop {
            let Some((fin, opcode, payload)) = self.read_frame(fragmented_op.is_none())? else {
                return Ok(None);
            };
            match opcode {
                OP_PING => {
                    drop(self.write_frame(OP_PONG, &payload));
                }
                OP_PONG => {}
                OP_CLOSE => return Ok(Some(WsMessage::Close)),
                OP_TEXT | OP_BINARY => {
                    if fin && fragmented_op.is_none() {
                        return decode_data_message(opcode, payload);
                    }
                    fragmented_op = Some(opcode);
                    assembled.extend_from_slice(&payload);
                    if assembled.len() > MAX_FRAME_BYTES {
                        return Err(WsError::Io(
                            "WebSocket message exceeds size cap".to_string(),
                        ));
                    }
                }
                OP_CONT => {
                    assembled.extend_from_slice(&payload);
                    if assembled.len() > MAX_FRAME_BYTES {
                        return Err(WsError::Io(
                            "WebSocket message exceeds size cap".to_string(),
                        ));
                    }
                    if fin && let Some(op) = fragmented_op.take() {
                        return decode_data_message(op, assembled);
                    }
                }
                other => {
                    return Err(WsError::Io(format!("unsupported WebSocket opcode {other}")));
                }
            }
        }
    }

    fn write_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), WsError> {
        let mut header = Vec::with_capacity(14);
        header.push(0x80 | (opcode & 0x0F));

        let mask_bit: u8 = if self.is_client { 0x80 } else { 0x00 };
        let len = payload.len();
        if let Ok(len7) = u8::try_from(len)
            && len7 < 126
        {
            header.push(mask_bit | len7);
        } else if let Ok(len16) = u16::try_from(len) {
            header.push(mask_bit | 126);
            header.extend_from_slice(&len16.to_be_bytes());
        } else {
            header.push(mask_bit | 127);
            header.extend_from_slice(&(len as u64).to_be_bytes());
        }

        if self.is_client {
            let mask: [u8; 4] = random_bytes(&self.rng)?;
            header.extend_from_slice(&mask);
            self.stream
                .write_all(&header)
                .map_err(|err| WsError::Io(err.to_string()))?;
            let mut masked = payload.to_vec();
            for (i, byte) in masked.iter_mut().enumerate() {
                *byte ^= mask[i & 3];
            }
            self.stream
                .write_all(&masked)
                .map_err(|err| WsError::Io(err.to_string()))?;
        } else {
            self.stream
                .write_all(&header)
                .map_err(|err| WsError::Io(err.to_string()))?;
            self.stream
                .write_all(payload)
                .map_err(|err| WsError::Io(err.to_string()))?;
        }
        self.stream
            .flush()
            .map_err(|err| WsError::Io(err.to_string()))
    }

    fn read_exact_bytes(
        &mut self,
        buf: &mut [u8],
        allow_initial_timeout: bool,
    ) -> Result<bool, WsError> {
        let mut offset = 0;
        let started = Instant::now();
        while offset < buf.len() {
            match self.stream.read(&mut buf[offset..]) {
                Ok(0) => return Err(WsError::Closed),
                Ok(n) => offset += n,
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    if offset == 0 && allow_initial_timeout {
                        return Ok(false);
                    }
                    if started.elapsed() >= self.mid_frame_deadline {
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

    fn read_frame(
        &mut self,
        allow_initial_timeout: bool,
    ) -> Result<Option<(bool, u8, Vec<u8>)>, WsError> {
        let mut head = [0u8; 2];
        match self.read_exact_bytes(&mut head[..1], allow_initial_timeout) {
            Ok(false) => return Ok(None),
            Ok(true) => {}
            Err(WsError::Closed) => return Ok(Some((true, OP_CLOSE, Vec::new()))),
            Err(err) => return Err(err),
        }
        self.read_exact_bytes(&mut head[1..2], false)?;

        let fin = (head[0] & 0x80) != 0;
        let opcode = head[0] & 0x0F;
        let masked = (head[1] & 0x80) != 0;
        let len_code = head[1] & 0x7F;

        let payload_len: usize = match len_code {
            0..=125 => usize::from(len_code),
            126 => {
                let mut ext = [0u8; 2];
                self.read_exact_bytes(&mut ext, false)?;
                usize::from(u16::from_be_bytes(ext))
            }
            127 => {
                let mut ext = [0u8; 8];
                self.read_exact_bytes(&mut ext, false)?;
                let len64 = u64::from_be_bytes(ext);
                usize::try_from(len64)
                    .map_err(|_| WsError::Io("WebSocket frame too large".to_string()))?
            }
            _ => unreachable!(),
        };

        if payload_len > MAX_FRAME_BYTES {
            return Err(WsError::Io("WebSocket frame exceeds size cap".to_string()));
        }

        let mask = if masked {
            let mut m = [0u8; 4];
            self.read_exact_bytes(&mut m, false)?;
            Some(m)
        } else {
            None
        };

        let mut payload = vec![0u8; payload_len];
        if payload_len > 0 {
            self.read_exact_bytes(&mut payload, false)?;
        }
        if let Some(m) = mask {
            for (i, byte) in payload.iter_mut().enumerate() {
                *byte ^= m[i & 3];
            }
        }

        Ok(Some((fin, opcode, payload)))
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
            let (mut ws, _) = WebSocket::accept_loopback(tcp).unwrap();
            // Write a raw frame header claiming 32 MiB payload (> 16 MiB cap).
            let mut bad_header = [0u8; 10];
            bad_header[0] = 0x81; // FIN | TEXT
            bad_header[1] = 127; // 64-bit length
            bad_header[2..10].copy_from_slice(&(32_u64 * 1024 * 1024).to_be_bytes());
            drop(ws.stream.write_all(&bad_header));
            drop(ws.stream.flush());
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

    #[test]
    fn refuses_stalled_mid_frame_peer_after_deadline() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let (mut ws, _) = WebSocket::accept_loopback(tcp).unwrap();
            // Send only the first byte of a text frame header and then stall without closing.
            drop(ws.stream.write_all(&[0x81]));
            drop(ws.stream.flush());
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
}
