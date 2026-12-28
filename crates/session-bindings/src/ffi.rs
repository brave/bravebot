// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The values the platform sees, declared here so UniFFI's derives, and the `unsafe` they write,
//! stay in this crate, and converted from the core's own. A row's payload and a question's payload
//! cross as the JSON value the bridge sent, whole: nothing here reads them.

use std::net::SocketAddr;

mod messages;
pub use messages::*;
mod pairing_screen;
pub use pairing_screen::*;
mod screens;
pub use screens::*;

use bravebot_session_client as core;
use bravebot_session_client::link;
use bravebot_session_client::pairing;

/// What a caller may conclude from a failed request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Outcome {
    /// Refused, with no effect.
    Rejected,
    /// It may have reached the host and taken effect.
    Unknown,
}

/// Why the host refused to let the phone join a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum JoinRefusal {
    StoppedUntilApproved,
    ClosedWhileAGrantHolds,
}

/// A failed operation, as the platform's code catches it. No variant has a field named `message`,
/// which Kotlin's exceptions already have.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum BindingError {
    /// The host answered with an error, or the request could not be written.
    Rpc {
        code: String,
        detail: String,
        outcome: Outcome,
        reason: Option<String>,
    },
    /// The host refused a join for one of the two reasons a phone acts on.
    JoinRefused {
        reason: JoinRefusal,
        detail: String,
    },
    /// The connection ended while the request waited, or before it was made.
    ConnectionLost {
        detail: String,
    },
    /// A send that may have reached the host, named by the message id it went out under.
    UnknownSend {
        message_id: String,
        code: String,
        detail: String,
    },
    Capability {
        detail: String,
    },
    Protocol {
        detail: String,
    },
    /// Refused without sending, or a value the platform passed that the client cannot use.
    Unsupported {
        detail: String,
    },
    StaleAction {
        detail: String,
    },
    Storage {
        detail: String,
    },
}

impl std::fmt::Display for BindingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BindingError::Rpc { code, detail, .. } => write!(f, "{code}: {detail}"),
            BindingError::JoinRefused { detail, .. } => write!(f, "not_allowed: {detail}"),
            BindingError::ConnectionLost { detail } => write!(f, "the connection ended: {detail}"),
            BindingError::UnknownSend {
                message_id,
                code,
                detail,
            } => write!(
                f,
                "send {message_id} may have reached the host ({code}: {detail})"
            ),
            BindingError::Capability { detail }
            | BindingError::Protocol { detail }
            | BindingError::Unsupported { detail }
            | BindingError::StaleAction { detail }
            | BindingError::Storage { detail } => f.write_str(detail),
        }
    }
}

impl std::error::Error for BindingError {}

/// What the platform's connection throws for a line it could not write, and its storage for a
/// record it could not keep or read. An exception of another type that those throw is taken as the
/// same failure.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum PlatformError {
    Failed { detail: String },
}

impl std::fmt::Display for PlatformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let PlatformError::Failed { detail } = self;
        f.write_str(detail)
    }
}

impl std::error::Error for PlatformError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for PlatformError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        PlatformError::Failed {
            detail: error.reason,
        }
    }
}

impl From<core::Outcome> for Outcome {
    fn from(outcome: core::Outcome) -> Self {
        match outcome {
            core::Outcome::Rejected => Outcome::Rejected,
            core::Outcome::Unknown => Outcome::Unknown,
        }
    }
}

impl From<core::JoinRefusal> for JoinRefusal {
    fn from(reason: core::JoinRefusal) -> Self {
        match reason {
            core::JoinRefusal::StoppedUntilApproved => JoinRefusal::StoppedUntilApproved,
            core::JoinRefusal::ClosedWhileAGrantHolds => JoinRefusal::ClosedWhileAGrantHolds,
        }
    }
}

impl From<core::ClientError> for BindingError {
    fn from(error: core::ClientError) -> Self {
        match error {
            core::ClientError::Rpc {
                code,
                message,
                outcome,
                reason,
            } => BindingError::Rpc {
                code,
                detail: message,
                outcome: outcome.into(),
                reason,
            },
            core::ClientError::JoinRefused { reason, message } => BindingError::JoinRefused {
                reason: reason.into(),
                detail: message,
            },
            core::ClientError::ConnectionLost { detail } => BindingError::ConnectionLost { detail },
            core::ClientError::UnknownSend {
                message_id,
                code,
                message,
            } => BindingError::UnknownSend {
                message_id,
                code,
                detail: message,
            },
            core::ClientError::Capability(detail) => BindingError::Capability { detail },
            core::ClientError::Protocol(detail) => BindingError::Protocol { detail },
            core::ClientError::Unsupported(detail) => BindingError::Unsupported { detail },
            core::ClientError::StaleAction(detail) => BindingError::StaleAction { detail },
            core::ClientError::Storage(detail) => BindingError::Storage { detail },
        }
    }
}

pub(crate) fn unsupported(detail: impl Into<String>) -> BindingError {
    BindingError::Unsupported {
        detail: detail.into(),
    }
}

/// A failure the link tells the app of, as plain values, since a value in an event is not one the
/// platform catches.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Failure {
    pub detail: String,
    pub code: Option<String>,
    pub outcome: Option<Outcome>,
    pub refusal: Option<JoinRefusal>,
}

impl From<core::ClientError> for Failure {
    fn from(error: core::ClientError) -> Self {
        let refusal = match &error {
            core::ClientError::JoinRefused { reason, .. } => Some((*reason).into()),
            _ => None,
        };
        Failure {
            detail: error.to_string(),
            code: error.code().map(str::to_owned),
            outcome: error.outcome().map(Into::into),
            refusal,
        }
    }
}

/// A workspace the phone may open: shown by id and name, its directory kept inside the client.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub directory: String,
}

/// How each connection's client is made.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClientSettings {
    pub workspaces: Vec<Workspace>,
    /// The longest a request waits for its answer, or none to wait until the answer or the end.
    pub deadline_ms: Option<u64>,
    /// How often the phone writes a blank line once it has sent a request, shorter than the
    /// host's silence limit, or none for no keepalive.
    pub keepalive_ms: Option<u64>,
}

/// The waits between attempts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct Backoff {
    pub first_ms: u64,
    pub cap_ms: u64,
    pub bound_ms: u64,
}

impl From<Backoff> for link::Backoff {
    fn from(backoff: Backoff) -> Self {
        let ms = std::time::Duration::from_millis;
        link::Backoff {
            first: ms(backoff.first_ms),
            cap: ms(backoff.cap_ms),
            bound: ms(backoff.bound_ms),
        }
    }
}

/// What a paired phone keeps: the host's address, the hash its key must have, the label sent and
/// the platform's name for the phone's key.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PairingRecord {
    pub address: String,
    pub pin: Vec<u8>,
    pub label: Option<String>,
    pub key_alias: String,
}

impl From<pairing::PairingRecord> for PairingRecord {
    fn from(record: pairing::PairingRecord) -> Self {
        PairingRecord {
            address: record.address.to_string(),
            pin: record.pin.to_vec(),
            label: record.label,
            key_alias: record.key_alias,
        }
    }
}

impl TryFrom<PairingRecord> for pairing::PairingRecord {
    type Error = BindingError;

    fn try_from(record: PairingRecord) -> Result<Self, BindingError> {
        Ok(pairing::PairingRecord {
            address: address(&record.address)?,
            pin: hash(&record.pin)?,
            label: record.label,
            key_alias: record.key_alias,
        })
    }
}

/// An address and a port as numbers: the bytes of the IP address, 4 or 16, and the port. The
/// platform builds its address from the bytes, so it holds no grammar for an address and a name
/// cannot reach it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HostAddress {
    pub ip: Vec<u8>,
    pub port: u16,
}

impl From<SocketAddr> for HostAddress {
    fn from(address: SocketAddr) -> Self {
        HostAddress {
            ip: match address.ip() {
                std::net::IpAddr::V4(ip) => ip.octets().to_vec(),
                std::net::IpAddr::V6(ip) => ip.octets().to_vec(),
            },
            port: address.port(),
        }
    }
}

impl TryFrom<HostAddress> for SocketAddr {
    type Error = BindingError;

    fn try_from(address: HostAddress) -> Result<Self, BindingError> {
        let ip: std::net::IpAddr = match address.ip.len() {
            4 => <[u8; 4]>::try_from(address.ip.as_slice())
                .map_err(|_| unsupported("an address is 4 or 16 bytes"))?
                .into(),
            16 => <[u8; 16]>::try_from(address.ip.as_slice())
                .map_err(|_| unsupported("an address is 4 or 16 bytes"))?
                .into(),
            _ => return Err(unsupported("an address is 4 or 16 bytes")),
        };
        Ok(SocketAddr::new(ip, address.port))
    }
}

pub(crate) fn address(text: &str) -> Result<SocketAddr, BindingError> {
    text.parse()
        .map_err(|_| unsupported(format!("{text:?} is not an address and a port")))
}

pub(crate) fn hash(bytes: &[u8]) -> Result<[u8; 32], BindingError> {
    bytes
        .try_into()
        .map_err(|_| unsupported("a key hash is 32 bytes"))
}

/// A send kept before its line was written.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KeptSend {
    pub message_id: String,
    pub text: String,
    pub instance: String,
    pub session: String,
}

impl From<pairing::KeptSend> for KeptSend {
    fn from(send: pairing::KeptSend) -> Self {
        KeptSend {
            message_id: send.message_id,
            text: send.text,
            instance: send.instance,
            session: send.session,
        }
    }
}

impl From<KeptSend> for pairing::KeptSend {
    fn from(send: KeptSend) -> Self {
        pairing::KeptSend {
            message_id: send.message_id,
            text: send.text,
            instance: send.instance,
            session: send.session,
        }
    }
}

/// Why the link does not try again on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NotAccepted {
    NotThePairedHost,
    NoLongerAccepted,
}

/// Where the link is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LinkState {
    NotPaired,
    Background,
    Connecting,
    Connected,
    Waiting { after_ms: u64, past_bound: bool },
    NotAccepted { reason: NotAccepted },
}

impl From<link::LinkState> for LinkState {
    fn from(state: link::LinkState) -> Self {
        match state {
            link::LinkState::NotPaired => LinkState::NotPaired,
            link::LinkState::Background => LinkState::Background,
            link::LinkState::Connecting => LinkState::Connecting,
            link::LinkState::Connected => LinkState::Connected,
            link::LinkState::Waiting { after, past_bound } => LinkState::Waiting {
                after_ms: u64::try_from(after.as_millis()).unwrap_or(u64::MAX),
                past_bound,
            },
            link::LinkState::NotAccepted(reason) => LinkState::NotAccepted {
                reason: match reason {
                    link::NotAccepted::NotThePairedHost => NotAccepted::NotThePairedHost,
                    link::NotAccepted::NoLongerAccepted => NotAccepted::NoLongerAccepted,
                },
            },
        }
    }
}

/// What the host recorded for a send.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum MessageStatus {
    Accepted { turn: u64, target: u64 },
    Refused { code: String, detail: String },
    NotReceived,
}

impl From<core::MessageStatus> for MessageStatus {
    fn from(status: core::MessageStatus) -> Self {
        match status {
            core::MessageStatus::Accepted { turn, target } => {
                MessageStatus::Accepted { turn, target }
            }
            core::MessageStatus::Refused { error } => MessageStatus::Refused {
                code: error.code,
                detail: error.message,
            },
            core::MessageStatus::NotReceived => MessageStatus::NotReceived,
        }
    }
}

/// What the link learned of a kept send once a connection was served.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum KeptOutcome {
    /// The host's answer to the lookup.
    Looked { status: MessageStatus },
    /// The host is another run than the one the send went to; the record is dropped.
    HostRestarted,
    /// Its session could not be joined; the record is kept.
    SessionNotJoined,
    /// The lookup failed; the record is kept.
    LookupFailed { detail: String },
}

impl From<link::KeptOutcome> for KeptOutcome {
    fn from(outcome: link::KeptOutcome) -> Self {
        match outcome {
            link::KeptOutcome::Looked(status) => KeptOutcome::Looked {
                status: status.into(),
            },
            link::KeptOutcome::Unknown(link::Unsettled::HostRestarted) => {
                KeptOutcome::HostRestarted
            }
            link::KeptOutcome::Unknown(link::Unsettled::SessionNotJoined) => {
                KeptOutcome::SessionNotJoined
            }
            link::KeptOutcome::Unknown(link::Unsettled::LookupFailed(detail)) => {
                KeptOutcome::LookupFailed { detail }
            }
        }
    }
}

/// What a send's answer said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct SendResult {
    pub turn: u64,
    pub target: u64,
}

impl From<core::SendResult> for SendResult {
    fn from(result: core::SendResult) -> Self {
        SendResult {
            turn: result.turn,
            target: result.target,
        }
    }
}

/// A session the host holds.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HeldSession {
    pub session: String,
    pub state: String,
    pub working: bool,
    pub attached: bool,
}

/// The host's run and the sessions it holds.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct InstanceInfo {
    pub instance: String,
    pub sessions: Vec<HeldSession>,
    pub answers: Vec<String>,
}

impl From<core::InstanceInfo> for InstanceInfo {
    fn from(info: core::InstanceInfo) -> Self {
        InstanceInfo {
            instance: info.instance,
            sessions: info
                .sessions
                .into_iter()
                .map(|held| HeldSession {
                    session: held.session,
                    state: held.state,
                    working: held.working,
                    attached: held.attached,
                })
                .collect(),
            answers: info.answers,
        }
    }
}

/// A session's state, as the view gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Status {
    AwaitingTrust,
    Idle,
    Running,
    Waiting,
    Completed,
    Failed,
    Cancelled,
    Detached,
}

impl From<core::Status> for Status {
    fn from(status: core::Status) -> Self {
        match status {
            core::Status::AwaitingTrust => Status::AwaitingTrust,
            core::Status::Idle => Status::Idle,
            core::Status::Running => Status::Running,
            core::Status::Waiting => Status::Waiting,
            core::Status::Completed => Status::Completed,
            core::Status::Failed => Status::Failed,
            core::Status::Cancelled => Status::Cancelled,
            core::Status::Detached => Status::Detached,
        }
    }
}

/// What a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RowKind {
    Prompt,
    Narration,
    Quarantined,
    Approval,
    Reply,
    Error,
    Activity,
}

impl From<core::RowKind> for RowKind {
    fn from(kind: core::RowKind) -> Self {
        match kind {
            core::RowKind::Prompt => RowKind::Prompt,
            core::RowKind::Narration => RowKind::Narration,
            core::RowKind::Quarantined => RowKind::Quarantined,
            core::RowKind::Approval => RowKind::Approval,
            core::RowKind::Reply => RowKind::Reply,
            core::RowKind::Error => RowKind::Error,
            core::RowKind::Activity => RowKind::Activity,
        }
    }
}

/// One row of a session's view. `data_json` is the row's payload, the JSON value the bridge sent
/// written out again, whole, with its keys possibly in another order.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Row {
    pub id: u64,
    pub turn: u64,
    pub kind: RowKind,
    pub event: Option<String>,
    pub data_json: String,
    pub resolved: bool,
}

/// The question on screen. `data_json` is its payload, the JSON value the bridge sent written out
/// again, whole, with its keys possibly in another order.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Pending {
    pub row: u64,
    pub request: u64,
    pub kind: String,
    pub supported: bool,
    pub data_json: String,
    pub asks_about_devices: Option<bool>,
}

/// Why a view ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EndReason {
    Detached,
    SequenceGap,
    ProtocolError,
    ConnectionLost,
}

/// A view's end.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ViewEnd {
    pub reason: EndReason,
    pub detail: String,
}

/// One session's view.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ViewState {
    pub sequence: u64,
    pub turn: u64,
    pub target: u64,
    pub status: Status,
    pub pending: Option<Pending>,
    pub rows: Vec<Row>,
    pub omitted: u64,
    pub actor: Option<String>,
    pub resyncing: bool,
    pub ended: Option<ViewEnd>,
    /// What went past this phone's ceiling, in the host's words, where the host stopped it for the
    /// session.
    pub stopped: Option<Vec<String>>,
}

impl From<&core::ViewState> for ViewState {
    fn from(view: &core::ViewState) -> Self {
        ViewState {
            sequence: view.sequence,
            turn: view.turn,
            target: view.target,
            status: view.status.into(),
            pending: view.pending.as_ref().map(|pending| Pending {
                row: pending.row,
                request: pending.request,
                kind: pending.kind.clone(),
                supported: pending.supported,
                data_json: pending.data.to_string(),
                asks_about_devices: pending.asks_about_devices,
            }),
            rows: view
                .rows
                .iter()
                .map(|row| Row {
                    id: row.id,
                    turn: row.turn,
                    kind: row.kind.into(),
                    event: row.event.clone(),
                    data_json: row.data.to_string(),
                    resolved: row.resolved,
                })
                .collect(),
            omitted: view.omitted,
            actor: view.actor.clone(),
            resyncing: view.resyncing,
            ended: view.ended.as_ref().map(|end| ViewEnd {
                reason: match end.reason {
                    core::EndReason::Detached => EndReason::Detached,
                    core::EndReason::SequenceGap => EndReason::SequenceGap,
                    core::EndReason::ProtocolError => EndReason::ProtocolError,
                    core::EndReason::ConnectionLost => EndReason::ConnectionLost,
                },
                detail: end.detail.clone(),
            }),
            stopped: view.stopped.clone(),
        }
    }
}

/// What the pin check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PinCheck {
    Matches,
    Differs,
    Unreadable,
}

/// What the platform passes to pair, besides the invitation, its connection and its storage.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PairingDetails {
    /// The address of the invitation the connection was made to.
    pub address: HostAddress,
    /// The value the platform took from this connection's TLS session for
    /// [`EXPORTER_LABEL`](pairing::EXPORTER_LABEL) and the context.
    pub exporter: Vec<u8>,
    pub phone_certificate: Vec<u8>,
    pub host_certificate: Vec<u8>,
    pub label: Option<String>,
    pub key_alias: String,
}
