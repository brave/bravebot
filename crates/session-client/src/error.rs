// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! What an operation of the client can fail with.

use std::fmt;

/// What a caller may conclude from a failed request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The request was refused and had no effect.
    Rejected,
    /// The request may have reached the bridge and taken effect, so the caller looks at the
    /// current state before trying again.
    Unknown,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Rejected => "rejected",
            Outcome::Unknown => "unknown",
        }
    }
}

/// Why the host refused a join of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinRefusal {
    /// The session reaches past what this phone was approved for, until the person approves it on
    /// the host.
    StoppedUntilApproved,
    /// A grant for one turn was approved in the session, which keeps out a phone not already
    /// approved for it while the grant holds.
    ClosedWhileAGrantHolds,
}

/// Why the host refused a request, in the word it gives for a client to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalReason {
    /// The session, or the workspace a new one would open in, reaches past what this phone was
    /// approved for. For a request in a session the phone is stopped for, the person's approval on
    /// the host ends the stop.
    PastCeiling,
    /// A grant for one turn was approved in the session, which keeps this phone out while it is set.
    OneTurnGrant,
}

/// A failed operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    /// The bridge answered with an error, or the request could not be written. `internal` is the
    /// bridge reporting its own fault, possibly after acting, so its outcome is unknown; every
    /// other code the bridge sends is a refusal.
    Rpc {
        code: String,
        message: String,
        outcome: Outcome,
        /// Why, where the host's refusal says so in a word a client reads.
        reason: Option<String>,
    },
    /// The host refused to let this connection join a session, for a reason the person can end
    /// or wait out. Nothing is retried: the screen offers the person a Join again.
    JoinRefused {
        reason: JoinRefusal,
        message: String,
    },
    /// The connection ended while the request waited, or before it was made. Nothing is retried.
    ConnectionLost { detail: String },
    /// A send that may have reached the bridge, named by the message id it went out under. Look
    /// the id up before sending again; nothing is resent on the caller's behalf.
    UnknownSend {
        message_id: String,
        code: String,
        message: String,
    },
    /// The runtime lacks the session view this client requires, or a version it does not know.
    Capability(String),
    /// The peer sent something the wire contract does not allow.
    Protocol(String),
    /// The client refused an operation without sending it.
    Unsupported(String),
    /// The client refused an action without sending it, because what is on screen no longer
    /// matches what it would act on.
    StaleAction(String),
    /// The platform's storage could not keep what the client asked it to.
    Storage(String),
}

impl ClientError {
    pub(crate) fn rejected(code: &str, message: impl Into<String>) -> Self {
        ClientError::Rpc {
            code: code.to_owned(),
            message: message.into(),
            outcome: Outcome::Rejected,
            reason: None,
        }
    }

    /// The kind of failure, in the names the TypeScript client gives the same failures.
    pub fn name(&self) -> &'static str {
        match self {
            ClientError::Rpc { .. } => "RpcError",
            ClientError::JoinRefused { .. } => "JoinRefusedError",
            ClientError::ConnectionLost { .. } => "ConnectionLostError",
            ClientError::UnknownSend { .. } => "UnknownSendError",
            ClientError::Capability(_) => "CapabilityError",
            ClientError::Protocol(_) => "ProtocolError",
            ClientError::Unsupported(_) => "UnsupportedError",
            ClientError::StaleAction(_) => "StaleActionError",
            ClientError::Storage(_) => "StorageError",
        }
    }

    /// The bridge's error code, for the failures that carry one.
    pub fn code(&self) -> Option<&str> {
        match self {
            ClientError::Rpc { code, .. } | ClientError::UnknownSend { code, .. } => Some(code),
            ClientError::ConnectionLost { .. } => Some("agent_gone"),
            ClientError::JoinRefused { .. } => Some("not_allowed"),
            _ => None,
        }
    }

    /// Why the host refused the request, for a `not_allowed` refusal that gives a reason a client
    /// reads. The host's message is for a person and is never read.
    pub fn refusal_reason(&self) -> Option<RefusalReason> {
        match self {
            ClientError::Rpc {
                code,
                reason: Some(reason),
                ..
            } if code == "not_allowed" => match reason.as_str() {
                "past_ceiling" => Some(RefusalReason::PastCeiling),
                "one_turn_grant" => Some(RefusalReason::OneTurnGrant),
                _ => None,
            },
            ClientError::JoinRefused { reason, .. } => Some(match reason {
                JoinRefusal::StoppedUntilApproved => RefusalReason::PastCeiling,
                JoinRefusal::ClosedWhileAGrantHolds => RefusalReason::OneTurnGrant,
            }),
            _ => None,
        }
    }

    /// What the caller may conclude, for the failures of a request.
    pub fn outcome(&self) -> Option<Outcome> {
        match self {
            ClientError::Rpc { outcome, .. } => Some(*outcome),
            ClientError::JoinRefused { .. } => Some(Outcome::Rejected),
            ClientError::ConnectionLost { .. } | ClientError::UnknownSend { .. } => {
                Some(Outcome::Unknown)
            }
            _ => None,
        }
    }
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClientError::Rpc { code, message, .. } => write!(f, "{code}: {message}"),
            ClientError::JoinRefused { message, .. } => write!(f, "not_allowed: {message}"),
            ClientError::ConnectionLost { detail } => write!(f, "the connection ended: {detail}"),
            ClientError::UnknownSend {
                message_id,
                code,
                message,
            } => {
                write!(
                    f,
                    "send {message_id} may have reached the bridge ({code}: {message})"
                )
            }
            ClientError::Capability(text)
            | ClientError::Protocol(text)
            | ClientError::Unsupported(text)
            | ClientError::StaleAction(text) => f.write_str(text),
            ClientError::Storage(text) => write!(f, "the phone's storage failed: {text}"),
        }
    }
}

impl std::error::Error for ClientError {}
