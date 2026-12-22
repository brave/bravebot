// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The objects the platform holds and the interfaces it implements. Each object wraps the core's
//! own and hands it what the platform gives, so the rules of the client and the link are the
//! core's alone ([session-client.md]).
//!
//! [session-client.md]: https://github.com/brave/bravebot/blob/main/docs/specs/session-client.md

#![expect(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes each argument of an exported method across the boundary as an owned value"
)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use bravebot_session_client as core;
use bravebot_session_client::link;
use bravebot_session_client::pairing;

use crate::bridge::{Bridged, QueueTimer, client_options};
use crate::ffi::{
    Backoff, BindingError, ClientSettings, Failure, HostAddress, InstanceInfo, KeptOutcome,
    KeptSend, LinkState, MessageStatus, PairingDetails, PairingRecord, PinCheck, PlatformError,
    SendResult, ViewState, hash, unsupported,
};

mod drawer;
mod presenter;
pub use drawer::*;
pub use presenter::*;

/// A phone's link over the recorded session, for a debug build of the app: the link the real
/// connection is held by, which connects once the app is in the foreground, to a recording in
/// place of a host, with the recording's unasked lines played when the app says. Only a build with
/// the `replay` feature, which the client refuses to compile outside a debug build, has it, so a
/// release library holds no recording and has no way to show a session no host sent.
#[cfg(feature = "replay")]
#[derive(uniffi::Object)]
pub struct ReplayHost {
    host: core::replay::ReplayHost,
}

#[cfg(feature = "replay")]
#[uniffi::export]
impl ReplayHost {
    /// A link over the recorded session, which holds a connection once `foreground` is called on
    /// it. It is told to `listener`, and its waits run on `queue`, as a real link's do.
    #[uniffi::constructor]
    pub fn new(
        queue: Arc<dyn ReadQueue>,
        listener: Arc<dyn LinkListener>,
        settings: ClientSettings,
        backoff: Backoff,
    ) -> Result<Arc<Self>, BindingError> {
        let options = link_options(queue, listener, &settings, backoff);
        let host = core::replay::link(core::replay::ONE_TURN, options)
            .map_err(|bad| BindingError::Unsupported { detail: bad.0 })?;
        Ok(Arc::new(Self { host }))
    }

    pub fn link(&self) -> Arc<Link> {
        Arc::new(Link {
            link: self.host.link.clone(),
        })
    }

    /// Play the recording's next unasked lines, if the next step is one. Returns whether it
    /// played.
    pub fn advance(&self) -> bool {
        self.host.advance()
    }
}

/// What a link is made with: the client's options, the timer that runs its waits on the platform's
/// read queue, the backoff, and the listener told of each event.
fn link_options(
    queue: Arc<dyn ReadQueue>,
    listener: Arc<dyn LinkListener>,
    settings: &ClientSettings,
    backoff: Backoff,
) -> link::LinkOptions {
    let timer = Arc::new(QueueTimer::new(queue));
    let told = listener.clone();
    link::LinkOptions {
        client: client_options(settings, &timer, Some(listener)),
        timer,
        backoff: backoff.into(),
        on_event: Some(Arc::new(move |event| {
            told.on_event(LinkEvent::from_core(event));
        })),
    }
}

/// The platform's connection. `write_line` throws when the line was not written.
/// `close_connection` asks the connection to close and returns at once: it may be called from the
/// thread that reads, from inside `receive` or `transport_closed`, and for a connection that has
/// already ended, where it does nothing. It is not named `close`, which each generated class
/// already has for freeing the Rust object.
#[uniffi::export(with_foreign)]
pub trait Transport: Send + Sync {
    fn write_line(&self, line: String) -> Result<(), PlatformError>;
    fn close_connection(&self);
}

/// The platform's protected storage. Each call throws when the storage cannot keep or read what it
/// is asked for, and the core treats that as it treats any failure of the storage.
#[uniffi::export(with_foreign)]
pub trait Storage: Send + Sync {
    fn keep_pairing(&self, record: PairingRecord) -> Result<(), PlatformError>;
    fn pairing(&self) -> Result<Option<PairingRecord>, PlatformError>;
    fn keep_send(&self, send: KeptSend) -> Result<(), PlatformError>;
    fn forget_send(&self, message_id: String) -> Result<(), PlatformError>;
    fn kept_sends(&self) -> Result<Vec<KeptSend>, PlatformError>;
}

/// Opens a connection to the paired host for one attempt. The platform makes the connection and
/// its TLS handshake, asks `attempt.check_host` from its certificate check and ends the handshake
/// where it says no, then calls `attempt.connected` or `attempt.failed`.
#[uniffi::export(with_foreign)]
pub trait Connector: Send + Sync {
    fn connect(&self, address: HostAddress, attempt: Arc<Attempt>);
}

/// The serial queue the platform reads its connection on: a single coroutine dispatcher on
/// Android, a serial dispatch queue on iOS. Each request's deadline, and each of the link's waits,
/// is posted here when it is due, so it runs one at a time with the reads.
#[uniffi::export(with_foreign)]
pub trait ReadQueue: Send + Sync {
    fn post(&self, task: Arc<QueuedTask>);
}

/// Signs with the phone's key, returning the ECDSA signature in DER, or none.
#[uniffi::export(with_foreign)]
pub trait Signer: Send + Sync {
    fn sign(&self, message: Vec<u8>) -> Option<Vec<u8>>;
}

/// Told of each change of the link's state, each session joined or refused, and each kept send
/// looked up, one at a time and in order, and of the client's diagnostics, which carry no content.
#[uniffi::export(with_foreign)]
pub trait LinkListener: Send + Sync {
    fn on_event(&self, event: LinkEvent);
    fn on_diagnostic(&self, message: String);
}

/// Told of each view a session takes, in order.
#[uniffi::export(with_foreign)]
pub trait ViewListener: Send + Sync {
    fn on_view(&self, view: ViewState);
}

/// What the link tells the app.
#[derive(uniffi::Enum)]
pub enum LinkEvent {
    State {
        state: LinkState,
    },
    Joined {
        session: Arc<SessionHandle>,
    },
    JoinFailed {
        session: String,
        failure: Failure,
    },
    SessionGone {
        session: String,
    },
    KeptSend {
        send: KeptSend,
        outcome: KeptOutcome,
    },
}

impl LinkEvent {
    pub(crate) fn from_core(event: link::LinkEvent) -> Self {
        match event {
            link::LinkEvent::State(state) => LinkEvent::State {
                state: state.into(),
            },
            link::LinkEvent::Joined(session) => LinkEvent::Joined {
                session: SessionHandle::wrap(session),
            },
            link::LinkEvent::JoinFailed { session, error } => LinkEvent::JoinFailed {
                session,
                failure: error.into(),
            },
            link::LinkEvent::SessionGone(session) => LinkEvent::SessionGone { session },
            link::LinkEvent::KeptSend { send, outcome } => LinkEvent::KeptSend {
                send: send.into(),
                outcome: outcome.into(),
            },
        }
    }
}

/// A deadline or a wait, due now. The platform runs it on its read queue, once.
#[derive(uniffi::Object)]
pub struct QueuedTask {
    fire: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    cancelled: Arc<AtomicBool>,
}

impl QueuedTask {
    #[cfg(test)]
    pub(crate) fn new(fire: Box<dyn FnOnce() + Send>) -> Arc<Self> {
        Self::cancellable(fire, Arc::new(AtomicBool::new(false)))
    }

    /// A task that does nothing once `cancelled` is set, as a wait cancelled after it was posted.
    pub(crate) fn cancellable(
        fire: Box<dyn FnOnce() + Send>,
        cancelled: Arc<AtomicBool>,
    ) -> Arc<Self> {
        Arc::new(Self {
            fire: Mutex::new(Some(fire)),
            cancelled,
        })
    }
}

#[uniffi::export]
impl QueuedTask {
    /// Run the task. A second call does nothing, and nor does one after the wait was cancelled.
    pub fn run(&self) {
        let fire = self
            .fire
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(fire) = fire
            && !self.cancelled.load(Ordering::SeqCst)
        {
            fire();
        }
    }
}

/// Whether a host's certificate holds the pinned key.
type HostCheck = Box<dyn Fn(&[u8]) -> bool + Send + Sync>;

/// One attempt to connect, handed to the platform's connector.
#[derive(uniffi::Object)]
pub struct Attempt {
    inner: Mutex<Option<link::Attempt>>,
    check: HostCheck,
}

impl Attempt {
    pub(crate) fn wrap(attempt: link::Attempt) -> Arc<Self> {
        let check = Box::new(attempt.host_check());
        Arc::new(Self {
            inner: Mutex::new(Some(attempt)),
            check,
        })
    }

    fn take(&self) -> Option<link::Attempt> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

#[uniffi::export]
impl Attempt {
    /// Whether the host's certificate holds the pinned key.
    pub fn check_host(&self, certificate: Vec<u8>) -> bool {
        (self.check)(&certificate)
    }

    /// The handshake completed: the connection the platform passes what it reads to, or none for
    /// an attempt the link no longer wants or that already ended, whose transport is then closed.
    pub fn connected(&self, transport: Arc<dyn Transport>) -> Option<Arc<Connection>> {
        let Some(attempt) = self.take() else {
            crate::bridge::close_quietly(&*transport);
            return None;
        };
        let client = attempt.connected(Arc::new(Bridged(transport)))?;
        Some(Connection::wrap(client))
    }

    /// The attempt failed before its handshake completed, or the platform ended the handshake.
    pub fn failed(&self, detail: String) {
        if let Some(attempt) = self.take() {
            attempt.failed(&detail);
        }
    }
}

/// A connection's client: what the platform's read loop passes reads and the end to, and the
/// session operations on it.
#[derive(uniffi::Object)]
pub struct Connection {
    client: core::Client,
}

impl Connection {
    pub(crate) fn wrap(client: core::Client) -> Arc<Self> {
        Arc::new(Self { client })
    }
}

#[uniffi::export]
impl Connection {
    /// Bytes read from the connection, from the read queue.
    pub fn receive(&self, bytes: Vec<u8>) {
        self.client.receive(&bytes);
    }

    /// The connection ended, from the read queue.
    pub fn transport_closed(&self, detail: String) {
        self.client.transport_closed(&detail);
    }

    pub fn closed(&self) -> bool {
        self.client.closed()
    }

    /// Whether the host has served this connection.
    pub fn ready(&self) -> bool {
        self.client.ready()
    }

    pub fn sessions(&self) -> Vec<Arc<SessionHandle>> {
        self.client
            .sessions()
            .into_iter()
            .map(SessionHandle::wrap)
            .collect()
    }

    pub async fn instance(&self) -> Result<InstanceInfo, BindingError> {
        Ok(self.client.instance().await?.into())
    }

    pub async fn attach(&self, session: String) -> Result<Arc<SessionHandle>, BindingError> {
        Ok(SessionHandle::wrap(self.client.attach(&session).await?))
    }

    pub async fn create_session(
        &self,
        workspace: String,
    ) -> Result<Arc<SessionHandle>, BindingError> {
        Ok(SessionHandle::wrap(
            self.client.create_session(&workspace).await?,
        ))
    }
}

/// One session with a view. Every method addresses exactly this session.
#[derive(uniffi::Object)]
pub struct SessionHandle {
    session: core::Session,
}

impl SessionHandle {
    pub(crate) fn wrap(session: core::Session) -> Arc<Self> {
        Arc::new(Self { session })
    }
}

#[uniffi::export]
impl SessionHandle {
    pub fn id(&self) -> String {
        self.session.id().to_owned()
    }

    pub fn view(&self) -> Option<ViewState> {
        self.session.view().map(|view| ViewState::from(&*view))
    }

    /// The startup question the host sent, as its JSON, if one waits.
    pub fn startup_trust_json(&self) -> Option<String> {
        self.session.startup_trust().map(|value| value.to_string())
    }

    /// The paired devices the startup question names.
    pub fn devices(&self) -> Vec<String> {
        self.session.devices()
    }

    pub fn subscribe(&self, listener: Arc<dyn ViewListener>) -> u64 {
        self.session
            .subscribe(move |view| listener.on_view(ViewState::from(view)))
    }

    pub fn unsubscribe(&self, number: u64) {
        self.session.unsubscribe(number);
    }

    pub async fn answer_trust(
        &self,
        trusted: bool,
        devices: Vec<String>,
    ) -> Result<(), BindingError> {
        Ok(self.session.answer_trust(trusted, &devices).await?)
    }

    /// Approve or reject the approval on screen whose request is `request`.
    pub async fn decide(
        &self,
        request: u64,
        approve: bool,
        devices: Vec<String>,
    ) -> Result<(), BindingError> {
        let decision = if approve {
            core::Decision::Approve
        } else {
            core::Decision::Reject
        };
        Ok(self.session.decide(request, decision, &devices).await?)
    }

    /// Answer the question on screen whose request is `request`, with the answers as the JSON
    /// array the question asks for.
    pub async fn answer(&self, request: u64, answers_json: String) -> Result<(), BindingError> {
        let value: serde_json::Value = serde_json::from_str(&answers_json)
            .map_err(|_| unsupported("the answers are not JSON"))?;
        let answers = value
            .as_array()
            .ok_or_else(|| unsupported("the answers are not a JSON array"))?
            .iter()
            .map(core::AskAnswer::from_json)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(self.session.answer(request, &answers).await?)
    }

    /// Cancel the turn on screen. Some(true) where the host stopped it, Some(false) where it had
    /// already ended, none where the cancel named no turn.
    pub async fn cancel(&self, target: Option<u64>) -> Result<Option<bool>, BindingError> {
        Ok(self.session.cancel(target).await?.cancelled)
    }

    /// Close the session. Returns whether the view is detached. Not named `close`, which each
    /// generated class already has for freeing the Rust object.
    pub async fn close_session(&self) -> Result<bool, BindingError> {
        Ok(self.session.close().await?.view_detached)
    }

    pub async fn message_status(&self, message_id: String) -> Result<MessageStatus, BindingError> {
        Ok(self.session.message_status(&message_id).await?.into())
    }
}

/// The paired phone's connection to its host, over the life of the app.
#[derive(uniffi::Object)]
pub struct Link {
    link: link::Link,
}

#[uniffi::export]
impl Link {
    /// A link for the pairing `storage` keeps. It connects once the app is in the foreground.
    #[uniffi::constructor]
    pub fn new(
        connector: Arc<dyn Connector>,
        storage: Arc<dyn Storage>,
        queue: Arc<dyn ReadQueue>,
        listener: Arc<dyn LinkListener>,
        settings: ClientSettings,
        backoff: Backoff,
    ) -> Arc<Self> {
        let options = link_options(queue, listener, &settings, backoff);
        Arc::new(Self {
            link: link::Link::new(
                Arc::new(Bridged(connector)),
                Arc::new(Bridged(storage)),
                options,
            ),
        })
    }

    pub fn foreground(&self) {
        self.link.foreground();
    }

    pub fn background(&self) {
        self.link.background();
    }

    /// The person asked to try again.
    pub fn retry(&self) {
        self.link.retry();
    }

    pub fn state(&self) -> LinkState {
        self.link.state().into()
    }

    /// The connection open now.
    pub fn connection(&self) -> Option<Arc<Connection>> {
        self.link.client().map(Connection::wrap)
    }

    /// The run of the host the open connection serves.
    pub async fn instance(&self) -> Result<String, BindingError> {
        Ok(self.link.instance().await?)
    }

    /// Send `text` in `session`, kept through the storage before its line is written.
    pub async fn send(
        &self,
        session: Arc<SessionHandle>,
        text: String,
    ) -> Result<SendResult, BindingError> {
        Ok(self.link.send(&session.session, &text).await?.into())
    }

    /// Send a kept send again under its message id.
    pub async fn resend(
        &self,
        session: Arc<SessionHandle>,
        send: KeptSend,
    ) -> Result<SendResult, BindingError> {
        Ok(self
            .link
            .resend(&session.session, &send.into())
            .await?
            .into())
    }

    /// Drop a kept send the person discards.
    pub fn discard(&self, message_id: String) -> Result<(), BindingError> {
        Ok(self.link.discard(&message_id)?)
    }

    /// Look up the kept sends the link left to the app because it was joining their session.
    pub async fn look_up_kept(&self, session: Arc<SessionHandle>) {
        self.link.look_up_kept(&session.session).await;
    }
}

/// An invitation read from the link the host shows. Its secret stays inside.
#[derive(uniffi::Object)]
pub struct Invitation {
    invitation: pairing::Invitation,
}

#[uniffi::export]
impl Invitation {
    /// The hash of the host's key, the pin a pairing keeps.
    pub fn host(&self) -> Vec<u8> {
        self.invitation.host.to_vec()
    }

    pub fn addresses(&self) -> Vec<HostAddress> {
        self.invitation
            .addresses
            .iter()
            .copied()
            .map(HostAddress::from)
            .collect()
    }

    /// The same addresses as the person reads them, which an address of the host shows as.
    pub fn address_texts(&self) -> Vec<String> {
        self.invitation
            .addresses
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    /// The start of the host's key hash, as the host shows it for the person to compare: the first
    /// two groups of what the host prints after `host key`.
    pub fn key_start(&self) -> String {
        pairing::spoken(&self.invitation.host)
            .split(' ')
            .take(2)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Read the link the host shows as an invitation.
#[uniffi::export]
pub fn read_invitation(link: String) -> Result<Arc<Invitation>, BindingError> {
    Ok(Arc::new(Invitation {
        invitation: pairing::read_invitation(&link)?,
    }))
}

/// Compare the key in the host's certificate with the pin.
#[uniffi::export]
pub fn check_pin(certificate: Vec<u8>, pin: Vec<u8>) -> PinCheck {
    let Ok(pin) = hash(&pin) else {
        return PinCheck::Differs;
    };
    match pairing::check_pin(&certificate, &pin) {
        pairing::PinCheck::Matches => PinCheck::Matches,
        pairing::PinCheck::Differs => PinCheck::Differs,
        pairing::PinCheck::Unreadable => PinCheck::Unreadable,
    }
}

/// The hash the host names the key in `certificate` by.
#[uniffi::export]
pub fn key_hash(certificate: Vec<u8>) -> Option<Vec<u8>> {
    pairing::key_hash(&certificate).map(|hash| hash.to_vec())
}

/// The label the platform gives its TLS stack for the exporter value pairing needs.
#[uniffi::export]
pub fn exporter_label() -> String {
    String::from_utf8_lossy(pairing::EXPORTER_LABEL).into_owned()
}

/// The context the platform gives its TLS stack for the exporter value pairing needs.
#[uniffi::export]
pub fn exporter_context() -> Vec<u8> {
    pairing::EXPORTER_CONTEXT.to_vec()
}

/// The phone's self-signed certificate, built around the platform key's public point and signed
/// by `signer`.
#[uniffi::export]
pub fn phone_certificate(
    public_point: Vec<u8>,
    signer: Arc<dyn Signer>,
) -> Result<Vec<u8>, BindingError> {
    // UniFFI makes a throw in the platform's `sign` a panic, which is taken here as no signature.
    Ok(pairing::phone_certificate(&public_point, &|message| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            signer.sign(message.to_vec())
        }))
        .ok()
        .flatten()
    })?)
}

/// A pairing asked for, on a connection of its own: the code to show, the connection the
/// platform reads into, and the record once the host pairs the phone.
#[derive(uniffi::Object)]
pub struct PairingFlow {
    code: String,
    connection: Arc<Connection>,
    /// The host's answer, waited on in place, so a wait the caller gives up leaves it to the next.
    answer: Mutex<Option<PairedFuture>>,
    /// Whether a wait for the answer is under way, since only one wait can be woken.
    waiting: Arc<AtomicBool>,
}

/// Marks a wait for a pairing's answer under way until the wait ends or is given up.
struct Waiting(Arc<AtomicBool>);

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

type PairedFuture = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<pairing::PairingRecord, core::ClientError>> + Send>,
>;

#[uniffi::export]
impl PairingFlow {
    /// Ask to pair, as the first line of the connection `transport` writes to.
    #[uniffi::constructor]
    pub fn begin(
        invitation: Arc<Invitation>,
        details: PairingDetails,
        transport: Arc<dyn Transport>,
        storage: Arc<dyn Storage>,
        queue: Arc<dyn ReadQueue>,
        settings: ClientSettings,
    ) -> Result<Arc<Self>, BindingError> {
        let timer = Arc::new(QueueTimer::new(queue));
        let client = core::Client::new(
            Arc::new(Bridged(transport)),
            client_options(&settings, &timer, None),
        );
        let exporter: [u8; 32] = details
            .exporter
            .as_slice()
            .try_into()
            .map_err(|_| unsupported("the exporter value is 32 bytes"))?;
        let request = pairing::PairingRequest {
            invitation: &invitation.invitation,
            address: details.address.try_into()?,
            exporter,
            phone_certificate: &details.phone_certificate,
            host_certificate: &details.host_certificate,
            label: details.label.as_deref(),
            key_alias: &details.key_alias,
        };
        let pairing = client.begin_pairing(&request, Arc::new(Bridged(storage)))?;
        Ok(Arc::new(Self {
            code: pairing.code().to_owned(),
            connection: Connection::wrap(client),
            answer: Mutex::new(Some(Box::pin(pairing.paired()))),
            waiting: Arc::new(AtomicBool::new(false)),
        }))
    }

    /// The six digits the phone shows for the person to type on the host.
    pub fn code(&self) -> String {
        self.code.clone()
    }

    /// The connection the platform passes what it reads to.
    pub fn connection(&self) -> Arc<Connection> {
        self.connection.clone()
    }

    /// The record kept once the host answers that the phone is paired. One wait runs at a time,
    /// and a second while one is under way is refused. A wait the caller gives up leaves the answer
    /// to the next; once it has come, asking again is refused.
    pub async fn paired(&self) -> Result<PairingRecord, BindingError> {
        if self.waiting.swap(true, Ordering::SeqCst) {
            return Err(unsupported(
                "a wait for the pairing's answer is already under way",
            ));
        }
        let _waiting = Waiting(self.waiting.clone());
        let answered = std::future::poll_fn(|context| {
            let mut answer = self.answer.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(future) = answer.as_mut() else {
                return std::task::Poll::Ready(Err(unsupported(
                    "the pairing was already answered",
                )));
            };
            let polled = future.as_mut().poll(context);
            if polled.is_ready() {
                *answer = None;
            }
            polled.map(|result| result.map_err(BindingError::from))
        })
        .await?;
        Ok(answered.into())
    }
}
