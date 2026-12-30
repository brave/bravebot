// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The questions a turn waits on, read from the bridge's payloads into what their cards show.
//!
//! A payload reads completely or not at all. Each struct takes every field the bridge sends for
//! its kind: a field the card draws is read into a typed field, and a field it does not draw is
//! named as left out with the reason. A field that is neither, a field that is missing, which
//! includes one the bridge sends as `null`, or a field of another type makes the payload
//! unreadable, and an unreadable question is shown as one that cannot be answered here, never as a
//! part of its card. So a field the bridge comes to send cannot be
//! left off a card unnoticed.

use serde::Deserialize;
use serde_json::Value;

/// A field the bridge sends that the card does not draw. Each use says why. Any value reads, and
/// none is kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Ignored;

impl<'de> Deserialize<'de> for Ignored {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(deserializer).map(|_| Self)
    }
}

pub(crate) type LeftOut = Option<Ignored>;

/// How a question reads for its card.
#[derive(Debug, Clone, PartialEq)]
pub enum Asked {
    /// The question, with everything its card shows.
    Card(Box<Question>),
    /// The host does not send this device the question, and it is answered on the computer
    /// (HOST-16). Its card offers no answer.
    AnsweredElsewhere,
    /// The payload does not read completely, is of a kind this client does not know, or names
    /// another request than the one the view says is waiting, or the question is of a kind the
    /// view says only a local client may answer. Its card offers no answer.
    Unanswerable,
}

/// A question's card, by its kind.
#[derive(Debug, Clone, PartialEq)]
pub enum Question {
    Write(Write),
    Run(Run),
    Fetch(Fetch),
    Ask(Ask),
    Output(Output),
    Vouch(Vouch),
    Vet(Vet),
    Server(Server),
    Exposure(Exposure),
    Host(Host),
    Manifest(Manifest),
    McpServer(McpServer),
    McpTools(McpTools),
    McpCall(McpCall),
    McpMove(McpMove),
    PluginHook(PluginHook),
}

impl Question {
    /// The request the payload says it is.
    pub fn request(&self) -> u64 {
        match self {
            Self::Write(q) => q.request,
            Self::Run(q) => q.request,
            Self::Fetch(q) => q.request,
            Self::Ask(q) => q.request,
            Self::Output(q) => q.request,
            Self::Vouch(q) => q.request,
            Self::Vet(q) => q.request,
            Self::Server(q) => q.request,
            Self::Exposure(q) => q.request,
            Self::Host(q) => q.request,
            Self::Manifest(q) => q.request,
            Self::McpServer(q) => q.request,
            Self::McpTools(q) => q.request,
            Self::McpCall(q) => q.request,
            Self::McpMove(q) => q.request,
            Self::PluginHook(q) => q.request,
        }
    }
}

/// The question waiting in a view, read for its card.
///
/// `kind`, `request` and `supported` are the view's own, which the bridge writes and no content
/// does. A payload that names another request is unanswerable, so an answer always goes to the
/// request the view named, and so is a question of a kind the view says no client of a view may
/// answer, which only a local client can.
pub fn waiting(pending: &bravebot_view_wire::Pending) -> Asked {
    match read(&pending.kind, &pending.data, Some(pending.request)) {
        Asked::Card(_) if !pending.supported => Asked::Unanswerable,
        asked => asked,
    }
}

/// A question as a transcript row keeps it, by the kind its event names, such as `confirm` for
/// `confirm.request`.
///
/// For drawing the row only. A card read here says what was asked, not that it can be answered:
/// only [`waiting`] reads the question the view says is waiting, with the view's request and
/// whether a client of a view may answer it.
pub fn asked(kind: &str, data: &Value) -> Asked {
    read(kind, data, None)
}

/// Whether a payload is the placeholder the host sends a device in place of content
/// (HOST-16): `{"withheld":true}`, with `"answer":"on the computer"` for a question.
pub fn is_withheld(data: &Value) -> bool {
    data.get("withheld") == Some(&Value::Bool(true))
}

fn read(kind: &str, data: &Value, expected: Option<u64>) -> Asked {
    if is_withheld(data) {
        return Asked::AnsweredElsewhere;
    }
    let question = match kind {
        "confirm" => parsed(data).map(Question::Write),
        "run" => parsed(data).filter(Run::complete).map(Question::Run),
        "fetch" => parsed(data).map(Question::Fetch),
        "ask" => parsed(data).map(Question::Ask),
        "output" => parsed(data).map(Question::Output),
        "vouch" => parsed(data).map(Question::Vouch),
        "vet" => parsed(data).map(Question::Vet),
        "server" => parsed(data).map(Question::Server),
        "exposure" => parsed(data).map(Question::Exposure),
        "host" => parsed(data).map(Question::Host),
        "manifest" => parsed(data).map(Question::Manifest),
        "mcp-server" => parsed(data).map(Question::McpServer),
        "mcp-tools" => parsed(data).map(Question::McpTools),
        "mcp-call" => parsed(data).map(Question::McpCall),
        "mcp-move" => parsed(data).map(Question::McpMove),
        "plugin-hook" => parsed(data).map(Question::PluginHook),
        _ => None,
    };
    match question {
        Some(question) if expected.is_none_or(|request| request == question.request()) => {
            Asked::Card(Box::new(question))
        }
        _ => Asked::Unanswerable,
    }
}

/// Reads a field the bridge always sends, which may be `null`. A field read through it must be in
/// the payload: one that is missing makes the payload unreadable, where serde would read a missing
/// `Option` as `None`.
pub(crate) fn sent<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

pub(crate) fn parsed<T: serde::de::DeserializeOwned>(data: &Value) -> Option<T> {
    T::deserialize(data).ok()
}

/// Which way a label's integrity points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Integrity {
    Trusted,
    Untrusted,
}

/// Which way a label's confidentiality points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidentiality {
    Public,
    Private,
}

/// A label's two axes, named by the bridge so the card draws them without reading the short form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelAxes {
    pub integrity: Integrity,
    pub confidentiality: Confidentiality,
}

/// What an advisory check of content said. Advice for the person, never an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Safe,
    Unsafe,
    Inconclusive,
}

/// An advisory check of content, with the reason it gave and the label that reason carries.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Vetting {
    pub verdict: Verdict,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub reason: Option<String>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub label: Option<String>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub label_axes: Option<LabelAxes>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub detail: Option<String>,
}

/// What a line or a request reaches that nothing holds: the kind and the word that named it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ambient {
    pub authority: String,
    pub named: String,
}

/// One line of a write's condensed diff.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Kept {
        text: String,
    },
    Added {
        text: String,
    },
    Removed {
        text: String,
    },
    /// Lines left out between two shown, and how many.
    Elided {
        lines: u64,
    },
}

/// What a write does to the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    Create,
    Overwrite,
    Edit,
    Remove,
}

/// An isolated reader's remark on a write, always untrusted.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Remark {
    pub preview: Vec<String>,
    pub lines: u64,
    pub label: String,
    pub label_axes: LabelAxes,
}

/// A write to a file (`confirm.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a field of the bridge's payload, which the card draws on its own"
)]
pub struct Write {
    pub request: u64,
    /// Left out: the card draws `shown_path`, the same path spelled for a person (PROMPT-1), so a
    /// name that would read as another is marked.
    #[serde(deserialize_with = "crate::questions::sent")]
    path: LeftOut,
    pub shown_path: String,
    pub intent: Intent,
    pub untrusted: bool,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub remark: Option<Remark>,
    pub credentials: Vec<String>,
    pub written_since_checkout: bool,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub line_endings: Option<String>,
    pub hidden: u64,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub hidden_note: Option<String>,
    /// Left out: a write that sends a request to an external service is never put to a device
    /// (IMAGEGEN-6), so no card draws it. Read so that the payload the bridge writes still reads.
    #[serde(deserialize_with = "crate::questions::sent")]
    outgoing: LeftOut,
    pub existing: bool,
    pub added: u64,
    pub removed: u64,
    pub exact: bool,
    pub changes: Vec<Change>,
}

/// One step of a command line.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Stage {
    pub program: String,
    /// Left out: the card draws `shown_binary`, the file the step runs spelled for a person.
    #[serde(deserialize_with = "crate::questions::sent")]
    resolved: LeftOut,
    /// Left out, as `resolved` is.
    #[serde(deserialize_with = "crate::questions::sent")]
    binary: LeftOut,
    pub shown_binary: String,
    /// Left out, as `resolved` is.
    #[serde(deserialize_with = "crate::questions::sent")]
    started_as: LeftOut,
    pub args: Vec<String>,
    pub display: String,
}

/// A command a remembered yes would vouch for.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vouched {
    pub program: String,
    pub args: Vec<String>,
    pub display: String,
}

/// What a command's steps are confined to, in the agent's sentences.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Confinement {
    pub heading: String,
    /// Left out: the card draws `shown_directories`, the same paths spelled for a person.
    #[serde(deserialize_with = "crate::questions::sent")]
    directories: LeftOut,
    pub shown_directories: Vec<String>,
    pub sentences: Vec<String>,
}

/// A command line (`run.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a field of the bridge's payload, which the card draws on its own"
)]
pub struct Run {
    pub request: u64,
    pub stages: Vec<Stage>,
    /// Left out: the card draws `shown_directory`, the same path spelled for a person.
    #[serde(deserialize_with = "crate::questions::sent")]
    directory: LeftOut,
    pub shown_directory: String,
    pub line: String,
    pub plan: String,
    /// Left out: the card draws `shown_writes`, the same paths spelled for a person.
    #[serde(deserialize_with = "crate::questions::sent")]
    writes: LeftOut,
    pub shown_writes: Vec<String>,
    pub protected: bool,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub stdin: Option<String>,
    pub releases_private: bool,
    /// Whether the line carries a value the person registered as private (CRED-27).
    pub private_value: bool,
    pub requested_scopes: Vec<String>,
    pub can_be_remembered: bool,
    pub ambient: Vec<Ambient>,
    pub vouches: Vec<Vouched>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub confinement: Option<Confinement>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub not_sandboxed: Option<String>,
    pub unconfined: bool,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub unconfined_note: Option<String>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub not_remembered_note: Option<String>,
    pub summary: String,
}

impl Run {
    /// A command is either confined or comes with the sentence saying it is not, and never both,
    /// which would be a card that says two things about it. One the planner asked to run with no
    /// sandbox comes with the sentence saying so.
    fn complete(&self) -> bool {
        self.confinement.is_some() != self.not_sandboxed.is_some()
            && (!self.unconfined || self.unconfined_note.is_some())
    }
}

/// An address to fetch (`fetch.request`). `host` is the agent's parse of `url`, and is what a
/// yes agrees to talk to.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Fetch {
    pub request: u64,
    pub url: String,
    pub host: String,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub redirected_from: Option<String>,
    /// Whether the card may offer to keep the host for the rest of the session.
    pub may_session: bool,
    /// Whether the URL carries a value the person registered as private (CRED-27).
    pub private_value: bool,
    pub ambient: Vec<Ambient>,
    pub summary: String,
}

/// One choice of a question the agent asks.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskRow {
    pub index: u64,
    pub label: String,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub detail: Option<String>,
}

/// One question of a series the agent asks.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskPrompt {
    pub header: String,
    pub question: String,
    pub multiple: bool,
    pub key: String,
    /// Where the question stands in the series, as the picker's title says it. None for a series
    /// of one.
    #[serde(deserialize_with = "crate::questions::sent")]
    pub place: Option<String>,
    /// Whether settling this question ends the series.
    pub last: bool,
    pub rows: Vec<AskRow>,
}

/// The agent's questions (`ask.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    pub request: u64,
    /// True only for the planner's own `ask_user`. An editor reads it to tell those from a plan, a
    /// spend limit and a rule; a card draws every question the same way and ignores it.
    #[serde(default, rename = "closesWhenIdle")]
    pub closes_when_idle: bool,
    pub prompts: Vec<AskPrompt>,
}

/// A command's output the planner asks to read (`output.request`). The output is here in full,
/// with each character that draws as nothing already written out.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Output {
    pub request: u64,
    pub command: String,
    pub reference: String,
    pub lines: u64,
    pub hidden: u64,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub hidden_note: Option<String>,
    pub output: String,
    pub label: String,
    pub label_axes: LabelAxes,
    pub vetting: Vetting,
    pub summary: String,
}

/// A file nobody vouched for that the planner asks to read (`vouch.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Vouch {
    pub request: u64,
    /// Left out: the card draws `shown_path`, the same path spelled for a person.
    #[serde(deserialize_with = "crate::questions::sent")]
    path: LeftOut,
    pub shown_path: String,
    /// Left out: the card draws `shown_rule`, the same pattern spelled for a person.
    #[serde(deserialize_with = "crate::questions::sent")]
    rule: LeftOut,
    pub shown_rule: String,
    pub preview: String,
    pub label: String,
    pub label_axes: LabelAxes,
    pub truncated: bool,
    pub hidden: u64,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub hidden_note: Option<String>,
    pub vetting: Vetting,
}

/// A picture or a document a vetted read holds, by the driver's copy of it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picture {
    pub path: String,
    pub media: String,
    pub bytes: u64,
}

/// A vetted read put to the person (`vet.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Vet {
    pub request: u64,
    pub origin: String,
    pub expects: String,
    pub summary: String,
    pub content: String,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub label: Option<String>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub label_axes: Option<LabelAxes>,
    pub lines: u64,
    pub hidden: u64,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub hidden_note: Option<String>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub picture: Option<Picture>,
    pub vetting: Vetting,
}

/// A language server to start (`server.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Server {
    pub request: u64,
    pub language: String,
    pub program: String,
    pub args: Vec<String>,
    pub arguments_line: String,
    pub workspace: String,
    pub runs_build_tooling: bool,
    pub declared: bool,
    pub summary: String,
}

/// A vouched file the scan found a credential in (`exposure.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Exposure {
    pub request: u64,
    /// Left out: the card draws `shown_path`, the same path spelled for a person.
    #[serde(deserialize_with = "crate::questions::sent")]
    path: LeftOut,
    pub shown_path: String,
    pub credentials: Vec<String>,
    pub summary: String,
}

/// Hosts a confined program tried to reach (`host.request`). The names are the program's.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Host {
    pub request: u64,
    pub hosts: Vec<String>,
}

/// A frozen plan a manifest run is about to walk (`manifest.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub request: u64,
    pub task: String,
    pub title: String,
    pub steps: Vec<String>,
}

/// A variable an MCP server receives, and whether its value is stored.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variable {
    pub name: String,
    pub stored: bool,
}

/// Whether to use an MCP server a project requests (`mcp-server.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct McpServer {
    pub request: u64,
    pub alias: String,
    pub transport: String,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub command: Option<Vec<String>>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub url: Option<String>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub program: Option<String>,
    pub variables: Vec<Variable>,
    pub reads: Vec<String>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub directory: Option<String>,
    pub digest: String,
    pub requested_by: String,
    pub changed: bool,
    pub lines: Vec<String>,
    pub fetching: Vec<String>,
}

/// One argument of a listed tool, in the client's words, and the values the server says it takes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolArgument {
    pub text: String,
    pub choices: Vec<String>,
}

/// A tool an MCP server lists.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub name: String,
    pub arguments: Vec<ToolArgument>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub description: Option<String>,
    pub read_only: bool,
}

/// The tools an MCP server lists, before any is offered to the model (`mcp-tools.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpTools {
    pub request: u64,
    pub alias: String,
    pub tools: Vec<Tool>,
    pub refused: u64,
    pub withheld: u64,
    pub vetting: Vetting,
}

/// One argument of a call, by its name and its value as JSON.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallArgument {
    pub name: String,
    pub value: String,
}

/// One call to an MCP server's tool (`mcp-call.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct McpCall {
    pub request: u64,
    pub alias: String,
    pub tool: String,
    pub name: String,
    pub arguments: Vec<CallArgument>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub description: Option<String>,
    pub may_stand: bool,
    pub asked_for_private_arguments: bool,
    pub asked_by_a_class: bool,
    pub also: Vec<Vec<CallArgument>>,
}

/// A remote MCP server whose reply pointed somewhere it is not declared (`mcp-move.request`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct McpMove {
    pub request: u64,
    pub alias: String,
    pub declared: String,
    pub destination: String,
    pub authority: String,
    pub may_record: bool,
}

/// A plugin's hook about to run for the first time (`plugin-hook.request`). The plugin's name
/// and each word have each character that draws as nothing already written out.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginHook {
    pub request: u64,
    pub plugin: String,
    pub moment: String,
    pub argv: Vec<String>,
    pub records: bool,
    pub hidden: u64,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub hidden_note: Option<String>,
}

/// The question a session opens with: whether to trust its directory (`trust.request`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Trust {
    /// Left out: the card draws `shown_directory`, the same path spelled for a person.
    #[serde(deserialize_with = "crate::questions::sent")]
    directory: LeftOut,
    pub shown_directory: String,
    /// The record a yes is kept in. The card draws `shown_keeping`; this is read only to check
    /// that the two are there together.
    #[serde(deserialize_with = "crate::questions::sent")]
    keeping: Option<String>,
    #[serde(deserialize_with = "crate::questions::sent")]
    pub shown_keeping: Option<String>,
    /// What a yes grants beyond the files. None where the host does not tell a device that a yes
    /// runs confined lines unasked, which is every device today.
    #[serde(deserialize_with = "crate::questions::sent")]
    pub confined_lines: Option<String>,
}

/// The startup question, read for its card, or none where it does not read completely or names
/// a record without its spelling or a spelling without its record.
pub fn trust(data: &Value) -> Option<Trust> {
    parsed::<Trust>(data).filter(|trust| trust.keeping.is_some() == trust.shown_keeping.is_some())
}
