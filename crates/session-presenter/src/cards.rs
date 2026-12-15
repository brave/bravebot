// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cards of the questions a phone answers, with every field a person decides on as segments.
//!
//! A card draws a path, a directory or a program by the spelling the bridge sent for a person,
//! never by the value it holds, so a name that would read as another is marked. Every word from
//! the agent or from outside is a segment, so a character that could hide, reorder or forge what
//! is shown is marked wherever it is drawn.

use crate::local::PromptAnswer;
use crate::questions::{Ambient, Ask, Change, Fetch, Intent, LabelAxes, Run, Trust, Write};
use crate::text::{self, Layout, Segment};

fn one(text_: &str) -> Vec<Segment> {
    text::segments(text_, Layout::OneLine)
}

fn lines(text_: &str) -> Vec<Segment> {
    text::segments(text_, Layout::Lines)
}

fn all(texts: &[String]) -> Vec<Vec<Segment>> {
    texts.iter().map(|text_| one(text_)).collect()
}

/// One line of a write's diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeLine {
    Kept(Vec<Segment>),
    Added(Vec<Segment>),
    Removed(Vec<Segment>),
    /// Unchanged lines left out between two shown, and how many.
    Elided(u64),
}

pub(crate) fn change_lines(changes: &[Change]) -> Vec<ChangeLine> {
    changes
        .iter()
        .map(|change| match change {
            Change::Kept { text } => ChangeLine::Kept(one(text)),
            Change::Added { text } => ChangeLine::Added(one(text)),
            Change::Removed { text } => ChangeLine::Removed(one(text)),
            Change::Elided { lines } => ChangeLine::Elided(*lines),
        })
        .collect()
}

/// An isolated reader's remark on a write, always untrusted, with its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemarkCard {
    pub preview: Vec<Vec<Segment>>,
    pub lines: u64,
    pub label: Vec<Segment>,
    pub axes: LabelAxes,
}

/// A write to a file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a field of the write that the card draws on its own"
)]
pub struct WriteCard {
    pub intent: Intent,
    /// The file, spelled for a person.
    pub path: Vec<Segment>,
    /// The file exists, and the write changes it.
    pub existing: bool,
    pub added: u64,
    pub removed: u64,
    /// False where the counts and the diff are an approximation.
    pub exact: bool,
    pub changes: Vec<ChangeLine>,
    pub credentials: Vec<Vec<Segment>>,
    pub line_endings: Option<Vec<Segment>>,
    /// The file was written after the checkout this change was made from.
    pub written_since_checkout: bool,
    pub remark: Option<RemarkCard>,
    /// The text came from outside and nobody vouched for it, which the card marks in words.
    pub untrusted: bool,
    /// How many characters in the changed lines draw as nothing, already written out, and the
    /// agent's sentence that says so.
    pub hidden: u64,
    pub hidden_note: Option<Vec<Segment>>,
}

impl From<&Write> for WriteCard {
    fn from(write: &Write) -> Self {
        Self {
            intent: write.intent,
            path: one(&write.shown_path),
            existing: write.existing,
            added: write.added,
            removed: write.removed,
            exact: write.exact,
            changes: change_lines(&write.changes),
            credentials: all(&write.credentials),
            line_endings: write.line_endings.as_deref().map(one),
            written_since_checkout: write.written_since_checkout,
            remark: write.remark.as_ref().map(|remark| RemarkCard {
                preview: all(&remark.preview),
                lines: remark.lines,
                label: one(&remark.label),
                axes: remark.label_axes,
            }),
            untrusted: write.untrusted,
            hidden: write.hidden,
            hidden_note: write.hidden_note.as_deref().map(lines),
        }
    }
}

/// One step of a command line: how it is written, the name it starts with, and the file it runs,
/// spelled for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageCard {
    pub display: Vec<Segment>,
    pub program: Vec<Segment>,
    pub runs: Vec<Segment>,
}

/// What a command reaches that nothing holds: the kind and the word that named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmbientCard {
    pub authority: Vec<Segment>,
    pub named: Vec<Segment>,
}

fn ambient(ambient: &[Ambient]) -> Vec<AmbientCard> {
    ambient
        .iter()
        .map(|spent| AmbientCard {
            authority: one(&spent.authority),
            named: one(&spent.named),
        })
        .collect()
}

/// What a command's steps are confined to, in the agent's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfinementCard {
    pub heading: Vec<Segment>,
    pub directories: Vec<Vec<Segment>>,
    pub sentences: Vec<Vec<Segment>>,
}

/// A command line. A yes here covers this run only: the phone never offers to remember one, so a
/// command's standing answers are not drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCard {
    pub summary: Vec<Segment>,
    /// The line as the planner wrote it.
    pub line: Vec<Segment>,
    /// The plan it compiled to, where that reads otherwise than the line.
    pub plan: Option<Vec<Segment>>,
    pub stages: Vec<StageCard>,
    pub directory: Vec<Segment>,
    pub writes: Vec<Vec<Segment>>,
    /// A destination is a protected path.
    pub protected: bool,
    pub stdin: Option<Vec<Segment>>,
    /// Running it hands the person's private data to a program.
    pub releases_private: bool,
    /// The line carries a value the person registered as private, which is why it is asked.
    pub private_value: bool,
    /// The credential scopes and toolchains the planner asked the line to be lent.
    pub requested_scopes: Vec<Vec<Segment>>,
    pub ambient: Vec<AmbientCard>,
    /// What confines it, or the agent's sentence saying nothing does.
    pub confinement: Result<ConfinementCard, Vec<Segment>>,
    /// The planner asked to run it with no sandbox, and the agent's sentence saying so.
    pub unconfined: Option<Vec<Segment>>,
}

impl From<&Run> for RunCard {
    fn from(run: &Run) -> Self {
        let confinement = match (&run.confinement, &run.not_sandboxed) {
            (Some(confined), _) => Ok(ConfinementCard {
                heading: one(&confined.heading),
                directories: all(&confined.shown_directories),
                sentences: confined
                    .sentences
                    .iter()
                    .map(|sentence| lines(sentence))
                    .collect(),
            }),
            (None, sentence) => Err(lines(sentence.as_deref().unwrap_or(""))),
        };
        Self {
            summary: lines(&run.summary),
            line: one(&run.line),
            plan: (run.plan != run.line).then(|| one(&run.plan)),
            stages: run
                .stages
                .iter()
                .map(|stage| StageCard {
                    display: one(&stage.display),
                    program: one(&stage.program),
                    runs: one(&stage.shown_binary),
                })
                .collect(),
            directory: one(&run.shown_directory),
            writes: all(&run.shown_writes),
            protected: run.protected,
            stdin: run.stdin.as_deref().map(lines),
            releases_private: run.releases_private,
            private_value: run.private_value,
            requested_scopes: all(&run.requested_scopes),
            ambient: ambient(&run.ambient),
            confinement,
            unconfined: run
                .unconfined
                .then(|| run.unconfined_note.as_deref().map(lines))
                .flatten(),
        }
    }
}

/// An address to fetch. `host` is what a yes agrees to talk to, apart from the address as sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchCard {
    pub summary: Vec<Segment>,
    pub host: Vec<Segment>,
    pub url: Vec<Segment>,
    /// The address a redirect led from.
    pub redirected_from: Option<Vec<Segment>>,
    pub ambient: Vec<AmbientCard>,
    /// Whether the card may offer to keep the host for the rest of the session.
    pub may_session: bool,
    /// The address carries a value the person registered as private, which is why it is asked.
    pub private_value: bool,
}

impl From<&Fetch> for FetchCard {
    fn from(fetch: &Fetch) -> Self {
        Self {
            summary: lines(&fetch.summary),
            host: one(&fetch.host),
            url: one(&fetch.url),
            redirected_from: fetch.redirected_from.as_deref().map(one),
            ambient: ambient(&fetch.ambient),
            may_session: fetch.may_session,
            private_value: fetch.private_value,
        }
    }
}

/// One choice of a question the agent asks, by the index an answer names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceCard {
    pub index: u64,
    pub label: Vec<Segment>,
    pub detail: Option<Vec<Segment>>,
}

/// One of the agent's questions. Its answer is kept by its place in the series, not its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptCard {
    pub header: Vec<Segment>,
    pub question: Vec<Segment>,
    /// More than one choice may be taken.
    pub multiple: bool,
    /// Where it stands in the series, as the agent says it.
    pub place: Option<Vec<Segment>>,
    pub last: bool,
    pub choices: Vec<ChoiceCard>,
    /// The person's answer so far: what the card shows is what is sent.
    pub answer: PromptAnswer,
}

/// The agent's questions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskCard {
    pub prompts: Vec<PromptCard>,
    /// Whether some question has an answer, so the answers may be sent. Declining needs none.
    pub answered: bool,
}

impl From<&Ask> for AskCard {
    fn from(ask: &Ask) -> Self {
        Self {
            prompts: ask
                .prompts
                .iter()
                .map(|prompt| PromptCard {
                    header: one(&prompt.header),
                    question: lines(&prompt.question),
                    multiple: prompt.multiple,
                    place: prompt.place.as_deref().map(one),
                    last: prompt.last,
                    choices: prompt
                        .rows
                        .iter()
                        .map(|row| ChoiceCard {
                            index: row.index,
                            label: one(&row.label),
                            detail: row.detail.as_deref().map(lines),
                        })
                        .collect(),
                    answer: PromptAnswer::None,
                })
                .collect(),
            answered: false,
        }
    }
}

/// The question a session opens with: whether to trust its directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustCard {
    pub directory: Vec<Segment>,
    /// The record a yes is kept in, spelled for a person; none where a yes is not kept.
    pub keeping: Option<Vec<Segment>>,
    /// What a yes grants beyond the files, where the host tells this connection.
    pub confined_lines: Option<Vec<Segment>>,
}

impl From<&Trust> for TrustCard {
    fn from(trust: &Trust) -> Self {
        Self {
            directory: one(&trust.shown_directory),
            keeping: trust.shown_keeping.as_deref().map(one),
            confined_lines: trust.confined_lines.as_deref().map(lines),
        }
    }
}
