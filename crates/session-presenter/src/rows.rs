// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! A transcript's rows, read from the bridge's payloads into what each row shows.
//!
//! The row's kind and event are the view's own. The payload reads completely or the row is shown
//! as one this client cannot read, in its place. A row the host sends a device as a placeholder
//! (HOST-16) keeps its place too, and is shown as content this device is not sent.

use bravebot_view_wire::{Row, RowKind};
use serde::Deserialize;

use crate::questions::{self, Asked, LabelAxes, LeftOut, parsed};

/// What a row shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Shows {
    Prompt(Said),
    Narration(Narration),
    Quarantined(Shown),
    Approval(Asked),
    Reply(Reply),
    Error(Failure),
    Activity(Activity),
    /// Content the host does not send this device, such as a preview nobody vouched for (HOST-16).
    Withheld,
    /// A payload this client cannot read completely.
    Unreadable,
}

/// What `row` shows.
pub fn shows(row: &Row) -> Shows {
    if row.kind == RowKind::Approval {
        let kind = row
            .event
            .as_deref()
            .and_then(|event| event.strip_suffix(".request"))
            .unwrap_or("");
        return Shows::Approval(questions::asked(kind, &row.data));
    }
    if questions::is_withheld(&row.data) {
        return Shows::Withheld;
    }
    let read = match row.kind {
        RowKind::Prompt => parsed(&row.data).map(Shows::Prompt),
        RowKind::Narration => parsed(&row.data).map(Shows::Narration),
        RowKind::Quarantined => parsed(&row.data).map(Shows::Quarantined),
        RowKind::Reply => parsed(&row.data).map(Shows::Reply),
        RowKind::Error => parsed(&row.data).map(Shows::Error),
        RowKind::Activity => parsed(&row.data).map(Shows::Activity),
        RowKind::Approval => None,
    };
    read.unwrap_or(Shows::Unreadable)
}

/// Which definition a prompt was addressed to.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Address {
    pub definition: String,
    /// Whether it is the definition the session stands under, rather than one named for the turn.
    pub standing: bool,
    pub at: Option<u64>,
}

/// Which way a message between sessions went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    From,
    To,
}

/// What started a turn: the person's words, or a prompt the agent composed, by its tag.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Said {
    User {
        text: String,
        address: Option<Address>,
    },
    Attached {
        path: String,
    },
    Watch {
        number: u64,
        path: String,
    },
    Consolidation {},
    Vetted {
        reference: String,
        media: String,
    },
    SessionMessage {
        direction: Direction,
        heading: String,
        #[serde(deserialize_with = "crate::questions::sent")]
        kept: Option<String>,
        session: String,
        name: String,
        label: String,
        #[serde(deserialize_with = "crate::questions::sent")]
        text: Option<String>,
    },
}

/// A line the agent said about what it is doing.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Narration {
    pub text: String,
    /// The command a narration names, where it names one.
    pub command: Option<String>,
}

/// What reaches a quarantined content's preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    NotThePlanner,
    NoModel,
}

/// Content released for a screen and stopping there: a preview of at most twelve lines, and how
/// many lines there are.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Shown {
    pub origin: String,
    pub reach: Reach,
    pub label: String,
    pub label_axes: LabelAxes,
    pub preview: Vec<String>,
    pub lines: u64,
}

/// The reply that ended a turn (`turn.done`). The row shows the reply. The rest is the session's
/// accounting, which other screens show from the view and the session's own answers.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub reply: String,
}

/// Why a turn failed (`turn.error`): the kind of ending, and the sentences the card says, which
/// are the agent's catalog's. Each of those must be there, `null` where it has nothing to say. The
/// rest is the session's accounting, as on a reply, and is not read.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub kind: String,
    /// The agent's line for a request that did not get through or a reply that stopped.
    #[serde(deserialize_with = "crate::questions::sent")]
    pub failure_message: Option<String>,
    /// The words in `failure_message` that are a command or a setting.
    #[serde(deserialize_with = "crate::questions::sent")]
    pub failure_codes: Option<Vec<String>>,
    /// What is wrong with the account the model is reached through, and the command that fixes it.
    #[serde(deserialize_with = "crate::questions::sent")]
    pub account_message: Option<String>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub account_command: Option<String>,
}

/// One line of a write's diff, as an activity carries it.
pub use crate::questions::Change;

/// A call the turn made (`tool.started`, and `tool.finished` in its place).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Activity {
    /// Left out: the view pairs a start with its finish by it, and the row is already the pair.
    #[serde(deserialize_with = "crate::questions::sent")]
    call: LeftOut,
    pub verb: String,
    /// Left out: the row draws `shown_target`, the same target spelled for a person (PROMPT-1).
    #[serde(deserialize_with = "crate::questions::sent")]
    target: LeftOut,
    pub shown_target: String,
    pub shown_file: String,
    /// Left out: the protocol `kind` and `locations` an editor speaking ACP is sent are built from
    /// this field, and a phone's card draws none of it (ACP-14).
    #[serde(deserialize_with = "crate::questions::sent")]
    tool: LeftOut,
    /// Left out, for the reason `tool` is.
    #[serde(deserialize_with = "crate::questions::sent")]
    names_a_file: LeftOut,
    pub why: String,
    /// None while the call runs.
    #[serde(deserialize_with = "crate::questions::sent")]
    pub note: Option<String>,
    pub failed: bool,
    pub untrusted: bool,
    pub changes: Vec<Change>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub waited_seconds: Option<u64>,
}
