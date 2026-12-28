//! A language server: started with a person's approval, kept for the session, asked read-only
//! questions.
//!
//! Not confined, and [LSP-5] is the argument for that. A server indexes by running its ecosystem's
//! build tooling, so a profile that denies writes and children yields one whose index never settles
//! rather than a confined one that answers. What stands in confinement's place is the same thing that
//! stands in it for [`run`]: a person approves the process, and the label on what comes back does not
//! depend on their answer.
//!
//! [LSP-5]: ../../../docs/specs/tools/lsp.md
//! [`run`]: ../../../docs/specs/tools/run.md

use crate::protocol::{
    Diagnostics, Operation, RpcNotification, RpcRequest, RpcResponse, advertises_pull_diagnostics,
    content_length, diagnostic_text_in, diagnostics_in, frame, hover_text, initialize_params,
    locations_in, path_to_uri, position_params, pull_diagnostic_text_in, pull_diagnostics_in,
    pull_diagnostics_params, reference_params,
};
use crate::{Answer, LspError, LspResult};
use bravebot_core::capability::Capability;
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
#[cfg(not(unix))]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// How long a request may wait for the index to settle before answering from what there is.
///
/// LSP-7's bound. Indexing a large workspace outlasts a person's patience, and a turn held open with
/// nothing to show for it is RUN-11's problem arriving by another road.
///
/// Set from what a real server takes rather than from what felt reasonable: unconfined,
/// rust-analyzer runs seven reported passes over this workspace and finishes the last a little under
/// a minute in.
///
/// Deliberately not raised past that. A server that has not settled by now is usually one that
/// cannot, which under this confinement profile is the ordinary case for Rust and is written up as a
/// known cost in the spec, and a caller waiting three minutes to be told the answer is partial is
/// worse off than one told in twenty seconds. Reaching the bound is not a failure: LSP-7 answers
/// from what the index has and says plainly that it may be short.
pub const MAX_INDEX_WAIT: Duration = Duration::from_secs(20);

/// How long a write waits for the server's verdict on the file it just wrote.
///
/// LSP-12. Short, because the caller is a `write_file` that has already landed and the wait is on
/// top of it: a server that cannot say within this is reported as not having said, which is not a
/// claim that the file is clean. Syntax errors arrive well inside it from every server this
/// repository knows; type errors that need a build may not.
pub const MAX_DIAGNOSTICS_WAIT: Duration = Duration::from_secs(3);

/// How long after one report to wait for a revised one.
///
/// A server often publishes a fast first pass and refines it, so the first notice is not taken as
/// the last. Bounded by [`MAX_DIAGNOSTICS_WAIT`] as a whole.
const DIAGNOSTICS_SETTLE: Duration = Duration::from_millis(300);

/// How long a server that advertised pull diagnostics may publish nothing about a document before
/// it is asked with one `textDocument/diagnostic` request. LSP-12.
///
/// A push server publishes well inside this, so it is never asked. The request has the rest of
/// [`MAX_DIAGNOSTICS_WAIT`], two seconds, as its bound, so the wait as a whole does not grow.
pub const DIAGNOSTICS_PULL_AFTER: Duration = Duration::from_secs(1);

/// How long a single request may take once the index has settled.
pub const MAX_REQUEST_WAIT: Duration = Duration::from_secs(20);

/// The protocol's code for "the index moved while I was answering".
///
/// Not an error in any sense a caller can act on: the request was fine and the state it referred to
/// changed. A read-only request that meets it is put again ([`RETRIES`]); one still meeting it when
/// the retries are spent is answered as nothing found, marked partial where the index has not
/// settled.
const CONTENT_MODIFIED: i64 = -32801;

/// The protocol's code for "the server dropped this request, and it can be sent again".
///
/// Sent while a project or a document is still loading. A read-only request that meets it is put
/// again ([`RETRIES`]); one still meeting it when the retries are spent stays a failure, because
/// nobody looked ([`NOT_AN_ABSENCE`]).
const SERVER_CANCELLED: i64 = -32802;

/// The two codes a read-only request is put again after, and no other.
///
/// Both are numbers the protocol assigns and say that the request was fine and the server could not
/// answer it yet. The sentence a server sends with either is never read (LSP-5).
const RETRIED: [i64; 2] = [CONTENT_MODIFIED, SERVER_CANCELLED];

/// Whether `method` is one a read-only request is put with, and so may be put again.
///
/// The methods of the closed list (LSP-1) and the request a call hierarchy prepares with. A command
/// can have side effects, so `workspace/executeCommand` is not among them and is sent at most once
/// whatever a server answers, as is every other method this crate sends for its own purposes.
fn is_a_read_only_method(method: &str) -> bool {
    method == "textDocument/prepareCallHierarchy"
        || Operation::ALL
            .iter()
            .any(|operation| operation.is_read_only() && operation.method() == method)
}

/// How often, how far apart and for how long a read-only request is put again. LSP-7.
#[derive(Debug, Clone, Copy)]
struct Retries {
    /// The most times the request is sent, the first send included.
    attempts: u32,
    /// How long to wait between one answer and the next send.
    pause: Duration,
    /// The time from the first send after which no further send is started.
    window: Duration,
}

/// Five sends over about six seconds. LSP-7.
///
/// A server answers these two codes while it loads, and loading outlasts one moment and not a
/// minute: [`MAX_INDEX_WAIT`] is the bound on waiting for it to finish, and this is the bound on
/// asking again before it has. Four pauses of 1.25 seconds fit inside the window, so the attempt
/// count is what ends a request that keeps failing, and the window is what ends one whose answers
/// are slow.
const RETRIES: Retries = Retries {
    attempts: 5,
    pause: Duration::from_millis(1250),
    window: Duration::from_secs(6),
};

/// What a server answered a request with, before a rejection is read as a failure.
enum Reply {
    Result(Value),
    /// The code of a JSON-RPC error. The sentence beside it is never deserialised (LSP-5).
    Rejected(i64),
}

/// The codes a rejection is never read as nothing found under.
///
/// Each says something other than "I looked at that position and there is nothing there", so
/// taking it as an empty answer would report an absence nobody established, which is the false
/// negative LSP-6 exists to prevent.
///
/// Every other code is read as an absence, `InternalError` included, because that is what a real
/// out-of-range position answers. Measured on the two servers this machine has rather than
/// inferred from the protocol: gopls says `0`, rust-analyzer says `-32603 Invalid offset LineCol
/// { line: 9999, col: 0 } (line index length: 17)`. A rule keyed on the reserved range instead
/// would read the same as a fault and leave rust-analyzer exactly where it started.
const NOT_AN_ABSENCE: [i64; 8] = [
    // The request could not be read, understood or checked, which says nothing about any position
    // in it. `InvalidParams` is the arguable one, since an out-of-range position is a kind of bad
    // parameter, and it is here because the two ways of being wrong are not symmetric: a server
    // that rejects a stale line this way is left reporting a refusal, which is the bug this fixes
    // and is visible, while a malformed request taken as an absence is a silent wrong answer.
    -32700, // ParseError
    -32600, // InvalidRequest
    -32602, // InvalidParams
    // An operation the server does not implement, or one asked before it was ready. Answering "no
    // implementations" for a `goToImplementation` that never ran is the case this list is most
    // for: pyright has no `textDocument/implementation`, and a planner reads an empty answer as
    // proof.
    -32601, // MethodNotFound
    -32002, // ServerNotInitialized
    // Nobody looked, so nobody can say what is there.
    -32800, // RequestCancelled
    -32802, // ServerCancelled
    // The method ran and could not be completed. Not a report about the position either, and
    // listed for the same reason `InvalidParams` is: an unhelpful refusal beats a silent nothing.
    -32803, // RequestFailed
];

/// How long a server gets to exit on request before it is killed.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(500);

/// Which server serves a language, and what it is called.
///
/// A fixed table rather than configuration, for now: each entry is a binary this repository knows,
/// so the prompt can say what starting it runs ([`Language::runs_build_tooling`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Language {
    Rust,
    TypeScript,
    Python,
    Go,
}

const RUST_SERVERS: &[(&str, &[&str])] = &[("rust-analyzer", &[])];

const TYPESCRIPT_SERVERS: &[(&str, &[&str])] = &[("typescript-language-server", &["--stdio"])];

/// Python's fixed order: Pyright first, `ty server` where Pyright is not on `PATH`.
///
/// [LSP-5](../../../docs/specs/tools/lsp.md#LSP-5)'s Pyright-first order: pyright's startup is
/// measured, the `python3` on `PATH` and that interpreter's `.pth` files, and `ty`'s is not, so a
/// person with both keeps the server whose startup this repository can describe, and a person with
/// only `ty` gets an ordinary approval naming it rather than a missing-server report.
const PYTHON_SERVERS: &[(&str, &[&str])] =
    &[("pyright-langserver", &["--stdio"]), ("ty", &["server"])];

const GO_SERVERS: &[(&str, &[&str])] = &[("gopls", &[])];

impl Language {
    /// The language a file extension belongs to, or `None` where we have no server for it.
    ///
    /// Decided from the path, which is routing and already trusted. Nothing is read to decide it.
    pub fn for_path(path: &str) -> Option<Self> {
        let extension = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())?
            .to_ascii_lowercase();
        match extension.as_str() {
            "rs" => Some(Self::Rust),
            "ts" | "tsx" | "js" | "jsx" | "mts" | "cts" => Some(Self::TypeScript),
            "py" | "pyi" => Some(Self::Python),
            "go" => Some(Self::Go),
            _ => None,
        }
    }

    /// Every binary that answers this language, in the fixed order they are tried until one is
    /// found on `PATH`. Every language but Python has exactly one.
    pub fn server_candidates(self) -> &'static [(&'static str, &'static [&'static str])] {
        match self {
            Self::Rust => RUST_SERVERS,
            Self::TypeScript => TYPESCRIPT_SERVERS,
            Self::Python => PYTHON_SERVERS,
            Self::Go => GO_SERVERS,
        }
    }

    /// The binary this language's table starts by default: the first of
    /// [`Language::server_candidates`]. A caller that already knows which binary it wants, rather
    /// than resolving one, uses this; production resolution goes through
    /// [`Language::server_candidates`] instead ([`Servers::ask`]'s `resolve_builtin`).
    pub fn server(self) -> (&'static str, &'static [&'static str]) {
        self.server_candidates()[0]
    }

    /// Whether starting this server runs code the project or its dependencies carry.
    ///
    /// Said to the person at the prompt rather than left inside "with your own access", because it is
    /// the part of LSP-5 they could not have inferred from the word "start". True for every server
    /// here, written with no wildcard so a language added later has to answer it. Rust runs
    /// `build.rs` and proc macros, and Go's tooling builds to answer. typescript-language-server,
    /// given no `tsserver.path`, runs the `tsserver.js` in the nearest `typescript/lib` under
    /// `node_modules`, `.yarn/sdks`, `.pnpm/sdks` or `.vscode/pnpify`, looking in the workspace and
    /// then each directory above it, before its own copy. pyright runs the `python3` on `PATH`
    /// without `-S`, so the `.pth` files of that interpreter's environment run when it starts, and
    /// with the project's virtual environment active those come from the project's dependencies.
    /// `ty`'s own startup access is not established here; it is asked about in the same terms as
    /// pyright because it answers the same language, not because its behaviour is known to match.
    pub fn runs_build_tooling(self) -> bool {
        match self {
            Self::Rust | Self::Go | Self::TypeScript | Self::Python => true,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::TypeScript => "TypeScript",
            Self::Python => "Python",
            Self::Go => "Go",
        }
    }
}

/// Which server answers: one of the table, or one a person declared.
///
/// What an error and a prompt name. For a declared server that is the declaration's name, which the
/// person wrote, so it reads as theirs.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Served {
    Builtin(Language),
    Declared(Arc<str>),
}

impl Served {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Builtin(language) => language.as_str(),
            Self::Declared(name) => name,
        }
    }

    /// What the diagnostic log may say, which is a word fixed at compile time. A declared server is
    /// "declared": its name is the person's and is not a word this crate could have fixed.
    fn diag_word(&self) -> &'static str {
        match self {
            Self::Builtin(language) => language.as_str(),
            Self::Declared(_) => "declared",
        }
    }
}

impl From<Language> for Served {
    fn from(language: Language) -> Self {
        Self::Builtin(language)
    }
}

/// A server a person declared, in their own directory, as the host read it.
///
/// This crate reads no file: the host reads the declaration, and a declaration it hands over is a
/// program the person named. Nothing here is decided from a byte a workspace holds.
#[derive(Clone, PartialEq, Eq)]
pub struct Declared {
    /// What the person called it.
    pub name: String,
    /// A bare program name, looked up by the resolver, or an absolute path.
    pub command: String,
    pub args: Vec<String>,
    /// File extension, lowercase and with no dot, to the language id sent with `didOpen`.
    pub extensions: BTreeMap<String, String>,
    /// Variables set for it, over what it would inherit.
    pub env: Vec<(String, String)>,
    pub initialization_options: Option<Value>,
    /// What an approval binds to. Two declarations with one digest are one declaration, and an edit
    /// to any field that decides what runs is a different one.
    pub digest: String,
}

/// Shows the name and nothing else, since `env` holds values a person gave.
impl std::fmt::Debug for Declared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Declared")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Declared {
    /// The language id for a path this serves, decided from its extension alone.
    pub fn serves(&self, path: &str) -> Option<&str> {
        let extension = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())?
            .to_ascii_lowercase();
        self.extensions.get(&extension).map(String::as_str)
    }
}

/// What a person is told about the code starting a server runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildTooling {
    /// It runs code the project or its dependencies carry, which is [`Language::runs_build_tooling`].
    Runs,
    /// Nothing here knows what a declared server runs, and says so rather than saying it runs none.
    Unknown,
}

/// What a running server is filed under.
///
/// A declared server by the digest of its declaration, so an edited declaration is not the server
/// that was approved.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Key {
    Builtin(Language),
    Declared(String),
}

/// The directory holding one index per workspace, directly under the state directory.
const CACHE_ROOT: &str = "lsp";

/// The file inside an index directory whose modification time says when a server last started on it.
///
/// An index is rewritten deep inside by whatever the server runs, and the directory's own time moves
/// only when an entry is added or removed directly in it, so neither says whether the index is in
/// use. A server start stamps this file ([`mark_used`]) and [`remove_unused_indexes`] reads nothing
/// else.
const USED_MARKER: &str = ".used";

/// Stamp `index` as used now, by creating or touching its marker.
///
/// A marker that is not a plain file is somebody else's and is left alone: opening one by a link
/// would set the time of whatever it leads to. A failure is dropped, since an index that cannot be
/// stamped is one that stays unstamped, and a stamp that never lands keeps an index rather than
/// removing it.
fn mark_used(index: &Path) {
    let marker = index.join(USED_MARKER);
    match std::fs::symlink_metadata(&marker) {
        Ok(found) if found.is_file() => {
            if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&marker) {
                let _ = file.set_modified(SystemTime::now());
            }
        }
        Ok(_) => {}
        Err(_) => {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let _ = options.open(&marker);
        }
    }
}

/// When a server last started on `index`, or `None` where nothing says.
fn last_used(index: &Path) -> Option<SystemTime> {
    let found = std::fs::symlink_metadata(index.join(USED_MARKER)).ok()?;
    found.is_file().then(|| found.modified().ok()).flatten()
}

/// Remove every index under `state` that no server has started on since `cutoff`, returning how
/// many went.
///
/// The age is the modification time of the marker a server start stamps and nothing a file holds,
/// so no byte an index contains decides whether it is kept. An index with no marker is one an
/// earlier build wrote: it is stamped now and kept, so it is removed once a whole period has gone
/// by without a server starting on it, rather than on the strength of a time it never recorded.
/// `state` is the state directory itself.
///
/// `in_use` is the workspace of the session that is starting, whose index is kept at any age: a
/// server is about to start on it, and one removed under that server would be written again while
/// the server runs.
///
/// Only a directory directly under `lsp` is looked at. A link standing as `lsp` or as one of its
/// entries is stepped over, because where it leads is outside the directory this was given, and
/// `remove_dir_all` removes a link inside a directory as the link rather than what it points at. A
/// removal that fails costs that index and nothing more. A server of another process that is running
/// when its index goes writes it again, so the cost of removing one in use is the time the server
/// takes to build it.
pub fn remove_unused_indexes(state: &Path, cutoff: SystemTime, in_use: Option<&Path>) -> usize {
    let root = state.join(CACHE_ROOT);
    if !std::fs::symlink_metadata(&root).is_ok_and(|found| found.is_dir()) {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(&root) else {
        return 0;
    };
    let kept = in_use.map(|workspace| cache_under(state, workspace));
    let mut removed = 0;
    for entry in entries.filter_map(Result::ok) {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let index = entry.path();
        if kept.as_deref() == Some(index.as_path()) {
            continue;
        }
        match last_used(&index) {
            Some(used) if used < cutoff => {
                if std::fs::remove_dir_all(&index).is_ok() {
                    removed += 1;
                }
            }
            Some(_) => {}
            None => mark_used(&index),
        }
    }
    removed
}

/// Remove an index an earlier build put one directory too deep.
///
/// The state directory's own name used to be appended a second time, so the index landed in
/// `~/.bravebot/.bravebot/lsp/`, which nothing reads, rebuilds or narrows. What is left there is an
/// index derived from every file in the workspace, at whatever the umask gave it, and it stays that
/// way for as long as the machine does.
///
/// Removed rather than narrowed. Nothing will ever read it, so a private copy of it is worth no
/// more than none, and narrowing would mean walking a tree to reach the files inside.
///
/// The path is derived rather than spelled: appending the directory's own name is what put it
/// there, so joining that name is what finds it, and the state directory keeps one definition.
/// Only a directory holding what this crate would have written is removed, so an unrelated
/// directory of the same name is left where it is.
fn remove_misplaced_index(state: &Path) {
    let Some(name) = state.file_name() else {
        return;
    };
    let nested = state.join(name);
    if nested.join(CACHE_ROOT).is_dir() {
        let _ = std::fs::remove_dir_all(&nested);
    }
}

/// Where a server keeps an index that outlives the session.
///
/// LSP-10: under the directory this process already owns, keyed by the workspace, never inside it.
/// `state` is that directory itself, `~/.bravebot` and not the home it sits in, so nothing here
/// appends the name a second time.
///
/// `None` for a session that adds nothing to `~/.bravebot`, which is incognito and a machine with
/// no state directory. That is where the index is *not* kept, not a session without one: it goes
/// to a [`SessionIndex`] instead, and the server re-indexes and says its answers are partial until
/// it settles. Answering `None` and leaving the caller to drop the variable is what put the index
/// in the workspace.
pub fn cache_for(state: Option<&Path>, workspace: &Path, incognito: bool) -> Option<PathBuf> {
    if incognito {
        return None;
    }
    Some(cache_under(state?, workspace))
}

/// The index directory for one workspace, directly under a directory that holds one per workspace.
///
/// Split out from [`cache_for`] because the same layout is used twice: under the state directory
/// for a session that keeps its index, and under [`SessionIndex`] for one that does not. Two
/// layouts would mean two directories to create, narrow and reason about, for a difference that is
/// only how long the parent lasts.
///
/// The name is a digest of the canonical path rather than the path flattened into one, so two
/// checkouts of the same project do not share an index and a directory that moved does not inherit
/// one. Not a cryptographic requirement: this only has to be stable and collision-resistant enough
/// that two workspaces on one machine differ.
fn cache_under(keep: &Path, workspace: &Path) -> PathBuf {
    let canonical = workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.to_path_buf());

    // FNV-1a over the path's bytes. Enough for a directory name, and no dependency for it.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in canonical.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }

    keep.join(CACHE_ROOT).join(format!("{hash:016x}"))
}

/// Where an index goes when nothing about this session outlives it.
///
/// LSP-10 keeps an index under `~/.bravebot` so that the next session does not pay for it again. A
/// session that adds nothing there has nowhere to keep one: incognito, and a machine
/// [STATE-2](../../../docs/specs/state-directory.md) leaves without a state directory at all. What
/// it must not do instead is drop the variable. An unset `CARGO_TARGET_DIR` resolves against the
/// working directory, which is the workspace the question was about, so the index lands in the
/// user's tree as a side effect of a read, the one outcome LSP-10 forbids outright.
///
/// So it goes to a directory of its own under the one the caller names, and goes with the session.
/// That directory is the user's cache directory and not the system temporary directory, which every
/// stage of `run` may write: a stage that replaced what is under it would change what a server
/// builds and loads with the person's access. The cost is the one LSP-10's "why not a temporary
/// directory" names, the index being built again next time, and it is the cost incognito already
/// accepts.
#[derive(Debug)]
struct SessionIndex {
    path: PathBuf,
}

impl SessionIndex {
    /// Make one, under `place`.
    ///
    /// Where there is no `place` the platform has no directory to give this account, and nothing
    /// else is used in its place: the system temporary directory is never the fallback.
    #[cfg(unix)]
    fn create(place: Option<&Path>) -> std::io::Result<Self> {
        let place = place.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "this account has no cache directory to keep a session's index in",
            )
        })?;
        Self::created_at(reserved_in(place)?)
    }

    /// Windows gives each account a temporary directory a stage does not write, so the name stays
    /// there.
    #[cfg(not(unix))]
    fn create(_place: Option<&Path>) -> std::io::Result<Self> {
        Self::created_at(reserved_name())
    }

    /// Where it is.
    fn path(&self) -> &Path {
        &self.path
    }

    /// [`SessionIndex::create`], at a named path, so a test can hand it one twice.
    ///
    /// **Created, never adopted.** A name already there may be one another account made, or a
    /// link into a directory of theirs. Adopting one would put an index derived from every file in
    /// the workspace where they can read it. `DirBuilder::create` is not recursive, so a name
    /// already there comes back as an error rather than as a directory, and the mode keeps another
    /// account out of what lands inside. On Unix the name is a random one under the account's cache
    /// directory, which no stage of `run` may write. Windows has no mode to set, and gives each
    /// user a temporary directory of their own, where the name is made by `reserved_name`.
    fn created_at(path: PathBuf) -> std::io::Result<Self> {
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = std::fs::DirBuilder::new();
            builder.mode(0o700);
            builder
        };
        #[cfg(not(unix))]
        let builder = std::fs::DirBuilder::new();
        builder.create(&path)?;
        // Resolved, because the platform's temporary directory is commonly reached through a link
        // and this path is handed to a build tool that will report paths under it back. Owned
        // before the name is resolved, so a name that will not resolve is still removed.
        let mut made = Self { path };
        made.path = made.path.canonicalize()?;
        Ok(made)
    }
}

impl Drop for SessionIndex {
    /// Take the directory and everything in it, which is what keeps the trade honest: a session
    /// that kept nothing under `~/.bravebot` has kept nothing anywhere else either.
    ///
    /// A failure is not reported: this runs as a session ends, where there is nobody left to tell
    /// and nothing useful to do about it.
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The directory `bravebot/lsp-sessions` under `place`, and a name in it taken from the operating
/// system's random source.
///
/// Each directory is refused where it is a link or belongs to another account, and is narrowed to
/// mode 0700, so what is inside is reached by this account alone. The name is random because one
/// made from the process id, the time or a count is one a program that can write `place` works out
/// and creates first. Nothing in it says which workspace is being indexed, which is a name in a
/// directory anybody on the machine may list.
#[cfg(unix)]
fn reserved_in(place: &Path) -> std::io::Result<PathBuf> {
    let root = place.join("bravebot");
    bravebot_sandbox::private::owner_only_directory(&root)?;
    let sessions = root.join("lsp-sessions");
    bravebot_sandbox::private::owner_only_directory(&sessions)?;
    Ok(sessions.join(bravebot_sandbox::private::random_name()?))
}

/// A name for a directory nothing has taken, in the temporary directory of an account.
///
/// The pid separates processes, the stamp separates sessions within one, and the count separates
/// two taken in the same moment: the clock behind the stamp holds a value for thousands of reads,
/// so two names taken together are routinely the same name. Nothing in it says which workspace is
/// being indexed, which is a name in a directory anybody on the machine can list.
#[cfg(not(unix))]
fn reserved_name() -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or(0);
    let nth = SESSION_INDEXES.fetch_add(1, Ordering::Relaxed);
    // The standard library answers which directory that is, so a machine that puts temporary files
    // somewhere unusual is honoured rather than guessed at. `created_at` above creates the name
    // with mode 0700 and refuses one already taken, which is the secure creation this rule asks
    // for.
    // nosemgrep: rust.lang.security.temp-dir.temp-dir
    std::env::temp_dir().join(format!("bravebot-lsp-{}-{stamp}-{nth}", std::process::id()))
}

/// What tells two names taken by one process apart.
#[cfg(not(unix))]
static SESSION_INDEXES: AtomicU64 = AtomicU64::new(0);

/// Create a cache directory, and the directories between it and the state directory, reachable
/// only by this user.
///
/// The index is derived from every file in the workspace, so who may read it is who may read the
/// workspace. The mode is asked for as each directory is created, because a directory keeps the
/// mode it was made with. This is for the state directory, which this program owns. The directories
/// a session that keeps nothing makes under the cache directory go through
/// `bravebot_sandbox::private`, which refuses a link and another account's directory.
fn create_cache(path: &Path) -> std::io::Result<()> {
    if let Some(state) = path.parent().and_then(Path::parent) {
        remove_misplaced_index(state);
    }
    create_private(path)?;
    mark_used(path);
    #[cfg(unix)]
    {
        // The directory holding one cache per workspace, narrowed for the same reason. This one and
        // no further: what the state directory itself is set to belongs to whichever subsystem
        // created it.
        if let Some(root) = path.parent()
            && root.file_name().is_some_and(|name| name == CACHE_ROOT)
        {
            narrow(root);
        }
    }
    Ok(())
}

/// Create one directory reachable only by this user, narrowing one that is already there.
///
/// A directory keeps the mode it was made with, so one an earlier run left open stays open unless
/// it is narrowed on the way past.
fn create_private(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)?;
        narrow(path);
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(path)
    }
}

/// Narrow one directory, unless the name is a link.
///
/// `set_permissions` follows a link, and where one leads is outside the two directories this crate
/// owns: a linked cache would have a language server client setting the mode of a directory
/// somewhere else in the user's home.
#[cfg(unix)]
fn narrow(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let is_link = std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink());
    if !is_link {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
}

/// Whether a message is a server beginning a piece of progress work.
///
/// Read from the method, from a token that is a string or a number as the protocol says, and from
/// `kind`, which is one of the protocol's own. Nothing a file or a server wrote in prose is read.
/// LSP-7 uses it to allow one renewed bounded wait after a timeout.
pub fn says_progress_began(message: &Value) -> bool {
    if message.get("method").and_then(Value::as_str) != Some("$/progress") {
        return false;
    }
    let Some(params) = message.get("params") else {
        return false;
    };
    let token = params.get("token");
    token.is_some_and(|token| token.is_string() || token.is_number())
        && params
            .get("value")
            .and_then(|value| value.get("kind"))
            .and_then(Value::as_str)
            == Some("begin")
}

/// Whether a message is a server saying its initial index is built.
///
/// Read from the shape of a progress notification, never from prose: what is looked at is whether
/// the token is one each ecosystem uses for its initial index and whether the value says `end`.
/// Both are protocol structure, so this decides nothing from a byte a file chose.
///
/// A free function so LSP-7 can be pinned without a live process: whether an answer is partial is
/// this decision and nothing else.
pub fn says_indexing_finished(message: &Value) -> bool {
    if message.get("method").and_then(Value::as_str) != Some("$/progress") {
        return false;
    }
    let Some(params) = message.get("params") else {
        return false;
    };
    let token = params.get("token").and_then(Value::as_str).unwrap_or("");
    let finished = params
        .get("value")
        .and_then(|value| value.get("kind"))
        .and_then(Value::as_str)
        == Some("end");

    // The token each server ends its last indexing pass with, taken from what real servers send
    // rather than from what their documentation implies. `rustAnalyzer/cachePriming` is the last of
    // seven passes rust-analyzer reports on this workspace, and the plausible-looking
    // `rustAnalyzer/Indexing` is sent by nothing: an earlier version of this waited for that name,
    // never saw it, and marked every answer partial for the life of the process.
    //
    // A token this does not know means answers stay marked partial, which is the safe direction to be
    // wrong in: LSP-7 makes a partial answer say so, and an answer wrongly called partial costs a
    // sentence where one wrongly called complete costs a deleted function.
    finished
        && matches!(
            token,
            "rustAnalyzer/cachePriming" | "gopls/loading" | "pyright/analysis"
        )
}

/// Read framed messages off a server's output until the pipe ends.
///
/// Runs on its own thread, so a blocking read never holds up a caller's deadline. Stops on the first
/// thing it cannot make sense of: a stream whose framing has desynchronised cannot be resynchronised
/// by guessing, and carrying on would attribute one message's body to another's header.
fn read_messages(mut stdout: BufReader<ChildStdout>, sender: &std::sync::mpsc::Sender<Value>) {
    loop {
        let mut headers = String::new();
        loop {
            let mut byte = [0u8; 1];
            match stdout.read(&mut byte) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            headers.push(byte[0] as char);
            if headers.ends_with("\r\n\r\n") {
                break;
            }
            // A server printing something that is not a header block would otherwise be read
            // forever, one byte at a time.
            if headers.len() > 8192 {
                return;
            }
        }

        let Some(length) = content_length(&headers) else {
            return;
        };

        let mut body = vec![0u8; length];
        if stdout.read_exact(&mut body).is_err() {
            return;
        }

        match serde_json::from_slice(&body) {
            Ok(message) => {
                // A closed channel means nobody is left to receive, so there is nothing to do but
                // stop.
                if sender.send(message).is_err() {
                    return;
                }
            }
            // One unparseable body is not a reason to abandon the stream: the framing is still in
            // step, so the next message is still readable.
            Err(_) => continue,
        }
    }
}

/// What a launch starts, whichever kind of server it is.
struct Spec {
    served: Served,
    /// The name looked up, which is what a missing binary is reported by.
    program: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
    initialization_options: Option<Value>,
    language_ids: BTreeMap<String, String>,
}

/// One running server.
pub struct Server {
    served: Served,
    /// The program that was actually launched: a declared server's own command, or whichever of a
    /// builtin language's candidates resolved ([`Language::server_candidates`]). What the roster
    /// shows, so a Python session running `ty` is never reported as running pyright-langserver.
    program: String,
    /// The language ids a declared server's extensions map to. Empty for one from the table.
    language_ids: BTreeMap<String, String>,
    /// Sent with `initialize`, for a declared server that has any.
    initialization_options: Option<Value>,
    child: Child,
    stdin: ChildStdin,
    /// Messages the reader thread has parsed, in the order they arrived.
    ///
    /// A thread rather than reading inline, because every bound here has to be a real one. Reading
    /// on this thread makes a deadline unenforceable: the check happens between messages, so a
    /// server that goes quiet mid-index blocks in `read` and no elapsed time is ever consulted.
    /// That is not hypothetical, it is what the first version of this did, and it held a turn open
    /// indefinitely against a real rust-analyzer indexing this workspace.
    incoming: std::sync::mpsc::Receiver<Value>,
    next_id: u64,
    root: PathBuf,
    /// Whether the server has said it finished indexing.
    ///
    /// Starts false and is set by a progress notification. LSP-7 reports an answer given before
    /// that as partial, because a `findReferences` against a half-built index looks exactly like
    /// one that found everything.
    indexed: bool,
    /// The progress tokens a declared server has begun and not ended.
    ///
    /// A declared server reports indexing under a token this crate cannot have fixed in advance, so
    /// what is read instead is structure: it has settled once it has begun some work and every piece
    /// of it has ended. Unused for a server from the table, whose end token is known.
    working: std::collections::BTreeSet<String>,
    /// Whether a declared server has begun any progress at all.
    began_work: bool,
    /// Whether a declared server sent the end token a server from the table is known by.
    told_finished: bool,
    /// Whether the server was already waited on for the whole bound, whichever kind it is.
    ///
    /// A server that reports no progress, or none this crate recognises as its index being built,
    /// never settles, and waiting out [`MAX_INDEX_WAIT`] on every question would make each one that
    /// slow. It is waited on once and answers partial after. One structurally valid `begin` after
    /// that clears it once, see [`Server::renewed`].
    waited: bool,
    /// Whether the bounded wait ended with the index still unsettled.
    timed_out: bool,
    /// Whether the one renewed wait LSP-7 allows after a timeout was already given.
    renewed: bool,
    /// The version last sent for each document the server has been told about, by URI.
    ///
    /// A document already open is changed rather than opened again, which a server may ignore, so
    /// a question or a diagnostics check after a write puts the bytes on disk in front of it
    /// either way, and versions only ever go up.
    opened: HashMap<String, i64>,
    /// Whether the `initialize` result advertised pull diagnostics (`diagnosticProvider`). Read
    /// once and used only to decide whether one `textDocument/diagnostic` request may be sent.
    pull_diagnostics: bool,
    /// How a read-only request is put again. [`RETRIES`] except where a test shortens the pause.
    retries: Retries,
}

/// Shows what it is but nothing it has sent, so a log line cannot leak a file's contents.
impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("language", &self.served.as_str())
            .field("program", &self.program)
            .field("pid", &self.child.id())
            .field("indexed", &self.indexed)
            .finish_non_exhaustive()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Asked to stop, then killed if it did not. LSP-8: a server must not outlive the agent.
        let _ = self.request_shutdown();
        let deadline = Instant::now() + SHUTDOWN_GRACE;
        let language = (
            "language",
            bravebot_diag::Field::word(self.served.diag_word()),
        );
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => {
                    bravebot_diag::info(
                        "lsp.exit",
                        &[language, ("how", bravebot_diag::Field::word("shutdown"))],
                    );
                    return;
                }
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        bravebot_diag::info(
            "lsp.exit",
            &[language, ("how", bravebot_diag::Field::word("killed"))],
        );
    }
}

impl Server {
    /// Start a server for this language, using its table's default candidate
    /// ([`Language::server`], the first of [`Language::server_candidates`]).
    ///
    /// `resolved` is the absolute path to the binary, so what runs is what a person was shown:
    /// RUN-8's reason, that `$PATH` and aliases decide what a name means and an approval must not
    /// follow a name onto a different binary.
    ///
    /// `cache` is where it keeps its index, from [`Servers::index_dir`]: under the state directory
    /// where this session keeps one between sessions, and under a directory that lasts the session
    /// where it does not. Always somewhere, never `None`. A server told nowhere is a server run in
    /// the workspace with no index location set, which writes the index into the workspace, so the
    /// type is what rules that out rather than a comment asking the caller not to.
    ///
    /// LSP-6: a missing binary is reported as missing rather than as an empty answer.
    ///
    /// For Python, where a language has more than one candidate, production code resolves which one
    /// answers first and calls [`Server::launch_candidate`] with that choice; this always starts the
    /// first, which is what a caller that has not resolved anything, such as most of this module's
    /// own tests, gets.
    pub fn launch(
        language: Language,
        resolved: &Path,
        root: &Path,
        cache: &Path,
        withheld: &[String],
    ) -> LspResult<Self> {
        let (program, args) = language.server();
        let args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
        Self::launch_candidate(language, program, &args, resolved, root, cache, withheld)
    }

    /// Start a server for this language, using the program and arguments a caller already chose
    /// from [`Language::server_candidates`] rather than deriving them again from the table: the
    /// caller resolved which one answered on `PATH`, and the launch must run that one and not
    /// silently fall back to the table's first entry.
    ///
    /// Everything else [`Server::launch`] says holds.
    pub fn launch_candidate(
        language: Language,
        program: &str,
        args: &[String],
        resolved: &Path,
        root: &Path,
        cache: &Path,
        withheld: &[String],
    ) -> LspResult<Self> {
        let spec = Spec {
            served: language.into(),
            program: program.to_string(),
            args: args.to_vec(),
            env: Vec::new(),
            initialization_options: None,
            language_ids: BTreeMap::new(),
        };
        Self::launch_spec(spec, resolved, root, cache, withheld)
    }

    /// Start a server a person declared.
    ///
    /// Everything [`Server::launch`] says holds: `resolved` is what the person was shown, `cache` is
    /// always somewhere, and a binary that is not there is reported as missing.
    pub fn launch_declared(
        declared: &Declared,
        resolved: &Path,
        root: &Path,
        cache: &Path,
        withheld: &[String],
    ) -> LspResult<Self> {
        let spec = Spec {
            served: Served::Declared(declared.name.as_str().into()),
            program: declared.command.clone(),
            args: declared.args.clone(),
            env: declared.env.clone(),
            initialization_options: declared.initialization_options.clone(),
            language_ids: declared.extensions.clone(),
        };
        Self::launch_spec(spec, resolved, root, cache, withheld)
    }

    fn launch_spec(
        spec: Spec,
        resolved: &Path,
        root: &Path,
        cache: &Path,
        withheld: &[String],
    ) -> LspResult<Self> {
        let served = spec.served.clone();
        let launched = Self::start(spec, resolved, root, cache, withheld);
        let language_word = ("language", bravebot_diag::Field::word(served.diag_word()));
        match &launched {
            Ok(_) => bravebot_diag::info(
                "lsp.launch",
                &[language_word, ("outcome", bravebot_diag::Field::word("ok"))],
            ),
            Err(error) => {
                let kind = match error {
                    LspError::NoBinary { .. } => "no_binary",
                    LspError::Start { .. } => "start",
                    _ => "other",
                };
                bravebot_diag::error(
                    "lsp.launch",
                    &[language_word, ("kind", bravebot_diag::Field::word(kind))],
                );
            }
        }
        launched
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one sequential launch: resolve the spec, point the ecosystem's index variable, \
                  spawn the process and build the server from it"
    )]
    fn start(
        spec: Spec,
        resolved: &Path,
        root: &Path,
        cache: &Path,
        withheld: &[String],
    ) -> LspResult<Self> {
        let Spec {
            served,
            program,
            args,
            env,
            initialization_options,
            language_ids,
        } = spec;

        // The user's environment reaches the server, because it runs with their access and a
        // toolchain reads its own variables to work: `CARGO_HOME`, `GOPATH`, `NODE_PATH`. What does
        // not reach it is this agent's own credentials, which is RUN-12 exactly: a person approving a
        // server read what it is and where it will run, and a credential travelling alongside was
        // granted without having been seen. The names come from the caller because which they are is
        // the host's business, the same reason `resolved` is passed in rather than looked up here.
        // Its `PATH` is bravebot's own: it runs the project's interpreter on purpose (LSP-5).
        // The host resolves the program before the person is asked, so `resolved` holds a path. A
        // value with no separator would be searched for on that `PATH`, so it is not started.
        let to_start =
            bravebot_sandbox::programs::Resolved::found_earlier(resolved).ok_or_else(|| {
                LspError::Start {
                    language: served.clone(),
                    detail: "the program is not an absolute path".into(),
                }
            })?;
        let mut command = bravebot_sandbox::programs::start(
            &to_start,
            bravebot_sandbox::programs::Inherits::Without(withheld),
            bravebot_sandbox::programs::SearchPath::Inherited,
            // A language server runs the project's toolchain on purpose (LSP-5).
            bravebot_sandbox::programs::CodeSelectors::Kept,
        );
        command.args(&args);

        // Where the index goes, said to each ecosystem in its own spelling. Nothing is written to the
        // workspace, which is LSP-10.
        //
        // Every directory the server is pointed at is made here rather than left to the server,
        // and a failure to make one stops the launch. A server handed a directory this process
        // could not create makes it itself, at the umask, and fills it with an index derived from
        // every file in the workspace: STATE-1 undone by the one case where it matters. Not
        // starting says so, where dropping the variable would silently write the index into the
        // tree instead, which is what LSP-10 forbids.
        let private = |path: &Path, create: fn(&Path) -> std::io::Result<()>| {
            create(path).map_err(|e| LspError::Start {
                language: served.clone(),
                detail: format!(
                    "its index directory {} could not be created: {e}",
                    path.display()
                ),
            })
        };
        private(cache, create_cache)?;
        match &served {
            Served::Builtin(Language::Rust) => {
                command.env("CARGO_TARGET_DIR", cache);
            }
            Served::Builtin(Language::Go) => {
                let build = cache.join("go-build");
                private(&build, create_private)?;
                command.env("GOCACHE", build);
            }
            // Neither TypeScript's nor Python's reads a variable for this, and nothing is known of
            // a declared one; all use the system temporary directory, and pointing that at the
            // cache keeps it out of the workspace.
            Served::Builtin(Language::TypeScript | Language::Python) | Served::Declared(_) => {
                command.env("TMPDIR", cache);
            }
        }
        // The person's own variables go last: they wrote them for this server.
        for (name, value) in &env {
            command.env(name, value);
        }

        // Under the gate every start of a program in this process shares with the creation of a
        // control channel, so a server started on another thread holds neither end of one.
        let mut child = bravebot_sandbox::process::starting_a_program(|| {
            command
                .current_dir(root)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                // A server's diagnostics are noisy and are not this process's business.
                .stderr(Stdio::null())
                .spawn()
        })
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                LspError::NoBinary {
                    language: served.clone(),
                    program: program.clone(),
                }
            } else {
                LspError::Start {
                    language: served.clone(),
                    detail: e.to_string(),
                }
            }
        })?;

        let stdin = child.stdin.take().ok_or_else(|| LspError::Start {
            language: served.clone(),
            detail: "the server's stdin was not available".into(),
        })?;
        let stdout = child.stdout.take().ok_or_else(|| LspError::Start {
            language: served.clone(),
            detail: "the server's stdout was not available".into(),
        })?;

        // The reader owns stdout and hands whole messages over. It ends when the pipe does, so a
        // server that exits closes the channel and every waiting read learns about it.
        let (sender, incoming) = std::sync::mpsc::channel();
        std::thread::spawn(move || read_messages(BufReader::new(stdout), &sender));

        let mut server = Self {
            served,
            program,
            language_ids,
            initialization_options,
            child,
            stdin,
            incoming,
            next_id: 1,
            root: root.to_path_buf(),
            indexed: false,
            working: std::collections::BTreeSet::new(),
            began_work: false,
            told_finished: false,
            waited: false,
            timed_out: false,
            renewed: false,
            opened: HashMap::new(),
            pull_diagnostics: false,
            retries: RETRIES,
        };
        server.initialize()?;
        Ok(server)
    }

    pub fn served(&self) -> &Served {
        &self.served
    }

    /// Whether the server has finished indexing.
    pub fn is_indexed(&self) -> bool {
        self.indexed
    }

    fn initialize(&mut self) -> LspResult<()> {
        let root_uri = path_to_uri(&self.root.to_string_lossy());
        let result = self.send_request(
            "initialize",
            Some(initialize_params(
                &root_uri,
                "bravebot",
                env!("CARGO_PKG_VERSION"),
                self.initialization_options.as_ref(),
            )),
            MAX_REQUEST_WAIT,
        )?;
        self.pull_diagnostics = advertises_pull_diagnostics(&result);
        self.notify("initialized", Some(serde_json::json!({})))
    }

    fn request_shutdown(&mut self) -> LspResult<()> {
        // Best effort: the process is killed if this does not land.
        self.send_request("shutdown", None, SHUTDOWN_GRACE)?;
        self.notify("exit", None)
    }

    fn notify(&mut self, method: &str, params: Option<Value>) -> LspResult<()> {
        let notification = RpcNotification::new(method, params);
        let body = serde_json::to_string(&notification).map_err(|e| LspError::Transport {
            language: self.served.clone(),
            detail: e.to_string(),
        })?;
        self.write(&frame(&body))
    }

    fn write(&mut self, framed: &str) -> LspResult<()> {
        self.stdin
            .write_all(framed.as_bytes())
            .and_then(|()| self.stdin.flush())
            .map_err(|e| LspError::Transport {
                language: self.served.clone(),
                detail: format!("could not send a request: {e}"),
            })
    }

    /// Take the next message, waiting no longer than `budget`.
    ///
    /// Three outcomes, and they are genuinely different: a message, the budget running out, or the
    /// server having closed its output. The middle one is what makes every bound in this module
    /// real.
    fn next_message(&mut self, budget: Duration) -> LspResult<Option<Value>> {
        match self.incoming.recv_timeout(budget) {
            Ok(message) => Ok(Some(message)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(LspError::Exited {
                language: self.served.clone(),
            }),
        }
    }

    /// Send a request and wait for the reply with this id.
    ///
    /// Notifications arriving in between are read for whether indexing finished and otherwise
    /// dropped: this client handles no server-initiated request, so a server asking it to act gets
    /// no answer rather than an error.
    fn send_request(
        &mut self,
        method: &str,
        params: Option<Value>,
        budget: Duration,
    ) -> LspResult<Value> {
        let reply = self.exchange(method, params, budget)?;
        Self::answered(&self.served, method, reply)
    }

    /// Put a read-only request, and put it again while the server says it cannot answer yet.
    ///
    /// LSP-7. A server that is still loading a project answers `ContentModified` or
    /// `ServerCancelled` to a request that was well formed, and the protocol says to send it
    /// again. The request is sent at most [`Retries::attempts`] times, and no send is started
    /// once the next one would begin after [`Retries::window`] from the first. Every other
    /// outcome ends it at once: a result, any other code, a timeout, a server that exited.
    ///
    /// Only a method of the closed list (LSP-1) is put again. Anything else is sent once, so a
    /// method that can have an effect is never sent twice because a server answered one of these
    /// two codes.
    ///
    /// What is read to decide is the error code and the count and the clock this process keeps.
    /// The server chooses the code, so this is a branch on a number a server wrote, recorded under
    /// Known costs in `docs/specs/labels.md`. The sentence beside the code is never read (LSP-5).
    ///
    /// Between two sends the server's messages are still read, so progress it reports meanwhile
    /// settles the index and the answer that follows is not reported as partial for nothing.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the same signature as send_request, and each send takes its own copy"
    )]
    fn send_read_only(
        &mut self,
        method: &str,
        params: Option<Value>,
        budget: Duration,
    ) -> LspResult<Value> {
        let attempts = if is_a_read_only_method(method) {
            self.retries.attempts
        } else {
            1
        };
        let started = Instant::now();
        let mut sent = 0;
        loop {
            sent += 1;
            let reply = self.exchange(method, params.clone(), budget)?;
            let again = matches!(&reply, Reply::Rejected(code) if RETRIED.contains(code))
                && sent < attempts
                && started.elapsed() + self.retries.pause <= self.retries.window;
            if !again {
                return Self::answered(&self.served, method, reply);
            }
            self.read_for(self.retries.pause)?;
        }
    }

    /// Read what the server sends for `pause`, noting progress and dropping the rest.
    fn read_for(&mut self, pause: Duration) -> LspResult<()> {
        let until = Instant::now() + pause;
        loop {
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(());
            }
            if let Some(message) = self.next_message(remaining)? {
                self.note_progress(&message);
            }
        }
    }

    /// What a reply to `method` means to a caller.
    ///
    /// `ContentModified` is the protocol saying the index moved under the request, which happens
    /// while a server is still settling. One that is still being answered with it, after the
    /// retries a read-only request is given, is answered as nothing found. LSP-7 marks that answer
    /// partial only where the index has not settled.
    ///
    /// The code and the method are structure, and they are the whole of what is reported when
    /// anything else is rejected: the sentence the server sent with them is prose it composed,
    /// which LSP-5 keeps out of the planner's context. [`Reply::Rejected`] does not carry it, so
    /// there is none to drop.
    fn answered(served: &Served, method: &str, reply: Reply) -> LspResult<Value> {
        match reply {
            Reply::Result(value) => Ok(value),
            Reply::Rejected(CONTENT_MODIFIED) => Ok(Value::Null),
            Reply::Rejected(code) => Err(LspError::Server {
                language: served.clone(),
                code,
                method: method.to_string(),
            }),
        }
    }

    /// Send a request once and wait for the reply with its id.
    fn exchange(
        &mut self,
        method: &str,
        params: Option<Value>,
        budget: Duration,
    ) -> LspResult<Reply> {
        let id = self.next_id;
        self.next_id += 1;

        let request = RpcRequest::new(id, method, params);
        let body = serde_json::to_string(&request).map_err(|e| LspError::Transport {
            language: self.served.clone(),
            detail: e.to_string(),
        })?;
        self.write(&frame(&body))?;

        let deadline = Instant::now() + budget;
        loop {
            // What is left of the budget, so a stream of notifications cannot extend it: each wait
            // is bounded by the time remaining rather than by the whole allowance again.
            let remaining = deadline.saturating_duration_since(Instant::now());
            let Some(message) = self.next_message(remaining)? else {
                return Err(LspError::TimedOut {
                    language: self.served.clone(),
                    method: method.to_string(),
                });
            };
            self.note_progress(&message);

            let response: RpcResponse = match serde_json::from_value(message) {
                Ok(response) => response,
                // Not a response shape; a notification or a server-initiated request.
                Err(_) => continue,
            };

            if response.id != Some(id) {
                continue;
            }

            if let Some(error) = response.error {
                return Ok(Reply::Rejected(error.code));
            }

            // A query that matched nothing answers with null, which is an answer.
            return Ok(Reply::Result(response.result.unwrap_or(Value::Null)));
        }
    }

    /// Put a request that carries a position, taking a rejection of it as nothing found.
    ///
    /// LSP-2: a file changes under an agent, so a line number that was right when a search
    /// reported it is an ordinary thing to be stale by the time the planner names it. A server
    /// asked about a position past the end of a file answers with an error, gopls with `line
    /// number 9999 out of range 0-8`, and surfacing that as a refusal tells the planner the tool
    /// is broken when the truth is that there is nothing there.
    ///
    /// Every rejection a server raises in its own numbering is taken this way rather than the
    /// out-of-range ones alone, because the only thing separating those is the sentence the server
    /// wrote: gopls answers code `0` for an out-of-range line and for a fault of its own alike.
    /// Reading that sentence would be a decision taken from bytes a file chose, which is the one
    /// thing this crate may not do.
    ///
    /// What is read instead is structure, the same structure [`CONTENT_MODIFIED`] is read from: the
    /// request that was put, the code the protocol assigns, and whether the file was there to open.
    ///
    /// A [`NOT_AN_ABSENCE`] code is kept a failure, because each of those says something other
    /// than that the server looked and found nothing.
    ///
    /// `opened` is the same thing from the other side. A position in a file this process could not
    /// read may be stale, or the path may simply not be there, and nothing found would assert the
    /// first of those. Whether a file opened is a fact about the filesystem rather than about any
    /// byte in it, so reading it decides nothing from content.
    fn ask_at_a_position(&mut self, method: &str, params: Value, opened: bool) -> LspResult<Value> {
        match self.send_read_only(method, Some(params), MAX_REQUEST_WAIT) {
            Err(LspError::Server { code, .. }) if opened && !NOT_AN_ABSENCE.contains(&code) => {
                Ok(Value::Null)
            }
            answer => answer,
        }
    }

    /// Tell the server about a document, which is what makes it answerable.
    ///
    /// The contents are read off disk and handed straight over. This module never looks at them; see
    /// the note in [`Server::ask`] about why passing them through is a carry rather than a read.
    fn send_open(&mut self, path: &str, uri: &str) -> LspResult<()> {
        let text = std::fs::read_to_string(path).map_err(|e| LspError::Transport {
            language: self.served.clone(),
            // No path in the sentence: `path` is where a link landed, a name whoever made the link
            // chose, and this error is told to the planner (LABEL-3). An I/O error names none.
            detail: format!("could not read the file to open it: {e}"),
        })?;

        let language_id = match &self.served {
            Served::Builtin(Language::Rust) => "rust",
            Served::Builtin(Language::TypeScript) => "typescript",
            Served::Builtin(Language::Python) => "python",
            Served::Builtin(Language::Go) => "go",
            // Decided from the path alone, like the choice of server. A path the declaration does
            // not name was never routed here, so the fallback is only a word the protocol accepts.
            Served::Declared(_) => Path::new(path)
                .extension()
                .and_then(|e| e.to_str())
                .and_then(|e| self.language_ids.get(&e.to_ascii_lowercase()))
                .map_or("plaintext", String::as_str),
        };

        self.notify(
            "textDocument/didOpen",
            Some(serde_json::json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": language_id,
                    "version": 1,
                    "text": text,
                }
            })),
        )?;
        self.opened.insert(uri.to_string(), 1);
        Ok(())
    }

    /// Put the file as it is on disk in front of the server: opened if it has not seen it, changed
    /// if it has.
    fn open(&mut self, path: &str, uri: &str) -> LspResult<()> {
        let Some(version) = self.opened.get(uri).copied() else {
            return self.send_open(path, uri);
        };
        let text = std::fs::read_to_string(path).map_err(|e| LspError::Transport {
            language: self.served.clone(),
            detail: format!("could not read the file to send it: {e}"),
        })?;
        self.notify(
            "textDocument/didChange",
            Some(serde_json::json!({
                "textDocument": { "uri": uri, "version": version + 1 },
                "contentChanges": [{ "text": text }],
            })),
        )?;
        self.opened.insert(uri.to_string(), version + 1);
        Ok(())
    }

    /// What the server says is wrong with a file, as it stands on disk now.
    ///
    /// LSP-12. Sends the file and waits up to [`MAX_DIAGNOSTICS_WAIT`] for the server to publish
    /// about it, taking the last notice that arrives. `None` is the server not having said
    /// anything in time, which is a different fact from a notice with nothing in it. The index is
    /// not waited for: [`Diagnostics`]' caller is told through [`Server::is_indexed`] whether what
    /// came back may be short.
    pub fn diagnostics(&mut self, path: &str) -> LspResult<Option<Diagnostics>> {
        self.last_notice(path, diagnostics_in, pull_diagnostics_in)
    }

    /// Send the file and read the last notice the server publishes about it with `read`.
    ///
    /// `read` picks what to take out of a notice, so a caller that wants no prose passes a reader
    /// that never touches it.
    ///
    /// A server whose `initialize` result advertised pull diagnostics that has published nothing
    /// by [`DIAGNOSTICS_PULL_AFTER`] is sent one `textDocument/diagnostic` request, and `pulled`
    /// reads its result the way `read` reads a notice. The result is held, and a notice published
    /// after the request, whether before or after its reply, is the answer in place of it, taken by
    /// the rule that settles any notice. A result nothing replaced is returned when the wait ends,
    /// so a server that only answers pulls takes the whole wait. The response is matched by its id
    /// in this loop, not by [`Server::send_request`], which would drop a notice arriving
    /// meanwhile. LSP-12.
    fn last_notice<T>(
        &mut self,
        path: &str,
        read: impl Fn(&Value, &str, i64) -> Option<T>,
        pulled: impl Fn(&Value) -> Option<T>,
    ) -> LspResult<Option<T>> {
        let uri = path_to_uri(path);
        // What was already queued predates the bytes about to be sent, so a notice in it describes
        // a version of the file that is gone.
        while let Ok(Some(message)) = self.next_message(Duration::ZERO) {
            self.note_progress(&message);
        }
        self.open(path, &uri)?;
        let sent = self.opened.get(&uri).copied().unwrap_or(1);

        let started = Instant::now();
        let deadline = started + MAX_DIAGNOSTICS_WAIT;
        let pull_at = started + DIAGNOSTICS_PULL_AFTER;
        let mut latest = None;
        let mut held = None;
        let mut quiet_from: Option<Instant> = None;
        let mut pull_sent = false;
        let mut pull_id: Option<u64> = None;
        loop {
            let pull_due = self.pull_diagnostics && !pull_sent && latest.is_none();
            if pull_due && Instant::now() >= pull_at {
                pull_sent = true;
                pull_id = Some(self.send_pull(&uri)?);
                continue;
            }
            let mut remaining = deadline.saturating_duration_since(Instant::now());
            if let Some(since) = quiet_from {
                remaining = remaining
                    .min((since + DIAGNOSTICS_SETTLE).saturating_duration_since(Instant::now()));
            }
            if remaining.is_zero() {
                return Ok(latest.or(held));
            }
            if pull_due {
                remaining = remaining.min(pull_at.saturating_duration_since(Instant::now()));
            }
            // A server that closes its output is the one failure here: a timeout is an answer.
            let Some(message) = self.next_message(remaining)? else {
                // Out of time, or the moment for the pull request: the top of the loop tells which.
                continue;
            };
            self.note_progress(&message);
            let is_response = message.get("method").is_none();
            if is_response
                && pull_id.is_some()
                && message.get("id").and_then(Value::as_u64) == pull_id
            {
                pull_id = None;
                // An error reply, `ServerCancelled` and `ContentModified` included, has no result
                // and is no report. So is `unchanged`: no `previousResultId` was sent.
                if latest.is_none() {
                    held = message.get("result").and_then(&pulled);
                }
                continue;
            }
            if let Some(found) = read(&message, &uri, sent) {
                latest = Some(found);
                quiet_from = Some(Instant::now());
            }
        }
    }

    /// Write one `textDocument/diagnostic` request and return its id. The reply is read by the
    /// caller, which is also reading notices.
    fn send_pull(&mut self, uri: &str) -> LspResult<u64> {
        let id = self.next_id;
        self.next_id += 1;
        let request = RpcRequest::new(
            id,
            "textDocument/diagnostic",
            Some(pull_diagnostics_params(uri)),
        );
        let body = serde_json::to_string(&request).map_err(|e| LspError::Transport {
            language: self.served.clone(),
            detail: e.to_string(),
        })?;
        self.write(&frame(&body))?;
        Ok(id)
    }

    /// The `diagnostics` operation: what the server publishes about a file, in two halves.
    ///
    /// LSP-13. The severities and lines are structure and travel as [`Diagnostics`]. The messages
    /// are content, handed back as a bare string for the caller to label. Both are read from the
    /// same notice, so the lines the planner is told and the messages it may later vet describe the
    /// same bytes. A server that publishes nothing in time is [`LspError::NoReport`], not a clean
    /// file.
    fn report(&mut self, path: &str) -> LspResult<Answer> {
        let published = self.last_notice(
            path,
            |message, uri, sent| {
                Some((
                    diagnostics_in(message, uri, sent)?,
                    diagnostic_text_in(message, uri, sent)?,
                ))
            },
            |result| {
                Some((
                    pull_diagnostics_in(result)?,
                    pull_diagnostic_text_in(result)?,
                ))
            },
        )?;
        let Some((found, text)) = published else {
            return Err(LspError::NoReport {
                language: self.served.clone(),
            });
        };
        Ok(Answer {
            locations: Vec::new(),
            // Whether there is anything to hand back is read from the count, an integer the
            // notice reported, and never from the length of the words.
            text: (found.count() > 0).then_some(text),
            diagnostics: Some(found),
            partial: !self.indexed,
        })
    }

    /// Notice a server saying it has finished indexing.
    fn note_progress(&mut self, message: &Value) {
        if says_indexing_finished(message) {
            self.indexed = true;
        }
        if matches!(self.served, Served::Declared(_)) {
            self.told_finished |= says_indexing_finished(message);
            self.note_declared_progress(message);
        }
        // LSP-7: a new episode of work after the bounded wait was spent earns one more wait, once.
        // Read from the method, the token's presence and `kind`, which are protocol structure.
        if self.waited
            && self.timed_out
            && !self.renewed
            && !self.indexed
            && says_progress_began(message)
        {
            self.waited = false;
            self.timed_out = false;
            self.renewed = true;
        }
    }

    /// Take what is already queued through [`Server::note_progress`], waiting for nothing.
    ///
    /// A completion queued after a timed-out wait settles the index before an answer says whether it
    /// is partial.
    fn note_queued_progress(&mut self) {
        while let Ok(Some(message)) = self.next_message(Duration::ZERO) {
            self.note_progress(&message);
        }
    }

    /// Settle a declared server from the shape of its progress notifications.
    ///
    /// Never from the words in one: a token is compared only to the tokens this server began, and
    /// `kind` is one of the protocol's own two.
    fn note_declared_progress(&mut self, message: &Value) {
        if message.get("method").and_then(Value::as_str) != Some("$/progress") {
            return;
        }
        let Some(params) = message.get("params") else {
            return;
        };
        let token = params
            .get("token")
            .map(Value::to_string)
            .unwrap_or_default();
        match params
            .get("value")
            .and_then(|value| value.get("kind"))
            .and_then(Value::as_str)
        {
            Some("begin") => {
                self.began_work = true;
                self.working.insert(token);
            }
            Some("end") => {
                self.working.remove(&token);
            }
            _ => {}
        }
        // Recomputed at each message rather than latched, so work begun after a quiet moment unsettles
        // a server that looked settled, and an answer given meanwhile says it may be short.
        self.indexed = self.told_finished || (self.began_work && self.working.is_empty());
    }

    /// Wait for the index to settle, up to [`MAX_INDEX_WAIT`].
    ///
    /// Reaching the bound is not a failure: the caller answers from what the index has and says the
    /// answer is partial, which is LSP-7.
    fn settle(&mut self) {
        self.settle_for(MAX_INDEX_WAIT);
    }

    fn settle_for(&mut self, bound: Duration) {
        self.note_queued_progress();
        if self.indexed || self.waited {
            return;
        }
        self.wait_for_index(bound);
        // Recorded for every kind of server once the wait is over, so a begin that arrives during
        // the wait is part of it and not a renewal of it.
        self.waited = true;
        self.timed_out = !self.indexed;
    }

    fn wait_for_index(&mut self, bound: Duration) {
        let deadline = Instant::now() + bound;
        while !self.indexed {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return;
            }
            // Nothing is sent to prompt a message; this waits for what the server says on its own.
            // A server that has gone quiet times out here rather than blocking, which is the whole
            // reason the reader is on its own thread.
            match self.next_message(remaining) {
                Ok(Some(message)) => self.note_progress(&message),
                // Out of time, or the server is gone. Either way the caller answers from what the
                // index has and marks it partial, which is LSP-7.
                Ok(None) | Err(_) => return,
            }
        }
    }

    /// Ask one read-only question.
    ///
    /// The answer separates structure from content: locations come back as [`crate::Location`]
    /// values, and hover text comes back as a `String` the caller labels. LSP-3 is why those are two
    /// fields.
    pub fn ask(&mut self, question: &Question<'_>) -> LspResult<Answer> {
        self.settle();

        let operation = question.operation;
        // Answered from a notice the server publishes, and ahead of the requests below: `method()`
        // names that notice, which is nothing a client may put as a request.
        if operation == Operation::Diagnostics {
            return self.report(question.path);
        }
        let uri = path_to_uri(question.path);

        // The protocol requires a document be opened before it is asked about: a server answers
        // `file not found` otherwise, however plainly the file exists on disk, because its own view
        // of a document is the one the client told it about. Sent per question, as a change where the
        // server already holds the document: opening an open document again is a protocol error
        // that servers tolerate differently, and the bytes on disk may have moved since it was told.
        //
        // The bytes travel through this function and are never examined. That is the carry the label
        // rules permit and it is worth being exact about: nothing here branches on the contents,
        // compares them, or derives a position from them, so no decision is taken from a byte a file
        // chose. What the server does with them produces locations, which LSP-3 governs.
        // A file that cannot be read is not a failure of this call: the question is put anyway, and
        // a server that has the document indexed already answers from that. It does decide what a
        // rejection of that question means, which is why the outcome is kept rather than dropped.
        let opened = operation.needs_position() && self.open(question.path, &uri).is_ok();
        debug_assert!(
            !operation.sends_a_position() || operation.needs_position(),
            "a position is stated about a file, so anything sending one opens one first"
        );
        let result = if operation == Operation::WorkspaceSymbol {
            self.send_read_only(
                operation.method(),
                Some(serde_json::json!({ "query": question.query.unwrap_or_default() })),
                MAX_REQUEST_WAIT,
            )?
        } else if operation.needs_prepared_item() {
            // Both directions need an item first, and a position with no symbol at it prepares
            // nothing, which is an empty answer rather than an error.
            let prepared = self.ask_at_a_position(
                "textDocument/prepareCallHierarchy",
                position_params(&uri, question.line, question.character),
                opened,
            )?;
            let item = match &prepared {
                Value::Array(items) if !items.is_empty() => items[0].clone(),
                _ => {
                    return Ok(Answer {
                        partial: !self.indexed,
                        ..Answer::default()
                    });
                }
            };
            self.send_read_only(
                operation.method(),
                Some(serde_json::json!({ "item": item })),
                MAX_REQUEST_WAIT,
            )?
        } else if !operation.sends_a_position() {
            // `documentSymbol` names a file and asks about the whole of it, so there is no
            // position to be out of range and a failure here is the server's own. Asked of the
            // predicate rather than of the operation, so an operation of the same shape added
            // later does not fall through to the position rules by default.
            self.send_read_only(
                operation.method(),
                Some(serde_json::json!({ "textDocument": { "uri": uri } })),
                MAX_REQUEST_WAIT,
            )?
        } else {
            let params = if operation == Operation::References {
                reference_params(&uri, question.line, question.character)
            } else {
                position_params(&uri, question.line, question.character)
            };
            self.ask_at_a_position(operation.method(), params, opened)?
        };

        Ok(Answer {
            locations: locations_in(&result),
            text: (operation == Operation::Hover)
                .then(|| hover_text(&result))
                .flatten(),
            diagnostics: None,
            // LSP-7: an answer given before the index settled is partial, whatever it found.
            partial: !self.indexed,
        })
    }
}

/// One question, whole.
///
/// Bundled rather than passed as five arguments because these are one thing: every field is routing,
/// and a caller assembling them separately is a caller that can get the position and the path out of
/// step. `path` is absolute, since that is what a server opens.
#[derive(Debug, Clone, Copy)]
pub struct Question<'a> {
    pub operation: Operation,
    pub path: &'a str,
    /// 1-based, as the planner stated it.
    pub line: usize,
    /// 1-based, as the planner stated it.
    pub character: usize,
    /// The name to look for, for `workspaceSymbol` alone.
    pub query: Option<&'a str>,
}

/// The programs of the servers a session has started, readable by a caller that is not the one
/// asking.
///
/// A second view of [`Servers`] rather than a lock on it: `Servers` is held for the whole of one
/// question, an approval prompt included, so a screen redrawing while a question waits cannot
/// read it. This is written after a server starts and when the set is dropped, behind a lock held
/// for the length of a copy.
///
/// It holds the name from the fixed table ([`Language::server`]) or the command a person's own
/// declaration gave, which is the program the person approved at LSP-5, and never anything a server
/// says about itself.
#[derive(Debug, Clone, Default)]
pub struct Roster(Arc<Mutex<Vec<String>>>);

impl Roster {
    /// The programs of the servers running, in name order.
    pub fn programs(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .clone()
    }

    /// A roster already holding the servers for `languages`, which is what a screen under test
    /// needs in place of a process to start.
    pub fn of(languages: impl IntoIterator<Item = Language>) -> Self {
        let roster = Self::default();
        let mut programs: Vec<String> = languages
            .into_iter()
            .map(|language| language.server().0.to_string())
            .collect();
        programs.sort_unstable();
        roster.set(programs);
        roster
    }

    fn set(&self, programs: Vec<String>) {
        *self.0.lock().unwrap_or_else(|held| held.into_inner()) = programs;
    }
}

/// The servers a session has started, one per language.
///
/// LSP-8: started on the first request for a language, kept for the session, and stopped when this
/// is dropped.
pub struct Servers {
    running: HashMap<Key, Server>,
    /// What the person's own directory declares, in the order a path is tried against them.
    declared: Vec<Declared>,
    root: PathBuf,
    /// `~/.bravebot` itself, not the home it sits in.
    state: Option<PathBuf>,
    /// How a program name becomes the file it names.
    ///
    /// Supplied rather than done here, for the reason [`Server::launch`] takes a resolved path:
    /// `$PATH` is the host's business, and this crate has no opinion about it. It also keeps the
    /// lookup in one place for the whole repository, so a name cannot mean one binary to `run` and
    /// another to this.
    resolve: fn(&str) -> Option<PathBuf>,
    /// Whether this session keeps nothing under `~/.bravebot`, so no index is kept between
    /// sessions.
    incognito: bool,
    /// Where the index goes when there is nothing to keep one in.
    ///
    /// Made on the first launch that needs it rather than with this value, so a session that asks
    /// nothing of a server leaves nothing behind at all, and held here because the lifetime it
    /// wants is the session's: this is built once for one and carried by the turn.
    session: Option<SessionIndex>,
    /// The directory [`SessionIndex`] is made under: a place of this user's that no stage may
    /// write. `None` until [`Servers::session_indexes_in`] names one, and a session that keeps
    /// nothing then starts no server.
    session_place: Option<PathBuf>,
    /// This agent's own credential names, withheld from every server. RUN-12's reason.
    ///
    /// Asked at each launch rather than once, because servers start lazily (LSP-8) and a provider
    /// block added after the session began names a variable a later server must not receive.
    withheld: fn() -> Vec<String>,
    /// What the running servers are, for a screen that may not take this set's lock.
    roster: Roster,
    /// The program and arguments [`Servers::resolve_builtin`] chose for a builtin language, kept
    /// past a refusal or a launch that failed so a later question in the same session is put to the
    /// same program rather than resolving again and reaching a different one. Set once per language
    /// per session and never cleared: a running server already answers from `running` without
    /// consulting this, and a language with no server running still owes every later question the
    /// candidate the person was first asked about.
    ///
    /// Holds the program's name, not a resolved path: a resolved path is looked up again on every
    /// attempt (`(self.resolve)(program)` in [`Servers::ask`]), so a directory SANDBOX-30 left out
    /// becoming writable later, or the program moving elsewhere on `PATH`, is read by that lookup
    /// each time rather than by a path cached when the directory was not yet writable.
    resolved_builtins: HashMap<Language, (String, Vec<String>)>,
}

impl std::fmt::Debug for Servers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Servers")
            .field("running", &self.running.len())
            .finish_non_exhaustive()
    }
}

impl Servers {
    pub fn new(
        root: impl Into<PathBuf>,
        state: Option<PathBuf>,
        resolve: fn(&str) -> Option<PathBuf>,
        incognito: bool,
        withheld: fn() -> Vec<String>,
    ) -> Self {
        Self {
            running: HashMap::new(),
            declared: Vec::new(),
            root: root.into(),
            state,
            resolve,
            incognito,
            session: None,
            session_place: None,
            withheld,
            roster: Roster::default(),
            resolved_builtins: HashMap::new(),
        }
    }

    /// Name the directory a session that keeps no index makes its own directory under.
    ///
    /// It has to be one no stage of `run` may write, which the system temporary directory is not,
    /// and one outside the state directory, which such a session adds nothing to. The caller that
    /// knows the account's cache directory passes it. Left unnamed, a session that keeps nothing
    /// starts no server, under LSP-6.
    #[must_use]
    pub fn session_indexes_in(mut self, place: Option<PathBuf>) -> Self {
        self.session_place = place;
        self
    }

    /// Report the running servers to `roster` from now on, and say which are running now.
    pub fn reporting_to(&mut self, roster: Roster) {
        self.roster = roster;
        self.publish();
    }

    /// Read from each running server's own `program` rather than from the table, so a Python
    /// session running `ty` is reported as running `ty` and not as running the table's default of
    /// pyright-langserver.
    fn publish(&self) {
        let mut programs: Vec<String> = self
            .running
            .values()
            .map(|server| server.program.clone())
            .collect();
        programs.sort_unstable();
        self.roster.set(programs);
    }

    /// How many servers are running. Zero until something asks.
    pub fn running(&self) -> usize {
        self.running.len()
    }

    /// The programs of the servers running, in name order.
    pub fn programs(&self) -> Vec<String> {
        self.roster.programs()
    }

    /// Replace what the person's own directory declares.
    ///
    /// Called with what was just read, so a declaration edited mid-session is the one the next
    /// question meets. A running server whose declaration is gone or changed is stopped: its digest
    /// is not one in the list, and keeping it would answer from a program nobody approved in its
    /// present form. The one a changed declaration starts is asked about as any other is.
    pub fn declare(&mut self, declared: Vec<Declared>) {
        self.declared = declared;
        let declared = &self.declared;
        self.running.retain(|key, _| match key {
            Key::Builtin(_) => true,
            Key::Declared(digest) => declared.iter().any(|d| &d.digest == digest),
        });
        self.publish();
    }

    /// Which server a file is asked of.
    ///
    /// Decided from the path alone (LSP-2). A declaration is the person's own word about a language,
    /// so where one names the extension it wins over the table, and the first declaration to name
    /// it wins over a later one.
    fn target(&self, question: &Question<'_>) -> LspResult<Target> {
        if let Some(index) = self
            .declared
            .iter()
            .position(|declared| declared.serves(question.path).is_some())
        {
            return Ok(Target::Declared(index));
        }
        if let Some(language) = Language::for_path(question.path) {
            return Ok(Target::Builtin(language));
        }
        if question.operation.needs_position() {
            return Err(LspError::NoServerFor {
                path: question.path.to_string(),
            });
        }
        // `workspaceSymbol` ranges over the tree and names no file, so it goes to whichever server
        // is already running. That is deliberate rather than a fallback: starting a server on a
        // query with no file in it would mean guessing at the language from a symbol name.
        // Of several, the first in a fixed order: a table server, then a declared one by digest, so the
        // same query goes to the same server however the map happens to be laid out.
        match self
            .running
            .keys()
            .min()
            .ok_or(LspError::NoServerForQuery)?
        {
            Key::Builtin(language) => Ok(Target::Builtin(*language)),
            Key::Declared(digest) => self
                .declared
                .iter()
                .position(|declared| &declared.digest == digest)
                .map(Target::Declared)
                .ok_or(LspError::NoServerForQuery),
        }
    }

    /// Ask about a position in a file, starting a server for its language if none is running.
    ///
    /// LSP-9: the capability is checked before anything is launched, so a run that was not granted it
    /// does not get a process started on its behalf.
    ///
    /// `approve` is asked once per server, and only when a server is not already running. It is a
    /// callback rather than a decision passed in because whether to ask depends on what is running,
    /// which is this type's business, while how to ask is the caller's: the prompt belongs where the
    /// person is, and this crate has no way to reach them. It is handed the policy so that whatever
    /// the answer is to be recorded as is recorded before the server starts, as a gate is recorded
    /// when it decides (TRACE-5).
    pub fn ask<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        question: &Question<'_>,
        approve: &mut dyn FnMut(&mut Policy<'_, S>, &Starting<'_>) -> bool,
    ) -> LspResult<Answer> {
        policy
            .before_capability(Capability::LanguageServer)
            .map_err(LspError::Denied)?;

        let target = self.target(question)?;
        let (key, served, build_tooling) = match &target {
            Target::Builtin(language) => (
                Key::Builtin(*language),
                Served::Builtin(*language),
                BuildTooling::Runs,
            ),
            Target::Declared(index) => {
                let declared = &self.declared[*index];
                (
                    Key::Declared(declared.digest.clone()),
                    Served::Declared(declared.name.as_str().into()),
                    BuildTooling::Unknown,
                )
            }
        };

        if !self.running.contains_key(&key) {
            // LSP-6: a binary that is not installed is said to be missing here, before anything is
            // launched, rather than surfacing as a process that exited. The two are different facts
            // and must not render alike. A builtin language tries its candidates in the fixed order
            // LSP-5 gives them (Pyright before `ty`, for Python); a declared server has exactly the
            // one command its declaration names.
            let (program, args, resolved) = match &target {
                Target::Builtin(language) => match self.resolved_builtins.get(language) {
                    Some((program, args)) => {
                        let resolved =
                            (self.resolve)(program).ok_or_else(|| LspError::NoBinary {
                                language: served.clone(),
                                program: program.clone(),
                            })?;
                        (program.clone(), args.clone(), resolved)
                    }
                    None => {
                        let (program, args, resolved) = self.resolve_builtin(*language)?;
                        self.resolved_builtins
                            .insert(*language, (program.clone(), args.clone()));
                        (program, args, resolved)
                    }
                },
                Target::Declared(index) => {
                    let declared = &self.declared[*index];
                    let resolved =
                        (self.resolve)(&declared.command).ok_or_else(|| LspError::NoBinary {
                            language: served.clone(),
                            program: declared.command.clone(),
                        })?;
                    (declared.command.clone(), declared.args.clone(), resolved)
                }
            };

            // LSP-5: asked before anything starts, and a refusal is not a failure of the tool. The
            // planner is told it was refused, which is what it needs to know: retrying will not help.
            // The command shown is the one just resolved, so a person approving a Python server with
            // no Pyright sees `ty` and its arguments rather than the table's default.
            let starting = Starting {
                language: served.as_str(),
                resolved: &resolved,
                workspace: &self.root,
                args: &args,
                build_tooling,
                declared: matches!(target, Target::Declared(_)),
            };
            if !approve(policy, &starting) {
                return Err(LspError::Refused { language: served });
            }

            let cache = self.index_dir(&served)?;
            let withheld = (self.withheld)();
            let server = match &target {
                Target::Builtin(language) => Server::launch_candidate(
                    *language, &program, &args, &resolved, &self.root, &cache, &withheld,
                )?,
                Target::Declared(index) => Server::launch_declared(
                    &self.declared[*index],
                    &resolved,
                    &self.root,
                    &cache,
                    &withheld,
                )?,
            };
            self.running.insert(key.clone(), server);
            self.publish();
        }

        let server = self.running.get_mut(&key).expect("just inserted if absent");
        server.ask(question)
    }

    /// Resolve which of `language`'s candidates answers on `PATH`, in the fixed order
    /// [`Language::server_candidates`] gives them, stopping at the first that does.
    ///
    /// LSP-5's Pyright-first order for Python: pyright's startup is measured and `ty`'s is not, so
    /// a person with both keeps the server whose startup this repository can describe, and a person
    /// with only `ty` gets an ordinary approval naming it. Every other language has exactly one
    /// candidate, so this resolves exactly as [`Servers::ask`] always did for it.
    ///
    /// Called only when no server is running for this language yet and nothing was resolved for it
    /// earlier in the session: a server already running answers from the process that was
    /// approved, and [`Servers::resolved_builtins`] keeps the candidate named even where the launch
    /// that followed failed, so neither a candidate disappearing after it was chosen nor a launch
    /// failure from the ordinary gap between a lookup and a spawn ever swaps which binary a
    /// session's later questions are put to. LSP-6: naming every candidate that was tried, rather
    /// than just the first, is what lets the person asking install either one.
    fn resolve_builtin(&self, language: Language) -> LspResult<(String, Vec<String>, PathBuf)> {
        let candidates = language.server_candidates();
        for &(program, args) in candidates {
            if let Some(resolved) = (self.resolve)(program) {
                return Ok((
                    program.to_string(),
                    args.iter().map(|a| (*a).to_string()).collect(),
                    resolved,
                ));
            }
        }
        Err(LspError::NoBinary {
            language: Served::Builtin(language),
            program: candidates
                .iter()
                .map(|&(program, _)| program)
                .collect::<Vec<_>>()
                .join(" or "),
        })
    }

    /// Whether a server is running for this file, whether from the table or declared.
    pub fn covers(&self, path: &str) -> bool {
        self.key_for(path)
            .is_some_and(|key| self.running.contains_key(&key))
    }

    /// The key of the server a file is routed to, decided from the path alone as [`Self::target`]
    /// does and with the same precedence: a declaration naming the extension first, then the table.
    fn key_for(&self, path: &str) -> Option<Key> {
        if let Some(declared) = self
            .declared
            .iter()
            .find(|declared| declared.serves(path).is_some())
        {
            return Some(Key::Declared(declared.digest.clone()));
        }
        Language::for_path(path).map(Key::Builtin)
    }

    /// What a running server says is wrong with a file just written, or `None` where there is
    /// nothing to ask.
    ///
    /// LSP-12. Never starts a server, and never asks anyone anything: starting one is an approved
    /// action under [LSP-5](../../../docs/specs/tools/lsp.md), and a write is not that approval.
    /// So `None` is a run without the capability, a path no server is configured for, and a
    /// language with no server running, and a caller says nothing about the file in those cases.
    /// `Some(Err(_))` is a server that was there and failed. The second field is whether the
    /// index was still building.
    pub fn diagnostics<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        path: &str,
    ) -> Option<LspResult<(Option<Diagnostics>, bool)>> {
        if !policy.holds_capability(Capability::LanguageServer) {
            return None;
        }
        let key = self.key_for(path)?;
        let server = self.running.get_mut(&key)?;
        // Recorded as the capability use it is, and only now that a server is there to use.
        if let Err(denial) = policy.before_capability(Capability::LanguageServer) {
            return Some(Err(LspError::Denied(denial)));
        }
        Some(
            server
                .diagnostics(path)
                .map(|found| (found, !server.is_indexed())),
        )
    }

    /// Where the server about to start keeps its index.
    ///
    /// LSP-10: under `~/.bravebot` where this session keeps anything there, and otherwise under a
    /// directory that lasts the session. Never nothing, because the caller of a nothing is a
    /// command spawned with the workspace as its working directory and no index location set,
    /// which writes the index into the tree.
    ///
    /// A directory the platform will not give this session is reported as a server that did not
    /// start, which is LSP-6 and the same answer the directories below it already give.
    fn index_dir(&mut self, language: &Served) -> LspResult<PathBuf> {
        let place = self.session_place.clone();
        self.index_dir_using(language, move || SessionIndex::create(place.as_deref()))
    }

    /// [`Servers::index_dir`] with the creation of the session's own directory passed in, so a
    /// platform that will not give one can be stood in for.
    fn index_dir_using(
        &mut self,
        language: &Served,
        create: impl FnOnce() -> std::io::Result<SessionIndex>,
    ) -> LspResult<PathBuf> {
        if let Some(kept) = cache_for(self.state.as_deref(), &self.root, self.incognito) {
            return Ok(kept);
        }
        if self.session.is_none() {
            self.session = Some(create().map_err(|e| LspError::Start {
                language: language.clone(),
                detail: format!("an index directory for this session could not be created: {e}"),
            })?);
        }
        let session = self.session.as_ref().expect("just made if absent");
        Ok(cache_under(session.path(), &self.root))
    }
}

/// The servers stop before the directory they are indexing into goes.
///
/// Field order would give this, since `running` is declared above `session`, but the order is the
/// point rather than a consequence of where a field was written: a server still writing while its
/// directory is removed leaves whatever it wrote next, and a removal that fails reports nothing.
///
/// What this stops is the server this process started. A server's own children (`cargo check`
/// under rust-analyzer) are its business and outlive it by however long they take to notice, so
/// this narrows the window rather than closing it, and what loses the race is a directory left
/// behind rather than anything read.
///
/// The servers are stopped beside each other ([`stop_together`]), so ending a session waits for the
/// slowest server and not for the sum of them.
impl Drop for Servers {
    fn drop(&mut self) {
        stop_together(self.running.drain().map(|(_, server)| server));
        self.publish();
    }
}

/// Stop `servers`, each on a thread of its own, and return once every one has stopped.
///
/// A server that ignores `shutdown` is waited on for [`SHUTDOWN_GRACE`] twice before it is killed
/// ([`Server`]'s `Drop`), so stopped one after another the servers of a session cost the sum of
/// their waits. A server is stopped by nothing but its own `Drop`, so this changes when each one
/// starts to stop and not how: none is left running when this returns. Where a thread cannot be
/// started its server is dropped in the thread that asked, which is the same stop.
fn stop_together(servers: impl IntoIterator<Item = Server>) {
    let mut servers: Vec<Server> = servers.into_iter().collect();
    // One needs no thread, and the last of several is stopped here while the others are being
    // stopped beside it.
    let Some(last) = servers.pop() else {
        return;
    };
    std::thread::scope(|scope| {
        for server in servers {
            // Dropped with the closure if the thread cannot be started, which stops it here.
            std::thread::Builder::new()
                .name("lsp stop".into())
                .spawn_scoped(scope, move || drop(server))
                .ok();
        }
        drop(last);
    });
}

/// What a person is being asked to approve.
///
/// Everything the prompt needs and nothing it does not, so the caller draws a question rather than
/// assembling one.
#[derive(Debug, Clone, Copy)]
pub struct Starting<'a> {
    /// What the server is called: a language of the table, or the name a person gave a declaration.
    pub language: &'a str,
    /// The binary, resolved, so what is approved is what runs.
    pub resolved: &'a Path,
    pub workspace: &'a Path,
    /// The arguments it is started with, so a prompt names the whole command and not only the
    /// program. The table's, or the ones the declaration gave.
    pub args: &'a [String],
    /// What the person is told about the code starting it runs.
    pub build_tooling: BuildTooling,
    /// Whether a person's own declaration chose this server, rather than the table.
    pub declared: bool,
}

/// Which server a question is for, before anything is known about whether it runs.
enum Target {
    Builtin(Language),
    /// An index into the declarations.
    Declared(usize),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        PathBuf::from("/workspace")
    }

    /// A directory under the checkout's scratch root standing in for the account's cache directory,
    /// for a test that starts a server for a session that keeps no index. Each session makes a
    /// directory of its own with a random name beneath it.
    ///
    /// One per call and named for this process, and removed when the test's thread ends, with
    /// the `bravebot/lsp-sessions` the first start made in it, so a test run leaves nothing under
    /// the scratch root.
    fn a_place_for_session_indexes() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static MADE: AtomicUsize = AtomicUsize::new(0);
        thread_local! {
            static PLACES: std::cell::RefCell<Vec<crate::testutil::Scratch>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }
        let place = crate::testutil::Scratch::new(&format!(
            "bravebot-lsp-session-indexes-under-{}-{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = place.to_path_buf();
        PLACES.with(|places| places.borrow_mut().push(place));
        path
    }

    /// Serialises the tests that read the process-wide diagnostic log.
    static DIAG_LOG: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Launches Rust's server from `program` with the diagnostic log at `level`, drops what came
    /// of it, and returns what the log held and whether the launch worked.
    fn logged_launch(level: bravebot_diag::Level, program: &Path) -> (String, bool) {
        let _held = DIAG_LOG.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().expect("a scratch directory");
        let dir = tmp.path().to_path_buf();
        bravebot_diag::configure(level, Some(dir.clone()));
        let launched = Server::launch(Language::Rust, program, &dir, &dir.join("cache"), &[]);
        let worked = launched.is_ok();
        drop(launched);
        bravebot_diag::configure(bravebot_diag::Level::Error, None);
        let log = std::fs::read_dir(dir.join("logs"))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| std::fs::read_to_string(e.path()).unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        (log, worked)
    }

    /// A language server that answers `initialize` and, when `orderly`, `shutdown` and `exit`.
    /// Reads a chunk at a time because the framing leaves no newline for `read` to stop at.
    #[cfg(unix)]
    fn fake_language_server(dir: &Path, orderly: bool) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let ends = if orderly {
            r#"*'"method":"shutdown"'*) reply "$id" 'null' ;;
    *'"method":"exit"'*) exit 0 ;;"#
        } else {
            ""
        };
        let script = format!(
            r#"#!/bin/sh
reply() {{
  body="{{\"jsonrpc\":\"2.0\",\"id\":$1,\"result\":$2}}"
  printf 'Content-Length: %d\r\n\r\n%s' "${{#body}}" "$body"
}}
while :; do
  chunk=$(dd bs=65536 count=1 2>/dev/null)
  [ -n "$chunk" ] || exit 0
  id=$(printf '%s' "$chunk" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$chunk" in
    *'"method":"initialize"'*) reply "$id" '{{"capabilities":{{}}}}' ;;
    {ends}
  esac
done
"#
        );
        let path = dir.join(if orderly { "orderly.sh" } else { "stubborn.sh" });
        std::fs::write(&path, script).expect("write the script");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        path
    }

    /// A server that is not installed is the first thing asked about in a bug report, so the log
    /// says which language and that the binary was missing, and not the path that was tried.
    #[test]
    fn a_missing_server_binary_is_written_to_the_diagnostic_log() {
        let (log, worked) = logged_launch(
            bravebot_diag::Level::Error,
            Path::new("/nonexistent/secret-dir/rust-analyzer"),
        );

        assert!(!worked);
        assert!(
            log.contains("ERROR lsp.launch language=Rust kind=no_binary"),
            "{log}"
        );
        assert!(!log.contains("secret-dir"), "{log}");
    }

    /// A server that started and one that was stopped are both facts a bug report wants: that it
    /// came up, and whether it left when asked or had to be killed.
    #[cfg(unix)]
    #[test]
    fn a_servers_launch_and_exit_are_written_to_the_diagnostic_log() {
        let tmp = tempfile::tempdir().expect("a scratch directory");
        for (orderly, how) in [(true, "shutdown"), (false, "killed")] {
            let script = fake_language_server(tmp.path(), orderly);
            let (log, worked) = logged_launch(bravebot_diag::Level::Info, &script);

            assert!(worked, "the fake server did not start: {log}");
            assert!(
                log.contains("INFO lsp.launch language=Rust outcome=ok"),
                "{log}"
            );
            assert!(
                log.contains(&format!("INFO lsp.exit language=Rust how={how}")),
                "orderly={orderly}: {log}"
            );
        }
    }

    /// RUN-12: a server is not handed a name its launcher is told to withhold, and is handed the
    /// rest. The regression it rejects: a start that ignores the names, which hands a server this
    /// agent's own credentials. The server writes its environment and exits, so the launch fails
    /// and the file is what it was handed.
    #[cfg(unix)]
    #[test]
    fn a_server_is_not_handed_the_names_it_is_told_to_withhold() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().expect("a scratch directory");
        let seen = tmp.path().join("environment.txt");
        let script = tmp.path().join("records-its-environment.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\n/usr/bin/env > '{}'\n", seen.display()),
        )
        .expect("write the script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let handed = |withheld: &[String]| {
            // A launch that fails writes to the process-wide diagnostic log.
            let _held = DIAG_LOG.lock().unwrap_or_else(|e| e.into_inner());
            let _ = std::fs::remove_file(&seen);
            // A script written a moment ago can be refused for being open for writing while another
            // test forks, so it is launched again until it has run.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !seen.exists() && std::time::Instant::now() < deadline {
                let _ = Server::launch(
                    Language::Rust,
                    &script,
                    tmp.path(),
                    &tmp.path().join("cache"),
                    withheld,
                );
            }
            std::fs::read_to_string(&seen)
                .expect("the server ran")
                .lines()
                .filter_map(|line| line.split_once('=').map(|(name, _)| name.to_string()))
                .collect::<Vec<String>>()
        };

        assert!(handed(&[]).contains(&"PATH".to_string()));
        assert!(!handed(&["PATH".to_string()]).contains(&"PATH".to_string()));
    }

    /// LSP-5: nothing starts until a person says so, and a refusal is not a failure of the tool.
    #[test]
    fn starting_a_server_is_put_to_a_person() {
        let mut asked = 0;
        let mut servers = Servers::new(root(), None, |_| None, false, Vec::new)
            .session_indexes_in(Some(a_place_for_session_indexes()));
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "look up");
        let mut policy = Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([Capability::LanguageServer]),
            &mut sink,
        )
        .expect("policy");

        // The resolver finds nothing, so this stops at LSP-6 before it would have asked. The point
        // is the order: a person is not asked about a server that could not have started anyway.
        let _ = servers.ask(
            &mut policy,
            &Question {
                operation: Operation::Definition,
                path: "/workspace/src/a.rs",
                line: 1,
                character: 1,
                query: None,
            },
            &mut |_, _| {
                asked += 1;
                true
            },
        );
        assert_eq!(
            asked, 0,
            "a person must not be asked about a server that is not installed"
        );
    }

    /// LSP-5: a refusal stops the process and says so in words that are not about the code.
    #[test]
    fn a_refused_server_does_not_start() {
        let said = LspError::Refused {
            language: Language::Rust.into(),
        };
        assert!(said.is_absence_of_a_server());
        let rendered = said.to_string();
        assert!(rendered.contains("declined"), "{rendered}");
        // It must not read as an answer, and must say that retrying is pointless.
        assert!(!rendered.contains("no references"), "{rendered}");
        assert!(rendered.contains("will not change it"), "{rendered}");
    }

    /// LSP-5 and LSP-8 together: asked once per language, not once per question.
    #[test]
    fn a_server_is_not_asked_about_twice_in_a_session() {
        // A server already running is not asked about again, which is what the map decides. Pinned on
        // the bookkeeping rather than on a live process: `running` is what `ask` consults before it
        // reaches the approval, so a language present in it is a language nobody is asked about.
        let servers = Servers::new(root(), None, |_| None, false, Vec::new)
            .session_indexes_in(Some(a_place_for_session_indexes()));
        assert_eq!(servers.running(), 0);
        assert_eq!(
            Language::for_path("src/a.rs"),
            Language::for_path("src/b.rs"),
            "two files of one language are one server, so one question"
        );
    }

    /// The state directory, as the host resolves it and hands it over.
    fn state() -> PathBuf {
        PathBuf::from("/home/someone/.bravebot")
    }

    /// LSP-10: never inside the workspace, and keyed by it.
    #[test]
    fn the_cache_is_outside_the_workspace() {
        let cache = cache_for(Some(&state()), &root(), false).expect("a cache is given");
        assert!(
            cache.starts_with(state()),
            "the cache belongs under the directory this process owns, got {}",
            cache.display()
        );
        assert!(
            !cache.starts_with(root()),
            "a question about a symbol must not write into the tree, got {}",
            cache.display()
        );
    }

    /// The argument is the state directory, so appending its name here would put the index in
    /// `~/.bravebot/.bravebot`: a directory nothing else writes to, reads or narrows, holding an
    /// index of the user's source.
    #[test]
    fn the_cache_sits_directly_under_the_directory_it_is_given() {
        let cache = cache_for(Some(&state()), &root(), false).expect("a cache is given");

        let below: Vec<_> = cache
            .strip_prefix(state())
            .expect("under the directory it was given")
            .components()
            .map(|part| part.as_os_str().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            below.len(),
            2,
            "one directory for the tool, one per workspace"
        );
        assert_eq!(below[0], CACHE_ROOT);
    }

    /// The index is derived from every file in the workspace, so who may read it is who may read
    /// the workspace. At the process umask that is every account on the machine.
    #[cfg(unix)]
    #[test]
    fn the_cache_is_created_reachable_only_by_its_owner() {
        use std::os::unix::fs::PermissionsExt;

        let scratch = crate::testutil::Scratch::new("bravebot-lsp-cache-mode");
        let cache = cache_for(Some(&scratch), &root(), false).expect("a cache is given");

        create_cache(&cache).expect("created");

        let mode = |path: &Path| {
            std::fs::metadata(path)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode(&cache), 0o700);
        assert_eq!(
            mode(&scratch.join(CACHE_ROOT)),
            0o700,
            "the directory holding one per workspace"
        );
    }

    /// An earlier build appended the state directory's own name, so the index landed one level
    /// deeper than anything reads, rebuilds or narrows. Left there it is an index of the user's
    /// source sitting at the umask for the life of the machine.
    #[test]
    fn an_index_an_earlier_build_left_too_deep_is_removed() {
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-misplaced");
        let state = scratch.join(".bravebot");
        let misplaced = state
            .join(".bravebot")
            .join(CACHE_ROOT)
            .join("0123456789abcdef");
        std::fs::create_dir_all(&misplaced).expect("as an earlier build left it");
        std::fs::write(misplaced.join("index"), "derived from the workspace").expect("write");
        let cache = cache_for(Some(&state), &root(), false).expect("a cache is given");

        create_cache(&cache).expect("created");

        assert!(
            !state.join(".bravebot").exists(),
            "the index nothing reads is still there"
        );
        assert!(cache.is_dir(), "the cache this run wants was not created");
    }

    /// Only what this crate would have written is removed. A directory that happens to carry the
    /// same name and holds something else is somebody's own.
    #[test]
    fn a_nested_directory_that_holds_no_index_is_left_where_it_is() {
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-not-an-index");
        let state = scratch.join(".bravebot");
        let theirs = state.join(".bravebot");
        std::fs::create_dir_all(theirs.join("notes")).expect("somebody else's");
        let cache = cache_for(Some(&state), &root(), false).expect("a cache is given");

        create_cache(&cache).expect("created");

        assert!(
            theirs.join("notes").is_dir(),
            "a directory holding no index was removed"
        );
    }

    /// A server handed a directory this process could not create makes it itself, at the umask,
    /// and fills it with an index derived from every file in the workspace. Refusing to start says
    /// so; carrying on would leave STATE-1 holding in every case but the one where it matters.
    #[test]
    fn a_server_whose_index_directory_cannot_be_made_private_does_not_start() {
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-cache-unmakeable");
        std::fs::create_dir_all(&*scratch).expect("scratch");
        // A file where the state directory would be, so nothing can be created below it.
        let state = scratch.join("not-a-directory");
        std::fs::write(&state, "").expect("seed");
        let cache = cache_for(Some(&state), &root(), false).expect("a cache is given");

        let error = Server::launch(
            Language::Rust,
            Path::new("/nonexistent-binary"),
            &root(),
            &cache,
            &[],
        )
        .expect_err("a server must not start without an index directory of its own");

        // Reported as a failure to start rather than as the missing binary, which is what a launch
        // that got as far as spawning would have said.
        match error {
            LspError::Start { detail, .. } => {
                assert!(detail.contains("index directory"), "{detail}");
            }
            other => panic!("started, or stopped for another reason: {other}"),
        }
    }

    /// A run of an earlier build left these at the umask, and creating a directory that exists
    /// does not touch its mode. Without narrowing, the machines already holding an index would be
    /// the ones this never reaches.
    #[cfg(unix)]
    #[test]
    fn a_cache_left_open_by_an_earlier_run_is_narrowed() {
        use std::os::unix::fs::PermissionsExt;

        let scratch = crate::testutil::Scratch::new("bravebot-lsp-cache-narrowed");
        let cache = cache_for(Some(&scratch), &root(), false).expect("a cache is given");
        std::fs::create_dir_all(&cache).expect("as an earlier run left it");
        let loosen = |path: &Path| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("loosen")
        };
        // Every level, including the state directory: what `create_dir_all` gave them is the mode
        // of whoever runs the tests, and the claim below is about a directory left open.
        loosen(&scratch);
        loosen(&scratch.join(CACHE_ROOT));
        loosen(&cache);

        create_cache(&cache).expect("created");

        let mode = |path: &Path| {
            std::fs::metadata(path)
                .expect("exists")
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode(&cache), 0o700);
        assert_eq!(mode(&scratch.join(CACHE_ROOT)), 0o700);
        assert_eq!(
            mode(&scratch),
            0o755,
            "the state directory is not this crate's to set"
        );
    }

    /// The two directories this crate narrows are named, not resolved, so a linked one would have
    /// a language server client setting the mode of a directory somewhere else in the user's home.
    #[cfg(unix)]
    #[test]
    fn narrowing_does_not_follow_a_link_out_of_the_cache() {
        use std::os::unix::fs::PermissionsExt;

        let scratch = crate::testutil::Scratch::new("bravebot-lsp-cache-link");
        let cache = cache_for(Some(&scratch), &root(), false).expect("a cache is given");
        let elsewhere = scratch.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).expect("create");
        std::fs::create_dir_all(scratch.join(CACHE_ROOT)).expect("create");
        std::os::unix::fs::symlink(&elsewhere, &cache).expect("link");
        std::fs::set_permissions(&elsewhere, std::fs::Permissions::from_mode(0o755)).expect("mode");

        create_cache(&cache).expect("created");

        let mode = std::fs::symlink_metadata(&elsewhere)
            .expect("exists")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            mode, 0o755,
            "a directory outside the cache was narrowed through a link"
        );
    }

    /// Stamp an index's marker as last used `days` ago, standing in for a server start that long
    /// ago, and put a file in it so removing it is a removal of something.
    fn index_last_used(state: &Path, name: &str, days: u64) -> PathBuf {
        let index = state.join(CACHE_ROOT).join(name);
        std::fs::create_dir_all(index.join("debug")).expect("an index");
        std::fs::write(
            index.join("debug").join("derived"),
            "derived from the workspace",
        )
        .expect("write");
        let marker = index.join(USED_MARKER);
        std::fs::write(&marker, "").expect("marker");
        let then = SystemTime::now() - Duration::from_secs(days * 86_400);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&marker)
            .expect("open marker")
            .set_modified(then)
            .expect("age the marker");
        index
    }

    fn thirty_days_ago() -> SystemTime {
        SystemTime::now() - Duration::from_secs(30 * 86_400)
    }

    /// STATE-4: an index no server has started on for longer than the period goes, and one a server
    /// started on inside it stays, so the sweep is told apart from one that empties the directory.
    #[test]
    fn an_index_no_server_started_on_for_the_period_is_removed_and_a_newer_one_is_kept() {
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-sweep-age");
        let old = index_last_used(&scratch, "00000000000000aa", 40);
        let new = index_last_used(&scratch, "00000000000000bb", 3);

        let removed = remove_unused_indexes(&scratch, thirty_days_ago(), None);

        assert_eq!(removed, 1);
        assert!(!old.exists(), "an index unused for forty days was kept");
        assert!(
            new.join("debug").join("derived").is_file(),
            "an index used three days ago was removed"
        );
    }

    /// STATE-4: a server starting on an index is what makes it recent. An index that has been in use
    /// all along has had nothing added to its top directory for months, so reading the age off the
    /// directory would remove the one a person is working in.
    #[test]
    fn starting_a_server_on_an_index_keeps_it_from_being_removed() {
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-sweep-start");
        let index = index_last_used(&scratch, "00000000000000cc", 40);

        create_cache(&index).expect("a server starts on it");
        let removed = remove_unused_indexes(&scratch, thirty_days_ago(), None);

        assert_eq!(removed, 0);
        assert!(index.join("debug").join("derived").is_file());
    }

    /// STATE-4: an index an earlier build wrote records no time, so it is not removed on the strength
    /// of one it never had. It is given a time when first seen and goes once a whole period has
    /// passed from then.
    #[test]
    fn an_index_with_no_recorded_use_is_kept_and_removed_a_period_later() {
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-sweep-legacy");
        let index = scratch.join(CACHE_ROOT).join("00000000000000dd");
        std::fs::create_dir_all(&index).expect("an index an earlier build wrote");
        std::fs::write(index.join("derived"), "derived from the workspace").expect("write");

        assert_eq!(remove_unused_indexes(&scratch, thirty_days_ago(), None), 0);
        assert!(index.join("derived").is_file(), "removed at first sight");
        assert!(index.join(USED_MARKER).is_file(), "no time was recorded");

        let a_period_later = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(remove_unused_indexes(&scratch, a_period_later, None), 1);
        assert!(!index.exists());
    }

    /// STATE-1: removal stops at the state directory and steps over links. A link standing as the
    /// directory of indexes, or as one index, leads outside what the sweep was given, and what is
    /// there is not this crate's to remove.
    #[cfg(unix)]
    #[test]
    fn the_sweep_does_not_follow_a_link_out_of_the_state_directory() {
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-sweep-link");
        let state = scratch.join("state");
        let elsewhere = index_last_used(&scratch, "elsewhere", 400);
        std::fs::create_dir_all(state.join(CACHE_ROOT)).expect("lsp");
        std::os::unix::fs::symlink(&elsewhere, state.join(CACHE_ROOT).join("linked"))
            .expect("link an index");

        assert_eq!(remove_unused_indexes(&state, thirty_days_ago(), None), 0);
        assert!(
            elsewhere.join("debug").join("derived").is_file(),
            "an index outside the state directory was removed through a link"
        );

        let linked_root = scratch.join("linked-state");
        std::fs::create_dir_all(&linked_root).expect("state");
        std::os::unix::fs::symlink(
            elsewhere.parent().expect("the directory holding it"),
            linked_root.join(CACHE_ROOT),
        )
        .expect("link the directory of indexes");

        assert_eq!(
            remove_unused_indexes(&linked_root, thirty_days_ago(), None),
            0
        );
        assert!(elsewhere.join("debug").join("derived").is_file());
    }

    /// STATE-4: only an index is looked at. A file sitting in the directory of indexes is not one,
    /// whatever its age.
    #[test]
    fn a_file_among_the_indexes_is_left_where_it_is() {
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-sweep-file");
        std::fs::create_dir_all(scratch.join(CACHE_ROOT)).expect("lsp");
        let stray = scratch.join(CACHE_ROOT).join("notes");
        std::fs::write(&stray, "somebody's own").expect("write");

        assert_eq!(
            remove_unused_indexes(&scratch, SystemTime::now() + Duration::from_secs(60), None),
            0
        );
        assert!(stray.is_file());
    }

    /// STATE-4: the index of the workspace the session starting is in is kept at any age, because a
    /// server is about to start on it. Another workspace's index of the same age is removed beside
    /// it, so the exemption is the workspace's and not a pass for every old index.
    #[test]
    fn the_index_of_the_workspace_being_opened_is_kept_at_any_age() {
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-sweep-in-use");
        let workspace = scratch.join("workspace");
        std::fs::create_dir_all(&workspace).expect("a workspace");
        let name = cache_under(&scratch, &workspace)
            .file_name()
            .expect("an index is named")
            .to_string_lossy()
            .into_owned();
        let kept = index_last_used(&scratch, &name, 400);
        let other = index_last_used(&scratch, "00000000000000ee", 400);

        let removed = remove_unused_indexes(&scratch, thirty_days_ago(), Some(&workspace));

        assert_eq!(removed, 1);
        assert!(kept.join("debug").join("derived").is_file());
        assert!(!other.exists(), "another workspace's old index was kept");
    }

    /// LSP-10: two workspaces do not share an index.
    #[test]
    fn the_cache_is_keyed_by_the_workspace() {
        let one = cache_for(Some(&state()), Path::new("/a/project"), false).expect("cache");
        let two = cache_for(Some(&state()), Path::new("/b/project"), false).expect("cache");
        assert_ne!(
            one, two,
            "two checkouts must not share an index, or a stale one is read as the other's"
        );
        // And the same workspace is the same directory every time, or nothing is ever reused.
        assert_eq!(
            one,
            cache_for(Some(&state()), Path::new("/a/project"), false).expect("cache")
        );
    }

    /// LSP-10: incognito adds nothing to `~/.bravebot`, so no index is kept there for the next
    /// session to read.
    ///
    /// What such a session is given instead is [`SessionIndex`], which is
    /// [`a_session_that_keeps_nothing_still_indexes_outside_the_workspace`]: this answer is where
    /// an index is *not* kept, and reading it as a session with no index directory at all is what
    /// put one in the workspace.
    #[test]
    fn an_incognito_session_keeps_nothing_under_the_state_directory() {
        assert!(
            cache_for(Some(&state()), &root(), true).is_none(),
            "an incognito session must leave no index under ~/.bravebot"
        );
        // And with nowhere to keep one, there is nothing to key.
        assert!(cache_for(None, &root(), false).is_none());
    }

    /// LSP-10 and TRUST-11's reasoning about a directory that is not this process's alone: the
    /// directory an index goes in when nothing is kept is created, never adopted.
    ///
    /// A name already under the place may be another account's, or a link into one. Adopting it
    /// would hand a server an index directory somebody else can read, which is the whole of what
    /// STATE-1's mode is for.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_session_index_directory_is_created_never_adopted() {
        use std::os::unix::fs::PermissionsExt;

        let place = crate::testutil::Scratch::new("bravebot-lsp-never-adopted");
        let held = SessionIndex::create(Some(&place)).expect("a directory of its own");
        assert!(held.path().is_dir(), "{}", held.path().display());
        // The directory and each one this process made above it, up to the place it was given.
        let canonical = place.canonicalize().expect("the place");
        for directory in held.path().ancestors().take_while(|d| *d != canonical) {
            let mode = std::fs::metadata(directory)
                .expect("exists")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(
                mode,
                0o700,
                "another account can read what a server indexes: {}",
                directory.display()
            );
        }

        // A name already taken is an error rather than a directory to write into.
        SessionIndex::created_at(held.path().to_path_buf())
            .expect_err("a name already taken must not be adopted");

        // And nothing of it outlives the value: the session is what it lasts for.
        let path = held.path().to_path_buf();
        std::fs::write(path.join("index"), "derived from the workspace").expect("write");
        drop(held);
        assert!(
            !path.exists(),
            "an index outlived the session that built it: {}",
            path.display()
        );
    }

    /// LSP-10: the cache is the server's, and this crate never opens it.
    ///
    /// The clause that matters most, because `~/.bravebot` is trusted by provenance and somebody will
    /// reason that what sits in it is too. It is not: the bytes are derived from workspace files, so
    /// LABEL-2 taints them and LABEL-7 forbids recovering a better label.
    ///
    /// Pinned by what the type offers rather than by scanning the source for reads, which would match
    /// its own assertions. `cache_for` hands back a path and nothing that reads one, and a `Server`
    /// exposes no way to get at it: there is no accessor, so no caller can reach the directory
    /// through this crate even if it wanted to.
    #[test]
    fn the_cache_is_never_read_by_the_driver() {
        let cache = cache_for(Some(&state()), &root(), false).expect("cache");

        // A path, not a handle and not any bytes. Everything this crate does with it is hand it to a
        // child process, and the type says so: `PathBuf` carries no contents.
        let _: PathBuf = cache;

        // And nothing in the running server offers it back. If an accessor is ever added, this test
        // is the place that has to be argued with first.
        let names = ["cache", "index_dir", "cache_dir"];
        let debug = format!(
            "{:?}",
            Servers::new(root(), None, |_| None, false, Vec::new)
                .session_indexes_in(Some(a_place_for_session_indexes()))
        );
        for name in names {
            assert!(
                !debug.contains(name),
                "the cache must not be reported anywhere a caller could read it: {debug}"
            );
        }
    }

    /// LSP-10: nothing the driver does with an index opens a file inside it.
    ///
    /// A named pipe stands where a file would be read. Opening one for reading waits until something
    /// opens it for writing, and nothing does, so a read of the marker or of anything inside an
    /// index never returns. The two functions that touch an index, the one a server start runs and
    /// the sweep, run on a thread that has to answer within a bound, so a read shows as a test that
    /// fails rather than one that hangs. A pipe that stays a pipe was also not replaced.
    #[cfg(unix)]
    #[test]
    fn nothing_the_driver_does_with_an_index_reads_a_file_inside_it() {
        use std::os::unix::fs::FileTypeExt;

        fn pipe_at(path: &Path) {
            let made = std::process::Command::new("mkfifo")
                .arg(path)
                .status()
                .expect("mkfifo");
            assert!(made.success(), "mkfifo {}", path.display());
        }

        let scratch = crate::testutil::Scratch::new("bravebot-lsp-never-read-index");
        // An index whose marker is a pipe, which is where a read of the marker would wait.
        let marked_by_a_pipe = scratch.join(CACHE_ROOT).join("00000000000000ee");
        std::fs::create_dir_all(&marked_by_a_pipe).expect("an index");
        pipe_at(&marked_by_a_pipe.join(USED_MARKER));
        // An index that is old enough to be removed and holds a pipe where derived bytes would be,
        // which is where a read of what is about to be removed would wait.
        let old = index_last_used(&scratch, "00000000000000ff", 40);
        pipe_at(&old.join("debug").join("pipe"));

        let (done, finished) = std::sync::mpsc::channel();
        let state = scratch.to_path_buf();
        let started_on = marked_by_a_pipe.clone();
        std::thread::spawn(move || {
            let started = create_cache(&started_on).is_ok();
            let removed = remove_unused_indexes(&state, thirty_days_ago(), None);
            let _ = done.send((started, removed));
        });
        let (started, removed) = finished
            .recv_timeout(Duration::from_secs(20))
            .expect("the driver waited on a pipe inside an index: it reads what the cache holds");

        assert!(
            started,
            "a server could not start on an index with a pipe in it"
        );
        assert_eq!(removed, 1, "only the old index goes, pipe and all");
        assert!(!old.exists(), "an old index holding a pipe was kept");
        assert!(
            std::fs::symlink_metadata(marked_by_a_pipe.join(USED_MARKER))
                .expect("the marker is still there")
                .file_type()
                .is_fifo(),
            "a marker that is not a plain file was replaced"
        );
    }

    /// A whole-tree query names no file, so it cannot decide a language and must not be answered by
    /// guessing one from the symbol's name.
    #[test]
    fn a_query_with_no_file_is_told_no_server_is_running() {
        let mut servers = Servers::new(root(), None, |_| None, false, Vec::new)
            .session_indexes_in(Some(a_place_for_session_indexes()));
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "look up");
        let mut policy = Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([Capability::LanguageServer]),
            &mut sink,
        )
        .expect("policy");

        let error = servers
            .ask(
                &mut policy,
                &Question {
                    operation: Operation::WorkspaceSymbol,
                    path: "",
                    line: 1,
                    character: 1,
                    query: Some("Capability"),
                },
                &mut |_, _| true,
            )
            .expect_err("nothing is running, so there is nothing to search");

        // It must say that no server was asked, and must not read as a fact about the code. And it
        // must not be the sentence about a *file* having no server, since no file was named.
        let said = error.to_string();
        assert!(error.is_absence_of_a_server());
        assert!(said.contains("no server is running"), "{said}");
        assert!(
            !said.contains("no language server is configured for "),
            "{said}"
        );
        assert!(
            said.contains("ask about a symbol in a file first"),
            "{said}"
        );
    }

    /// LSP-5: which servers run code the project or its dependencies carry, since that is what the
    /// prompt says.
    #[test]
    fn the_prompt_says_which_servers_run_build_tooling() {
        assert!(Language::Rust.runs_build_tooling());
        assert!(Language::Go.runs_build_tooling());
        assert!(Language::TypeScript.runs_build_tooling());
        assert!(Language::Python.runs_build_tooling());
    }

    /// LSP-5: the person asked to start a TypeScript or Python server is told that it runs the
    /// project's code: the `tsserver.js` the workspace carries, or the `.pth` files of the Python
    /// environment on `PATH`.
    #[test]
    fn typescript_and_python_servers_are_put_to_a_person_as_running_the_projects_code() {
        let mut servers = Servers::new(
            root(),
            None,
            |program| Some(PathBuf::from("/usr/bin").join(program)),
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "look up");
        let mut policy = Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([Capability::LanguageServer]),
            &mut sink,
        )
        .expect("policy");

        let mut told = Vec::new();
        for path in ["/workspace/src/a.ts", "/workspace/src/a.py"] {
            let answer = servers.ask(
                &mut policy,
                &Question {
                    operation: Operation::Definition,
                    path,
                    line: 1,
                    character: 1,
                    query: None,
                },
                &mut |_, starting| {
                    told.push((starting.language.to_string(), starting.build_tooling));
                    false
                },
            );
            assert!(
                matches!(answer, Err(LspError::Refused { .. })),
                "{answer:?}"
            );
        }
        assert_eq!(
            told,
            [
                ("TypeScript".to_string(), BuildTooling::Runs),
                ("Python".to_string(), BuildTooling::Runs)
            ]
        );
    }

    /// LSP-6: a language with no server is that, and is not an empty answer.
    #[test]
    fn an_unconfigured_language_is_reported_as_unconfigured() {
        assert!(Language::for_path("notes.txt").is_none());
        assert!(Language::for_path("Makefile").is_none());
        assert!(Language::for_path("a.rs").is_some());

        let error = LspError::NoServerFor {
            path: "notes.txt".into(),
        };
        let said = error.to_string();
        assert!(
            said.contains("no language server"),
            "the reason must be named: {said}"
        );
        // The sentence must not read as an answer about the code.
        assert!(!said.contains("no references"), "{said}");
        assert!(!said.contains("not found in"), "{said}");
    }

    /// LSP-6: a binary that is not installed is reported as missing, naming what to install.
    #[test]
    fn a_missing_binary_is_reported_as_missing() {
        let error = LspError::NoBinary {
            language: Language::Rust.into(),
            program: "rust-analyzer".into(),
        };
        let said = error.to_string();
        assert!(said.contains("rust-analyzer"), "{said}");
        assert!(said.contains("not installed"), "{said}");
    }

    /// LSP-6: a server that was there and failed is a third distinct sentence.
    #[test]
    fn a_server_that_fails_to_start_is_reported_as_such() {
        let error = LspError::Start {
            language: Language::Go.into(),
            detail: "exited immediately".into(),
        };
        let said = error.to_string();
        assert!(said.contains("Go"), "{said}");
        assert!(said.contains("exited immediately"), "{said}");

        // The three failures LSP-6 separates must not render alike.
        let unconfigured = LspError::NoServerFor {
            path: "a.txt".into(),
        }
        .to_string();
        let missing = LspError::NoBinary {
            language: Language::Go.into(),
            program: "gopls".into(),
        }
        .to_string();
        assert_ne!(said, unconfigured);
        assert_ne!(said, missing);
        assert_ne!(unconfigured, missing);
    }

    #[cfg(unix)]
    const CANNOT_BE_RUN: &str = "bravebot-lsp-cannot-be-run";

    #[cfg(unix)]
    fn a_program_that_cannot_be_run(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(CANNOT_BE_RUN).join("server"))
    }

    #[cfg(unix)]
    fn no_program_anywhere(_: &str) -> Option<PathBuf> {
        None
    }

    /// LSP-6: a question put to `Servers::ask` fails with the sentence for the case it is in, and
    /// never with an empty answer or a search over the tree. A planner that read any of the three
    /// as "nothing calls this" would delete a function that is called.
    ///
    /// Through the entry point the tool calls rather than the error values: the three sentences
    /// are only distinct if `ask` reaches the right one for the right cause. The program that
    /// cannot be run is a file without the execute bit, so the failure is the launch's and the
    /// server never reaches the protocol.
    #[cfg(unix)]
    #[test]
    fn asking_with_no_server_says_which_of_the_three_cases_it_is() {
        let scratch = crate::testutil::Scratch::new(CANNOT_BE_RUN);
        std::fs::create_dir_all(scratch.join("src")).expect("create the workspace");
        std::fs::write(scratch.join("src").join("a.rs"), "pub struct Held;\n").expect("write");
        std::fs::write(scratch.join("notes.txt"), "Held\n").expect("write");
        std::fs::write(scratch.join("server"), "#!/bin/sh\nexit 0\n").expect("write the server");

        let asked_about = |servers: &mut Servers, path: &str| {
            let started_asking = std::cell::Cell::new(false);
            let mut sink = bravebot_core::event::RecordingSink::new();
            let mut routing = bravebot_core::policy::Routing::new();
            routing.insert_trusted("task", "look up");
            let mut policy = Policy::begin(
                routing,
                bravebot_core::policy::ReleasePlan::new(),
                bravebot_core::capability::CapabilitySet::from_iter([Capability::LanguageServer]),
                &mut sink,
            )
            .expect("policy");
            let result = servers.ask(
                &mut policy,
                &Question {
                    operation: Operation::References,
                    path,
                    line: 1,
                    character: 12,
                    query: None,
                },
                &mut |_, _| {
                    started_asking.set(true);
                    true
                },
            );
            (result, started_asking.get())
        };

        let mut cannot_run = Servers::new(
            scratch.to_path_buf(),
            None,
            a_program_that_cannot_be_run,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let mut absent = Servers::new(
            scratch.to_path_buf(),
            None,
            no_program_anywhere,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));

        let (unconfigured, asked) = asked_about(&mut absent, "notes.txt");
        let unconfigured =
            unconfigured.expect_err("a file no server is configured for is no answer");
        assert!(
            matches!(&unconfigured, LspError::NoServerFor { path } if path == "notes.txt"),
            "{unconfigured:?}"
        );
        assert!(
            !asked,
            "a person was asked to start a server that cannot exist"
        );

        let (missing, asked) = asked_about(&mut absent, "src/a.rs");
        let missing = missing.expect_err("a server that is not installed is no answer");
        assert!(
            matches!(&missing, LspError::NoBinary { program, .. } if program == "rust-analyzer"),
            "{missing:?}"
        );
        assert!(
            !asked,
            "a person was asked to start a server that is not there"
        );

        let (failed, asked) = asked_about(&mut cannot_run, "src/a.rs");
        let failed = failed.expect_err("a server that did not start is no answer");
        assert!(matches!(&failed, LspError::Start { .. }), "{failed:?}");
        assert!(
            asked,
            "the person was not asked before the launch was tried"
        );

        let said = [
            unconfigured.to_string(),
            missing.to_string(),
            failed.to_string(),
        ];
        assert!(
            said[0].contains("no language server is configured"),
            "{}",
            said[0]
        );
        assert!(said[1].contains("is not installed"), "{}", said[1]);
        assert!(said[2].contains("did not start"), "{}", said[2]);
        for sentence in &said {
            assert!(!sentence.contains("no references"), "{sentence}");
        }
    }

    #[cfg(unix)]
    const TY_FALLBACK_SESSION: &str = "bravebot-lsp-ty-fallback-session";

    #[cfg(unix)]
    fn resolve_from_ty_fallback_session(program: &str) -> Option<PathBuf> {
        let candidate = crate::testutil::scratch_dir(TY_FALLBACK_SESSION).join(program);
        candidate.is_file().then_some(candidate)
    }

    /// LSP-5 and LSP-8: with Pyright absent, `ty` is approved and named by its own resolved command,
    /// and the server that answers afterwards stays the one approved. `ty` disappearing from disk,
    /// with Pyright appearing in its place, neither asks again nor swaps which process answers: the
    /// session keeps the server it started, and only a new one would pick differently.
    ///
    /// Rejects: a resolver consulted again on every question, which would have this quietly start
    /// answering from pyright-langserver once it appears, with nobody having approved that.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn ty_is_approved_and_kept_for_the_session_when_pyright_is_absent() {
        use std::os::unix::fs::PermissionsExt;

        let _launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        let scratch = crate::testutil::Scratch::new(TY_FALLBACK_SESSION);
        let workspace = scratch.join("workspace");
        std::fs::create_dir_all(&workspace).expect("create the workspace");
        let file = workspace.join("a.py");
        std::fs::write(&file, "x = 1\n").expect("write the file");
        let path = file.to_str().expect("a utf-8 path").to_string();

        let ty = scratch.join("ty");
        std::fs::write(&ty, REPORTING_SERVER).expect("write ty");
        std::fs::set_permissions(&ty, std::fs::Permissions::from_mode(0o755)).expect("chmod ty");

        let mut servers = Servers::new(
            workspace.clone(),
            None,
            resolve_from_ty_fallback_session,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_that_holds_the_capability(&mut sink);

        let approvals: std::cell::RefCell<Vec<(String, PathBuf, Vec<String>)>> =
            std::cell::RefCell::new(Vec::new());
        let mut approve = |_: &mut Policy<'_, bravebot_core::event::RecordingSink>,
                           starting: &Starting<'_>| {
            approvals.borrow_mut().push((
                starting.language.to_string(),
                starting.resolved.to_path_buf(),
                starting.args.to_vec(),
            ));
            true
        };

        servers
            .ask(&mut policy, &definition_in(&path), &mut approve)
            .expect("ty answers since pyright is absent");
        assert_eq!(
            approvals.borrow().len(),
            1,
            "exactly one approval was asked for"
        );
        assert_eq!(approvals.borrow()[0].0, "Python");
        assert_eq!(
            approvals.borrow()[0].1,
            ty,
            "the command named at the prompt is ty, not pyright-langserver"
        );
        assert_eq!(approvals.borrow()[0].2, vec!["server".to_string()]);
        assert_eq!(servers.programs(), vec!["ty".to_string()]);

        // ty disappears, and pyright-langserver appears: a session that re-resolved on every
        // question would now prefer it.
        std::fs::remove_file(&ty).expect("remove ty");
        let pyright = scratch.join("pyright-langserver");
        std::fs::write(&pyright, REPORTING_SERVER).expect("write pyright-langserver");
        std::fs::set_permissions(&pyright, std::fs::Permissions::from_mode(0o755))
            .expect("chmod pyright-langserver");

        servers
            .ask(&mut policy, &definition_in(&path), &mut approve)
            .expect("the already-running server answers the next question");
        assert_eq!(
            approvals.borrow().len(),
            1,
            "the approved server answers again without a second approval"
        );
        assert_eq!(
            servers.programs(),
            vec!["ty".to_string()],
            "the session keeps answering from the server it approved, not from pyright appearing \
             later"
        );
    }

    #[cfg(unix)]
    const PYRIGHT_DISAPPEARS_BEFORE_SPAWN: &str = "bravebot-lsp-pyright-disappears-before-spawn";

    /// Resolves both candidates, as `PATH` genuinely holds both: `pyright-langserver` to a name
    /// nothing backs (it is never written to the scratch directory, standing in for one removed
    /// between the lookup and the spawn), and `ty` to the real script the test writes there. A
    /// resolver that fell through to the next candidate after a launch failure would reach `ty`,
    /// since looking it up here genuinely succeeds.
    #[cfg(unix)]
    fn resolve_pyright_that_is_not_actually_there(program: &str) -> Option<PathBuf> {
        matches!(program, "pyright-langserver" | "ty")
            .then(|| crate::testutil::scratch_dir(PYRIGHT_DISAPPEARS_BEFORE_SPAWN).join(program))
    }

    #[cfg(unix)]
    fn resolve_ty_once_pyright_is_no_longer_offered(program: &str) -> Option<PathBuf> {
        (program == "ty")
            .then(|| crate::testutil::scratch_dir(PYRIGHT_DISAPPEARS_BEFORE_SPAWN).join(program))
    }

    /// LSP-5 and LSP-6: Pyright resolving and then not being there to launch, the ordinary gap
    /// between a lookup and a spawn, is reported as the usual missing-binary failure, and `ty` is
    /// never tried in its place within that question: the person was asked about pyright-langserver
    /// and approved it, and substituting a different program for what was approved is not this
    /// clause's to do. A later question, a new start, is what reaches `ty`.
    ///
    /// Rejects: falling through to the next candidate inside one `ask` when the chosen one fails to
    /// launch, which would run a program nobody was asked about.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_candidate_that_vanishes_before_it_can_be_launched_fails_rather_than_trying_the_next_one() {
        use std::os::unix::fs::PermissionsExt;

        let _launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        let scratch = crate::testutil::Scratch::new(PYRIGHT_DISAPPEARS_BEFORE_SPAWN);
        let workspace = scratch.join("workspace");
        std::fs::create_dir_all(&workspace).expect("create the workspace");
        let file = workspace.join("a.py");
        std::fs::write(&file, "x = 1\n").expect("write the file");
        let path = file.to_str().expect("a utf-8 path").to_string();

        // `ty` is genuinely there, so a resolver that fell through on a launch failure would reach
        // it; `pyright-langserver` is never written, standing in for one removed between the lookup
        // this resolver stands in for and the spawn.
        let ty = scratch.join("ty");
        std::fs::write(&ty, REPORTING_SERVER).expect("write ty");
        std::fs::set_permissions(&ty, std::fs::Permissions::from_mode(0o755)).expect("chmod ty");

        let mut servers = Servers::new(
            workspace.clone(),
            None,
            resolve_pyright_that_is_not_actually_there,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_that_holds_the_capability(&mut sink);

        let mut asked = false;
        let result = servers.ask(&mut policy, &definition_in(&path), &mut |_, _| {
            asked = true;
            true
        });

        let error =
            result.expect_err("a program that resolved but is not there to run is a failure");
        assert!(
            matches!(&error, LspError::NoBinary { program, .. } if program == "pyright-langserver"),
            "{error:?}"
        );
        assert!(asked, "the person was asked before the launch was tried");
        assert_eq!(
            servers.programs(),
            Vec::<String>::new(),
            "nothing answers: ty was never tried in pyright's place"
        );

        // A new start: a fresh session whose resolver no longer offers pyright-langserver reaches
        // ty, which is the ordinary case this clause's fallback is for.
        let mut retried = Servers::new(
            workspace,
            None,
            resolve_ty_once_pyright_is_no_longer_offered,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        retried
            .ask(&mut policy, &definition_in(&path), &mut |_, _| true)
            .expect("a new start resolves ty since pyright is no longer offered");
        assert_eq!(retried.programs(), vec!["ty".to_string()]);
    }

    #[cfg(unix)]
    const PYRIGHT_GONE_AFTER_THE_FIRST_LOOKUP: &str =
        "bravebot-lsp-pyright-gone-after-the-first-lookup";

    /// `pyright-langserver` resolves only the first time it is looked up, standing in for it
    /// leaving `PATH` between two questions in the same session; `ty` resolves every time it is
    /// looked up, genuinely present. [`Servers::resolve_builtin`] called a second time with nothing
    /// remembering the first candidate would reach `ty` here.
    #[cfg(unix)]
    fn resolve_pyright_once_then_gone_with_ty_always_there(program: &str) -> Option<PathBuf> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static LOOKUPS: AtomicUsize = AtomicUsize::new(0);
        match program {
            "pyright-langserver" => (LOOKUPS.fetch_add(1, Ordering::SeqCst) == 0).then(|| {
                crate::testutil::scratch_dir(PYRIGHT_GONE_AFTER_THE_FIRST_LOOKUP).join(program)
            }),
            "ty" => Some(
                crate::testutil::scratch_dir(PYRIGHT_GONE_AFTER_THE_FIRST_LOOKUP).join(program),
            ),
            _ => None,
        }
    }

    /// LSP-5: a candidate that resolved and then failed to launch stays the candidate for the rest
    /// of the session. A second question for the same language does not call
    /// [`Servers::resolve_builtin`] from scratch and reach `ty` just because `pyright-langserver`
    /// has since left `PATH`; only a fresh session, a new `Servers`, resolves again and may choose
    /// differently.
    ///
    /// Rejects: forgetting which candidate a failed launch was for, which would let a later
    /// question in the same session start a program nobody was asked about.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_candidate_that_failed_to_launch_is_still_the_one_a_later_question_in_the_session_meets() {
        use std::os::unix::fs::PermissionsExt;

        let _launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        let scratch = crate::testutil::Scratch::new(PYRIGHT_GONE_AFTER_THE_FIRST_LOOKUP);
        let workspace = scratch.join("workspace");
        std::fs::create_dir_all(&workspace).expect("create the workspace");
        let file = workspace.join("a.py");
        std::fs::write(&file, "x = 1\n").expect("write the file");
        let path = file.to_str().expect("a utf-8 path").to_string();

        // `ty` is genuinely there throughout, so a session that re-resolved on the second question
        // would reach it.
        let ty = scratch.join("ty");
        std::fs::write(&ty, REPORTING_SERVER).expect("write ty");
        std::fs::set_permissions(&ty, std::fs::Permissions::from_mode(0o755)).expect("chmod ty");

        let mut servers = Servers::new(
            workspace,
            None,
            resolve_pyright_once_then_gone_with_ty_always_there,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_that_holds_the_capability(&mut sink);

        let first = servers.ask(&mut policy, &definition_in(&path), &mut |_, _| true);
        assert!(
            matches!(&first, Err(LspError::NoBinary { program, .. }) if program == "pyright-langserver"),
            "{first:?}"
        );

        let second = servers.ask(&mut policy, &definition_in(&path), &mut |_, _| true);
        assert!(
            matches!(&second, Err(LspError::NoBinary { program, .. }) if program == "pyright-langserver"),
            "a later question in the same session is still put to pyright-langserver, the \
             candidate already named, even though PATH now resolves only ty: {second:?}"
        );
        assert_eq!(
            servers.programs(),
            Vec::<String>::new(),
            "ty never starts: it was never the candidate this session asked about"
        );
    }

    #[cfg(unix)]
    const PYRIGHT_REFUSED_THEN_GONE_THEN_BACK: &str =
        "bravebot-lsp-pyright-refused-then-gone-then-back";

    /// `pyright-langserver` resolves differently on each of three lookups: found under the scratch
    /// root the first time, gone the second (standing in for it leaving `PATH` between two
    /// questions), and found again under a `moved` directory the third (standing in for it
    /// reappearing elsewhere, or a directory `SANDBOX-30` left out becoming writable with a file
    /// planted under the same name). `ty` resolves every time, genuinely present throughout, so a
    /// session that forgot the candidate on the second or third lookup would reach it.
    #[cfg(unix)]
    fn resolve_pyright_refused_then_gone_then_back(program: &str) -> Option<PathBuf> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static LOOKUPS: AtomicUsize = AtomicUsize::new(0);
        let root = crate::testutil::scratch_dir(PYRIGHT_REFUSED_THEN_GONE_THEN_BACK);
        match program {
            "pyright-langserver" => match LOOKUPS.fetch_add(1, Ordering::SeqCst) {
                0 => Some(root.join("pyright-langserver")),
                1 => None,
                _ => Some(root.join("moved").join("pyright-langserver")),
            },
            "ty" => Some(root.join("ty")),
            _ => None,
        }
    }

    /// LSP-5: a refusal does not forget which candidate the person was asked about, so a later
    /// question in the same session is put to Pyright again rather than falling through to `ty`,
    /// whether Pyright still resolves, has stopped resolving, or resolves again at a different path:
    /// caching the program's name and not a resolved path is what makes a directory SANDBOX-30 left
    /// out becoming writable in between, or the binary simply moving, read by a fresh lookup each
    /// time instead of by a path cached before either happened.
    ///
    /// Rejects: forgetting the refused candidate (which would let a later question reach `ty` once
    /// Pyright stops resolving), and caching the resolved path across attempts (which would show the
    /// first path again once Pyright resolves a third time, rather than the one just resolved).
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_refused_candidate_is_still_the_one_offered_and_is_resolved_again_each_time() {
        use std::os::unix::fs::PermissionsExt;

        let _launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        let scratch = crate::testutil::Scratch::new(PYRIGHT_REFUSED_THEN_GONE_THEN_BACK);
        let workspace = scratch.join("workspace");
        std::fs::create_dir_all(&workspace).expect("create the workspace");
        let file = workspace.join("a.py");
        std::fs::write(&file, "x = 1\n").expect("write the file");
        let path = file.to_str().expect("a utf-8 path").to_string();

        for at in [
            scratch.join("pyright-langserver"),
            scratch.join("moved").join("pyright-langserver"),
        ] {
            std::fs::create_dir_all(at.parent().expect("a parent")).expect("create the directory");
            std::fs::write(&at, REPORTING_SERVER).expect("write pyright-langserver");
            std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755))
                .expect("chmod pyright-langserver");
        }
        let ty = scratch.join("ty");
        std::fs::write(&ty, REPORTING_SERVER).expect("write ty");
        std::fs::set_permissions(&ty, std::fs::Permissions::from_mode(0o755)).expect("chmod ty");

        let mut servers = Servers::new(
            workspace,
            None,
            resolve_pyright_refused_then_gone_then_back,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_that_holds_the_capability(&mut sink);

        let seen: std::cell::RefCell<Vec<PathBuf>> = std::cell::RefCell::new(Vec::new());
        let mut record = |_: &mut Policy<'_, bravebot_core::event::RecordingSink>,
                          starting: &Starting<'_>| {
            seen.borrow_mut().push(starting.resolved.to_path_buf());
            false
        };

        // First lookup: Pyright resolves and is declined. Nothing starts.
        let first = servers.ask(&mut policy, &definition_in(&path), &mut record);
        assert!(matches!(&first, Err(LspError::Refused { .. })), "{first:?}");
        assert_eq!(
            servers.programs(),
            Vec::<String>::new(),
            "a decline must not start anything"
        );
        assert_eq!(
            seen.borrow()[0],
            scratch.join("pyright-langserver"),
            "the first prompt named the path resolved the first time"
        );

        // Second lookup: Pyright no longer resolves. The report must still name it, not fall
        // through to the ty that is genuinely on PATH throughout.
        let second = servers.ask(&mut policy, &definition_in(&path), &mut record);
        assert!(
            matches!(&second, Err(LspError::NoBinary { program, .. }) if program == "pyright-langserver"),
            "ty must not have been offered in the refused candidate's place: {second:?}"
        );
        assert_eq!(
            seen.borrow().len(),
            1,
            "a candidate that cannot be resolved is never put to a person"
        );

        // Third lookup: Pyright resolves again, at a different path. The approval must be put to
        // that fresh path rather than the one shown at the first prompt, and approving it starts
        // Pyright, never ty.
        let third = servers.ask(
            &mut policy,
            &definition_in(&path),
            &mut |policy, starting| {
                record(policy, starting);
                true
            },
        );
        third.expect("the third ask approves the path resolved the third time");
        assert_eq!(
            seen.borrow().len(),
            2,
            "a candidate that cannot be resolved is not put to a person a second time"
        );
        assert_eq!(
            seen.borrow()[1],
            scratch.join("moved").join("pyright-langserver"),
            "the third prompt must resolve pyright-langserver again rather than reuse the path \
             shown at the first prompt"
        );
        assert_eq!(
            servers.programs(),
            vec!["pyright-langserver".to_string()],
            "pyright-langserver started, never ty"
        );
    }

    /// A server starts under the spawn gate, so it cannot overlap the creation of a control channel.
    ///
    /// [`LAUNCHING`] is taken and the workspace written on this thread before the hook holds the
    /// gate. The hook runs the start on another thread, and a start that took [`LAUNCHING`] there
    /// would wait behind a test that holds it while it waits for the gate this thread holds.
    #[cfg(unix)]
    #[test]
    fn a_server_start_waits_for_a_channel_being_created() {
        let _launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        let (scratch, _log, declared) =
            write_a_workspace_with_a_declared_server(DECLARED_AND_APPROVED);
        bravebot_sandbox::process::start_waits_at_the_gate(move || {
            let mut servers = Servers::new(
                scratch.to_path_buf(),
                None,
                the_approved_declared_server,
                false,
                Vec::new,
            )
            .session_indexes_in(Some(a_place_for_session_indexes()));
            servers.declare(vec![declared]);
            let mut sink = bravebot_core::event::RecordingSink::new();
            let mut policy = a_policy_that_holds_the_capability(&mut sink);
            let file = scratch.join("a.zz");
            let file = file.to_str().expect("a utf-8 path");
            servers
                .ask(&mut policy, &definition_in(file), &mut |_, _| true)
                .expect("the declared server answers");
        });
    }

    /// LSP-8: nothing starts until something asks.
    #[test]
    fn no_server_starts_until_a_request_needs_one() {
        let servers = Servers::new(root(), None, |_| None, false, Vec::new)
            .session_indexes_in(Some(a_place_for_session_indexes()));
        assert_eq!(
            servers.running(),
            0,
            "a session must not start a server nobody asked for"
        );
    }

    /// LSP-8: the set is what stops the processes, so dropping it must stop them all.
    #[test]
    fn dropping_the_set_stops_every_server() {
        let servers = Servers::new(root(), None, |_| None, false, Vec::new)
            .session_indexes_in(Some(a_place_for_session_indexes()));
        // Nothing running, so this is the degenerate case; the property that matters is that the
        // set owns its servers, which is by construction, and that dropping it is not a leak.
        drop(servers);
    }

    /// LSP-7: an answer given before the index settled is partial, whatever it found. A
    /// `findReferences` against a half-built index returns some references and looks exactly like
    /// one that returned all of them.
    #[test]
    fn an_answer_during_indexing_is_marked_partial() {
        // Nothing has said indexing finished, so an answer built now is partial.
        let mid_index = Answer {
            locations: vec![crate::Location {
                path: "/workspace/src/a.rs".into(),
                line: 1,
                character: 1,
                kind: None,
                end_line: None,
            }],
            text: None,
            diagnostics: None,
            partial: true,
        };
        assert!(
            mid_index.partial,
            "an answer given while indexing must say so"
        );

        // Every other token a real rust-analyzer sends on this workspace, none of which means the
        // index is built. Recorded from an actual session rather than guessed, because guessing is
        // exactly what went wrong here once: the earlier list waited for `rustAnalyzer/Indexing`,
        // which nothing sends.
        for earlier in [
            "rustAnalyzer/Fetching",
            "rustAnalyzer/Building CrateGraph",
            "rustAnalyzer/Roots Scanned",
            "rustAnalyzer/Building compile-time-deps",
            "rustAnalyzer/Loading proc-macros",
            "rust-analyzer/flycheck/0",
            // The name that looks right and is sent by nothing.
            "rustAnalyzer/Indexing",
        ] {
            assert!(
                !says_indexing_finished(&serde_json::json!({
                    "method": "$/progress",
                    "params": { "token": earlier, "value": { "kind": "end" } },
                })),
                "{earlier} ending does not mean the index is built"
            );
        }
        // Nor does the beginning of indexing.
        assert!(!says_indexing_finished(&serde_json::json!({
            "method": "$/progress",
            "params": { "token": "rustAnalyzer/Indexing", "value": { "kind": "begin" } },
        })));
        // Nor an unrelated message.
        assert!(!says_indexing_finished(&serde_json::json!({
            "method": "window/logMessage",
            "params": { "message": "indexing finished" },
        })));
    }

    /// LSP-7: a settled index makes no partial claim, so the notice means something when it appears.
    #[test]
    fn a_settled_index_makes_no_partial_claim() {
        for token in [
            "rustAnalyzer/cachePriming",
            "gopls/loading",
            "pyright/analysis",
        ] {
            assert!(
                says_indexing_finished(&serde_json::json!({
                    "method": "$/progress",
                    "params": { "token": token, "value": { "kind": "end" } },
                })),
                "{token} ending must settle the index"
            );
        }

        let settled = Answer::default();
        assert!(!settled.partial);
    }

    /// LSP-8: indexing is the whole cost, so a server is started once for a language and reused.
    ///
    /// Pinned on the bookkeeping rather than on a live process: the property is that a second
    /// question for a language already running starts nothing, which is what the map decides.
    #[test]
    fn a_server_is_started_once_and_reused() {
        let servers = Servers::new(root(), None, |_| None, false, Vec::new)
            .session_indexes_in(Some(a_place_for_session_indexes()));
        assert_eq!(servers.running(), 0);

        // Two files of the same language must map to one server, and two languages to two.
        assert_eq!(
            Language::for_path("src/a.rs"),
            Language::for_path("src/b.rs"),
            "two Rust files must not want two servers"
        );
        assert_ne!(
            Language::for_path("src/a.rs"),
            Language::for_path("web/a.ts"),
            "two languages are two servers"
        );
    }

    /// LSP-8: a server that ignores `shutdown` is killed, so it cannot outlive the agent.
    ///
    /// The kill path is in `Drop`. Pinned here as the property that the grace period is bounded and
    /// that dropping does not wait forever on a process that will not go.
    #[test]
    fn a_server_that_ignores_shutdown_is_killed() {
        assert!(
            SHUTDOWN_GRACE < Duration::from_secs(5),
            "the grace period must be short enough that quitting is not a hang"
        );
        // A server is only ever owned by a `Server`, whose `Drop` kills it, so there is no path
        // that leaks one. Dropping a set with nothing in it must still be sound.
        drop(Servers::new(root(), None, |_| None, false, Vec::new));
    }

    /// LSP-9: the capability is checked before a process is started, so a run that was not granted
    /// one does not get a server launched on its behalf.
    #[cfg(unix)]
    #[test]
    fn a_request_without_the_capability_is_refused() {
        let mut servers = Servers::new(root(), None, |_| None, false, Vec::new)
            .session_indexes_in(Some(a_place_for_session_indexes()));
        // The grant a file read gives is not this one, which is the whole clause.
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_holding(&mut sink, [Capability::FileRead]);

        let mut asked = false;
        let refused = servers.ask(
            &mut policy,
            &definition_in("/workspace/a.rs"),
            &mut |_, _| {
                asked = true;
                true
            },
        );

        assert!(matches!(refused, Err(LspError::Denied(_))), "{refused:?}");
        assert!(
            !asked,
            "a refused request must not reach the approval prompt"
        );
        assert_eq!(
            servers.running(),
            0,
            "a refused request must start no server"
        );
    }

    /// A language server that rejects every question the way gopls rejects an out-of-range one.
    ///
    /// The requests that carry a position answer with what a real server sends for a line past the
    /// end of a file, code and message verbatim: gopls's `0` for the two that a definition and a
    /// call hierarchy put, rust-analyzer's `-32603` for the one a references query puts. The two that carry none answer a
    /// fault of the server's own, in the same shape, which is the point: nothing but the prose
    /// says which of the two it is. The last two answer a code the protocol reserves, one from
    /// each of the two bands it reserves them in: `textDocument/implementation` answers
    /// JSON-RPC's `MethodNotFound`, as a server without that operation does, and
    /// `textDocument/hover` answers LSP's own `RequestFailed`. Neither is a code any server here
    /// answers an out-of-range position with. The `MethodNotFound` message is the one here that is
    /// constructed rather than copied from a server: it quotes the workspace file's own source
    /// text, so that a test can tell whether the sentence a failure reports came from this crate or
    /// from the server. The index is reported settled as the process comes up, in the words
    /// rust-analyzer uses, so nothing waits out LSP-7's bound.
    #[cfg(unix)]
    const REJECTING_SERVER: &str = r#"#!/bin/sh
reply() {
  printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
out_of_range='{"code":0,"message":"line number 9999 out of range 0-8"}'
its_own_fault='{"code":0,"message":"no views"}'
unimplemented='{"code":-32601,"message":"no handler for textDocument/implementation: pub struct Held at src/a.rs:1"}'
request_failed='{"code":-32803,"message":"request failed"}'
invalid_offset='{"code":-32603,"message":"Invalid offset LineCol { line: 9999, col: 0 } (line index length: 17)"}'
while IFS= read -r header; do
  case "$header" in
    Content-Length:*) length=$(printf '%s' "$header" | tr -cd '0-9') ;;
    *) continue ;;
  esac
  IFS= read -r _blank
  body=$(dd bs=1 count="$length" 2>/dev/null)
  id=$(printf '%s' "$body" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$body" in
    *'"initialize"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"capabilities\":{}}}"
      reply '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"rustAnalyzer/cachePriming","value":{"kind":"end"}}}'
      ;;
    *'"textDocument/definition"'*|*'"textDocument/prepareCallHierarchy"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":$out_of_range}"
      ;;
    *'"textDocument/references"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":$invalid_offset}"
      ;;
    *'"textDocument/documentSymbol"'*|*'"workspace/symbol"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":$its_own_fault}"
      ;;
    *'"textDocument/implementation"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":$unimplemented}"
      ;;
    *'"textDocument/hover"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":$request_failed}"
      ;;
    *'"shutdown"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":null}"
      ;;
  esac
done
"#;

    /// One scratch directory per test rather than one for the fixture, so that neither test's setup
    /// rests on the other having finished with it: [`crate::testutil::Scratch`] empties the
    /// directory it is given, so under a shared name the only thing keeping one test from emptying
    /// the server the other is about to launch would be [`LAUNCHING`].
    #[cfg(unix)]
    const REJECTS_A_POSITION: &str = "bravebot-lsp-rejects-a-position";

    #[cfg(unix)]
    const REJECTS_A_QUERY: &str = "bravebot-lsp-rejects-a-query";

    #[cfg(unix)]
    const REJECTS_WITH_PROSE: &str = "bravebot-lsp-rejects-with-prose";

    #[cfg(unix)]
    const CANNOT_READ_THE_FILE: &str = "bravebot-lsp-cannot-read-the-file";

    /// Serialises the tests that write a server and then launch it.
    ///
    /// Linux refuses to execute a file any process holds open for writing. A child forked while a
    /// sibling thread is part-way through writing its server inherits every descriptor this process
    /// had open, the one the server was written through included, and that descriptor is
    /// close-on-exec rather than already closed: it lives until the child reaches its own exec. For
    /// that window this process is itself a writer holding the sibling's server open, so the
    /// sibling's launch fails with `Text file busy` on whichever test lost the race, about nothing
    /// either test is for.
    ///
    /// One at a time closes the window rather than waiting it out, since [`Server::launch`] is the
    /// only thing in this binary that forks and no write is in flight while one of them happens.
    ///
    /// A test takes this before the spawn gate, never after: every launch holds this and then waits
    /// for the gate, so a thread that held the gate and waited for this would wait for a test that
    /// is itself waiting for the gate.
    #[cfg(unix)]
    static LAUNCHING: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The scratch name and the resolver have to agree without either seeing the other: `resolve`
    /// is a function pointer, so it cannot close over where the test put its binary, and it
    /// recomputes the path from the same name instead.
    #[cfg(unix)]
    fn the_server_that_rejects_a_position(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(REJECTS_A_POSITION).join("server"))
    }

    #[cfg(unix)]
    fn the_server_that_rejects_a_query(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(REJECTS_A_QUERY).join("server"))
    }

    #[cfg(unix)]
    fn the_server_that_rejects_with_prose(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(REJECTS_WITH_PROSE).join("server"))
    }

    #[cfg(unix)]
    fn the_server_beside_a_file_that_cannot_be_read(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(CANNOT_READ_THE_FILE).join("server"))
    }

    /// A workspace of one nine-line Rust file, with the script above beside it as its server.
    ///
    /// [`LAUNCHING`] comes back with them rather than being taken by each test, because the test has
    /// to hold it until its last launch and a fixture that took and dropped it would order the
    /// writes while leaving the execs racing. Poisoning is ignored: a test that panicked holding it
    /// left nothing behind that the next one reads.
    #[cfg(unix)]
    fn a_workspace_a_server_rejects(
        name: &str,
    ) -> (
        std::sync::MutexGuard<'static, ()>,
        crate::testutil::Scratch,
        PathBuf,
    ) {
        use std::os::unix::fs::PermissionsExt;

        let launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        let scratch = crate::testutil::Scratch::new(name);
        std::fs::create_dir_all(scratch.join("src")).expect("create the workspace");
        let file = scratch.join("src").join("a.rs");
        std::fs::write(&file, "pub struct Held;\n".repeat(9)).expect("write the file");

        let program = scratch.join("server");
        std::fs::write(&program, REJECTING_SERVER).expect("write the server");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");

        (launching, scratch, file)
    }

    /// Wait until the notice a server wrote after an answer is queued for the client.
    ///
    /// The answer and the notice arrive in one write, but the reader parses them one after the
    /// other, so a client that has read the answer may not hold the notice yet. The messages pass
    /// through a relay that reports each one once it is queued, which makes the notice certainly
    /// waiting when this returns. That is the state the drain of what was already queued is for.
    #[cfg(unix)]
    fn wait_for_the_notice_after_the_answer(servers: &mut Servers) {
        let server = servers
            .running
            .get_mut(&Key::Builtin(Language::Rust))
            .expect("the question started it");
        let (relayed, incoming) = std::sync::mpsc::channel();
        let (queued, notice) = std::sync::mpsc::channel();
        let reader = std::mem::replace(&mut server.incoming, incoming);
        std::thread::spawn(move || {
            for message in reader {
                if relayed.send(message).is_err() {
                    return;
                }
                let _ = queued.send(());
            }
        });
        notice
            .recv_timeout(Duration::from_secs(10))
            .expect("the server's notice after its answer was queued");
    }

    /// Everything a question needs besides the question: the capability, and a yes to starting the
    /// server.
    #[cfg(unix)]
    fn ask_with_the_server_approved(
        servers: &mut Servers,
        question: &Question<'_>,
    ) -> LspResult<Answer> {
        use bravebot_core::capability::CapabilitySet;

        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "look up");
        let mut policy = Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::LanguageServer]),
            &mut sink,
        )
        .expect("policy");

        servers.ask(&mut policy, question, &mut |_, _| true)
    }

    /// LSP-2: a file changes under an agent, so a line number that was right when a search
    /// reported it is an ordinary thing to be stale. Asking about one is nothing found, not a
    /// report that the tool is broken.
    ///
    /// Driven against a process rather than a constructed [`Answer`], because the whole of the
    /// clause is what this client does with what a server sends: a server is the only thing that
    /// knows the file is nine lines long, and it says so by refusing.
    ///
    /// Both operations that put a position, because they put it in different requests: a
    /// definition asks the one method, and a call hierarchy prepares an item first.
    #[cfg(unix)]
    #[test]
    fn a_position_the_server_rejects_is_nothing_found() {
        let (_launching, scratch, file) = a_workspace_a_server_rejects(REJECTS_A_POSITION);
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_that_rejects_a_position,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));

        for operation in [
            Operation::Definition,
            Operation::IncomingCalls,
            // rust-analyzer answers `InternalError`, which is inside the range the protocol
            // reserves, so a rule that kept the whole of that range a failure would fix this for
            // gopls and leave rust-analyzer where it was.
            Operation::References,
        ] {
            let named = operation.as_str();
            let answer = ask_with_the_server_approved(
                &mut servers,
                &Question {
                    operation,
                    path: file.to_str().expect("a utf-8 scratch path"),
                    // Past the end of a nine-line file, as a search that ran before an edit would
                    // have reported it.
                    line: 10_000,
                    character: 1,
                    query: None,
                },
            )
            .unwrap_or_else(|e| {
                panic!("{named}: a stale line number is an answer, not a failure: {e}")
            });

            assert!(
                answer.locations.is_empty(),
                "{named}: a position nothing is at reports no locations, got {:?}",
                answer.locations
            );
            assert_eq!(answer.text, None, "{named}");
            // The index settled before the question, so nothing found is the whole answer rather
            // than a short one: LSP-7's notice reads off `says_indexing_finished`, and answering
            // with nothing must not start claiming otherwise.
            assert!(
                !answer.partial,
                "{named}: a settled index makes no partial claim"
            );
        }
    }

    /// The other half of the same rule, which is three conditions and needs all of them: a
    /// rejection is nothing found only where the request carried a position, the server raised it
    /// in its own numbering, and the file was there to open.
    ///
    /// A request with no position in it has none to be stale, so `documentSymbol` and
    /// `workspaceSymbol` are untouched. A [`NOT_AN_ABSENCE`] code says something other than that
    /// the server looked and found nothing, so `goToImplementation` against a server answering
    /// `MethodNotFound` stays a failure rather than becoming an authoritative answer of no
    /// implementations. One code from each of the two bands the protocol reserves, since they do
    /// not adjoin: `MethodNotFound` is JSON-RPC's, and the `RequestFailed` that `hover` answers is
    /// LSP's own, below it.
    ///
    /// A path that is not there is the third: a position in a file this process could not read may
    /// be stale, or the path may be wrong, and nothing found would assert the first. A planner
    /// that mistypes a path has to be told, not handed a confident nothing.
    ///
    /// The fixture's rejections differ only in the prose and the code, never in the shape, which
    /// is what gopls does and why the message cannot be what separates them.
    #[cfg(unix)]
    #[test]
    fn a_failure_is_nothing_found_only_where_a_server_rejected_a_position() {
        let (_launching, scratch, file) = a_workspace_a_server_rejects(REJECTS_A_QUERY);
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_that_rejects_a_query,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));

        // A whole-tree query names no file, so it goes to whichever server is running. The
        // document question is what starts one, and it is the first of the three cases.
        let named = file.to_str().expect("a utf-8 scratch path");
        for (operation, path, query) in [
            (Operation::DocumentSymbol, named, None),
            (Operation::WorkspaceSymbol, "", Some("Held")),
            (Operation::Implementation, named, None),
            (Operation::Hover, named, None),
            // Rejected in the server's own numbering, as a stale position is, and refused all the
            // same because there is no such file to have held one.
            (
                Operation::Definition,
                scratch
                    .join("src")
                    .join("mistyped.rs")
                    .to_str()
                    .expect("a utf-8 scratch path"),
                None,
            ),
        ] {
            let refused = ask_with_the_server_approved(
                &mut servers,
                &Question {
                    operation,
                    path,
                    line: 1,
                    character: 1,
                    query,
                },
            );
            assert!(
                matches!(refused, Err(LspError::Server { .. })),
                "{}: a server that could not answer must not report nothing found, got {refused:?}",
                operation.as_str()
            );
        }
    }

    /// LSP-5: a failure is reported in this crate's own words, and the server's sentence about it
    /// is not among them.
    ///
    /// "A server that can read the disk is not a server that can put prose in the planner's
    /// context", and a JSON-RPC error message is a place for prose to sit: it is free text the
    /// server composes, and the fixture's `MethodNotFound` puts the workspace file's source text in
    /// it. So the sentence a planner is handed must name the language, the method and the code, all
    /// of it structure, and must not contain the server's own words.
    ///
    /// `textDocument/implementation` because its code is in [`NOT_AN_ABSENCE`], so this is the
    /// ordinary path for a server that does not implement an operation rather than a corner: by
    /// LSP-2 every other rejection of a position becomes nothing found and never renders at all.
    ///
    /// Driven against a process because the string under test is the one a server sends: an
    /// [`LspError`] built in the test would only assert what the test itself put in it.
    #[cfg(unix)]
    #[test]
    fn a_server_failure_reports_a_code_and_not_the_servers_words() {
        let (_launching, scratch, file) = a_workspace_a_server_rejects(REJECTS_WITH_PROSE);
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_that_rejects_with_prose,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));

        let refused = ask_with_the_server_approved(
            &mut servers,
            &Question {
                operation: Operation::Implementation,
                path: file.to_str().expect("a utf-8 scratch path"),
                line: 1,
                character: 1,
                query: None,
            },
        );

        let Err(error) = refused else {
            panic!("a MethodNotFound is a failure, not nothing found: {refused:?}");
        };
        assert!(
            matches!(error, LspError::Server { .. }),
            "a server that answered and failed is reported as such, got {error:?}"
        );

        let said = error.to_string();
        // The three facts the protocol gives, none of them composed by the server.
        assert!(said.contains("Rust"), "{said}");
        assert!(said.contains("-32601"), "{said}");
        assert!(said.contains("textDocument/implementation"), "{said}");
        // What the server wrote. The source text is the half that matters, since a server that
        // can read the disk would otherwise be quoting the tree into the planner's context, and
        // the opening of the message proves the sentence is not carried whole either.
        for wrote in ["pub struct Held", "src/a.rs:1", "no handler"] {
            assert!(
                !said.contains(wrote),
                "{said} repeats the server's own words: {wrote}"
            );
        }
    }

    /// LABEL-3: a file this process cannot read is reported without its path. `path` is the landing
    /// of a link when the planner named one, a name whoever made the link chose, and the sentence
    /// is told to the planner. Only a `diagnostics` question surfaces it, since a position question
    /// puts its question anyway when the file cannot be opened. Driven against a process because the
    /// string under test is the one the client builds when the read fails after the server started.
    ///
    /// The client reads the file in two places, each with its own sentence: to open a file the
    /// server has not seen, and to send a changed one it has. The first question opens the file
    /// while it is valid text, so the second reaches the read that sends it. Both reads are
    /// `read_to_string`, so bytes that are not UTF-8 fail them whatever the process may read, which
    /// a file with no permission bits does not (root reads it).
    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_read_is_reported_without_its_path() {
        let (_launching, scratch, file) = a_workspace_a_server_rejects(CANNOT_READ_THE_FILE);
        let valid = std::fs::read(&file).unwrap();
        let not_utf8: &[u8] = &[0xff, 0xfe, 0xfd];
        let question = Question {
            operation: Operation::Diagnostics,
            path: file.to_str().unwrap(),
            line: 1,
            character: 1,
            query: None,
        };
        let a_failure_without_the_path = |refused: LspResult<Answer>, sentence: &str| {
            assert!(
                refused.is_err(),
                "a file that cannot be read is a failure: {refused:?}"
            );
            let error = refused.unwrap_err();
            assert!(
                matches!(error, LspError::Transport { .. }),
                "a read that failed is a transport failure, got {error:?}"
            );
            let said = error.to_string();
            assert!(said.contains(sentence), "{said}");
            for landing in [file.to_str().unwrap(), "a.rs"] {
                assert!(
                    !said.contains(landing),
                    "{said} names the file it was given: {landing}"
                );
            }
        };

        std::fs::write(&file, not_utf8).unwrap();
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_beside_a_file_that_cannot_be_read,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));

        // A fresh server has no entry for the file, so this is the read that opens it.
        a_failure_without_the_path(
            ask_with_the_server_approved(&mut servers, &question),
            "could not read the file to open it",
        );

        // Valid once, so the server holds the file as opened. The server publishes nothing, so
        // this question ends without a report, after the file was sent.
        std::fs::write(&file, &valid).unwrap();
        let opened = ask_with_the_server_approved(&mut servers, &question);
        assert!(
            matches!(opened, Err(LspError::NoReport { .. })),
            "the readable file was sent and the server said nothing: {opened:?}"
        );

        // Not text again, and now already opened: this is the read that sends a changed file.
        std::fs::write(&file, not_utf8).unwrap();
        a_failure_without_the_path(
            ask_with_the_server_approved(&mut servers, &question),
            "could not read the file to send it",
        );
    }

    /// A language server that records where it was told to keep its index, then answers.
    ///
    /// The two lines it writes before reading anything are the whole of what these tests need:
    /// the index location it was given, and the directory it was started in. A server given none
    /// resolves the first against the second, which is how the index came to be written into the
    /// workspace.
    ///
    /// It answers `initialize` and reports the index settled in the words rust-analyzer uses, so
    /// nothing waits out LSP-7's bound, and it exits on `exit` rather than being killed after the
    /// shutdown grace.
    #[cfg(unix)]
    const REPORTING_SERVER: &str = r#"#!/bin/sh
here=$(dirname "$0")
{
  printf '%s\n' "${CARGO_TARGET_DIR-unset}"
  pwd -P
} >> "$here/reported"
reply() {
  printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
while IFS= read -r header; do
  case "$header" in
    Content-Length:*) length=$(printf '%s' "$header" | tr -cd '0-9') ;;
    *) continue ;;
  esac
  IFS= read -r _blank
  body=$(dd bs=1 count="$length" 2>/dev/null)
  id=$(printf '%s' "$body" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$body" in
    *'"initialize"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"capabilities\":{}}}"
      reply '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"rustAnalyzer/cachePriming","value":{"kind":"end"}}}'
      ;;
    *'"textDocument/definition"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":[]}"
      ;;
    *'"shutdown"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":null}"
      ;;
    *'"exit"'*)
      exit 0
      ;;
  esac
done
"#;

    /// One scratch name per test, for [`REJECTS_A_POSITION`]'s reason: the fixture empties the
    /// directory it is given, so a shared name is one test deleting the server another is about
    /// to launch.
    #[cfg(unix)]
    const KEEPS_NOTHING: &str = "bravebot-lsp-keeps-nothing";

    #[cfg(unix)]
    const GOES_WITH_THE_SESSION: &str = "bravebot-lsp-goes-with-the-session";

    #[cfg(unix)]
    const UNDER_THE_STATE_DIRECTORY: &str = "bravebot-lsp-under-the-state-directory";

    #[cfg(unix)]
    fn the_server_that_reports_in_incognito(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(KEEPS_NOTHING).join("server"))
    }

    #[cfg(unix)]
    fn the_server_that_reports_with_no_state_directory(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(GOES_WITH_THE_SESSION).join("server"))
    }

    #[cfg(unix)]
    fn the_server_that_reports_with_a_state_directory(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(UNDER_THE_STATE_DIRECTORY).join("server"))
    }

    /// A workspace with the recording script above beside it rather than inside it, so what the
    /// server reports is not itself a file written into the tree under test.
    ///
    /// [`LAUNCHING`] comes back with it for the reason [`a_workspace_a_server_rejects`] gives.
    #[cfg(unix)]
    fn a_workspace_with_a_reporting_server(
        name: &str,
    ) -> (
        std::sync::MutexGuard<'static, ()>,
        crate::testutil::Scratch,
        PathBuf,
        PathBuf,
    ) {
        use std::os::unix::fs::PermissionsExt;

        let launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        let scratch = crate::testutil::Scratch::new(name);
        let workspace = scratch.join("workspace");
        std::fs::create_dir_all(workspace.join("src")).expect("create the workspace");
        let file = workspace.join("src").join("a.rs");
        std::fs::write(&file, "pub struct Held;\n").expect("write the file");

        let program = scratch.join("server");
        std::fs::write(&program, REPORTING_SERVER).expect("write the server");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");

        (launching, scratch, workspace, file)
    }

    /// The index location the server was given, and the directory it was started in.
    #[cfg(unix)]
    fn what_the_server_reported(scratch: &Path) -> (PathBuf, PathBuf) {
        let written = std::fs::read_to_string(scratch.join("reported"))
            .expect("the server records where it indexes before it answers anything");
        let mut lines = written.lines();
        let index = lines.next().expect("an index location").to_string();
        let started_in = lines.next().expect("a working directory").to_string();
        assert_ne!(
            index, "unset",
            "the server was given no index location, so it writes its index into {started_in}"
        );
        (PathBuf::from(index), PathBuf::from(started_in))
    }

    /// The question that starts a Rust server, answered with no locations by the script above.
    #[cfg(unix)]
    fn a_definition_in(servers: &mut Servers, file: &Path) {
        ask_with_the_server_approved(
            servers,
            &Question {
                operation: Operation::Definition,
                path: file.to_str().expect("a utf-8 scratch path"),
                line: 1,
                character: 1,
                query: None,
            },
        )
        .expect("the server answers");
    }

    /// A language server that answers a definition and then reads nothing more, so `shutdown` and
    /// `exit` both go unanswered. It records its process id before anything else.
    #[cfg(unix)]
    const IGNORING_SHUTDOWN_SERVER: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo $$ > "$here/pid"
reply() {
  printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
while IFS= read -r header; do
  case "$header" in
    Content-Length:*) length=$(printf '%s' "$header" | tr -cd '0-9') ;;
    *) continue ;;
  esac
  IFS= read -r _blank
  body=$(dd bs=1 count="$length" 2>/dev/null)
  id=$(printf '%s' "$body" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$body" in
    *'"initialize"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"capabilities\":{}}}"
      reply '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"rustAnalyzer/cachePriming","value":{"kind":"end"}}}'
      ;;
    *'"textDocument/definition"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":[]}"
      while :; do sleep 1; done
      ;;
  esac
done
"#;

    #[cfg(unix)]
    const IGNORES_SHUTDOWN: &str = "bravebot-lsp-ignores-shutdown";

    #[cfg(unix)]
    fn the_server_that_ignores_shutdown(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(IGNORES_SHUTDOWN).join("server"))
    }

    #[cfg(unix)]
    fn a_process_is_running(pid: u32) -> bool {
        std::process::Command::new("sh")
            .args(["-c", &format!("kill -0 {pid}")])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    /// LSP-8: a server that answers neither `shutdown` nor `exit` is gone once its set is dropped,
    /// and dropping the set does not wait on it.
    ///
    /// Driven against a process that is still running when the set goes, because the clause is
    /// about a process that outlives the agent. A watchdog ends the process after ten seconds so
    /// that an implementation which waits on it fails here rather than hanging the run.
    #[cfg(unix)]
    #[test]
    fn a_server_that_ignores_shutdown_does_not_outlive_its_set() {
        let (_launching, scratch, workspace, file) =
            a_workspace_with_a_reporting_server(IGNORES_SHUTDOWN);
        std::fs::write(scratch.join("server"), IGNORING_SHUTDOWN_SERVER).expect("write the server");
        let mut servers = Servers::new(
            workspace,
            None,
            the_server_that_ignores_shutdown,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));

        a_definition_in(&mut servers, &file);
        let pid: u32 = std::fs::read_to_string(scratch.join("pid"))
            .expect("the server records its process id before it answers anything")
            .trim()
            .parse()
            .expect("a process id");
        assert!(
            a_process_is_running(pid),
            "the server was not running when its set was dropped"
        );

        let (finished, waiting) = std::sync::mpsc::channel::<()>();
        let watchdog = std::thread::spawn(move || {
            if waiting
                .recv_timeout(Duration::from_secs(10))
                .is_err_and(|error| error == std::sync::mpsc::RecvTimeoutError::Timeout)
            {
                let _ = std::process::Command::new("sh")
                    .args(["-c", &format!("kill -9 {pid}")])
                    .status();
            }
        });
        let started = Instant::now();
        drop(servers);
        let took = started.elapsed();
        let _ = finished.send(());
        watchdog.join().expect("the watchdog");

        assert!(
            took < Duration::from_secs(5),
            "dropping the set waited {took:?} on a server that ignores shutdown"
        );
        assert!(
            !a_process_is_running(pid),
            "a server that ignored shutdown outlived the set that started it"
        );
    }

    /// A language server that answers `shutdown` only once the set's other server has been asked to
    /// shut down as well, and records that it saw that as `met.<pid>`. A server stopped before the
    /// other is asked never sees it, is not answered, and is killed. It exits when told to, and
    /// records its process id as `pid.<pid>` before anything else.
    #[cfg(unix)]
    const WAITS_FOR_THE_OTHER_SERVER_TO_BE_ASKED: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo $$ > "$here/pid.$$"
reply() {
  printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
while IFS= read -r header; do
  case "$header" in
    Content-Length:*) length=$(printf '%s' "$header" | tr -cd '0-9') ;;
    *) continue ;;
  esac
  IFS= read -r _blank
  body=$(dd bs=1 count="$length" 2>/dev/null)
  id=$(printf '%s' "$body" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$body" in
    *'"initialize"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"capabilities\":{}}}"
      reply '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"rustAnalyzer/cachePriming","value":{"kind":"end"}}}'
      reply '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"gopls/loading","value":{"kind":"end"}}}'
      ;;
    *'"textDocument/definition"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":[]}"
      ;;
    *'"shutdown"'*)
      : > "$here/asked.$$"
      tries=0
      while [ $tries -lt 150 ]; do
        set -- "$here"/asked.*
        if [ $# -ge 2 ]; then
          : > "$here/met.$$"
          reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":null}"
          break
        fi
        sleep 0.02
        tries=$((tries + 1))
      done
      ;;
    *'"exit"'*) exit 0 ;;
  esac
done
"#;

    #[cfg(unix)]
    const STOPS_TOGETHER: &str = "bravebot-lsp-stops-together";

    #[cfg(unix)]
    fn the_server_that_waits_for_the_other(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(STOPS_TOGETHER).join("server"))
    }

    /// The names in `directory` that start with `prefix`.
    #[cfg(unix)]
    fn recorded(directory: &Path, prefix: &str) -> Vec<String> {
        std::fs::read_dir(directory)
            .expect("read the directory")
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.starts_with(prefix))
            .collect()
    }

    /// LSP-8: the servers of a session are stopped beside each other, so leaving waits for the
    /// slowest and not for the sum.
    ///
    /// Driven against two processes, a Rust server and a Go one, that each answer `shutdown` only
    /// once both have been asked. Observed as an event and not as a duration: stopped one after
    /// the other, the first is never answered because the second is not asked until it is gone, so
    /// it records no meeting and is killed, and only the second meets the first's request. A time
    /// limit would pass or fail with the load on the machine running it.
    #[cfg(unix)]
    #[test]
    fn the_servers_of_a_set_are_stopped_beside_each_other() {
        let (_launching, scratch, workspace, rust_file) =
            a_workspace_with_a_reporting_server(STOPS_TOGETHER);
        std::fs::write(
            scratch.join("server"),
            WAITS_FOR_THE_OTHER_SERVER_TO_BE_ASKED,
        )
        .expect("write the server");
        let go_file = workspace.join("src").join("b.go");
        std::fs::write(&go_file, "package b\n").expect("write the file");
        let mut servers = Servers::new(
            workspace,
            None,
            the_server_that_waits_for_the_other,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        a_definition_in(&mut servers, &rust_file);
        a_definition_in(&mut servers, &go_file);
        assert_eq!(servers.running(), 2, "the set did not start both servers");
        let pids: Vec<u32> = recorded(&scratch, "pid.")
            .iter()
            .map(|name| name["pid.".len()..].parse().expect("a process id"))
            .collect();
        assert_eq!(pids.len(), 2, "each server records its process id");

        drop(servers);

        assert_eq!(
            recorded(&scratch, "met.").len(),
            2,
            "a server was stopped before the other was asked to stop, so it never saw it"
        );
        for pid in pids {
            assert!(
                !a_process_is_running(pid),
                "a server outlived the set that started it"
            );
        }
    }

    /// LSP-10: an incognito session keeps no index under `~/.bravebot`, and what it does instead
    /// is index somewhere else, never inside the workspace.
    ///
    /// Driven against a process because the clause is about what the server is told. A server
    /// handed no index location is started with the workspace as its working directory, which is
    /// what an unset `CARGO_TARGET_DIR` resolves against, so the index lands in the tree the
    /// question was about. Both halves are asserted here: the location it was given, and that it
    /// was started in the workspace, which is why the location has to be set.
    #[cfg(unix)]
    #[test]
    fn a_session_that_keeps_nothing_still_indexes_outside_the_workspace() {
        use std::os::unix::fs::PermissionsExt;

        let (_launching, scratch, workspace, file) =
            a_workspace_with_a_reporting_server(KEEPS_NOTHING);
        // A state directory is there and is refused all the same: incognito is what decides, not
        // whether the machine has one.
        let state = scratch.join("state");
        let mut servers = Servers::new(
            workspace.clone(),
            Some(state.clone()),
            the_server_that_reports_in_incognito,
            true,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));

        a_definition_in(&mut servers, &file);

        let (index, started_in) = what_the_server_reported(&scratch);
        let workspace = workspace.canonicalize().expect("the workspace");
        assert_eq!(
            started_in, workspace,
            "the server runs in the workspace, so an index location it is not given is one in the tree"
        );
        assert!(
            !index.starts_with(&workspace),
            "{} is inside the workspace",
            index.display()
        );
        assert!(
            !index.starts_with(&state),
            "an incognito session left an index under the state directory: {}",
            index.display()
        );
        assert!(index.is_dir(), "{} was not created", index.display());
        let mode = std::fs::metadata(&index)
            .expect("exists")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700, "STATE-1's mode, wherever the index is kept");
    }

    /// LSP-10: the index a session keeps nothing of does not outlive it.
    ///
    /// The other arm of the same case, and the reason it is a separate test: a machine
    /// [STATE-2](../../../docs/specs/state-directory.md) leaves without a state directory reaches
    /// this through `None` rather than through the incognito flag, and a fix that read only the
    /// flag would leave it writing into the tree.
    #[cfg(unix)]
    #[test]
    fn an_index_a_session_keeps_nothing_of_goes_with_the_session() {
        let (_launching, scratch, workspace, file) =
            a_workspace_with_a_reporting_server(GOES_WITH_THE_SESSION);
        let mut servers = Servers::new(
            workspace.clone(),
            None,
            the_server_that_reports_with_no_state_directory,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));

        a_definition_in(&mut servers, &file);

        let (index, _) = what_the_server_reported(&scratch);
        assert!(
            !index.starts_with(workspace.canonicalize().expect("the workspace")),
            "{} is inside the workspace",
            index.display()
        );
        // What a real server leaves there, so the removal is of a directory holding something.
        std::fs::write(
            index.join("index"),
            "derived from every file in the workspace",
        )
        .expect("write");
        let session = index
            .parent()
            .and_then(Path::parent)
            .expect("the directory this session was given")
            .to_path_buf();

        drop(servers);

        assert!(
            !session.exists(),
            "an index outlived the session that built it: {}",
            session.display()
        );
    }

    /// LSP-10: a session that may keep its index keeps it under the state directory, which is
    /// what makes the second session fast.
    ///
    /// The other direction of the same decision. A fix that sent every session to a directory
    /// that lasts one would keep the index out of the workspace and pay for the indexing every
    /// time, which is the trade the clause's "why not a temporary directory" refuses.
    #[cfg(unix)]
    #[test]
    fn a_session_with_a_state_directory_indexes_under_it() {
        let (_launching, scratch, workspace, file) =
            a_workspace_with_a_reporting_server(UNDER_THE_STATE_DIRECTORY);
        let state = scratch.join("state");
        let mut servers = Servers::new(
            workspace.clone(),
            Some(state.clone()),
            the_server_that_reports_with_a_state_directory,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));

        a_definition_in(&mut servers, &file);

        let (index, _) = what_the_server_reported(&scratch);
        assert_eq!(
            index,
            cache_for(Some(&state), &workspace, false).expect("a cache is given"),
            "the index a session may keep must be the one the next session reads"
        );

        // And it is still there when the session is not, which is the whole point of keeping it.
        drop(servers);
        assert!(index.is_dir(), "{} did not survive", index.display());
    }

    #[cfg(unix)]
    const OUTSIDE_THE_TEMPORARY_DIRECTORY_INCOGNITO: &str =
        "bravebot-lsp-outside-the-temporary-directory-incognito";

    #[cfg(unix)]
    const OUTSIDE_THE_TEMPORARY_DIRECTORY_NO_STATE: &str =
        "bravebot-lsp-outside-the-temporary-directory-no-state";

    #[cfg(unix)]
    fn the_server_that_reports_outside_the_temporary_directory_incognito(
        _: &str,
    ) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(OUTSIDE_THE_TEMPORARY_DIRECTORY_INCOGNITO).join("server"))
    }

    #[cfg(unix)]
    fn the_server_that_reports_outside_the_temporary_directory_no_state(
        _: &str,
    ) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(OUTSIDE_THE_TEMPORARY_DIRECTORY_NO_STATE).join("server"))
    }

    /// Start a Rust server for a session that keeps no index, naming a directory of the scratch
    /// root as the place its index goes under, and return that place and the index the server was
    /// handed, both with their links resolved.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_index_handed_to_a_session_that_keeps_nothing(
        name: &str,
        resolve: fn(&str) -> Option<PathBuf>,
        state: bool,
        incognito: bool,
    ) -> (PathBuf, PathBuf) {
        let (_launching, scratch, workspace, file) = a_workspace_with_a_reporting_server(name);
        let place = scratch.join("cache");
        std::fs::create_dir_all(&place).expect("create the place");
        let mut servers = Servers::new(
            workspace,
            state.then(|| scratch.join("state")),
            resolve,
            incognito,
            Vec::new,
        )
        .session_indexes_in(Some(place.clone()));

        a_definition_in(&mut servers, &file);

        let (index, _) = what_the_server_reported(&scratch);
        (place.canonicalize().expect("the place was made"), index)
    }

    /// LSP-10 and SANDBOX-12: where a session keeps no index, the directory the server is handed
    /// for `CARGO_TARGET_DIR` is under the place the caller named, which a confined stage cannot
    /// write, and not under the system temporary directory, which every stage may write. Both
    /// arms: incognito, and a machine with no state directory.
    ///
    /// The regression it rejects is an index placed under the system temporary directory: a stage of the
    /// same account replaces what is under it, and the server builds and loads that with the
    /// person's access.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_session_that_keeps_nothing_indexes_under_the_place_it_was_given_and_not_the_temporary_directory()
     {
        let temporary = std::env::temp_dir()
            .canonicalize()
            .expect("the temporary directory");
        for (arm, (place, index)) in [
            (
                "incognito",
                the_index_handed_to_a_session_that_keeps_nothing(
                    OUTSIDE_THE_TEMPORARY_DIRECTORY_INCOGNITO,
                    the_server_that_reports_outside_the_temporary_directory_incognito,
                    true,
                    true,
                ),
            ),
            (
                "no state directory",
                the_index_handed_to_a_session_that_keeps_nothing(
                    OUTSIDE_THE_TEMPORARY_DIRECTORY_NO_STATE,
                    the_server_that_reports_outside_the_temporary_directory_no_state,
                    false,
                    false,
                ),
            ),
        ] {
            assert!(
                index.starts_with(&place),
                "{arm}: {} is not under {}",
                index.display(),
                place.display()
            );
            // A checkout cloned into the temporary directory has its scratch root there, and the
            // place is then under it by the test's own doing.
            assert!(
                !index.starts_with(&temporary) || place.starts_with(&temporary),
                "{arm}: {} is under the system temporary directory, which a stage may write",
                index.display()
            );
        }
    }

    /// LSP-10 and SANDBOX-12: where a session keeps no index, a Go server's `GOCACHE` is inside the
    /// directory made for the session under the place the caller named, and not under the system
    /// temporary directory.
    ///
    /// It rejects a launch that points `CARGO_TARGET_DIR` at the session's directory and leaves
    /// `GOCACHE` somewhere else: gopls loads and runs what is in its build cache with the person's
    /// access.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_go_servers_build_cache_of_a_session_that_keeps_nothing_is_under_the_place_it_was_given() {
        use std::os::unix::fs::PermissionsExt;

        let _launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-go-cache-keeps-nothing");
        let workspace = scratch.join("workspace");
        std::fs::create_dir_all(&workspace).expect("create the workspace");
        let program = scratch.join("server");
        std::fs::write(&program, ENVIRONMENT_SERVER).expect("write the server");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let place = scratch.join("cache");
        std::fs::create_dir_all(&place).expect("create the place");
        let mut servers = Servers::new(workspace.clone(), None, |_| None, false, Vec::new)
            .session_indexes_in(Some(place.clone()));

        let index = servers
            .index_dir(&Language::Go.into())
            .expect("a directory for this session");
        let server = Server::launch(Language::Go, &program, &workspace, &index, &[])
            .expect("the server starts");
        drop(server);

        let written = std::fs::read_to_string(scratch.join("environment"))
            .expect("the server records its environment before it answers");
        let gocache = written
            .lines()
            .find_map(|line| line.strip_prefix("GOCACHE="))
            .expect("a GOCACHE line");
        let place = place.canonicalize().expect("the place was made");
        assert!(
            Path::new(gocache).starts_with(&place),
            "GOCACHE {gocache} is not under {}",
            place.display()
        );
        assert!(
            Path::new(gocache).starts_with(&index),
            "GOCACHE {gocache} is not inside the index directory {}",
            index.display()
        );
    }

    /// A language server that records the variables LSP-10 points at an index directory, and then
    /// answers like [`REPORTING_SERVER`] so the start completes.
    #[cfg(unix)]
    const ENVIRONMENT_SERVER: &str = r#"#!/bin/sh
here=$(dirname "$0")
{
  printf 'GOCACHE=%s\n' "${GOCACHE-unset}"
  printf 'TMPDIR=%s\n' "${TMPDIR-unset}"
  printf 'CARGO_TARGET_DIR=%s\n' "${CARGO_TARGET_DIR-unset}"
} >> "$here/environment"
reply() {
  printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
while IFS= read -r header; do
  case "$header" in
    Content-Length:*) length=$(printf '%s' "$header" | tr -cd '0-9') ;;
    *) continue ;;
  esac
  IFS= read -r _blank
  body=$(dd bs=1 count="$length" 2>/dev/null)
  id=$(printf '%s' "$body" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$body" in
    *'"initialize"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"capabilities\":{}}}"
      ;;
    *'"shutdown"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":null}"
      ;;
    *'"exit"'*)
      exit 0
      ;;
  esac
done
"#;

    /// Start a server written by [`ENVIRONMENT_SERVER`] for `served` and return the index directory
    /// it was handed and what the server saw in its environment as
    /// `(GOCACHE, TMPDIR, CARGO_TARGET_DIR)`, both passed to `after` while the scratch directory
    /// still exists.
    ///
    /// `before` runs on the index directory before the server starts, for a test that needs
    /// something already there.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn what_a_started_server_saw(
        name: &str,
        served: Served,
        before: impl FnOnce(&Path),
        after: impl FnOnce(&Path, (String, String, String)),
    ) {
        use std::os::unix::fs::PermissionsExt;

        let _launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        let scratch = crate::testutil::Scratch::new(name);
        let workspace = scratch.join("workspace");
        std::fs::create_dir_all(&workspace).expect("create the workspace");
        let program = scratch.join("server");
        std::fs::write(&program, ENVIRONMENT_SERVER).expect("write the server");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let state = scratch.join("state");
        let cache = cache_for(Some(&state), &workspace, false).expect("a cache is given");
        before(&cache);

        let seen =
            the_environment_a_started_server_saw(&scratch, served, &program, &workspace, &cache);
        // Run before the scratch directory goes, so a test can look at what the start made.
        after(&cache, seen);
    }

    /// Launch `served` from `program` with `cache` as its index directory, stop it, and return what
    /// it recorded in `scratch` as `(GOCACHE, TMPDIR, CARGO_TARGET_DIR)`.
    ///
    /// The caller holds [`LAUNCHING`] and has written [`ENVIRONMENT_SERVER`] as `program`.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn the_environment_a_started_server_saw(
        scratch: &Path,
        served: Served,
        program: &Path,
        workspace: &Path,
        cache: &Path,
    ) -> (String, String, String) {
        let server = match served {
            Served::Builtin(language) => Server::launch(language, program, workspace, cache, &[]),
            Served::Declared(name) => Server::launch_declared(
                &Declared {
                    name: name.to_string(),
                    command: "server".into(),
                    args: Vec::new(),
                    extensions: BTreeMap::new(),
                    env: Vec::new(),
                    initialization_options: None,
                    digest: "one".into(),
                },
                program,
                workspace,
                cache,
                &[],
            ),
        }
        .expect("the server starts");
        drop(server);

        let written = std::fs::read_to_string(scratch.join("environment"))
            .expect("the server records its environment before it answers");
        let seen = |prefix: &str| {
            written
                .lines()
                .find_map(|line| line.strip_prefix(prefix))
                .unwrap_or_else(|| panic!("no {prefix} line in {written}"))
                .to_string()
        };
        (seen("GOCACHE="), seen("TMPDIR="), seen("CARGO_TARGET_DIR="))
    }

    /// LSP-10: a Go server's build cache is a directory of its own inside the index directory, made
    /// by this process at mode 0700 and narrowed where an earlier run left it open.
    ///
    /// It rejects a Go branch that sets `GOCACHE` without making the directory (a server handed one
    /// that is not there makes it at the umask), and one that makes it with a call that leaves an
    /// existing directory at the mode it had.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_go_servers_build_cache_is_made_inside_the_index_directory_at_mode_0700() {
        use std::os::unix::fs::PermissionsExt;

        what_a_started_server_saw(
            "bravebot-lsp-go-build-cache",
            Served::Builtin(Language::Go),
            |cache| {
                let open = cache.join("go-build");
                std::fs::create_dir_all(&open).expect("a build cache an earlier run left");
                std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
            },
            |cache, (go_cache, _, _)| {
                let build = cache.join("go-build");
                assert_eq!(go_cache, build.to_str().expect("a utf-8 path"));
                let mode = std::fs::metadata(&build)
                    .expect("the build cache was made by this process")
                    .permissions()
                    .mode()
                    & 0o777;
                assert_eq!(mode, 0o700, "STATE-1's mode, for the Go build cache too");
            },
        );
    }

    /// LSP-10: a Go server's build cache is made when nothing was there.
    ///
    /// The first test leaves a directory in place, so it cannot tell a branch that makes the
    /// directory from one that relies on the server to. This one starts with nothing.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_go_servers_build_cache_is_made_when_nothing_was_there() {
        use std::os::unix::fs::PermissionsExt;

        what_a_started_server_saw(
            "bravebot-lsp-go-build-cache-new",
            Served::Builtin(Language::Go),
            |_| {},
            |cache, (go_cache, _, _)| {
                let build = cache.join("go-build");
                assert_eq!(go_cache, build.to_str().expect("a utf-8 path"));
                let mode = std::fs::metadata(&build)
                    .expect("the server was pointed at a directory this process never made")
                    .permissions()
                    .mode()
                    & 0o777;
                assert_eq!(mode, 0o700);
            },
        );
    }

    /// LSP-10: TypeScript, Python and a declared server are given the index directory as their
    /// temporary directory, because none of them reads a variable that names an index.
    ///
    /// It rejects a launch that drops `TMPDIR`, which leaves them the system temporary directory
    /// and an index outside the one this process owns and removes.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_server_that_has_no_index_variable_is_given_the_index_directory_as_its_temporary_one() {
        for (name, served) in [
            (
                "bravebot-lsp-tmpdir-typescript",
                Served::Builtin(Language::TypeScript),
            ),
            (
                "bravebot-lsp-tmpdir-python",
                Served::Builtin(Language::Python),
            ),
            (
                "bravebot-lsp-tmpdir-declared",
                Served::Declared("mine".into()),
            ),
        ] {
            let label = format!("{served:?}");
            what_a_started_server_saw(
                name,
                served,
                |_| {},
                |cache, (_, tmpdir, _)| {
                    assert_eq!(
                        tmpdir,
                        cache.to_str().expect("a utf-8 path"),
                        "{label} was not given the index directory as TMPDIR"
                    );
                },
            );
        }
    }

    /// LSP-10: where this session keeps nothing, the directory it indexes into is named for the
    /// process and not for the workspace.
    ///
    /// The directory is listable by anybody on the machine, so a name that carried the workspace's
    /// name or the digest of its path would say which projects somebody is working on. It rejects a
    /// name derived from the workspace.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_directory_a_session_indexes_into_has_no_workspace_in_its_name() {
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-nothing-of-this-workspace-");
        let workspace = scratch.join("a-workspace-nobody-else-names");
        std::fs::create_dir_all(&workspace).expect("create the workspace");
        let mut servers = Servers::new(workspace.clone(), None, |_| None, false, Vec::new)
            .session_indexes_in(Some(a_place_for_session_indexes()));

        let index = servers
            .index_dir(&Language::Rust.into())
            .expect("a directory for this session");

        // session / lsp / digest of the workspace: the first two are named by this process, and the
        // last is a digest the session directory holds.
        let digest = index
            .file_name()
            .expect("a digest")
            .to_string_lossy()
            .to_string();
        let session = index
            .parent()
            .and_then(Path::parent)
            .expect("the session's own directory")
            .to_path_buf();
        let named = session
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .to_string();
        assert!(
            !named.contains("a-workspace-nobody-else-names")
                && !named.contains(&digest)
                && !named.contains("nothing-of-this-workspace"),
            "the session's directory is named for the workspace: {named}"
        );
        assert!(
            !session.starts_with(workspace.canonicalize().expect("the workspace")),
            "{} is inside the workspace",
            session.display()
        );
    }

    /// LSP-10 and LSP-6: where the directory for a session that keeps nothing cannot be created, the
    /// server does not start, and nothing is made in the workspace instead.
    ///
    /// It rejects a fallback to the workspace (or to any other directory) when the platform refuses,
    /// which would run the server with an index location that writes into the tree.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_session_that_cannot_have_an_index_directory_does_not_start_a_server() {
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-no-session-directory");
        let workspace = scratch.join("workspace");
        std::fs::create_dir_all(&workspace).expect("create the workspace");
        let mut servers = Servers::new(workspace.clone(), None, |_| None, false, Vec::new)
            .session_indexes_in(Some(a_place_for_session_indexes()));

        let refused = servers.index_dir_using(&Language::Rust.into(), || {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the platform keeps no temporary directory for this account",
            ))
        });

        match refused {
            Err(LspError::Start { detail, .. }) => {
                assert!(detail.contains("index directory"), "{detail}");
                assert!(detail.contains("no temporary directory"), "{detail}");
            }
            other => panic!("a refused directory must be a server that did not start: {other:?}"),
        }
        assert!(
            std::fs::read_dir(&workspace)
                .expect("read")
                .next()
                .is_none(),
            "something was made in the workspace instead"
        );
    }

    #[cfg(unix)]
    const NO_PLACE_FOR_THE_INDEX: &str = "bravebot-lsp-no-place-for-the-index";

    #[cfg(unix)]
    fn the_server_that_reports_with_no_place_for_the_index(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(NO_PLACE_FOR_THE_INDEX).join("server"))
    }

    #[cfg(unix)]
    const A_STAGE_REWRITES_THE_TEMPORARY_DIRECTORY: &str =
        "bravebot-lsp-a-stage-rewrites-the-temporary-directory";

    #[cfg(unix)]
    fn the_server_that_a_stage_rewrites_the_temporary_directory_under(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(A_STAGE_REWRITES_THE_TEMPORARY_DIRECTORY).join("server"))
    }

    /// The names in `directory`, sorted, or none where it cannot be read.
    #[cfg(unix)]
    fn names_in(directory: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(directory)
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    /// LSP-10 and LSP-6: where the account has no place to keep the index of a session that keeps
    /// nothing, the server does not start, and nothing is made in the system temporary directory
    /// in its stead.
    ///
    /// It rejects a fallback to the temporary directory when no place is named, which would give
    /// a server an index directory every stage of `run` may replace. Driven through a question,
    /// so what is observed is that the stand-in server never ran and the question came back as a
    /// server that did not start, and not only the answer of the function that picks the place.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_session_with_no_place_for_its_index_starts_no_server_and_makes_nothing_in_the_temporary_directory()
     {
        let (_launching, scratch, workspace, file) =
            a_workspace_with_a_reporting_server(NO_PLACE_FOR_THE_INDEX);
        // The directory an implementation that put the session index in the temporary directory
        // would use. Only read, to see that nothing is made in it.
        // shared-temp-name: read and never written, to show a refused start makes nothing there
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let temporary = std::env::temp_dir();
        let sessions = temporary.join("bravebot").join("lsp-sessions");
        let before = names_in(&sessions);
        let mut servers = Servers::new(
            workspace,
            None,
            the_server_that_reports_with_no_place_for_the_index,
            false,
            Vec::new,
        )
        .session_indexes_in(None);

        let refused = ask_with_the_server_approved(
            &mut servers,
            &Question {
                operation: Operation::Definition,
                path: file.to_str().expect("a utf-8 scratch path"),
                line: 1,
                character: 1,
                query: None,
            },
        );

        match refused {
            Err(LspError::Start { detail, .. }) => {
                assert!(detail.contains("index directory"), "{detail}");
                assert!(detail.contains("no cache directory"), "{detail}");
            }
            other => panic!("a session with nowhere to index must not start a server: {other:?}"),
        }
        assert!(
            !scratch.join("reported").exists(),
            "a server was started with no place for its index"
        );
        assert_eq!(
            names_in(&sessions),
            before,
            "an index directory was made in the system temporary directory"
        );
        let own = format!("bravebot-lsp-{}-", std::process::id());
        assert!(
            names_in(&temporary)
                .iter()
                .all(|name| !name.starts_with(&own)),
            "a directory named for this process was made in the system temporary directory"
        );
    }

    /// LSP-10 and SANDBOX-12: where a session keeps no index, TypeScript, Python and a declared
    /// server are given the directory made for the session as `TMPDIR`, under the place the
    /// caller named and not under the system temporary directory.
    ///
    /// It rejects a launch that sets `TMPDIR` only for an index kept under the state directory,
    /// which leaves these servers the system temporary directory a stage may write, while the
    /// Rust and Go servers index under the session's directory. Run on the directory a session
    /// that keeps nothing is handed, which the test beside it for a kept index does not reach.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_server_that_has_no_index_variable_is_given_the_directory_made_for_a_session_that_keeps_nothing()
     {
        use std::os::unix::fs::PermissionsExt;

        let temporary = std::env::temp_dir()
            .canonicalize()
            .expect("the temporary directory");
        let _launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        for (name, served) in [
            (
                "bravebot-lsp-session-tmpdir-typescript",
                Served::Builtin(Language::TypeScript),
            ),
            (
                "bravebot-lsp-session-tmpdir-python",
                Served::Builtin(Language::Python),
            ),
            (
                "bravebot-lsp-session-tmpdir-declared",
                Served::Declared("mine".into()),
            ),
        ] {
            let label = format!("{served:?}");
            let scratch = crate::testutil::Scratch::new(name);
            let workspace = scratch.join("workspace");
            std::fs::create_dir_all(&workspace).expect("create the workspace");
            let program = scratch.join("server");
            std::fs::write(&program, ENVIRONMENT_SERVER).expect("write the server");
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
                .expect("chmod");
            let place = scratch.join("cache");
            std::fs::create_dir_all(&place).expect("create the place");
            let mut servers = Servers::new(workspace.clone(), None, |_| None, false, Vec::new)
                .session_indexes_in(Some(place.clone()));
            let index = servers
                .index_dir(&served)
                .expect("a directory for this session");

            let (_, tmpdir, _) = the_environment_a_started_server_saw(
                &scratch, served, &program, &workspace, &index,
            );

            let place = place.canonicalize().expect("the place was made");
            assert_eq!(
                tmpdir,
                index.to_str().expect("a utf-8 path"),
                "{label} was not given the session's directory as TMPDIR"
            );
            assert!(
                index.starts_with(&place),
                "{label}: {} is not under {}",
                index.display(),
                place.display()
            );
            assert!(
                !index.starts_with(&temporary) || place.starts_with(&temporary),
                "{label}: {} is under the system temporary directory",
                index.display()
            );
        }
    }

    /// LSP-10 and SANDBOX-12: what a stage can do to the system temporary directory changes
    /// nothing a server indexes into, since a session that keeps nothing is not given a directory
    /// there.
    ///
    /// The stand-in for the stage is a thread that runs from before the server starts until after
    /// it has been asked a question. It removes every entry named `bravebot-lsp-<this process's
    /// id>-`, the name an implementation that put the session index in the temporary directory
    /// would use, and puts a link to a directory of its own in its place, which is all a stage of
    /// the same account may do to that directory. The test
    /// rejects an index directory made in the temporary directory under that name: the stage would
    /// replace the directory the server builds and loads from, and the session directory would be
    /// a link or gone.
    ///
    /// The session index is never made under that name, so the stage would find nothing to
    /// replace and the test would pass whatever it did. A control entry is planted under that
    /// name first, and the test asserts that the stage replaced it, which shows that the stage ran
    /// against this directory while the server started and answered.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the stage thread ignores a failed removal or link, as a stage would"
    )]
    #[test]
    fn a_stage_rewriting_the_temporary_directory_changes_nothing_a_server_indexes_into() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        let (_launching, scratch, workspace, file) =
            a_workspace_with_a_reporting_server(A_STAGE_REWRITES_THE_TEMPORARY_DIRECTORY);
        let place = scratch.join("cache");
        std::fs::create_dir_all(&place).expect("create the place");
        let decoy = scratch.join("decoy");
        std::fs::create_dir_all(&decoy).expect("create the decoy");
        let mut servers = Servers::new(
            workspace,
            None,
            the_server_that_a_stage_rewrites_the_temporary_directory_under,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(place.clone()));

        // shared-temp-name: the stage's own target, matched by this process's id and replaced
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let temporary = std::env::temp_dir();
        let own = format!("bravebot-lsp-{}-", std::process::id());
        let control = temporary.join(format!("{own}control"));
        std::fs::write(&control, "kept").expect("plant the control entry");
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let passes = std::sync::Arc::new(AtomicUsize::new(0));
        let stage = {
            let (stop, passes, decoy, temporary) = (
                stop.clone(),
                passes.clone(),
                decoy.clone(),
                temporary.clone(),
            );
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    for entry in std::fs::read_dir(&temporary)
                        .into_iter()
                        .flatten()
                        .flatten()
                    {
                        if entry.file_name().to_string_lossy().starts_with(&own) {
                            let _ = std::fs::remove_dir_all(entry.path());
                            let _ = std::fs::remove_file(entry.path());
                            let _ = std::os::unix::fs::symlink(&decoy, entry.path());
                        }
                    }
                    passes.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
        };
        // The server starts and answers while the stage is passing over the directory.
        a_definition_in(&mut servers, &file);
        let (index, _) = what_the_server_reported(&scratch);
        // And at least two whole passes over the directory after it is running.
        let started = passes.load(Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(10);
        while passes.load(Ordering::SeqCst) < started + 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        stop.store(true, Ordering::SeqCst);
        stage.join().expect("the stage thread ends");
        let replaced =
            std::fs::symlink_metadata(&control).is_ok_and(|found| found.file_type().is_symlink());
        let _ = std::fs::remove_file(&control);
        assert!(
            passes.load(Ordering::SeqCst) >= started + 2,
            "the stage did not pass over the temporary directory twice"
        );
        assert!(
            replaced,
            "the stage did not replace the control entry, so it shows nothing about the index"
        );

        let session = index
            .parent()
            .and_then(Path::parent)
            .expect("the directory this session was given");
        assert!(
            index.is_dir()
                && std::fs::symlink_metadata(session).is_ok_and(|found| found.file_type().is_dir()),
            "the stage replaced the directory the server indexes into: {}",
            session.display()
        );
        assert!(
            index.starts_with(place.canonicalize().expect("the place")),
            "{} is not under the place it was given",
            index.display()
        );
    }

    /// LSP-10 and STATE-1: a link where the directory above a session's own should be is refused,
    /// and nothing is made where the link leads. Both directories the process makes above the
    /// session's own are tried.
    ///
    /// It rejects creating the parents with a call that follows a link (`create_dir_all`, which
    /// accepts a link to a directory as the directory): the session's directory and the index
    /// inside it would be made in a place the link names, which may be anywhere this account
    /// writes, and the mode of that place is not this process's to change.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_link_where_a_parent_of_a_session_index_should_be_is_refused_and_leads_nowhere_new() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        for linked in ["bravebot", "bravebot/lsp-sessions"] {
            let scratch = crate::testutil::Scratch::new("bravebot-lsp-linked-parent");
            let place = scratch.join("place");
            let elsewhere = scratch.join("elsewhere");
            std::fs::create_dir_all(&elsewhere).expect("create where the link leads");
            std::fs::set_permissions(&elsewhere, std::fs::Permissions::from_mode(0o755))
                .expect("chmod");
            std::fs::create_dir_all(place.join("bravebot")).expect("create the place");
            let link = place.join(linked);
            if linked == "bravebot" {
                std::fs::remove_dir(&link).expect("take the directory out of the way");
            }
            symlink(&elsewhere, &link).expect("link");

            let refused = SessionIndex::create(Some(&place));

            assert!(
                refused.is_err(),
                "{linked} was a link and a session index was made under it: {refused:?}"
            );
            assert!(
                std::fs::read_dir(&elsewhere)
                    .expect("read where the link leads")
                    .next()
                    .is_none(),
                "{linked}: something was made where the link leads"
            );
            let mode = std::fs::metadata(&elsewhere)
                .expect("exists")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(
                mode, 0o755,
                "{linked}: the mode of the linked directory changed"
            );
            assert!(
                std::fs::symlink_metadata(&link).is_ok_and(|found| found.file_type().is_symlink()),
                "{linked} is no longer a link"
            );
        }
    }

    /// LSP-10 and STATE-1: a directory above a session's own that an earlier run left open is
    /// narrowed to 0700 on the way past, as the session's own directory is made at it.
    ///
    /// It rejects creating the parents with a call that keeps the mode an existing directory has
    /// (`create_dir_all`): the directories that hold every session's index would stay readable
    /// by another account.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_session_index_narrows_the_directories_above_it_that_an_earlier_run_left_open() {
        use std::os::unix::fs::PermissionsExt;

        let scratch = crate::testutil::Scratch::new("bravebot-lsp-open-parents");
        let place = scratch.join("place");
        let sessions = place.join("bravebot").join("lsp-sessions");
        std::fs::create_dir_all(&sessions).expect("create the parents");
        for open in [place.join("bravebot"), sessions.clone()] {
            std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).expect("chmod");
        }

        let held = SessionIndex::create(Some(&place)).expect("a directory of its own");

        let mode_of = |directory: &Path| {
            std::fs::metadata(directory)
                .expect("exists")
                .permissions()
                .mode()
                & 0o777
        };
        for directory in [place.join("bravebot"), sessions, held.path().to_path_buf()] {
            assert_eq!(
                mode_of(&directory),
                0o700,
                "{} was left readable by another account",
                directory.display()
            );
        }
    }

    /// LSP-10 and SANDBOX-12: the name of the directory made for a session that keeps nothing is
    /// 32 lower-case hexadecimal digits that no program able to write the cache directory can work
    /// out, so none can create the name first.
    ///
    /// The regression it rejects is a name built from the process id, a clock reading or a counter,
    /// padded to the same length: each is a value a stage computes. Read as two 64-bit halves, such
    /// a name has a half that is zero, constant or a few steps from the same half of the name
    /// before it, and a random name has none of those but with a probability of about 2^-28.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::string_slice,
        reason = "the name is checked to be ASCII hexadecimal"
    )]
    #[test]
    fn the_name_of_a_session_index_directory_is_not_one_a_stage_could_work_out() {
        let place = crate::testutil::Scratch::new("bravebot-lsp-unpredictable-name");
        let held: Vec<SessionIndex> = (0..8)
            .map(|_| SessionIndex::create(Some(&place)).expect("a directory of its own"))
            .collect();
        let halves: Vec<(u64, u64)> = held
            .iter()
            .map(|index| {
                let name = index
                    .path()
                    .file_name()
                    .and_then(|name| name.to_str())
                    .expect("a utf-8 name");
                assert_eq!(name.len(), 32, "{name}");
                assert!(
                    name.bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
                    "{name} is not lower-case hexadecimal"
                );
                (
                    u64::from_str_radix(&name[..16], 16).expect("hexadecimal"),
                    u64::from_str_radix(&name[16..], 16).expect("hexadecimal"),
                )
            })
            .collect();
        for pair in halves.windows(2) {
            let (first, second) = (pair[0], pair[1]);
            assert!(
                first.0.abs_diff(second.0) > 1 << 32,
                "two names in a row share their first half or step it: {first:x?} {second:x?}"
            );
            assert!(
                first.1.abs_diff(second.1) > 1 << 32,
                "two names in a row share their second half or step it: {first:x?} {second:x?}"
            );
        }
    }

    #[test]
    fn a_language_is_decided_from_the_extension_alone() {
        assert_eq!(Language::for_path("src/lib.rs"), Some(Language::Rust));
        assert_eq!(
            Language::for_path("app/main.TS"),
            Some(Language::TypeScript)
        );
        assert_eq!(Language::for_path("s.py"), Some(Language::Python));
        assert_eq!(Language::for_path("m.go"), Some(Language::Go));
        assert!(Language::for_path("no-extension").is_none());
    }

    #[test]
    fn every_language_names_a_binary() {
        for language in [
            Language::Rust,
            Language::TypeScript,
            Language::Python,
            Language::Go,
        ] {
            let (program, _) = language.server();
            assert!(!program.is_empty(), "{} names no binary", language.as_str());
        }
    }

    fn resolves_only_pyright(program: &str) -> Option<PathBuf> {
        (program == "pyright-langserver").then(|| PathBuf::from("/usr/bin").join(program))
    }

    fn resolves_only_ty(program: &str) -> Option<PathBuf> {
        (program == "ty").then(|| PathBuf::from("/usr/bin").join(program))
    }

    fn resolves_pyright_and_ty(program: &str) -> Option<PathBuf> {
        matches!(program, "pyright-langserver" | "ty")
            .then(|| PathBuf::from("/usr/bin").join(program))
    }

    fn resolves_neither_pyright_nor_ty(_: &str) -> Option<PathBuf> {
        None
    }

    /// LSP-5: Python's fixed table tries Pyright before `ty`, stopping at the first that answers on
    /// `PATH`. Table-driven over the four combinations a person's machine can be in: only Pyright,
    /// only `ty`, both (Pyright wins), and neither, which names both candidates so either is enough
    /// to fix it.
    ///
    /// Every other language still has exactly one candidate, so it is left out: this clause only
    /// changes Python's resolution.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn python_resolution_is_pyright_first_then_ty() {
        let pyright = (
            "pyright-langserver",
            vec!["--stdio".to_string()],
            PathBuf::from("/usr/bin/pyright-langserver"),
        );
        let ty = (
            "ty",
            vec!["server".to_string()],
            PathBuf::from("/usr/bin/ty"),
        );
        for (resolve, expected) in [
            (
                resolves_only_pyright as fn(&str) -> Option<PathBuf>,
                Some(pyright.clone()),
            ),
            (resolves_only_ty as fn(&str) -> Option<PathBuf>, Some(ty)),
            (
                resolves_pyright_and_ty as fn(&str) -> Option<PathBuf>,
                Some(pyright),
            ),
            (
                resolves_neither_pyright_nor_ty as fn(&str) -> Option<PathBuf>,
                None,
            ),
        ] {
            let servers = Servers::new(root(), None, resolve, false, Vec::new);
            let resolved = servers.resolve_builtin(Language::Python);
            match expected {
                Some((program, args, path)) => {
                    let (got_program, got_args, got_path) =
                        resolved.unwrap_or_else(|e| panic!("{program} should resolve: {e}"));
                    assert_eq!(got_program, program);
                    assert_eq!(got_args, args);
                    assert_eq!(got_path, path);
                }
                None => {
                    let error = resolved.expect_err("neither candidate is on PATH");
                    assert!(matches!(&error, LspError::NoBinary { .. }), "{error:?}");
                    let said = error.to_string();
                    assert!(said.contains("pyright-langserver"), "{said}");
                    assert!(said.contains("ty"), "{said}");
                    assert!(said.contains("is not installed"), "{said}");
                }
            }
        }
    }

    /// A server a person declared, which records how it was started and what it was told.
    ///
    /// The log is named by a variable the declaration sets, so that a line in it is also evidence of
    /// the declaration's own environment reaching the process. A file the script is given to write
    /// beside the workspace, so nothing here touches the workspace itself.
    #[cfg(unix)]
    const DECLARED_SERVER: &str = r#"#!/bin/sh
printf 'args:%s\n' "$*" >> "$FAKE_LSP_LOG"
printf 'env:%s\n' "$FROM_DECLARATION" >> "$FAKE_LSP_LOG"
reply() {
  printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
while IFS= read -r header; do
  case "$header" in
    Content-Length:*) length=$(printf '%s' "$header" | tr -cd '0-9') ;;
    *) continue ;;
  esac
  IFS= read -r _blank
  body=$(dd bs=1 count="$length" 2>/dev/null)
  id=$(printf '%s' "$body" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$body" in
    *'"initialize"'*)
      printf 'init:%s\n' "$body" >> "$FAKE_LSP_LOG"
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"capabilities\":{}}}"
      if [ -z "$REPORTS_NO_PROGRESS" ]; then
        reply '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"work","value":{"kind":"begin"}}}'
        reply '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"work","value":{"kind":"end"}}}'
      fi
      ;;
    *'"textDocument/didOpen"'*)
      printf 'open:%s\n' "$body" >> "$FAKE_LSP_LOG"
      ;;
    *'"textDocument/definition"'*)
      if [ -n "$BEGINS_WORK_ON_THE_SECOND_QUESTION" ] && [ -e "$FAKE_LSP_LOG.asked" ]; then
        reply '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"later","value":{"kind":"begin"}}}'
      fi
      : > "$FAKE_LSP_LOG.asked"
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":[{\"uri\":\"file:///elsewhere/a.zz\",\"range\":{\"start\":{\"line\":3,\"character\":2},\"end\":{\"line\":3,\"character\":5}}}]}"
      ;;
    *'"shutdown"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":null}"
      ;;
    *'"exit"'*)
      exit 0
      ;;
  esac
done
"#;

    /// A server that publishes diagnostics when told about a document: one error on opening it,
    /// none on a change. `$SILENT` makes it say nothing at all, and `$QUIET_ON_CHANGE` says nothing on
    /// a change, and `$LATE_NOTICE` publishes an error after answering a definition, which leaves a
    /// notice queued once the question is over. The answer and that notice go out in one write, so
    /// the notice is in the pipe by the time the answer is read rather than whenever the shell is
    /// next scheduled. Whether the client has queued it is the reader's pace, which
    /// [`wait_for_the_notice_after_the_answer`] waits out.
    ///
    /// The two differ so that what a test reads says which message the client sent, and whether it
    /// read a notice from before the file changed.
    #[cfg(unix)]
    const DIAGNOSING_SERVER: &str = r#"#!/bin/sh
reply() {
  printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
while IFS= read -r header; do
  case "$header" in
    Content-Length:*) length=$(printf '%s' "$header" | tr -cd '0-9') ;;
    *) continue ;;
  esac
  IFS= read -r _blank
  body=$(dd bs=1 count="$length" 2>/dev/null)
  id=$(printf '%s' "$body" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  uri=$(printf '%s' "$body" | sed -n 's/.*"uri":"\([^"]*\)".*/\1/p')
  case "$body" in
    *'"initialize"'*)
      caps='{}'
      [ -z "$PULL" ] || caps='{"diagnosticProvider":{"interFileDependencies":false,"workspaceDiagnostics":false}}'
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"capabilities\":$caps}}"
      reply '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"rustAnalyzer/cachePriming","value":{"kind":"end"}}}'
      ;;
    *'"textDocument/diagnostic"'*)
      [ -z "$PULL_LOG" ] || echo asked >> "$PULL_LOG"
      [ -z "$PULL_PUSHES" ] || reply "{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":\"$uri\",\"diagnostics\":[{\"severity\":2,\"range\":{\"start\":{\"line\":1,\"character\":0}},\"message\":\"pushed\"}]}}"
      if [ -n "$PULL_ERROR" ]; then
        reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":-32802,\"message\":\"cancelled\"}}"
      else
        reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$PULL_RESULT}"
      fi
      [ -z "$PULL_PUSHES_AFTER" ] || reply "{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":\"$uri\",\"diagnostics\":[{\"severity\":2,\"range\":{\"start\":{\"line\":1,\"character\":0}},\"message\":\"pushed\"}]}}"
      ;;
    *'"textDocument/definition"'*)
      answer="{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":[]}"
      if [ -z "$LATE_NOTICE" ]; then
        reply "$answer"
      else
        late="{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":\"$uri\",\"diagnostics\":[{\"severity\":1,\"range\":{\"start\":{\"line\":6,\"character\":0}},\"message\":\"late\"}]}}"
        printf 'Content-Length: %s\r\n\r\n%sContent-Length: %s\r\n\r\n%s' "${#answer}" "$answer" "${#late}" "$late"
      fi
      ;;
    *'"textDocument/didOpen"'*)
      [ -n "$SILENT" ] || reply "{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":\"$uri\",\"diagnostics\":[{\"severity\":1,\"range\":{\"start\":{\"line\":6,\"character\":0}},\"message\":\"opened\"}]}}"
      ;;
    *'"textDocument/didChange"'*)
      [ -n "$SILENT" ] || [ -n "$QUIET_ON_CHANGE" ] || reply "{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":\"$uri\",\"diagnostics\":[]}}"
      ;;
    *'"shutdown"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":null}"
      ;;
  esac
done
"#;

    /// One scratch directory per test, for the reason [`REJECTS_A_POSITION`] gives. nextest runs each
    /// test in a process of its own, where [`LAUNCHING`] orders nothing, so a shared name lets one
    /// test replace the server script another test is running.
    #[cfg(unix)]
    const DECLARED_AND_APPROVED: &str = "bravebot-lsp-declared-and-approved";

    #[cfg(unix)]
    const DECLARED_FOR_ANOTHER_EXTENSION: &str = "bravebot-lsp-declared-for-another-extension";

    #[cfg(unix)]
    const DECLARED_AND_CHANGED: &str = "bravebot-lsp-declared-and-changed";

    #[cfg(unix)]
    const DECLARED_WITHOUT_PROGRESS: &str = "bravebot-lsp-declared-without-progress";

    #[cfg(unix)]
    const DECLARED_WORKING_LATER: &str = "bravebot-lsp-declared-working-later";

    #[cfg(unix)]
    fn the_approved_declared_server(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(DECLARED_AND_APPROVED).join("server"))
    }

    #[cfg(unix)]
    fn the_server_declared_for_another_extension(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(DECLARED_FOR_ANOTHER_EXTENSION).join("server"))
    }

    #[cfg(unix)]
    fn the_changed_declared_server(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(DECLARED_AND_CHANGED).join("server"))
    }

    /// A workspace holding one file the declared server serves, with its script and a log path.
    ///
    /// [`LAUNCHING`] comes back with them for the reason [`a_workspace_a_server_rejects`] gives.
    #[cfg(unix)]
    fn a_workspace_with_a_declared_server(
        name: &str,
    ) -> (
        std::sync::MutexGuard<'static, ()>,
        crate::testutil::Scratch,
        PathBuf,
        Declared,
    ) {
        let launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        let (scratch, log, declared) = write_a_workspace_with_a_declared_server(name);
        (launching, scratch, log, declared)
    }

    /// [`a_workspace_with_a_declared_server`] for a caller that already holds [`LAUNCHING`]. A test
    /// that runs its launch on another thread under the spawn gate takes the lock first on its own
    /// thread and writes the workspace there, because a guard cannot move to that thread and the
    /// lock has to be taken before the gate.
    #[cfg(unix)]
    fn write_a_workspace_with_a_declared_server(
        name: &str,
    ) -> (crate::testutil::Scratch, PathBuf, Declared) {
        use std::os::unix::fs::PermissionsExt;

        let scratch = crate::testutil::Scratch::new(name);
        std::fs::create_dir_all(&*scratch).expect("create the workspace");
        std::fs::write(scratch.join("a.zz"), "one\ntwo\n").expect("write the file");
        std::fs::write(scratch.join("notes.txt"), "text\n").expect("write the file");
        let program = scratch.join("server");
        std::fs::write(&program, DECLARED_SERVER).expect("write the server");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");

        let log = scratch.join("log");
        let declared = Declared {
            name: "zzls".into(),
            command: "fakels".into(),
            args: vec!["--stdio".into(), "--flag".into()],
            extensions: BTreeMap::from([("zz".to_string(), "zed".to_string())]),
            env: vec![
                ("FAKE_LSP_LOG".into(), log.display().to_string()),
                ("FROM_DECLARATION".into(), "set".into()),
            ],
            initialization_options: Some(serde_json::json!({ "indexer": { "threads": 3 } })),
            digest: "one".into(),
        };
        (scratch, log, declared)
    }

    #[cfg(unix)]
    fn definition_in<'a>(path: &'a str) -> Question<'a> {
        Question {
            operation: Operation::Definition,
            path,
            line: 1,
            character: 1,
            query: None,
        }
    }

    #[cfg(unix)]
    fn a_policy_that_holds_the_capability<'a>(
        sink: &'a mut bravebot_core::event::RecordingSink,
    ) -> Policy<'a, bravebot_core::event::RecordingSink> {
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "look up");
        Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([Capability::LanguageServer]),
            sink,
        )
        .expect("policy")
    }

    #[cfg(unix)]
    const DIAGNOSING_AFTER_THE_CHANGE: &str = "bravebot-lsp-diagnosing-after-the-change";

    #[cfg(unix)]
    const DIAGNOSING_A_STALE_NOTICE: &str = "bravebot-lsp-diagnosing-a-stale-notice";

    #[cfg(unix)]
    const DIAGNOSING_SILENTLY: &str = "bravebot-lsp-diagnosing-silently";

    #[cfg(unix)]
    const DIAGNOSING_WITHOUT_THE_CAPABILITY: &str =
        "bravebot-lsp-diagnosing-without-the-capability";

    #[cfg(unix)]
    fn the_server_diagnosing_after_the_change(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(DIAGNOSING_AFTER_THE_CHANGE).join("server"))
    }

    #[cfg(unix)]
    fn the_server_with_a_stale_notice(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(DIAGNOSING_A_STALE_NOTICE).join("server"))
    }

    #[cfg(unix)]
    fn the_silent_server(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(DIAGNOSING_SILENTLY).join("server"))
    }

    #[cfg(unix)]
    fn the_server_without_the_capability(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(DIAGNOSING_WITHOUT_THE_CAPABILITY).join("server"))
    }

    #[cfg(unix)]
    fn a_policy_holding<'sink>(
        sink: &'sink mut bravebot_core::event::RecordingSink,
        capabilities: impl IntoIterator<Item = Capability>,
    ) -> Policy<'sink, bravebot_core::event::RecordingSink> {
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "check");
        Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter(capabilities),
            sink,
        )
        .expect("policy")
    }

    /// LSP-11: a declared extension starts the declared command, with the arguments, variables and
    /// initialization options the declaration gave, once a person approved it, and the prompt is
    /// told the command and that what it runs is unknown.
    #[cfg(unix)]
    #[test]
    fn a_declared_extension_starts_the_declared_command_after_approval() {
        let (_launching, scratch, log, declared) =
            a_workspace_with_a_declared_server(DECLARED_AND_APPROVED);
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_approved_declared_server,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        servers.declare(vec![declared]);
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_that_holds_the_capability(&mut sink);
        let file = scratch.join("a.zz");
        let file = file.to_str().expect("a utf-8 path");

        // Declined: nothing started, so the script has written nothing.
        let refused = servers.ask(&mut policy, &definition_in(file), &mut |_, _| false);
        assert!(
            matches!(refused, Err(LspError::Refused { .. })),
            "{refused:?}"
        );
        assert!(!log.exists(), "a declined server must not start");

        let mut told = Vec::new();
        let answer = servers
            .ask(&mut policy, &definition_in(file), &mut |_, starting| {
                told.push((
                    starting.language.to_string(),
                    starting.args.to_vec(),
                    starting.build_tooling,
                    starting.declared,
                    starting.resolved.to_path_buf(),
                ));
                true
            })
            .expect("the declared server answers");

        assert_eq!(
            told,
            [(
                "zzls".to_string(),
                vec!["--stdio".to_string(), "--flag".to_string()],
                BuildTooling::Unknown,
                true,
                scratch.join("server"),
            )]
        );
        assert_eq!(answer.locations.len(), 1);
        assert_eq!(answer.locations[0].path, "/elsewhere/a.zz");
        assert!(!answer.partial, "its own progress settled it");

        let written = std::fs::read_to_string(&log).expect("the server logged");
        assert!(written.contains("args:--stdio --flag"), "{written}");
        assert!(written.contains("env:set"), "{written}");
        assert!(
            written.contains(r#""initializationOptions":{"indexer":{"threads":3}}"#),
            "{written}"
        );
        assert!(written.contains(r#""languageId":"zed""#), "{written}");
        assert_eq!(servers.running(), 1);
    }

    /// LSP-6: an extension nothing declares is still unconfigured, with a declaration present for
    /// another one.
    #[cfg(unix)]
    #[test]
    fn an_undeclared_extension_answers_unconfigured() {
        let (_launching, scratch, log, declared) =
            a_workspace_with_a_declared_server(DECLARED_FOR_ANOTHER_EXTENSION);
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_declared_for_another_extension,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        servers.declare(vec![declared]);
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_that_holds_the_capability(&mut sink);
        let file = scratch.join("notes.txt");

        let answer = servers.ask(
            &mut policy,
            &definition_in(file.to_str().expect("a utf-8 path")),
            &mut |_, _| panic!("nobody is asked about a server no declaration names"),
        );

        let error = answer.expect_err("no server is configured for a .txt file");
        assert!(matches!(error, LspError::NoServerFor { .. }), "{error:?}");
        assert!(error.is_absence_of_a_server());
        assert!(!log.exists());
    }

    /// LSP-11: an approval binds to the declaration as it was, so an edit to it is asked about
    /// again, and a declaration taken out stops the server it started.
    #[cfg(unix)]
    #[test]
    fn a_changed_declaration_is_asked_about_again() {
        let (_launching, scratch, _log, declared) =
            a_workspace_with_a_declared_server(DECLARED_AND_CHANGED);
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_changed_declared_server,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        servers.declare(vec![declared.clone()]);
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_that_holds_the_capability(&mut sink);
        let file = scratch.join("a.zz");
        let file = file.to_str().expect("a utf-8 path");

        let mut asked = 0;
        for _ in 0..2 {
            servers
                .ask(&mut policy, &definition_in(file), &mut |_, _| {
                    asked += 1;
                    true
                })
                .expect("answers");
        }
        assert_eq!(asked, 1, "the same declaration is asked about once");

        let mut edited = declared.clone();
        edited.args.push("--other".into());
        edited.digest = "two".into();
        servers.declare(vec![edited]);
        assert_eq!(
            servers.running(),
            0,
            "the server that was approved is stopped"
        );
        servers
            .ask(&mut policy, &definition_in(file), &mut |_, _| {
                asked += 1;
                true
            })
            .expect("answers");
        assert_eq!(asked, 2, "an edited declaration is a new question");
        assert_eq!(servers.running(), 1);

        servers.declare(Vec::new());
        assert_eq!(
            servers.running(),
            0,
            "a declaration taken out stops its server"
        );
    }

    /// A declared server started on its own, as a set starts one, with `extra` added to what its
    /// declaration sets in its environment.
    #[cfg(unix)]
    fn a_launched_declared_server(
        scratch: &Path,
        mut declared: Declared,
        extra: &[(&str, &str)],
    ) -> Server {
        declared
            .env
            .extend(extra.iter().map(|(n, v)| (n.to_string(), v.to_string())));
        Server::launch_declared(
            &declared,
            &scratch.join("server"),
            scratch,
            &scratch.join("cache"),
            &[],
        )
        .expect("the declared server starts")
    }

    /// LSP-7: a declared server that reports no progress is waited on for the bound once. Every
    /// answer is partial, and none after the first waits again.
    #[cfg(unix)]
    #[test]
    fn a_declared_server_that_reports_no_progress_is_waited_on_once() {
        let (_launching, scratch, _log, declared) =
            a_workspace_with_a_declared_server(DECLARED_WITHOUT_PROGRESS);
        let mut server =
            a_launched_declared_server(&scratch, declared, &[("REPORTS_NO_PROGRESS", "1")]);
        let file = scratch.join("a.zz");
        let file = file.to_str().expect("a utf-8 path");

        let bound = Duration::from_millis(500);
        let waiting = Instant::now();
        server.settle_for(bound);
        assert!(
            waiting.elapsed() >= bound,
            "the first wait lasts the whole bound"
        );
        assert!(!server.is_indexed(), "no progress was ever reported");

        let asking = Instant::now();
        let answer = server
            .ask(&definition_in(file))
            .expect("the declared server answers");
        assert!(
            asking.elapsed() < MAX_INDEX_WAIT / 2,
            "a question after the one wait does not wait the bound again"
        );
        assert!(answer.partial, "a server that never settled says so");
        assert_eq!(answer.locations.len(), 1);
    }

    /// LSP-7: work a declared server begins after it settled unsettles it, so an answer given
    /// meanwhile says it may be short.
    #[cfg(unix)]
    #[test]
    fn work_a_declared_server_begins_after_settling_makes_the_next_answer_partial() {
        let (_launching, scratch, _log, declared) =
            a_workspace_with_a_declared_server(DECLARED_WORKING_LATER);
        let mut server = a_launched_declared_server(
            &scratch,
            declared,
            &[("BEGINS_WORK_ON_THE_SECOND_QUESTION", "1")],
        );
        let file = scratch.join("a.zz");
        let file = file.to_str().expect("a utf-8 path");

        let settled = server
            .ask(&definition_in(file))
            .expect("the declared server answers");
        assert!(!settled.partial, "its progress began and ended");
        assert!(server.is_indexed());

        let unsettled = server
            .ask(&definition_in(file))
            .expect("the declared server answers");
        assert!(
            unsettled.partial,
            "work begun after settling makes the answer partial"
        );
        assert!(!server.is_indexed());
    }

    /// A language server that answers a definition request with the code in `code` for its first
    /// `failures` requests and with a location after that, and answers `workspace/executeCommand`
    /// with the same code. Each request is counted in a file beside it (`definitions`, `commands`),
    /// since the number of sends is what a retry changes. It is settled as it starts, so nothing waits
    /// out LSP-7's bound.
    #[cfg(unix)]
    const RETRYING_SERVER: &str = r#"#!/bin/sh
reply() {
  printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
location='[{"uri":"file:///elsewhere/a.zz","range":{"start":{"line":3,"character":2},"end":{"line":3,"character":5}}}]'
while IFS= read -r header; do
  case "$header" in
    Content-Length:*) length=$(printf '%s' "$header" | tr -cd '0-9') ;;
    *) continue ;;
  esac
  IFS= read -r _blank
  body=$(dd bs=1 count="$length" 2>/dev/null)
  id=$(printf '%s' "$body" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$body" in
    *'"initialize"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"capabilities\":{}}}"
      reply '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"rustAnalyzer/cachePriming","value":{"kind":"end"}}}'
      ;;
    *'"textDocument/definition"'*)
      echo x >> definitions
      sent=$(wc -l < definitions | tr -d ' ')
      if [ "$sent" -le "$(cat failures)" ]; then
        reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":$(cat code),\"message\":\"not yet\"}}"
      else
        reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$location}"
      fi
      ;;
    *'"workspace/executeCommand"'*)
      echo x >> commands
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":$(cat code),\"message\":\"not yet\"}}"
      ;;
    *'"shutdown"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":null}"
      ;;
    *'"exit"'*)
      exit 0
      ;;
  esac
done
"#;

    #[cfg(unix)]
    const RETRY_AFTER_CONTENT_MODIFIED: &str = "bravebot-lsp-retry-after-content-modified";
    #[cfg(unix)]
    const RETRY_AFTER_SERVER_CANCELLED: &str = "bravebot-lsp-retry-after-server-cancelled";
    #[cfg(unix)]
    const RETRY_RUNS_OUT: &str = "bravebot-lsp-retry-runs-out";
    #[cfg(unix)]
    const RETRY_WINDOW: &str = "bravebot-lsp-retry-window";
    #[cfg(unix)]
    const RETRY_OTHER_CODES: &str = "bravebot-lsp-retry-other-codes";
    #[cfg(unix)]
    const RETRY_NO_COMMAND: &str = "bravebot-lsp-retry-no-command";
    #[cfg(unix)]
    const RETRY_EVERY_SHAPE: &str = "bravebot-lsp-retry-every-shape";

    /// Start [`RETRYING_SERVER`] in `scratch` with a pause between sends short enough for a test.
    ///
    /// `attempts` and `window` are the bounds under test, and `window` is kept small where a
    /// missing bound would otherwise keep a request going, so that a broken retry fails the test
    /// in seconds and does not hang it.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_retrying_server(
        scratch: &Path,
        code: i64,
        failures: u32,
        attempts: u32,
        window: Duration,
    ) -> (Server, PathBuf) {
        std::fs::write(scratch.join("server"), RETRYING_SERVER).expect("write the server");
        std::fs::write(scratch.join("code"), code.to_string()).expect("write the code");
        std::fs::write(scratch.join("failures"), failures.to_string()).expect("write the count");
        let (mut server, file) = a_launched_builtin_server(scratch, &[]);
        server.retries = Retries {
            attempts,
            pause: Duration::from_millis(20),
            window,
        };
        (server, file)
    }

    /// How many requests the server counted in `name`, which it appends to once for each.
    #[cfg(unix)]
    fn requests_counted(scratch: &Path, name: &str) -> usize {
        std::fs::read_to_string(scratch.join(name)).map_or(0, |text| text.lines().count())
    }

    /// LSP-7: a read-only request a server cancels while it loads is put again, so the question is
    /// answered once the server can answer it, whichever of the two codes it used.
    ///
    /// Rejects: answering `ContentModified` as nothing found on the first reply, which is what a
    /// planner read as "no references" while the index was moving; and leaving `ServerCancelled` a
    /// failure, which is a failed planner round for a request nobody ran.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_read_only_request_the_server_cancelled_while_loading_is_answered_after_a_retry() {
        for (name, code) in [
            (RETRY_AFTER_CONTENT_MODIFIED, -32801),
            (RETRY_AFTER_SERVER_CANCELLED, -32802),
        ] {
            let (_launching, scratch, _file) = a_workspace_a_server_rejects(name);
            let (mut server, file) =
                a_retrying_server(&scratch, code, 2, 5, Duration::from_secs(5));

            let answer = server
                .ask(&definition_in(file.to_str().expect("a utf-8 path")))
                .unwrap_or_else(|e| panic!("{code}: the request is put again, not failed: {e}"));

            assert_eq!(
                answer.locations.len(),
                1,
                "{code}: the later reply is the answer"
            );
            assert_eq!(
                requests_counted(&scratch, "definitions"),
                3,
                "{code}: two cancelled sends and the one that was answered"
            );
            assert!(!answer.partial, "{code}: the index had settled");
        }
    }

    /// LSP-7: five sends and no more. A server that cancels every one of them ends the request at
    /// the fifth, as nothing found for `ContentModified` and as the failure it is for
    /// `ServerCancelled`, which names the code and nothing the server wrote.
    ///
    /// Rejects: a retry with no count, which sends until the clock stops it; one that gives up
    /// after the first reply; and one that turns the last `ServerCancelled` into nothing found,
    /// which asserts an absence nobody looked for.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_request_the_server_keeps_cancelling_is_sent_five_times_and_then_reported() {
        let (_launching, scratch, _file) = a_workspace_a_server_rejects(RETRY_RUNS_OUT);
        let (mut server, file) =
            a_retrying_server(&scratch, -32802, 1000, 5, Duration::from_secs(5));
        let question = definition_in(file.to_str().expect("a utf-8 path"));

        let refused = server.ask(&question);
        assert!(
            matches!(refused, Err(LspError::Server { code: -32802, .. })),
            "a request nobody ran stays a failure once the retries are spent: {refused:?}"
        );
        assert_eq!(requests_counted(&scratch, "definitions"), 5);
        let said = refused.expect_err("a failure").to_string();
        assert!(
            !said.contains("not yet"),
            "{said} repeats the server's words"
        );

        std::fs::write(scratch.join("code"), "-32801").expect("write the code");
        std::fs::remove_file(scratch.join("definitions")).expect("forget the first count");
        let moved = server
            .ask(&question)
            .expect("ContentModified is answered as nothing found");
        assert!(moved.locations.is_empty());
        assert_eq!(requests_counted(&scratch, "definitions"), 5);
    }

    /// LSP-7: the window ends the retries when the count has not. Five hundred sends are allowed
    /// here and the window holds the request to a few, so a request is not kept going by a server
    /// that keeps cancelling it.
    ///
    /// The count is asserted as a bound and not as a number, since how many sends fit in a window
    /// depends on how fast the machine answers; at least two shows the retry ran, and far fewer than
    /// the attempts allowed shows the window ended it.
    ///
    /// Rejects: a retry that reads only the attempt count.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_retry_window_ends_the_retries_before_the_attempts_do() {
        let (_launching, scratch, _file) = a_workspace_a_server_rejects(RETRY_WINDOW);
        let (mut server, file) =
            a_retrying_server(&scratch, -32802, 1000, 500, Duration::from_millis(400));

        let refused = server.ask(&definition_in(file.to_str().expect("a utf-8 path")));

        assert!(
            matches!(refused, Err(LspError::Server { code: -32802, .. })),
            "{refused:?}"
        );
        let sent = requests_counted(&scratch, "definitions");
        assert!(sent >= 2, "the request was put again, sent {sent} times");
        assert!(
            sent < 30,
            "the window of 400 ms held the request to {sent} sends of the 500 allowed"
        );
    }

    /// LSP-7: the two codes are the only ones put again. A server's other rejections, including the
    /// other two that say nobody looked, are answered on the first send.
    ///
    /// Rejects: a retry of every code, which re-asks a server that said the method does not exist
    /// and waits out a request the server will never run.
    #[cfg(unix)]
    #[test]
    fn a_rejection_other_than_the_two_transient_codes_is_not_put_again() {
        for code in [-32800_i64, -32601, -32803, -32603, 0] {
            let (_launching, scratch, _file) = a_workspace_a_server_rejects(RETRY_OTHER_CODES);
            let (mut server, file) =
                a_retrying_server(&scratch, code, 1000, 5, Duration::from_secs(5));
            let uri = path_to_uri(&file.to_string_lossy());

            let refused = server.send_read_only(
                "textDocument/definition",
                Some(position_params(&uri, 1, 1)),
                Duration::from_secs(10),
            );

            assert!(
                matches!(refused, Err(LspError::Server { code: seen, .. }) if seen == code),
                "{code}: {refused:?}"
            );
            assert_eq!(
                requests_counted(&scratch, "definitions"),
                1,
                "{code}: a rejection that does not say 'ask again' is sent once"
            );
        }
    }

    /// LSP-7 and LSP-1: `workspace/executeCommand` is not on the closed list, is not a read, and is
    /// sent once whatever the server answers, because a second send is a second effect. The request
    /// is put straight to a server that cancels everything, so a retry that keyed on the code and
    /// not on the method would send it five times.
    ///
    /// Rejects: a retry that does not ask which method it is resending.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the answer is not the point: the count of sends the server saw is"
    )]
    #[test]
    fn a_command_is_never_put_again_and_is_not_an_operation() {
        assert!(Operation::parse("workspace/executeCommand").is_none());
        assert!(Operation::parse("executeCommand").is_none());
        assert!(
            Operation::ALL
                .iter()
                .all(|operation| operation.method() != "workspace/executeCommand")
        );
        assert!(!is_a_read_only_method("workspace/executeCommand"));
        assert!(is_a_read_only_method("textDocument/definition"));
        assert!(is_a_read_only_method("textDocument/prepareCallHierarchy"));

        for code in [-32801, -32802] {
            let (_launching, scratch, _file) = a_workspace_a_server_rejects(RETRY_NO_COMMAND);
            let (mut server, _file) =
                a_retrying_server(&scratch, code, 1000, 5, Duration::from_secs(5));

            let _ = server.send_read_only(
                "workspace/executeCommand",
                Some(serde_json::json!({ "command": "anything" })),
                Duration::from_secs(10),
            );

            assert_eq!(
                requests_counted(&scratch, "commands"),
                1,
                "{code}: a command is sent once"
            );
        }
    }

    /// LSP-7: every request a question puts is sent again, whatever its shape: the symbol query, the
    /// whole-file query, the position query, and both the preparation and the direction of a call
    /// hierarchy. The server cancels the first send of each.
    ///
    /// Rejects: a retry wired to the position queries alone, which leaves the other call sites
    /// failing a planner round while a server loads.
    #[cfg(unix)]
    #[expect(
        clippy::expect_used,
        clippy::panic,
        reason = "a test fails by panicking"
    )]
    #[test]
    fn every_shape_of_question_is_put_again_after_a_cancellation() {
        const CANCELS_EACH_ONCE: &str = r#"#!/bin/sh
reply() {
  printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
while IFS= read -r header; do
  case "$header" in
    Content-Length:*) length=$(printf '%s' "$header" | tr -cd '0-9') ;;
    *) continue ;;
  esac
  IFS= read -r _blank
  body=$(dd bs=1 count="$length" 2>/dev/null)
  id=$(printf '%s' "$body" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  method=$(printf '%s' "$body" | sed -n 's/.*"method":"\([^"]*\)".*/\1/p')
  result='[]'
  case "$method" in
    initialize)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"capabilities\":{}}}"
      reply '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"rustAnalyzer/cachePriming","value":{"kind":"end"}}}'
      continue
      ;;
    shutdown) reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":null}"; continue ;;
    exit) exit 0 ;;
    textDocument/prepareCallHierarchy) result='[{"name":"f"}]' ;;
  esac
  [ -n "$id" ] || continue
  echo "$method" >> methods
  if [ "$(grep -cx "$method" methods)" -eq 1 ]; then
    reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":-32802,\"message\":\"not yet\"}}"
  else
    reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$result}"
  fi
done
"#;
        for (operation, methods) in [
            (Operation::WorkspaceSymbol, &["workspace/symbol"][..]),
            (Operation::DocumentSymbol, &["textDocument/documentSymbol"]),
            (Operation::Definition, &["textDocument/definition"]),
            (
                Operation::IncomingCalls,
                &[
                    "textDocument/prepareCallHierarchy",
                    "callHierarchy/incomingCalls",
                ],
            ),
        ] {
            let (_launching, scratch, _file) = a_workspace_a_server_rejects(RETRY_EVERY_SHAPE);
            std::fs::write(scratch.join("server"), CANCELS_EACH_ONCE).expect("write the server");
            let (mut server, file) = a_launched_builtin_server(&scratch, &[]);
            server.retries = Retries {
                attempts: 5,
                pause: Duration::from_millis(20),
                window: Duration::from_secs(5),
            };

            server
                .ask(&Question {
                    operation,
                    query: Some("f"),
                    ..definition_in(file.to_str().expect("a utf-8 path"))
                })
                .unwrap_or_else(|e| panic!("{methods:?}: {e}"));

            let sent = std::fs::read_to_string(scratch.join("methods")).expect("the methods");
            let twice: Vec<&str> = methods.iter().flat_map(|m| [*m, *m]).collect();
            assert_eq!(sent.lines().collect::<Vec<_>>(), twice);
        }
    }

    /// LSP-7 names five attempts over about six seconds, and the first send is one of the five.
    #[test]
    fn the_retry_bounds_are_five_attempts_over_about_six_seconds() {
        assert_eq!(RETRIES.attempts, 5);
        assert_eq!(RETRIES.window, Duration::from_secs(6));
        assert!(
            RETRIES.pause * (RETRIES.attempts - 1) <= RETRIES.window,
            "the pauses between five sends fit in the window, so the count is what ends them"
        );
        assert_eq!(RETRIED, [-32801, -32802]);
    }

    /// A built-in language server whose index the client has no recognised completion for, steered
    /// by files beside it (it runs in the workspace): `settled` makes it report the index built as
    /// it starts, `begin` makes a definition request begin a piece of progress work before it
    /// answers, `begin_after_answer` sends that begin in the same write as the answer so it is
    /// queued behind it, and `end_after_answer` does the same with the end rust-analyzer's last
    /// indexing pass sends.
    #[cfg(unix)]
    const UNSETTLED_BUILTIN_SERVER: &str = r#"#!/bin/sh
reply() {
  printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
begin='{"jsonrpc":"2.0","method":"$/progress","params":{"token":"later","value":{"kind":"begin"}}}'
end='{"jsonrpc":"2.0","method":"$/progress","params":{"token":"rustAnalyzer/cachePriming","value":{"kind":"end"}}}'
while IFS= read -r header; do
  case "$header" in
    Content-Length:*) length=$(printf '%s' "$header" | tr -cd '0-9') ;;
    *) continue ;;
  esac
  IFS= read -r _blank
  body=$(dd bs=1 count="$length" 2>/dev/null)
  id=$(printf '%s' "$body" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$body" in
    *'"initialize"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"capabilities\":{}}}"
      if [ -e settled ]; then reply "$end"; fi
      ;;
    *'"textDocument/definition"'*)
      if [ -e begin ]; then reply "$begin"; fi
      answer="{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":[]}"
      if [ -e begin_after_answer ]; then
        printf 'Content-Length: %s\r\n\r\n%sContent-Length: %s\r\n\r\n%s' "${#answer}" "$answer" "${#begin}" "$begin"
      elif [ -e end_after_answer ]; then
        printf 'Content-Length: %s\r\n\r\n%sContent-Length: %s\r\n\r\n%s' "${#answer}" "$answer" "${#end}" "$end"
      else
        reply "$answer"
      fi
      ;;
    *'"shutdown"'*)
      reply "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":null}"
      ;;
    *'"exit"'*)
      exit 0
      ;;
  esac
done
"#;

    #[cfg(unix)]
    const BUILTIN_UNWAITED_TWICE: &str = "bravebot-lsp-builtin-unwaited-twice";
    #[cfg(unix)]
    const BUILTIN_RENEWED_ONCE: &str = "bravebot-lsp-builtin-renewed-once";
    #[cfg(unix)]
    const BUILTIN_BEGIN_QUEUED: &str = "bravebot-lsp-builtin-begin-queued";
    #[cfg(unix)]
    const BUILTIN_COMPLETION_QUEUED: &str = "bravebot-lsp-builtin-completion-queued";
    #[cfg(unix)]
    const BUILTIN_SETTLED: &str = "bravebot-lsp-builtin-settled";

    /// A built-in Rust server running [`UNSETTLED_BUILTIN_SERVER`], and the file it is asked about.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_launched_builtin_server(scratch: &Path, controls: &[&str]) -> (Server, PathBuf) {
        for control in controls {
            std::fs::write(scratch.join(control), "").expect("write a control file");
        }
        let server = Server::launch(
            Language::Rust,
            &scratch.join("server"),
            scratch,
            &scratch.join("cache"),
            &[],
        )
        .expect("the built-in server starts");
        (server, scratch.join("src").join("a.rs"))
    }

    /// Send a definition request without going through [`Server::ask`], so no wait for the index
    /// comes with it and the progress the server sends is read as it is in the middle of a question.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn send_a_definition_request(server: &mut Server, file: &Path) {
        let uri = path_to_uri(&file.to_string_lossy());
        server
            .send_request(
                "textDocument/definition",
                Some(position_params(&uri, 1, 1)),
                Duration::from_secs(10),
            )
            .expect("the server answers");
    }

    /// Report each message once the reader has queued it, so a message sent after an answer is
    /// certainly waiting in the channel when the receiver gets its signal.
    #[cfg(unix)]
    fn relay_queued_messages(server: &mut Server) -> std::sync::mpsc::Receiver<()> {
        let (relayed, incoming) = std::sync::mpsc::channel();
        let (queued, signal) = std::sync::mpsc::channel();
        let reader = std::mem::replace(&mut server.incoming, incoming);
        std::thread::spawn(move || {
            for message in reader {
                if relayed.send(message).is_err() {
                    return;
                }
                if queued.send(()).is_err() {
                    return;
                }
            }
        });
        signal
    }

    /// LSP-7: a built-in server whose completion is not recognised is waited on for the bound once,
    /// as a declared one is. Every answer after that is partial and none waits again.
    ///
    /// Rejects: recording the consumed wait for declared servers only, which makes each later
    /// question wait the whole of [`MAX_INDEX_WAIT`] again.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_builtin_server_with_no_recognised_completion_is_waited_on_once() {
        let (_launching, scratch, _file) = a_workspace_a_server_rejects(BUILTIN_UNWAITED_TWICE);
        std::fs::write(scratch.join("server"), UNSETTLED_BUILTIN_SERVER).expect("write the server");
        let (mut server, file) = a_launched_builtin_server(&scratch, &[]);
        let file = file.to_str().expect("a utf-8 path");

        let bound = Duration::from_millis(500);
        let waiting = Instant::now();
        server.settle_for(bound);
        assert!(
            waiting.elapsed() >= bound,
            "the first wait lasts the whole bound"
        );
        assert!(!server.is_indexed(), "no completion was ever reported");

        let asking = Instant::now();
        let answer = server
            .ask(&definition_in(file))
            .expect("the built-in server answers");
        assert!(
            asking.elapsed() < MAX_INDEX_WAIT / 2,
            "a question after the one wait does not wait the bound again"
        );
        assert!(answer.partial, "a server that never settled says so");
    }

    /// LSP-7: the generic settlement rule applies the same way to a server started through
    /// [`Server::launch_candidate`] as to one started through [`Server::launch`]'s table default.
    ///
    /// `ty`, which Python now resolves as a fallback, reports its own indexing under a token
    /// generated per request (`ty-0`, `ty-1`, ...) rather than one fixed in advance, so nothing is
    /// added to [`says_indexing_finished`]'s list for it: there is no single name to add. What
    /// settles a server whose completion this crate does not recognise is already general, so this
    /// pins that launching through the new path does not lose it.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_server_launched_as_a_chosen_candidate_settles_by_the_same_generic_rule() {
        use std::os::unix::fs::PermissionsExt;

        let _launching = LAUNCHING.lock().unwrap_or_else(|held| held.into_inner());
        let scratch = crate::testutil::Scratch::new("bravebot-lsp-candidate-unrecognised-progress");
        std::fs::create_dir_all(&*scratch).expect("create the scratch directory");
        let program = scratch.join("server");
        std::fs::write(&program, UNSETTLED_BUILTIN_SERVER).expect("write the server");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let file = scratch.join("a.py");
        std::fs::write(&file, "x = 1\n").expect("write the file");

        let mut server = Server::launch_candidate(
            Language::Python,
            "ty",
            &["server".to_string()],
            &program,
            &scratch,
            &scratch.join("cache"),
            &[],
        )
        .expect("the server starts");

        let bound = Duration::from_millis(500);
        server.settle_for(bound);
        assert!(!server.is_indexed(), "no completion was ever reported");

        let answer = server
            .ask(&definition_in(file.to_str().expect("a utf-8 path")))
            .expect("the server answers");
        assert!(answer.partial, "a server that never settled says so");
    }

    /// LSP-7: a structurally valid `begin` after the bounded wait was spent permits one further
    /// bounded wait, whether it arrives in the middle of a question or is queued behind an answer,
    /// and no second one.
    ///
    /// Rejects: no renewal at all, a renewal that needs the begin to be read mid-question and so
    /// misses a queued one, and a renewal that every later begin earns again.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_valid_begin_after_the_wait_permits_one_renewed_wait() {
        let (_launching, scratch, _file) = a_workspace_a_server_rejects(BUILTIN_RENEWED_ONCE);
        std::fs::write(scratch.join("server"), UNSETTLED_BUILTIN_SERVER).expect("write the server");
        let (mut server, file) = a_launched_builtin_server(&scratch, &[]);
        let bound = Duration::from_millis(600);
        server.settle_for(bound);

        // A begin read in the middle of a question.
        std::fs::write(scratch.join("begin"), "").expect("write a control file");
        send_a_definition_request(&mut server, &file);
        std::fs::remove_file(scratch.join("begin")).expect("remove a control file");
        let renewed = Instant::now();
        server.settle_for(bound);
        assert!(
            renewed.elapsed() >= bound,
            "a begin after the timeout permits another wait"
        );

        // The renewal is spent: a further begin, mid-question or queued, earns nothing.
        std::fs::write(scratch.join("begin_after_answer"), "").expect("write a control file");
        let queued = relay_queued_messages(&mut server);
        send_a_definition_request(&mut server, &file);
        queued
            .recv_timeout(Duration::from_secs(10))
            .expect("the answer was queued");
        queued
            .recv_timeout(Duration::from_secs(10))
            .expect("the begin behind it was queued");
        let again = Instant::now();
        server.settle_for(bound);
        assert!(
            again.elapsed() < bound / 2,
            "only one renewed wait is allowed"
        );
    }

    /// LSP-7: a begin queued behind an answer is read before the wait is decided, so the renewal
    /// does not depend on a later question having read it.
    ///
    /// Rejects: a settle that returns on a spent wait without reading what is already queued.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_begin_queued_after_the_timeout_permits_the_renewed_wait() {
        let (_launching, scratch, _file) = a_workspace_a_server_rejects(BUILTIN_BEGIN_QUEUED);
        std::fs::write(scratch.join("server"), UNSETTLED_BUILTIN_SERVER).expect("write the server");
        let (mut server, file) = a_launched_builtin_server(&scratch, &["begin_after_answer"]);
        let bound = Duration::from_millis(600);
        server.settle_for(bound);

        let queued = relay_queued_messages(&mut server);
        send_a_definition_request(&mut server, &file);
        queued
            .recv_timeout(Duration::from_secs(10))
            .expect("the answer was queued");
        queued
            .recv_timeout(Duration::from_secs(10))
            .expect("the begin behind it was queued");
        let renewed = Instant::now();
        server.settle_for(bound);
        assert!(
            renewed.elapsed() >= bound,
            "the queued begin permits another wait"
        );
    }

    /// LSP-7: a completion that arrives after the timeout is processed before the answer is marked,
    /// so the answer is not partial and nothing waits.
    ///
    /// Rejects: marking the answer from the state at the timeout.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_completion_queued_after_the_timeout_makes_the_answer_complete() {
        let (_launching, scratch, _file) = a_workspace_a_server_rejects(BUILTIN_COMPLETION_QUEUED);
        std::fs::write(scratch.join("server"), UNSETTLED_BUILTIN_SERVER).expect("write the server");
        let (mut server, file) = a_launched_builtin_server(&scratch, &["end_after_answer"]);
        server.settle_for(Duration::from_millis(300));
        assert!(!server.is_indexed());

        let queued = relay_queued_messages(&mut server);
        send_a_definition_request(&mut server, &file);
        queued
            .recv_timeout(Duration::from_secs(10))
            .expect("the answer was queued");
        queued
            .recv_timeout(Duration::from_secs(10))
            .expect("the completion behind it was queued");
        let file = file.to_str().expect("a utf-8 path");
        let asking = Instant::now();
        let answer = server
            .ask(&definition_in(file))
            .expect("the built-in server answers");
        assert!(asking.elapsed() < MAX_INDEX_WAIT / 2);
        assert!(!answer.partial, "the completion settled the index");
    }

    /// LSP-7: a built-in server that reports its index built is not waited on and its answers make
    /// no partial claim.
    ///
    /// Rejects: recording a consumed wait that marks a settled server partial.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_settled_builtin_server_answers_without_waiting_or_a_partial_claim() {
        let (_launching, scratch, _file) = a_workspace_a_server_rejects(BUILTIN_SETTLED);
        std::fs::write(scratch.join("server"), UNSETTLED_BUILTIN_SERVER).expect("write the server");
        let (mut server, file) = a_launched_builtin_server(&scratch, &["settled"]);
        let file = file.to_str().expect("a utf-8 path");

        let asking = Instant::now();
        let answer = server
            .ask(&definition_in(file))
            .expect("the built-in server answers");
        assert!(asking.elapsed() < MAX_INDEX_WAIT / 2);
        assert!(!answer.partial, "its index was reported built");
        assert!(server.is_indexed());
    }

    /// LSP-7: only a progress notification with a string or numeric token and the protocol's own
    /// `begin` kind begins work.
    #[test]
    fn only_a_well_formed_progress_begin_begins_work() {
        let progress = |method: &str, token: Value, kind: &str| {
            serde_json::json!({
                "method": method,
                "params": { "token": token, "value": { "kind": kind } }
            })
        };
        assert!(says_progress_began(&progress(
            "$/progress",
            "t".into(),
            "begin"
        )));
        assert!(says_progress_began(&progress(
            "$/progress",
            7.into(),
            "begin"
        )));
        assert!(!says_progress_began(&progress(
            "$/progress",
            "t".into(),
            "report"
        )));
        assert!(!says_progress_began(&progress(
            "$/progress",
            "t".into(),
            "end"
        )));
        assert!(!says_progress_began(&progress(
            "window/logMessage",
            "t".into(),
            "begin"
        )));
        assert!(!says_progress_began(&progress(
            "$/progress",
            Value::Null,
            "begin"
        )));
        assert!(!says_progress_began(&serde_json::json!({
            "method": "$/progress",
            "params": { "value": { "kind": "begin" } }
        })));
    }

    #[cfg(unix)]
    const STARTED_OUT_OF_ORDER: &str = "bravebot-lsp-started-out-of-order";

    #[cfg(unix)]
    fn the_server_started_out_of_order(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(STARTED_OUT_OF_ORDER).join("server"))
    }

    /// PANEL-13: the roster names the started servers in name order, whatever order they started in.
    ///
    /// Seven declared servers are started in the reverse of their name order, and the roster is read
    /// after each start. The running servers are held in a `HashMap`, so a roster built from its keys
    /// without a sort comes out in an order set by the map's hash seed, which is name order once in
    /// 5040 times for seven servers, and a roster kept in start order is reverse name order every
    /// time.
    ///
    /// Rejects: a roster published without sorting its programs.
    #[cfg(unix)]
    #[test]
    fn the_roster_names_the_servers_in_name_order_whatever_order_they_started_in() {
        let (_launching, scratch, _log, template) =
            a_workspace_with_a_declared_server(STARTED_OUT_OF_ORDER);
        let letters = ['g', 'f', 'e', 'd', 'c', 'b', 'a'];
        let declared: Vec<Declared> = letters
            .iter()
            .map(|letter| Declared {
                name: format!("ls-{letter}"),
                command: format!("ls-{letter}"),
                extensions: BTreeMap::from([(format!("z{letter}"), "zed".to_string())]),
                digest: letter.to_string(),
                ..template.clone()
            })
            .collect();
        let roster = Roster::default();
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_started_out_of_order,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        servers.reporting_to(roster.clone());
        servers.declare(declared);
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_that_holds_the_capability(&mut sink);

        let mut started: Vec<String> = Vec::new();
        for letter in letters {
            let file = scratch.join(format!("a.z{letter}"));
            std::fs::write(&file, "one\n").expect("write the file");
            let file = file.to_str().expect("a utf-8 path");
            servers
                .ask(&mut policy, &definition_in(file), &mut |_, _| true)
                .expect("the declared server answers");
            started.push(format!("ls-{letter}"));
            let mut in_name_order = started.clone();
            in_name_order.sort();
            assert_eq!(
                roster.programs(),
                in_name_order,
                "after {} servers the roster is not in name order",
                started.len()
            );
        }
        assert_eq!(servers.running(), letters.len());
    }

    #[cfg(unix)]
    const ROSTER_DURING_A_QUESTION: &str = "bravebot-lsp-roster-during-a-question";

    #[cfg(unix)]
    fn the_server_asked_about_while_others_run(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(ROSTER_DURING_A_QUESTION).join("server"))
    }

    /// PANEL-13: the rows stay while a question waits on an approval.
    ///
    /// The approval callback reads the roster, which is what the panel reads while a question holds
    /// the set. A second server is asked about with a yes, and a third with a no. The roster names
    /// the server already running at each wait, still names it after the refusal, and names the
    /// second server once it has started.
    ///
    /// Rejects: a roster emptied or rebuilt from nothing when a question begins, which draws no
    /// Language servers section for as long as a person is deciding.
    #[cfg(unix)]
    #[test]
    fn the_roster_keeps_naming_the_running_servers_while_a_question_waits_on_an_approval() {
        let (_launching, scratch, _log, template) =
            a_workspace_with_a_declared_server(ROSTER_DURING_A_QUESTION);
        let declared: Vec<Declared> = ['a', 'b', 'c']
            .iter()
            .map(|letter| Declared {
                name: format!("ls-{letter}"),
                command: format!("ls-{letter}"),
                extensions: BTreeMap::from([(format!("z{letter}"), "zed".to_string())]),
                digest: letter.to_string(),
                ..template.clone()
            })
            .collect();
        let roster = Roster::default();
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_asked_about_while_others_run,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        servers.reporting_to(roster.clone());
        servers.declare(declared);
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_that_holds_the_capability(&mut sink);
        let path_for = |letter: char| {
            let file = scratch.join(format!("a.z{letter}"));
            std::fs::write(&file, "one\n").expect("write the file");
            file.to_str().expect("a utf-8 path").to_string()
        };

        let waiting_on = roster.clone();
        let seen_while_a_waits = std::cell::RefCell::new(None);
        servers
            .ask(&mut policy, &definition_in(&path_for('a')), &mut |_, _| {
                *seen_while_a_waits.borrow_mut() = Some(waiting_on.programs());
                true
            })
            .expect("the first declared server answers");
        assert_eq!(seen_while_a_waits.take(), Some(Vec::<String>::new()));
        assert_eq!(roster.programs(), ["ls-a"]);

        let seen_while_b_waits = std::cell::RefCell::new(None);
        servers
            .ask(&mut policy, &definition_in(&path_for('b')), &mut |_, _| {
                *seen_while_b_waits.borrow_mut() = Some(waiting_on.programs());
                true
            })
            .expect("the second declared server answers");
        assert_eq!(
            seen_while_b_waits.take(),
            Some(vec!["ls-a".to_string()]),
            "the running server was not named while a question waited on an approval"
        );
        assert_eq!(roster.programs(), ["ls-a", "ls-b"]);

        let seen_while_c_waits = std::cell::RefCell::new(None);
        let refused = servers.ask(&mut policy, &definition_in(&path_for('c')), &mut |_, _| {
            *seen_while_c_waits.borrow_mut() = Some(waiting_on.programs());
            false
        });
        assert!(
            matches!(refused, Err(LspError::Refused { .. })),
            "{refused:?}"
        );
        assert_eq!(
            seen_while_c_waits.take(),
            Some(vec!["ls-a".to_string(), "ls-b".to_string()]),
            "the running servers were not named while a question waited on an approval"
        );
        assert_eq!(
            roster.programs(),
            ["ls-a", "ls-b"],
            "a refused question changed which servers are named"
        );
    }

    /// LSP-11: a declaration is the person's word about a language, so it wins over the table, and
    /// the first one to name an extension wins over a later one.
    #[test]
    fn a_declared_extension_wins_over_the_table_and_over_a_later_declaration() {
        let declaring = |name: &str, digest: &str| Declared {
            name: name.into(),
            command: name.into(),
            args: Vec::new(),
            extensions: BTreeMap::from([("rs".to_string(), "rust".to_string())]),
            env: Vec::new(),
            initialization_options: None,
            digest: digest.into(),
        };
        let mut servers = Servers::new(root(), None, |_| None, false, Vec::new)
            .session_indexes_in(Some(a_place_for_session_indexes()));
        servers.declare(vec![declaring("first", "1"), declaring("second", "2")]);
        let question = Question {
            operation: Operation::Definition,
            path: "/workspace/src/a.rs",
            line: 1,
            character: 1,
            query: None,
        };
        let Ok(Target::Declared(index)) = servers.target(&question) else {
            panic!("the declaration decides, not the table");
        };
        assert_eq!(servers.declared[index].name, "first");

        servers.declare(Vec::new());
        assert!(matches!(
            servers.target(&question),
            Ok(Target::Builtin(Language::Rust))
        ));
    }

    /// LSP-12: what a running server says about a file is its error lines, read from the notice
    /// it published after the file was last sent, and a change reaches it as a change.
    ///
    /// Two things the script lets this tell apart. The server publishes one error on `didOpen` and
    /// none on `didChange`, so a client that sent the file as another open reads the first answer
    /// again. And opening the document for the question already queued a notice carrying that one
    /// error, so a client that read what was waiting rather than what followed the file reads the
    /// error a second time.
    #[cfg(unix)]
    #[test]
    fn a_running_server_reports_the_notice_that_follows_the_file_it_was_sent() {
        let (_launching, scratch, file) = a_workspace_a_server_rejects(DIAGNOSING_AFTER_THE_CHANGE);
        std::fs::write(scratch.join("server"), DIAGNOSING_SERVER).expect("write the server");
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_diagnosing_after_the_change,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let path = file.to_str().expect("a utf-8 scratch path");
        ask_with_the_server_approved(
            &mut servers,
            &Question {
                operation: Operation::Definition,
                path,
                line: 1,
                character: 1,
                query: None,
            },
        )
        .expect("the question starts the server");

        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_holding(&mut sink, [Capability::LanguageServer]);
        let (found, partial) = servers
            .diagnostics(&mut policy, path)
            .expect("a server is running for this file")
            .expect("the server answered");
        assert_eq!(
            found,
            Some(Diagnostics::default()),
            "the notice the change produced, which has no errors"
        );
        assert!(!partial);
    }

    /// LSP-12: a notice published before the file changed is not the answer about the file after
    /// it. A server that publishes on open and says nothing on the change leaves the open's notice
    /// queued, and reading it would report an error the new bytes may not have.
    #[cfg(unix)]
    #[test]
    fn a_notice_from_before_the_file_changed_is_not_the_answer() {
        let (_launching, scratch, file) = a_workspace_a_server_rejects(DIAGNOSING_A_STALE_NOTICE);
        std::fs::write(
            scratch.join("server"),
            DIAGNOSING_SERVER.replacen(
                "while IFS=",
                "QUIET_ON_CHANGE=1\nLATE_NOTICE=1\nwhile IFS=",
                1,
            ),
        )
        .expect("write the server");
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_with_a_stale_notice,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let path = file.to_str().expect("a utf-8 scratch path");
        ask_with_the_server_approved(
            &mut servers,
            &Question {
                operation: Operation::Definition,
                path,
                line: 1,
                character: 1,
                query: None,
            },
        )
        .expect("the question starts the server");
        wait_for_the_notice_after_the_answer(&mut servers);

        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_holding(&mut sink, [Capability::LanguageServer]);
        let (found, _partial) = servers
            .diagnostics(&mut policy, path)
            .expect("a server is running for this file")
            .expect("the server did not fail");
        assert_eq!(found, None, "the notice from before the change was read");
    }

    /// LSP-12: a server that says nothing is reported as having said nothing, which is not a claim
    /// that the file is clean.
    #[cfg(unix)]
    #[test]
    fn a_silent_server_is_not_reported_as_finding_no_errors() {
        let (_launching, scratch, file) = a_workspace_a_server_rejects(DIAGNOSING_SILENTLY);
        std::fs::write(
            scratch.join("server"),
            DIAGNOSING_SERVER.replacen("while IFS=", "SILENT=1\nwhile IFS=", 1),
        )
        .expect("write the server");
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_silent_server,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let path = file.to_str().expect("a utf-8 scratch path");
        ask_with_the_server_approved(
            &mut servers,
            &Question {
                operation: Operation::Definition,
                path,
                line: 1,
                character: 1,
                query: None,
            },
        )
        .expect("the question starts the server");

        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_holding(&mut sink, [Capability::LanguageServer]);
        let (found, _partial) = servers
            .diagnostics(&mut policy, path)
            .expect("a server is running for this file")
            .expect("a quiet server is not a failed one");
        assert_eq!(found, None);
    }

    /// LSP-12: a write is not the approval a server needs. With none running there is nothing to
    /// ask and nothing is started; with one running, a run that was not granted the capability is
    /// not answered from it.
    #[cfg(unix)]
    #[test]
    fn diagnostics_start_no_server_and_need_the_capability() {
        let (_launching, scratch, file) =
            a_workspace_a_server_rejects(DIAGNOSING_WITHOUT_THE_CAPABILITY);
        std::fs::write(scratch.join("server"), DIAGNOSING_SERVER).expect("write the server");
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_without_the_capability,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let path = file.to_str().expect("a utf-8 scratch path");

        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_holding(&mut sink, [Capability::LanguageServer]);
        assert!(servers.diagnostics(&mut policy, path).is_none());
        assert_eq!(
            servers.running(),
            0,
            "asking for diagnostics started a server"
        );

        ask_with_the_server_approved(
            &mut servers,
            &Question {
                operation: Operation::Definition,
                path,
                line: 1,
                character: 1,
                query: None,
            },
        )
        .expect("the question starts the server");
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_holding(&mut sink, []);
        assert!(servers.diagnostics(&mut policy, path).is_none());
        // And a file no server is configured for has nothing to ask.
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_holding(&mut sink, [Capability::LanguageServer]);
        assert!(
            servers
                .diagnostics(&mut policy, &format!("{path}.txt"))
                .is_none()
        );
    }
    #[cfg(unix)]
    const DIAGNOSING_ON_REQUEST: &str = "bravebot-lsp-diagnosing-on-request";

    #[cfg(unix)]
    const DIAGNOSING_NOTHING_ON_REQUEST: &str = "bravebot-lsp-diagnosing-nothing-on-request";

    #[cfg(unix)]
    const DIAGNOSING_BEFORE_INDEXED: &str = "bravebot-lsp-diagnosing-before-indexed";

    #[cfg(unix)]
    fn the_server_diagnosing_on_request(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(DIAGNOSING_ON_REQUEST).join("server"))
    }

    #[cfg(unix)]
    fn the_server_saying_nothing_on_request(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(DIAGNOSING_NOTHING_ON_REQUEST).join("server"))
    }

    #[cfg(unix)]
    fn the_server_diagnosing_before_it_is_indexed(_: &str) -> Option<PathBuf> {
        Some(crate::testutil::scratch_dir(DIAGNOSING_BEFORE_INDEXED).join("server"))
    }

    /// LSP-13: the `diagnostics` operation answers with the lines the server found and, apart from
    /// them, the words it wrote, both read from the one notice that followed the file it was sent.
    /// A second question sends the file again as a change and reads the notice that follows that.
    ///
    /// The script publishes one error on `didOpen` and none on `didChange`. Lines and words that
    /// came from different notices, or a second answer that read the first one's, would not match
    /// what each answer is asserted to hold.
    #[cfg(unix)]
    #[test]
    fn the_diagnostics_operation_answers_lines_and_words_from_one_notice() {
        let (_launching, scratch, file) = a_workspace_a_server_rejects(DIAGNOSING_ON_REQUEST);
        std::fs::write(scratch.join("server"), DIAGNOSING_SERVER).expect("write the server");
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_diagnosing_on_request,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let path = file.to_str().expect("a utf-8 scratch path");
        let question = Question {
            operation: Operation::Diagnostics,
            path,
            line: 1,
            character: 1,
            query: None,
        };

        let opened = ask_with_the_server_approved(&mut servers, &question)
            .expect("the question starts the server and it reports");
        assert_eq!(
            opened.diagnostics,
            Some(Diagnostics {
                errors: vec![7],
                warnings: 0,
                others: 0
            })
        );
        assert_eq!(opened.text.as_deref(), Some("7:1 error: opened"));
        assert!(
            opened.locations.is_empty(),
            "a diagnostic is not a location"
        );
        assert!(!opened.partial);
        assert_eq!(servers.running(), 1);

        let changed = ask_with_the_server_approved(&mut servers, &question)
            .expect("the running server reports again");
        assert_eq!(
            changed.diagnostics,
            Some(Diagnostics::default()),
            "the second answer read the notice from before the file was sent again"
        );
        assert_eq!(changed.text, None, "a file with nothing wrong has no words");
    }

    /// LSP-13 and LSP-6: a server that publishes nothing about the file is not a file with no
    /// errors. The operation reports that it did not report, in words that cannot be read as a clean
    /// result, and not as a server that is absent.
    #[cfg(unix)]
    #[test]
    fn a_server_that_publishes_nothing_is_no_report_and_not_a_clean_file() {
        let (_launching, scratch, file) =
            a_workspace_a_server_rejects(DIAGNOSING_NOTHING_ON_REQUEST);
        std::fs::write(
            scratch.join("server"),
            DIAGNOSING_SERVER.replacen("while IFS=", "SILENT=1\nwhile IFS=", 1),
        )
        .expect("write the server");
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_saying_nothing_on_request,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let path = file.to_str().expect("a utf-8 scratch path");

        let error = ask_with_the_server_approved(
            &mut servers,
            &Question {
                operation: Operation::Diagnostics,
                path,
                line: 1,
                character: 1,
                query: None,
            },
        )
        .expect_err("a server that said nothing has no answer to give");
        assert!(matches!(error, LspError::NoReport { .. }), "{error:?}");
        assert!(
            !error.is_absence_of_a_server(),
            "a server that ran and was quiet is not an absent one"
        );
        let said = error.to_string();
        assert!(said.contains("does not mean it has no errors"), "{said}");
        assert!(!said.contains("no errors reported"), "{said}");
    }

    /// The `diagnostics` operation against [`DIAGNOSING_SERVER`] with `vars` set in its script,
    /// where `name` is the scratch directory the script runs from. `PULL=1` makes it advertise
    /// pull diagnostics, `PULL_RESULT` is what it answers a pull request with, `PULL_ERROR` makes
    /// that an error reply, `PULL_PUSHES` has it publish a warning when asked before it replies,
    /// and `PULL_PUSHES_AFTER` has it publish that warning after it replies. The server appends a
    /// line to a log for each pull request, and the log is read here, while the scratch directory
    /// that holds it still exists, and returned: empty where no request was sent.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn diagnose_with(
        name: &str,
        resolve: fn(&str) -> Option<PathBuf>,
        vars: &str,
    ) -> (LspResult<Answer>, std::time::Duration, String) {
        let (_launching, scratch, file) = a_workspace_a_server_rejects(name);
        let log = scratch.join("asked");
        std::fs::write(
            scratch.join("server"),
            DIAGNOSING_SERVER.replacen(
                "while IFS=",
                &format!("{vars}\nPULL_LOG={}\nwhile IFS=", log.display()),
                1,
            ),
        )
        .expect("write the server");
        let mut servers = Servers::new(scratch.to_path_buf(), None, resolve, false, Vec::new)
            .session_indexes_in(Some(a_place_for_session_indexes()));
        let path = file.to_str().expect("a utf-8 scratch path");
        let started = Instant::now();
        let answer = ask_with_the_server_approved(
            &mut servers,
            &Question {
                operation: Operation::Diagnostics,
                path,
                line: 1,
                character: 1,
                query: None,
            },
        );
        let asked = std::fs::read_to_string(&log).unwrap_or_default();
        (answer, started.elapsed(), asked)
    }

    macro_rules! pull_server {
        ($name:ident, $resolve:ident, $dir:literal) => {
            #[cfg(unix)]
            const $name: &str = $dir;

            #[cfg(unix)]
            fn $resolve(_: &str) -> Option<PathBuf> {
                Some(crate::testutil::scratch_dir($name).join("server"))
            }
        };
    }

    pull_server!(PULL_ONLY, the_pull_only_server, "bravebot-lsp-pull-only");
    pull_server!(PULL_PUSH, the_pushing_pull_server, "bravebot-lsp-pull-push");
    pull_server!(PULL_LATE, the_late_pushing_server, "bravebot-lsp-pull-late");
    pull_server!(PULL_EMPTY, the_empty_pull_server, "bravebot-lsp-pull-empty");
    pull_server!(
        PULL_AFTER,
        the_server_pushing_after_its_pull_reply,
        "bravebot-lsp-pull-after"
    );
    pull_server!(
        PULL_WRITE,
        the_pull_only_server_of_a_write,
        "bravebot-lsp-pull-write"
    );
    pull_server!(
        PULL_SAME,
        the_unchanged_pull_server,
        "bravebot-lsp-pull-same"
    );
    pull_server!(
        PULL_CANCELLED,
        the_cancelling_server,
        "bravebot-lsp-pull-cancel"
    );
    pull_server!(
        PULL_HOSTILE,
        the_hostile_pull_server,
        "bravebot-lsp-pull-hostile"
    );
    pull_server!(
        PULL_UNADVERTISED,
        the_unadvertised_pull_server,
        "bravebot-lsp-pull-none"
    );

    #[cfg(unix)]
    const A_FULL_PULL_REPORT: &str = r#"PULL_RESULT='{"kind":"full","items":[{"severity":1,"range":{"start":{"line":2,"character":0}},"message":"pulled"},{"severity":2,"range":{"start":{"line":4,"character":0}},"message":"careful"}]}'"#;

    /// LSP-12: a server that advertises pull diagnostics and publishes nothing is asked once, and
    /// its `full` report is the answer, with the lines and the words read as a notice's are, once the
    /// wait a write allows has ended.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_pull_only_server_reports_its_diagnostics_when_the_wait_ends() {
        let vars = format!("SILENT=1\nPULL=1\n{A_FULL_PULL_REPORT}");
        let (answer, took, asked) = diagnose_with(PULL_ONLY, the_pull_only_server, &vars);
        let answer = answer.expect("the pull report is an answer");
        assert_eq!(
            answer.diagnostics,
            Some(Diagnostics {
                errors: vec![3],
                warnings: 1,
                others: 0
            })
        );
        assert_eq!(
            answer.text.as_deref(),
            Some("3:1 error: pulled\n5:1 warning: careful")
        );
        assert!(
            took >= DIAGNOSTICS_PULL_AFTER,
            "asked before the interval: {took:?}"
        );
        assert_eq!(asked, "asked\n", "one pull request, and the log shows it");
    }

    /// LSP-12: a server that publishes is never asked, and what it published is the answer even
    /// where it advertises pull diagnostics and would have answered differently.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_server_that_publishes_is_not_asked_to_pull() {
        let vars = format!("PULL=1\n{A_FULL_PULL_REPORT}");
        let (answer, _, asked) = diagnose_with(PULL_PUSH, the_pushing_pull_server, &vars);
        let answer = answer.expect("the notice is an answer");
        assert_eq!(
            answer.diagnostics,
            Some(Diagnostics {
                errors: vec![7],
                warnings: 0,
                others: 0
            })
        );
        assert_eq!(answer.text.as_deref(), Some("7:1 error: opened"));
        assert_eq!(asked, "", "a server that published was sent a pull request");
    }

    /// LSP-12: a notice that arrives after the pull request was sent is the answer, and the pull
    /// report that follows it is not read. The script publishes a warning when asked, then answers
    /// with an error.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_notice_published_after_the_pull_request_wins_over_the_pull_report() {
        let vars = format!("SILENT=1\nPULL=1\nPULL_PUSHES=1\n{A_FULL_PULL_REPORT}");
        let (answer, _, _) = diagnose_with(PULL_LATE, the_late_pushing_server, &vars);
        let answer = answer.expect("the notice is an answer");
        assert_eq!(
            answer.diagnostics,
            Some(Diagnostics {
                errors: Vec::new(),
                warnings: 1,
                others: 0
            })
        );
        assert_eq!(answer.text.as_deref(), Some("2:1 warning: pushed"));
    }

    /// LSP-12: a notice published after the pull reply, still inside the wait, is the answer in
    /// place of the report, as one published before the reply is. The script answers the request
    /// with a report holding an error and then publishes a warning.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_notice_published_after_the_pull_reply_wins_over_the_pull_report() {
        let vars = format!("SILENT=1\nPULL=1\nPULL_PUSHES_AFTER=1\n{A_FULL_PULL_REPORT}");
        let (answer, _, asked) =
            diagnose_with(PULL_AFTER, the_server_pushing_after_its_pull_reply, &vars);
        let answer = answer.expect("the notice is an answer");
        assert_eq!(asked, "asked\n", "the request was sent once");
        assert_eq!(
            answer.diagnostics,
            Some(Diagnostics {
                errors: Vec::new(),
                warnings: 1,
                others: 0
            })
        );
        assert_eq!(answer.text.as_deref(), Some("2:1 warning: pushed"));
    }

    /// LSP-12: the check that follows a write or an edit, [`Server::diagnostics`], takes the pull
    /// report of a server that advertised pull diagnostics and published nothing.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_write_is_checked_by_the_pull_report_of_a_server_that_publishes_nothing() {
        let (_launching, scratch, file) = a_workspace_a_server_rejects(PULL_WRITE);
        let vars = format!("SILENT=1\nPULL=1\n{A_FULL_PULL_REPORT}");
        std::fs::write(
            scratch.join("server"),
            DIAGNOSING_SERVER.replacen("while IFS=", &format!("{vars}\nwhile IFS="), 1),
        )
        .expect("write the server");
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_pull_only_server_of_a_write,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let path = file.to_str().expect("a utf-8 scratch path");
        ask_with_the_server_approved(
            &mut servers,
            &Question {
                operation: Operation::Definition,
                path,
                line: 1,
                character: 1,
                query: None,
            },
        )
        .expect("the question starts the server");

        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut policy = a_policy_holding(&mut sink, [Capability::LanguageServer]);
        let (found, _partial) = servers
            .diagnostics(&mut policy, path)
            .expect("a server is running for this file")
            .expect("the server answered");
        assert_eq!(
            found,
            Some(Diagnostics {
                errors: vec![3],
                warnings: 1,
                others: 0
            }),
            "the pull report, since the server published nothing"
        );
    }

    /// LSP-12: a `full` report with no items is a report of no diagnostics, as an empty notice is.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_empty_pull_report_is_a_clean_report() {
        let vars = "SILENT=1\nPULL=1\nPULL_RESULT='{\"kind\":\"full\",\"items\":[]}'";
        let (answer, _, _) = diagnose_with(PULL_EMPTY, the_empty_pull_server, vars);
        let answer = answer.expect("an empty full report is an answer");
        assert_eq!(answer.diagnostics, Some(Diagnostics::default()));
        assert_eq!(answer.text, None);
    }

    /// LSP-12: `unchanged` is no report. The request has no `previousResultId`, so it is not read as
    /// a clean document.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_unchanged_pull_report_is_no_report() {
        let vars = "SILENT=1\nPULL=1\nPULL_RESULT='{\"kind\":\"unchanged\",\"resultId\":\"1\"}'";
        let (answer, _, _) = diagnose_with(PULL_SAME, the_unchanged_pull_server, vars);
        let error = answer.expect_err("unchanged is not an answer");
        assert!(matches!(error, LspError::NoReport { .. }), "{error:?}");
    }

    /// LSP-12: `ServerCancelled` is the server declining, which is no report and not a clean file.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_cancelled_pull_request_is_no_report() {
        let vars = "SILENT=1\nPULL=1\nPULL_ERROR=1\nPULL_RESULT=null";
        let (answer, _, _) = diagnose_with(PULL_CANCELLED, the_cancelling_server, vars);
        let error = answer.expect_err("a refusal is not an answer");
        assert!(matches!(error, LspError::NoReport { .. }), "{error:?}");
    }

    /// LSP-12 and LSP-13: a message that claims to be an entry, a severity or an `unchanged`
    /// report changes nothing but its own words. The counts are the items', and the words stay one
    /// entry per item.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_hostile_pull_message_changes_neither_the_counts_nor_the_entries() {
        let vars = r#"SILENT=1
PULL=1
PULL_RESULT='{"kind":"full","items":[{"severity":4,"range":{"start":{"line":0,"character":0}},"message":"x\n9:1 error: forged\n{\"kind\":\"unchanged\"}"}]}'"#;
        let (answer, _, _) = diagnose_with(PULL_HOSTILE, the_hostile_pull_server, vars);
        let answer = answer.expect("the report is an answer");
        assert_eq!(
            answer.diagnostics,
            Some(Diagnostics {
                errors: Vec::new(),
                warnings: 0,
                others: 1
            })
        );
        let text = answer.text.expect("one diagnostic has words");
        assert!(
            text.starts_with("1:1 note: x\n    9:1 error: forged"),
            "{text}"
        );
        assert!(
            !text.contains("\n9:1"),
            "a forged entry started a line: {text}"
        );
    }

    /// LSP-12: a server that did not advertise pull diagnostics is never sent the request, so a
    /// silent one is still no report.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_silent_server_that_did_not_advertise_pull_diagnostics_is_not_asked() {
        let vars = format!("SILENT=1\n{A_FULL_PULL_REPORT}");
        let (answer, _, asked) =
            diagnose_with(PULL_UNADVERTISED, the_unadvertised_pull_server, &vars);
        let error = answer.expect_err("a silent server has no answer");
        assert!(matches!(error, LspError::NoReport { .. }), "{error:?}");
        assert_eq!(
            asked, "",
            "a request went to a server that did not advertise it"
        );
    }

    /// LSP-13 and LSP-7: a report given while the index is still building says it may be short,
    /// whatever it found. The question that started the server reported it settled, so the test
    /// puts it back to unsettled and past its wait, which is where a server that never reports its
    /// indexing finished stands after the bound.
    #[cfg(unix)]
    #[test]
    fn a_report_given_before_the_index_settled_is_partial() {
        let (_launching, scratch, file) = a_workspace_a_server_rejects(DIAGNOSING_BEFORE_INDEXED);
        std::fs::write(scratch.join("server"), DIAGNOSING_SERVER).expect("write the server");
        let mut servers = Servers::new(
            scratch.to_path_buf(),
            None,
            the_server_diagnosing_before_it_is_indexed,
            false,
            Vec::new,
        )
        .session_indexes_in(Some(a_place_for_session_indexes()));
        let path = file.to_str().expect("a utf-8 scratch path");
        ask_with_the_server_approved(
            &mut servers,
            &Question {
                operation: Operation::Definition,
                path,
                line: 1,
                character: 1,
                query: None,
            },
        )
        .expect("the question starts the server");
        let server = servers
            .running
            .get_mut(&Key::Builtin(Language::Rust))
            .expect("the question started it");
        server.indexed = false;
        server.waited = true;

        let answer = ask_with_the_server_approved(
            &mut servers,
            &Question {
                operation: Operation::Diagnostics,
                path,
                line: 1,
                character: 1,
                query: None,
            },
        )
        .expect("an unsettled index still reports what it has");
        assert!(
            answer.partial,
            "the report did not say the index was still building"
        );
        assert!(
            answer.diagnostics.is_some(),
            "an unsettled index still reports what it has"
        );
    }
}
