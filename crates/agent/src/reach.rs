//! Reach a person gave a command, remembered so the next plan for that command asks with it.
//!
//! A grant is a step shape and a reach. The shape is the file the program resolved to and its
//! operation word; the reach is one credential scope of the closed table, or a directory the person
//! named, read by default. It is made by a person typing `/reach`, and by nothing else: no program
//! output, no planner argument and no settings file in a checkout is an input.
//!
//! A grant is for the checkout it was typed in, except a credential scope for a program the scope
//! table already gives that scope to ([`Grant::workspace`]).
//!
//! `docs/specs/sandboxing.md` (SANDBOX-23) decides what a grant means. This module is the record: how
//! a grant is spelled on disk, which are read back, and what the command that makes and removes
//! them does.
//!
//! # One line per change, appended
//!
//! `reach.jsonl` in the state directory is JSON, one object per line, appended for the reasons
//! [`crate::remembered`] gives. A line either allows a grant or revokes one, and the file is read in
//! order, so removing a grant is a line rather than a rewrite. An unreadable line, or one naming a
//! scope this build does not know, is skipped: it grants nothing. So is one that is bound to no
//! checkout where it should be.
//!
//! # A key chosen for an owner
//!
//! The same file holds the ssh key a person chose at a run prompt for the repositories of one owner
//! on one host (SANDBOX-16), in lines of their own shape. Neither kind of line parses as the other,
//! so each reader skips the other's lines, and a build that knows only grants reads the file as it
//! did.
//!
//! # Everything degrades to asking
//!
//! No state directory, an unreadable file or a failed write each mean no grant, and a plan with no
//! grant is the plan a session had before this existed. Nothing here fails a run.

use crate::granted::WrittenPath;
use crate::trusted::Identity;
use bravebot_core::command::Step;
use bravebot_i18n::t;
use bravebot_sandbox::scope::{Address, Scope, judged_directory};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

const FILE: &str = "reach.jsonl";

/// What a grant adds to a step's profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reached {
    /// The rows of a credential scope, as the scope brings them to a step that names it.
    Scope(Scope),
    /// A directory a person named: read, and written where the grant says so.
    Directory(PathBuf),
}

impl Reached {
    /// The reach as a person reads it: the scope's name, or the directory.
    pub fn display(&self) -> String {
        match self {
            Self::Scope(scope) => scope.name().to_string(),
            Self::Directory(path) => path.display().to_string(),
        }
    }
}

/// How long a grant applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lifetime {
    /// The session whose id this is, and a `--resume` of it, which keeps the id.
    Session(String),
    /// Every session, until a person removes it.
    Always,
}

/// How long a person asked a grant to apply, before the session it belongs to is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lasting {
    /// The session that asked, and a `--resume` of it.
    ThisSession,
    /// Every session in the checkout, until a person removes it.
    EverySession,
}

impl Lasting {
    fn of(self, session: &str) -> Lifetime {
        match self {
            Self::ThisSession => Lifetime::Session(session.to_string()),
            Self::EverySession => Lifetime::Always,
        }
    }
}

/// The checkout a grant was typed in: where it is, and which directory was there.
///
/// The identity is what tells the checkout apart from another one made at the same path, as it
/// does for a kept answer to the startup question ([`crate::trusted`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    /// The workspace root, as the session names it.
    pub root: PathBuf,
    /// What the filesystem says about the directory at `root`.
    pub identity: Identity,
}

impl Workspace {
    /// The workspace at `root` as it is now, or `None` where the filesystem cannot tell it from
    /// another directory made at the same path.
    pub fn of(root: &Path) -> Option<Self> {
        Some(Self {
            root: root.to_path_buf(),
            identity: Identity::of(root)?,
        })
    }

    /// Whether this is the directory at `root` now.
    fn is_at(&self, root: &Path) -> bool {
        self.root == root && Identity::of(root) == Some(self.identity)
    }
}

/// Reach attached to every step of one shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    /// The file the program resolved to, never the name a line used.
    pub binary: PathBuf,
    /// The first argument when it is not an option, as [`operation_of`] reads it.
    pub operation: Option<String>,
    /// What is added.
    pub reached: Reached,
    /// Whether a directory is written as well as read. Never set for a scope.
    pub write: bool,
    /// The day a person allowed it, `YYYY-MM-DD`, for the plan to say.
    pub allowed: String,
    /// How long it applies.
    pub lifetime: Lifetime,
    /// The checkout it applies in, or `None` where it applies in every one.
    ///
    /// `None` only for a credential scope of a program the scope table gives that scope to
    /// ([`Grant::is_global`]), such as `gh` for the remote scope, whose configuration directory is
    /// the same in every project. Every other grant, a directory above all, is for the program a
    /// checkout's own files decide the behaviour of (`make`, `npm run`, `sh script.sh`), so an
    /// answer about one checkout's `make check` is not one about the next checkout's.
    pub workspace: Option<Workspace>,
    /// The identity of the directory a person allowed, its creation time and inode as the
    /// checkout's is kept, read where the name was a directory and not a link when the grant was
    /// made, for a [`Reached::Directory`] (SANDBOX-23). `None` for a scope. On Unix the record
    /// holds no directory grant without one ([`Written::into_grant`]), and `/reach` makes none
    /// ([`grants_for`]). Elsewhere a grant with none is not pinned.
    pub identity: Option<Identity>,
}

/// The operation word of an argument vector: its first argument, unless that is an option.
///
/// An option in front of the operation (`git -C dir push`) leaves none, so a grant made for
/// `git push` does not follow it. A step with no operation is covered only when it has no arguments
/// at all ([`Grant::covers`]), and `/reach` makes no grant for one that starts with an option.
pub fn operation_of(args: &[String]) -> Option<String> {
    args.first()
        .filter(|first| !first.starts_with('-'))
        .cloned()
}

/// A step shape as a person reads it: the program's file name, then the operation word.
fn shape_name(binary: &Path, operation: Option<&str>) -> String {
    let name = binary
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| binary.display().to_string());
    match operation {
        Some(operation) => format!("{name} {operation}"),
        None => name,
    }
}

/// The parts of a stage a grant is keyed on.
#[derive(Clone)]
struct Key<'a> {
    binary: PathBuf,
    args: &'a [String],
    assigned: bool,
}

fn key_of(step: &Step) -> Key<'_> {
    let Step {
        program: _,
        resolved,
        started_as: _,
        args,
        matched: _,
        hardened: _,
        environment,
        expansions,
        routes: _,
    } = step;
    Key {
        binary: resolved.clone(),
        args,
        assigned: !environment.is_empty() || !expansions.is_empty(),
    }
}

impl Grant {
    /// Whether a grant of `reached` to `binary` and `operation` is for every checkout.
    ///
    /// Asked of the scope table, which is the one list of the programs a scope belongs to.
    pub fn is_global(binary: &Path, operation: Option<&str>, reached: &Reached) -> bool {
        let Reached::Scope(scope) = reached else {
            return false;
        };
        let args: Vec<String> = operation.map(str::to_string).into_iter().collect();
        Scope::of(binary, &args, &[]) == Some(*scope)
    }

    /// Whether this grant is in force in the workspace at `root`.
    fn applies_in(&self, root: &Path) -> bool {
        self.workspace
            .as_ref()
            .is_none_or(|workspace| workspace.is_at(root))
    }

    /// Whether this grant attaches to `step`.
    ///
    /// A step with an assignment in front of it is covered by none, as it carries no scope: every
    /// program a scope names reads a variable that moves the directory or names a program to run.
    ///
    /// A credential scope for a program the scope table gives that scope to covers only a step
    /// whose whole argument vector the table gives it to as well ([`Scope::of`]). The key is the
    /// program and the operation word, and the arguments after it can name a program to run
    /// (`git push --receive-pack=<file>`) or another configuration file (`kubectl --kubeconfig`),
    /// which a scope the table would refuse is not lent to. A scope for a program the table does
    /// not name (`/reach aws -- make check`) is keyed on the shape alone.
    pub fn covers(&self, step: &Step) -> bool {
        let Step {
            program: _,
            resolved,
            started_as: _,
            args,
            matched: _,
            hardened: _,
            environment,
            expansions,
            routes: _,
        } = step;
        environment.is_empty()
            && expansions.is_empty()
            && *resolved == self.binary
            && match &self.operation {
                Some(operation) => operation_of(args).as_ref() == Some(operation),
                None => args.is_empty(),
            }
            && match &self.reached {
                Reached::Scope(scope)
                    if Self::is_global(&self.binary, self.operation.as_deref(), &self.reached) =>
                {
                    Scope::of(resolved, args, &[]) == Some(*scope)
                }
                _ => true,
            }
    }

    /// The program and operation, as the grant is listed.
    pub fn command(&self) -> String {
        shape_name(&self.binary, self.operation.as_deref())
    }

    /// Whether `other` is the same grant, whatever day it was allowed and whichever directory was
    /// at the name then, so a grant made again for the name replaces the one before it and a
    /// removal takes both.
    fn same_as(&self, other: &Self) -> bool {
        self.binary == other.binary
            && self.operation == other.operation
            && self.reached == other.reached
            && self.write == other.write
            && self.lifetime == other.lifetime
            && self.workspace == other.workspace
    }

    /// The directory to open, judged again against `home` now, or `None` where it is refused. A
    /// link that has since been pointed at `~/.ssh`, or for a write at a persistence location, is
    /// refused here whatever it was when it was allowed, as is a name that now leads to another
    /// directory than the one allowed, by its creation time and inode (SANDBOX-23).
    pub fn directory(&self, home: &Path, state: Option<&Path>) -> Option<PathBuf> {
        match &self.reached {
            Reached::Directory(path) => {
                let judged = judged_directory(path, home, state, self.write)?;
                match self.identity {
                    Some(approved) => {
                        (directory_identity(&judged) == Some(approved)).then_some(judged)
                    }
                    None => Some(judged),
                }
            }
            Reached::Scope(_) => None,
        }
    }

    fn access(&self) -> String {
        match self.write {
            true => t!(reach_access_writes).to_string(),
            false => t!(reach_access_reads).to_string(),
        }
    }

    fn lasting(&self) -> String {
        match (&self.lifetime, &self.workspace) {
            (Lifetime::Session(_), None) => t!(reach_lifetime_session).to_string(),
            (Lifetime::Always, None) => t!(reach_lifetime_always).to_string(),
            (Lifetime::Session(_), Some(workspace)) => t!(
                reach_lifetime_session_in,
                workspace = workspace.root.display().to_string()
            ),
            (Lifetime::Always, Some(workspace)) => t!(
                reach_lifetime_always_in,
                workspace = workspace.root.display().to_string()
            ),
        }
    }
}

/// The identity of the directory at `path`, or `None` where `path` is a link, is not a directory,
/// or is on a filesystem that cannot say when it was made.
pub fn directory_identity(path: &Path) -> Option<Identity> {
    std::fs::symlink_metadata(path)
        .is_ok_and(|found| found.is_dir())
        .then(|| Identity::of(path))
        .flatten()
}

/// Whether this session may add to the record, which is whether it may add to the state directory.
pub fn may_be_added_to() -> bool {
    crate::remembered::may_be_added_to()
}

/// Today's date, UTC, as the grant records it.
pub fn today() -> String {
    crate::preamble::today()
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Action {
    Allow,
    Revoke,
}

/// One line of the record, as it is spelled on disk.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    action: Action,
    binary: String,
    operation: Option<String>,
    scope: Option<String>,
    directory: Option<String>,
    write: bool,
    allowed: String,
    session: Option<String>,
    workspace: Option<WrittenWorkspace>,
    /// The identity of `directory` when it was allowed, on an `allow` line only. An `allow` line
    /// for a directory without one grants nothing. A revoke and a scope carry none and
    /// spell no key, so a binary that predates the field and refuses unknown fields still reads
    /// them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<Identity>,
}

/// The key a person chose at a run prompt for the repositories of one owner on one host, which a
/// `git` stage whose argv names an ssh address of that owner has ssh offer first (SANDBOX-16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenKey {
    /// The host and owner the address named.
    pub address: Address,
    /// The public key file, or `None` where the person chose to leave the key to ssh.
    pub key: Option<PathBuf>,
    /// The day it was chosen, `YYYY-MM-DD`.
    pub allowed: String,
}

impl ChosenKey {
    /// The host and owner as a `git.identities` entry names them.
    pub fn owner(&self) -> String {
        self.address.entry_name()
    }

    /// The key as a person reads it: the file, or the words for ssh's own choice.
    pub fn display(&self) -> String {
        match &self.key {
            Some(key) => key.display().to_string(),
            None => t!(reach_key_default).to_string(),
        }
    }
}

/// One line of the record holding a [`ChosenKey`], as it is spelled on disk.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenKey {
    action: Action,
    /// `<host>/<owner>`, as a `git.identities` entry is named.
    key_for: String,
    key: Option<String>,
    allowed: String,
}

impl WrittenKey {
    /// `None` for a key whose path is not text, which no stage could be told to offer.
    fn of(action: Action, chosen: &ChosenKey) -> Option<Self> {
        Some(Self {
            action,
            key_for: chosen.owner(),
            key: match &chosen.key {
                Some(key) => Some(key.to_str()?.to_string()),
                None => None,
            },
            allowed: chosen.allowed.clone(),
        })
    }

    fn into_chosen(self) -> Option<(Action, ChosenKey)> {
        let address = Address::from_entry_name(&self.key_for)?;
        let key = match self.key {
            Some(key) => {
                let key = PathBuf::from(key);
                key.is_absolute().then_some(())?;
                Some(key)
            }
            None => None,
        };
        Some((
            self.action,
            ChosenKey {
                address,
                key,
                allowed: self.allowed,
            },
        ))
    }
}

/// The checkout a line is bound to, as it is spelled on disk.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenWorkspace {
    root: WrittenPath,
    identity: Identity,
}

impl Written {
    fn of(action: Action, grant: &Grant) -> Option<Self> {
        let (scope, directory) = match &grant.reached {
            Reached::Scope(scope) => (Some(scope.name().to_string()), None),
            Reached::Directory(path) => (None, Some(path.to_str()?.to_string())),
        };
        Some(Self {
            action,
            binary: grant.binary.to_str()?.to_string(),
            operation: grant.operation.clone(),
            scope,
            directory,
            write: grant.write,
            allowed: grant.allowed.clone(),
            session: match &grant.lifetime {
                Lifetime::Session(id) => Some(id.clone()),
                Lifetime::Always => None,
            },
            workspace: grant.workspace.as_ref().map(|workspace| WrittenWorkspace {
                root: WrittenPath::of(&workspace.root),
                identity: workspace.identity,
            }),
            identity: match action {
                Action::Allow => grant.identity,
                Action::Revoke => None,
            },
        })
    }

    fn into_grant(self) -> Option<(Action, Grant)> {
        let reached = match (self.scope, self.directory) {
            (Some(word), None) if !self.write => Reached::Scope(Scope::named(&word)?),
            (None, Some(path)) => {
                let path = PathBuf::from(path);
                path.is_absolute().then_some(())?;
                // A directory line from before the identity was recorded names a directory
                // nobody can say was the one allowed, so it grants nothing on any platform.
                // A revoke takes away whatever directory was allowed at the name, so it needs none.
                (self.action == Action::Revoke || self.identity.is_some()).then_some(())?;
                Reached::Directory(path)
            }
            _ => return None,
        };
        let binary = PathBuf::from(self.binary);
        let workspace = match self.workspace {
            Some(bound) => {
                let root = bound.root.to_path()?;
                root.is_absolute().then_some(())?;
                Some(Workspace {
                    root,
                    identity: bound.identity,
                })
            }
            None => {
                // A line with no checkout is for every checkout, which only the scope table may
                // say. Anything else, including a line from before grants were bound, grants
                // nothing.
                Grant::is_global(&binary, self.operation.as_deref(), &reached).then_some(())?;
                None
            }
        };
        Some((
            self.action,
            Grant {
                binary,
                operation: self.operation,
                reached,
                write: self.write,
                allowed: self.allowed,
                lifetime: match self.session {
                    Some(id) => Lifetime::Session(id),
                    None => Lifetime::Always,
                },
                workspace,
                identity: self.identity,
            },
        ))
    }
}

/// The record of grants, kept in the state directory.
#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    /// The record inside `home`, the state directory. Never a checkout's: nothing a repository
    /// carries is read here.
    pub fn new(home: &Path) -> Self {
        Self {
            path: home.join(FILE),
        }
    }

    /// Where the record is, which is what a person removing a grant by hand needs.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The grants in force for `session` in the workspace at `root`: every `always` grant and those
    /// made in that session, less those bound to another checkout, including another directory
    /// that is now at the path a grant was made in.
    ///
    /// Read afresh on every call, so a grant removed in another session stops applying here at the
    /// next plan, and a session that moved to another checkout reads the grants of that one.
    /// `None` is a session with nobody to put a prompt to, which reads no session grant.
    pub fn read(&self, session: Option<&str>, root: &Path) -> Vec<Grant> {
        let Ok(contents) = std::fs::read_to_string(&self.path) else {
            return Vec::new();
        };
        let mut held: Vec<Grant> = Vec::new();
        for (action, grant) in contents
            .lines()
            .filter_map(|line| serde_json::from_str::<Written>(line).ok())
            .filter_map(Written::into_grant)
        {
            held.retain(|existing| !existing.same_as(&grant));
            if action == Action::Allow {
                held.push(grant);
            }
        }
        held.retain(|grant| {
            let lasts = match &grant.lifetime {
                Lifetime::Always => true,
                Lifetime::Session(id) => session == Some(id.as_str()),
            };
            lasts && grant.applies_in(root)
        });
        held
    }

    /// The directories the grants in force for `session` at `root` let a stage write, each judged
    /// against `profile` and `state` as it is now (see [`Grant::directory`]).
    ///
    /// A program can be put into such a directory, so a file a bare program name resolves to there
    /// is not taken for one the system provides (CMDLINE-8). Only a write is listed, since a read
    /// cannot put a program there, and a scope or a directory that is refused now is left out. A
    /// grant is listed whether or not it covers the line about to run, because an earlier stage
    /// it did cover may have written the file.
    pub fn written_directories(
        &self,
        session: &str,
        root: &Path,
        profile: &Path,
        state: Option<&Path>,
    ) -> Vec<PathBuf> {
        let mut directories: Vec<PathBuf> = Vec::new();
        for grant in self.read(Some(session), root) {
            if !grant.write {
                continue;
            }
            if let Some(directory) = grant.directory(profile, state)
                && !directories.contains(&directory)
            {
                directories.push(directory);
            }
        }
        directories
    }

    /// Add `grant`. Whether a line was written.
    pub fn allow(&self, grant: &Grant) -> bool {
        self.append(Action::Allow, grant)
    }

    /// Remove `grant`. Whether a line was written.
    pub fn revoke(&self, grant: &Grant) -> bool {
        self.append(Action::Revoke, grant)
    }

    fn append(&self, action: Action, grant: &Grant) -> bool {
        Written::of(action, grant).is_some_and(|written| self.append_line(&written))
    }

    fn append_line(&self, written: &impl Serialize) -> bool {
        if !may_be_added_to() {
            return false;
        }
        let Some(parent) = self.path.parent() else {
            return false;
        };
        if crate::home::create_directory(parent).is_err() {
            return false;
        }
        let Ok(mut encoded) = serde_json::to_string(written) else {
            return false;
        };
        encoded.push('\n');
        crate::home::append_to_file(&self.path)
            .and_then(|mut file| file.write_all(encoded.as_bytes()))
            .is_ok()
    }

    /// The key chosen for each host and owner, one each, in the order they were last chosen. A later
    /// line for a host and owner replaces an earlier one, compared without regard to ASCII case as
    /// a `git.identities` entry is.
    pub fn chosen_keys(&self) -> Vec<ChosenKey> {
        let Ok(contents) = std::fs::read_to_string(&self.path) else {
            return Vec::new();
        };
        let mut held: Vec<ChosenKey> = Vec::new();
        for (action, chosen) in contents
            .lines()
            .filter_map(|line| serde_json::from_str::<WrittenKey>(line).ok())
            .filter_map(WrittenKey::into_chosen)
        {
            held.retain(|existing| !existing.address.same_as(&chosen.address));
            if action == Action::Allow {
                held.push(chosen);
            }
        }
        held
    }

    /// Remember `chosen` in place of whatever was chosen before for its host and owner. Whether a
    /// line was written.
    pub fn choose_key(&self, chosen: &ChosenKey) -> bool {
        WrittenKey::of(Action::Allow, chosen).is_some_and(|written| self.append_line(&written))
    }

    fn forget_key(&self, chosen: &ChosenKey) -> bool {
        WrittenKey::of(Action::Revoke, chosen).is_some_and(|written| self.append_line(&written))
    }
}

/// The grants that give `reached` to each stage in `keys`, one for each distinct shape.
///
/// `None` where a grant has to be bound to a checkout and `here` cannot say which directory that is.
fn grants_for(
    keys: Vec<Key<'_>>,
    reached: &Reached,
    write: bool,
    today: &str,
    lifetime: Lifetime,
    here: Option<Workspace>,
) -> Option<Vec<Grant>> {
    let identity = match reached {
        Reached::Directory(path) => {
            // A directory the filesystem cannot tell from another made at its name is not
            // remembered, since the record would grant nothing for it (`Written::into_grant`).
            let identity = directory_identity(path);
            identity.is_some().then_some(())?;
            identity
        }
        Reached::Scope(_) => None,
    };
    let mut made: Vec<Grant> = Vec::new();
    for key in keys {
        let operation = operation_of(key.args);
        let workspace = match Grant::is_global(&key.binary, operation.as_deref(), reached) {
            true => None,
            false => Some(here.clone()?),
        };
        let grant = Grant {
            binary: key.binary,
            operation,
            reached: reached.clone(),
            write,
            allowed: today.to_string(),
            lifetime: lifetime.clone(),
            workspace,
            identity,
        };
        if !made.iter().any(|held| held.same_as(&grant)) {
            made.push(grant);
        }
    }
    Some(made)
}

/// The stages a reach the planner asked for was added to, as keys a grant can hold.
///
/// A stage with an assignment in front of it was given nothing, so it is left out. `None` where no
/// stage is left, or one starts with an option and so has no operation to key on: the answer would
/// otherwise remember the reach for a shape wider than the one the person read.
fn requested_keys<'a>(steps: &[&'a Step]) -> Option<Vec<Key<'a>>> {
    let keys: Vec<Key> = steps
        .iter()
        .map(|step| key_of(step))
        .filter(|key| !key.assigned)
        .collect();
    let keyable = keys
        .iter()
        .all(|key| key.args.is_empty() || operation_of(key.args).is_some());
    (!keys.is_empty() && keyable).then_some(keys)
}

/// The shapes `keep_requested` would remember `scopes` for, as the prompt names them. Empty where
/// the answer is not offered.
pub fn kept_for(steps: &[&Step], scopes: &[Scope]) -> Vec<String> {
    if scopes.is_empty() {
        return Vec::new();
    }
    let Some(keys) = requested_keys(steps) else {
        return Vec::new();
    };
    let mut shapes: Vec<String> = Vec::new();
    for key in keys {
        let shape = shape_name(&key.binary, operation_of(key.args).as_deref());
        if !shapes.contains(&shape) {
            shapes.push(shape);
        }
    }
    shapes
}

/// Remember the credential scopes the planner asked a line for, for the stages it was added to, as
/// a person's answer at the prompt that showed them. Whether the record was written.
///
/// The inputs are the compiled steps, the closed table and the answer, as they are for `/reach`.
/// Nothing a program printed is one, and the scopes are the menu's words the prompt named.
pub fn keep_requested(
    store: &Store,
    steps: &[&Step],
    scopes: &[Scope],
    lasting: Lasting,
    session: &str,
    directory: &Path,
    today: &str,
) -> bool {
    let Some(keys) = requested_keys(steps) else {
        return false;
    };
    let mut written = false;
    for scope in scopes {
        let Some(made) = grants_for(
            keys.clone(),
            &Reached::Scope(*scope),
            false,
            today,
            lasting.of(session),
            Workspace::of(directory),
        ) else {
            return false;
        };
        for grant in &made {
            if !store.allow(grant) {
                return false;
            }
            written = true;
        }
    }
    written
}

/// Where `/reach` runs: the session it was typed in and the places it resolves names against.
pub struct Typed<'a> {
    /// The state directory the record is kept in.
    pub home: &'a Path,
    /// The user's profile directory, which `~` stands for and which no grant reaches whole.
    pub profile: Option<&'a Path>,
    /// The session a `session` grant belongs to.
    pub session: &'a str,
    /// The workspace root: the command line is compiled in it, the grants listed and removed are the
    /// ones in force in it, and a grant that is not for every checkout is bound to it.
    pub directory: &'a Path,
    /// The day the grant is dated.
    pub today: &'a str,
}

/// What `/reach` does with `argument`, as the sentence to show.
///
/// With nothing it lists. With `remove <number>` it removes the numbered row of that list. Otherwise
/// the form is `<scope or directory> [write] [always] -- <command line>`, and the reach is attached
/// to every step of the line.
pub fn command(typed: &Typed<'_>, argument: &str) -> String {
    let store = Store::new(typed.home);
    let argument = argument.trim();
    if argument.is_empty() {
        return listing(&store.read(Some(typed.session), typed.directory));
    }
    if let Some(rest) = argument.strip_prefix("keys")
        && (rest.is_empty() || rest.starts_with(char::is_whitespace))
    {
        return keys_command(&store, rest.trim());
    }
    if let Some(number) = argument.strip_prefix("remove") {
        return match number.trim().parse::<usize>() {
            Ok(number) => remove(&store, typed.session, typed.directory, number),
            Err(_) => t!(reach_usage).to_string(),
        };
    }
    allow(&store, typed, argument)
}

fn path_access(row: &crate::workspace::PathReach) -> String {
    match row.write {
        true => t!(reach_access_writes).to_string(),
        false => t!(reach_access_reads).to_string(),
    }
}

/// The rows `/reach paths` lists for the paths the person let programs reach this session, each
/// numbered as `/reach paths remove <number>` counts them (SANDBOX-28). What `/status` shows, so
/// the two cannot word a path differently. The planner's reason is not carried: it is the
/// planner's text and the row is the person's record of what they allowed.
pub fn requested_paths_listed(held: &[crate::workspace::PathReach]) -> Vec<String> {
    held.iter()
        .enumerate()
        .map(|(at, row)| {
            t!(
                path_listed,
                number = (at + 1).to_string(),
                access = path_access(row),
                path = row.path.display().to_string()
            )
        })
        .collect()
}

/// The rows `/status` lists for the directories bypass mode took the file tools into, each with the
/// call that first reached it (PATHREQ-7). Nothing here is a path the person typed or a file's
/// content: the directory is where the workspace resolved a name and the tool and field are the
/// driver's own.
pub fn reached_directories_listed(held: &[crate::workspace::Reached]) -> Vec<String> {
    held.iter()
        .map(|row| {
            t!(
                reached_listed,
                path = row.directory.display().to_string(),
                tool = row.tool.clone(),
                field = row.field
            )
        })
        .collect()
}

/// `/reach paths` and `/reach paths remove <number>`, or `None` for an argument that is neither
/// (SANDBOX-28). Nothing here reads or writes a file: the paths are the workspace's, for the
/// session.
pub fn requested_paths_command(
    workspace: &crate::workspace::Workspace,
    argument: &str,
) -> Option<String> {
    let rest = argument.trim().strip_prefix("paths")?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim();
    if rest.is_empty() {
        let held = requested_paths_listed(&workspace.path_reach());
        return Some(match held.is_empty() {
            true => t!(path_none).to_string(),
            false => held.join("\n"),
        });
    }
    let Some(number) = rest.strip_prefix("remove") else {
        return Some(t!(path_usage).to_string());
    };
    let Ok(number) = number.trim().parse::<usize>() else {
        return Some(t!(path_usage).to_string());
    };
    Some(match workspace.end_path_reach(number) {
        Some(ended) => t!(
            path_removed,
            access = path_access(&ended),
            path = ended.path.display().to_string()
        ),
        None => t!(path_refused_number, number = number.to_string()),
    })
}

/// `/reach keys` and `/reach keys remove <number>`: the key chosen at a run prompt for each owner,
/// and forgetting one so that the next such prompt asks again (SANDBOX-16).
fn keys_command(store: &Store, rest: &str) -> String {
    let held = store.chosen_keys();
    if rest.is_empty() {
        if held.is_empty() {
            return t!(reach_key_none).to_string();
        }
        return held
            .iter()
            .enumerate()
            .map(|(at, chosen)| {
                t!(
                    reach_key_listed,
                    number = (at + 1).to_string(),
                    owner = chosen.owner(),
                    key = chosen.display(),
                    date = chosen.allowed.as_str()
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    let Some(number) = rest
        .strip_prefix("remove")
        .and_then(|number| number.trim().parse::<usize>().ok())
    else {
        return t!(reach_key_usage).to_string();
    };
    let Some(chosen) = number.checked_sub(1).and_then(|at| held.get(at)) else {
        return t!(reach_key_refused_number, number = number.to_string());
    };
    if !store.forget_key(chosen) {
        return t!(reach_refused_incognito).to_string();
    }
    t!(reach_key_removed, owner = chosen.owner())
}

fn listing(held: &[Grant]) -> String {
    if held.is_empty() {
        return t!(reach_none).to_string();
    }
    rows(held).join("\n")
}

/// The rows `/reach` lists for the grants in force for `session` in the workspace at `root`, each
/// numbered as `/reach remove <number>` counts them. Empty where none is in force.
///
/// What `/status` shows, so the two cannot word a grant differently.
pub fn listed(home: &Path, session: &str, root: &Path) -> Vec<String> {
    rows(&Store::new(home).read(Some(session), root))
}

fn rows(held: &[Grant]) -> Vec<String> {
    held.iter()
        .enumerate()
        .map(|(at, grant)| {
            t!(
                reach_listed,
                number = (at + 1).to_string(),
                command = grant.command(),
                access = grant.access(),
                entry = grant.reached.display(),
                date = grant.allowed.as_str(),
                lifetime = grant.lasting()
            )
        })
        .collect()
}

fn remove(store: &Store, session: &str, root: &Path, number: usize) -> String {
    let held = store.read(Some(session), root);
    let Some(grant) = number.checked_sub(1).and_then(|at| held.get(at)) else {
        return t!(reach_refused_number, number = number.to_string());
    };
    if !store.revoke(grant) {
        return t!(reach_refused_incognito).to_string();
    }
    t!(
        reach_removed,
        command = grant.command(),
        access = grant.access(),
        entry = grant.reached.display()
    )
}

fn allow(store: &Store, typed: &Typed<'_>, argument: &str) -> String {
    let Some((before, line)) = argument.split_once(" -- ") else {
        return t!(reach_usage).to_string();
    };
    let mut words = before.split_whitespace();
    let Some(entry) = words.next() else {
        return t!(reach_usage).to_string();
    };
    let (mut write, mut always) = (false, false);
    for word in words {
        match word {
            "write" => write = true,
            "always" => always = true,
            "read" | "session" => {}
            _ => return t!(reach_usage).to_string(),
        }
    }
    if !may_be_added_to() {
        return t!(reach_refused_incognito).to_string();
    }
    let Some(profile) = typed.profile else {
        return t!(reach_refused_no_home).to_string();
    };
    let reached = match Scope::named(entry) {
        Some(scope) => Reached::Scope(scope),
        None => {
            let named = match entry.strip_prefix("~/") {
                Some(rest) => profile.join(rest),
                None => PathBuf::from(entry),
            };
            match judged_directory(&named, profile, Some(typed.home), write) {
                Some(path) => Reached::Directory(path),
                None => return t!(reach_refused_entry, entry = entry),
            }
        }
    };
    if write && matches!(reached, Reached::Scope(_)) {
        return t!(reach_refused_write).to_string();
    }
    let Ok(plan) =
        crate::cmdline::compile(line, typed.directory, Some(profile), &mut |_, _| Ok(()))
    else {
        return t!(reach_refused_line).to_string();
    };
    let keys: Vec<Key> = plan.steps().into_iter().map(key_of).collect();
    if keys.is_empty() || keys.iter().any(|key| key.assigned) {
        return t!(reach_refused_assignment).to_string();
    }
    if keys
        .iter()
        .any(|key| !key.args.is_empty() && operation_of(key.args).is_none())
    {
        return t!(reach_refused_option).to_string();
    }
    let lifetime = match always {
        true => Lasting::EverySession,
        false => Lasting::ThisSession,
    };
    let Some(made) = grants_for(
        keys,
        &reached,
        write,
        typed.today,
        lifetime.of(typed.session),
        Workspace::of(typed.directory),
    ) else {
        return t!(reach_refused_workspace).to_string();
    };
    let mut sentences = Vec::new();
    for grant in &made {
        if !store.allow(grant) {
            return t!(reach_refused_incognito).to_string();
        }
        sentences.push(
            t!(
                reach_added,
                command = grant.command(),
                access = grant.access(),
                entry = grant.reached.display(),
                lifetime = grant.lasting()
            )
            .to_string(),
        );
    }
    sentences.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::scratch_dir;

    /// SANDBOX-28: `/reach paths` lists what was let through `request_path`, `remove` ends one by its
    /// number and says so, a number that names none ends none, and anything else is the usage line.
    /// Another word after `/reach` is not this command's, so the rest of `/reach` still reads it.
    #[test]
    fn reach_paths_lists_ends_and_leaves_other_words_alone() {
        let workspace = {
            let root = scratch_dir("request-path-listing");
            std::fs::create_dir_all(&root).expect("scratch");
            crate::workspace::Workspace::new(root).expect("workspace")
        };
        let command = |argument: &str| requested_paths_command(&workspace, argument);

        assert_eq!(command("paths"), Some(t!(path_none).to_string()));
        workspace.grant_path_reach(
            PathBuf::from("/data/in"),
            false,
            "UNIQUE-REASON-IN".to_string(),
        );
        workspace.grant_path_reach(
            PathBuf::from("/data/out"),
            true,
            "UNIQUE-REASON-OUT".to_string(),
        );

        let listed = command("paths").expect("the listing");
        let rows: Vec<&str> = listed.lines().collect();
        assert_eq!(rows.len(), 2, "{listed}");
        assert!(rows[0].starts_with("1.") && rows[0].contains("reads /data/in"));
        assert!(rows[1].starts_with("2.") && rows[1].contains("reads and writes /data/out"));
        assert!(
            !listed.contains("UNIQUE-REASON"),
            "the planner's reason was listed: {listed}"
        );

        assert_eq!(
            command("paths remove 9"),
            Some(t!(path_refused_number, number = "9").to_string())
        );
        assert_eq!(workspace.path_reach().len(), 2);
        for (malformed, expected) in [
            ("paths remove", t!(path_usage).to_string()),
            ("paths remove x", t!(path_usage).to_string()),
            ("paths forget 1", t!(path_usage).to_string()),
            (
                "paths remove 0",
                t!(path_refused_number, number = "0").to_string(),
            ),
        ] {
            assert_eq!(command(malformed), Some(expected), "{malformed}");
            assert_eq!(workspace.path_reach().len(), 2, "{malformed}");
        }
        let removed = command("paths remove 1").expect("a reply");
        assert!(removed.contains("/data/in"), "{removed}");
        assert!(!removed.contains("UNIQUE-REASON"), "{removed}");
        assert_eq!(workspace.path_reach().len(), 1);
        assert_eq!(workspace.path_reach()[0].path, Path::new("/data/out"));

        for other in ["", "remove 1", "pathsx", "docker", "paths-elsewhere"] {
            assert_eq!(command(other), None, "{other:?}");
        }
    }

    /// A fresh directory under `target/`, as the shell canonicalises it.
    fn fresh(name: &str) -> PathBuf {
        let path = scratch_dir(&format!("reach-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        std::fs::canonicalize(path).expect("canonical scratch")
    }

    fn step(program: &str, resolved: &str, args: &[&str]) -> Step {
        Step {
            program: program.to_string(),
            resolved: PathBuf::from(resolved),
            started_as: PathBuf::from(resolved),
            args: args.iter().map(|argument| argument.to_string()).collect(),
            matched: Vec::new(),
            hardened: false,
            environment: Vec::new(),
            expansions: Vec::new(),
            routes: Vec::new(),
        }
    }

    /// A grant for every checkout, of the scope the table gives `binary` and `operation`.
    fn scope_grant(binary: &str, operation: Option<&str>, lifetime: Lifetime) -> Grant {
        let args: Vec<String> = operation.map(str::to_string).into_iter().collect();
        let scope = Scope::of(Path::new(binary), &args, &[]).expect("a program the table names");
        Grant {
            binary: PathBuf::from(binary),
            operation: operation.map(str::to_string),
            reached: Reached::Scope(scope),
            write: false,
            allowed: "2026-10-07".to_string(),
            lifetime,
            workspace: None,
            identity: None,
        }
    }

    /// A grant of `reached` to `binary` bound to the checkout at `root`.
    fn bound_grant(binary: &str, reached: Reached, lifetime: Lifetime, root: &Path) -> Grant {
        let identity = match &reached {
            Reached::Directory(path) => directory_identity(path),
            Reached::Scope(_) => None,
        };
        Grant {
            binary: PathBuf::from(binary),
            operation: None,
            reached,
            write: false,
            allowed: "2026-10-07".to_string(),
            lifetime,
            workspace: Some(Workspace::of(root).expect("an identity")),
            identity,
        }
    }

    /// The places `/reach` resolves against: a state directory, a profile with a `.ssh` in it and a
    /// project directory to name.
    struct Place {
        home: PathBuf,
        profile: PathBuf,
        project: PathBuf,
        /// Two checkouts of one project, to type a row in one and use it in the other.
        first: PathBuf,
        second: PathBuf,
    }

    impl Place {
        fn new(name: &str) -> Self {
            let root = fresh(name);
            let (home, profile, project) = (
                root.join("state"),
                root.join("profile"),
                root.join("profile/project"),
            );
            std::fs::create_dir_all(&home).expect("state");
            std::fs::create_dir_all(profile.join(".ssh")).expect(".ssh");
            std::fs::create_dir_all(profile.join(".bravebot/sessions")).expect(".bravebot");
            std::fs::create_dir_all(&project).expect("project");
            let (first, second) = (root.join("profile/first"), root.join("profile/second"));
            std::fs::create_dir_all(&first).expect("first checkout");
            std::fs::create_dir_all(&second).expect("second checkout");
            Self {
                home,
                profile,
                project,
                first,
                second,
            }
        }

        fn say_in(&self, session: &str, directory: &Path, argument: &str) -> String {
            command(
                &Typed {
                    home: &self.home,
                    profile: Some(&self.profile),
                    session,
                    directory,
                    today: "2026-10-07",
                },
                argument,
            )
        }

        fn held_in(&self, session: &str, directory: &Path) -> Vec<Grant> {
            Store::new(&self.home).read(Some(session), directory)
        }

        fn say(&self, session: &str, argument: &str) -> String {
            command(
                &Typed {
                    home: &self.home,
                    profile: Some(&self.profile),
                    session,
                    directory: &self.profile,
                    today: "2026-10-07",
                },
                argument,
            )
        }

        fn held(&self, session: &str) -> Vec<Grant> {
            Store::new(&self.home).read(Some(session), &self.profile)
        }
    }

    /// A grant attaches to the file its program resolved to and to its operation word. The
    /// regressions it rejects: matching on the name the line used, so a `make` earlier on the path
    /// than the one a person allowed takes the reach; matching on the program alone, so allowing
    /// `git push` reaches `git pull`; and an option in front of the operation, which hides what the
    /// step does, still matching.
    #[test]
    fn a_grant_covers_the_file_and_the_operation_it_was_made_for() {
        let push = scope_grant("/usr/bin/git", Some("push"), Lifetime::Always);

        assert!(push.covers(&step("git", "/usr/bin/git", &["push", "origin"])));
        assert!(!push.covers(&step("git", "/usr/bin/git", &["pull"])));
        assert!(!push.covers(&step("git", "/usr/bin/git", &["-C", "dir", "push"])));
        assert!(!push.covers(&step("git", "/usr/bin/git", &[])));
        assert!(!push.covers(&step("git", "/tmp/elsewhere/git", &["push"])));
        assert!(!push.covers(&step("ls", "/bin/ls", &["push"])));

        let bare = bound_grant(
            "/usr/bin/make",
            Reached::Scope(Scope::named("aws").expect("a scope")),
            Lifetime::Always,
            &fresh("covers"),
        );
        assert!(bare.covers(&step("make", "/usr/bin/make", &[])));
        assert!(!bare.covers(&step("make", "/usr/bin/make", &["-j4"])));
        assert!(!bare.covers(&step("make", "/usr/bin/make", &["check"])));
    }

    /// A scope for a program the table names covers a step only where the table gives the whole
    /// argv that scope. The regression it rejects: covering on the program and operation word
    /// alone, so an argv that names a program to run, or another configuration file, takes the
    /// scope a fresh stage would be refused. A scope for a program the table does not name stays
    /// keyed on the shape.
    #[test]
    fn a_grant_for_a_program_the_table_names_covers_only_an_argv_the_table_gives_the_scope() {
        let push = scope_grant("/usr/bin/git", Some("push"), Lifetime::Always);
        assert!(push.covers(&step("git", "/usr/bin/git", &["push", "origin", "main"])));
        assert!(!push.covers(&step(
            "git",
            "/usr/bin/git",
            &["push", "--receive-pack=hook", "origin"]
        )));
        assert!(!push.covers(&step("git", "/usr/bin/git", &["push", "origin", "ext::sh"])));

        let kubectl = scope_grant("/usr/bin/kubectl", Some("get"), Lifetime::Always);
        assert!(kubectl.covers(&step("kubectl", "/usr/bin/kubectl", &["get", "pods"])));
        assert!(!kubectl.covers(&step(
            "kubectl",
            "/usr/bin/kubectl",
            &["get", "pods", "--kubeconfig=k"]
        )));

        let gh = scope_grant("/usr/bin/gh", Some("repo"), Lifetime::Always);
        assert!(gh.covers(&step("gh", "/usr/bin/gh", &["repo", "view", "o/r"])));
        assert!(!gh.covers(&step(
            "gh",
            "/usr/bin/gh",
            &["repo", "clone", "o/r", "--", "--upload-pack=hook"]
        )));

        let docker = scope_grant("/usr/bin/docker", Some("ps"), Lifetime::Always);
        assert!(docker.covers(&step("docker", "/usr/bin/docker", &["ps", "-a"])));
        assert!(!docker.covers(&step("docker", "/usr/bin/docker", &["ps", "--config=dir"])));

        let make = bound_grant(
            "/usr/bin/make",
            Reached::Scope(Scope::named("remote").expect("a scope")),
            Lifetime::Always,
            &fresh("covers-table"),
        );
        assert!(make.covers(&step("make", "/usr/bin/make", &[])));
    }

    /// A step with an assignment in front of it is covered by no grant. The regression it rejects
    /// is a variable such as `GIT_SSH_COMMAND` naming a program to run with the reach a person
    /// gave the command without it.
    #[test]
    fn an_assignment_in_front_of_a_step_removes_every_grant() {
        let grant = scope_grant("/usr/bin/git", Some("push"), Lifetime::Always);
        let mut assigned = step("git", "/usr/bin/git", &["push"]);
        assigned.environment = vec![("GIT_SSH_COMMAND".to_string(), "ssh".to_string())];

        assert!(!grant.covers(&assigned));
    }

    /// What is written is what is read back, an `always` grant reaches every session and a
    /// `session` grant only the one that made it. The regressions it rejects: a session grant read
    /// by every session, which is a durable reach nobody chose, and a record that keeps nothing.
    #[test]
    fn a_grant_is_read_back_by_the_sessions_it_was_made_for() {
        let place = Place::new("round-trip");
        let store = Store::new(&place.home);
        let always = scope_grant("/usr/bin/aws", Some("s3"), Lifetime::Always);
        let once = scope_grant("/usr/bin/kubectl", None, Lifetime::Session("one".into()));
        assert!(store.allow(&always) && store.allow(&once));

        assert_eq!(
            store.read(Some("one"), &place.profile),
            [always.clone(), once.clone()]
        );
        assert_eq!(
            store.read(Some("two"), &place.profile),
            std::slice::from_ref(&always)
        );
        assert_eq!(store.read(None, &place.profile), [always]);
    }

    /// A removed grant stays removed, and a grant allowed again after it comes back. The
    /// regressions it rejects: a revoke that matches on the date, and a record read without its
    /// order so the allow always wins.
    #[test]
    fn a_revoked_grant_is_gone_until_it_is_allowed_again() {
        let place = Place::new("revoke");
        let store = Store::new(&place.home);
        let kept = scope_grant("/usr/bin/aws", None, Lifetime::Always);
        let mut dropped = scope_grant("/usr/bin/docker", None, Lifetime::Always);
        assert!(store.allow(&kept) && store.allow(&dropped));

        dropped.allowed = "2030-01-01".to_string();
        assert!(store.revoke(&dropped));
        assert_eq!(
            store.read(None, &place.profile),
            std::slice::from_ref(&kept)
        );

        assert!(store.allow(&dropped));
        assert_eq!(store.read(None, &place.profile), [kept, dropped]);
    }

    /// A line that is not a grant this build understands grants nothing, and the lines around it
    /// still count. The regressions it rejects: a file that fails whole on one bad line, so one
    /// stray byte drops every grant, a line naming a scope this build does not know, a write to a
    /// scope or a relative directory being read as the nearest thing it can be, and a line with no
    /// checkout (every line written before grants were bound) being read as one for every checkout
    /// when its program is not one the scope table names.
    #[test]
    fn a_line_that_is_not_a_grant_grants_nothing() {
        let place = Place::new("bad-lines");
        let store = Store::new(&place.home);
        let good = scope_grant("/usr/bin/aws", None, Lifetime::Always);
        assert!(store.allow(&good));
        let before = std::fs::read_to_string(store.path()).expect("record");
        let bad = [
            "not json".to_string(),
            r#"{"action":"allow","binary":"/b","operation":null,"scope":"everything","directory":null,"write":false,"allowed":"d","session":null}"#.to_string(),
            r#"{"action":"allow","binary":"/b","operation":null,"scope":"aws","directory":null,"write":true,"allowed":"d","session":null}"#.to_string(),
            r#"{"action":"allow","binary":"/b","operation":null,"scope":null,"directory":"relative/dir","write":false,"allowed":"d","session":null}"#.to_string(),
            r#"{"action":"allow","binary":"/b","operation":null,"scope":"aws","directory":"/tmp","write":false,"allowed":"d","session":null}"#.to_string(),
            r#"{"action":"allow","binary":"/b","operation":null,"scope":"aws","directory":null,"write":false,"allowed":"d","session":null,"extra":1}"#.to_string(),
            r#"{"action":"allow","binary":"/usr/bin/make","operation":null,"scope":null,"directory":"/tmp","write":false,"allowed":"d","session":null}"#.to_string(),
            r#"{"action":"allow","binary":"/usr/bin/make","operation":null,"scope":"aws","directory":null,"write":false,"allowed":"d","session":null}"#.to_string(),
        ];
        std::fs::write(store.path(), format!("{}\n{before}", bad.join("\n"))).expect("seed");

        assert_eq!(store.read(None, &place.profile), [good]);
    }

    /// A grant made for one command is attached to that command. The regression it rejects: a grant
    /// keyed on nothing, which gives every program the reach one of them was allowed.
    #[test]
    fn a_grant_made_for_one_command_is_made_for_that_command_only() {
        let place = Place::new("one-command");

        let said = place.say("s", "aws -- cat /etc/hostname");
        let held = place.held("s");

        assert!(said.contains("cat"), "{said}");
        assert_eq!(held.len(), 1, "{held:?}");
        let cat = crate::cmdline::compile(
            "cat /etc/hostname",
            &place.profile,
            None,
            &mut |_, _| Ok(()),
        )
        .expect("compiles");
        assert!(held[0].covers(cat.steps()[0]));
        let ls = crate::cmdline::compile("ls", &place.profile, None, &mut |_, _| Ok(()))
            .expect("compiles");
        assert!(!held[0].covers(ls.steps()[0]));
        assert_eq!(
            held[0].reached,
            Reached::Scope(Scope::named("aws").unwrap())
        );
        assert_eq!(held[0].lifetime, Lifetime::Session("s".to_string()));
    }

    /// A command that starts with an option has no operation to key on, so it gets no grant, and a
    /// grant for a bare command does not follow it once it is given arguments. The regression it
    /// rejects: a grant made for `sh -c 'aws s3 ls'` attached to every `sh -c <script>` the model
    /// writes afterwards.
    #[test]
    fn a_command_that_starts_with_an_option_carries_no_grant() {
        let place = Place::new("option-first");

        let refused = place.say("s", "aws -- sh -c 'exit 1'");
        assert_eq!(refused, t!(reach_refused_option).to_string());
        assert!(place.held("s").is_empty());

        place.say("s", "aws -- ls");
        let held = place.held("s");
        assert_eq!(held.len(), 1, "{held:?}");
        let compile = |line: &str| {
            crate::cmdline::compile(line, &place.profile, None, &mut |_, _| Ok(()))
                .expect("compiles")
        };
        assert!(held[0].covers(compile("ls").steps()[0]));
        assert!(!held[0].covers(compile("ls -la").steps()[0]));
    }

    /// Every stage of a line gets the reach, once for each shape. The regression it rejects: only
    /// the first stage getting it, and a repeated stage writing the same line twice.
    #[test]
    fn a_pipeline_gets_one_grant_for_each_distinct_stage() {
        let place = Place::new("pipeline");

        place.say("s", "aws always -- ls | cat | cat");
        let held = place.held("s");

        assert_eq!(held.len(), 2, "{held:?}");
        assert!(held.iter().all(|grant| grant.lifetime == Lifetime::Always));
        assert_eq!(place.held("another").len(), 2);
    }

    /// A directory is read unless the person said write, and the grant keeps the directory they
    /// named. The regression it rejects: write as the default.
    #[test]
    fn a_directory_is_read_unless_the_person_said_write() {
        let place = Place::new("directory");
        let named = place.project.display().to_string();

        place.say("s", &format!("{named} -- ls"));
        place.say("s", &format!("{named} write -- cat"));
        let held = place.held("s");

        assert_eq!(held.len(), 2, "{held:?}");
        assert!(!held[0].write && held[1].write);
        assert_eq!(held[0].reached, Reached::Directory(place.project.clone()));
        let tilde = place.say("s", "~/project -- sh");
        assert_eq!(place.held("s").len(), 3, "{tilde}");
    }

    /// `/forget-trust` withdraws the answers kept about the working directory and about the root of
    /// the git worktree around it. `/reach` writes `reach.jsonl` and no file an answer is kept in,
    /// starts no program and makes no `.git` entry, so a grant made, listed or removed, and a key
    /// listed or forgotten, leave the answers and the root as they were, and `/forget-trust`
    /// withdraws the same before it as after it. The regression it rejects is a form of `/reach`
    /// that also keeps or withdraws an answer, or makes a `.git` entry, which would make
    /// `/forget-trust` typed behind a waiting `/reach` act on something other than what it finds once
    /// the `/reach` has been carried out. `/reach paths` changes the workspace's list in memory and
    /// reads and writes no file, so it is not run here.
    #[test]
    fn a_reach_leaves_the_answer_kept_about_the_directory_as_it_was() {
        let place = Place::new("leaves-the-kept-answer");
        let root = place.home.parent().expect("the scratch").join("repository");
        let package = root.join("packages/api");
        std::fs::create_dir_all(root.join(".git")).expect("a repository");
        std::fs::create_dir_all(&package).expect("a package");
        let Some(identity) = Identity::of(&root) else {
            return;
        };
        let store = crate::trusted::Store::new(&place.home, &root);
        assert!(
            store.keep(&identity, "1-2", 7, false),
            "the answer was not kept"
        );
        // Every file the answers are kept in, whichever directory one is about.
        let answers = store.path().parent().expect("the answers' directory");
        let kept = || {
            let mut files: Vec<_> = std::fs::read_dir(answers)
                .expect("the answers' directory")
                .map(|entry| {
                    let path = entry.expect("an entry").path();
                    let bytes = std::fs::read(&path).expect("an answer's file");
                    (path, String::from_utf8_lossy(&bytes).into_owned())
                })
                .collect();
            files.sort();
            files
        };
        let before = kept();
        let named = place.project.display().to_string();

        let granted = place.say_in("s", &package, &format!("{named} write always -- ls"));
        assert_eq!(place.held_in("s", &package).len(), 1, "{granted}");
        place.say_in("s", &package, "");
        let removed = place.say_in("s", &package, "remove 1");
        assert!(place.held_in("s", &package).is_empty(), "{removed}");
        assert!(Store::new(&place.home).choose_key(&chosen("github.com", "acme", None)));
        let listed = place.say_in("s", &package, "keys");
        assert!(listed.contains("github.com/acme"), "{listed}");
        let forgotten = place.say_in("s", &package, "keys remove 1");
        assert!(forgotten.contains("github.com/acme"), "{forgotten}");
        assert!(Store::new(&place.home).chosen_keys().is_empty());

        assert_eq!(kept(), before);
        assert_eq!(
            crate::trusted::worktree_root_above(&package),
            std::fs::canonicalize(&root).ok()
        );
    }

    /// The home, what is above it, `~/.ssh`, `~/.bravebot` and a place in it, a path that is not
    /// there and one that is not absolute are each refused, and nothing is written. The regression
    /// it rejects: the person's own words reaching the sandbox unjudged.
    #[test]
    fn a_directory_that_holds_a_key_or_does_not_exist_is_refused() {
        let place = Place::new("refused-directory");
        std::fs::create_dir_all(place.profile.join(".bravebot/logs")).expect("logs");
        let above = place
            .profile
            .parent()
            .expect("a parent")
            .display()
            .to_string();
        let entries = [
            place.profile.display().to_string(),
            above,
            place.profile.join(".ssh").display().to_string(),
            "~/.ssh".to_string(),
            place.profile.join(".bravebot").display().to_string(),
            place.profile.join(".bravebot/logs").display().to_string(),
            "~/.bravebot".to_string(),
            place.profile.join("missing").display().to_string(),
            "relative/dir".to_string(),
            format!("{}/../profile/project", place.project.display()),
        ];

        for entry in entries {
            let said = place.say("s", &format!("{entry} -- ls"));
            assert_eq!(
                said,
                t!(reach_refused_entry, entry = entry.as_str()).to_string()
            );
        }
        assert!(place.held("s").is_empty());
        assert!(!Store::new(&place.home).path().exists());
    }

    /// The session records are the one part of `~/.bravebot` a person may open to a program, and
    /// only for reading. The regression it rejects: the records refused for a read, which sends
    /// back every script that reads them for a request, or allowed for a write, which lets a
    /// program rewrite a transcript a later session resumes from.
    #[test]
    fn the_session_records_may_be_reached_for_reading_and_not_for_writing() {
        let place = Place::new("reach-session-records");
        let sessions = place.profile.join(".bravebot/sessions");
        for entry in [
            sessions.display().to_string(),
            "~/.bravebot/sessions".to_string(),
        ] {
            let refused = t!(reach_refused_entry, entry = entry.as_str()).to_string();
            assert_ne!(
                place.say("s", &format!("{entry} -- ls")),
                refused,
                "{entry}"
            );
            assert_eq!(
                place.say("s", &format!("{entry} write -- ls")),
                refused,
                "{entry}"
            );
        }
        let held = place.held("s");
        assert!(!held.is_empty());
        for grant in &held {
            assert!(!grant.write);
            assert_eq!(
                grant.directory(&place.profile, None),
                Some(sessions.clone())
            );
        }
    }

    /// A directory that was fine when it was allowed is judged again when it is used. The
    /// regression it rejects: the check made once, so replacing the directory with a link to
    /// `~/.ssh` later gives a program the keys.
    #[cfg(unix)]
    #[test]
    fn a_directory_replaced_by_a_link_to_the_keys_is_refused_at_use() {
        let place = Place::new("repointed");
        let named = place.profile.join("shared");
        std::fs::create_dir(&named).expect("shared");
        place.say("s", &format!("{} -- ls", named.display()));
        let held = place.held("s");
        assert_eq!(held.len(), 1);
        assert!(held[0].directory(&place.profile, None).is_some());

        std::fs::remove_dir(&named).expect("remove");
        std::os::unix::fs::symlink(place.profile.join(".ssh"), &named).expect("link");

        assert_eq!(held[0].directory(&place.profile, None), None);
    }

    /// A write grant is refused at `/reach` time for each persistence location and for a directory
    /// inside one, with the sentence a credential directory gets, and nothing is written; the same
    /// names for a read are accepted. The places come from `persistence_locations`, so a place
    /// added there is tried without a change here. A credential row is refused for a read as well,
    /// which `a_directory_that_holds_a_key_or_does_not_exist_is_refused` covers. The regression it
    /// rejects: a grant-time judgement that tests credential locations alone, which keeps a
    /// `~/.config/autostart` row for a command that then writes a file that runs at the next login.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_write_grant_of_a_persistence_location_is_refused_and_a_read_is_not() {
        let place = Place::new("persistence-grant");
        for at in bravebot_sandbox::rules::persistence_locations(&place.profile) {
            std::fs::create_dir_all(at.join("inner")).expect("a persistence directory");
            for named in [at.clone(), at.join("inner")] {
                let entry = named.display().to_string();
                let refused = t!(reach_refused_entry, entry = entry.as_str()).to_string();
                assert_eq!(
                    place.say("s", &format!("{entry} write -- make")),
                    refused,
                    "{entry} write"
                );
                assert_ne!(
                    place.say("s", &format!("{entry} -- make")),
                    refused,
                    "{entry} read"
                );
            }
        }
        assert!(
            place.held("s").iter().all(|grant| !grant.write),
            "a write grant was kept: {:?}",
            place.held("s")
        );
    }

    /// A directory that was allowed is bound to the creation time and inode it had then: a name
    /// replaced by another directory, or relinked to one that is not refused anyway, gets no row,
    /// the same name untouched keeps it, and a line written before the identity was kept grants
    /// nothing.
    /// The regressions they reject: a grant that keeps the name alone, which hands a program
    /// whatever directory is later put at it, and a line without an identity read as a grant.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_is_bound_to_the_directory_that_was_allowed() {
        let place = Place::new("bound-directory");
        let named = place.profile.join("shared");
        let other = place.profile.join("other");
        std::fs::create_dir(&named).expect("shared");
        std::fs::create_dir(&other).expect("other");
        place.say("s", &format!("{} write -- ls", named.display()));
        let held = place.held("s");
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].directory(&place.profile, None), Some(named.clone()));

        // The original is moved aside and kept, not removed, so the directory made at the name is
        // told apart by its inode on every filesystem. A reused inode is the next test's case.
        std::fs::rename(&named, place.profile.join("moved-aside")).expect("move aside");
        std::fs::create_dir(&named).expect("another directory");
        assert_eq!(held[0].directory(&place.profile, None), None, "replaced");

        std::fs::remove_dir(&named).expect("remove");
        std::os::unix::fs::symlink(&other, &named).expect("link");
        assert_eq!(held[0].directory(&place.profile, None), None, "relinked");

        // The record carries the identity, and a line without one grants nothing.
        let store = Store::new(&place.home);
        let text = std::fs::read_to_string(store.path()).expect("record");
        assert!(text.contains("\"identity\""), "{text}");
        let without: Vec<String> = text
            .lines()
            .map(|line| {
                let mut value: serde_json::Value = serde_json::from_str(line).expect("json");
                value.as_object_mut().expect("object").remove("identity");
                value.to_string()
            })
            .collect();
        assert_eq!(without.len(), text.lines().count());
        std::fs::write(store.path(), without.join("\n") + "\n").expect("seed");
        assert!(
            store.read(Some("s"), &place.profile).is_empty(),
            "a directory line with no identity granted a row"
        );
    }

    /// On every platform, Windows included, an `allow` line for a directory that holds no identity
    /// grants nothing, and the same line with its identity grants the row. The regression it
    /// rejects: a line without an identity read as a grant off Unix, which `Grant::directory` then
    /// applies to whatever directory is at the name, since it has nothing to compare.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_line_without_an_identity_grants_nothing_on_any_platform() {
        let place = Place::new("no-identity-line");
        let named = place.profile.join("shared");
        std::fs::create_dir(&named).expect("shared");
        place.say("s", &format!("{} -- ls", named.display()));
        assert_eq!(
            place.held("s").len(),
            1,
            "the allowed directory has its row"
        );

        let store = Store::new(&place.home);
        let text = std::fs::read_to_string(store.path()).expect("record");
        assert!(text.contains("\"identity\""), "{text}");
        let without: Vec<String> = text
            .lines()
            .map(|line| {
                let mut value: serde_json::Value = serde_json::from_str(line).expect("json");
                value.as_object_mut().expect("object").remove("identity");
                value.to_string()
            })
            .collect();
        std::fs::write(store.path(), without.join("\n") + "\n").expect("seed");
        assert!(
            place.held("s").is_empty(),
            "a directory line with no identity granted a row"
        );
    }

    /// A removal of a directory row writes a line with no `identity` key, which a binary built
    /// before the field existed parses, and that line removes the row. The regressions they
    /// reject: a revoke line that the earlier binary refuses as an unknown field and skips, so it
    /// keeps the grant; and a revoke without an identity read as nothing, so the row stays.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_revoke_is_read_by_a_binary_from_before_the_identity() {
        /// A line of the record as a binary from before the identity field reads it.
        #[derive(Debug, Deserialize)]
        #[serde(deny_unknown_fields)]
        #[expect(dead_code, reason = "only whether a line parses is checked")]
        struct Earlier {
            action: Action,
            binary: String,
            operation: Option<String>,
            scope: Option<String>,
            directory: Option<String>,
            write: bool,
            allowed: String,
            session: Option<String>,
            workspace: Option<WrittenWorkspace>,
        }

        let place = Place::new("revoke-earlier");
        let named = place.profile.join("shared");
        std::fs::create_dir(&named).expect("shared");
        place.say("s", &format!("{} write -- ls", named.display()));
        assert_eq!(place.held("s").len(), 1);
        place.say("s", "remove 1");

        let store = Store::new(&place.home);
        let text = std::fs::read_to_string(store.path()).expect("record");
        let revoke = text.lines().last().expect("a revoke line");
        assert!(revoke.contains("\"revoke\""), "{revoke}");
        let value: serde_json::Value = serde_json::from_str(revoke).expect("json");
        assert!(value.get("identity").is_none(), "{revoke}");
        serde_json::from_str::<Earlier>(revoke).expect("an earlier binary reads the revoke");
        assert!(
            place.held("s").is_empty(),
            "a revoke with no identity left the row: {:?}",
            place.held("s")
        );
    }

    /// A directory grant whose recorded inode is the inode at the name now, and whose recorded
    /// creation time is not, gives no row. Linux gives a freed inode to the next directory made, so
    /// a directory removed and made again at the name can have the inode the grant recorded, and the
    /// creation time is what tells it apart. The regression it rejects: a grant pinned by inode
    /// alone, which an `always` grant keeps for whatever directory is made at the name later.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_grant_is_refused_where_only_the_inode_matches() {
        let place = Place::new("same-inode");
        let named = place.profile.join("shared");
        std::fs::create_dir(&named).expect("shared");
        place.say("s", &format!("{} always -- ls", named.display()));
        let store = Store::new(&place.home);
        let written = std::fs::read_to_string(store.path()).expect("record");
        assert_eq!(
            place.held("s")[0].directory(&place.profile, None),
            Some(named.clone()),
            "the fixture grants nothing"
        );

        for field in ["made", "made_nanos"] {
            let mut line: serde_json::Value = serde_json::from_str(written.trim()).expect("json");
            let time = &mut line["identity"][field];
            let number = time.as_u64().expect("a recorded creation time");
            *time = (number + 1).into();
            assert!(
                line["identity"]["inode"].as_u64().is_some(),
                "the record keeps no inode: {line}"
            );
            std::fs::write(store.path(), format!("{line}\n")).expect("rewrite");

            let held = place.held("s");
            assert_eq!(held.len(), 1, "{field}: {held:?}");
            assert_eq!(
                held[0].directory(&place.profile, None),
                None,
                "{field} differs and the inode matches, and the grant still gave a row"
            );
        }
    }

    /// Write is a directory's alone, and a line with an assignment in front of a stage is refused.
    /// The regressions they reject: a write row for a credential scope, and a grant that a
    /// variable in the line would route elsewhere.
    #[test]
    fn a_scope_is_never_written_and_an_assignment_is_never_granted() {
        let place = Place::new("refused-shape");

        let write = place.say("s", "aws write -- ls");
        let assigned = place.say("s", "aws -- GIT_SSH_COMMAND=ssh ls");
        let unparsed = place.say("s", "aws -- 'ls");

        assert_eq!(write, t!(reach_refused_write));
        assert_eq!(assigned, t!(reach_refused_assignment));
        assert_eq!(unparsed, t!(reach_refused_line));
        assert!(place.held("s").is_empty());
    }

    /// A line that does not say what to do is told how, and does not write.
    #[test]
    fn a_line_without_a_command_is_told_the_usage() {
        let place = Place::new("usage");

        for argument in ["aws", "aws sideways -- ls", "-- ls", "remove", "remove two"] {
            assert_eq!(place.say("s", argument), t!(reach_usage), "{argument}");
        }
        assert!(place.held("s").is_empty());
    }

    /// The list is numbered and `remove <n>` removes the row that number names. The regressions it
    /// rejects: counting from zero, removing the wrong row, and a number past the end removing
    /// anything.
    #[test]
    fn remove_takes_away_the_row_the_list_numbers() {
        let place = Place::new("remove");
        assert_eq!(place.say("s", ""), t!(reach_none));
        place.say("s", "aws -- ls");
        place.say("s", "docker -- cat");
        let listed = place.say("s", "");
        let (first, second) = (
            listed.lines().next().expect("a row"),
            listed.lines().nth(1).expect("a second row"),
        );
        assert!(first.contains("ls") && first.contains("aws"), "{listed}");
        assert!(
            second.contains("cat") && second.contains("docker"),
            "{listed}"
        );

        assert_eq!(
            place.say("s", "remove 0"),
            t!(reach_refused_number, number = "0")
        );
        assert_eq!(
            place.say("s", "remove 3"),
            t!(reach_refused_number, number = "3")
        );
        assert_eq!(place.held("s").len(), 2);
        place.say("s", "remove 1");

        let held = place.held("s");
        assert_eq!(held.len(), 1);
        assert_eq!(
            held[0].reached,
            Reached::Scope(Scope::named("docker").unwrap())
        );
    }

    /// A grant made in another session is not listed, so not removable by number here. The
    /// regression it rejects: a list of the whole record, whose numbers a second session could use
    /// to remove the first's.
    #[test]
    fn another_sessions_grant_is_not_listed() {
        let place = Place::new("other-session");
        place.say("one", "aws -- ls");

        assert_eq!(place.say("two", ""), t!(reach_none));
        assert_eq!(
            place.say("two", "remove 1"),
            t!(reach_refused_number, number = "1")
        );
        assert_eq!(place.held("one").len(), 1);
    }

    /// With no profile directory a name cannot be judged, so nothing is granted.
    #[test]
    fn a_session_with_no_profile_grants_nothing() {
        let place = Place::new("no-profile");
        let said = command(
            &Typed {
                home: &place.home,
                profile: None,
                session: "s",
                directory: &place.profile,
                today: "2026-10-07",
            },
            "aws -- ls",
        );

        assert_eq!(said, t!(reach_refused_no_home));
        assert!(place.held("s").is_empty());
    }

    /// A directory row is for the checkout it was typed in. The regressions it rejects: a row read
    /// in every checkout, so `/cd` into another one carries the first one's directory; a row bound
    /// to a session only, so an `always` row follows the person into every project; and a session
    /// row that outlives its session.
    #[test]
    fn a_directory_row_is_in_force_only_in_the_checkout_it_was_typed_in() {
        let place = Place::new("directory-bound");
        let named = place.project.display().to_string();

        place.say_in("s", &place.first, &format!("{named} write -- ls"));
        place.say_in("s", &place.first, &format!("{named} always -- cat"));

        assert_eq!(place.held_in("s", &place.first).len(), 2);
        assert_eq!(place.held_in("s", &place.second), [], "after /cd");
        assert_eq!(
            place.held_in("new", &place.first).len(),
            1,
            "a new session: the always row only"
        );
        assert_eq!(place.held_in("new", &place.second), [], "always, elsewhere");
        let listed = place.say_in("s", &place.first, "");
        assert!(
            listed.contains(&place.first.display().to_string()),
            "{listed}"
        );
        assert_eq!(place.say_in("s", &place.second, ""), t!(reach_none));
    }

    /// `/status` lists the rows in force where the person is, worded and numbered as `/reach` lists
    /// them. The regressions it rejects: a row typed in another checkout listed here, a row made in
    /// another session listed here, and a number that is not the one `/reach remove` takes.
    #[test]
    fn the_status_rows_are_the_grants_in_force_here_and_no_others() {
        let place = Place::new("status-rows");
        let named = place.project.display().to_string();
        place.say_in("s", &place.first, &format!("{named} write -- ls"));
        place.say_in("s", &place.second, &format!("{named} -- cat"));
        place.say_in("other", &place.first, &format!("{named} -- tail"));

        let here = listed(&place.home, "s", &place.first);

        assert_eq!(here.len(), 1, "{here:?}");
        assert_eq!(here[0], place.say_in("s", &place.first, ""), "{here:?}");
        let expected = t!(
            reach_listed,
            number = "1",
            command = "ls",
            access = t!(reach_access_writes),
            entry = &named,
            date = "2026-10-07",
            lifetime = t!(
                reach_lifetime_session_in,
                workspace = place.first.display().to_string()
            )
        );
        assert_eq!(here[0], expected);
        let there = listed(&place.home, "s", &place.second);
        assert_eq!(there.len(), 1, "{there:?}");
        assert!(there[0].starts_with("1. cat also reads "), "{there:?}");
        assert_eq!(
            listed(&place.home, "s", &place.profile),
            Vec::<String>::new()
        );
    }

    /// A credential scope for a program the scope table gives it to is for every checkout. The
    /// regression it rejects: every row bound, so `gh` has to be allowed again in each project
    /// though its configuration directory is the same in all of them.
    #[test]
    fn a_scope_for_a_program_the_table_names_is_in_force_in_every_checkout() {
        let place = Place::new("scope-global");

        place.say_in("s", &place.first, "remote always -- git fetch");
        place.say_in("s", &place.first, "remote -- git push");

        let (here, there) = (
            place.held_in("s", &place.first),
            place.held_in("s", &place.second),
        );
        assert_eq!(here.len(), 2, "{here:?}");
        assert_eq!(here, there);
        assert!(here.iter().all(|grant| grant.workspace.is_none()));
        assert_eq!(place.held_in("new", &place.second).len(), 1);
    }

    /// A scope typed for a program the table does not name for it is bound, not global. The
    /// regression it rejects: the scope being what makes a row global, so `/reach aws -- make
    /// check` hands every checkout's `make check` the AWS credentials.
    #[test]
    fn a_scope_for_a_program_the_table_does_not_name_is_bound_to_the_checkout() {
        let place = Place::new("scope-bound");

        place.say_in("s", &place.first, "aws always -- make check");

        let here = place.held_in("s", &place.first);
        assert_eq!(here.len(), 1, "{here:?}");
        assert!(here[0].workspace.is_some());
        assert_eq!(place.held_in("s", &place.second), []);
    }

    /// A directory row typed where the workspace root has no readable identity is refused and
    /// recorded nowhere. The regression it rejects: the row being written with no checkout, which
    /// reads as a row for every checkout.
    #[test]
    fn a_directory_row_is_refused_when_the_checkout_has_no_identity() {
        let place = Place::new("no-identity");
        let named = place.project.display().to_string();
        let gone = place.profile.join("gone");

        assert_eq!(
            place.say_in("s", &gone, &format!("{named} always -- ls")),
            t!(reach_refused_workspace)
        );
        assert!(!Store::new(&place.home).path().exists());
        assert_eq!(place.held_in("s", &gone), []);
    }

    /// A row bound to a checkout is dropped when the directory at its path is another one, and a
    /// line from before rows were bound, whose program the table does not name, grants nothing.
    /// The regressions they reject: the path alone deciding, so a checkout deleted and cloned again
    /// inherits what was said of the first; and an old line read as global, which carries every old
    /// directory row into every project.
    #[test]
    fn a_row_bound_to_another_directory_at_the_same_path_is_dropped() {
        let place = Place::new("same-path");
        let named = place.project.display().to_string();
        place.say_in("s", &place.first, &format!("{named} always -- ls"));
        assert_eq!(place.held_in("s", &place.first).len(), 1);
        let store = Store::new(&place.home);
        let before = std::fs::read_to_string(store.path()).expect("record");

        for field in ["made", "inode"] {
            let mut line: serde_json::Value = serde_json::from_str(before.trim()).expect("json");
            let identity = &mut line["workspace"]["identity"][field];
            let Some(number) = identity.as_u64() else {
                continue;
            };
            *identity = (number + 1).into();
            std::fs::write(store.path(), format!("{line}\n")).expect("rewrite");

            assert_eq!(place.held_in("s", &place.first), [], "{field} differs");
        }

        let mut old: serde_json::Value = serde_json::from_str(before.trim()).expect("json");
        old.as_object_mut().expect("object").remove("workspace");
        std::fs::write(store.path(), format!("{old}\n")).expect("rewrite");
        assert_eq!(
            place.held_in("s", &place.first),
            [],
            "a line with no checkout"
        );
    }

    /// A row is removed by the number the list gives in this checkout, and only that one. The
    /// regression it rejects: a list or a removal across checkouts, whose numbers a person in one
    /// checkout would use to remove a row of another.
    #[test]
    fn remove_reaches_only_the_rows_of_this_checkout() {
        let place = Place::new("remove-bound");
        let named = place.project.display().to_string();
        place.say_in("s", &place.first, &format!("{named} -- ls"));
        place.say_in("s", &place.second, &format!("{named} -- cat"));

        assert_eq!(
            place.say_in("s", &place.first, "remove 2"),
            t!(reach_refused_number, number = "2")
        );
        place.say_in("s", &place.first, "remove 1");

        assert_eq!(place.held_in("s", &place.first), []);
        assert_eq!(place.held_in("s", &place.second).len(), 1);
    }

    /// A stage the scope was not added to (an assignment in front of it) is not remembered, and
    /// one that starts with an option hides its operation, so the answer is not offered for the
    /// line. The regressions it rejects: a grant for a stage the plan showed no scope on, and a
    /// grant for the bare program that would cover every operation of it.
    #[test]
    fn a_kept_request_leaves_out_an_assigned_stage_and_refuses_an_option_first_stage() {
        let mut assigned = step("git", "/usr/bin/git", &["push"]);
        assigned.environment = vec![("GIT_SSH_COMMAND".to_string(), "ssh".to_string())];
        let view = step("gh", "/usr/bin/gh", &["pr", "view"]);
        let remote = [Scope::named("remote").expect("a scope")];

        assert_eq!(kept_for(&[&assigned, &view], &remote), ["gh pr"]);
        assert_eq!(kept_for(&[&assigned], &remote), Vec::<String>::new());
        assert_eq!(
            kept_for(
                &[&step("git", "/usr/bin/git", &["-C", "dir", "push"])],
                &remote
            ),
            Vec::<String>::new()
        );
        assert_eq!(kept_for(&[&view], &[]), Vec::<String>::new());

        let place = Place::new("kept-refusals");
        let store = Store::new(&place.home);
        let option_first = step("sh", "/bin/sh", &["-c", "true"]);
        assert!(!keep_requested(
            &store,
            &[&option_first],
            &remote,
            Lasting::EverySession,
            "s",
            &place.first,
            "2026-10-07"
        ));
        assert_eq!(place.held_in("s", &place.first), []);
    }

    /// A scope of a program the table gives it to is remembered for every checkout, and any other
    /// program's is bound to the checkout it was answered in, for the session or for good as
    /// asked. The regressions it rejects: a checkout-bound grant for `gh`, which would ask again
    /// in the next project, and an unbound grant for a program whose files a checkout decides.
    #[test]
    fn a_kept_request_binds_to_a_checkout_unless_the_table_gives_the_program_the_scope() {
        let place = Place::new("kept-binding");
        let store = Store::new(&place.home);
        let remote = [Scope::named("remote").expect("a scope")];
        let view = step("gh", "/usr/bin/gh", &["pr", "view"]);
        let make = step("make", "/usr/bin/make", &["check"]);

        assert!(keep_requested(
            &store,
            &[&view, &make],
            &remote,
            Lasting::ThisSession,
            "s",
            &place.first,
            "2026-10-07"
        ));

        let first = place.held_in("s", &place.first);
        assert_eq!(first.len(), 2, "{first:?}");
        assert!(first.iter().all(|grant| !grant.write));
        assert!(
            first
                .iter()
                .all(|grant| grant.lifetime == Lifetime::Session("s".to_string()))
        );
        let second = place.held_in("s", &place.second);
        assert_eq!(second.len(), 1, "{second:?}");
        assert_eq!(second[0].binary, PathBuf::from("/usr/bin/gh"));
        assert_eq!(second[0].workspace, None);
        assert_eq!(place.held_in("other", &place.first).len(), 0);
    }

    fn chosen(host: &str, owner: &str, key: Option<&str>) -> ChosenKey {
        ChosenKey {
            address: Address::spelled(host, owner).expect("an address"),
            key: key.map(PathBuf::from),
            allowed: "2026-10-13".to_string(),
        }
    }

    /// SANDBOX-16: a key chosen at a prompt is read back by host and owner, a later choice for the
    /// same owner replaces the earlier one whatever the case it was spelled in, and leaving the key
    /// to ssh is a choice of its own. The regressions it rejects are the first choice winning,
    /// which keeps a person on a key they replaced, and two spellings of one owner held as two.
    #[test]
    fn a_chosen_key_is_read_back_by_host_and_owner_and_the_latest_choice_wins() {
        let place = Place::new("chosen-keys");
        let store = Store::new(&place.home);
        assert!(store.chosen_keys().is_empty());

        assert!(store.choose_key(&chosen("github.com", "acme", Some("/k/first.pub"))));
        assert!(store.choose_key(&chosen("github.com", "other", None)));
        assert!(store.choose_key(&chosen("GitHub.com", "ACME", Some("/k/second.pub"))));

        let held = store.chosen_keys();
        assert_eq!(held.len(), 2, "{held:?}");
        assert_eq!(held[0], chosen("github.com", "other", None));
        assert_eq!(held[1], chosen("GitHub.com", "ACME", Some("/k/second.pub")));
    }

    /// SANDBOX-16: a key whose path is not text is refused and writes nothing, so the record never
    /// holds the replacement-character spelling of its name, which names another file for ssh to
    /// offer. The lookalike is text, and is chosen and read back as itself.
    #[cfg(unix)]
    #[test]
    fn a_key_whose_path_is_not_text_is_refused_rather_than_kept_as_its_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let place = Place::new("chosen-key-not-text");
        let store = Store::new(&place.home);
        let invalid = ChosenKey {
            key: Some(PathBuf::from(OsStr::from_bytes(b"/k/\xff.pub"))),
            ..chosen("github.com", "acme", None)
        };
        let lookalike = chosen("github.com", "acme", Some("/k/\u{FFFD}.pub"));
        assert_ne!(invalid, lookalike);

        assert!(!store.choose_key(&invalid));
        assert!(!store.path().exists(), "a refused key wrote a line");
        assert!(store.chosen_keys().is_empty());

        assert!(store.choose_key(&lookalike));
        assert_eq!(store.chosen_keys(), [lookalike]);
    }

    /// The record holds grants and chosen keys in one file, and neither reader takes the other's
    /// lines: a grant line written in the format earlier builds wrote still reads as that grant and
    /// is no chosen key, a chosen key's line is no grant, and a key line naming a relative path or
    /// an owner no `git.identities` entry could spell chooses nothing. The regression it rejects is
    /// a reader that takes any line it can half parse, which would attach a scope a person never
    /// granted or offer a key from a path that resolves somewhere else.
    #[test]
    fn grant_lines_and_key_lines_are_each_read_by_their_own_reader_only() {
        let place = Place::new("grant-and-key-lines");
        let store = Store::new(&place.home);
        let earlier = r#"{"action":"allow","binary":"/usr/bin/gh","operation":"pr","scope":"remote","directory":null,"write":false,"allowed":"2026-10-07","session":null,"workspace":null}"#;
        let lines = [
            earlier,
            r#"{"action":"allow","key_for":"github.com/acme","key":"/k/work.pub","allowed":"2026-10-13"}"#,
            r#"{"action":"allow","key_for":"github.com/rel","key":"k/work.pub","allowed":"2026-10-13"}"#,
            r#"{"action":"allow","key_for":"github.com/a b","key":"/k/work.pub","allowed":"2026-10-13"}"#,
            r#"{"action":"allow","key_for":"github.com","key":"/k/work.pub","allowed":"2026-10-13"}"#,
        ];
        std::fs::write(store.path(), lines.join("\n") + "\n").expect("record");

        let grants = store.read(None, &place.project);
        assert_eq!(grants.len(), 1, "{grants:?}");
        assert_eq!(grants[0].binary, PathBuf::from("/usr/bin/gh"));
        assert_eq!(grants[0].reached, Reached::Scope(Scope::Remote));
        assert_eq!(
            store.chosen_keys(),
            [chosen("github.com", "acme", Some("/k/work.pub"))]
        );
    }

    /// SANDBOX-16: `/reach keys` lists each owner's chosen key, `remove` forgets the numbered one
    /// and says the next prompt asks again, a number that names none forgets nothing, and a word
    /// that only begins with `keys` is not this command. The regressions it rejects are a removal
    /// that forgets the wrong owner or every owner, and `keys` swallowing another argument.
    #[test]
    fn reach_keys_lists_the_chosen_keys_and_remove_forgets_one() {
        let place = Place::new("reach-keys");
        let store = Store::new(&place.home);
        assert_eq!(place.say("s", "keys"), t!(reach_key_none).to_string());
        store.choose_key(&chosen("github.com", "acme", Some("/k/work.pub")));
        store.choose_key(&chosen("github.com", "other", None));

        let listed = place.say("s", "keys");
        let rows: Vec<&str> = listed.lines().collect();
        assert_eq!(rows.len(), 2, "{listed}");
        assert!(
            rows[0].starts_with("1.")
                && rows[0].contains("github.com/acme")
                && rows[0].contains("/k/work.pub"),
            "{listed}"
        );
        assert!(
            rows[1].starts_with("2.")
                && rows[1].contains("github.com/other")
                && rows[1].contains(&t!(reach_key_default).to_string()),
            "{listed}"
        );

        assert_eq!(
            place.say("s", "keys remove 3"),
            t!(reach_key_refused_number, number = "3").to_string()
        );
        for malformed in ["keys remove", "keys remove x", "keys forget 1"] {
            assert_eq!(
                place.say("s", malformed),
                t!(reach_key_usage).to_string(),
                "{malformed}"
            );
        }
        assert_eq!(store.chosen_keys().len(), 2);

        let removed = place.say("s", "keys remove 1");
        assert!(removed.contains("github.com/acme"), "{removed}");
        assert_eq!(store.chosen_keys(), [chosen("github.com", "other", None)]);
        assert_ne!(
            place.say("s", "keysx"),
            place.say("s", "keys"),
            "a word beginning with keys was taken for it"
        );
    }
}
