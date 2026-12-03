// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The paired phone's connection to its host over time: held only while the app is in the
//! foreground, made again when the app returns or after a connection ends, and told apart by when
//! it ended, since the host gives no reason when it closes one.
//!
//! The platform opens each connection through a [`Connector`]; the link decides when, and what an
//! ended connection means. It keeps each send through the platform's [`Storage`] before the send's
//! line is written, and once a connection is served it joins again the sessions the last one held
//! and looks up each kept send it can.

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

use bravebot_listener::identity::KeyHash;

use crate::client::{
    Client, InstanceInfo, MessageStatus, Options, SendResult, Session, Timer, Transport,
};
use crate::error::{ClientError, Outcome};
use crate::pairing::{self, KeptSend, PinCheck, Storage};

/// Opens a connection to the paired host. The platform makes the connection and its TLS handshake,
/// showing the phone's certificate. From its check of the host's certificate it asks
/// [`Attempt::check_host`], and ends the handshake where that says no. It then calls
/// [`Attempt::connected`] with the connection's transport, or [`Attempt::failed`]. An attempt
/// dropped without either is taken as failed.
pub trait Connector: Send + Sync {
    fn connect(&self, address: SocketAddr, attempt: Attempt);
}

/// How long the link waits before it tries again after a connection fails or ends, and how long
/// refusals in a row may last before it says the host may have restarted or revoked the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    /// The wait after the first failure. Each failure in a row doubles it.
    pub first: Duration,
    /// The longest wait.
    pub cap: Duration,
    /// The time spent waiting through refusals in a row past which the link says so.
    pub bound: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            first: Duration::from_secs(1),
            cap: Duration::from_secs(30),
            bound: Duration::from_secs(60),
        }
    }
}

/// Why the link does not try again on its own. It tries once more when the person asks or when the
/// app returns to the foreground.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAccepted {
    /// The host's key is not the pinned one, as it is after the paired host restarted with a new
    /// key, or where another program holds its port.
    NotThePairedHost,
    /// The host closed the connection after its handshake and before it sent `agent.ready`, as it
    /// does a revoked device.
    NoLongerAccepted,
}

/// Where the link is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    /// There is no pairing kept, or it could not be read.
    NotPaired,
    /// The app is not in the foreground, so no connection is held.
    Background,
    Connecting,
    /// A connection is open. [`Link::client`] is its client.
    Connected,
    /// The last attempt failed before its handshake, or a served connection ended, and the link
    /// tries again after `after`. `past_bound` says refusals have lasted past the bound, so the
    /// host may have restarted or revoked this phone.
    Waiting {
        after: Duration,
        past_bound: bool,
    },
    NotAccepted(NotAccepted),
}

/// Why a kept send was not settled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsettled {
    /// The host is another run than the one the send went to, so nothing can be learned of it. Its
    /// record is dropped.
    HostRestarted,
    /// Its session could not be joined, and the host answers a lookup only for a session the
    /// connection is attached to. Its record is kept.
    SessionNotJoined,
    /// The lookup failed. Its record is kept.
    LookupFailed(String),
}

/// What the link learned of a kept send once a connection was served.
#[derive(Debug, Clone, PartialEq)]
pub enum KeptOutcome {
    /// The host's answer to the lookup. A send it accepted or refused has its record dropped. One
    /// it did not receive keeps its record, and may be sent again once with [`Link::resend`].
    Looked(MessageStatus),
    Unknown(Unsettled),
}

/// What the link tells the app.
#[derive(Clone)]
pub enum LinkEvent {
    State(LinkState),
    /// A session the last connection held, or a kept send's session, joined on this one. An app
    /// that joins such a session itself while the link joins it is refused by the client as
    /// already holding it, and takes the session from this event.
    Joined(Session),
    /// A session could not be joined: the host refused to let this connection join it, or the join
    /// failed. It is not tried again on the link's own.
    JoinFailed {
        session: String,
        error: ClientError,
    },
    /// The host no longer holds a session the last connection held, or a kept send's session.
    SessionGone(String),
    KeptSend {
        send: KeptSend,
        outcome: KeptOutcome,
    },
}

type EventHook = Arc<dyn Fn(LinkEvent) + Send + Sync>;
type Cancel = Box<dyn FnOnce() + Send>;

pub struct LinkOptions {
    /// What each connection's client is made with. Its `on_closed` and `on_ready` hooks are called
    /// after the link's own.
    pub client: Options,
    /// Runs the waits between attempts.
    pub timer: Arc<dyn Timer>,
    pub backoff: Backoff,
    /// Told of each change of state, each session joined or refused, and each kept send looked up,
    /// one at a time and in the order they happened. It may be called from any thread.
    pub on_event: Option<EventHook>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Run a callback the link does not own, and say whether it returned rather than panicked.
fn isolated(callback: impl FnOnce()) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback)).is_ok()
}

struct Inner {
    foreground: bool,
    state: LinkState,
    /// The number of the latest attempt, and whether it has not yet ended.
    attempt: u64,
    in_flight: bool,
    /// The connection open now, with the number of the attempt that made it.
    client: Option<(u64, Client)>,
    /// The run of the host this connection serves, once it is known.
    instance: Option<String>,
    /// The sessions the last connection held, joined again once the next is served. Each leaves
    /// the list once it is joined, refused or gone, so a join is not tried twice.
    rejoin: Vec<String>,
    /// The sessions whose join failed, which the link does not join again on its own. One leaves
    /// the list once a connection holds it again, as after the person joins it.
    refused: Vec<String>,
    /// The kept sends left to the app because it was joining their session itself, with the
    /// number of the connection they were left on, for [`Link::look_up_kept`].
    left_to_app: Vec<(u64, KeptSend)>,
    /// The wait for the next attempt, numbered so a wait that was cancelled does nothing.
    retry: Option<(u64, Cancel)>,
    retries: u64,
    /// The time spent waiting through failures in a row, and the next wait.
    waited: Duration,
    next_wait: Duration,
    /// The run of failures a connection ended when the host said which run it is, put back if the
    /// client ends that connection itself before the link has taken up its sessions and sends.
    ended_run: Option<(u64, Duration, Duration)>,
    /// What the app is to be told, in the order it happened.
    outbox: std::collections::VecDeque<LinkEvent>,
    /// Whether a thread is telling the app now. One that finds it set leaves its events in the
    /// outbox for that thread, so the app is told in order, one event at a time.
    delivering: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    connector: Arc<dyn Connector>,
    storage: Arc<dyn Storage>,
    options: LinkOptions,
}

/// What the link does once it has let go of its state, in this order.
#[derive(Default)]
struct Acts {
    cancel: Vec<Cancel>,
    close: Vec<Client>,
    close_transport: Vec<Arc<dyn Transport>>,
    connect: Option<(SocketAddr, Attempt)>,
    schedule: Option<(u64, Duration)>,
    settle: Option<(u64, Client)>,
}

/// The phone's connection to its paired host, over the life of the app.
#[derive(Clone)]
pub struct Link {
    shared: Arc<Shared>,
}

/// One attempt to connect, handed to the [`Connector`].
pub struct Attempt {
    link: Weak<Shared>,
    number: u64,
    pin: KeyHash,
    mismatch: Arc<AtomicBool>,
    done: bool,
}

impl Attempt {
    /// Whether the host's certificate holds the pinned key. The platform ends the handshake where
    /// it does not, and the link does not try again on its own.
    pub fn check_host(&self, certificate: &[u8]) -> bool {
        (self.host_check())(certificate)
    }

    /// [`Attempt::check_host`] as a function the platform's certificate check can hold.
    pub fn host_check(&self) -> impl Fn(&[u8]) -> bool + Send + Sync + 'static {
        let (pin, mismatch) = (self.pin, self.mismatch.clone());
        move |certificate| {
            let matches = pairing::check_pin(certificate, &pin) == PinCheck::Matches;
            if !matches {
                mismatch.store(true, Ordering::SeqCst);
            }
            matches
        }
    }

    /// The handshake completed. Returns the client the platform passes what it reads to, or
    /// `None` for an attempt the link no longer wants, or of a link that is gone, whose transport
    /// the link has closed.
    pub fn connected(mut self, transport: Arc<dyn Transport>) -> Option<Client> {
        self.done = true;
        let Some(link) = self.link.upgrade() else {
            transport.close();
            return None;
        };
        link.connected(self.number, transport)
    }

    /// The connection failed before its handshake completed, or the platform ended the handshake
    /// because the host's key was not the pinned one.
    pub fn failed(mut self, detail: &str) {
        self.done = true;
        if let Some(link) = self.link.upgrade() {
            link.failed(self.number, self.mismatch.load(Ordering::SeqCst), detail);
        }
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if !self.done
            && let Some(link) = self.link.upgrade()
        {
            link.failed(
                self.number,
                self.mismatch.load(Ordering::SeqCst),
                "the platform ended the attempt without saying how",
            );
        }
    }
}

impl Link {
    /// A link for the pairing `storage` keeps. It connects once the app says it is in the
    /// foreground.
    pub fn new(
        connector: Arc<dyn Connector>,
        storage: Arc<dyn Storage>,
        options: LinkOptions,
    ) -> Self {
        let first = options.backoff.first;
        Self {
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner {
                    foreground: false,
                    state: LinkState::Background,
                    attempt: 0,
                    in_flight: false,
                    client: None,
                    instance: None,
                    rejoin: Vec::new(),
                    refused: Vec::new(),
                    left_to_app: Vec::new(),
                    retry: None,
                    retries: 0,
                    waited: Duration::ZERO,
                    next_wait: first,
                    ended_run: None,
                    outbox: std::collections::VecDeque::new(),
                    delivering: false,
                }),
                connector,
                storage,
                options,
            }),
        }
    }

    pub fn state(&self) -> LinkState {
        lock(&self.shared.inner).state
    }

    /// The client of the connection open now.
    pub fn client(&self) -> Option<Client> {
        lock(&self.shared.inner)
            .client
            .as_ref()
            .map(|(_, client)| client.clone())
    }

    /// The app is in the foreground: connect, unless a connection is open or being made. A link
    /// that stopped trying, or is waiting, tries now.
    pub fn foreground(&self) {
        lock(&self.shared.inner).foreground = true;
        self.shared.try_connect();
    }

    /// The app left the foreground: close the connection, so the host refuses a question that no
    /// other client can answer rather than leave it waiting, and stop trying.
    pub fn background(&self) {
        let mut acts = Acts::default();
        {
            let mut inner = lock(&self.shared.inner);
            inner.foreground = false;
            if let Some((_, cancel)) = inner.retry.take() {
                acts.cancel.push(cancel);
            }
            // The connection is let go of now, so its end, which the platform reports later from
            // its read thread, is not taken for one the host made, and a return to the foreground
            // connects at once.
            if let Some((_, client)) = inner.client.take() {
                inner.instance = None;
                for session in client.sessions() {
                    let id = session.id().to_owned();
                    inner.refused.retain(|refused| *refused != id);
                    if !inner.rejoin.contains(&id) {
                        inner.rejoin.push(id);
                    }
                }
                acts.close.push(client);
            }
            Shared::set(&mut inner, LinkState::Background);
        }
        self.shared.run(acts);
    }

    /// The person asked to try again.
    pub fn retry(&self) {
        self.shared.try_connect();
    }

    /// Send `text` in `session`, keeping the send through the storage before its line is written.
    /// The record is dropped once the host answers, and kept where the outcome is unknown, so it
    /// can be looked up after a restart.
    pub async fn send(&self, session: &Session, text: &str) -> Result<SendResult, ClientError> {
        let instance = self.instance().await?;
        let storage = self.shared.storage.clone();
        let kept = Mutex::new(None);
        let result = session
            .send_kept(text, |message_id| {
                let send = KeptSend {
                    message_id: message_id.to_owned(),
                    text: text.to_owned(),
                    instance,
                    session: session.id().to_owned(),
                };
                storage.keep_send(&send)?;
                *lock(&kept) = Some(send.message_id);
                Ok(())
            })
            .await;
        if let Some(message_id) = lock(&kept).take() {
            self.forget_when_settled(&message_id, &result);
        }
        result
    }

    /// Send a kept send again under its message id, which the client allows once after each
    /// lookup that answered not received. The record is dropped once the host answers. A resend
    /// the client refuses before writing it keeps the record, which is the only copy of a send the
    /// host said it never received.
    pub async fn resend(
        &self,
        session: &Session,
        send: &KeptSend,
    ) -> Result<SendResult, ClientError> {
        let result = session.resend(&send.message_id, &send.text).await;
        // A refusal with a code the client gives its own refusals may never have reached the host,
        // so it keeps the record; one the host gave with that code costs a lookup more.
        let answered = match &result {
            Ok(_) => true,
            Err(ClientError::Rpc { code, .. })
                if crate::client::REFUSED_BEFORE_WRITING.contains(&code.as_str()) =>
            {
                false
            }
            Err(error) => {
                matches!(error, ClientError::Rpc { .. })
                    && error.outcome() == Some(Outcome::Rejected)
            }
        };
        if answered {
            self.shared.forget(&send.message_id);
        }
        result
    }

    /// Look up the kept sends the link left to the app on this connection because the app was
    /// joining their session, `session`, itself. Each is looked up once, and its outcome is told as
    /// the link's own lookups are. A send made on this connection is never among them. A session of
    /// an earlier connection looks up nothing and leaves the sends for the open one.
    pub async fn look_up_kept(&self, session: &Session) {
        let kept: Vec<KeptSend> = {
            let mut inner = lock(&self.shared.inner);
            if !inner
                .client
                .as_ref()
                .is_some_and(|(_, client)| client.owns(session))
            {
                return;
            }
            let open = inner.client.as_ref().map(|(number, _)| *number);
            inner
                .left_to_app
                .retain(|(number, _)| Some(*number) == open);
            let (mine, others): (Vec<_>, Vec<_>) = std::mem::take(&mut inner.left_to_app)
                .into_iter()
                .partition(|(_, send)| send.session == session.id());
            inner.left_to_app = others;
            mine.into_iter().map(|(_, send)| send).collect()
        };
        for send in kept {
            let status = session.message_status(&send.message_id).await;
            let outcome = self.shared.looked(&send.message_id, status);
            self.shared.tell(LinkEvent::KeptSend { send, outcome });
        }
    }

    /// Drop a kept send the person discards, as one whose outcome stays unknown.
    pub fn discard(&self, message_id: &str) -> Result<(), ClientError> {
        self.shared
            .storage
            .forget_send(message_id)
            .map_err(ClientError::Storage)
    }

    /// Drop the record of a send whose outcome is known: one the host answered, and one the client
    /// refused before its line was written. A send that may have reached the host stays kept, and
    /// so does one whose answer the client could not read, which the host may have taken.
    fn forget_when_settled(&self, message_id: &str, result: &Result<SendResult, ClientError>) {
        let settled = !matches!(
            result,
            Err(ClientError::UnknownSend { .. } | ClientError::Protocol(_))
        );
        if settled {
            self.shared.forget(message_id);
        }
    }

    /// The run of the host the open connection serves, asked for once per connection. A kept send
    /// is settled only against the run it was sent to.
    pub async fn instance(&self) -> Result<String, ClientError> {
        let (number, client, known) = {
            let inner = lock(&self.shared.inner);
            let Some((number, client)) = inner.client.clone() else {
                return Err(ClientError::ConnectionLost {
                    detail: "no connection is open".into(),
                });
            };
            (number, client, inner.instance.clone())
        };
        if let Some(instance) = known {
            return Ok(instance);
        }
        let instance = client.instance().await?.instance;
        let mut inner = lock(&self.shared.inner);
        if inner
            .client
            .as_ref()
            .is_some_and(|(open, _)| *open == number)
        {
            inner.instance = Some(instance.clone());
        }
        Ok(instance)
    }
}

/// A link that is gone holds no connection.
impl Drop for Shared {
    fn drop(&mut self) {
        let client = self
            .inner
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .client
            .take();
        if let Some((_, client)) = client {
            isolated(|| client.disconnect());
        }
    }
}

impl Shared {
    fn set(inner: &mut Inner, state: LinkState) {
        if inner.state != state {
            inner.state = state;
            inner.outbox.push_back(LinkEvent::State(state));
        }
    }

    /// Tell the app of what the outbox holds, unless another thread is telling it now.
    fn deliver(&self) {
        {
            let mut inner = lock(&self.inner);
            if inner.delivering {
                return;
            }
            inner.delivering = true;
        }
        loop {
            let next = {
                let mut inner = lock(&self.inner);
                let next = inner.outbox.pop_front();
                if next.is_none() {
                    inner.delivering = false;
                }
                next
            };
            let Some(event) = next else { return };
            if let Some(hook) = &self.options.on_event {
                isolated(|| hook(event));
            }
        }
    }

    fn run(self: &Arc<Self>, acts: Acts) {
        for cancel in acts.cancel {
            isolated(cancel);
        }
        for client in acts.close {
            isolated(|| client.disconnect());
        }
        for transport in acts.close_transport {
            isolated(|| transport.close());
        }
        self.deliver();
        if let Some((number, after)) = acts.schedule {
            let link = Arc::downgrade(self);
            let cancel = self.options.timer.schedule(
                after,
                Box::new(move || {
                    if let Some(link) = link.upgrade() {
                        link.waited_out(number);
                    }
                }),
            );
            let mut inner = lock(&self.inner);
            // A wait cancelled while it was being set is cancelled now.
            if inner.retry.as_ref().is_some_and(|(set, _)| *set == number) {
                inner.retry = Some((number, cancel));
            } else {
                drop(inner);
                isolated(cancel);
            }
        }
        if let Some((number, client)) = acts.settle {
            spawn(settle(Arc::downgrade(self), number, client));
        }
        if let Some((address, attempt)) = acts.connect {
            isolated(|| self.connector.connect(address, attempt));
        }
    }

    fn diagnose(&self, message: &str) {
        if let Some(hook) = &self.options.client.on_diagnostic {
            isolated(|| hook(message));
        }
    }

    /// Make an attempt, if the app is in the foreground, no connection is open, and none is being
    /// made. One asked for while another is in flight is answered by that one, so an attempt of the
    /// link's own that a newer one replaced is never taken for a refusal.
    fn try_connect(self: &Arc<Self>) {
        let record =
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.storage.pairing()))
            {
                Ok(Ok(record)) => record,
                Ok(Err(failure)) => {
                    self.diagnose(&format!("the pairing could not be read: {failure}"));
                    None
                }
                Err(_) => {
                    self.diagnose("reading the pairing panicked");
                    None
                }
            };
        let mut acts = Acts::default();
        {
            let mut inner = lock(&self.inner);
            if !inner.foreground || inner.client.is_some() {
                return;
            }
            // The attempt in flight answers this one. It may have been made before the app left
            // the foreground, so the link says it is connecting again.
            if inner.in_flight {
                Self::set(&mut inner, LinkState::Connecting);
                drop(inner);
                self.deliver();
                return;
            }
            if let Some((_, cancel)) = inner.retry.take() {
                acts.cancel.push(cancel);
            }
            match record {
                Some(record) => {
                    inner.attempt += 1;
                    inner.in_flight = true;
                    acts.connect = Some((
                        record.address,
                        Attempt {
                            link: Arc::downgrade(self),
                            number: inner.attempt,
                            pin: record.pin,
                            mismatch: Arc::new(AtomicBool::new(false)),
                            done: false,
                        },
                    ));
                    Self::set(&mut inner, LinkState::Connecting);
                }
                None => Self::set(&mut inner, LinkState::NotPaired),
            }
        }
        self.run(acts);
    }

    /// End attempt `number`. Returns whether it is the attempt in flight and the app is still in
    /// the foreground.
    fn end_attempt(inner: &mut Inner, number: u64) -> bool {
        let latest = number == inner.attempt && inner.in_flight;
        if latest {
            inner.in_flight = false;
        }
        latest && inner.foreground
    }

    fn connected(self: &Arc<Self>, number: u64, transport: Arc<dyn Transport>) -> Option<Client> {
        let client = Client::new(transport.clone(), self.client_options(number));
        let mut acts = Acts::default();
        let wanted = {
            let mut inner = lock(&self.inner);
            let wanted = Self::end_attempt(&mut inner, number);
            if wanted {
                inner.instance = None;
                inner.client = Some((number, client.clone()));
                Self::set(&mut inner, LinkState::Connected);
            } else {
                acts.close_transport.push(transport);
            }
            wanted
        };
        self.run(acts);
        wanted.then_some(client)
    }

    fn failed(self: &Arc<Self>, number: u64, mismatch: bool, detail: &str) {
        let mut acts = Acts::default();
        {
            let mut inner = lock(&self.inner);
            if !Self::end_attempt(&mut inner, number) {
                // An attempt that ends after the app left the foreground is done with.
            } else if mismatch {
                Self::set(
                    &mut inner,
                    LinkState::NotAccepted(NotAccepted::NotThePairedHost),
                );
            } else {
                self.wait(&mut inner, &mut acts);
            }
        }
        self.diagnose(&format!("a connection attempt failed: {detail}"));
        self.run(acts);
    }

    /// Wait before the next attempt, on a wait that doubles to the cap.
    fn wait(&self, inner: &mut Inner, acts: &mut Acts) {
        let backoff = self.options.backoff;
        let after = inner.next_wait;
        inner.waited = inner.waited.saturating_add(after);
        inner.next_wait = after.saturating_mul(2).min(backoff.cap);
        inner.retries += 1;
        let number = inner.retries;
        inner.retry = Some((number, Box::new(|| {})));
        acts.schedule = Some((number, after));
        let past_bound = inner.waited > backoff.bound;
        Self::set(inner, LinkState::Waiting { after, past_bound });
    }

    fn waited_out(self: &Arc<Self>, number: u64) {
        {
            let mut inner = lock(&self.inner);
            if !inner.retry.as_ref().is_some_and(|(set, _)| *set == number) {
                return;
            }
            inner.retry = None;
        }
        self.try_connect();
    }

    /// The client of attempt `number`, whose end and readiness the link is told of first.
    fn client_options(self: &Arc<Self>, number: u64) -> Options {
        let mut options = self.options.client.clone();
        let theirs = options.on_closed.take();
        let link = Arc::downgrade(self);
        options.on_closed = Some(Arc::new(move |detail: &str| {
            if let Some(link) = link.upgrade() {
                link.ended(number);
            }
            if let Some(theirs) = &theirs {
                theirs(detail);
            }
        }));
        let theirs = options.on_ready.take();
        let link = Arc::downgrade(self);
        options.on_ready = Some(Arc::new(move || {
            if let Some(link) = link.upgrade() {
                link.ready(number);
            }
            if let Some(theirs) = &theirs {
                theirs();
            }
        }));
        options
    }

    /// The host served connection `number`: the sessions and sends the phone kept are taken up on
    /// it.
    fn ready(self: &Arc<Self>, number: u64) {
        let mut acts = Acts::default();
        {
            let inner = lock(&self.inner);
            let Some((open, client)) = &inner.client else {
                return;
            };
            if *open != number {
                return;
            }
            acts.settle = Some((number, client.clone()));
        }
        self.run(acts);
    }

    /// Connection `number` ended. One the link closed for the background is done with. One the
    /// host served, or one the client ended itself, is tried again after a wait. One the host closed
    /// before it served it is not tried again on its own, since that is how the host closes a
    /// revoked device.
    fn ended(self: &Arc<Self>, number: u64) {
        let mut acts = Acts::default();
        {
            let mut inner = lock(&self.inner);
            if !inner
                .client
                .as_ref()
                .is_some_and(|(open, _)| *open == number)
            {
                return;
            }
            let Some((_, client)) = inner.client.take() else {
                return;
            };
            inner.instance = None;
            for id in client.held_when_ended() {
                inner.refused.retain(|refused| *refused != id);
                if !inner.rejoin.contains(&id) {
                    inner.rejoin.push(id);
                }
            }
            // An end the client made itself leaves the transport open, so it is closed here; after
            // an end the transport made, the close does nothing.
            let itself = client.ended_itself();
            let ready = client.ready();
            acts.close.push(client);
            if let Some((ran, waited, next_wait)) = inner.ended_run.take()
                && itself
                && ran == number
            {
                inner.waited = waited;
                inner.next_wait = next_wait;
            }
            if !inner.foreground {
                Self::set(&mut inner, LinkState::Background);
            } else if ready || itself {
                // Served, or ended by the client and not by the host: a failure to wait out.
                self.wait(&mut inner, &mut acts);
            } else {
                Self::set(
                    &mut inner,
                    LinkState::NotAccepted(NotAccepted::NoLongerAccepted),
                );
            }
        }
        self.run(acts);
    }

    fn forget(&self, message_id: &str) {
        let forgot = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.storage.forget_send(message_id)
        }));
        match forgot {
            Ok(Ok(())) => {}
            Ok(Err(failure)) => {
                self.diagnose(&format!("a settled send could not be dropped: {failure}"));
            }
            Err(_) => self.diagnose("dropping a settled send panicked"),
        }
    }

    fn tell(&self, event: LinkEvent) {
        lock(&self.inner).outbox.push_back(event);
        self.deliver();
    }

    /// The join of session `id` failed, so the link does not join it again on its own.
    fn refuse(&self, id: &str) {
        let mut inner = lock(&self.inner);
        if !inner.refused.iter().any(|refused| refused == id) {
            inner.refused.push(id.to_owned());
        }
    }

    /// Every kept send, or none where the storage cannot say.
    fn kept_sends(&self) -> Vec<KeptSend> {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.storage.kept_sends())) {
            Ok(Ok(kept)) => kept,
            Ok(Err(failure)) => {
                self.diagnose(&format!("the kept sends could not be read: {failure}"));
                Vec::new()
            }
            Err(_) => {
                self.diagnose("reading the kept sends panicked");
                Vec::new()
            }
        }
    }

    /// What a lookup of a kept send found, dropping the record of a send the host accepted or
    /// refused.
    fn looked(&self, message_id: &str, status: Result<MessageStatus, ClientError>) -> KeptOutcome {
        match status {
            Ok(status) => {
                if status != MessageStatus::NotReceived {
                    self.forget(message_id);
                }
                KeptOutcome::Looked(status)
            }
            Err(error) => KeptOutcome::Unknown(Unsettled::LookupFailed(error.to_string())),
        }
    }

    /// A session to join again was joined, refused or found gone, and is not tried again.
    fn resolved(&self, id: &str) {
        lock(&self.inner).rejoin.retain(|held| held != id);
    }

    /// Whether connection `number` is still the open one.
    fn current(&self, number: u64) -> bool {
        lock(&self.inner)
            .client
            .as_ref()
            .is_some_and(|(open, _)| *open == number)
    }
}

/// On a served connection: learn the host's run, join again the sessions the last connection held
/// and the sessions of kept sends, and look up each kept send whose session was joined. It holds
/// the link only between the requests it waits on, so a link the app drops is let go of and closes
/// its connection, which ends this.
async fn settle(weak: Weak<Shared>, number: u64, client: Client) {
    // Read before anything is asked of the host, so a send made on this connection, which waits
    // for the host's run before it is kept, is not taken for one kept before it.
    let kept = {
        let Some(link) = weak.upgrade() else { return };
        link.kept_sends()
    };
    let asked = client.instance().await;
    let Some(link) = weak.upgrade() else { return };
    let info = match asked {
        Ok(info) => info,
        // Without the host's run nothing can be joined again or looked up, so the connection is
        // ended and tried again on the growing wait.
        Err(error) => {
            link.diagnose(&format!("the host's run could not be learned: {error}"));
            if link.current(number) {
                client.disconnect();
            }
            return;
        }
    };
    let (rejoin, refused) = {
        let mut inner = lock(&link.inner);
        if !inner
            .client
            .as_ref()
            .is_some_and(|(open, _)| *open == number)
        {
            return;
        }
        inner.instance = Some(info.instance.clone());
        // The host served the connection and said which run it is: failures in a row are over,
        // unless the client ends this connection itself.
        inner.ended_run = Some((number, inner.waited, inner.next_wait));
        inner.waited = Duration::ZERO;
        inner.next_wait = link.options.backoff.first;
        (inner.rejoin.clone(), inner.refused.clone())
    };
    let (here, gone): (Vec<KeptSend>, Vec<KeptSend>) = kept
        .into_iter()
        .partition(|send| send.instance == info.instance);
    for send in gone {
        link.forget(&send.message_id);
        link.tell(LinkEvent::KeptSend {
            send,
            outcome: KeptOutcome::Unknown(Unsettled::HostRestarted),
        });
    }
    let mut wanted = rejoin;
    for send in &here {
        if !wanted.contains(&send.session) && !refused.contains(&send.session) {
            wanted.push(send.session.clone());
        }
    }
    drop(link);
    if !join_again(&weak, number, &client, &info, wanted).await {
        return;
    }
    if !look_up_each(&weak, number, &client, here).await {
        return;
    }
    // The connection's sessions and sends are taken up, so an end the client makes from now on
    // starts a new run of failures.
    if let Some(link) = weak.upgrade() {
        let mut inner = lock(&link.inner);
        if inner.ended_run.is_some_and(|(ran, ..)| ran == number) {
            inner.ended_run = None;
        }
    }
}

/// Join again each session in `wanted` on connection `number`, telling the app of each. Returns
/// whether the connection is still the open one.
async fn join_again(
    weak: &Weak<Shared>,
    number: u64,
    client: &Client,
    info: &InstanceInfo,
    wanted: Vec<String>,
) -> bool {
    for id in wanted {
        {
            let Some(link) = weak.upgrade() else {
                return false;
            };
            if !link.current(number) {
                return false;
            }
            // Held already, or being joined by the app itself, whose join is left to it.
            if client.holds(&id) {
                link.resolved(&id);
                continue;
            }
            if !info.sessions.iter().any(|held| held.session == id) {
                link.resolved(&id);
                link.tell(LinkEvent::SessionGone(id));
                continue;
            }
        }
        let result = client.attach(&id).await;
        let Some(link) = weak.upgrade() else {
            return false;
        };
        // A join the connection's end cut off is tried again on the next.
        if matches!(result, Err(ClientError::ConnectionLost { .. })) || !link.current(number) {
            return false;
        }
        link.resolved(&id);
        match result {
            Ok(session) => link.tell(LinkEvent::Joined(session)),
            // The app began a join of its own while this one was asked for.
            Err(_) if client.holds(&id) => {}
            // Closed on the host after `instance.info` listed it.
            Err(error) if error.code() == Some("no_such_session") => {
                link.tell(LinkEvent::SessionGone(id));
            }
            Err(error) => {
                link.refuse(&id);
                link.tell(LinkEvent::JoinFailed { session: id, error });
            }
        }
    }
    true
}

/// Look up each kept send in `here` whose session connection `number` holds, telling the app of
/// each, and leave to the app those of a session it is joining itself. Returns whether the
/// connection is still the open one.
async fn look_up_each(
    weak: &Weak<Shared>,
    number: u64,
    client: &Client,
    here: Vec<KeptSend>,
) -> bool {
    for send in here {
        let session = {
            let Some(link) = weak.upgrade() else {
                return false;
            };
            if !link.current(number) {
                return false;
            }
            let joined = client.sessions();
            match joined
                .into_iter()
                .find(|session| session.id() == send.session)
            {
                Some(session) => session,
                // The app is joining it itself, and looks its kept sends up once it has.
                None if client.holds(&send.session) => {
                    lock(&link.inner).left_to_app.push((number, send));
                    continue;
                }
                None => {
                    link.tell(LinkEvent::KeptSend {
                        send,
                        outcome: KeptOutcome::Unknown(Unsettled::SessionNotJoined),
                    });
                    continue;
                }
            }
        };
        let status = session.message_status(&send.message_id).await;
        let Some(link) = weak.upgrade() else {
            return false;
        };
        let outcome = link.looked(&send.message_id, status);
        link.tell(LinkEvent::KeptSend { send, outcome });
    }
    true
}

/// A future run by whichever thread wakes it, one poll at a time: the client settles its futures
/// as it reads, and the link starts no thread of its own.
struct Task {
    future: Mutex<Option<Pin<Box<dyn Future<Output = ()> + Send>>>>,
    /// Idle, being polled, or being polled and woken again meanwhile.
    state: AtomicU8,
}

const IDLE: u8 = 0;
const POLLING: u8 = 1;
const WOKEN: u8 = 2;

fn spawn(future: impl Future<Output = ()> + Send + 'static) {
    let task = Arc::new(Task {
        future: Mutex::new(Some(Box::pin(future))),
        state: AtomicU8::new(IDLE),
    });
    task.wake();
}

impl Wake for Task {
    fn wake(self: Arc<Self>) {
        loop {
            match self
                .state
                .compare_exchange(IDLE, POLLING, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => break,
                Err(POLLING) => {
                    if self
                        .state
                        .compare_exchange(POLLING, WOKEN, Ordering::AcqRel, Ordering::Acquire)
                        .is_ok()
                    {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
        let waker = Waker::from(self.clone());
        loop {
            {
                let mut slot = lock(&self.future);
                if let Some(future) = slot.as_mut() {
                    let polled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        future.as_mut().poll(&mut Context::from_waker(&waker))
                    }));
                    if !matches!(polled, Ok(Poll::Pending)) {
                        *slot = None;
                    }
                }
            }
            if self
                .state
                .compare_exchange(POLLING, IDLE, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return;
            }
            self.state.store(POLLING, Ordering::Release);
        }
    }
}
