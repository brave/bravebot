//! WebSocket client over `bravebot-net`'s TLS and socket handling.
//!
//! Keeps all outbound network connections inside `bravebot-net` rather than letting another crate
//! open sockets or bring its own TLS stack. Plain `ws://` is permitted only for loopback hosts
//! (`127.0.0.1`, `localhost`, `[::1]`) so local voice gateways and tests work without opening
//! cleartext connections to remote hosts.

use rustls::pki_types::ServerName;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;
use tungstenite::Message;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::header::{HeaderName, HeaderValue};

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

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err(WsError::InvalidUrl("missing host".to_string()));
    }
    if authority.contains('@') {
        return Err(WsError::InvalidUrl(
            "userinfo is not permitted in WebSocket URLs".to_string(),
        ));
    }

    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_bracket.split_once(']') else {
            return Err(WsError::InvalidUrl("unclosed IPv6 host".to_string()));
        };
        let port = if let Some(port_str) = tail.strip_prefix(':') {
            port_str
                .parse::<u16>()
                .map_err(|_| WsError::InvalidUrl("invalid port".to_string()))?
        } else if tail.is_empty() {
            if tls { 443 } else { 80 }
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
        (authority.to_string(), if tls { 443 } else { 80 })
    };

    if host.is_empty() {
        return Err(WsError::InvalidUrl("empty host".to_string()));
    }
    if !tls && !is_loopback_host(&host) {
        return Err(WsError::SchemeRefused(
            "ws:// is permitted only for loopback hosts; use wss://".to_string(),
        ));
    }

    Ok(ParsedTarget { tls, host, port })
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

/// An active blocking WebSocket connection.
pub struct WebSocket {
    inner: tungstenite::WebSocket<WsStream>,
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

        let stream = if target.tls {
            let tls_config = tls_client_config()?;
            let server_name = ServerName::try_from(target.host.clone())
                .map_err(|err| WsError::Tls(err.to_string()))?;
            let conn = rustls::ClientConnection::new(tls_config, server_name)
                .map_err(|err| WsError::Tls(err.to_string()))?;
            WsStream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp)))
        } else {
            WsStream::Plain(tcp)
        };

        let mut request = url
            .into_client_request()
            .map_err(|err| WsError::InvalidUrl(err.to_string()))?;
        for (name, value) in headers {
            let header_name = HeaderName::from_bytes(name.as_bytes())
                .map_err(|err| WsError::Handshake(err.to_string()))?;
            let header_val =
                HeaderValue::from_str(value).map_err(|err| WsError::Handshake(err.to_string()))?;
            request.headers_mut().insert(header_name, header_val);
        }

        let (inner, _response) = tungstenite::client(request, stream)
            .map_err(|err| WsError::Handshake(err.to_string()))?;
        Ok(Self { inner })
    }

    /// Accept a plain WebSocket server handshake on a loopback TCP stream.
    ///
    /// Used by integration tests to exercise the full RFC 6455 wire protocol against a local
    /// stand-in server without adding a second WebSocket dependency to caller crates.
    #[allow(
        clippy::result_large_err,
        reason = "tungstenite::accept_hdr requires returning tungstenite::handshake::server::ErrorResponse"
    )]
    pub fn accept_loopback(stream: TcpStream) -> Result<(Self, Vec<(String, String)>), WsError> {
        let peer = stream
            .peer_addr()
            .map_err(|err| WsError::Io(err.to_string()))?;
        if !peer.ip().is_loopback() {
            return Err(WsError::SchemeRefused(
                "accept_loopback only accepts loopback peers".to_string(),
            ));
        }
        let mut captured_headers = Vec::new();
        let inner = tungstenite::accept_hdr(
            WsStream::Plain(stream),
            |req: &tungstenite::handshake::server::Request,
             resp: tungstenite::handshake::server::Response| {
                for (name, value) in req.headers() {
                    if let Ok(val) = value.to_str() {
                        captured_headers
                            .push((name.as_str().to_ascii_lowercase(), val.to_string()));
                    }
                }
                Ok(resp)
            },
        )
        .map_err(|err| WsError::Handshake(err.to_string()))?;
        Ok((Self { inner }, captured_headers))
    }

    /// Set the read timeout on the underlying socket so polling can yield cleanly.
    pub fn set_read_timeout(&mut self, timeout: Option<Duration>) -> Result<(), WsError> {
        self.inner
            .get_ref()
            .set_read_timeout(timeout)
            .map_err(|err| WsError::Io(err.to_string()))
    }

    /// Set the write timeout on the underlying socket.
    pub fn set_write_timeout(&mut self, timeout: Option<Duration>) -> Result<(), WsError> {
        self.inner
            .get_ref()
            .set_write_timeout(timeout)
            .map_err(|err| WsError::Io(err.to_string()))
    }

    /// Send a UTF-8 text frame.
    pub fn send_text(&mut self, text: String) -> Result<(), WsError> {
        self.inner
            .send(Message::Text(text.into()))
            .map_err(|err| WsError::Io(err.to_string()))
    }

    /// Send a close frame cleanly.
    pub fn send_close(&mut self) -> Result<(), WsError> {
        let _ = self.inner.close(None);
        Ok(())
    }

    /// Read the next message, returning `Ok(None)` if the read timed out (`WouldBlock`/`TimedOut`).
    pub fn read(&mut self) -> Result<Option<WsMessage>, WsError> {
        loop {
            match self.inner.read() {
                Ok(Message::Text(text)) => return Ok(Some(WsMessage::Text(text.to_string()))),
                Ok(Message::Binary(bytes)) => return Ok(Some(WsMessage::Binary(bytes.to_vec()))),
                Ok(Message::Ping(payload)) => {
                    let _ = self.inner.send(Message::Pong(payload));
                }
                Ok(Message::Pong(_)) | Ok(Message::Frame(_)) => {}
                Ok(Message::Close(_)) => return Ok(Some(WsMessage::Close)),
                Err(tungstenite::Error::Io(err))
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(None);
                }
                Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                    return Ok(Some(WsMessage::Close));
                }
                Err(err) => return Err(WsError::Io(err.to_string())),
            }
        }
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
            }
        );

        let custom = parse_target("wss://example.com:8443/ws").unwrap();
        assert_eq!(custom.port, 8443);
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
}
