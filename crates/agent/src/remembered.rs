//! Where the command lines somebody asked to be remembered past the session are kept.
//!
//! One file per working directory under `~/.bravebot/remembered`, keyed the way the session store
//! is keyed ([`crate::home::key_for`]), so every session begun in a directory reads the answers
//! given in that directory and no others. What `make check` does depends on the tree it runs in,
//! and the person answered about one tree.
//!
//! [`bravebot_core::remembered`] is what an entry means and what it covers. This module is the
//! file: how an entry is spelled, when it is read, and what happens when it cannot be.
//!
//! # One line per entry, appended
//!
//! The file is JSON, one object per line. An entry is added rather than the file rewritten, so two
//! sessions open in one directory cannot lose each other's answers, and a turn running ten
//! delegates has ten writers of one file rather than ten copies of it.
//!
//! An unreadable line is skipped and the rest of the file still answers. A file written by a later
//! build, a half-written line from a disk that filled, a file somebody edited by hand: none of them
//! should turn every run in a directory into a prompt, and none of them should make a line cover
//! something it is not. Skipping is both.
//!
//! # Everything degrades to asking
//!
//! No home, an unreadable file, a write that fails: each of them means the record says nothing, and
//! a record that says nothing is a session that asks, which is what a session did before this
//! existed. Nothing here fails a run.
//!
//! # What is not written
//!
//! Nothing a program printed. What goes into the file is the argument list a person read at the
//! prompt, which is the driver's own compiled plan and trusted and public before it reaches any
//! gate, and the identifier of the session they pressed the key in.
//!
//! Nothing a write held either. A file a person agreed may hold a credential is recorded by where
//! it is, which they read at the write prompt, and never by what was written to it.

use bravebot_core::command::{Route, Spelling};
use bravebot_core::remembered::{
    OptionValue, Remembered, RememberedArg, RememberedLine, RememberedOption, RememberedStep,
    Scope, Shape, scopes,
};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The directory the per-directory records live in, inside the state directory.
const REMEMBERED: &str = "remembered";

/// Whether this session may add a line to a record.
///
/// False in a session that adds nothing to `~/.bravebot`, which keeps a closed list of what still
/// reaches the filesystem and this is not on it. So the key that records an answer is not offered
/// there, and a front end answering with it anyway writes nothing.
///
/// Reading is unchanged, which is why this is about adding rather than about the record existing:
/// a private session still runs a line an earlier session recorded without asking, for the reason
/// it still reads the model and the theme somebody chose. The promise is about what survives a
/// session, not about what the session may know.
pub fn may_be_added_to() -> bool {
    !bravebot_core::incognito::engaged()
}

/// The record for one working directory.
///
/// Holds where the file is rather than what it says: the file belongs to every session begun in
/// the directory, so what it says is read at the moment the question is asked rather than kept.
#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
    /// The directory the entries were answered about, written into each one.
    ///
    /// The key is lossy, so two directories whose names reduce to the same segment share a file.
    /// Recording the real path is what lets a reader see which one an entry was answered about,
    /// exactly as the session record holds the path its key was made from. It is also what decides
    /// which entries in a shared file answer for this directory, so it is written as a
    /// [`WrittenPath`] rather than rendered: a rendering of it collides exactly where the key does.
    directory: PathBuf,
}

impl Store {
    /// The record for `directory` inside `home`.
    ///
    /// Takes the state directory rather than resolving it, for the reason everything else in this
    /// crate takes it: a library that reached for `$HOME` behind its callers' backs would make
    /// every test depend on whatever the developer happened to have installed.
    pub fn new(home: &Path, directory: &Path) -> Self {
        crate::home::adopt_earlier_key(&home.join(REMEMBERED), directory, ".jsonl");
        Self {
            path: home
                .join(REMEMBERED)
                .join(format!("{}.jsonl", crate::home::key_for(directory))),
            directory: directory.to_path_buf(),
        }
    }

    /// Where the record is, which is what a prompt offering to write it has to show.
    ///
    /// A person cannot endorse a record they were not shown, and deleting a line from the file is
    /// the way back from having pressed the key.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What the record holds now.
    ///
    /// Read afresh on every call. The file is shared by every session begun in this directory, so a
    /// line recorded a minute ago in another one is covered by this call and a line deleted a
    /// minute ago is not.
    ///
    /// An empty record is the answer for a file that is not there, cannot be read, or holds nothing
    /// this build understands.
    ///
    /// An entry whose spelling of a path names no path is skipped, as an unreadable line is: see
    /// [`WrittenPath`].
    pub fn read(&self) -> Remembered {
        let Ok(contents) = std::fs::read_to_string(&self.path) else {
            return Remembered::new();
        };
        let mut record = Remembered::new();
        for recorded in contents
            .lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| serde_json::from_str::<Recorded>(line).ok())
        {
            match recorded {
                Recorded::Line(entry) => {
                    if entry.directory.to_path().as_ref() != Some(&self.directory) {
                        continue;
                    }
                    if let Some(line) = entry.line.into_line() {
                        record.record(line, entry.session);
                    }
                }
                // One answer, held as the lines it covers. A line this build cannot read leaves the
                // whole scope out rather than a shorter one in: a scope that covered some of what
                // the person answered for would be read back as the whole of it. So does a line
                // that is not one of its group's, since the reading back names the group.
                Recorded::Scope(entry) => {
                    if entry.directory.to_path().as_ref() != Some(&self.directory) {
                        continue;
                    }
                    if let Some((scope, session)) = entry
                        .into_scope()
                        .filter(|(scope, _)| scopes::holds_only_its_group(scope))
                    {
                        record.record_scope(scope, session);
                    }
                }
                // A file outside the directory covers nothing, however it came to be written:
                // nothing here records one, so an entry naming one was put there by hand.
                Recorded::File(entry) => {
                    if entry.directory.to_path().as_ref() != Some(&self.directory) {
                        continue;
                    }
                    if let Some(file) = entry.file.to_path()
                        && file.starts_with(&self.directory)
                    {
                        record.record_file(file, entry.session);
                    }
                }
            }
        }
        record
    }

    /// Add one line to the record, answered in the session named.
    ///
    /// Appended, never rewritten. Best effort: a home that is full or read-only means the answer
    /// does not last past this session, which is the state every answer was in before this existed,
    /// and is not a reason to refuse a run the person has just approved.
    pub fn remember(&self, line: &RememberedLine, session: &str) {
        if !may_be_added_to() {
            return;
        }
        let Some(parent) = self.path.parent() else {
            return;
        };
        if crate::home::create_directory(parent).is_err() {
            return;
        }
        let Ok(mut encoded) = serde_json::to_string(&Written {
            directory: WrittenPath::of(&self.directory),
            session: session.to_string(),
            line: line.into(),
        }) else {
            return;
        };
        encoded.push('\n');
        if let Ok(mut file) = crate::home::append_to_file(&self.path) {
            let _ = file.write_all(encoded.as_bytes());
        }
    }

    /// Add one scope, answered in the session named, as one entry holding every line it covers.
    ///
    /// One entry so that deleting its line from the file takes the whole group back, and so that
    /// two sessions writing at once cannot leave half of it. Appended and best effort, as
    /// [`Store::remember`] is.
    pub fn remember_scope(&self, scope: &Scope, session: &str) {
        if !may_be_added_to() {
            return;
        }
        let Some(parent) = self.path.parent() else {
            return;
        };
        if crate::home::create_directory(parent).is_err() {
            return;
        }
        let Ok(mut encoded) = serde_json::to_string(&WrittenScope {
            directory: WrittenPath::of(&self.directory),
            session: session.to_string(),
            scope: scope.kind.into(),
            repository: scope.repository.clone(),
            lines: scope.lines.iter().map(WrittenLine::from).collect(),
        }) else {
            return;
        };
        encoded.push('\n');
        if let Ok(mut file) = crate::home::append_to_file(&self.path) {
            let _ = file.write_all(encoded.as_bytes());
        }
    }

    /// Add one file a write may create a credential in, answered in the session named.
    ///
    /// Appended and best effort, as [`Store::remember`] is. A file outside the directory is not
    /// written at all: the record is this directory's, and [`Store::read`] would skip it.
    pub fn remember_file(&self, file: &Path, session: &str) {
        if !may_be_added_to() || !file.starts_with(&self.directory) {
            return;
        }
        let Some(parent) = self.path.parent() else {
            return;
        };
        if crate::home::create_directory(parent).is_err() {
            return;
        }
        let Ok(mut encoded) = serde_json::to_string(&WrittenFile {
            directory: WrittenPath::of(&self.directory),
            session: session.to_string(),
            file: WrittenPath::of(file),
        }) else {
            return;
        };
        encoded.push('\n');
        if let Ok(mut record) = crate::home::append_to_file(&self.path) {
            let _ = record.write_all(encoded.as_bytes());
        }
    }
}

/// One line of the record, whichever of the three kinds it is.
///
/// Untagged, because each kind already refuses the other's fields: a line with a `file` is not a
/// [`Written`], one with a `line` is not a [`WrittenFile`], and one with a `scope` is neither. A
/// build that knows only lines reads a file or a scope entry as a line it cannot parse and skips
/// it, which asks.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Recorded {
    Line(Written),
    File(WrittenFile),
    Scope(WrittenScope),
}

/// A scope as it is spelled on disk: the group it names and every line the group expanded to when
/// the person answered, each spelled as a line is.
///
/// The lines are what covers, and the name and the repository are what the reading back says, so
/// the two have to agree: an entry whose lines are not its group's on its repository covers nothing
/// ([`scopes::holds_only_its_group`]). A name this build does not know refuses the whole entry, so a
/// later build's group is asked about rather than read as lines whose purpose this one cannot
/// state.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenScope {
    /// The working directory this answer was given in, in full.
    directory: WrittenPath,
    /// The session the key was pressed in. Decides nothing.
    session: String,
    scope: WrittenScopeKind,
    repository: String,
    lines: Vec<WrittenLine>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
enum WrittenScopeKind {
    #[serde(rename = "read-pull-requests-and-issues")]
    ReadPullRequestsAndIssues,
    #[serde(rename = "read-runs-and-releases")]
    ReadRunsAndReleases,
    #[serde(rename = "triage-pull-requests-and-issues")]
    TriagePullRequestsAndIssues,
}

impl From<scopes::Kind> for WrittenScopeKind {
    fn from(kind: scopes::Kind) -> Self {
        match kind {
            scopes::Kind::ReadPullRequestsAndIssues => Self::ReadPullRequestsAndIssues,
            scopes::Kind::ReadRunsAndReleases => Self::ReadRunsAndReleases,
            scopes::Kind::TriagePullRequestsAndIssues => Self::TriagePullRequestsAndIssues,
        }
    }
}

impl From<WrittenScopeKind> for scopes::Kind {
    fn from(kind: WrittenScopeKind) -> Self {
        match kind {
            WrittenScopeKind::ReadPullRequestsAndIssues => Self::ReadPullRequestsAndIssues,
            WrittenScopeKind::ReadRunsAndReleases => Self::ReadRunsAndReleases,
            WrittenScopeKind::TriagePullRequestsAndIssues => Self::TriagePullRequestsAndIssues,
        }
    }
}

impl WrittenScope {
    /// The scope this entry holds and the session that answered it, or nothing where any of its
    /// lines holds a path nobody can name.
    fn into_scope(self) -> Option<(Scope, String)> {
        let lines = self
            .lines
            .into_iter()
            .map(WrittenLine::into_line)
            .collect::<Option<Vec<_>>>()?;
        Some((
            Scope {
                kind: self.scope.into(),
                repository: self.repository,
                lines,
            },
            self.session,
        ))
    }
}

/// A file a write may create a credential in, as it is spelled on disk.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenFile {
    /// The working directory this answer was given in, in full.
    directory: WrittenPath,
    /// The session the key was pressed in. Decides nothing.
    session: String,
    /// Where the write landed, in full.
    file: WrittenPath,
}

/// One entry as it is spelled on disk.
///
/// Every field of the line is its own field here, which is the difference between this and a rule
/// in the settings file: nothing written down has a spelling that means "any text".
///
/// A field this build does not know refuses the whole entry rather than being passed over, here and
/// in everything below it. A later build that narrows what an entry covers does it by adding a
/// field, and an older build that read such an entry while ignoring that field would run a line
/// unasked that the newer one would have asked about. Refusing is the direction that asks.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    /// The working directory this answer was given about, in full.
    directory: WrittenPath,
    /// The session the key was pressed in. Decides nothing; it is what the reading back says.
    session: String,
    line: WrittenLine,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenLine {
    steps: WrittenShape,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "lowercase", deny_unknown_fields)]
enum WrittenShape {
    Pipeline {
        steps: Vec<WrittenStep>,
    },
    Join {
        left: Box<WrittenShape>,
        joiner: WrittenJoiner,
        right: Box<WrittenShape>,
    },
    Group {
        inner: Box<WrittenShape>,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WrittenJoiner {
    And,
    Or,
    Then,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenStep {
    program: String,
    resolved: WrittenPath,
    /// Absent where the step was started by `resolved` itself. An entry written before this field
    /// existed has none, and the build that wrote it started every program by the file it resolved
    /// to. Written only where the two paths differ, so that build still reads every entry it could
    /// have written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    started_as: Option<WrittenPath>,
    args: Vec<WrittenArg>,
    /// The options a scope's line may be given after its arguments, in any order. Written only
    /// where there are any, so a line `r` recorded reads as it always did, and a build that does not
    /// know the field refuses an entry holding it rather than reading its line without its options.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    options: Vec<WrittenOption>,
    environment: Vec<(String, String)>,
    routes: Vec<WrittenRoute>,
}

/// An option as it is spelled on disk: its flag, what it admits after the flag, and whether the line
/// must carry it. A kind this build does not know fails to read, so the entry covers nothing.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenOption {
    flag: String,
    value: WrittenOptionValue,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    required: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "text",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
enum WrittenOptionValue {
    Flag,
    Literal(String),
    Integer,
    Id,
    Fields,
    OneOf(Vec<String>),
    Name,
}

impl From<&RememberedOption> for WrittenOption {
    fn from(option: &RememberedOption) -> Self {
        let RememberedOption {
            flag,
            value,
            required,
        } = option;
        Self {
            flag: flag.clone(),
            value: match value {
                OptionValue::Flag => WrittenOptionValue::Flag,
                OptionValue::Literal(text) => WrittenOptionValue::Literal(text.clone()),
                OptionValue::Number => WrittenOptionValue::Integer,
                OptionValue::Id => WrittenOptionValue::Id,
                OptionValue::Fields => WrittenOptionValue::Fields,
                OptionValue::OneOf(texts) => WrittenOptionValue::OneOf(texts.clone()),
                OptionValue::Name => WrittenOptionValue::Name,
            },
            required: *required,
        }
    }
}

impl WrittenOption {
    fn into_option(self) -> RememberedOption {
        RememberedOption {
            flag: self.flag,
            value: match self.value {
                WrittenOptionValue::Flag => OptionValue::Flag,
                WrittenOptionValue::Literal(text) => OptionValue::Literal(text),
                WrittenOptionValue::Integer => OptionValue::Number,
                WrittenOptionValue::Id => OptionValue::Id,
                WrittenOptionValue::Fields => OptionValue::Fields,
                WrittenOptionValue::OneOf(texts) => OptionValue::OneOf(texts),
                WrittenOptionValue::Name => OptionValue::Name,
            },
            required: self.required,
        }
    }
}

/// One argument as it is spelled on disk.
///
/// A string for a literal, which is every argument any entry written before slots existed holds.
/// An object for a slot, so a build that knows no slots cannot read an entry holding one as a list
/// of strings, skips it, and covers nothing for it. A slot kind this build does not know fails to
/// read for the same reason.
#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum WrittenArg {
    Text(String),
    Slot(WrittenSlot),
}

/// A slot. `before` and `after` are written only for a number between two texts, and a slot of the
/// plain kind that carries either, or one between two texts that lacks either, fails to read.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenSlot {
    slot: WrittenSlotKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum WrittenSlotKind {
    Integer,
    Id,
    IntegerBetween,
}

impl From<&RememberedArg> for WrittenArg {
    fn from(arg: &RememberedArg) -> Self {
        match arg {
            RememberedArg::Literal(text) => Self::Text(text.clone()),
            RememberedArg::Number => Self::Slot(WrittenSlot {
                slot: WrittenSlotKind::Integer,
                before: None,
                after: None,
            }),
            RememberedArg::Id => Self::Slot(WrittenSlot {
                slot: WrittenSlotKind::Id,
                before: None,
                after: None,
            }),
            RememberedArg::NumberBetween { before, after } => Self::Slot(WrittenSlot {
                slot: WrittenSlotKind::IntegerBetween,
                before: Some(before.clone()),
                after: Some(after.clone()),
            }),
        }
    }
}

impl WrittenArg {
    /// The argument this holds, or nothing for a slot whose kind and texts disagree.
    fn into_arg(self) -> Option<RememberedArg> {
        match self {
            Self::Text(text) => Some(RememberedArg::Literal(text)),
            Self::Slot(WrittenSlot {
                slot: WrittenSlotKind::Integer,
                before: None,
                after: None,
            }) => Some(RememberedArg::Number),
            Self::Slot(WrittenSlot {
                slot: WrittenSlotKind::Id,
                before: None,
                after: None,
            }) => Some(RememberedArg::Id),
            Self::Slot(WrittenSlot {
                slot: WrittenSlotKind::IntegerBetween,
                before: Some(before),
                after: Some(after),
            }) => Some(RememberedArg::NumberBetween { before, after }),
            Self::Slot(_) => None,
        }
    }
}

/// A path as this record spells it.
///
/// A string for a path that has a text spelling, which is every path anybody types and every path
/// any entry written before this field could hold anything else. A list of bytes for a path that has
/// none. Untagged, because JSON already distinguishes a string from a list, so an entry from an
/// earlier build reads back as the path it always named and no spelling can be mistaken for the
/// other.
///
/// [`Spelling`] is why a rendering will not do here, and why a string holding a replacement
/// character names no path: an entry written that way by an earlier build held a rendering of some
/// binary nobody can now identify, and reading it as the path it renders to would answer for a
/// binary the person never approved. Such an entry covers nothing, and this build writes the bytes
/// instead, so nothing it writes is refused when it is read back.
#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum WrittenPath {
    Text(String),
    Bytes(Vec<u8>),
}

impl WrittenPath {
    fn of(path: &Path) -> Self {
        match Spelling::of(path) {
            Spelling::Text(text) => Self::Text(text),
            Spelling::Bytes(bytes) => Self::Bytes(bytes),
        }
    }

    fn to_path(&self) -> Option<PathBuf> {
        match self {
            Self::Text(text) => Spelling::Text(text.clone()),
            Self::Bytes(bytes) => Spelling::Bytes(bytes.clone()),
        }
        .into_path()
    }
}

/// Where one of a step's streams went.
///
/// Spelled out rather than rendered, for the reason every other field is: two routings that render
/// alike are two routings, and a record that could not tell them apart would cover a line whose
/// output went somewhere the person never saw.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "stream", rename_all = "lowercase", deny_unknown_fields)]
enum WrittenRoute {
    Stdout { path: WrittenPath, append: bool },
    Stdin { path: WrittenPath },
    Stderr { path: WrittenPath, append: bool },
    Both { path: WrittenPath },
    StderrToStdout,
}

impl From<&RememberedLine> for WrittenLine {
    fn from(line: &RememberedLine) -> Self {
        Self {
            steps: (&line.steps).into(),
        }
    }
}

impl From<&Shape> for WrittenShape {
    fn from(shape: &Shape) -> Self {
        match shape {
            Shape::Pipeline(steps) => Self::Pipeline {
                steps: steps.iter().map(WrittenStep::from).collect(),
            },
            Shape::Join {
                left,
                joiner,
                right,
            } => Self::Join {
                left: Box::new(left.as_ref().into()),
                joiner: match joiner {
                    bravebot_core::command::Joiner::And => WrittenJoiner::And,
                    bravebot_core::command::Joiner::Or => WrittenJoiner::Or,
                    bravebot_core::command::Joiner::Then => WrittenJoiner::Then,
                },
                right: Box::new(right.as_ref().into()),
            },
            Shape::Group(inner) => Self::Group {
                inner: Box::new(inner.as_ref().into()),
            },
        }
    }
}

impl From<&RememberedStep> for WrittenStep {
    /// Destructured rather than read field by field, so that a field added to the entry stops the
    /// build here instead of being left out of the file. What is written is what is read back and
    /// matched on, so a field missing from this conversion is one the record does not hold and an
    /// entry restored from it covers a line that differs in exactly that field ([RUN-8]).
    ///
    /// [RUN-8]: ../../../docs/specs/tools/run.md
    fn from(step: &RememberedStep) -> Self {
        let RememberedStep {
            program,
            resolved,
            started_as,
            args,
            options,
            environment,
            routes,
        } = step;
        Self {
            program: program.clone(),
            resolved: WrittenPath::of(resolved),
            started_as: (started_as != resolved).then(|| WrittenPath::of(started_as)),
            args: args.iter().map(WrittenArg::from).collect(),
            options: options.iter().map(WrittenOption::from).collect(),
            environment: environment.clone(),
            routes: routes.iter().map(WrittenRoute::from).collect(),
        }
    }
}

impl From<&Route> for WrittenRoute {
    fn from(route: &Route) -> Self {
        let named = WrittenPath::of;
        match route {
            Route::Stdout { path, append } => Self::Stdout {
                path: named(path),
                append: *append,
            },
            Route::Stdin { path } => Self::Stdin { path: named(path) },
            Route::Stderr { path, append } => Self::Stderr {
                path: named(path),
                append: *append,
            },
            Route::Both { path } => Self::Both { path: named(path) },
            Route::StderrToStdout => Self::StderrToStdout,
        }
    }
}

impl WrittenLine {
    /// The line this entry holds, or nothing where it holds a path nobody can name.
    ///
    /// Nothing rather than a line with that path left out or rendered: either would be a shorter
    /// key, and a shorter key covers more than the person answered about.
    fn into_line(self) -> Option<RememberedLine> {
        Some(RememberedLine {
            steps: self.steps.into_shape()?,
        })
    }
}

impl WrittenShape {
    fn into_shape(self) -> Option<Shape> {
        Some(match self {
            Self::Pipeline { steps } => Shape::Pipeline(
                steps
                    .into_iter()
                    .map(WrittenStep::into_step)
                    .collect::<Option<Vec<_>>>()?,
            ),
            Self::Join {
                left,
                joiner,
                right,
            } => Shape::Join {
                left: Box::new((*left).into_shape()?),
                joiner: match joiner {
                    WrittenJoiner::And => bravebot_core::command::Joiner::And,
                    WrittenJoiner::Or => bravebot_core::command::Joiner::Or,
                    WrittenJoiner::Then => bravebot_core::command::Joiner::Then,
                },
                right: Box::new((*right).into_shape()?),
            },
            Self::Group { inner } => Shape::Group(Box::new((*inner).into_shape()?)),
        })
    }
}

impl WrittenStep {
    fn into_step(self) -> Option<RememberedStep> {
        let resolved = self.resolved.to_path()?;
        Some(RememberedStep {
            program: self.program,
            started_as: match self.started_as {
                Some(written) => written.to_path()?,
                None => resolved.clone(),
            },
            resolved,
            args: self
                .args
                .into_iter()
                .map(WrittenArg::into_arg)
                .collect::<Option<Vec<_>>>()?,
            options: self
                .options
                .into_iter()
                .map(WrittenOption::into_option)
                .collect(),
            environment: self.environment,
            routes: self
                .routes
                .into_iter()
                .map(WrittenRoute::into_route)
                .collect::<Option<Vec<_>>>()?,
        })
    }
}

impl WrittenRoute {
    fn into_route(self) -> Option<Route> {
        Some(match self {
            Self::Stdout { path, append } => Route::Stdout {
                path: path.to_path()?,
                append,
            },
            Self::Stdin { path } => Route::Stdin {
                path: path.to_path()?,
            },
            Self::Stderr { path, append } => Route::Stderr {
                path: path.to_path()?,
                append,
            },
            Self::Both { path } => Route::Both {
                path: path.to_path()?,
            },
            Self::StderrToStdout => Route::StderrToStdout,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_core::command::{Plan, Step, Steps};

    /// A state directory that removes itself, standing in for `~/.bravebot`.
    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = crate::testutil::scratch_dir(name);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("create scratch");
            Self { path }
        }

        fn store(&self, directory: &str) -> Store {
            Store::new(&self.path, Path::new(directory))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// A line with something in every field an entry keys on, so a field lost on the way to disk
    /// shows up as a line covering more than the person read.
    fn plan_in(directory: &str, program: &str, args: &[&str]) -> Plan {
        Plan {
            line: String::new(),
            directory: PathBuf::from(directory),
            steps: Steps::Pipeline(vec![Step {
                program: program.to_string(),
                resolved: PathBuf::from(format!("/usr/bin/{program}")),
                started_as: PathBuf::from(format!("/usr/local/bin/{program}")),
                args: args.iter().map(|arg| (*arg).to_string()).collect(),
                matched: Vec::new(),
                hardened: false,
                environment: vec![("CI".to_string(), "1".to_string())],
                expansions: Vec::new(),
                routes: vec![Route::StderrToStdout],
            }]),
            writes: Vec::new(),
            reads: Vec::new(),
            stdin: None,
        }
    }

    fn plan(program: &str, args: &[&str]) -> Plan {
        plan_in("/work", program, args)
    }

    /// Same line with one field emptied, which is a different line and must not be covered.
    fn without(plan: &Plan, strip: fn(&mut Step)) -> Plan {
        let mut step = (*plan.steps().first().expect("a step")).clone();
        strip(&mut step);
        Plan {
            steps: Steps::Pipeline(vec![step]),
            ..plan.clone()
        }
    }

    /// RUN-19: the answer outlives the session. A line written by one session is read back by the
    /// next, because the file is what carries it and the file is keyed by the directory.
    #[test]
    fn a_line_written_by_one_session_is_read_back_by_another() {
        let scratch = Scratch::new("remembered-across-sessions");
        scratch
            .store("/work")
            .remember(&RememberedLine::of(&plan("make", &["check"])), "the-first");

        let read = scratch.store("/work").read();
        assert!(read.covers(&plan("make", &["check"])));
        assert_eq!(read.len(), 1);
        assert_eq!(
            read.iter().next().expect("an entry").answered_in,
            "the-first"
        );
    }

    /// RUN-19: every field survives the round trip. A field lost on the way to disk is a field the
    /// entry no longer keys on, and an entry that covers more than the person read.
    #[test]
    fn every_field_of_a_line_survives_being_written_and_read() {
        let scratch = Scratch::new("remembered-fields");
        let recorded = plan("make", &["check"]);
        scratch
            .store("/work")
            .remember(&RememberedLine::of(&recorded), "a-session");
        let read = scratch.store("/work").read();

        assert!(read.covers(&recorded));
        for narrower in [
            plan("make", &["install"]),
            without(&recorded, |step| step.environment.clear()),
            without(&recorded, |step| step.routes.clear()),
            without(&recorded, |step| step.program = "gmake".to_string()),
            without(&recorded, |step| step.resolved = PathBuf::from("/tmp/make")),
            without(&recorded, |step| step.started_as = step.resolved.clone()),
        ] {
            assert!(
                !read.covers(&narrower),
                "a field was lost on the way to disk: {} was covered",
                narrower.display()
            );
        }
    }

    /// RUN-19: an entry is added rather than the record rewritten, so two sessions open in one
    /// directory cannot lose each other's answers.
    #[test]
    fn a_second_answer_is_added_rather_than_replacing_the_first() {
        let scratch = Scratch::new("remembered-appends");
        let store = scratch.store("/work");
        store.remember(&RememberedLine::of(&plan("make", &["check"])), "one");
        store.remember(&RememberedLine::of(&plan("cargo", &["test"])), "two");

        let read = store.read();
        assert_eq!(read.len(), 2);
        assert!(read.covers(&plan("make", &["check"])));
        assert!(read.covers(&plan("cargo", &["test"])));
    }

    /// RUN-19: the record is keyed by the directory, so a person working in two clones of one
    /// repository answers in each.
    #[test]
    fn a_line_answered_in_one_directory_does_not_answer_in_another() {
        let scratch = Scratch::new("remembered-per-directory");
        scratch
            .store("/work")
            .remember(&RememberedLine::of(&plan("make", &["check"])), "a-session");

        assert!(scratch.store("/other").read().is_empty());
    }

    /// RUN-19: the key a directory reduces to is lossy, so two directories can share a file. The
    /// full path is written into every entry, so a session is answered by its own directory's lines
    /// rather than by whatever else happened to reduce to the same name.
    #[test]
    fn a_directory_sharing_a_key_with_another_is_not_answered_by_its_lines() {
        let scratch = Scratch::new("remembered-lossy-key");
        let mine = "/a/b";
        let theirs = "/a-b";
        assert_eq!(
            crate::home::key_for(Path::new(mine)),
            crate::home::key_for(Path::new(theirs)),
            "this test needs two paths that reduce to one key"
        );

        scratch.store(theirs).remember(
            &RememberedLine::of(&plan_in(theirs, "make", &["check"])),
            "a-session",
        );

        assert!(scratch.store(mine).read().is_empty());
    }

    /// A path whose last byte is not valid UTF-8. `display` renders any two of them alike, and the
    /// file name a directory reduces to drops the byte entirely.
    #[cfg(unix)]
    fn unrenderable(prefix: &str, last: u8) -> PathBuf {
        use std::os::unix::ffi::OsStrExt;
        let mut bytes = prefix.as_bytes().to_vec();
        bytes.push(last);
        PathBuf::from(std::ffi::OsStr::from_bytes(&bytes))
    }

    /// RUN-19: the binary is written as bytes, not as a rendering of them. `to_string_lossy` maps
    /// every byte it cannot read onto one replacement character, so a record holding a rendering
    /// answered for every binary whose path renders that way, in every session after the one that
    /// wrote it.
    #[cfg(unix)]
    #[test]
    fn a_binary_no_rendering_can_show_is_read_back_as_itself() {
        let scratch = Scratch::new("remembered-unrenderable-binary");
        let running = |last: u8| {
            let base = plan("make", &["check"]);
            let mut only = (*base.steps().first().expect("a step")).clone();
            only.resolved = unrenderable("/work/make-", last);
            Plan {
                steps: Steps::Pipeline(vec![only]),
                ..base
            }
        };
        scratch
            .store("/work")
            .remember(&RememberedLine::of(&running(0xff)), "a-session");

        let read = scratch.store("/work").read();
        assert!(
            read.covers(&running(0xff)),
            "the binary that was answered for was not read back"
        );
        assert!(
            !read.covers(&running(0xfe)),
            "an answer about one binary covered another that renders the same way"
        );
    }

    /// RUN-19: and so is the tree, for the reason the lossy file key already gives. Two trees
    /// differing only in a byte nothing can render reduce to one file name, so the full path written
    /// into every entry is the only thing keeping their answers apart.
    #[cfg(unix)]
    #[test]
    fn a_tree_no_rendering_can_show_is_answered_only_by_its_own_lines() {
        let scratch = Scratch::new("remembered-unrenderable-tree");
        let mine = unrenderable("/work-", 0xff);
        let theirs = unrenderable("/work-", 0xfe);
        assert_eq!(
            crate::home::key_for(&mine),
            crate::home::key_for(&theirs),
            "this test needs two trees that reduce to one key"
        );
        let line = |tree: &Path| Plan {
            directory: tree.to_path_buf(),
            ..plan("make", &["check"])
        };

        Store::new(&scratch.path, &theirs)
            .remember(&RememberedLine::of(&line(&theirs)), "a-session");

        assert!(
            Store::new(&scratch.path, &theirs)
                .read()
                .covers(&line(&theirs)),
            "the tree the answer was given in did not read it back"
        );
        assert!(
            Store::new(&scratch.path, &mine).read().is_empty(),
            "an answer given in one tree answered in another that renders the same way"
        );
    }

    /// RUN-19: an entry naming a rendering rather than a path covers nothing, which is what a record
    /// written by a build that keyed on `to_string_lossy` holds. The replacement character in it is
    /// equally consistent with every byte it could have stood for, so reading it as a path would
    /// answer for a file nobody was shown. Refused rather than repaired: the run asks, as it did
    /// before anything was remembered.
    #[test]
    fn an_entry_whose_recorded_binary_is_a_rendering_covers_nothing() {
        let scratch = Scratch::new("remembered-rendered-binary");
        let store = scratch.store("/work");
        store.remember(&RememberedLine::of(&plan("make", &["check"])), "a-session");

        let written = std::fs::read_to_string(store.path()).expect("the record");
        let rendered = written.replacen(
            r#""resolved":"/usr/bin/make""#,
            r#""resolved":"/usr/bin/make-�""#,
            1,
        );
        assert_ne!(
            rendered, written,
            "the entry was not rewritten, so this test proves nothing"
        );
        std::fs::write(store.path(), rendered).expect("rewritten");

        assert!(
            store.read().is_empty(),
            "an entry naming a rendering of a path still covered a line"
        );
    }

    /// RUN-19: an entry with no start path covers the line started by its own file and no link to
    /// that file.
    #[test]
    fn an_entry_with_no_start_path_covers_only_the_file_started_as_itself() {
        let scratch = Scratch::new("remembered-no-start-path");
        let store = scratch.store("/work");
        let plain = without(&plan("make", &["check"]), |step| {
            step.started_as = step.resolved.clone()
        });
        store.remember(&RememberedLine::of(&plain), "a-session");

        let written = std::fs::read_to_string(store.path()).expect("the record");
        assert!(
            !written.contains("started_as"),
            "a line started by its own file was written in a form an earlier build refuses"
        );
        let read = store.read();
        assert!(
            read.covers(&plain),
            "the line that was answered for was not read back"
        );
        assert!(
            !read.covers(&plan("make", &["check"])),
            "an entry about the file covered a link to it"
        );
    }

    /// Everything degrades to asking. A record nothing can read says nothing, which is what a
    /// session did before this existed.
    #[test]
    fn a_record_that_cannot_be_read_covers_nothing() {
        let scratch = Scratch::new("remembered-unreadable");
        let store = scratch.store("/work");
        assert!(store.read().is_empty(), "a missing file answered");

        std::fs::create_dir_all(store.path().parent().expect("a parent")).expect("made");
        std::fs::write(store.path(), "{ not json at all\n").expect("written");
        assert!(store.read().is_empty());
    }

    /// An entry holding a field this build does not know is refused rather than read past. A later
    /// build narrows what an entry covers by adding a field, and an older one that ignored that
    /// field would run unasked a line the newer one would have asked about.
    #[test]
    fn an_entry_this_build_does_not_fully_understand_covers_nothing() {
        let scratch = Scratch::new("remembered-unknown-field");
        let store = scratch.store("/work");
        store.remember(&RememberedLine::of(&plan("make", &["check"])), "a-session");

        let written = std::fs::read_to_string(store.path()).expect("the record");
        let narrowed = written.replacen(
            r#"{"directory""#,
            r#"{"something-later-builds-key-on":"x","directory""#,
            1,
        );
        assert_ne!(
            narrowed, written,
            "the entry was not rewritten, so this test proves nothing"
        );
        std::fs::write(store.path(), narrowed).expect("rewritten");

        assert!(
            store.read().is_empty(),
            "an entry with a field this build cannot account for still covered a line"
        );
    }

    /// One unreadable line does not take the rest of the file with it: a half-written line from a
    /// disk that filled should not turn every run in a directory back into a prompt.
    #[test]
    fn a_line_nothing_can_read_leaves_the_rest_of_the_record_answering() {
        let scratch = Scratch::new("remembered-partial");
        let store = scratch.store("/work");
        store.remember(&RememberedLine::of(&plan("make", &["check"])), "a-session");

        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(store.path())
            .expect("opened");
        file.write_all(b"{\"directory\":\"/work\",\"session\":\"truncated\"\n")
            .expect("written");
        drop(file);

        let read = store.read();
        assert_eq!(read.len(), 1);
        assert!(read.covers(&plan("make", &["check"])));
    }

    /// CRED-13: a file answered past the session is read back by the next one, in the directory it
    /// was answered in and no other, and beside the lines rather than in place of them.
    #[test]
    fn a_file_written_by_one_session_is_read_back_by_another_in_that_directory_only() {
        let scratch = Scratch::new("remembered-files");
        let store = scratch.store("/work");
        store.remember(&RememberedLine::of(&plan("make", &["check"])), "one");
        store.remember_file(Path::new("/work/.env"), "two");

        let read = scratch.store("/work").read();
        assert!(read.covers_file(Path::new("/work/.env")));
        assert!(read.covers(&plan("make", &["check"])));
        assert_eq!(read.len(), 1, "a file was counted as a line");
        assert_eq!(
            read.files().next().expect("a file").answered_in,
            "two",
            "the session the key was pressed in was lost"
        );
        assert!(!read.covers_file(Path::new("/work/.env.local")));
        assert!(
            !scratch
                .store("/other")
                .read()
                .covers_file(Path::new("/work/.env")),
            "an answer given in one directory answered in another"
        );
    }

    /// CRED-13: the record is one directory's, so a file outside it is neither written nor, when
    /// somebody puts one there by hand, read back.
    #[test]
    fn a_file_outside_the_directory_is_neither_written_nor_read() {
        let scratch = Scratch::new("remembered-file-outside");
        let store = scratch.store("/work");
        store.remember_file(Path::new("/elsewhere/.env"), "a-session");
        assert!(
            !store.path().exists(),
            "a file outside the tree was written"
        );

        store.remember_file(Path::new("/work/.env"), "a-session");
        let written = std::fs::read_to_string(store.path()).expect("the record");
        let moved = written.replacen("/work/.env", "/elsewhere/.env", 1);
        assert_ne!(
            moved, written,
            "the entry was not rewritten, so this test proves nothing"
        );
        std::fs::write(store.path(), moved).expect("rewritten");

        let read = store.read();
        assert!(!read.covers_file(Path::new("/elsewhere/.env")));
        assert_eq!(read.files().count(), 0);
    }

    /// CRED-13: a file entry names the directory it was answered in, as a line does, so a directory
    /// sharing the record's key is not answered by one, even for a file inside it.
    #[test]
    fn a_directory_sharing_a_key_with_another_is_not_answered_by_its_files() {
        let scratch = Scratch::new("remembered-lossy-key-file");
        let (mine, theirs) = ("/a/b", "/a-b");
        assert_eq!(
            crate::home::key_for(Path::new(mine)),
            crate::home::key_for(Path::new(theirs)),
            "this test needs two paths that reduce to one key"
        );
        let store = scratch.store(theirs);
        store.remember_file(Path::new("/a-b/.env"), "a-session");
        let written = std::fs::read_to_string(store.path()).expect("the record");
        let moved = written.replacen(r#""file":"/a-b/.env""#, r#""file":"/a/b/.env""#, 1);
        assert_ne!(
            moved, written,
            "the entry was not rewritten, so this test proves nothing"
        );
        std::fs::write(store.path(), moved).expect("rewritten");

        assert!(
            !scratch
                .store(mine)
                .read()
                .covers_file(Path::new("/a/b/.env"))
        );
    }

    /// CRED-13: a file whose name no rendering can show is read back as itself, for the reason a
    /// binary is: an entry keyed on a rendering would answer for every file that renders alike.
    #[cfg(unix)]
    #[test]
    fn a_file_no_rendering_can_show_is_read_back_as_itself() {
        let scratch = Scratch::new("remembered-unrenderable-file");
        let store = scratch.store("/work");
        store.remember_file(&unrenderable("/work/.env-", 0xff), "a-session");

        let read = store.read();
        assert!(read.covers_file(&unrenderable("/work/.env-", 0xff)));
        assert!(!read.covers_file(&unrenderable("/work/.env-", 0xfe)));
    }

    /// CRED-13: a file entry this build does not fully understand covers nothing, as a line does
    /// not, and neither kind can be read as the other.
    #[test]
    fn a_file_entry_this_build_does_not_fully_understand_covers_nothing() {
        let scratch = Scratch::new("remembered-file-unknown-field");
        let store = scratch.store("/work");
        store.remember_file(Path::new("/work/.env"), "a-session");

        let written = std::fs::read_to_string(store.path()).expect("the record");
        let narrowed = written.replacen(
            r#"{"directory""#,
            r#"{"something-later-builds-key-on":"x","directory""#,
            1,
        );
        assert_ne!(
            narrowed, written,
            "the entry was not rewritten, so this test proves nothing"
        );
        std::fs::write(store.path(), &narrowed).expect("rewritten");
        assert_eq!(store.read().files().count(), 0);

        std::fs::write(
            store.path(),
            concat!(
                r#"{"directory":"/work","session":"a-session","file":"/work/.env","#,
                r#""line":{"steps":{"shape":"pipeline","steps":[]}}}"#,
                "\n"
            ),
        )
        .expect("rewritten");
        let read = store.read();
        assert_eq!(
            read.files().count(),
            0,
            "an entry with a line was read as a file"
        );
        assert!(read.is_empty(), "an entry with a file was read as a line");
    }

    fn plain_view(number: &str) -> Plan {
        Plan {
            steps: Steps::Pipeline(vec![Step {
                program: "gh".to_string(),
                resolved: PathBuf::from("/usr/bin/gh"),
                started_as: PathBuf::from("/usr/bin/gh"),
                args: ["pr", "view", number, "--repo", "brave/bravebot"]
                    .map(String::from)
                    .to_vec(),
                matched: Vec::new(),
                hardened: false,
                environment: Vec::new(),
                expansions: Vec::new(),
                routes: Vec::new(),
            }]),
            ..plan("gh", &[])
        }
    }

    fn scoped(plan: &Plan) -> Scope {
        scopes::offered_for(plan).expect("a listed line")
    }

    fn plain_line(words: [&str; 2], number: &str, repository: &str) -> Plan {
        Plan {
            steps: Steps::Pipeline(vec![Step {
                program: "gh".to_string(),
                resolved: PathBuf::from("/usr/bin/gh"),
                started_as: PathBuf::from("/usr/bin/gh"),
                args: [words[0], words[1], number, "--repo", repository]
                    .map(String::from)
                    .to_vec(),
                matched: Vec::new(),
                hardened: false,
                environment: Vec::new(),
                expansions: Vec::new(),
                routes: Vec::new(),
            }]),
            ..plan("gh", &[])
        }
    }

    /// RUN-20: a scope survives the round trip with its slots, covers every sub-command of the group
    /// with another number after, and covers no other sub-command and no other repository.
    #[test]
    fn a_scope_is_read_back_covering_the_group_with_any_number() {
        let scratch = Scratch::new("remembered-scope-round-trip");
        let store = scratch.store("/work");
        store.remember_scope(&scoped(&plain_view("1081")), "a-session");

        let read = store.read();
        for words in [
            ["pr", "view"],
            ["pr", "diff"],
            ["pr", "checks"],
            ["issue", "view"],
        ] {
            for number in ["1081", "1082", "7"] {
                assert!(
                    read.covers(&plain_line(words, number, "brave/bravebot")),
                    "{words:?} {number} was asked about"
                );
            }
            assert!(!read.covers(&plain_line(words, "abc", "brave/bravebot")));
            assert!(!read.covers(&plain_line(words, "1082", "other/repo")));
        }
        assert!(!read.covers(&plain_line(["pr", "merge"], "1082", "brave/bravebot")));
        assert!(!read.covers(&plain_line(["issue", "list"], "1082", "brave/bravebot")));
        let written = std::fs::read_to_string(store.path()).expect("the record");
        assert!(
            written.contains(r#"{"slot":"integer"}"#),
            "the slot was not written as an object: {written}"
        );
    }

    /// RUN-20: a scope is one entry in the file and one item when read back, so deleting its line
    /// takes the whole group back, which is the way back the prompt names.
    #[test]
    fn deleting_the_one_line_of_a_scope_takes_the_whole_group_back() {
        let scratch = Scratch::new("remembered-scope-one-entry");
        let store = scratch.store("/work");
        store.remember(&RememberedLine::of(&plain_view("1")), "a-session");
        store.remember_scope(&scoped(&plain_view("1081")), "a-session");

        let written = std::fs::read_to_string(store.path()).expect("the record");
        assert_eq!(
            written.lines().count(),
            2,
            "the scope was written as more than one entry: {written}"
        );
        let read = store.read();
        assert_eq!(read.len(), 2);
        assert_eq!(read.scopes().count(), 1);
        assert_eq!(read.iter().count(), 1, "a line of the scope was read alone");

        let exact_line_only: String = written
            .lines()
            .filter(|line| !line.contains(r#""scope""#))
            .map(|line| format!("{line}\n"))
            .collect();
        std::fs::write(store.path(), exact_line_only).expect("rewritten");
        let after = store.read();
        assert_eq!(after.scopes().count(), 0);
        for words in [["pr", "diff"], ["issue", "view"]] {
            assert!(!after.covers(&plain_line(words, "1082", "brave/bravebot")));
        }
    }

    /// RUN-20: the scope names the session that answered it and the repository, which is what the
    /// reading back says.
    #[test]
    fn a_scope_is_read_back_with_its_repository_and_who_answered_it() {
        let scratch = Scratch::new("remembered-scope-read-back");
        let store = scratch.store("/work");
        store.remember_scope(&scoped(&plain_view("1081")), "yesterday");
        let read = store.read();
        let [held] = read.scopes().collect::<Vec<_>>()[..] else {
            panic!("the record holds {} scopes, not one", read.scopes().count());
        };
        assert_eq!(held.answered_in, "yesterday");
        assert_eq!(held.scope.repository, "brave/bravebot");
        assert_eq!(held.scope.kind, scopes::Kind::ReadPullRequestsAndIssues);
        assert_eq!(held.scope.lines.len(), 14, "every line of the read group");
    }

    /// RUN-20: a scope's options are written beside its arguments and read back as they were, so a
    /// line with its options in another order is covered after a restart. A line `r` records is
    /// written without the field, as an earlier build wrote it, and a record from a build that knew
    /// no options reads back as its group and covers what it covered then.
    #[test]
    fn a_scopes_options_are_written_and_read_back_and_an_earlier_record_still_reads() {
        let scratch = Scratch::new("remembered-scope-options");
        let store = scratch.store("/work");
        store.remember_scope(&scoped(&plain_view("1081")), "today");
        let written = std::fs::read_to_string(store.path()).unwrap();
        assert!(
            written.contains(r#"{"flag":"--repo","value":{"kind":"literal","text":"brave/bravebot"},"required":true}"#),
            "{written}"
        );
        assert!(
            written.contains(r#"{"flag":"--json","value":{"kind":"fields"}}"#),
            "{written}"
        );
        let read = store.read();
        let mut reordered = plain_view("1082");
        if let Steps::Pipeline(steps) = &mut reordered.steps {
            steps[0].args = [
                "pr",
                "view",
                "1082",
                "--json",
                "body",
                "--repo",
                "brave/bravebot",
            ]
            .map(String::from)
            .to_vec();
        }
        assert!(
            read.covers(&reordered),
            "a line with its options reordered was asked about"
        );

        let line = scratch.store("/elsewhere");
        line.remember(&RememberedLine::of(&plain_view("7")), "today");
        let exact = std::fs::read_to_string(line.path()).unwrap();
        assert!(!exact.contains("options"), "{exact}");

        // What a build that knew no options wrote: `--repo` and the repository as arguments.
        let mut earlier: serde_json::Value = serde_json::from_str(written.trim()).unwrap();
        for line in earlier["lines"].as_array_mut().unwrap() {
            let step = &mut line["steps"]["steps"][0];
            let options = step.as_object_mut().unwrap().remove("options");
            let carries_repo = options.is_some_and(|options| {
                options
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|option| option["flag"] == "--repo")
            });
            if carries_repo {
                let args = step["args"].as_array_mut().unwrap();
                args.push(serde_json::json!("--repo"));
                args.push(serde_json::json!("brave/bravebot"));
            }
        }
        std::fs::write(store.path(), format!("{earlier}\n")).unwrap();
        let read = store.read();
        assert_eq!(
            read.scopes().count(),
            1,
            "the earlier record was not read back"
        );
        assert!(read.covers(&plain_view("1082")));
        assert!(
            !read.covers(&reordered),
            "an earlier record covered an option it never held"
        );
    }

    /// RUN-20: two directories whose names reduce to one key share a file, so the directory written
    /// into a scope is what keeps one directory's answer from covering the other's.
    #[test]
    fn a_directory_sharing_a_key_with_another_is_not_answered_by_its_scopes() {
        let scratch = Scratch::new("remembered-scope-lossy-key");
        let mine = "/a/b";
        let theirs = "/a-b";
        assert_eq!(
            crate::home::key_for(Path::new(mine)),
            crate::home::key_for(Path::new(theirs)),
            "this test needs two paths that reduce to one key"
        );
        scratch
            .store(theirs)
            .remember_scope(&scoped(&plain_view("1081")), "a-session");

        let read = scratch.store(mine).read();
        assert!(read.is_empty());
        assert!(!read.covers(&plain_view("1082")));
    }

    /// RUN-20: an entry whose slot this build cannot read covers nothing, and so does one whose slot
    /// is a plain string, which is how a build that knew no slots would have to read it. One line of
    /// a scope that cannot be read, whether for a slot it does not know or for a binary written as a
    /// rendering, leaves the whole scope out, so the three that can be read do not stand for an
    /// answer the person gave for four.
    #[test]
    fn a_scope_with_a_line_this_build_cannot_read_covers_nothing() {
        let scratch = Scratch::new("remembered-scope-unreadable");
        let store = scratch.store("/work");
        store.remember_scope(&scoped(&plain_view("1081")), "a-session");
        let written = std::fs::read_to_string(store.path()).expect("the record");
        for unreadable in [
            r#"{"slot":"hex"}"#,
            r#"{"slot":"integer","min":9}"#,
            r#"{}"#,
            r#"null"#,
        ] {
            let rewritten = written.replacen(r#"{"slot":"integer"}"#, unreadable, 1);
            assert_ne!(rewritten, written, "the entry was not rewritten");
            std::fs::write(store.path(), rewritten).expect("rewritten");
            let read = store.read();
            assert!(read.is_empty(), "{unreadable} was read as an entry");
            assert!(
                !read.covers(&plain_line(["issue", "view"], "1082", "brave/bravebot")),
                "{unreadable} left the lines after it covering"
            );
        }

        let rendered = written.replacen(
            r#""resolved":"/usr/bin/gh""#,
            r#""resolved":"/usr/bin/gh-�""#,
            1,
        );
        assert_ne!(rendered, written, "the entry was not rewritten");
        std::fs::write(store.path(), rendered).expect("rewritten");
        let read = store.read();
        assert!(read.is_empty(), "a line naming a rendering was read back");
        assert!(
            !read.covers(&plain_line(["issue", "view"], "1082", "brave/bravebot")),
            "the lines after one naming a rendering still covered"
        );
    }

    /// RUN-20: a scope this build does not fully understand covers nothing: a group it has no name
    /// for, a field it does not know, and a record that is both a line and a scope.
    #[test]
    fn a_scope_this_build_does_not_fully_understand_covers_nothing() {
        let scratch = Scratch::new("remembered-scope-unknown");
        let store = scratch.store("/work");
        store.remember_scope(&scoped(&plain_view("1081")), "a-session");
        let written = std::fs::read_to_string(store.path()).expect("the record");
        for rewritten in [
            written.replacen("read-pull-requests-and-issues", "manage-pull-requests", 1),
            written.replacen(
                r#"{"directory""#,
                r#"{"something-later-builds-key-on":"x","directory""#,
                1,
            ),
            written.replacen(
                r#""lines":"#,
                r#""line":{"steps":{"shape":"pipeline","steps":[]}},"lines":"#,
                1,
            ),
        ] {
            assert_ne!(rewritten, written, "the entry was not rewritten");
            std::fs::write(store.path(), &rewritten).expect("rewritten");
            let read = store.read();
            assert!(read.is_empty(), "{rewritten} was read");
            assert!(!read.covers(&plain_view("1082")));
        }
    }

    /// RUN-20: the lines of a scope are what covers and its name is what the reading back says, so an
    /// entry whose lines are not its group's, on its repository, is not read back as that group. It
    /// covers nothing, where reading it as written would list "Read pull requests and issues in
    /// brave/bravebot" for lines that cover something else, or nothing at all.
    #[test]
    fn a_scope_whose_lines_are_not_its_groups_on_its_repository_covers_nothing() {
        let scratch = Scratch::new("remembered-scope-mismatch");
        let store = scratch.store("/work");
        store.remember_scope(&scoped(&plain_view("1081")), "a-session");
        let written = std::fs::read_to_string(store.path()).expect("the record");
        let untouched: serde_json::Value = serde_json::from_str(written.trim()).expect("json");
        type Edit = fn(&mut serde_json::Value);
        let edits: [(&str, Edit); 13] = [
            ("no lines", |v| v["lines"] = serde_json::json!([])),
            ("a sub-command that writes", |v| {
                v["lines"][0]["steps"]["steps"][0]["args"][1] = serde_json::json!("merge")
            }),
            ("a line on another repository", |v| {
                v["lines"][0]["steps"]["steps"][0]["options"][0]["value"]["text"] =
                    serde_json::json!("other/repo")
            }),
            ("a required option made optional", |v| {
                v["lines"][0]["steps"]["steps"][0]["options"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("required");
            }),
            ("an option the table does not list", |v| {
                v["lines"][0]["steps"]["steps"][0]["options"]
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::json!({"flag": "--jq", "value": {"kind": "fields"}}))
            }),
            ("an option whose value is freed", |v| {
                v["lines"][0]["steps"]["steps"][0]["options"][0]["value"] =
                    serde_json::json!({"kind": "fields"})
            }),
            ("a name for another repository", |v| {
                v["repository"] = serde_json::json!("other/repo")
            }),
            ("an extra flag", |v| {
                v["lines"][0]["steps"]["steps"][0]["args"]
                    .as_array_mut()
                    .expect("args")
                    .push(serde_json::json!("--web"))
            }),
            ("a variable set in front", |v| {
                v["lines"][0]["steps"]["steps"][0]["environment"] =
                    serde_json::json!([["GH_HOST", "example.com"]])
            }),
            ("a number written out", |v| {
                v["lines"][0]["steps"]["steps"][0]["args"][2] = serde_json::json!("1081")
            }),
            ("a repository that is not a name", |v| {
                v["repository"] = serde_json::json!("-x/y");
                for line in v["lines"].as_array_mut().unwrap() {
                    let args = &mut line["steps"]["steps"][0]["args"];
                    for arg in args.as_array_mut().unwrap() {
                        if *arg == serde_json::json!("brave/bravebot") {
                            *arg = serde_json::json!("-x/y");
                        }
                    }
                }
            }),
            ("an endpoint the table does not list", |v| {
                for line in v["lines"].as_array_mut().unwrap() {
                    let arg = &mut line["steps"]["steps"][0]["args"][1];
                    if arg["slot"] == serde_json::json!("integer-between") {
                        arg["after"] = serde_json::json!("/merge");
                    }
                }
            }),
            ("a number between two texts with no texts", |v| {
                for line in v["lines"].as_array_mut().unwrap() {
                    let arg = &mut line["steps"]["steps"][0]["args"][1];
                    if arg["slot"] == serde_json::json!("integer-between") {
                        *arg = serde_json::json!({"slot": "integer-between"});
                    }
                }
            }),
        ];
        for (what, edit) in edits {
            let mut value = untouched.clone();
            edit(&mut value);
            std::fs::write(store.path(), format!("{value}\n")).expect("rewritten");
            let read = store.read();
            assert!(read.is_empty(), "a scope with {what} was read back");
            assert!(
                !read.covers(&plain_view("1082")),
                "a scope with {what} covered a line"
            );
        }
        std::fs::write(store.path(), format!("{untouched}\n")).expect("rewritten");
        assert_eq!(store.read().scopes().count(), 1, "the unedited scope");
    }

    /// RUN-20: a scope saved when the table held fewer sub-commands is whole, and covers the lines it
    /// holds and no others, so a table that grows later widens no answer already given.
    #[test]
    fn a_scope_written_for_a_smaller_group_covers_only_the_lines_it_holds() {
        let scratch = Scratch::new("remembered-scope-smaller-group");
        let store = scratch.store("/work");
        let mut earlier = scoped(&plain_view("1081"));
        earlier.lines.truncate(2);
        store.remember_scope(&earlier, "an-earlier-build");

        let read = store.read();
        assert_eq!(read.scopes().count(), 1);
        assert!(read.covers(&plain_line(["pr", "view"], "1082", "brave/bravebot")));
        assert!(read.covers(&plain_line(["pr", "diff"], "1082", "brave/bravebot")));
        assert!(!read.covers(&plain_line(["pr", "checks"], "1082", "brave/bravebot")));
        assert!(!read.covers(&plain_line(["issue", "view"], "1082", "brave/bravebot")));
    }

    /// RUN-20, COMPAT-001: a line an earlier build wrote for its number-free answer, as one entry
    /// holding a slot, is still read and still covers another number.
    #[test]
    fn a_number_free_line_an_earlier_build_wrote_is_still_read() {
        let scratch = Scratch::new("remembered-earlier-family");
        let store = scratch.store("/work");
        std::fs::create_dir_all(store.path().parent().expect("parent")).expect("directory");
        std::fs::write(
            store.path(),
            concat!(
                r#"{"directory":"/work","session":"an-earlier-build","line":{"steps":"#,
                r#"{"shape":"pipeline","steps":[{"program":"gh","resolved":"/usr/bin/gh","#,
                r#""args":["pr","view",{"slot":"integer"},"--repo","brave/bravebot"],"#,
                r#""environment":[],"routes":[]}]}}}"#,
                "\n"
            ),
        )
        .expect("written");
        let read = store.read();
        assert_eq!(read.iter().count(), 1);
        assert_eq!(read.scopes().count(), 0);
        assert!(read.covers(&plain_view("1082")));
        assert!(!read.covers(&plain_line(["pr", "diff"], "1082", "brave/bravebot")));
    }
}
