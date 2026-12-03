// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! A device's side of a connection, for tests.
//!
//! It makes a key and a certificate as a phone does, pins the host's key as an invitation tells it
//! to, and speaks lines over TLS 1.3. Nothing in the host's own code uses it: it is built only for
//! the tests of this crate and of the host, behind the `testing` feature.

use crate::identity::{Identity, KeyHash, hex, public_key_hash};
use crate::invitation::parse_link;
use crate::pairing::{self, Secret};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{ClientSessionMemoryCache, Resumption};
use rustls::crypto::{WebPkiSupportedAlgorithms, ring as provider};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, Error, HandshakeKind, ProtocolVersion,
    SignatureScheme, StreamOwned,
};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long a test waits on a read or a write before it calls the connection stuck.
const PATIENCE: Duration = Duration::from_secs(5);

/// Whether the host's certificate is the one the phone accepts.
type HostCheck = Arc<dyn Fn(&[u8]) -> bool + Send + Sync>;

/// Accepts the host whose key hashes to `pin` and no other, or the host `check` accepts.
struct Pinned {
    pin: KeyHash,
    /// A check that decides in place of the pin, as a phone app's core decides it.
    check: Option<HostCheck>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl std::fmt::Debug for Pinned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pinned({})", hex(&self.pin))
    }
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let accepted = match &self.check {
            Some(check) => check(end_entity.as_ref()),
            None => public_key_hash(end_entity.as_ref()) == Some(self.pin),
        };
        if accepted {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(Error::InvalidCertificate(
                rustls::CertificateError::ApplicationVerificationFailure,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::PeerIncompatible(
            rustls::PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}

/// A phone: a key, and the sessions it has kept.
pub struct Phone {
    identity: Identity,
    sessions: Arc<ClientSessionMemoryCache>,
    /// The configuration of the last connection, kept because a client offers a session it kept only
    /// under the configuration that kept it.
    configs: Mutex<HashMap<(KeyHash, bool), Arc<ClientConfig>>>,
}

/// The socket of a connection, which writes whole buffers unless it was told to write a byte at a
/// time with a pause after each, as a program that is trying to hold a connection open does.
struct Wire {
    tcp: TcpStream,
    pause: Option<Duration>,
}

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.tcp.read(buffer)
    }
}

impl Write for Wire {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let Some(pause) = self.pause else {
            return self.tcp.write(buffer);
        };
        for byte in buffer {
            self.tcp.write_all(&[*byte])?;
            self.tcp.flush()?;
            std::thread::sleep(pause);
        }
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

/// One connection of a phone, after its handshake.
pub struct Connection {
    stream: BufReader<StreamOwned<ClientConnection, Wire>>,
    key: KeyHash,
    /// What has come of a line that has not ended, kept across a read that waited its time.
    pending: Vec<u8>,
}

impl Phone {
    pub fn new() -> io::Result<Self> {
        Ok(Self::with_identity(
            Identity::generate("a-phone").map_err(io::Error::other)?,
        ))
    }

    /// A phone that shows `identity`'s certificate, which a test may have built with another
    /// encoder, such as the one a phone app's core builds around a key its platform holds.
    pub fn with_identity(identity: Identity) -> Self {
        Self {
            identity,
            sessions: Arc::new(ClientSessionMemoryCache::new(8)),
            configs: Mutex::new(HashMap::new()),
        }
    }

    /// The certificate this phone shows when it connects.
    pub fn certificate(&self) -> &[u8] {
        self.identity.certificate()
    }

    /// The hash the host names this phone by.
    pub fn key_hash(&self) -> KeyHash {
        self.identity.key_hash()
    }

    /// Connect to `address`, accepting only a host whose key hashes to `pin`, and showing this
    /// phone's certificate. Fails where the handshake does, which includes a host key that is not
    /// the pinned one. A phone the host will refuse still gets here: TLS 1.3 tells a client its
    /// certificate was refused after the client has finished.
    pub fn connect(&self, address: SocketAddr, pin: KeyHash) -> io::Result<Connection> {
        self.connect_as(address, pin, true)
    }

    /// As [`Phone::connect`], showing no certificate.
    pub fn connect_without_certificate(
        &self,
        address: SocketAddr,
        pin: KeyHash,
    ) -> io::Result<Connection> {
        self.connect_as(address, pin, false)
    }

    /// The configuration for connections that pin `pin` and show a certificate or not.
    fn config(&self, pin: KeyHash, certificate: bool) -> io::Result<Arc<ClientConfig>> {
        let mut configs = self
            .configs
            .lock()
            .map_err(|_| io::Error::other("the phone's configurations cannot be read"))?;
        if let Some(config) = configs.get(&(pin, certificate)) {
            return Ok(Arc::clone(config));
        }
        let crypto = Arc::new(provider::default_provider());
        let builder = ClientConfig::builder_with_provider(Arc::clone(&crypto))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(io::Error::other)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Pinned {
                pin,
                check: None,
                algorithms: crypto.signature_verification_algorithms,
            }));
        let mut config = if certificate {
            builder
                .with_client_auth_cert(
                    vec![CertificateDer::from(self.identity.certificate().to_vec())],
                    PrivateKeyDer::from(PrivatePkcs8KeyDer::from(
                        self.identity.private_key().to_vec(),
                    )),
                )
                .map_err(io::Error::other)?
        } else {
            builder.with_no_client_auth()
        };
        config.resumption = Resumption::store(self.sessions.clone());
        let config = Arc::new(config);
        configs.insert((pin, certificate), Arc::clone(&config));
        Ok(config)
    }

    /// As [`Phone::connect`], with `check` deciding whether the host's certificate is accepted, as a
    /// phone app's core decides it, in place of the pin.
    pub fn connect_checked(&self, address: SocketAddr, check: HostCheck) -> io::Result<Connection> {
        let crypto = Arc::new(provider::default_provider());
        let config = ClientConfig::builder_with_provider(Arc::clone(&crypto))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(io::Error::other)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Pinned {
                pin: [0; 32],
                check: Some(check),
                algorithms: crypto.signature_verification_algorithms,
            }))
            .with_client_auth_cert(
                vec![CertificateDer::from(self.identity.certificate().to_vec())],
                PrivateKeyDer::from(PrivatePkcs8KeyDer::from(
                    self.identity.private_key().to_vec(),
                )),
            )
            .map_err(io::Error::other)?;
        self.handshake(address, Arc::new(config))
    }

    fn connect_as(
        &self,
        address: SocketAddr,
        pin: KeyHash,
        certificate: bool,
    ) -> io::Result<Connection> {
        let config = self.config(pin, certificate)?;
        self.handshake(address, config)
    }

    fn handshake(&self, address: SocketAddr, config: Arc<ClientConfig>) -> io::Result<Connection> {
        let mut tcp = TcpStream::connect_timeout(&address, PATIENCE)?;
        tcp.set_read_timeout(Some(PATIENCE))?;
        tcp.set_write_timeout(Some(PATIENCE))?;
        let name = ServerName::try_from("bravebot-host").map_err(io::Error::other)?;
        let mut connection = ClientConnection::new(config, name).map_err(io::Error::other)?;
        while connection.is_handshaking() {
            connection.complete_io(&mut tcp)?;
        }
        Ok(Connection {
            stream: BufReader::new(StreamOwned::new(connection, Wire { tcp, pause: None })),
            key: self.identity.key_hash(),
            pending: Vec::new(),
        })
    }
}

impl Connection {
    /// The connection's socket, to shut down from another thread while one reads it.
    pub fn socket(&self) -> io::Result<TcpStream> {
        self.stream.get_ref().sock.tcp.try_clone()
    }

    /// Send one line.
    pub fn send(&mut self, line: &str) -> io::Result<()> {
        let stream = self.stream.get_mut();
        writeln!(stream, "{line}")?;
        stream.flush()
    }

    /// Ask to pair with the secret of an invitation, as a phone does after it scans one: send the
    /// proof for this connection and this phone's key, and say what the phone calls itself. Returns
    /// the code the phone shows for the person to type on the host. The host answers on this
    /// connection once the person has typed it.
    pub fn begin_pairing(&mut self, secret: &Secret, label: Option<&str>) -> io::Result<String> {
        let exporter = self.exporter(pairing::EXPORTER_LABEL, Some(pairing::EXPORTER_CONTEXT))?;
        let proof = pairing::proof(secret, &exporter, &self.key);
        self.send_proof(&proof, label)?;
        Ok(pairing::confirmation_code(secret, &exporter, &self.key))
    }

    /// Send `proof` as the proof of the secret, whatever it is made of, for a test of one that is
    /// not this connection's.
    pub fn send_proof(&mut self, proof: &[u8], label: Option<&str>) -> io::Result<()> {
        let mut params = serde_json::json!({"proof": hex(proof)});
        if let Some(label) = label {
            params["label"] = serde_json::Value::String(label.to_string());
        }
        let line = serde_json::json!({"id": 1, "method": pairing::BEGIN, "params": params});
        self.send(&line.to_string())
    }

    /// Send one line a byte at a time with `pause` after each byte, so it takes the host longer to
    /// read than it may be given, and returns when the line is sent or the host ended the connection.
    pub fn send_slowly(&mut self, line: &str, pause: Duration) -> io::Result<()> {
        self.stream.get_mut().sock.pause = Some(pause);
        let sent = self.send(line);
        self.stream.get_mut().sock.pause = None;
        sent
    }

    /// Send these bytes as they are.
    pub fn send_bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        let stream = self.stream.get_mut();
        stream.write_all(bytes)?;
        stream.flush()
    }

    /// The next line, `Ok(None)` once the host has ended the connection by any means, and an error
    /// where nothing came in the time a test waits, which is a connection that is still open. What
    /// came of a line before such an error is kept for the next call.
    pub fn receive(&mut self) -> io::Result<Option<String>> {
        match self.stream.read_until(b'\n', &mut self.pending) {
            Ok(_) if self.pending.last() == Some(&b'\n') => {
                self.pending.pop();
                let line = std::mem::take(&mut self.pending);
                Ok(Some(String::from_utf8_lossy(&line).into_owned()))
            }
            // The end of the stream, with or without part of a line before it.
            Ok(_) => Ok(None),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::BrokenPipe
                ) =>
            {
                Ok(None)
            }
            // An alert from the host, such as a certificate it required, is the host ending it.
            Err(error)
                if error
                    .get_ref()
                    .is_some_and(|inner| inner.downcast_ref::<Error>().is_some()) =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// As [`Connection::receive`], waiting `patience` and not the usual time.
    /// A socket that was shut down refuses a timeout on some systems, macOS among them; it is read
    /// anyway, and the read finds the end of the stream.
    pub fn receive_within(&mut self, patience: Duration) -> io::Result<Option<String>> {
        let tcp = &self.stream.get_ref().sock.tcp;
        let timed = tcp.set_read_timeout(Some(patience)).is_ok();
        let heard = self.receive();
        if timed {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a socket that closed during the read refuses the timeout, and its next read finds the end"
            )]
            let _ = self
                .stream
                .get_ref()
                .sock
                .tcp
                .set_read_timeout(Some(PATIENCE));
        }
        heard
    }

    /// Whether the host has ended this connection, found by reading what it would send.
    pub fn ended(&mut self) -> bool {
        matches!(self.receive(), Ok(None))
    }

    /// The value both ends compute from this connection's keys, for `label` and `context`.
    pub fn exporter(&self, label: &[u8], context: Option<&[u8]>) -> io::Result<[u8; 32]> {
        let mut out = [0u8; 32];
        self.stream
            .get_ref()
            .conn
            .export_keying_material(&mut out, label, context)
            .map_err(io::Error::other)?;
        Ok(out)
    }

    /// The certificate the host showed on this connection, as a phone's TLS stack hands it on.
    pub fn host_certificate(&self) -> Option<Vec<u8>> {
        self.stream
            .get_ref()
            .conn
            .peer_certificates()
            .and_then(|certificates| certificates.first())
            .map(|certificate| certificate.as_ref().to_vec())
    }

    /// Whether this connection's handshake was a full one and not a resumed session.
    pub fn was_a_full_handshake(&self) -> bool {
        self.stream.get_ref().conn.handshake_kind() == Some(HandshakeKind::Full)
    }

    pub fn protocol(&self) -> Option<ProtocolVersion> {
        self.stream.get_ref().conn.protocol_version()
    }
}

/// How long a command-line phone waits for the person to type its code on the host: a window lasts
/// two minutes, and this is a little longer so that the host's own end of it is what ends the wait.
const FOR_THE_CODE: Duration = Duration::from_secs(130);

/// How long a command-line phone waits for more of an answer after the last line it sent, once its
/// input has ended.
const FOR_MORE_OF_AN_ANSWER: Duration = Duration::from_millis(500);

/// How long a command-line phone waits on the host at a time before it looks at its input again.
const TICK: Duration = Duration::from_millis(50);

/// The one argument a command-line phone takes: the invitation's link.
pub fn link_from_arguments(
    mut arguments: impl Iterator<Item = std::ffi::OsString>,
) -> Result<String, String> {
    const USAGE: &str = "usage: phone LINK, where LINK is the link the host shows after `pair`";
    let (Some(link), None) = (arguments.next(), arguments.next()) else {
        return Err(USAGE.to_string());
    };
    link.into_string()
        .map_err(|_| "the link is not text".to_string())
}

/// A phone at a terminal: pairs with the invitation in `link`, writes the code it shows for the
/// person to type on the host, and once the host has paired it sends each line of `input` and writes
/// what comes back. It is for trying the host by hand and in tests, with a person's own hands where a
/// phone's would be.
pub fn pair_and_talk(
    link: &str,
    input: impl BufRead + Send + 'static,
    output: &mut impl Write,
) -> io::Result<()> {
    let invitation = parse_link(link).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "that is not a link a host writes",
        )
    })?;
    let phone = Phone::new()?;
    let mut failure = None;
    let mut connected = None;
    for address in &invitation.addresses {
        match phone.connect(*address, invitation.host) {
            Ok(connection) => {
                connected = Some(connection);
                break;
            }
            Err(error) => failure = Some(error),
        }
    }
    let mut connection = connected
        .ok_or_else(|| failure.unwrap_or_else(|| io::Error::from(io::ErrorKind::NotConnected)))?;
    let code = connection.begin_pairing(&invitation.secret, Some("command-line phone"))?;
    writeln!(
        output,
        "code: {code}  (when the host says a phone is asking, type `confirm {code}` on it)"
    )?;
    output.flush()?;
    match connection.receive_within(FOR_THE_CODE)? {
        Some(line) => writeln!(output, "paired: {line}")?,
        None => {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the host ended the pairing",
            ));
        }
    }
    talk(&mut connection, input, output)
}

/// What a command-line phone does once it is paired: send each line of `input`, one at a time with
/// what the host sends read between them, write each line the host sends after `host:`, and answer
/// each heartbeat with a blank line without writing it. The input is read on a thread of its own, so
/// a person who types nothing for a while does not stop the phone answering. Ends when the host ends
/// the connection, or when the input has ended and nothing has come for a moment after the last line
/// sent. An input that cannot be read ends the sending in the same way, and then the phone stops with
/// the error.
fn talk(
    connection: &mut Connection,
    input: impl BufRead + Send + 'static,
    output: &mut impl Write,
) -> io::Result<()> {
    let (typed, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in input.lines() {
            let failed = line.is_err();
            if typed.send(line).is_err() || failed {
                break;
            }
        }
    });
    let mut input_ended = false;
    let mut input_failed = None;
    let mut last = std::time::Instant::now();
    // Whether a line was sent and nothing has come since. The next line waits until something comes
    // or the host is quiet for a moment, so the phone reads between the lines it sends and neither end
    // fills the other's socket while it is not reading.
    let mut waiting = false;
    loop {
        let quiet = match connection.receive_within(TICK) {
            Ok(Some(line)) if line == crate::server::HEARTBEAT => {
                connection.send("")?;
                false
            }
            Ok(Some(line)) => {
                writeln!(output, "host: {line}")?;
                output.flush()?;
                last = std::time::Instant::now();
                waiting = false;
                false
            }
            Ok(None) => {
                writeln!(output, "the host ended the connection")?;
                return Ok(());
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                true
            }
            Err(error) => return Err(error),
        };
        if quiet {
            waiting = false;
        }
        while !input_ended && !waiting {
            match lines.try_recv() {
                Ok(Err(error)) => {
                    input_failed = Some(error);
                    input_ended = true;
                }
                Ok(Ok(line)) => {
                    if !line.trim().is_empty() {
                        connection.send(&line)?;
                        last = std::time::Instant::now();
                        waiting = true;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => input_ended = true,
            }
        }
        if input_ended && last.elapsed() >= FOR_MORE_OF_AN_ANSWER {
            return input_failed.map_or(Ok(()), Err);
        }
    }
}
