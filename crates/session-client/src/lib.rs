// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The client of a bridge or host session, in Rust, for the phone apps ([session-client.md]).
//!
//! It holds what the TypeScript client in `packages/agent-client` holds: the framing of
//! newline-delimited JSON, matching answers to requests, applying the session view, asking for a
//! snapshot after a missed update, the session operations, and a message id on every send with
//! its lookup. It opens no connection. The platform writes through a [`Transport`] and passes
//! what it reads to [`Client::receive`]. It starts no thread and keeps no timer of its own: an
//! operation is a future that settles when its answer is read, and a request's deadline is run by
//! the [`Timer`] the platform gives it. The [`link`] decides when the paired phone connects,
//! through a connector the platform supplies, and keeps each send through the platform's storage.
//! The platform passes reads, the end of the connection and deadlines from the one thread that
//! reads the connection; operations may be started, and their futures run, on any thread.
//!
//! It reads no row's payload, the question's payload or the startup question: each is carried
//! whole, as the bridge sent it, to the screen that shows it.
//!
//! [session-client.md]: https://github.com/brave/bravebot/blob/main/docs/specs/session-client.md

#![forbid(unsafe_code)]

#[cfg(all(feature = "replay", not(debug_assertions)))]
compile_error!(
    "the replay transport plays a session no host sent, so a release build cannot include it"
);

mod client;
mod error;
mod framing;
#[cfg(feature = "link")]
pub mod link;
#[cfg(feature = "link")]
pub mod pairing;
#[cfg(any(test, feature = "replay"))]
#[cfg(feature = "link")]
pub mod replay;
mod reply;
mod view;
mod wire;

#[cfg(test)]
#[cfg(feature = "link")]
mod link_tests;
#[cfg(test)]
mod scenarios;
#[cfg(test)]
mod tests;

pub use bravebot_view_wire::{Row, RowKind, Status};
#[cfg(feature = "link")]
pub use client::Pairing;
pub use client::{
    AskAnswer, CancelResult, Client, CloseOutcome, Deadlines, Decision, HeldSession, InstanceInfo,
    Keepalive, MAX_PENDING, MAX_REQUEST, MessageStatus, Options, Refusal, SendResult, Session,
    TargetInfo, Timer, Transport, WeakClient, Workspace, WorkspaceName,
};
pub use error::{ClientError, JoinRefusal, Outcome, RefusalReason};
pub use framing::MAX_LINE;
pub use view::{EndReason, ViewEnd, ViewState};
pub use wire::{Pending, SessionViewCapability};
