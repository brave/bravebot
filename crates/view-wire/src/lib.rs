// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The session view's shapes as they cross the wire ([session-view.md]).
//!
//! `bravebot-ui-bridge` computes the view and sends these; a client reads them. They are a crate of
//! their own so that a client links the shapes without linking the bridge, the agent and the
//! session store behind it. Nothing here computes a view or reads a payload: a row's `data` is
//! the bridge's JSON, carried whole.
//!
//! [session-view.md]: https://github.com/brave/bravebot/blob/main/docs/specs/session-view.md

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RowKind {
    Prompt,
    Narration,
    Quarantined,
    Approval,
    Reply,
    Error,
    Activity,
}

/// A replacement at a stable position. `data` is the existing wire payload, without reshaping.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Row {
    pub id: u64,
    pub turn: u64,
    pub kind: RowKind,
    pub event: Option<String>,
    pub data: Value,
    pub resolved: bool,
}

/// The exact question displayed. Unsupported kinds require a legacy local client.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pending {
    pub row: u64,
    pub request: u64,
    pub kind: String,
    pub supported: bool,
    pub data: Value,
}

/// Initial state or a patch: replace listed rows and every status field, in sequence order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Update {
    pub sequence: u64,
    pub turn: u64,
    /// What a cancel names to stop the turn on screen (RPCVIEW-6); 0 before any turn has started.
    pub target: u64,
    pub status: Status,
    pub pending: Option<Pending>,
    pub rows: Vec<Row>,
    /// How many rows, from the first, the view no longer keeps. A client leaves those out too.
    pub omitted: u64,
    /// The name the person gave the host's client that sent the last send, answer, trust answer or
    /// cancel that took effect. Null when the last change was a refusal made because a client left, and
    /// before any client has acted.
    #[serde(default)]
    pub actor: Option<String>,
}
