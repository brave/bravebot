//! Pure-Rust RFC 6455 WebSocket client (and loopback test server) over `bravebot-net`'s TLS and
//! socket handling.
//!
//! Keeps all outbound network connections inside `bravebot-net` with zero extra third-party
//! dependencies (using `rustls`, `webpki-roots`, `ring`, and `base64` already in the workspace).
//! Plain `ws://` is permitted only for loopback hosts (`127.0.0.1`, `localhost`, `[::1]`).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use ring::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY};
use ring::rand::{SecureRandom, SystemRandom};
use rustls::pki_types::ServerName;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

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

/// Parsed target of a `ws://` or `wss://` URL.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedTarget {
    tls: bool,
    host: String,
    port: u16,
    host_header: String,
    request_target: String,
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn parse_target(url: &str) -> Result<ParsedTarget, WsError> {
    let (tls, rest) = if let Some(rest) = url.strip_prefix("wss://") {
        (true, rest)
    } else if let Some(rest) = url.strip_prefix("ws://") {
        (false, rest)
    } else {
        return Err(WsError::SchemeRefused(
            "only wss:// (and ws:// on loopback) are supported".to_string(),
        ));
    };

    let split_at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(split_at);
    if authority.is_empty() {
        return Err(WsError::InvalidUrl("missing host".to_string()));
    }
    if authority.contains('@') {
        return Err(WsError::InvalidUrl(
            "userinfo is not permitted in WebSocket URLs".to_string(),
        ));
    }

    let default_port = if tls { 443 } else { 80 };
    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some((ipv6, port_tail)) = after_bracket.split_once(']') else {
            return Err(WsError::InvalidUrl("unclosed IPv6 host".to_string()));
        };
        let port = if let Some(port_str) = port_tail.strip_prefix(':') {
            port_str
                .parse::<u16>()
                .map_err(|_| WsError::InvalidUrl("invalid port".to_string()))?
        } else if port_tail.is_empty() {
            default_port
        } else {
            return Err(WsError::InvalidUrl("malformed authority".to_string()));
        };
        (ipv6.to_string(), port)
    } else if let Some((h, port_str)) = authority.rsplit_once(':') {
        let port = port_str
            .parse::<u16>()
            .map_err(|_| WsError::InvalidUrl("invalid port".to_string()))?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), default_port)
    };

    if host.is_empty() {
        return Err(WsError::InvalidUrl("empty host".to_string()));
    }
    if !tls && !is_loopback_host(&host) {
        return Err(WsError::SchemeRefused(
            "ws:// is permitted only for loopback hosts; use wss://".to_string(),
        ));
    }

    let path_and_query = tail.split('#').next().unwrap_or("");
    let request_target = if path_and_query.is_empty() {
        "/".to_string()
    } else if path_and_query.starts_with('?') {
        format!("/{path_and_query}")
    } else {
        path_and_query.to_string()
    };

    let host_header = if port == default_port {
        if host.contains(':') {
            format!("[{host}]")
        } else {
            host.clone()
        }
    } else if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };

    Ok(ParsedTarget {
        tls,
        host,
        port,
        host_header,
        request_target,
    })
}

fn tls_client_config() -> Result<Arc<rustls::ClientConfig>, WsError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|err| WsError::Tls(err.to_string()))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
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

/// Read HTTP headers until `\r\n\r\n`, returning the header text and any leftover bytes already read.
fn read_http_head(stream: &mut WsStream) -> Result<(String, Vec<u8>), WsError> {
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
            let head = String::from_utf8(buf)
                .map_err(|_| WsError::Handshake("non-UTF-8 handshake headers".to_string()))?;
            return Ok((head, Vec::new()));
        }
    }
    Err(WsError::Handshake(
        "handshake headers too large".to_string(),
    ))
}

/// An active blocking RFC 6455 WebSocket connection.
pub struct WebSocket {
    stream: WsStream,
    is_client: bool,
    rng: SystemRandom,
    pending: Vec<u8>,
    pending_pos: usize,
    read_timeout: Option<Duration>,
}

impl WebSocket {
    /// Open a WebSocket connection to `url` with the given extra HTTP upgrade headers.
    pub fn connect(
        url: &str,
        headers: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<Self, WsError> {
        let target = parse_target(url)?;
        let addr_str = if target.host.contains(':') {
            format!("[{}]:{}", target.host, target.port)
        } else {
            format!("{}:{}", target.host, target.port)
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
        let mut connected = None;
        for addr in std::iter::once(first_addr).chain(addrs) {
            match TcpStream::connect_timeout(&addr, timeout) {
                Ok(tcp) => {
                    connected = Some(tcp);
                    break;
                }
                Err(err) => last_err = Some(err),
            }
        }
        let tcp = connected.ok_or_else(|| {
            WsError::Connect(
                last_err
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "could not connect".to_string()),
            )
        })?;
        let _ = tcp.set_nodelay(true);
        let _ = tcp.set_read_timeout(Some(timeout));
        let _ = tcp.set_write_timeout(Some(timeout));

        let mut stream = if target.tls {
            let tls_config = tls_client_config()?;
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

        let mut req = format!(
            "GET {} HTTP/1.1\r\n\
             Host: {}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {}\r\n\
             Sec-WebSocket-Version: 13\r\n",
            target.request_target, target.host_header, ws_key
        );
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

        let (head, pending) = read_http_head(&mut stream)?;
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
            pending,
            pending_pos: 0,
            read_timeout: Some(timeout),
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
        if !peer.ip().is_loopback() {
            return Err(WsError::SchemeRefused(
                "accept_loopback only accepts loopback peers".to_string(),
            ));
        }
        let _ = stream.set_nodelay(true);
        let mut ws_stream = WsStream::Plain(stream);
        let (head, pending) = read_http_head(&mut ws_stream)?;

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
                pending,
                pending_pos: 0,
                read_timeout: None,
            },
            captured_headers,
        ))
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
    pub fn send_text(&mut self, text: String) -> Result<(), WsError> {
        self.write_frame(OP_TEXT, text.as_bytes())
    }

    /// Send a close frame cleanly.
    pub fn send_close(&mut self) -> Result<(), WsError> {
        let _ = self.write_frame(OP_CLOSE, &[]);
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
                    let _ = self.write_frame(OP_PONG, &payload);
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
        if len < 126 {
            header.push(mask_bit | (len as u8));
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
        while offset < buf.len() {
            if self.pending_pos < self.pending.len() {
                let avail = (self.pending.len() - self.pending_pos).min(buf.len() - offset);
                buf[offset..offset + avail]
                    .copy_from_slice(&self.pending[self.pending_pos..self.pending_pos + avail]);
                self.pending_pos += avail;
                offset += avail;
                continue;
            }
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
                    // Mid-frame: keep reading until the rest of the frame arrives.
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

    #[test]
    fn parses_wss_default_and_explicit_ports() {
        let target = parse_target("wss://api.openai.com/v1/realtime?model=gpt-realtime").unwrap();
        assert_eq!(
            target,
            ParsedTarget {
                tls: true,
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
        // RFC 6455 §1.3 test vector.
        assert_eq!(
            compute_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }
}
