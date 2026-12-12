//! The four lists a person writes to move what a confined program reads and writes.
//!
//! `allowRead` lifts a refusal, `denyRead` adds one, `allowWrite` adds a write row that is read as
//! well, and `denyWrite` takes write access away under a path, a session directory included.
//! `docs/specs/sandboxing.md` decides what each does and which entries are refused; this is that
//! decision in code, from the entries as written to rows a [`SandboxPolicy`] holds.
//!
//! Nothing here reads a file's contents, the environment or a program's output. The inputs are the
//! entries a person wrote, the home directory and the directory relative entries are read from, and
//! what a glob names is decided by the directory entries' names alone.

use crate::base::{Prelude, credential_locations, state_directories};
use crate::policy::{
    SandboxPolicy, names_a_filesystem_root, spread_around, with_their_resolved_spelling,
};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// The most directory entries one glob looks at, so a pattern over a whole disk ends.
const GLOB_ENTRY_BOUND: usize = 200_000;

/// The deepest a glob goes below the directory its fixed part names.
const GLOB_DEPTH_BOUND: usize = 24;

/// Which of the four lists an entry is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum List {
    AllowRead,
    DenyRead,
    AllowWrite,
    DenyWrite,
}

impl List {
    /// The key a settings file and a report spell it with.
    pub fn key(self) -> &'static str {
        match self {
            Self::AllowRead => "allowRead",
            Self::DenyRead => "denyRead",
            Self::AllowWrite => "allowWrite",
            Self::DenyWrite => "denyWrite",
        }
    }

    /// The settings key, with the path to it, that `doctor` names it by.
    pub fn setting(self) -> &'static str {
        match self {
            Self::AllowRead => "sandbox.filesystem.allowRead",
            Self::DenyRead => "sandbox.filesystem.denyRead",
            Self::AllowWrite => "sandbox.filesystem.allowWrite",
            Self::DenyWrite => "sandbox.filesystem.denyWrite",
        }
    }

    /// Whether an entry in this list can only take reach away.
    pub fn is_a_denial(self) -> bool {
        matches!(self, Self::DenyRead | Self::DenyWrite)
    }

    fn is_a_write(self) -> bool {
        matches!(self, Self::AllowWrite | Self::DenyWrite)
    }
}

/// How many entries of each list are in force, which is what a report says of them: the entries and
/// never a path a glob turned up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub allow_read: usize,
    pub deny_read: usize,
    pub allow_write: usize,
    pub deny_write: usize,
}

impl Counts {
    /// Whether no entry is in force.
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

/// One entry as a person wrote it, and where it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The spelling: absolute, `~/`-prefixed, or relative to the session's directory.
    pub path: String,
    /// The file that wrote it, or `None` for the command line.
    pub by: Option<PathBuf>,
    /// Whether the managed layer wrote it, which nothing a person wrote can lift.
    pub pinned: bool,
    /// Whether a layer that arrives with a clone wrote it (the project or local settings file, or
    /// a `--settings` file read as one), so its spelling is text the person did not write. It is
    /// set from the layer the entry was read from and never from the spelling. The spelling is
    /// kept for the person's own screens and left out of a sentence the planner reads
    /// ([SANDBOX-25](../../../docs/specs/sandboxing.md#SANDBOX-25)).
    pub from_a_checkout: bool,
}

/// The four lists, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lists {
    pub allow_read: Vec<Entry>,
    pub deny_read: Vec<Entry>,
    pub allow_write: Vec<Entry>,
    pub deny_write: Vec<Entry>,
}

impl Lists {
    pub fn is_empty(&self) -> bool {
        self.allow_read.is_empty()
            && self.deny_read.is_empty()
            && self.allow_write.is_empty()
            && self.deny_write.is_empty()
    }

    /// The entries of one list.
    pub fn of(&self, list: List) -> &[Entry] {
        match list {
            List::AllowRead => &self.allow_read,
            List::DenyRead => &self.deny_read,
            List::AllowWrite => &self.allow_write,
            List::DenyWrite => &self.deny_write,
        }
    }
}

/// Why an entry is not in force.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// It starts with `~` and the session names no home directory.
    NoHome,
    /// It climbs out of the directory relative entries are read from, or holds `..` where it
    /// is absolute and so cannot be judged.
    Climbs,
    /// It holds a wildcard and is in a write list, which a glob does not apply to.
    GlobOnAWrite,
    /// It would be a write row over the whole filesystem or the home directory, which confines
    /// nothing.
    ConfinesNothing,
    /// It names `~/.ssh`, or a place inside it, in a list that adds reach. No row is a private key.
    PrivateKey,
    /// It names the state directory, or a place inside it, in a list that adds reach. That is
    /// `~/.bravebot`, or the directory `BRAVEBOT_HOME` moves it to. The directory holds the gateway
    /// keys.
    StateDirectory,
    /// It names a directory that holds a credential location, such as the home directory or
    /// `~/.config`, in a list that adds reach, on a platform whose backend cannot hold a location
    /// back inside a directory it grants.
    HoldsCredentials,
    /// A glob looked at more entries or went deeper than a glob may, so what it names is not
    /// known.
    TooBroad,
    /// It starts with a variable, `$HOME/x` or `%USERPROFILE%\x`. No variable is expanded, so the
    /// entry would be read as a relative path that is not the directory the person meant.
    NamesAVariable,
    /// It spells a network path, `\\host\share\x`, which Windows connects to the host of when the
    /// path is resolved. It is refused from its text, on every host, before the file system is
    /// asked about it ([`names_a_network_path`]).
    NamesANetworkPath,
    /// Another entry decides the path: a refusal at the same path, or one the managed layer wrote.
    Overridden,
}

/// What became of one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// In force, as these paths: one for a plain entry and one for each match of a glob, none where
    /// a glob matched nothing.
    InForce(Vec<PathBuf>),
    /// Not in force.
    Refused(Reason),
}

/// An entry with the list it is in and what became of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub list: List,
    pub entry: Entry,
    pub state: State,
}

/// The lists resolved against a machine: every entry and what became of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    items: Vec<Item>,
}

impl Rules {
    /// No entry.
    pub fn none() -> Self {
        Self::default()
    }

    /// Rules made of paths already judged by [`judged_request`]: the ones a person approved in a
    /// session for reading, and those for writing, which are read as well. Nothing is read from a
    /// file, so a person's own lists cannot put an entry here.
    pub fn granted(read: &[PathBuf], write: &[PathBuf]) -> Self {
        let item = |list, path: &PathBuf| Item {
            list,
            entry: Entry {
                path: path.to_string_lossy().into_owned(),
                by: None,
                pinned: false,
                from_a_checkout: false,
            },
            state: State::InForce(vec![path.clone()]),
        };
        Self {
            items: read
                .iter()
                .map(|path| item(List::AllowRead, path))
                .chain(write.iter().map(|path| item(List::AllowWrite, path)))
                .collect(),
        }
    }

    /// Every entry, in list order and then in the order written.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The entries in force.
    pub fn in_force(&self) -> impl Iterator<Item = &Item> {
        self.items
            .iter()
            .filter(|item| matches!(item.state, State::InForce(_)))
    }

    /// The entries that are not, with why.
    pub fn refused(&self) -> impl Iterator<Item = (&Item, Reason)> {
        self.items.iter().filter_map(|item| match item.state {
            State::Refused(reason) => Some((item, reason)),
            State::InForce(_) => None,
        })
    }

    /// How many entries of `list` are in force.
    pub fn count(&self, list: List) -> usize {
        self.in_force().filter(|item| item.list == list).count()
    }

    /// Whether no entry is in force.
    pub fn is_empty(&self) -> bool {
        self.in_force().next().is_none()
    }

    /// How many entries of each list are in force.
    pub fn counts(&self) -> Counts {
        Counts {
            allow_read: self.count(List::AllowRead),
            deny_read: self.count(List::DenyRead),
            allow_write: self.count(List::AllowWrite),
            deny_write: self.count(List::DenyWrite),
        }
    }

    fn paths(&self, list: List) -> Vec<&Path> {
        self.in_force()
            .filter(|item| item.list == list)
            .flat_map(|item| match &item.state {
                State::InForce(paths) => paths.iter().map(PathBuf::as_path).collect(),
                State::Refused(_) => Vec::new(),
            })
            .collect()
    }

    /// The first refusal that leaves a person's refusal of reach unapplied, if any.
    ///
    /// An entry of `denyRead` or `denyWrite` that is not in force is a path the person meant to
    /// hold back and that a stage would reach, so a caller starting a stage refuses it rather than
    /// start one. An allow entry that is not in force only leaves reach where it was. The reason it
    /// is refused comes with it, since only a refused entry is returned.
    pub fn unapplied_denial(&self) -> Option<(&Item, Reason)> {
        self.refused().find(|(item, _)| item.list.is_a_denial())
    }

    /// The denials in force that name a path beneath a row a stage is granted, which are the
    /// `directory` every stage is granted and the allowances of the person's own.
    ///
    /// A backend that cannot subtract from a grant starts no stage whose policy holds one of
    /// these, so each is a path the person meant to hold back and a stage there is refused. A
    /// write is held back from a write row only, and a read from either. A denial of a grant
    /// itself is not among them: it removes the row instead of cutting a path out of it. The rows a
    /// stage brings for itself and the directories added to a session are not known here.
    pub fn denials_beneath_a_grant(&self, directory: &Path) -> Vec<&Item> {
        let directory = resolved(directory);
        let grants = |writes: bool| -> Vec<PathBuf> {
            let mut grants = vec![directory.clone()];
            for item in self.in_force() {
                let grants_it = match item.list {
                    List::AllowWrite => true,
                    List::AllowRead => !writes,
                    List::DenyRead | List::DenyWrite => false,
                };
                if let (true, State::InForce(paths)) = (grants_it, &item.state) {
                    grants.extend(paths.iter().cloned());
                }
            }
            grants
        };
        let (reads, writes) = (grants(false), grants(true));
        self.in_force()
            .filter(|item| item.list.is_a_denial())
            .filter(|item| match &item.state {
                State::InForce(paths) => {
                    let grants = if item.list.is_a_write() {
                        &writes
                    } else {
                        &reads
                    };
                    paths.iter().any(|path| {
                        grants
                            .iter()
                            .any(|grant| under(path, grant) && !same_path(path, grant))
                    })
                }
                State::Refused(_) => false,
            })
            .collect()
    }

    /// `policy` with these rules in it.
    ///
    /// A refusal of a person's beats the rows a stage brings of its own at or beneath it, scope and
    /// toolchain rows included: the person said no program reads `~/.config/gh`, and a stage whose
    /// scope names it is still a program. A row of the person's own beneath a refusal of theirs is
    /// the narrower rule and stands. A write row is read as well, and a write row above a credential
    /// location the base refuses never reaches it.
    pub fn apply(&self, mut policy: SandboxPolicy) -> SandboxPolicy {
        if self.is_empty() {
            return policy;
        }
        let deny_read = self.paths(List::DenyRead);
        let deny_write = self.paths(List::DenyWrite);
        policy
            .readable
            .retain(|row| !deny_read.iter().any(|denied| under(row, denied)));
        policy.writable.retain(|row| {
            !deny_read
                .iter()
                .chain(deny_write.iter())
                .any(|denied| under(&row.path, denied))
        });

        let built_in: Vec<PathBuf> = policy.unreadable.clone();
        for path in self.paths(List::AllowRead) {
            policy = policy.allow_read(path);
        }
        for path in self.paths(List::AllowWrite) {
            policy = policy.allow_write(path).allow_read(path);
        }
        // Seatbelt's refusal of a read does not stop a write, so a write row above a location the
        // base holds back is a write there unless that is refused too.
        for refused in built_in {
            let above = self
                .paths(List::AllowWrite)
                .into_iter()
                .any(|row| under(&refused, row) && !same_path(&refused, row));
            let lifted = self
                .paths(List::AllowRead)
                .into_iter()
                .chain(self.paths(List::AllowWrite))
                .any(|row| under(row, &refused));
            if above && !lifted {
                policy = policy.deny_write(refused);
            }
        }
        for path in deny_read {
            let granted_above = policy
                .readable
                .iter()
                .any(|row| under(path, row) && !same_path(path, row));
            if granted_above {
                policy = policy.deny_read(path);
            }
        }
        for path in deny_write {
            let granted_above = policy
                .writable
                .iter()
                .any(|row| under(path, &row.path) && !same_path(path, &row.path));
            if granted_above {
                policy = policy.deny_write(path);
            }
        }
        policy
    }
}

/// Resolve `lists` for a session whose home directory is `home` and whose relative entries are read
/// from `base`.
///
/// Every path is judged where it leads: the deepest part of it that is on disk is resolved through
/// its links, so a link into `~/.aws` is `~/.aws`. Globs are expanded here and not when a stage
/// starts, so a file made afterwards is outside what a glob named.
pub fn resolve(lists: &Lists, home: Option<&Path>, moved: Option<&Path>, base: &Path) -> Rules {
    resolve_for(Prelude::current(), lists, home, moved, base)
}

/// [`resolve`] for a session on `prelude`, where `None` is a platform with no written-down prelude.
///
/// The platform decides one refusal: where a grant cannot be narrowed (Windows), a row that adds
/// reach over a directory holding a credential location is refused, since the location could not
/// be held back inside it.
///
/// `moved` is the state directory in force where `BRAVEBOT_HOME` puts it elsewhere than under
/// `home`, and it is refused as `~/.bravebot` is ([`crate::base::moved_state_directory`]).
pub fn resolve_for(
    prelude: Option<Prelude>,
    lists: &Lists,
    home: Option<&Path>,
    moved: Option<&Path>,
    base: &Path,
) -> Rules {
    let home = home.map(resolved);
    let base = resolved(base);
    let mut items: Vec<Item> = Vec::new();
    for list in [
        List::AllowRead,
        List::DenyRead,
        List::AllowWrite,
        List::DenyWrite,
    ] {
        for entry in lists.of(list) {
            let state = match one(list, entry, prelude, home.as_deref(), moved, &base) {
                Ok(paths) => State::InForce(paths),
                Err(reason) => State::Refused(reason),
            };
            items.push(Item {
                list,
                entry: entry.clone(),
                state,
            });
        }
    }
    let rules = Rules { items };
    let overridden = overridden(&rules);
    Rules {
        items: rules
            .items
            .into_iter()
            .enumerate()
            .map(|(at, mut item)| {
                if overridden.contains(&at) {
                    item.state = State::Refused(Reason::Overridden);
                }
                item
            })
            .collect(),
    }
}

/// Why no request for a path can be granted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestRefusal {
    /// The session names no home directory, so no path can be judged against it.
    NoHome,
    /// The path is not absolute and does not begin `~/`.
    NotAbsolute,
    /// The path holds a wildcard. A request names one path.
    Wildcard,
    /// The path names a share on another machine or a device ([`names_a_network_path`]). Windows
    /// connects to the host when the file system is asked about such a path, so it is refused from
    /// its text before anything is.
    NetworkPath,
    /// Nothing is at the path, so a grant would read as a grant of whatever is made there later.
    Missing,
    /// The path is at or inside a credential location the base refuses.
    CredentialLocation,
    /// A request for writing is at, inside or above a place where a write becomes code that runs
    /// later with no profile ([`persistence_locations`]).
    PersistenceLocation,
    /// A refusal an `allowWrite` entry meets as well.
    Rule(Reason),
    /// The person's own `denyRead` or `denyWrite` covers the path.
    Denied,
}

/// Whether `named` spells a network path: two separators, each `\` or `/`, at its start, which is a
/// share (`\\host\share`, `//host/share`), the verbatim form of one (`\\?\UNC\host\share`) or a
/// device (`\\.\pipe\x`), or the native form `\??\UNC\host\share`. The verbatim form of a drive
/// (`\\?\C:\work`, `\??\C:\work`) is spelled as a drive path, as `C:\work` is, and is not one.
/// The text does not say whether a drive letter is a local disk or a mapped share; a name under a
/// letter is judged as every other drive path is.
///
/// Windows connects to the host a network path names when the path is canonicalized, opened or
/// asked about, so a path that is one is refused before any of those is done to it. It is judged
/// from the text alone, on every host, so a name is refused alike wherever it is read: a host that
/// separates with `/` only reads `//x` as `/x`.
pub fn names_a_network_path(named: &Path) -> bool {
    fn separator(c: char) -> bool {
        c == '\\' || c == '/'
    }
    fn at_a_drive(text: &str) -> bool {
        let mut chars = text.chars();
        chars
            .next()
            .is_some_and(|letter| letter.is_ascii_alphabetic())
            && chars.next() == Some(':')
            && chars.next().is_none_or(separator)
    }
    let text = named.to_string_lossy();
    if let Some(rest) = text
        .strip_prefix(separator)
        .and_then(|rest| rest.strip_prefix(separator))
    {
        let verbatim_drive = rest
            .strip_prefix('?')
            .and_then(|tail| tail.strip_prefix(separator))
            .is_some_and(at_a_drive);
        return !verbatim_drive;
    }
    text.strip_prefix(separator)
        .and_then(|rest| rest.strip_prefix("??"))
        .and_then(|rest| rest.strip_prefix(separator))
        .is_some_and(|tail| !at_a_drive(tail))
}

/// The path a request names as the sandbox will be told it, or why it cannot be granted.
///
/// The refusals of an `allowWrite` entry apply to a request for reading as well as for writing: no
/// filesystem root, home directory or directory above it, no `~/.ssh` or state directory, no
/// climbing, and a link is judged where it leads. A request is also refused at or inside any
/// credential location the base refuses, which a row would otherwise lift, for writing at, inside
/// or above a persistence location, and where the person's own deny lists cover it. The path must
/// exist and must not hold a wildcard. A network path is refused from its text, before the file
/// system is asked about it. `moved` is the state directory in force where it is not under `home`,
/// and it is refused as `~/.bravebot` is.
pub fn judged_request(
    named: &Path,
    write: bool,
    home: Option<&Path>,
    moved: Option<&Path>,
    person: &Rules,
) -> Result<PathBuf, RequestRefusal> {
    judged_request_through(
        named,
        write,
        home,
        moved,
        person,
        |here| fs::canonicalize(here),
        Path::exists,
    )
}

/// [`judged_request`] with the two calls it makes to ask the file system about the path a request
/// names a parameter (`canonicalize` and `exists`), so a test can record whether it was asked
/// anything before a refusal. The helpers it calls after the network-path check read the file
/// system themselves and are not covered by the parameters.
fn judged_request_through(
    named: &Path,
    write: bool,
    home: Option<&Path>,
    moved: Option<&Path>,
    person: &Rules,
    canonicalize: impl Fn(&Path) -> io::Result<PathBuf>,
    exists: impl Fn(&Path) -> bool,
) -> Result<PathBuf, RequestRefusal> {
    if names_a_network_path(named) {
        return Err(RequestRefusal::NetworkPath);
    }
    let home = resolved_through(home.ok_or(RequestRefusal::NoHome)?, &canonicalize);
    if names_a_wildcard(named) {
        return Err(RequestRefusal::Wildcard);
    }
    let mut parts = named.components();
    let spelled = match parts.next() {
        Some(Component::Normal(first)) if first == "~" => home.join(parts.as_path()),
        _ => named.to_path_buf(),
    };
    if !spelled.is_absolute() {
        return Err(RequestRefusal::NotAbsolute);
    }
    if spelled
        .components()
        .any(|part| part == Component::ParentDir)
    {
        return Err(RequestRefusal::Rule(Reason::Climbs));
    }
    let path = resolved_through(&spelled, &canonicalize);
    if let Some(reason) = refused_for_adding_reach(&path, Some(&home), moved, write) {
        return Err(RequestRefusal::Rule(reason));
    }
    if confines_nothing(&path, Some(&home)) {
        return Err(RequestRefusal::Rule(Reason::ConfinesNothing));
    }
    match meets_a_refused_location(&path, &home, moved, write) {
        Some(Place::Credential) => return Err(RequestRefusal::CredentialLocation),
        Some(Place::Persistence) => return Err(RequestRefusal::PersistenceLocation),
        None => {}
    }
    if !exists(&path) {
        return Err(RequestRefusal::Missing);
    }
    match denies(person, &path, write) {
        true => Err(RequestRefusal::Denied),
        false => Ok(path),
    }
}

/// Whether `path` is at or inside `location`, or `location` is inside `path`, whichever spelling
/// each is in ([`under`]): a resolved path keeps the `\\?\` prefix where it is too long for the
/// ordinary spelling, and a location the same length as its ancestor does not.
fn meets(path: &Path, location: &Path) -> bool {
    under(path, location) || under(location, path)
}

/// The kind of refused place a request meets.
#[derive(Debug, PartialEq, Eq)]
enum Place {
    Credential,
    Persistence,
}

/// The refused place the resolved `path` meets, in the spelling it has under `home` and where its
/// links lead: a credential directory that is a link into a dotfiles repository resolves there, and
/// so does `path`. A credential location is refused for a read and a write. A persistence location
/// is refused for a write only.
fn meets_a_refused_location(
    path: &Path,
    home: &Path,
    moved: Option<&Path>,
    write: bool,
) -> Option<Place> {
    if credential_spellings_for(home, moved, reads_readable_state(path, home, moved, write))
        .iter()
        .any(|location| meets(path, location))
    {
        return Some(Place::Credential);
    }
    (write
        && persistence_spellings(home)
            .iter()
            .any(|location| meets(path, location)))
    .then_some(Place::Persistence)
}

/// Whether a name of `path` holds `*` or `?`. Only a name counts (`Component::Normal`): the root and
/// a Windows prefix such as `\\?\C:`, which a resolved path carries and which holds a `?`, are not
/// names. A pure function of the path: nothing is read from the file system.
pub fn names_a_wildcard(path: &Path) -> bool {
    path.components()
        .any(|part| matches!(part, Component::Normal(name) if name.to_string_lossy().contains(['*', '?'])))
}

/// Whether the person's own `denyRead` covers `path`, or `denyWrite` too where `write` is set. The
/// comparison `judged_request` makes, for a caller with no home directory to judge the rest of a
/// request against: an entry that is an absolute path needs none.
pub fn denies(person: &Rules, path: &Path, write: bool) -> bool {
    person.in_force().any(|item| {
        let covers = match item.list {
            List::DenyRead => true,
            List::DenyWrite => write,
            List::AllowRead | List::AllowWrite => false,
        };
        covers
            && matches!(&item.state, State::InForce(paths)
                if paths.iter().any(|denied| starts_with_folded(path, denied)))
    })
}

/// The rows that reach every path a request for writing would be granted for, which is every path
/// on the machine except the ones [`judged_request`] refuses (SANDBOX-28).
///
/// A row is the whole of a path with nothing refused beneath it. Where a refusal lies beneath a
/// directory, that directory is its entries, each judged the same way, so `/`, the directories
/// above `home`, `home` itself and each directory that holds a credential location keep their
/// entries writable and take no new entry of their own. The refusals are each credential location,
/// `~/.ssh` and the state directory among them, and each persistence location, in the spelling
/// `home` has and where its links lead. A link is not a row: it is judged where it leads, which is a row or a refusal in its own right.
///
/// Decided from the names in the directories it lists and from `home`. Nothing a program wrote or
/// printed is among its inputs, and what the person's own `denyRead` and `denyWrite` lists cover is
/// taken out afterwards by [`Rules::apply`].
pub fn writable_without_a_request(home: &Path, moved: Option<&Path>) -> Vec<PathBuf> {
    let mut held: Vec<PathBuf> = Vec::new();
    for home in [home.to_path_buf(), resolved(home)] {
        held.extend(credential_rows(&home, moved));
        held.extend(persistence_locations(&home));
    }
    held.sort();
    held.dedup();
    let held = with_their_resolved_spelling(&held);
    let mut rows = Vec::new();
    // Each row is an entry a listing produced and not a path anybody named, so a root that cannot
    // be listed leaves none.
    let _ = spread_around(Path::new("/"), &held, &mut rows);
    rows.sort();
    rows.dedup();
    rows
}

/// Every credential location the base refuses on any platform: the rows of the four tables under
/// `home`, the state directory in force where it is elsewhere ([`crate::base::moved_state_directory`])
/// and the machine-wide keychain directory.
fn credential_rows<'a>(
    home: &'a Path,
    moved: Option<&'a Path>,
) -> impl Iterator<Item = PathBuf> + 'a {
    crate::base::every_credential_directory()
        .map(|row| home.join(row))
        .chain(crate::base::moved_state_directory(home, moved))
        .chain(std::iter::once(PathBuf::from(
            crate::base::MACOS_SYSTEM_KEYCHAINS,
        )))
}

/// Each [`credential_rows`] location in the spelling it has under `home` and where its links lead.
fn credential_spellings(home: &Path, moved: Option<&Path>) -> Vec<PathBuf> {
    credential_spellings_for(home, moved, false)
}

/// [`credential_spellings`], without the state directory where `reading_state` says the path being
/// judged is a read of an entry of it that a stage reads.
fn credential_spellings_for(
    home: &Path,
    moved: Option<&Path>,
    reading_state: bool,
) -> Vec<PathBuf> {
    let states = state_directories(home, moved);
    credential_rows(home, moved)
        .filter(|location| !(reading_state && states.contains(location)))
        .flat_map(|location| [resolved(&location), location])
        .collect()
}

/// Whether `path`, already resolved, is a read of the state directory's entries that a stage reads
/// ([`readable_state_locations`](crate::base::readable_state_locations)). Compared against the
/// home and the moved state directory as named and as resolved, and never against where an
/// entry's own links lead, so a link named like an entry cannot make the rest of the directory
/// read.
pub(crate) fn reads_readable_state(
    path: &Path,
    home: &Path,
    moved: Option<&Path>,
    write: bool,
) -> bool {
    !write
        && [home.to_path_buf(), resolved(home)].iter().any(|home| {
            [moved.map(Path::to_path_buf), moved.map(resolved)]
                .iter()
                .any(|moved| {
                    crate::base::readable_state_locations(home, moved.as_deref())
                        .iter()
                        .any(|place| under(path, place))
                })
        })
}

/// The places under the home directory where a write becomes code that runs later as the account
/// with no profile around it: what a shell or an X session reads as it starts or ends, the per-user
/// jobs launchd, systemd and a desktop session start, the variables systemd sets for every program
/// of the account, git's own configuration, whose `core.fsmonitor`, `core.pager`, `!` aliases
/// and credential helpers git runs, and the link handler a desktop's opener reads: the user
/// `mimeapps.list`, the lists named for a desktop (GLib reads one for each name in
/// `XDG_CURRENT_DESKTOP`, so the common desktops are listed, and a name outside them is not), and
/// the directory of `.desktop` files they point at.
const PERSISTENCE_LOCATIONS: &[&str] = &[
    ".zshenv",
    ".zprofile",
    ".zshrc",
    ".zlogin",
    ".zlogout",
    ".bash_profile",
    ".bash_login",
    ".bashrc",
    ".bash_aliases",
    ".bash_logout",
    ".profile",
    ".config/fish",
    ".xprofile",
    ".xsessionrc",
    "Library/LaunchAgents",
    ".config/systemd/user",
    ".config/autostart",
    ".config/environment.d",
    ".gitconfig",
    ".config/git/config",
    ".config/mimeapps.list",
    ".local/share/applications",
    ".config/gnome-mimeapps.list",
    ".config/gnome-classic-mimeapps.list",
    ".config/gnome-flashback-mimeapps.list",
    ".config/ubuntu-mimeapps.list",
    ".config/kde-mimeapps.list",
    ".config/xfce-mimeapps.list",
    ".config/cinnamon-mimeapps.list",
    ".config/x-cinnamon-mimeapps.list",
    ".config/mate-mimeapps.list",
    ".config/unity-mimeapps.list",
    ".config/pantheon-mimeapps.list",
    ".config/budgie-mimeapps.list",
    ".config/lxqt-mimeapps.list",
    ".config/lxde-mimeapps.list",
    ".config/deepin-mimeapps.list",
    ".config/dde-mimeapps.list",
    ".config/cosmic-mimeapps.list",
    ".config/enlightenment-mimeapps.list",
    ".config/ukui-mimeapps.list",
    ".config/sway-mimeapps.list",
    ".config/hyprland-mimeapps.list",
    ".config/i3-mimeapps.list",
];

/// Each place under `home` that a stage is refused writing wherever a row would otherwise reach it
/// (SANDBOX-18, SANDBOX-28). They are read as the rest of the home directory is.
pub fn persistence_locations(home: &Path) -> Vec<PathBuf> {
    PERSISTENCE_LOCATIONS
        .iter()
        .map(|name| home.join(name))
        .collect()
}

/// Each [`persistence_locations`] place in the spelling it has under `home` and where its links
/// lead, since a shell startup file is often a link into a repository of dotfiles.
fn persistence_spellings(home: &Path) -> Vec<PathBuf> {
    persistence_locations(home)
        .into_iter()
        .flat_map(|location| [resolved(&location), location])
        .collect()
}

/// Whether `path`, in the form the caller resolved, is a [`persistence_locations`] place or lies
/// inside one, each place compared in the spelling it has under `home` and where its links lead.
pub fn inside_a_persistence_location(path: &Path, home: &Path) -> bool {
    persistence_spellings(home)
        .iter()
        .any(|location| under(path, location))
}

/// Whether `path` is a credential location the base refuses on any platform, or lies inside one.
///
/// A row granted at such a path lifts the refusal on macOS, where an allow at the depth of a deny
/// follows it, so a directory a person adds is judged here before it becomes a row. The location
/// is compared in the spelling it has under `home` and where its links lead, which includes a
/// `home` that is itself a link; `path` is the form the caller resolved. A directory that holds a
/// location, the home directory among them, is not inside one: the refusals beneath it still
/// hold.
pub fn inside_a_credential_location(path: &Path, home: &Path, moved: Option<&Path>) -> bool {
    inside_a_credential_location_for(path, home, moved, true)
}

/// [`inside_a_credential_location`] for an access that is a write where `write` is set. A read of an
/// entry of the state directory that a stage reads is not inside the state directory's location,
/// and every other location still counts.
pub fn inside_a_credential_location_for(
    path: &Path,
    home: &Path,
    moved: Option<&Path>,
    write: bool,
) -> bool {
    let states = state_directories(home, moved);
    let reading_state = reads_readable_state(path, home, moved, write);
    credential_rows(home, moved)
        .filter(|location| !(reading_state && states.contains(location)))
        .any(|location| under(path, &location) || under(path, &resolved(&location)))
}

/// `rows` without those that are, hold or lie inside a credential location the base refuses on
/// any platform, each location compared in the spelling it has under `home` and where its links
/// lead.
///
/// Each location is resolved once for all the rows. Asking [`inside_a_credential_location`] of
/// every row resolves every location again for each of them.
pub fn outside_every_credential_location(
    rows: Vec<PathBuf>,
    home: &Path,
    moved: Option<&Path>,
) -> Vec<PathBuf> {
    let spellings = credential_spellings(home, moved);
    rows.into_iter()
        .filter(|row| {
            !spellings
                .iter()
                .any(|location| under(row, location) || under(location, row))
        })
        .collect()
}

/// Whether the place `path` leads to is clear of every credential location and every persistence
/// location: it is not one, does not lie inside one, and is not a directory that holds one
/// (SANDBOX-15, SANDBOX-18).
///
/// `path` is resolved through its links, so a name that has become a link to `~/.ssh`, to a shell
/// startup file or to the home directory is not clear. Each location is compared in the spelling
/// it has under `home` and where its links lead. This asks the file system for every location, so
/// a caller asks it of a name that has a link in it and not of every row of a fixed table.
pub fn clear_of_every_refused_location(path: &Path, home: &Path, moved: Option<&Path>) -> bool {
    let at = resolved(path);
    !credential_spellings(home, moved)
        .into_iter()
        .chain(persistence_spellings(home))
        .any(|location| under(&at, &location) || under(&location, &at))
}

/// The entries another entry decides: an allow at a path a refusal names, and an allow at or
/// beneath a refusal the managed layer wrote.
fn overridden(rules: &Rules) -> Vec<usize> {
    let paths = |item: &Item| match &item.state {
        State::InForce(paths) => paths.clone(),
        State::Refused(_) => Vec::new(),
    };
    let mut out = Vec::new();
    for (at, item) in rules.items.iter().enumerate() {
        if item.list.is_a_denial() || !matches!(item.state, State::InForce(_)) {
            continue;
        }
        let mine = paths(item);
        let written = item.list.is_a_write();
        let beaten = rules.items.iter().any(|other| {
            if !other.list.is_a_denial() {
                return false;
            }
            // A write row is read as well, so a refusal of reads is a refusal of it; a read row is
            // not touched by a refusal of writes.
            let reaches = !matches!((other.list, written), (List::DenyWrite, false));
            reaches
                && paths(other).iter().any(|denied| {
                    mine.iter().any(|path| {
                        same_path_folded(path, denied)
                            || (other.entry.pinned && starts_with_folded(path, denied))
                    })
                })
        });
        if beaten {
            out.push(at);
        }
    }
    out
}

/// An entry's spelling read by name alone: the path it spells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRead {
    /// The entry as a path: its anchor with each name pushed, `.` dropped and each `..` removing
    /// the name before it. Nothing is read from the file system, no link is followed and no
    /// wildcard is expanded, so a `..` after a name that is a link removes the name, and the `*`
    /// and `?` of a pattern are characters of a name.
    pub path: PathBuf,
    /// Whether the spelling names a place of its own, an absolute path or one that starts at the
    /// home directory, so it is read as the same path from every directory.
    pub absolute: bool,
    /// How many components of `path` the anchor holds. A pattern is expanded after them, so a `*`
    /// in the directory the entry is read from is a character and not a wildcard.
    anchored: usize,
    /// Whether the text after the anchor holds `*` or `?`.
    pattern: bool,
}

impl EntryRead {
    /// Whether the spelling held a wildcard that a `..` removed along with the name it was in, so
    /// that `path` holds none.
    ///
    /// An entry is judged as a pattern when its spelling holds a wildcard, whatever the walk leaves.
    /// A write list refuses it, and a read list expands a pattern with no wildcard left in it, which
    /// names nothing, so the entry is not read as the plain path `path` is.
    pub fn lost_its_wildcard(&self) -> bool {
        self.pattern
            && !self
                .path
                .components()
                .skip(self.anchored)
                .any(|part| part.as_os_str().to_string_lossy().contains(['*', '?']))
    }
}

/// Read the spelling of an entry as the sandbox reads it, by name alone, or say why it names no
/// path.
///
/// The one reading of what an entry spells, which [`resolve`] judges the path of. The line a
/// session prints on the way out writes a relative `--sandbox-*` entry as the path this returns, so
/// what that line says is what the sandbox reads.
///
/// The spelling is trimmed. One that starts with a variable is [`Reason::NamesAVariable`], and one
/// that spells a network path is [`Reason::NamesANetworkPath`]. One
/// that starts with `~` alone, or with `~/` or `~\`, is read from `home`, which is whatever the
/// caller names: `None` is [`Reason::NoHome`], and no home directory is looked up here. An absolute
/// one is read as it is, and any other, a name such as `~user` included, from `base`. A `..` of
/// a relative entry removes a name the entry holds, and one with no name left to remove climbs out
/// of `base`; an absolute or home entry has no place to climb from, so a `..` in one is the same
/// [`Reason::Climbs`].
pub fn read_entry(spelled: &str, home: Option<&Path>, base: &Path) -> Result<EntryRead, Reason> {
    let spelled = spelled.trim();
    if starts_with_a_variable(spelled) {
        return Err(Reason::NamesAVariable);
    }
    if names_a_network_path(Path::new(spelled)) {
        return Err(Reason::NamesANetworkPath);
    }
    let (anchor, rest, absolute) = match spelled.strip_prefix('~') {
        Some("") => (home.ok_or(Reason::NoHome)?.to_path_buf(), "", true),
        Some(after) if after.starts_with(['/', '\\']) => (
            home.ok_or(Reason::NoHome)?.to_path_buf(),
            after.trim_start_matches(['/', '\\']),
            true,
        ),
        _ if Path::new(spelled).is_absolute() => (PathBuf::new(), spelled, true),
        _ => (base.to_path_buf(), spelled, false),
    };
    let mut path = if anchor.as_os_str().is_empty() {
        PathBuf::new()
    } else {
        anchor.clone()
    };
    let mut climbed = 0usize;
    for part in Path::new(rest).components() {
        match part {
            Component::Prefix(_) | Component::RootDir => path.push(part.as_os_str()),
            Component::CurDir => {}
            Component::Normal(name) => {
                path.push(name);
                climbed += 1;
            }
            Component::ParentDir => {
                // Judged against where the entry is read from, which is the only place a relative
                // entry can be said to escape; an absolute one has no such place.
                if absolute || climbed == 0 {
                    return Err(Reason::Climbs);
                }
                path.pop();
                climbed -= 1;
            }
        }
    }
    Ok(EntryRead {
        path,
        absolute,
        anchored: anchor.components().count(),
        pattern: rest.contains(['*', '?']),
    })
}

/// Whether `directory` can anchor an absolute spelling of a relative entry, so that the spelling
/// means what the relative entry meant.
///
/// A relative entry is read from `directory`, and `expand` takes the components inside that anchor
/// literally (its `at < anchored` rule), so a `*` or `?` in a name of `directory` is a character of
/// that name. The entry written out as an absolute path has no anchor, so the same `*` or `?` is a
/// wildcard: a write list refuses it ([`Reason::GlobOnAWrite`]) and a read list also matches every
/// sibling name the wildcard meets. The matcher has no way to write a wildcard character as a plain
/// one, so no absolute spelling of the entry names the same place, and it means the right thing only
/// where it is read from `directory`.
///
/// False where a name of `directory` holds `*` or `?`. Only a name counts (`Component::Normal`):
/// the root and a Windows prefix such as `\\?\C:` are not names. A pure function of the path:
/// nothing is read from the file system.
pub fn can_anchor_an_absolute_entry(directory: &Path) -> bool {
    !names_a_wildcard(directory)
}

/// The paths one entry names, or why it names none.
fn one(
    list: List,
    entry: &Entry,
    prelude: Option<Prelude>,
    home: Option<&Path>,
    moved: Option<&Path>,
    base: &Path,
) -> Result<Vec<PathBuf>, Reason> {
    let read = read_entry(&entry.path, home, base)?;
    let wildcard = read.pattern;
    if wildcard && list.is_a_write() {
        return Err(Reason::GlobOnAWrite);
    }
    let named = if wildcard {
        // What a pattern names is judged where it leads, as a path written out is.
        expand(&read.path, read.anchored, list.is_a_denial())?
            .iter()
            .map(|found| resolved(found))
            .collect()
    } else {
        vec![resolved(&read.path)]
    };
    let mut kept = Vec::new();
    for path in named {
        if matches!(list, List::AllowRead | List::AllowWrite)
            && let Some(refusal) = refused_for_adding_reach(&path, home, moved, list.is_a_write())
        {
            if wildcard {
                continue;
            }
            return Err(refusal);
        }
        if list == List::AllowWrite && confines_nothing(&path, home) {
            return Err(Reason::ConfinesNothing);
        }
        if matches!(list, List::AllowRead | List::AllowWrite)
            && prelude == Some(Prelude::Windows)
            && home.is_some_and(|home| holds_a_credential_location(&path, home, moved))
        {
            if wildcard {
                continue;
            }
            return Err(Reason::HoldsCredentials);
        }
        kept.push(path);
    }
    kept.sort();
    kept.dedup();
    Ok(kept)
}

/// Whether an entry starts with a variable the way a shell (`$HOME`, `${HOME}`) or Windows
/// (`%USERPROFILE%`) spells one.
///
/// An entry is read as written and no variable is expanded, so such an entry is a relative path
/// beneath the session's directory that does not exist. A `%` counts only where a second `%` closes
/// the name, since a directory may begin with one.
fn starts_with_a_variable(spelled: &str) -> bool {
    let name_start = |c: char| c.is_ascii_alphabetic() || c == '_';
    if let Some(after) = spelled.strip_prefix('$') {
        return after.starts_with(name_start) || after.starts_with('{');
    }
    if let Some(after) = spelled.strip_prefix('%') {
        return after.starts_with(name_start) && after.contains('%');
    }
    false
}

/// The refusal that applies to a resolved path in a list that adds reach: `~/.ssh` and the state
/// directory, or anything inside either. A read of an entry of the state directory that a stage
/// reads ([`readable_state_locations`](crate::base::readable_state_locations)) is not refused.
fn refused_for_adding_reach(
    path: &Path,
    home: Option<&Path>,
    moved: Option<&Path>,
    write: bool,
) -> Option<Reason> {
    home.and_then(|home| {
        if under(path, &home.join(".ssh")) || under(path, &resolved(&home.join(".ssh"))) {
            Some(Reason::PrivateKey)
        } else if state_directories(home, moved)
            .iter()
            .any(|state| under(path, state) || under(path, &resolved(state)))
            && !reads_readable_state(path, home, moved, write)
        {
            Some(Reason::StateDirectory)
        } else {
            None
        }
    })
}

/// Whether a row at a resolved `path` grants a directory with a credential location beneath it,
/// the location itself excluded.
///
/// A location is compared in the spelling it has under `home` and where its links lead.
fn holds_a_credential_location(path: &Path, home: &Path, moved: Option<&Path>) -> bool {
    credential_locations(Prelude::Windows, home, moved)
        .into_iter()
        .any(|location| {
            [location.clone(), resolved(&location)]
                .iter()
                .any(|spelling| under(spelling, path) && !same_path(spelling, path))
        })
}

/// Whether a write row at a resolved path would be a write row over a filesystem root, the home
/// directory or a directory above it.
fn confines_nothing(path: &Path, home: Option<&Path>) -> bool {
    names_a_filesystem_root(path) || home.is_some_and(|home| home.starts_with(path))
}

/// `path` with the part of it that is on disk resolved through its links, which is where a program
/// opening it would end up, and in the ordinary spelling of a Windows drive path
/// ([`without_verbatim_prefix`]).
pub fn resolved(path: &Path) -> PathBuf {
    resolved_through(path, |here| fs::canonicalize(here))
}

/// [`resolved`] with the call that asks the file system a parameter, so what Windows returns for a
/// path can be given on any host.
fn resolved_through(path: &Path, canonicalize: impl Fn(&Path) -> io::Result<PathBuf>) -> PathBuf {
    let mut missing: Vec<&std::ffi::OsStr> = Vec::new();
    let mut here = path;
    loop {
        if let Ok(found) = canonicalize(here) {
            let mut out = found;
            out.extend(missing.iter().rev());
            return without_verbatim_prefix(out);
        }
        match (here.parent(), here.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                here = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// The longest path, in characters, the ordinary spelling of a Windows path can name.
const MAX_PATH: usize = 260;

/// `path` without the `\\?\` that Windows puts in front of a resolved drive path.
///
/// The prefix means "do not interpret this", and the call that writes a grant onto a path is
/// documented for the ordinary spelling. Left on, a row would also differ in text from the same
/// directory named by the person or found on `PATH`, and a refusal and a grant for one directory
/// would not be found to meet. A network path keeps its prefix, since without it the path names
/// something else, and so does a path too long for the ordinary spelling, which only the prefixed
/// one can name. A path that is not text is returned as it is, since a lossy rendering of it would
/// name another path once the prefix is taken off.
pub fn without_verbatim_prefix(path: PathBuf) -> PathBuf {
    without_verbatim_prefix_up_to(path, MAX_PATH)
}

/// [`without_verbatim_prefix`] for a path of fewer than `longest` characters after the prefix.
fn without_verbatim_prefix_up_to(path: PathBuf, longest: usize) -> PathBuf {
    let stripped = path
        .to_str()
        .and_then(|text| text.strip_prefix(r"\\?\"))
        .filter(|rest| {
            let bytes = rest.as_bytes();
            bytes.len() >= 3
                && rest.len() < longest
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && bytes[2] == b'\\'
        })
        .map(PathBuf::from);
    stripped.unwrap_or(path)
}

/// `path` spelled for a comparison with another: the prefix comes off whatever the length, since
/// the result is compared and never handed to the system, so the limit that keeps a long path
/// nameable does not apply.
fn comparable(path: &Path) -> PathBuf {
    without_verbatim_prefix_up_to(path.to_path_buf(), usize::MAX)
}

/// Whether `path` is at or beneath `ancestor`, whichever spelling each is in.
///
/// A row a stage brings for itself can hold the `\\?\` form and a person's entry does not, and
/// the two name one directory.
pub(crate) fn under(path: &Path, ancestor: &Path) -> bool {
    comparable(path).starts_with(comparable(ancestor))
}

pub(crate) fn same_path(left: &Path, right: &Path) -> bool {
    comparable(left) == comparable(right)
}

/// Whether `path` is at or beneath `denied`, each name compared as written or as the volume that
/// folds case and Unicode form opens it, and a `\\?\` prefix on a drive taken off either whatever
/// the length ([`comparable`]).
///
/// An entry for a path that is not on disk keeps the spelling it was typed in beneath the part that
/// is ([`resolved`]), and a volume such as APFS opens a name made later under every canonically
/// equivalent form of it and in either case, so a byte comparison misses the file once it exists
/// in the other form. The fold is the one a glob is met in ([`matches_folded`]): canonical
/// decomposition, then upper and lower case, which joins `claß` and `class`. A volume that holds
/// the spellings apart (NTFS holds those two apart) is refused more than the entry spells and never
/// less. A name that is not text is compared as the bytes it is, so it is not taken for its lossy
/// lookalike. The prefix is text compared and never handed to the system, so the limit that keeps
/// a long path nameable does not apply to it.
fn starts_with_folded(path: &Path, denied: &Path) -> bool {
    let (path, denied) = (comparable(path), comparable(denied));
    let mut path = path.components();
    denied.components().all(|want| {
        path.next()
            .is_some_and(|have| same_component_folded(have, want))
    })
}

/// Whether `left` and `right` name the same path as [`starts_with_folded`] reads them.
fn same_path_folded(left: &Path, right: &Path) -> bool {
    starts_with_folded(left, right) && starts_with_folded(right, left)
}

fn same_component_folded(left: Component, right: Component) -> bool {
    match (left, right) {
        (Component::Normal(left), Component::Normal(right)) => {
            left == right
                || matches!((left.to_str(), right.to_str()), (Some(left), Some(right))
                    if folded(left) == folded(right))
        }
        (left, right) => left == right,
    }
}

/// `name` in the fold a volume that folds case and Unicode form opens it under ([`units`] joined),
/// so a letter whose case is two letters is the two letters it folds to. The capital sharp s folds
/// to the small one in the first pass and the small one to `ss` in the second, so the fold is
/// taken twice.
fn folded(name: &str) -> String {
    units(&units(name).concat()).concat()
}

/// Every path a pattern names.
///
/// The directory its fixed leading names reach is walked, listing each directory once and not
/// following a link, so the walk is the same listing the Linux backend makes when it grants entry
/// by entry. A pattern that is not met by anything is not an error and names nothing.
///
/// `folding` is whether a name is also met in the other case and the other normalisation form
/// ([`matches_folded`]), which a list that takes reach away asks for and a list that adds it does
/// not.
fn expand(pattern: &Path, anchored: usize, folding: bool) -> Result<Vec<PathBuf>, Reason> {
    let mut fixed = PathBuf::new();
    let mut rest: Vec<String> = Vec::new();
    for (at, part) in pattern.components().enumerate() {
        let text = part.as_os_str().to_string_lossy().into_owned();
        // The directory the pattern is read from is a name and not a pattern, whatever its name has
        // in it, so a `*` in it is a character and not a wildcard.
        if rest.is_empty() && (at < anchored || !text.contains(['*', '?'])) {
            fixed.push(part.as_os_str());
        } else {
            rest.push(text);
        }
    }
    let start = resolved(&fixed);
    let mut out = Vec::new();
    let mut seen = 0usize;
    let mut bound = false;
    let matches: fn(&str, &str) -> bool = match folding {
        true => matches_folded,
        false => matches_name,
    };
    walk(&start, &rest, 0, &mut seen, &mut bound, &mut out, matches);
    match bound {
        true => Err(Reason::TooBroad),
        false => Ok(out),
    }
}

fn walk(
    directory: &Path,
    rest: &[String],
    depth: usize,
    seen: &mut usize,
    bound: &mut bool,
    out: &mut Vec<PathBuf>,
    matches: fn(&str, &str) -> bool,
) {
    let Some((first, after)) = rest.split_first() else {
        return;
    };
    if *bound {
        return;
    }
    if first == "**" {
        // Everything beneath is the directory, as a subpath.
        if after.is_empty() {
            out.push(directory.to_path_buf());
            return;
        }
        walk(directory, after, depth, seen, bound, out, matches);
    }
    if depth >= GLOB_DEPTH_BOUND {
        *bound = true;
        return;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        *seen += 1;
        if *seen > GLOB_ENTRY_BOUND {
            *bound = true;
            return;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let child = entry.path();
        let is_a_directory = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if first == "**" {
            if is_a_directory {
                walk(&child, rest, depth + 1, seen, bound, out, matches);
            }
        } else if matches(first, &name) {
            if after.is_empty() {
                out.push(child);
            } else if is_a_directory {
                walk(&child, after, depth + 1, seen, bound, out, matches);
            }
        }
    }
}

/// Whether `name` is met by `pattern` as written, or once both are in the form a volume that
/// folds case and Unicode form compares names in.
///
/// A volume such as APFS lists a name as it was made and opens it under another case or another
/// canonically equivalent form, so a refusal of `*.pem` has to name `SERVER.PEM`. The fold is the
/// one the trust map compares names under (TRUST-2): canonical decomposition, then upper case and
/// lower case, which joins `\u{17f}` and `s` and the sharp s with two letters, and no compatibility
/// form, accent or space. A `?` in the folded comparison is one letter as a person reads it: the
/// letter with the marks that follow it, a Hangul syllable written as its jamo, or a letter whose
/// case fold is longer than one character, such as the sharp s. The name as written is tried as
/// well, where a `?` is one character of the name as it is stored. A volume that holds two names
/// apart is refused more than the entry spells and never less.
fn matches_folded(pattern: &str, name: &str) -> bool {
    matches_name(pattern, name) || matches_units(&units(pattern), &units(name))
}

/// `text` as the letters a person reads in it, each decomposed with its case folded out, upper case
/// first so a letter whose lower case is itself still meets the letter a volume folds it to, and
/// decomposed again since a case mapping can leave a string undecomposed. A `*` or a `?` is a unit
/// of its own.
fn units(text: &str) -> Vec<String> {
    let mut units: Vec<String> = Vec::new();
    let mut previous_is_wildcard = false;
    for c in crate::canonical::decompose(text).chars() {
        // A combining mark and a Hangul vowel or trailing jamo continue the letter before them.
        let continues =
            crate::canonical::combining_class(c) != 0 || matches!(u32::from(c), 0x1160..=0x11FF);
        match units.last_mut() {
            Some(last) if continues && !previous_is_wildcard => last.push(c),
            _ => units.push(c.to_string()),
        }
        previous_is_wildcard = matches!(c, '*' | '?');
    }
    units
        .into_iter()
        .map(|unit| match unit.as_str() {
            "*" | "?" => unit,
            _ => {
                let cased: String = unit
                    .chars()
                    .flat_map(char::to_uppercase)
                    .flat_map(char::to_lowercase)
                    .collect();
                crate::canonical::decompose(&cased)
            }
        })
        .collect()
}

/// [`matches_name`] over units: a `*` is any run of them and a `?` is one. A letter meets the
/// letters it folds to as a whole, so the sharp s, one unit folded to `ss`, meets the two units
/// `s` and `s`.
fn matches_units(pattern: &[String], name: &[String]) -> bool {
    let (mut p, mut n) = (0, 0);
    let (mut star, mut resume) = (None, 0);
    while n < name.len() {
        let literal = if p < pattern.len() && pattern[p] != "*" && pattern[p] != "?" {
            literal_run(pattern, p, name, n)
        } else {
            None
        };
        if p < pattern.len() && pattern[p] == "*" {
            star = Some(p);
            resume = n;
            p += 1;
        } else if p < pattern.len() && pattern[p] == "?" {
            p += 1;
            n += 1;
        } else if let Some((pattern_units, name_units)) = literal {
            p += pattern_units;
            n += name_units;
        } else if let Some(at) = star {
            p = at + 1;
            resume += 1;
            n = resume;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|unit| unit == "*")
}

/// How many units of `pattern` from `p` and of `name` from `n` spell the same folded text, when
/// the units there differ in how they split it: the one that is a prefix of the other takes the
/// units after it until both are the same length. None when they never spell the same text, and a
/// pattern run stops at a wildcard.
fn literal_run(pattern: &[String], p: usize, name: &[String], n: usize) -> Option<(usize, usize)> {
    let (mut from_pattern, mut from_name) = (pattern[p].clone(), name[n].clone());
    let (mut pattern_units, mut name_units) = (1, 1);
    loop {
        if from_pattern == from_name {
            return Some((pattern_units, name_units));
        }
        if from_pattern.len() < from_name.len() && from_name.starts_with(&from_pattern) {
            let next = pattern.get(p + pattern_units)?;
            if next == "*" || next == "?" {
                return None;
            }
            from_pattern.push_str(next);
            pattern_units += 1;
        } else if from_name.len() < from_pattern.len() && from_pattern.starts_with(&from_name) {
            from_name.push_str(name.get(n + name_units)?);
            name_units += 1;
        } else {
            return None;
        }
    }
}

/// Whether `name` is met by `pattern`, where `*` is any run of characters and `?` is one.
fn matches_name(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut p, mut n) = (0, 0);
    let (mut star, mut resume) = (None, 0);
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) && pattern[p] != '*' {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            resume = n;
            p += 1;
        } else if let Some(at) = star {
            p = at + 1;
            resume += 1;
            n = resume;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::scratch_dir;

    /// An empty directory of this name, made new so a leftover of an earlier run is not in it.
    fn fresh(name: &str) -> PathBuf {
        let dir = scratch_dir(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry(path: &str) -> Entry {
        Entry {
            path: path.to_string(),
            by: None,
            pinned: false,
            from_a_checkout: false,
        }
    }

    fn pinned(path: &str) -> Entry {
        Entry {
            pinned: true,
            from_a_checkout: false,
            ..entry(path)
        }
    }

    fn only(list: List, path: &str) -> Lists {
        let mut lists = Lists::default();
        let entries = vec![entry(path)];
        match list {
            List::AllowRead => lists.allow_read = entries,
            List::DenyRead => lists.deny_read = entries,
            List::AllowWrite => lists.allow_write = entries,
            List::DenyWrite => lists.deny_write = entries,
        }
        lists
    }

    fn refusal_of(rules: &Rules) -> Option<Reason> {
        rules.refused().map(|(_, reason)| reason).next()
    }

    /// The pattern is the whole of what a name has to meet: `*` runs over any characters including
    /// none, `?` is exactly one, and neither is looser than that.
    #[test]
    fn a_name_is_met_by_a_star_and_a_question_mark_and_nothing_looser() {
        assert!(matches_name("*.env", ".env"));
        assert!(matches_name("*.env", "prod.env"));
        assert!(!matches_name("*.env", "prod.env.bak"));
        assert!(matches_name("id_?sa", "id_rsa"));
        assert!(!matches_name("id_?sa", "id_sa"));
        assert!(matches_name("a*b*c", "aXXbYYc"));
        assert!(!matches_name("a*b*c", "aXXbYY"));
        assert!(matches_name("*", ""));
    }

    /// An entry is read as absolute, from the home directory, or from the session's directory, and
    /// a relative one that climbs out of it is refused rather than read from somewhere else.
    #[test]
    fn an_entry_is_read_from_where_its_spelling_says() {
        let home = fresh("rules-spelling-home");
        let base = fresh("rules-spelling-base");
        let rules = |list, path: &str| resolve(&only(list, path), Some(&home), None, &base);
        let path_of = |rules: &Rules| match &rules.items()[0].state {
            State::InForce(paths) => paths[0].clone(),
            State::Refused(reason) => panic!("refused: {reason:?}"),
        };
        assert_eq!(
            path_of(&rules(List::DenyRead, "~/notes")),
            resolved(&home).join("notes")
        );
        assert_eq!(
            path_of(&rules(List::DenyRead, "sub/../secrets")),
            resolved(&base).join("secrets")
        );
        assert_eq!(
            refusal_of(&rules(List::DenyRead, "../outside")),
            Some(Reason::Climbs)
        );
        assert_eq!(
            refusal_of(&rules(List::DenyRead, "sub/../../outside")),
            Some(Reason::Climbs)
        );
        assert_eq!(
            refusal_of(&rules(List::DenyRead, "/etc/../root")),
            Some(Reason::Climbs)
        );
        assert_eq!(
            refusal_of(&resolve(&only(List::DenyRead, "~/x"), None, None, &base)),
            Some(Reason::NoHome)
        );
    }

    /// SANDBOX-25: the walk of an entry's spelling is one function, [`read_entry`], by name alone, so
    /// the path an entry is read as can be named without a session. Each value is read from the
    /// directory `/work` with `/home/me` as the home directory, and the table holds what decides the
    /// walk: a `..` that removes a name the entry holds, one with no name left to remove (it climbs),
    /// a `.`, a trailing slash, white space, an absolute entry, the three spellings that start at the
    /// home directory, a variable, a glob, and a `..` that removes the name holding a wildcard. A
    /// `..` kept in place instead of removed, an entry that climbs that is accepted, a `~` read
    /// from the base or an absolute entry read from it are the regressions it rejects.
    #[cfg(unix)]
    #[test]
    fn an_entry_is_read_by_name_to_the_absolute_path_it_spells() {
        let base = Path::new("/work");
        let home = Path::new("/home/me");
        // (spelled, the path, whether a `..` removed the only name that held a wildcard)
        let read = |spelled: &str, home: Option<&Path>| {
            read_entry(spelled, home, base)
                .map(|read| (read.path.clone(), read.lost_its_wildcard()))
        };
        let at = |path: &str, lost: bool| Ok((PathBuf::from(path), lost));
        for (spelled, expected) in [
            ("x.json", at("/work/x.json", false)),
            ("sub/../x", at("/work/x", false)),
            ("./x", at("/work/x", false)),
            ("a/b/../../c", at("/work/c", false)),
            ("x/", at("/work/x", false)),
            ("  sub/../x ", at("/work/x", false)),
            ("a/./b", at("/work/a/b", false)),
            ("", at("/work", false)),
            ("g/*/x", at("/work/g/*/x", false)),
            ("a/*/*/../x", at("/work/a/*/x", false)),
            ("a/*/../x", at("/work/a/x", true)),
            ("a/?/../x", at("/work/a/x", true)),
            ("..", Err(Reason::Climbs)),
            ("../x", Err(Reason::Climbs)),
            ("sub/../../x", Err(Reason::Climbs)),
            ("a/*/../../../x", Err(Reason::Climbs)),
            ("~user/x", at("/work/~user/x", false)),
            ("%100/x", at("/work/%100/x", false)),
            ("/abs/p", at("/abs/p", false)),
            ("/abs/../p", Err(Reason::Climbs)),
            ("~", at("/home/me", false)),
            ("~/notes", at("/home/me/notes", false)),
            ("~\\notes", at("/home/me/notes", false)),
            ("~/a/../b", Err(Reason::Climbs)),
            ("$HOME/x", Err(Reason::NamesAVariable)),
            ("${HOME}/x", Err(Reason::NamesAVariable)),
            ("%USERPROFILE%/x", Err(Reason::NamesAVariable)),
        ] {
            assert_eq!(read(spelled, Some(home)), expected, "{spelled:?}");
        }
        // No home directory is named, and none is looked up: a home entry is refused for it.
        for spelled in ["~", "~/notes", "~\\notes"] {
            assert_eq!(read(spelled, None), Err(Reason::NoHome), "{spelled:?}");
        }
        assert_eq!(read("x/../y", None), at("/work/y", false));
        // An absolute entry and one that starts at the home directory are read as the same path from
        // every directory, and nothing else is.
        for (spelled, absolute) in [
            ("x", false),
            ("sub/../x", false),
            ("~user/x", false),
            ("/abs/p", true),
            ("~", true),
            ("~/notes", true),
            ("~\\notes", true),
        ] {
            let read = read_entry(spelled, Some(home), base).unwrap();
            assert_eq!(read.absolute, absolute, "{spelled:?}");
        }
    }

    /// The path [`one`] judges is the path [`read_entry`] returns, and the refusal is the one it
    /// returns, so the sandbox holds no second walk. Each value is put through `resolve` in a list
    /// that expands nothing it is not told to, and the in-force path is the walk's, resolved. A walk
    /// in `one` that differed from [`read_entry`] (a `..` that does not remove, an entry that
    /// climbs and is accepted) is the regression it rejects.
    #[cfg(unix)]
    #[test]
    fn the_sandbox_judges_the_path_the_reading_returns_and_refuses_for_the_reason_it_gives() {
        let home = fresh("rules-reading-home");
        let base = fresh("rules-reading-base");
        for spelled in [
            "x.json",
            "sub/../x",
            "./x",
            "a/b/../../c",
            "x/",
            "  sub/../x ",
            "..",
            "../x",
            "sub/../../x",
            "~/notes",
            "~/a/../b",
            "$HOME/x",
            "/abs/p",
            "/abs/../p",
        ] {
            let read = read_entry(spelled, Some(&home), &base);
            let judged = resolve(&only(List::DenyRead, spelled), Some(&home), None, &base);
            let expected = match &read {
                Ok(read) => State::InForce(vec![resolved(&read.path)]),
                Err(reason) => State::Refused(*reason),
            };
            assert_eq!(judged.items()[0].state, expected, "{spelled:?}");
        }
        // An entry whose `..` removes the only name that held a wildcard is judged as a pattern: a
        // write list refuses it, and a read list expands a pattern with no wildcard left, which
        // names nothing, so the entry is in force over no path.
        let read = read_entry("a/*/../x", Some(&home), &base).unwrap();
        assert!(read.lost_its_wildcard());
        for (list, expected) in [
            (List::AllowRead, State::InForce(Vec::new())),
            (List::DenyRead, State::InForce(Vec::new())),
            (List::AllowWrite, State::Refused(Reason::GlobOnAWrite)),
            (List::DenyWrite, State::Refused(Reason::GlobOnAWrite)),
        ] {
            let judged = resolve(&only(list, "a/*/../x"), Some(&home), None, &base);
            assert_eq!(judged.items()[0].state, expected, "{list:?}");
        }
    }

    /// SANDBOX-25: a directory anchors an absolute spelling of a relative entry only where no name in
    /// it holds `*` or `?`. The table has a plain directory, a wildcard in the last name and in an
    /// earlier one, each of the two characters alone, the root, a relative path, and characters
    /// other glob syntaxes use that this matcher reads as plain (`[`, `{`, `%`). A check of `*`
    /// alone, of `?` alone, of the last name alone, or one that is false for every directory is the
    /// regression it rejects.
    #[test]
    fn a_directory_anchors_an_absolute_entry_only_where_no_name_in_it_holds_a_wildcard() {
        for (directory, expected) in [
            ("/work", true),
            ("/work/ok/sub", true),
            ("/", true),
            ("/work/a.b", true),
            ("/work/[ab]", true),
            ("/work/{a,b}", true),
            ("/work/100%", true),
            ("/work/a?b", false),
            ("/work/a*", false),
            ("/work/a?b/sub", false),
            ("/work/a*/sub", false),
            ("/work/*", false),
            ("/work/?", false),
            ("/?/work", false),
            ("relative/a*b", false),
        ] {
            assert_eq!(
                can_anchor_an_absolute_entry(Path::new(directory)),
                expected,
                "{directory}"
            );
        }
    }

    /// A name of a path holds a wildcard where one of its own names holds `*` or `?`, in whichever
    /// name it stands. The root and a Windows prefix are not names, so a resolved drive path such as
    /// `\\?\C:\work\file`, which holds a `?` in its prefix, holds none. A request for a path holding
    /// a wildcard is refused as one, and an ordinary path is not. The regression it rejects is only
    /// the last name read (a wildcard in a directory would be missed). It cannot tell the check from a
    /// scan of the whole text of the path, since the two agree on every path a unix host can build;
    /// `a_windows_prefix_does_not_count_as_a_name_holding_a_wildcard` is the test that does, and it
    /// builds only on Windows.
    #[test]
    fn a_name_holds_a_wildcard_only_in_a_name_of_the_path() {
        for (path, expected) in [
            ("/", false),
            ("/work/file.txt", false),
            ("/work/*", true),
            ("/work/a?b/file", true),
            ("/*/file", true),
            ("/work/dir/*.txt", true),
            ("relative/a?", true),
        ] {
            assert_eq!(names_a_wildcard(Path::new(path)), expected, "{path}");
        }
        let home = fresh("wildcard-names-home");
        let rules = Rules::none();
        for starred in ["*", "a?b", "*/x"] {
            assert_eq!(
                judged_request(&home.join(starred), false, Some(&home), None, &rules),
                Err(RequestRefusal::Wildcard),
                "{starred}"
            );
        }
    }

    /// A Windows prefix is not a name: `\\?\C:` holds a `?` and is not a wildcard component, and a
    /// name after it that holds one is. A path with a prefix cannot be built on another platform.
    #[cfg(windows)]
    #[test]
    fn a_windows_prefix_does_not_count_as_a_name_holding_a_wildcard() {
        for (path, expected) in [
            (r"\\?\C:\work\file.txt", false),
            (r"\\?\C:\work\a?b", true),
            (r"\\?\UNC\server\share\a*\work", true),
        ] {
            assert_eq!(names_a_wildcard(Path::new(path)), expected, "{path}");
        }
        for (directory, expected) in [
            (r"\\?\C:\work", true),
            (r"\\?\C:\work\ok\sub", true),
            (r"\\?\UNC\server\share\work", true),
            (r"\\?\C:\work\a?b", false),
            (r"\\?\C:\work\a*", false),
            (r"\\?\UNC\server\share\a*\work", false),
        ] {
            assert_eq!(
                can_anchor_an_absolute_entry(Path::new(directory)),
                expected,
                "{directory}"
            );
        }
    }

    /// `can_anchor_an_absolute_entry` says what the sandbox does: for each directory, the entry `x`
    /// read from it and the absolute entry for the same path read from another directory come to
    /// the same state in all four lists exactly where the function is true. The directories are real,
    /// with sibling directories the wildcard of a name meets and a wildcard in a name that is not the
    /// last, so a read list that matches a sibling and a write list that refuses a pattern are both
    /// seen. The regression it rejects is a function that is true for a directory whose absolute
    /// spelling the sandbox reads as another path or refuses, or false for one that it reads the
    /// same, which would drop an entry that could have been written out.
    #[cfg(unix)]
    #[test]
    fn the_absolute_spelling_of_an_entry_is_read_the_same_exactly_where_the_directory_can_anchor_it()
     {
        let top = fresh("rules-anchor-wildcard");
        let home = fresh("rules-anchor-wildcard-home");
        assert!(
            can_anchor_an_absolute_entry(&top),
            "the scratch holds a wildcard: {top:?}"
        );
        for name in ["plain", "a?b", "a*", "a?b/sub", "aXb", "aYY", "aXb/sub"] {
            fs::create_dir_all(top.join(name).join("x")).unwrap();
        }
        let state = |list: List, spelled: &str, base: &Path| -> State {
            resolve(&only(list, spelled), Some(&home), None, base).items()[0]
                .state
                .clone()
        };
        for (name, anchors) in [
            ("plain", true),
            ("a?b", false),
            ("a*", false),
            ("a?b/sub", false),
        ] {
            let directory = top.join(name);
            let absolute = directory.join("x").display().to_string();
            for list in [
                List::AllowRead,
                List::DenyRead,
                List::AllowWrite,
                List::DenyWrite,
            ] {
                let typed = state(list, "x", &directory);
                let written_out = state(list, &absolute, &top);
                assert_eq!(
                    typed == written_out,
                    anchors,
                    "{name} {list:?}: {typed:?} against {written_out:?}"
                );
                assert_eq!(can_anchor_an_absolute_entry(&directory), anchors, "{name}");
            }
        }
    }

    /// SANDBOX-25: an entry that starts with a variable names a directory no program has, since no
    /// variable is expanded, so it is not in force and says why. The same text read as a relative
    /// path would be a directory beneath the session's that does not exist, and a `denyWrite` of it
    /// would protect nothing.
    ///
    /// Every list, because a refusal that held in one and not in another is the failure. The controls
    /// are the spellings that are not a variable: a name with a `$` inside it, a `%` with no closing
    /// `%`, a `$` before a digit or a space, and a `./`-prefixed path, each of which is a path that
    /// can exist.
    #[test]
    fn an_entry_that_starts_with_a_variable_is_refused_in_every_list() {
        let home = fresh("rules-variable-home");
        let base = fresh("rules-variable-base");
        for list in [
            List::AllowRead,
            List::DenyRead,
            List::AllowWrite,
            List::DenyWrite,
        ] {
            for spelled in [
                "$HOME/.config/gh",
                "${HOME}/.config/gh",
                "$XDG_CONFIG_HOME",
                "%USERPROFILE%\\.config\\gh",
                "%HOME%/x",
                "  $HOME/.config/gh",
            ] {
                let rules = resolve(&only(list, spelled), Some(&home), None, &base);
                assert_eq!(
                    refusal_of(&rules),
                    Some(Reason::NamesAVariable),
                    "{spelled} in {list:?}"
                );
            }
            for spelled in [
                "a$HOME/x",
                "./$HOME/x",
                "%100/x",
                "100%/x",
                "$5/x",
                "$ x",
                "$",
                "%",
            ] {
                let rules = resolve(&only(list, spelled), Some(&home), None, &base);
                assert_eq!(refusal_of(&rules), None, "{spelled} in {list:?}");
            }
        }
        // A refused refusal holds back nothing, so a caller starting a stage has to know.
        let rules = resolve(
            &only(List::DenyWrite, "$HOME/.config/gh"),
            Some(&home),
            None,
            &base,
        );
        assert!(rules.unapplied_denial().is_some());
    }

    /// SANDBOX-25, #5063: an entry that spells a network path is refused from its text, in every
    /// list, before the file system is asked about it, because Windows connects to the host a
    /// network path names when it resolves the path and a checkout's settings file chooses the
    /// text. On this host `resolved` would turn `//host/share/x` into an ordinary path that is in
    /// force, so a refusal here is the check made from the text and not an answer from the volume.
    ///
    /// The table is the spellings of one path that Windows reads as a share or a device: the two
    /// separators in each mix, the verbatim and native forms of a share, a device, a share with
    /// nothing after the host, a glob beneath a share, and white space before it. The controls are
    /// the spellings that are drive or local paths: the verbatim and native forms of a drive, a
    /// drive path, a path with one separator, and a name that holds two separators further in. The
    /// regressions it rejects: a check that tests only `\\`, one that leaves the `/` spelling or
    /// the verbatim form to the file system, one that refuses the verbatim drive form a resolved
    /// local path is returned in, and one made after `resolved`.
    #[test]
    fn an_entry_that_spells_a_network_path_is_refused_in_every_list_from_its_text() {
        let home = fresh("rules-network-home");
        let base = fresh("rules-network-base");
        let network = [
            r"\\host\share\x",
            "//host/share/x",
            r"\/host/share\x",
            r"/\host\share/x",
            r"\\?\UNC\host\share\x",
            r"//?/UNC/host/share/x",
            r"\\.\pipe\x",
            r"\??\UNC\host\share\x",
            r"\\host",
            r"\\host\share\*",
            r"  \\host\share\x",
        ];
        let local = [
            r"\\?\C:\work",
            r"\??\C:\work",
            r"C:\work",
            r"C:/work",
            "/etc/x",
            r"\x",
            r"a\\b",
            "a//b",
            "~/x",
            "x",
        ];
        for list in [
            List::AllowRead,
            List::DenyRead,
            List::AllowWrite,
            List::DenyWrite,
        ] {
            for spelled in network {
                assert_eq!(
                    read_entry(spelled, Some(&home), &base),
                    Err(Reason::NamesANetworkPath),
                    "{spelled} read by name"
                );
                let rules = resolve(&only(list, spelled), Some(&home), None, &base);
                assert_eq!(
                    refusal_of(&rules),
                    Some(Reason::NamesANetworkPath),
                    "{spelled} in {list:?}"
                );
            }
            for spelled in local {
                assert_ne!(
                    read_entry(spelled, Some(&home), &base),
                    Err(Reason::NamesANetworkPath),
                    "{spelled} read by name"
                );
                let rules = resolve(&only(list, spelled), Some(&home), None, &base);
                assert_ne!(
                    refusal_of(&rules),
                    Some(Reason::NamesANetworkPath),
                    "{spelled} in {list:?}"
                );
            }
        }
        // A refused refusal holds back nothing, so a caller starting a stage has to know.
        for list in [List::DenyRead, List::DenyWrite] {
            let rules = resolve(&only(list, r"\\host\share\x"), Some(&home), None, &base);
            assert!(rules.unapplied_denial().is_some(), "{list:?}");
        }
    }

    /// A glob that cannot be listed within the bound is refused whole, so a `denyRead` over a tree
    /// deeper than the walk goes is not read as the part of it that was listed. The same pattern over
    /// a shallow tree is the control that the refusal comes from the depth.
    #[test]
    fn a_glob_over_a_tree_deeper_than_the_walk_goes_is_refused_and_not_cut_short() {
        let shallow = fresh("rules-too-broad-shallow");
        fs::create_dir_all(shallow.join("a/b")).unwrap();
        fs::write(shallow.join("a/b/prod.env"), "").unwrap();
        let deep = fresh("rules-too-broad-deep");
        let mut at = deep.clone();
        for level in 0..=GLOB_DEPTH_BOUND {
            at = at.join(format!("d{level}"));
        }
        fs::create_dir_all(&at).unwrap();
        fs::write(at.join("prod.env"), "").unwrap();

        let kept = resolve(&only(List::DenyRead, "**/*.env"), None, None, &shallow);
        assert_eq!(refusal_of(&kept), None);
        assert!(
            matches!(&kept.items()[0].state, State::InForce(paths) if paths.len() == 1),
            "the control did not list the file"
        );

        let cut = resolve(&only(List::DenyRead, "**/*.env"), None, None, &deep);
        assert_eq!(refusal_of(&cut), Some(Reason::TooBroad));
        assert!(cut.unapplied_denial().is_some());

        let allowed = resolve(&only(List::AllowRead, "**/*.env"), None, None, &deep);
        assert_eq!(refusal_of(&allowed), Some(Reason::TooBroad));
        assert!(allowed.unapplied_denial().is_none());
    }

    /// A link is judged where it leads, so a link into a credential directory is that directory.
    #[cfg(unix)]
    #[test]
    fn a_link_is_judged_by_where_it_leads() {
        let home = fresh("rules-link-home");
        let base = fresh("rules-link-base");
        fs::create_dir_all(home.join(".aws")).unwrap();
        std::os::unix::fs::symlink(home.join(".aws"), base.join("shortcut")).unwrap();
        let rules = resolve(
            &only(List::DenyRead, "shortcut/config"),
            Some(&home),
            None,
            &base,
        );
        let State::InForce(paths) = &rules.items()[0].state else {
            panic!("refused");
        };
        assert_eq!(paths, &vec![resolved(&home).join(".aws/config")]);
    }

    /// A write row over the home or above it, or over the whole filesystem, confines nothing, and
    /// a row beneath the home is fine.
    #[test]
    fn a_write_row_over_the_home_or_the_root_is_refused() {
        let home = fresh("rules-write-home");
        let base = fresh("rules-write-base");
        let home_text = home.to_string_lossy().into_owned();
        for spelled in ["~", "~/", "/", home_text.as_str()] {
            let rules = resolve(&only(List::AllowWrite, spelled), Some(&home), None, &base);
            assert_eq!(
                refusal_of(&rules),
                Some(Reason::ConfinesNothing),
                "{spelled}"
            );
        }
        let above = home.parent().unwrap().to_string_lossy().into_owned();
        let rules = resolve(&only(List::AllowWrite, &above), Some(&home), None, &base);
        assert_eq!(refusal_of(&rules), Some(Reason::ConfinesNothing));
        let rules = resolve(&only(List::AllowWrite, "~/notes"), Some(&home), None, &base);
        assert_eq!(refusal_of(&rules), None);
        // A refusal of writes at the home is a refusal, not a row.
        let rules = resolve(&only(List::DenyWrite, "~"), Some(&home), None, &base);
        assert_eq!(refusal_of(&rules), None);
    }

    /// No list that adds reach names a private key or the directory holding one.
    #[test]
    fn an_entry_that_adds_reach_inside_ssh_is_refused() {
        let home = fresh("rules-ssh-home");
        let base = fresh("rules-ssh-base");
        for list in [List::AllowRead, List::AllowWrite] {
            for spelled in ["~/.ssh", "~/.ssh/id_ed25519"] {
                let rules = resolve(&only(list, spelled), Some(&home), None, &base);
                assert_eq!(refusal_of(&rules), Some(Reason::PrivateKey), "{spelled}");
            }
        }
        // Holding it back is the point of the table, so a refusal of it stands.
        let rules = resolve(
            &only(List::DenyRead, "~/.ssh/id_rsa"),
            Some(&home),
            None,
            &base,
        );
        assert_eq!(refusal_of(&rules), None);
    }

    /// A Windows container cannot be refused a location inside a directory it is granted, so a row
    /// over the home directory, a directory above it, `~/.config` (which holds `~/.config/gcloud`),
    /// `~/AppData/Local` (which holds the browser profiles and the vault) or
    /// `~/AppData/Roaming/Microsoft` (which holds the data protection keys) would reach what the
    /// table holds back. Elsewhere the refusals hold beneath such a row and the entry stands.
    #[test]
    fn a_row_over_a_directory_holding_a_credential_location_is_refused_on_windows_only() {
        let home = fresh("rules-holds-home");
        let base = fresh("rules-holds-base");
        let above = home.parent().unwrap().to_string_lossy().into_owned();
        for (list, spelled) in [
            (List::AllowRead, "~"),
            (List::AllowRead, "~/"),
            (List::AllowRead, above.as_str()),
            (List::AllowRead, "~/.config"),
            (List::AllowWrite, "~/.config"),
            (List::AllowRead, "~/AppData/Local"),
            (List::AllowWrite, "~/AppData/Local/Google"),
            (List::AllowRead, "~/AppData/Roaming/Microsoft"),
        ] {
            let rules = resolve_for(
                Some(Prelude::Windows),
                &only(list, spelled),
                Some(&home),
                None,
                &base,
            );
            assert_eq!(
                refusal_of(&rules),
                Some(Reason::HoldsCredentials),
                "{list:?} {spelled}"
            );
            for prelude in [Some(Prelude::Linux), Some(Prelude::MacOs), None] {
                let rules = resolve_for(prelude, &only(list, spelled), Some(&home), None, &base);
                assert_eq!(refusal_of(&rules), None, "{prelude:?} {list:?} {spelled}");
            }
        }
        // A directory that holds none, a neighbour sharing a prefix with one that does, and a
        // location or a place inside one that the person named stay in force: SANDBOX-25 lets a
        // list lift a table row other than `~/.ssh` and the state directory.
        for spelled in [
            "~/projects",
            "~/.configx",
            "~/.aws",
            "~/.aws/config",
            "~/AppData/Local/pip",
        ] {
            for list in [List::AllowRead, List::AllowWrite] {
                let rules = resolve_for(
                    Some(Prelude::Windows),
                    &only(list, spelled),
                    Some(&home),
                    None,
                    &base,
                );
                assert_eq!(refusal_of(&rules), None, "{list:?} {spelled}");
            }
        }
        // A denial adds no reach, so a refusal of the home directory is not refused.
        let rules = resolve_for(
            Some(Prelude::Windows),
            &only(List::DenyRead, "~"),
            Some(&home),
            None,
            &base,
        );
        assert_eq!(refusal_of(&rules), None);
    }

    /// A pattern over the home directory names what it matches, and a match that holds a credential
    /// location is left out rather than granted, as one at `~/.ssh` is.
    #[test]
    fn a_pattern_on_windows_leaves_out_the_matches_that_hold_a_credential_location() {
        let home = fresh("rules-holds-glob-home");
        let base = fresh("rules-holds-glob-base");
        for directory in [".config", ".ssh", "projects"] {
            fs::create_dir_all(home.join(directory)).unwrap();
        }
        let named = |prelude| {
            let rules = resolve_for(
                Some(prelude),
                &only(List::AllowRead, "~/*"),
                Some(&home),
                None,
                &base,
            );
            match &rules.items()[0].state {
                State::InForce(paths) => paths.clone(),
                State::Refused(reason) => panic!("refused: {reason:?}"),
            }
        };
        assert_eq!(
            named(Prelude::Windows),
            vec![resolved(&home.join("projects"))]
        );
        assert!(named(Prelude::Linux).contains(&resolved(&home.join(".config"))));
    }

    /// The state directory holds the gateway keys. No list that adds reach names it or a place in
    /// it, written out, by a link or by a pattern, whether or not a link leads to it. The session
    /// records are the one part a read may be added for; a write there is refused like the rest.
    #[cfg(unix)]
    #[test]
    fn an_entry_that_adds_reach_inside_the_state_directory_is_refused() {
        let home = fresh("rules-state-home");
        let base = fresh("rules-state-base");
        fs::create_dir_all(home.join(".bravebot/sessions/-repo")).unwrap();
        for name in STATE_FILES {
            fs::write(home.join(".bravebot").join(name), "").unwrap();
        }
        fs::write(home.join(".bravebot/sessions/-repo/1.json"), "").unwrap();
        std::os::unix::fs::symlink(home.join(".bravebot"), base.join("shortcut")).unwrap();
        std::os::unix::fs::symlink(
            home.join(".bravebot/sessions"),
            base.join("sessions-shortcut"),
        )
        .unwrap();
        for list in [List::AllowRead, List::AllowWrite] {
            let mut spellings = vec!["~/.bravebot".to_string()];
            for name in STATE_FILES {
                spellings.push(format!("~/.bravebot/{name}"));
                spellings.push(format!("shortcut/{name}"));
            }
            for spelled in spellings {
                let rules = resolve(&only(list, &spelled), Some(&home), None, &base);
                assert_eq!(
                    refusal_of(&rules),
                    Some(Reason::StateDirectory),
                    "{list:?} {spelled}"
                );
            }
        }
        // The session records may be read and may not be written, spelled out or by a link.
        for spelled in [
            "~/.bravebot/sessions",
            "~/.bravebot/sessions/-repo",
            "~/.bravebot/sessions/-repo/1.json",
            "shortcut/sessions/-repo",
            "sessions-shortcut/-repo/1.json",
        ] {
            let rules = resolve(&only(List::AllowRead, spelled), Some(&home), None, &base);
            assert_eq!(refusal_of(&rules), None, "read {spelled}");
            let rules = resolve(&only(List::AllowWrite, spelled), Some(&home), None, &base);
            assert_eq!(
                refusal_of(&rules),
                Some(Reason::StateDirectory),
                "write {spelled}"
            );
        }
        let rules = resolve(
            &only(List::AllowRead, "~/.bravebot/*.json"),
            Some(&home),
            None,
            &base,
        );
        assert_eq!(
            rules.items()[0].state,
            State::InForce(Vec::new()),
            "a pattern added the files it matched in the state directory"
        );
        // A neighbour that only shares the prefix is not the directory.
        let rules = resolve(
            &only(List::AllowRead, "~/.bravebotx"),
            Some(&home),
            None,
            &base,
        );
        assert_eq!(refusal_of(&rules), None);
        // A state directory that is itself a link is judged where it leads.
        let linked = fresh("rules-state-linked-home");
        let real = fresh("rules-state-linked-real");
        fs::write(real.join("gateway-keys.json"), "").unwrap();
        std::os::unix::fs::symlink(&real, linked.join(".bravebot")).unwrap();
        let rules = resolve(
            &only(List::AllowRead, "~/.bravebot/gateway-keys.json"),
            Some(&linked),
            None,
            &base,
        );
        assert_eq!(refusal_of(&rules), Some(Reason::StateDirectory));
        // Holding it back stands, as it does for ~/.ssh.
        let rules = resolve(
            &only(List::DenyRead, "~/.bravebot/mcp.json"),
            Some(&home),
            None,
            &base,
        );
        assert_eq!(refusal_of(&rules), None);
    }

    /// Files the product keeps in the state directory, one of each kind: credentials, files read
    /// back to decide what runs or what is allowed, and a name the product may start to write
    /// later. None is among the entries a stage reads.
    #[cfg(unix)]
    const STATE_FILES: [&str; 17] = [
        "gateway-keys.json",
        "brave-key.json",
        "leo-premium.json",
        "chatgpt-account.json",
        "xai-account.json",
        "google-account.json",
        "mcp.json",
        "hooks-approved",
        "settings.json",
        "hooks.json",
        "reach.jsonl",
        "vetting",
        "history",
        "AGENTS.md",
        "sessions.json",
        "sessionsx",
        "a-file-the-product-writes-later",
    ];

    /// A stage is told it may read the session records and nothing else in the state directory:
    /// not by `request_path`, not by an added directory, not by a path an environment variable
    /// names, and never for writing. The regression it rejects: the whole directory lifted for a
    /// read, which hands over the gateway keys to the first request, or a lift that does not stop
    /// at a write, which lets a stage plant a hook the next session runs.
    #[cfg(unix)]
    #[test]
    fn only_a_read_of_the_session_records_is_granted_in_the_state_directory() {
        use crate::scope::judged_directory;
        let home = fresh("request-state-home");
        let rules = Rules::none();
        fs::create_dir_all(home.join(".bravebot/sessions/-repo")).unwrap();
        fs::create_dir_all(home.join(".bravebot/logs")).unwrap();
        for name in STATE_FILES {
            fs::write(home.join(".bravebot").join(name), "").unwrap();
        }
        fs::write(home.join(".bravebot/sessions/-repo/1.json"), "").unwrap();
        std::os::unix::fs::symlink(home.join(".bravebot"), home.join("to-state")).unwrap();
        std::os::unix::fs::symlink(home.join(".bravebot/sessions"), home.join("to-sessions"))
            .unwrap();
        std::os::unix::fs::symlink(
            home.join(".bravebot/gateway-keys.json"),
            home.join("to-keys"),
        )
        .unwrap();
        let sessions = resolved(&home.join(".bravebot/sessions"));

        for spelled in [
            home.join(".bravebot/sessions"),
            home.join(".bravebot/sessions/-repo"),
            home.join("to-sessions"),
            home.join("to-sessions/-repo"),
            home.join("to-state/sessions"),
            Path::new("~/.bravebot/sessions/-repo").to_path_buf(),
        ] {
            let granted = judged_request(&spelled, false, Some(&home), None, &rules)
                .unwrap_or_else(|why| panic!("{spelled:?} read: {why:?}"));
            assert!(
                granted.starts_with(&sessions),
                "{spelled:?} led to {granted:?}"
            );
            assert_eq!(
                judged_request(&spelled, true, Some(&home), None, &rules),
                Err(RequestRefusal::Rule(Reason::StateDirectory)),
                "{spelled:?} write"
            );
            let directory = home.join(".bravebot/sessions/-repo");
            assert!(judged_directory(&directory, &home, None, false).is_some());
            assert_eq!(judged_directory(&directory, &home, None, true), None);
        }
        // Every other place in the state directory is refused for a read and for a write,
        // spelled out, through a link to the directory and through a link to the file.
        let mut others = vec![
            home.join(".bravebot"),
            home.join(".bravebot/logs"),
            home.join("to-state"),
            home.join("to-keys"),
            home.join("to-state/logs"),
            Path::new("~/.bravebot").to_path_buf(),
        ];
        for name in STATE_FILES {
            others.push(home.join(".bravebot").join(name));
            others.push(home.join("to-state").join(name));
        }
        for spelled in others {
            for write in [false, true] {
                assert!(
                    matches!(
                        judged_request(&spelled, write, Some(&home), None, &rules),
                        Err(RequestRefusal::Rule(_) | RequestRefusal::CredentialLocation)
                    ),
                    "{spelled:?} write={write} was granted"
                );
            }
        }
        // The browser relay's directory holds the secret that drives the browser.
        fs::create_dir_all(home.join(".bravebot-browser")).unwrap();
        for write in [false, true] {
            assert_eq!(
                judged_request(
                    &home.join(".bravebot-browser"),
                    write,
                    Some(&home),
                    None,
                    &rules
                ),
                Err(RequestRefusal::CredentialLocation)
            );
        }
        // The lift is for the session records and not for a name that begins like them.
        for sibling in ["sessions-old", "sessions-copy"] {
            fs::create_dir_all(home.join(".bravebot").join(sibling)).unwrap();
            assert!(
                judged_request(
                    &home.join(".bravebot").join(sibling),
                    false,
                    Some(&home),
                    None,
                    &rules
                )
                .is_err(),
                "{sibling}"
            );
        }
        // A name that is not UTF-8 beside `sessions` is not the session records, and neither is
        // the name its lossy rendering spells. A lift that compared the text of the names would
        // grant one of them. The names are built in memory because macOS cannot hold the first.
        {
            use std::os::unix::ffi::OsStrExt;
            let invalid = home
                .join(".bravebot")
                .join(std::ffi::OsStr::from_bytes(b"sessions\xff"));
            let lookalike = home.join(".bravebot/sessions\u{FFFD}");
            assert_ne!(invalid, lookalike);
            for name in [invalid, lookalike] {
                assert!(!reads_readable_state(&name, &home, None, false), "{name:?}");
                for write in [false, true] {
                    assert!(
                        matches!(
                            judged_request(&name, write, Some(&home), None, &rules),
                            Err(RequestRefusal::Rule(_) | RequestRefusal::CredentialLocation)
                        ),
                        "{name:?} write={write} was granted"
                    );
                }
            }
        }
        // An access the caller says nothing about is judged as a write.
        assert!(inside_a_credential_location(&sessions, &home, None));
        assert!(!inside_a_credential_location_for(
            &sessions, &home, None, false
        ));
        assert!(inside_a_credential_location_for(
            &sessions, &home, None, true
        ));
        assert!(inside_a_credential_location_for(
            &resolved(&home.join(".bravebot/logs")),
            &home,
            None,
            false
        ));
    }

    /// A glob names what is on disk when the rules are resolved, matches nothing quietly, applies
    /// to reads only, and does not follow a link into a directory.
    #[test]
    fn a_glob_is_expanded_by_listing_and_applies_to_reads() {
        let home = fresh("rules-glob-home");
        let base = fresh("rules-glob-base");
        fs::create_dir_all(base.join("a/b")).unwrap();
        fs::write(base.join("one.env"), "").unwrap();
        fs::write(base.join("a/two.env"), "").unwrap();
        fs::write(base.join("a/b/three.env"), "").unwrap();
        fs::write(base.join("a/b/three.txt"), "").unwrap();
        let rules = resolve(&only(List::DenyRead, "**/*.env"), Some(&home), None, &base);
        let State::InForce(paths) = &rules.items()[0].state else {
            panic!("refused");
        };
        let root = resolved(&base);
        assert_eq!(
            paths,
            &vec![
                root.join("a/b/three.env"),
                root.join("a/two.env"),
                root.join("one.env")
            ]
        );
        let none = resolve(
            &only(List::DenyRead, "**/*.nothing"),
            Some(&home),
            None,
            &base,
        );
        assert!(matches!(&none.items()[0].state, State::InForce(paths) if paths.is_empty()));
        let write = resolve(
            &only(List::AllowWrite, "**/*.env"),
            Some(&home),
            None,
            &base,
        );
        assert_eq!(refusal_of(&write), Some(Reason::GlobOnAWrite));
    }

    /// The paths a `denyRead` or `allowRead` glob names in `base`, relative to `base`.
    fn named_by(list: List, glob: &str, base: &Path) -> Vec<PathBuf> {
        let home = fresh("rules-fold-home");
        let rules = resolve(&only(list, glob), Some(&home), None, base);
        let State::InForce(paths) = &rules.items()[0].state else {
            panic!("refused");
        };
        let root = resolved(base);
        let mut named: Vec<PathBuf> = paths
            .iter()
            .map(|path| path.strip_prefix(&root).unwrap().to_path_buf())
            .collect();
        named.sort();
        named
    }

    /// A volume that folds case opens `SERVER.PEM` as `server.pem` and lists it as it was made, so
    /// a glob that compared names exactly would hold back nothing over it. The glob also meets a
    /// name in another case on a volume that holds the two apart, which holds back more than the
    /// entry spells and never less. A name the glob does not spell in any case stays readable.
    #[test]
    fn a_deny_glob_meets_a_name_in_any_case() {
        let base = fresh("rules-fold-case");
        fs::create_dir_all(base.join("sub")).unwrap();
        fs::write(base.join("SERVER.PEM"), "").unwrap();
        fs::write(base.join("sub/Prod.Pem"), "").unwrap();
        fs::write(base.join("lower.pem"), "").unwrap();
        fs::write(base.join("server.pem.bak"), "").unwrap();
        fs::write(base.join("notes.txt"), "").unwrap();
        for glob in ["*.pem", "**/*.pem", "*.PEM", "sub/*.pEm"] {
            let named = named_by(List::DenyRead, glob, &base);
            let wanted: &[&str] = match glob {
                "sub/*.pEm" => &["sub/Prod.Pem"],
                "*.pem" | "*.PEM" => &["SERVER.PEM", "lower.pem"],
                _ => &["SERVER.PEM", "lower.pem", "sub/Prod.Pem"],
            };
            let mut named = named;
            named.sort();
            let mut wanted: Vec<PathBuf> = wanted.iter().map(PathBuf::from).collect();
            wanted.sort();
            assert_eq!(named, wanted, "{glob}");
        }
    }

    /// A directory segment of a glob that holds a wildcard is met in any case as well, since the
    /// walk reads each segment the way it reads a file name. A segment with no wildcard is a name
    /// the volume resolves itself.
    #[test]
    fn a_deny_glob_meets_a_directory_in_any_case() {
        let base = fresh("rules-fold-directory");
        fs::create_dir_all(base.join("Secrets")).unwrap();
        fs::write(base.join("Secrets/key.pem"), "").unwrap();
        assert_eq!(
            named_by(List::DenyRead, "SECR?TS/*.pem", &base),
            vec![PathBuf::from("Secrets/key.pem")]
        );
    }

    /// APFS opens `Re\u{301}sume\u{301}.txt` as `R\u{e9}sum\u{e9}.txt` and lists it as it was made. A glob
    /// typed in either form meets the file made in the other.
    #[test]
    fn a_deny_glob_meets_a_name_in_either_normalisation_form() {
        let nfd = "Re\u{301}sume\u{301}.txt";
        let nfc = "R\u{e9}sum\u{e9}.txt";
        for (made, typed) in [(nfd, "R\u{e9}sum\u{e9}*"), (nfc, "Re\u{301}sume\u{301}*")] {
            let base = fresh("rules-fold-form");
            fs::write(base.join(made), "").unwrap();
            fs::write(base.join("Resume.txt"), "").unwrap();
            assert_eq!(
                named_by(List::DenyRead, typed, &base),
                vec![PathBuf::from(made)],
                "{typed:?} over {made:?}"
            );
        }
    }

    /// A `?` is one letter as a person reads it, so it meets an accented letter stored as the letter
    /// and its mark. Taking the letter alone would leave the mark to match the next character of the
    /// pattern and hold back nothing over the decomposed file.
    #[test]
    fn a_question_mark_in_a_deny_glob_meets_a_letter_with_its_marks() {
        let nfd = "Re\u{301}sume\u{301}.txt";
        let nfc = "R\u{e9}sum\u{e9}.txt";
        for made in [nfd, nfc] {
            let base = fresh("rules-fold-question");
            fs::write(base.join(made), "").unwrap();
            fs::write(base.join("Rsum.txt"), "").unwrap();
            assert_eq!(
                named_by(List::DenyRead, "R?sum?.txt", &base),
                vec![PathBuf::from(made)],
                "{made:?}"
            );
        }
    }

    /// A `?` is one syllable whether a volume stores it as the syllable or as its jamo, and one
    /// letter whatever its case fold is: the sharp s folds to two letters and is still one `?`.
    #[test]
    fn a_question_mark_in_a_deny_glob_meets_a_syllable_and_a_letter_that_folds_to_two() {
        let composed = "\u{d55c}.txt";
        let jamo = "\u{1112}\u{1161}\u{11ab}.txt";
        for made in [composed, jamo] {
            let base = fresh("rules-fold-hangul");
            fs::write(base.join(made), "").unwrap();
            fs::write(base.join("ab.txt"), "").unwrap();
            assert_eq!(
                named_by(List::DenyRead, "?.txt", &base),
                vec![PathBuf::from(made)],
                "{made:?}"
            );
        }
        let base = fresh("rules-fold-sharp-s");
        fs::write(base.join("cla\u{df}.md"), "").unwrap();
        fs::write(base.join("clab.md"), "").unwrap();
        fs::write(base.join("clabb.md"), "").unwrap();
        assert_eq!(
            named_by(List::DenyRead, "CLA?.MD", &base),
            vec![PathBuf::from("clab.md"), PathBuf::from("cla\u{df}.md")]
        );
    }

    /// The sharp s folds to `ss`, so a deny glob spelled with one meets a name spelled with the
    /// other, in either direction and with a `*` or a `?` around it.
    #[test]
    fn a_deny_glob_meets_a_sharp_s_and_two_letters_either_way() {
        let base = fresh("rules-fold-sharp-s-pair");
        fs::write(base.join("STRASSE.PEM"), "").unwrap();
        fs::write(base.join("stra\u{df}e.key"), "").unwrap();
        fs::write(base.join("strase.pem"), "").unwrap();
        assert_eq!(
            named_by(List::DenyRead, "stra\u{df}e*", &base),
            vec![
                PathBuf::from("STRASSE.PEM"),
                PathBuf::from("stra\u{df}e.key")
            ]
        );
        assert_eq!(
            named_by(List::DenyRead, "strasse*", &base),
            vec![
                PathBuf::from("STRASSE.PEM"),
                PathBuf::from("stra\u{df}e.key")
            ]
        );
        assert!(matches_folded("*stra\u{df}e.pem", "STRASSE.PEM"));
        assert!(matches_folded("STRA\u{df}E.*", "strasse.pem"));
        assert!(!matches_folded("stra\u{df}e.pem", "strase.pem"));
        assert!(!matches_folded("strass.pem", "stra\u{df}e.pem"));
    }

    /// A name met as written stays met whatever the fold does to it: a `?` that took the combining
    /// mark of `e` and U+0301 alone still does, though the fold reads the two as one letter.
    #[test]
    fn a_deny_glob_still_meets_every_name_it_met_as_written() {
        let base = fresh("rules-fold-superset");
        fs::write(base.join("cla\u{df}.md"), "").unwrap();
        fs::write(base.join("e\u{301}.txt"), "").unwrap();
        assert_eq!(
            named_by(List::DenyRead, "cla?.md", &base),
            vec![PathBuf::from("cla\u{df}.md")]
        );
        assert_eq!(
            named_by(List::DenyRead, "e?.txt", &base),
            vec![PathBuf::from("e\u{301}.txt")]
        );
    }

    /// An allowance adds reach, so a name that differs only in case or form is not one the entry
    /// spelled. A glob in `allowRead` meets names exactly.
    #[test]
    fn an_allow_glob_meets_names_exactly() {
        let base = fresh("rules-fold-allow");
        fs::write(base.join("SERVER.PEM"), "").unwrap();
        fs::write(base.join("lower.pem"), "").unwrap();
        fs::write(base.join("Re\u{301}sume\u{301}.txt"), "").unwrap();
        assert_eq!(
            named_by(List::AllowRead, "*.pem", &base),
            vec![PathBuf::from("lower.pem")]
        );
        assert!(named_by(List::AllowRead, "R\u{e9}sum\u{e9}*", &base).is_empty());
    }

    /// What a pattern matches is judged where it leads, and the directory it is read from is a
    /// name and not a pattern: a session opened in a directory that has a `*` in its name is not
    /// opened on every sibling of it.
    #[cfg(unix)]
    #[test]
    fn a_match_is_judged_where_it_leads_and_the_directory_it_is_read_from_is_not_a_pattern() {
        let home = fresh("rules-glob-link-home");
        let top = fresh("rules-glob-link-top");
        let base = top.join("work*");
        let sibling = top.join("workshop");
        fs::create_dir_all(&base).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        fs::write(sibling.join("other.env"), "").unwrap();
        fs::write(base.join("mine.env"), "").unwrap();
        let elsewhere = top.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("target.txt"), "").unwrap();
        std::os::unix::fs::symlink(elsewhere.join("target.txt"), base.join("link.env")).unwrap();

        let rules = resolve(&only(List::DenyRead, "*.env"), Some(&home), None, &base);

        let State::InForce(paths) = &rules.items()[0].state else {
            panic!("refused");
        };
        let root = resolved(&top);
        assert_eq!(
            paths,
            &vec![
                root.join("elsewhere/target.txt"),
                root.join("work*/mine.env")
            ]
        );
    }

    /// A deny wins at the path an allow names, and the managed layer's wins over an allow beneath
    /// it as well, which a person's own deny does not (that allow is the narrower rule).
    #[test]
    fn a_denial_decides_the_path_it_names_and_a_pinned_one_what_is_beneath() {
        let home = fresh("rules-wins-home");
        let base = fresh("rules-wins-base");
        let lists = Lists {
            allow_read: vec![entry("/data/a"), entry("/data/a/b")],
            deny_read: vec![entry("/data/a")],
            ..Lists::default()
        };
        let rules = resolve(&lists, Some(&home), None, &base);
        let states: Vec<bool> = rules
            .items()
            .iter()
            .map(|item| matches!(item.state, State::InForce(_)))
            .collect();
        // allow /data/a: overridden; allow /data/a/b: stands as the narrower; deny: in force.
        assert_eq!(states, vec![false, true, true]);

        let lists = Lists {
            allow_read: vec![entry("/data/a/b")],
            deny_read: vec![pinned("/data/a")],
            ..Lists::default()
        };
        let rules = resolve(&lists, Some(&home), None, &base);
        assert_eq!(
            rules.items()[0].state,
            State::Refused(Reason::Overridden),
            "a pinned refusal was lifted by an entry beneath it"
        );
        // A refusal of writes does not touch a read row.
        let lists = Lists {
            allow_read: vec![entry("/data/a")],
            deny_write: vec![entry("/data/a")],
            ..Lists::default()
        };
        assert!(
            resolve(&lists, Some(&home), None, &base)
                .refused()
                .next()
                .is_none()
        );
    }

    /// The rows a stage brings of its own do not outlive a refusal of the person's, and the
    /// person's own row beneath it does.
    #[test]
    fn a_denial_beats_the_stages_own_rows_and_a_narrower_row_of_the_persons_stands() {
        let home = fresh("rules-apply-home");
        let base = fresh("rules-apply-base");
        let lists = Lists {
            deny_read: vec![entry("/h/.config/gh"), entry("/h/p/secrets")],
            allow_read: vec![entry("/h/p/secrets/public")],
            deny_write: vec![entry("/h/p/.env")],
            allow_write: vec![entry("/h/extra")],
        };
        let rules = resolve(&lists, Some(&home), None, &base);
        let policy = SandboxPolicy::strict()
            .allow_read("/")
            .allow_read("/h/.config/gh")
            .allow_write("/h/p")
            .allow_write("/h/.config/gh/hosts");
        let policy = rules.apply(policy);
        assert!(!policy.readable.contains(&PathBuf::from("/h/.config/gh")));
        assert!(policy.unreadable.contains(&PathBuf::from("/h/.config/gh")));
        assert!(policy.unreadable.contains(&PathBuf::from("/h/p/secrets")));
        assert!(
            policy
                .readable
                .contains(&PathBuf::from("/h/p/secrets/public"))
        );
        assert!(policy.unwritable.contains(&PathBuf::from("/h/p/.env")));
        assert!(
            !policy
                .writable
                .iter()
                .any(|row| row.path == Path::new("/h/.config/gh/hosts")),
            "a stage's write row survived a refusal of reads above it"
        );
        assert!(
            policy
                .writable
                .iter()
                .any(|row| row.path == Path::new("/h/extra"))
        );
        assert!(policy.readable.contains(&PathBuf::from("/h/extra")));
    }

    /// A refusal with nothing granted above it holds back nothing, so it is not added: a backend
    /// refuses a policy that carries one.
    #[test]
    fn a_denial_with_no_grant_above_it_is_not_added() {
        let home = fresh("rules-nogrant-home");
        let base = fresh("rules-nogrant-base");
        let lists = Lists {
            deny_read: vec![entry("/elsewhere/x")],
            deny_write: vec![entry("/elsewhere/y")],
            ..Lists::default()
        };
        let rules = resolve(&lists, Some(&home), None, &base);
        let policy = rules.apply(SandboxPolicy::strict().allow_read("/usr"));
        assert!(policy.unreadable.is_empty() && policy.unwritable.is_empty());
        assert!(policy.is_meaningful());
    }

    /// What a stage is given without a request leaves out the home directory as a whole and each
    /// location that holds a credential.
    #[cfg(unix)]
    #[test]
    fn what_is_written_without_a_request_leaves_out_the_home_directory_and_what_holds_a_credential()
    {
        let top = fresh("unasked-rows");
        let home = top.join("home");
        for directory in [
            ".ssh",
            ".bravebot",
            ".aws",
            ".config/gcloud",
            ".config/other",
            "project",
        ] {
            fs::create_dir_all(home.join(directory)).unwrap();
        }
        fs::write(home.join(".editorconfig"), "").unwrap();
        fs::create_dir_all(top.join("beside")).unwrap();
        let home = home.canonicalize().unwrap();
        let top = top.canonicalize().unwrap();

        let rows = writable_without_a_request(&home, None);
        let granted = |path: &Path| rows.iter().any(|row| path.starts_with(row));

        for written in [
            top.join("beside/new.txt"),
            home.join("project/new.txt"),
            home.join(".editorconfig"),
            home.join(".config/other/new.txt"),
        ] {
            assert!(granted(&written), "{} is not writable", written.display());
        }
        for refused in [
            home.join(".ssh/id"),
            home.join(".bravebot/keys"),
            home.join(".aws/credentials"),
            home.join(".config/gcloud/x"),
            home.join(".config/new"),
            home.join("new"),
            top.join("new"),
            PathBuf::from("/new"),
        ] {
            assert!(!granted(&refused), "{} is writable", refused.display());
        }
        for whole in [Path::new("/"), top.as_path(), home.as_path()] {
            assert!(
                !rows.iter().any(|row| row == whole),
                "{} is a row as a whole",
                whole.display()
            );
        }
    }

    /// An entry beside the home directory that is a link, to a credential directory or to an
    /// ordinary one, is given no row, and neither is anything reached through it. A directory
    /// beside it is a row, which is the control that the entries are listed at all. The
    /// regression it rejects is an entry listed by what it leads to, which would write the
    /// credential directory under the link's name.
    #[test]
    #[cfg(unix)]
    fn what_is_written_without_a_request_gives_a_link_beside_the_home_no_row() {
        let top = fresh("unasked-link");
        let home = top.join("home");
        for directory in ["home/.ssh", "beside", "elsewhere"] {
            fs::create_dir_all(top.join(directory)).unwrap();
        }
        std::os::unix::fs::symlink(home.join(".ssh"), top.join("to-ssh")).unwrap();
        std::os::unix::fs::symlink(top.join("elsewhere"), top.join("to-elsewhere")).unwrap();
        let home = home.canonicalize().unwrap();
        let top = top.canonicalize().unwrap();

        let rows = writable_without_a_request(&home, None);
        let granted = |path: &Path| rows.iter().any(|row| path.starts_with(row));

        assert!(
            granted(&top.join("beside/new")),
            "the control directory is not a row: {rows:?}"
        );
        for refused in [
            top.join("to-ssh"),
            top.join("to-ssh/new"),
            top.join("to-elsewhere"),
            home.join(".ssh/new"),
        ] {
            assert!(
                !granted(&refused),
                "{} is writable: {rows:?}",
                refused.display()
            );
        }
    }

    /// What a stage writes without a request leaves out each place where a write becomes code that
    /// runs later with no profile: a shell startup file, a per-user job, git's own configuration,
    /// present or not, and where a link to one leads. A file beside each stays writable, so the
    /// refusal is of the place and not of the directory holding it.
    #[test]
    #[cfg(unix)]
    fn what_is_written_without_a_request_leaves_out_where_a_write_runs_later() {
        let top = fresh("unasked-persistence");
        let home = top.join("home");
        for directory in [
            "Library/LaunchAgents",
            "Library/Other",
            ".config/systemd/user",
            ".config/git",
            ".config/fish",
            ".local/share/applications",
            "dotfiles",
        ] {
            fs::create_dir_all(home.join(directory)).unwrap();
        }
        for file in [
            ".zshrc",
            ".gitconfig",
            ".config/git/ignore",
            ".config/other.conf",
            ".config/mimeapps.list",
            ".local/share/other.txt",
            "dotfiles/bashrc",
            "dotfiles/README",
        ] {
            fs::write(home.join(file), "").unwrap();
        }
        std::os::unix::fs::symlink(home.join("dotfiles/bashrc"), home.join(".bashrc")).unwrap();
        let home = home.canonicalize().unwrap();

        let rows = writable_without_a_request(&home, None);
        let granted = |path: &Path| rows.iter().any(|row| path.starts_with(row));

        for refused in [
            home.join(".zshrc"),
            home.join(".gitconfig"),
            home.join(".bashrc"),
            home.join("dotfiles/bashrc"),
            home.join(".zlogin"),
            home.join("Library/LaunchAgents/job.plist"),
            home.join(".config/systemd/user/job.service"),
            home.join(".config/autostart/job.desktop"),
            home.join(".config/git/config"),
            home.join(".config/fish/config.fish"),
            home.join(".config/mimeapps.list"),
            home.join(".config/gnome-mimeapps.list"),
            home.join(".local/share/applications/handler.desktop"),
        ] {
            assert!(!granted(&refused), "{} is writable", refused.display());
        }
        for written in [
            home.join("Library/Other/new.txt"),
            home.join(".config/other.conf"),
            home.join(".local/share/other.txt"),
            home.join(".config/git/ignore"),
            home.join("dotfiles/README"),
        ] {
            assert!(granted(&written), "{} is not writable", written.display());
        }
    }

    /// A request to write a persistence location, a place inside one or a directory holding one is
    /// refused, a link being judged where it leads, and a request to read one is not: they are read
    /// as the rest of the home is. The bypass rows above are what such a request would be granted,
    /// so the two must refuse the same places.
    #[test]
    #[cfg(unix)]
    fn a_request_to_write_where_a_write_runs_later_is_refused_and_one_to_read_it_is_not() {
        let home = fresh("request-persistence-home");
        for directory in [
            ".config/git",
            ".config/fish/functions",
            ".local/share/applications",
            "dotfiles",
        ] {
            fs::create_dir_all(home.join(directory)).unwrap();
        }
        for file in [
            ".zshrc",
            ".config/git/config",
            ".config/mimeapps.list",
            "dotfiles/bashrc",
            "notes.txt",
        ] {
            fs::write(home.join(file), "").unwrap();
        }
        std::os::unix::fs::symlink(home.join("dotfiles/bashrc"), home.join(".bashrc")).unwrap();
        let home = home.canonicalize().unwrap();
        let rules = Rules::none();
        let ask = |named: &str, write| {
            judged_request(&home.join(named), write, Some(&home), None, &rules)
        };

        for named in [
            ".zshrc",
            ".bashrc",
            "dotfiles",
            ".config/git",
            ".config/git/config",
            ".config/fish/functions",
            ".config/mimeapps.list",
            ".config/gnome-mimeapps.list",
            ".local/share/applications",
            ".local/share/applications/handler.desktop",
        ] {
            assert_eq!(
                ask(named, true),
                Err(RequestRefusal::PersistenceLocation),
                "{named}"
            );
        }
        for named in [
            ".zshrc",
            ".config/git/config",
            "dotfiles",
            ".config/mimeapps.list",
            ".local/share/applications",
        ] {
            assert!(ask(named, false).is_ok(), "{named} cannot be read");
        }
        assert!(ask("notes.txt", true).is_ok());
    }

    /// SANDBOX-30: the places an opener reads a link handler from are persistence locations, as
    /// the shell startup files are: the user `mimeapps.list`, the lists named for the common
    /// desktops, and the directory of `.desktop` files, a file inside it included. A file beside
    /// them is not. The regression it rejects: the table without them, which leaves a handler a
    /// stage wrote read by the opener, `aws` or `gcloud` outside the sandbox. A name outside the
    /// common desktops is not listed (the decision is recorded in the clause).
    #[test]
    fn the_link_handler_files_are_persistence_locations() {
        let home = Path::new("/people/person");
        let locations = persistence_locations(home);
        for named in [
            ".config/mimeapps.list",
            ".local/share/applications",
            ".config/gnome-mimeapps.list",
            ".config/ubuntu-mimeapps.list",
            ".config/kde-mimeapps.list",
            ".config/xfce-mimeapps.list",
            ".config/x-cinnamon-mimeapps.list",
        ] {
            assert!(locations.contains(&home.join(named)), "{named} is not held");
            assert!(inside_a_persistence_location(&home.join(named), home));
        }
        for inside in [
            ".local/share/applications/handler.desktop",
            ".local/share/applications/mimeinfo.cache",
            ".local/share/applications/gnome-mimeapps.list",
        ] {
            assert!(
                inside_a_persistence_location(&home.join(inside), home),
                "{inside} is not inside"
            );
        }
        for beside in [
            ".config/mimeapps.list.bak",
            ".config/other.conf",
            ".local/share/applications-notes",
            ".local/share/other",
        ] {
            assert!(
                !inside_a_persistence_location(&home.join(beside), home),
                "{beside} is inside"
            );
        }
    }

    /// A write row above a location the base refuses is not a way to write there.
    #[test]
    fn a_write_row_above_a_credential_location_does_not_write_it() {
        let home = fresh("rules-cred-home");
        let base = fresh("rules-cred-base");
        let lists = only(List::AllowWrite, "/h/.config");
        let rules = resolve(&lists, Some(&home), None, &base);
        let policy = SandboxPolicy::strict()
            .allow_read("/")
            .deny_read("/h/.config/gcloud");
        let policy = rules.apply(policy);
        assert!(
            policy
                .unwritable
                .contains(&PathBuf::from("/h/.config/gcloud"))
        );
    }

    /// A request is judged as an `allowWrite` entry is, for reading as well as writing, and a path
    /// that is fine is returned as the sandbox will be told it.
    #[test]
    fn a_request_is_refused_where_an_allow_write_entry_is() {
        let home = fresh("request-refused-home");
        let rules = Rules::none();
        let ask =
            |named: &str, write| judged_request(Path::new(named), write, Some(&home), None, &rules);
        let home_text = home.to_str().unwrap().to_string();
        for write in [false, true] {
            assert_eq!(
                ask("/", write),
                Err(RequestRefusal::Rule(Reason::ConfinesNothing))
            );
            assert_eq!(
                ask("~", write),
                Err(RequestRefusal::Rule(Reason::ConfinesNothing))
            );
            assert_eq!(
                ask(&home_text, write),
                Err(RequestRefusal::Rule(Reason::ConfinesNothing))
            );
            let above = home.parent().unwrap().to_str().unwrap().to_string();
            assert_eq!(
                ask(&above, write),
                Err(RequestRefusal::Rule(Reason::ConfinesNothing))
            );
            assert_eq!(
                ask("~/.ssh", write),
                Err(RequestRefusal::Rule(Reason::PrivateKey))
            );
            assert_eq!(
                ask("~/.bravebot", write),
                Err(RequestRefusal::Rule(Reason::StateDirectory))
            );
            assert_eq!(ask("~/*", write), Err(RequestRefusal::Wildcard));
            assert_eq!(ask("~/a?", write), Err(RequestRefusal::Wildcard));
            assert_eq!(ask("relative/dir", write), Err(RequestRefusal::NotAbsolute));
            assert_eq!(
                ask("~/a/../b", write),
                Err(RequestRefusal::Rule(Reason::Climbs))
            );
            assert_eq!(ask("~/nothing-here", write), Err(RequestRefusal::Missing));
        }
        assert_eq!(
            judged_request(Path::new("~/x"), true, None, None, &rules),
            Err(RequestRefusal::NoHome)
        );
    }

    /// A request naming a share or a device is refused from its text, so Windows is never asked to
    /// connect to the host. Rejects a check made after `resolved` and `exists`, which on this host
    /// answers `Missing` or `NotAbsolute` for these names and on Windows has already connected, and
    /// a check that refuses the verbatim form of a drive, which is spelled as a drive path.
    #[test]
    fn a_request_naming_a_network_path_is_refused_before_the_file_system_is_asked() {
        let home = fresh("request-network-home");
        let rules = Rules::none();
        for write in [false, true] {
            for named in [
                "//host/share/x",
                r"\\host\share\x",
                r"\/host/share",
                r"/\host/share",
                r"\\?\UNC\host\share\x",
                r"\\.\UNC\host\share",
                r"\\.\pipe\x",
                r"\??\UNC\host\share",
                "//",
            ] {
                let asked = std::cell::RefCell::new(Vec::<PathBuf>::new());
                let refused = judged_request_through(
                    Path::new(named),
                    write,
                    Some(&home),
                    None,
                    &rules,
                    |here| {
                        asked.borrow_mut().push(here.to_path_buf());
                        fs::canonicalize(here)
                    },
                    |here| {
                        asked.borrow_mut().push(here.to_path_buf());
                        here.exists()
                    },
                );
                assert_eq!(
                    refused,
                    Err(RequestRefusal::NetworkPath),
                    "{named} (write {write})"
                );
                assert_eq!(
                    asked.borrow().as_slice(),
                    &[] as &[PathBuf],
                    "{named} (write {write}) asked the file system before it was refused"
                );
                assert_eq!(
                    judged_request(Path::new(named), write, Some(&home), None, &rules),
                    Err(RequestRefusal::NetworkPath),
                    "{named} (write {write}) through judged_request"
                );
            }
            for named in [
                r"\\?\C:\work\x",
                r"\??\C:\work\x",
                "/home//me/x",
                r"C:\work\x",
                r"\work\x",
            ] {
                assert_ne!(
                    judged_request(Path::new(named), write, Some(&home), None, &rules),
                    Err(RequestRefusal::NetworkPath),
                    "{named} (write {write}) is spelled as a path on this machine"
                );
            }
        }
    }

    /// Rejects a classifier that misses a share spelling, including the spellings of this
    /// machine's own share of a drive, or refuses a drive path spelled in its verbatim form. The
    /// bridge's readers judge by this function, so this is the table for both.
    #[test]
    fn a_name_is_a_network_path_when_it_starts_with_two_separators() {
        for named in [
            "//host/share/x",
            r"\\host\share\x",
            r"\/host/share",
            r"/\host/share",
            r"\\?\UNC\host\share",
            r"\\.\UNC\host\share",
            r"\\.\pipe\x",
            r"\??\UNC\host\share",
            r"//?/UNC/host/share",
            r"\\localhost\C$\work\a.png",
            r"\\127.0.0.1\C$\work\a.png",
            r"\\?\UNC\localhost\C$\work\a.png",
            "//",
        ] {
            assert!(names_a_network_path(Path::new(named)), "{named}");
        }
        for named in [
            "/home/me/a.png",
            "/home//me/a.png",
            r"C:\work\a.png",
            "C:/work/a.png",
            r"\work\a.png",
            r"\\?\C:\work\a.png",
            r"\??\C:\work\a.png",
            "a.png",
            "",
        ] {
            assert!(!names_a_network_path(Path::new(named)), "{named}");
        }
    }

    /// A share whose name holds bytes that are not text is still a share: the text of a name is
    /// judged without losing the bytes, so a name that is not UTF-8 is refused before the file
    /// system is asked, as the name spelling its replacement character is. A name that is not text
    /// and has the separators later than its start is not one. Rejects a classifier that reads
    /// `to_str()` and answers `false` for a name that is not text, which lets
    /// `//host/share/<invalid byte>` reach `canonicalize`.
    #[cfg(unix)]
    #[test]
    fn a_share_whose_name_is_not_text_is_refused_as_its_lossy_lookalike_is() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let home = fresh("request-network-not-text-home");
        let rules = Rules::none();
        let invalid = PathBuf::from(OsStr::from_bytes(b"//host/share/\xff"));
        let lookalike = PathBuf::from("//host/share/\u{FFFD}");
        let invalid_backslashes = PathBuf::from(OsStr::from_bytes(b"\\\\host\\share\\\xff"));
        let later = PathBuf::from(OsStr::from_bytes(b"\xff//host"));

        for named in [&invalid, &lookalike, &invalid_backslashes] {
            assert!(names_a_network_path(named), "{named:?}");
            for write in [false, true] {
                let asked = std::cell::RefCell::new(Vec::<PathBuf>::new());
                let refused = judged_request_through(
                    named,
                    write,
                    Some(&home),
                    None,
                    &rules,
                    |here| {
                        asked.borrow_mut().push(here.to_path_buf());
                        fs::canonicalize(here)
                    },
                    |here| {
                        asked.borrow_mut().push(here.to_path_buf());
                        here.exists()
                    },
                );
                assert_eq!(
                    refused,
                    Err(RequestRefusal::NetworkPath),
                    "{named:?} (write {write})"
                );
                assert_eq!(
                    asked.borrow().as_slice(),
                    &[] as &[PathBuf],
                    "{named:?} (write {write}) asked the file system before it was refused"
                );
            }
        }
        assert!(!names_a_network_path(&later), "{later:?}");
    }

    /// The control for the network-path request test above: a name that is not a network path
    /// does reach the recorded file system calls, so an empty record there means the refusal came
    /// first and not that the record sees nothing.
    #[test]
    fn a_request_for_a_local_name_asks_the_recorded_file_system() {
        let home = fresh("request-local-home");
        let local = home.join("project");
        fs::create_dir_all(&local).unwrap();
        let asked = std::cell::RefCell::new(Vec::<PathBuf>::new());
        let judged = judged_request_through(
            &local,
            false,
            Some(&home),
            None,
            &Rules::none(),
            |here| {
                asked.borrow_mut().push(here.to_path_buf());
                fs::canonicalize(here)
            },
            |here| {
                asked.borrow_mut().push(here.to_path_buf());
                here.exists()
            },
        );
        assert_eq!(judged, Ok(resolved(&local)));
        assert!(
            asked.borrow().iter().any(|here| here.ends_with("project")),
            "the record saw {:?}",
            asked.borrow()
        );
    }

    /// A state directory `BRAVEBOT_HOME` puts outside the home directory is refused to a request
    /// as `~/.bravebot` is, for reading and writing, with the same read of its `sessions` and no
    /// write of it (SANDBOX-12, SANDBOX-28, #2917). The regression it rejects: a request judged
    /// against the default directory alone, which grants a stage the moved directory's keys. The
    /// same requests with no state directory in force are the control that they are fine.
    #[cfg(unix)]
    #[test]
    fn a_request_for_the_state_directory_that_is_moved_is_refused_as_the_default_is() {
        let root = resolved(&fresh("request-moved-root"));
        let home = root.join("home");
        let outer = root.join("outer");
        let moved = outer.join("state");
        for directory in [
            home.clone(),
            moved.join("sessions/-repo"),
            moved.join("sessionsx"),
        ] {
            fs::create_dir_all(directory).unwrap();
        }
        fs::write(moved.join("gateway-keys.json"), "").unwrap();
        fs::write(moved.join("sessions/-repo/1.json"), "").unwrap();
        let rules = Rules::none();
        let ask = |path: &Path, write, state: Option<&Path>| {
            judged_request(path, write, Some(&home), state, &rules)
        };

        for write in [false, true] {
            for held_back in [
                moved.clone(),
                moved.join("gateway-keys.json"),
                moved.join("sessionsx"),
            ] {
                assert!(
                    ask(&held_back, write, None).is_ok(),
                    "control {held_back:?}"
                );
                assert_eq!(
                    ask(&held_back, write, Some(&moved)),
                    Err(RequestRefusal::Rule(Reason::StateDirectory)),
                    "{write} {held_back:?}"
                );
            }
            // A directory above it holds it, so a grant of that directory is a grant of it.
            assert!(ask(&outer, write, None).is_ok(), "control {write}");
            assert_eq!(
                ask(&outer, write, Some(&moved)),
                Err(RequestRefusal::CredentialLocation),
                "{write}"
            );
        }
        let records = moved.join("sessions/-repo");
        assert_eq!(ask(&records, false, Some(&moved)), Ok(records.clone()));
        assert_eq!(
            ask(&records, true, Some(&moved)),
            Err(RequestRefusal::Rule(Reason::StateDirectory))
        );
        // The default directory is still refused when another is in force.
        assert_eq!(
            judged_request(
                Path::new("~/.bravebot"),
                false,
                Some(&home),
                Some(&moved),
                &rules
            ),
            Err(RequestRefusal::Rule(Reason::StateDirectory))
        );
    }

    /// A state directory is refused by where its links lead, as the default is: a request for a
    /// file in the directory a link in `BRAVEBOT_HOME` leads to is refused (SANDBOX-12).
    #[cfg(unix)]
    #[test]
    fn a_state_directory_that_is_a_link_is_refused_where_it_leads() {
        let root = resolved(&fresh("request-moved-link-root"));
        let home = root.join("home");
        let real = root.join("real-state");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("gateway-keys.json"), "").unwrap();
        let link = root.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let rules = Rules::none();
        for named in [
            real.join("gateway-keys.json"),
            link.join("gateway-keys.json"),
        ] {
            assert!(
                judged_request(&named, true, Some(&home), None, &rules).is_ok(),
                "control {named:?}"
            );
            assert_eq!(
                judged_request(&named, true, Some(&home), Some(&link), &rules),
                Err(RequestRefusal::Rule(Reason::StateDirectory)),
                "{named:?}"
            );
        }
    }

    /// The session records of a state directory that is a link are read where the link leads, as
    /// those of one that is not, and nothing else in it is (SANDBOX-12). The regression it rejects:
    /// comparing the records only under the spelling `BRAVEBOT_HOME` was given, which refuses a read
    /// of `sessions` that is resolved before it is judged.
    #[cfg(unix)]
    #[test]
    fn a_state_directory_that_is_a_link_reads_its_session_records_where_it_leads() {
        let root = resolved(&fresh("request-moved-link-sessions"));
        let home = root.join("home");
        let real = root.join("real-state");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(real.join("sessions")).unwrap();
        fs::write(real.join("gateway-keys.json"), "").unwrap();
        let link = root.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let rules = Rules::none();
        for named in [real.join("sessions"), link.join("sessions")] {
            assert!(
                judged_request(&named, false, Some(&home), Some(&link), &rules).is_ok(),
                "read {named:?}"
            );
            assert_eq!(
                judged_request(&named, true, Some(&home), Some(&link), &rules),
                Err(RequestRefusal::Rule(Reason::StateDirectory)),
                "write {named:?}"
            );
        }
        for named in [
            real.join("gateway-keys.json"),
            link.join("gateway-keys.json"),
        ] {
            assert_eq!(
                judged_request(&named, false, Some(&home), Some(&link), &rules),
                Err(RequestRefusal::Rule(Reason::StateDirectory)),
                "{named:?}"
            );
        }
    }

    /// The checks a directory that is added goes through (`/add-dir`, an opened workspace) refuse
    /// the state directory in force, a place inside it and a directory that holds it, and a read of
    /// its `sessions` is not inside it (SANDBOX-12, SANDBOX-18, #2917). The regression it rejects:
    /// these helpers built from the home directory alone. The `None` results are the control.
    #[cfg(unix)]
    #[test]
    fn a_directory_added_inside_or_above_the_state_directory_that_is_moved_is_refused() {
        let root = resolved(&fresh("added-moved-root"));
        let home = root.join("home");
        let outer = root.join("outer");
        let moved = outer.join("state");
        let elsewhere = root.join("elsewhere");
        for directory in [&home, &moved.join("sessions/-repo"), &elsewhere] {
            fs::create_dir_all(directory).unwrap();
        }
        let inside = moved.join("gateway-keys.json");
        let records = moved.join("sessions/-repo");

        assert!(!inside_a_credential_location(&inside, &home, None));
        assert!(inside_a_credential_location(&inside, &home, Some(&moved)));
        assert!(inside_a_credential_location(&moved, &home, Some(&moved)));
        assert!(!inside_a_credential_location(
            &elsewhere,
            &home,
            Some(&moved)
        ));
        assert!(inside_a_credential_location_for(
            &records,
            &home,
            Some(&moved),
            true
        ));
        assert!(!inside_a_credential_location_for(
            &records,
            &home,
            Some(&moved),
            false
        ));
        assert!(inside_a_credential_location_for(
            &inside,
            &home,
            Some(&moved),
            false
        ));

        let rows = vec![
            moved.clone(),
            inside.clone(),
            outer.clone(),
            elsewhere.clone(),
        ];
        assert_eq!(
            outside_every_credential_location(rows.clone(), &home, None),
            rows
        );
        assert_eq!(
            outside_every_credential_location(rows, &home, Some(&moved)),
            vec![elsewhere.clone()]
        );
        assert!(clear_of_every_refused_location(&outer, &home, None));
        assert!(!clear_of_every_refused_location(
            &outer,
            &home,
            Some(&moved)
        ));
        assert!(!clear_of_every_refused_location(
            &inside,
            &home,
            Some(&moved)
        ));
        assert!(clear_of_every_refused_location(
            &elsewhere,
            &home,
            Some(&moved)
        ));
    }

    /// The Windows check on a granted directory refuses one that holds the state directory in force,
    /// and that directory itself, and leaves a read of its `sessions` (SANDBOX-12, #2917). Other
    /// preludes keep the refusal beneath a row and are unchanged.
    #[cfg(unix)]
    #[test]
    fn a_windows_row_over_a_directory_holding_the_state_directory_that_is_moved_is_refused() {
        let root = resolved(&fresh("holds-moved-root"));
        let home = root.join("home");
        let base = root.join("base");
        let outer = root.join("outer");
        let moved = outer.join("state");
        for directory in [&home, &base, &moved.join("sessions")] {
            fs::create_dir_all(directory).unwrap();
        }
        let named = |path: &Path| path.to_str().unwrap().to_string();
        let refusal = |prelude, list, path: &Path, state: Option<&Path>| {
            refusal_of(&resolve_for(
                Some(prelude),
                &only(list, &named(path)),
                Some(&home),
                state,
                &base,
            ))
        };

        for list in [List::AllowRead, List::AllowWrite] {
            assert_eq!(
                refusal(Prelude::Windows, list, &outer, None),
                None,
                "control {list:?}"
            );
            assert_eq!(
                refusal(Prelude::Windows, list, &outer, Some(&moved)),
                Some(Reason::HoldsCredentials),
                "{list:?}"
            );
            assert_eq!(
                refusal(Prelude::Linux, list, &outer, Some(&moved)),
                None,
                "{list:?}"
            );
            assert_eq!(
                refusal(Prelude::Windows, list, &moved, Some(&moved)),
                Some(Reason::StateDirectory),
                "{list:?}"
            );
        }
        assert_eq!(
            refusal(
                Prelude::Windows,
                List::AllowRead,
                &moved.join("sessions"),
                Some(&moved)
            ),
            None
        );
        assert_eq!(
            refusal(
                Prelude::Windows,
                List::AllowWrite,
                &moved.join("sessions"),
                Some(&moved)
            ),
            Some(Reason::StateDirectory)
        );
    }

    /// The rows a request for writing would be granted for hold nothing in, at or above the state
    /// directory in force (SANDBOX-28, #2917). The regression it rejects: a bypass row that writes
    /// the moved directory's files. With no state directory in force the directory above it is a
    /// row, which is the control that the absence is the directory's doing.
    #[cfg(unix)]
    #[test]
    fn the_rows_written_without_a_request_leave_out_the_state_directory_that_is_moved() {
        let root = resolved(&fresh("unasked-moved-root"));
        let home = root.join("home");
        let outer = root.join("outer");
        let moved = outer.join("state");
        for directory in [&home, &moved.join("sessions")] {
            fs::create_dir_all(directory).unwrap();
        }
        assert!(writable_without_a_request(&home, None).contains(&outer));
        let rows = writable_without_a_request(&home, Some(&moved));
        assert!(!rows.contains(&outer));
        assert!(
            rows.iter()
                .all(|row| !row.starts_with(&moved) && !moved.starts_with(row)),
            "{rows:?}"
        );
    }

    /// Every credential location the base refuses is refused as a request, at the directory and
    /// beneath it, since a row at either would lift the refusal.
    #[test]
    fn a_request_at_inside_or_above_a_credential_location_is_refused() {
        let home = fresh("request-credential-home");
        let rules = Rules::none();
        for row in crate::base::every_credential_directory() {
            let inside = home.join(row).join("inner");
            fs::create_dir_all(&inside).unwrap();
            let above = home.join(row).parent().map(Path::to_path_buf);
            let above = above.filter(|above| *above != home);
            for named in [Some(home.join(row)), Some(inside), above]
                .into_iter()
                .flatten()
            {
                for write in [false, true] {
                    assert!(
                        matches!(
                            judged_request(&named, write, Some(&home), None, &rules),
                            Err(RequestRefusal::CredentialLocation | RequestRefusal::Rule(_))
                        ),
                        "{} was granted",
                        named.display()
                    );
                }
            }
        }
    }

    /// A directory added for a session is a read and write row, and on macOS a row at a refused
    /// path lifts the refusal. Every location of the four tables is therefore inside one at the
    /// directory and beneath it. The directory above a location, the home directory and a
    /// directory whose name only begins like a location are not: the refusals beneath them hold.
    #[test]
    fn a_directory_at_or_inside_a_credential_location_is_inside_one_and_its_neighbours_are_not() {
        let home = fresh("inside-credential-home");
        for row in crate::base::every_credential_directory() {
            let at = home.join(row);
            let inside = at.join("inner");
            fs::create_dir_all(&inside).unwrap();
            for named in [&at, &inside] {
                assert!(
                    inside_a_credential_location(&resolved(named), &home, None),
                    "{} was not inside a credential location",
                    named.display()
                );
            }
            let beside = at.with_file_name(format!(
                "{}-copy",
                at.file_name().unwrap().to_string_lossy()
            ));
            fs::create_dir_all(&beside).unwrap();
            assert!(
                !inside_a_credential_location(&resolved(&beside), &home, None),
                "{} was taken for a credential location",
                beside.display()
            );
            if let Some(above) = at.parent().filter(|above| *above != home) {
                assert!(
                    !inside_a_credential_location(&resolved(above), &home, None),
                    "{} holds a location and was taken for one",
                    above.display()
                );
            }
        }
        assert!(!inside_a_credential_location(&resolved(&home), &home, None));
        assert!(inside_a_credential_location(
            Path::new("/Library/Keychains/System.keychain"),
            &home,
            None
        ));
    }

    /// The caller resolves the directory it was given, so a home reached through a link, and a
    /// location that is itself a link, are compared where they lead.
    #[cfg(unix)]
    #[test]
    fn a_credential_location_is_compared_where_it_and_the_home_lead() {
        let base = fresh("inside-credential-links");
        let real_home = base.join("real");
        fs::create_dir_all(real_home.join(".ssh")).unwrap();
        let linked_home = base.join("linked");
        std::os::unix::fs::symlink(&real_home, &linked_home).unwrap();
        assert!(inside_a_credential_location(
            &resolved(&real_home.join(".ssh")),
            &linked_home,
            None
        ));

        let elsewhere = base.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        let home = base.join("home");
        fs::create_dir_all(&home).unwrap();
        std::os::unix::fs::symlink(&elsewhere, home.join(".aws")).unwrap();
        assert!(inside_a_credential_location(
            &resolved(&elsewhere),
            &home,
            None
        ));
        assert!(!inside_a_credential_location(
            &resolved(&base.join("real")),
            &home,
            None
        ));
    }

    /// A row that is a credential location, holds one or lies inside one is dropped, and so is a
    /// row at or inside the place a location that is a link leads to. A row beside them stays.
    #[cfg(unix)]
    #[test]
    fn a_row_at_over_or_inside_a_credential_location_is_dropped_where_the_location_leads() {
        let base = fresh("outside-credential-locations");
        let elsewhere = base.join("elsewhere");
        fs::create_dir_all(elsewhere.join("bin")).unwrap();
        let home = base.join("home");
        fs::create_dir_all(home.join(".ssh/bin")).unwrap();
        fs::create_dir_all(home.join(".config/gcloud")).unwrap();
        fs::create_dir_all(home.join("work/bin")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, home.join(".aws")).unwrap();
        let home = resolved(&home);
        let aside = resolved(&base.join("aside"));

        let dropped = [
            home.join(".ssh"),
            home.join(".ssh/bin"),
            home.join(".config"),
            resolved(&elsewhere),
            resolved(&elsewhere.join("bin")),
        ];
        let kept = [home.join("work/bin"), home.join(".cache"), aside];
        let rows: Vec<PathBuf> = dropped.iter().chain(&kept).cloned().collect();

        assert_eq!(
            outside_every_credential_location(rows, &home, None),
            kept.to_vec()
        );
    }

    /// A home whose name is not UTF-8 is not taken for the home its replacement-character
    /// rendering spells.
    #[cfg(unix)]
    #[test]
    fn a_credential_location_under_a_home_that_is_not_text_is_not_matched_by_its_lookalike() {
        use std::os::unix::ffi::OsStrExt;
        let home = PathBuf::from(std::ffi::OsStr::from_bytes(b"/nowhere/per\xffson"));
        let lookalike = PathBuf::from("/nowhere/per\u{FFFD}son");
        assert!(inside_a_credential_location(
            &home.join(".ssh/id"),
            &home,
            None
        ));
        assert!(!inside_a_credential_location(
            &lookalike.join(".ssh/id"),
            &home,
            None
        ));
    }

    /// A directory that exists, spelled absolute or from `~`, and a link into a credential
    /// location, which is judged where it leads.
    #[test]
    fn a_request_for_an_existing_path_is_kept_and_a_link_is_judged_where_it_leads() {
        let home = fresh("request-kept-home");
        let wanted = home.join("projects").join("other");
        fs::create_dir_all(&wanted).unwrap();
        let rules = Rules::none();
        let real = resolved(&wanted);
        assert_eq!(
            judged_request(&wanted, false, Some(&home), None, &rules),
            Ok(real.clone())
        );
        assert_eq!(
            judged_request(
                Path::new("~/projects/other"),
                true,
                Some(&home),
                None,
                &rules
            ),
            Ok(real)
        );
        #[cfg(unix)]
        {
            let aws = home.join(".aws");
            fs::create_dir_all(&aws).unwrap();
            let link = home.join("projects").join("innocent");
            std::os::unix::fs::symlink(&aws, &link).unwrap();
            assert_eq!(
                judged_request(&link, true, Some(&home), None, &rules),
                Err(RequestRefusal::CredentialLocation)
            );
        }
    }

    /// A credential directory that is a link into a dotfiles repository (stow, chezmoi, yadm) is
    /// refused for a request that names where it leads, as it is for one that names the link
    /// (SANDBOX-12). `~/.ssh` is refused by its own reason, and `~/.aws` as a credential location.
    #[cfg(unix)]
    #[test]
    fn a_request_reaching_a_linked_credential_directory_is_refused_where_it_leads() {
        let home = fresh("request-linked-credentials-home");
        let dotfiles = fresh("request-linked-credentials-dotfiles");
        let rules = Rules::none();
        for (name, refusal) in [
            (".aws", RequestRefusal::CredentialLocation),
            (".ssh", RequestRefusal::Rule(Reason::PrivateKey)),
        ] {
            let target = dotfiles.join(name.trim_start_matches('.'));
            fs::create_dir_all(&target).unwrap();
            std::os::unix::fs::symlink(&target, home.join(name)).unwrap();
            for write in [false, true] {
                for named in [target.clone(), target.join("credentials"), home.join(name)] {
                    fs::write(target.join("credentials"), "secret").unwrap();
                    assert_eq!(
                        judged_request(&named, write, Some(&home), None, &rules),
                        Err(refusal),
                        "{} (write: {write})",
                        named.display()
                    );
                }
            }
        }
    }

    /// A path whose name is not UTF-8 is judged as that path, and its lossy lookalike, which
    /// names a different file, is not what is granted.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_request_for_a_name_that_is_not_utf8_is_kept_as_those_bytes() {
        use std::os::unix::ffi::OsStrExt;
        let home = fresh("request-bytes-home");
        let odd = home.join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
        fs::create_dir_all(&odd).unwrap();
        let lookalike = home.join("caf\u{fffd}");
        let rules = Rules::none();
        assert_eq!(
            judged_request(&odd, true, Some(&home), None, &rules),
            Ok(resolved(&odd))
        );
        assert_eq!(
            judged_request(&lookalike, true, Some(&home), None, &rules),
            Err(RequestRefusal::Missing)
        );
    }

    /// The person's own refusals cover a request: reads by `denyRead`, writes by either list, and
    /// a `denyWrite` leaves a request for reading alone.
    #[test]
    fn a_request_under_a_denial_of_the_person_is_refused() {
        let home = fresh("request-denied-home");
        let base = fresh("request-denied-base");
        let secret = home.join("secret");
        fs::create_dir_all(secret.join("inner")).unwrap();
        let frozen = home.join("frozen");
        fs::create_dir_all(&frozen).unwrap();
        let lists = Lists {
            deny_read: vec![entry(secret.to_str().unwrap())],
            deny_write: vec![entry(frozen.to_str().unwrap())],
            ..Lists::default()
        };
        let person = resolve(&lists, Some(&home), None, &base);
        let ask = |named: &Path, write| judged_request(named, write, Some(&home), None, &person);
        assert_eq!(
            ask(&secret.join("inner"), false),
            Err(RequestRefusal::Denied)
        );
        assert_eq!(ask(&secret, true), Err(RequestRefusal::Denied));
        assert_eq!(ask(&frozen, true), Err(RequestRefusal::Denied));
        assert_eq!(ask(&frozen, false), Ok(resolved(&frozen)));
    }

    /// A `denyRead` or `denyWrite` entry for a path that is not on disk keeps the spelling it was
    /// typed in. A volume such as APFS opens a file made later under every canonically equivalent
    /// spelling, so the request for the file is refused whichever form it was made in. The entry is
    /// resolved before the file exists, and the file is made in the other form after.
    #[test]
    fn a_denial_of_a_missing_path_refuses_the_file_made_later_in_either_unicode_form() {
        let nfc = "caf\u{e9}";
        let nfd = "cafe\u{301}";
        for (typed, made) in [(nfc, nfd), (nfd, nfc)] {
            for list in [List::DenyRead, List::DenyWrite] {
                let home = fresh("request-denied-missing-home");
                let base = fresh("request-denied-missing-base");
                let entry_path = home.join(typed).join("key");
                let person = resolve(
                    &only(list, entry_path.to_str().unwrap()),
                    Some(&home),
                    None,
                    &base,
                );
                fs::create_dir_all(home.join(made)).unwrap();
                fs::write(home.join(made).join("key"), b"x").unwrap();
                fs::write(home.join(made).join("other"), b"x").unwrap();
                let ask =
                    |named: &Path, write| judged_request(named, write, Some(&home), None, &person);
                let file = home.join(made).join("key");
                let covered_for_reads = list == List::DenyRead;
                assert_eq!(
                    ask(&file, true),
                    Err(RequestRefusal::Denied),
                    "{list:?}: a write to {made:?} under an entry typed {typed:?}"
                );
                assert_eq!(
                    ask(&file, false),
                    match covered_for_reads {
                        true => Err(RequestRefusal::Denied),
                        false => Ok(resolved(&file)),
                    },
                    "{list:?}: a read of {made:?} under an entry typed {typed:?}"
                );
                // The entry names one file: its neighbour in the same directory is not refused.
                let other = home.join(made).join("other");
                assert_eq!(ask(&other, true), Ok(resolved(&other)));
            }
        }
    }

    /// An allowance and a refusal that name one missing path in two forms are the same path, so the
    /// refusal of the person's own and the one the managed layer pinned each decide it.
    #[test]
    fn an_allowance_is_overridden_by_a_refusal_spelled_in_the_other_unicode_form() {
        let nfc = "caf\u{e9}";
        let nfd = "cafe\u{301}";
        let home = fresh("overridden-unicode-home");
        let base = fresh("overridden-unicode-base");
        let lists = Lists {
            allow_read: vec![entry(home.join(nfd).join("key").to_str().unwrap())],
            deny_read: vec![entry(home.join(nfc).join("key").to_str().unwrap())],
            allow_write: vec![entry(home.join(nfd).join("inner").to_str().unwrap())],
            ..Lists::default()
        };
        let rules = resolve(&lists, Some(&home), None, &base);
        let state_of = |list| {
            rules
                .items()
                .iter()
                .find(|item| item.list == list)
                .map(|item| item.state.clone())
        };
        assert_eq!(
            state_of(List::AllowRead),
            Some(State::Refused(Reason::Overridden))
        );

        let lists = Lists {
            deny_read: vec![pinned(home.join(nfc).to_str().unwrap())],
            allow_read: vec![entry(home.join(nfd).join("inner").to_str().unwrap())],
            ..Lists::default()
        };
        let rules = resolve(&lists, Some(&home), None, &base);
        assert_eq!(
            refusal_of(&rules),
            Some(Reason::Overridden),
            "an allowance beneath a pinned refusal in the other form"
        );
    }

    /// An allowance and a refusal that name one file in the two spellings of a letter whose case is
    /// two letters (`claß` and `class`) are the same path, in either direction, and a refusal
    /// pinned for a directory decides a file beneath it spelled the other way. An allowance for an
    /// unrelated name stays in force. Rejects an override that compares names by Unicode form only.
    #[test]
    fn an_allowance_is_overridden_by_a_refusal_spelled_with_the_other_case_of_a_two_letter_name() {
        let home = fresh("overridden-fold-home");
        let base = fresh("overridden-fold-base");
        let at = |name: &str| home.join(name).to_str().unwrap().to_owned();
        for (allowed, denied) in [("class.md", "cla\u{df}.md"), ("cla\u{df}.md", "class.md")] {
            let lists = Lists {
                allow_read: vec![entry(&at(allowed)), entry(&at("other.md"))],
                deny_read: vec![entry(&at(denied))],
                ..Lists::default()
            };
            let rules = resolve(&lists, Some(&home), None, &base);
            let states: Vec<_> = rules
                .items()
                .iter()
                .filter(|item| item.list == List::AllowRead)
                .map(|item| item.state.clone())
                .collect();
            assert_eq!(states.len(), 2, "{allowed:?} against {denied:?}");
            assert_eq!(
                states[0],
                State::Refused(Reason::Overridden),
                "an allowance for {allowed:?} beside a refusal of {denied:?}"
            );
            assert!(
                matches!(states[1], State::InForce(_)),
                "an allowance for an unrelated name was dropped: {:?}",
                states[1]
            );
        }
        let lists = Lists {
            deny_read: vec![pinned(&at("cla\u{df}"))],
            allow_read: vec![entry(home.join("CLASS").join("inner").to_str().unwrap())],
            ..Lists::default()
        };
        let rules = resolve(&lists, Some(&home), None, &base);
        assert_eq!(
            refusal_of(&rules),
            Some(Reason::Overridden),
            "an allowance beneath a pinned refusal spelled the other way"
        );
    }

    /// The comparison joins the two Unicode forms of a name and nothing else: a different name, a
    /// longer name that starts with the same letters, the same name in another case and a name that
    /// is not text beside the one its lossy rendering spells each stay apart.
    #[test]
    fn a_denied_path_is_met_in_either_unicode_form_and_no_other_name_is() {
        let at = |name: &str| Path::new("/d").join(name).join("key");
        let nfc = "caf\u{e9}";
        let nfd = "cafe\u{301}";
        assert!(starts_with_folded(&at(nfd), &at(nfc)));
        assert!(starts_with_folded(&at(nfc), &at(nfd)));
        assert!(starts_with_folded(&at(nfd), Path::new("/d")));
        assert!(starts_with_folded(&at(nfd), &Path::new("/d").join(nfc)));
        assert!(same_path_folded(&at(nfd), &at(nfc)));
        // A different name, a longer name and a path shorter than the entry.
        assert!(!starts_with_folded(&at("cafe"), &at(nfc)));
        assert!(!starts_with_folded(&at("caf\u{e9}s"), &at(nfc)));
        assert!(!starts_with_folded(&Path::new("/d").join(nfd), &at(nfc)));
        assert!(!same_path_folded(&Path::new("/d").join(nfd), &at(nfc)));
        // The directory above is not the entry.
        assert!(!starts_with_folded(
            &Path::new("/e").join(nfd).join("key"),
            &at(nfc)
        ));
    }

    /// A denied path is met in the other case as well, and by a letter whose case is two letters
    /// in its other spelling, since a volume such as APFS opens `class.md` as the file stored as
    /// `claß.md` and the person's entry names one of them (permissions.md says a deny rule covers
    /// `claß` and `class`). A name that differs by more than case, a longer name and a name above
    /// the entry stay apart. Rejects a comparison that folds Unicode form only, and one that folds
    /// the letter in one direction (the entry's spelling into the path's) only.
    #[test]
    fn a_denied_path_is_met_in_the_other_case_and_by_a_letter_whose_case_is_two_letters() {
        let at = |name: &str| Path::new("/d").join(name);
        let pairs: [(&str, &str); 8] = [
            ("cla\u{df}.md", "class.md"),
            ("class.md", "cla\u{df}.md"),
            ("class.md", "CLASS.MD"),
            ("cla\u{df}.md", "CLA\u{1e9e}.md"),
            ("cla\u{df}.md", "CLASS.md"),
            ("caf\u{e9}.md", "CAF\u{c9}.md"),
            ("src", "\u{17f}rc"),
            ("cafe\u{301}.md", "CAF\u{c9}.MD"),
        ];
        for (entry, path) in pairs {
            assert!(
                starts_with_folded(&at(path), &at(entry)),
                "{path:?} is not met by an entry for {entry:?}"
            );
            assert!(
                same_path_folded(&at(path), &at(entry)) && same_path_folded(&at(entry), &at(path)),
                "{path:?} and {entry:?} are not the same path"
            );
            // Beneath the entry, and the entry spelled for a directory above the name.
            assert!(starts_with_folded(&at(path).join("key"), &at(entry)));
            assert!(!starts_with_folded(&at(entry), &at(path).join("key")));
        }
        for (entry, path) in [
            ("cla\u{df}.md", "clas.md"),
            ("cla\u{df}.md", "classes.md"),
            ("cla\u{df}.md", "xclass.md"),
            ("class.md", "classe.md"),
            ("cafe", "caf\u{e9}"),
        ] {
            assert!(
                !starts_with_folded(&at(path), &at(entry)),
                "{path:?} is met by an entry for {entry:?}"
            );
        }
        assert!(!starts_with_folded(
            &Path::new("/e").join("class.md"),
            &at("cla\u{df}.md")
        ));
    }

    /// A `\\?\` prefix on a drive path is the same path as the path without it, in an entry and in
    /// the path judged, whatever the length: the text is only compared, and the limit that keeps a
    /// long path nameable ([`without_verbatim_prefix`]) is about handing it to the system. A
    /// different drive, a longer name and a share are not it. Rejects a comparison that compares
    /// the prefix as part of the name, as `under` does not.
    #[test]
    fn a_denied_path_is_met_with_or_without_a_verbatim_prefix() {
        for (plain, verbatim) in [
            (r"C:\work\key".to_string(), r"\\?\C:\work\key".to_string()),
            (r"c:\work\key".to_string(), r"\\?\c:\work\key".to_string()),
            (
                format!(r"C:\{}\key", "d".repeat(300)),
                format!(r"\\?\C:\{}\key", "d".repeat(300)),
            ),
        ] {
            let (plain, verbatim) = (Path::new(&plain), Path::new(&verbatim));
            assert!(starts_with_folded(plain, verbatim), "{verbatim:?} entry");
            assert!(starts_with_folded(verbatim, plain), "{plain:?} entry");
            assert!(same_path_folded(plain, verbatim));
            assert!(same_path_folded(verbatim, plain));
        }
        assert!(!starts_with_folded(
            Path::new(r"\\?\D:\work\key"),
            Path::new(r"C:\work\key")
        ));
        assert!(!starts_with_folded(
            Path::new(r"C:\work\key"),
            Path::new(r"\\?\C:\work\keys")
        ));
        assert!(!starts_with_folded(
            Path::new(r"\\?\C:\work"),
            Path::new(r"C:\work\key")
        ));
        assert!(!starts_with_folded(
            Path::new(r"\\?\UNC\host\share\key"),
            Path::new(r"C:\work\key")
        ));
    }

    /// On a Windows host the prefix is a component of its own and the entry and the path are
    /// compared beneath it, so an entry for a directory meets a file inside it in either spelling.
    #[cfg(windows)]
    #[test]
    fn a_denied_directory_is_met_beneath_a_verbatim_prefix_and_without_it() {
        let plain = Path::new(r"C:\work\dir");
        let verbatim = Path::new(r"\\?\C:\work\dir");
        let inside_plain = Path::new(r"C:\work\dir\key");
        let inside_verbatim = Path::new(r"\\?\C:\work\dir\key");
        assert!(starts_with_folded(inside_verbatim, plain));
        assert!(starts_with_folded(inside_plain, verbatim));
        assert!(same_path_folded(plain, verbatim));
        assert!(!starts_with_folded(verbatim, inside_plain));
    }

    /// The person's `denyRead` entry for a file that is not on disk keeps the spelling it was typed
    /// in, and `denies` meets the file under the other spelling of its name, as the volume opens it
    /// (CMDLINE-5). A file under another name is not met.
    #[test]
    fn denies_meets_a_source_spelled_with_the_other_case_of_a_two_letter_name() {
        let dir = fresh("denies-two-letter-case");
        let base = fresh("denies-two-letter-case-base");
        let lists = only(List::DenyRead, dir.join("cla\u{df}.md").to_str().unwrap());
        let rules = resolve(&lists, Some(&base), None, &base);
        let dir = resolved(&dir);
        for named in ["cla\u{df}.md", "class.md", "CLASS.md", "CLA\u{1e9e}.md"] {
            assert!(denies(&rules, &dir.join(named), false), "{named}");
        }
        for named in ["clas.md", "classes.md", "other.md"] {
            assert!(!denies(&rules, &dir.join(named), false), "{named}");
        }
    }

    /// A name that is not text is compared as the bytes it is, and is not the name its lossy
    /// rendering spells.
    #[cfg(unix)]
    #[test]
    fn a_denied_name_that_is_not_text_is_not_met_by_its_lossy_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let invalid = Path::new("/d").join(OsStr::from_bytes(b"tool-\xff"));
        let other_invalid = Path::new("/d").join(OsStr::from_bytes(b"tool-\xfe"));
        let lookalike = Path::new("/d").join("tool-\u{fffd}");
        assert!(starts_with_folded(&invalid, &invalid));
        assert!(!starts_with_folded(&invalid, &lookalike));
        assert!(!starts_with_folded(&lookalike, &invalid));
        assert!(!starts_with_folded(&invalid, &other_invalid));
    }

    /// An approved path is a read row, and a write one is a write row that is read as well; the
    /// person's own denial still takes it away.
    #[test]
    fn granted_rules_add_rows_and_a_denial_of_the_person_still_wins() {
        let granted = Rules::granted(&[PathBuf::from("/g/read")], &[PathBuf::from("/g/write")]);
        let policy = granted.apply(SandboxPolicy::strict().allow_read("/usr"));
        assert!(policy.readable.contains(&PathBuf::from("/g/read")));
        assert!(policy.readable.contains(&PathBuf::from("/g/write")));
        assert!(
            policy
                .writable
                .iter()
                .any(|row| row.path == Path::new("/g/write"))
        );
        assert!(
            !policy
                .writable
                .iter()
                .any(|row| row.path == Path::new("/g/read"))
        );
        let home = fresh("request-win-home");
        let base = fresh("request-win-base");
        let person = resolve(&only(List::DenyWrite, "/g/write"), Some(&home), None, &base);
        let policy = person.apply(policy);
        assert!(
            !policy
                .writable
                .iter()
                .any(|row| row.path == Path::new("/g/write"))
        );
    }

    /// The `\\?\` form `canonicalize` gives on Windows names a drive path no row can be compared
    /// with, so it is dropped there; a UNC path keeps it, since without it the path names
    /// something else.
    #[test]
    fn a_verbatim_drive_path_loses_its_prefix_and_nothing_else_does() {
        let long_verbatim = format!(r"\\?\C:\{}", "a".repeat(MAX_PATH));
        for (given, expected) in [
            (r"\\?\C:\Users\a", r"C:\Users\a"),
            (r"\\?\d:\", r"d:\"),
            (r"\\?\UNC\server\share\a", r"\\?\UNC\server\share\a"),
            (r"\\?\C:", r"\\?\C:"),
            (&long_verbatim, &long_verbatim),
            (r"C:\Users\a", r"C:\Users\a"),
            ("/home/a", "/home/a"),
        ] {
            assert_eq!(
                without_verbatim_prefix(PathBuf::from(given)),
                PathBuf::from(expected),
                "{given}"
            );
        }
    }

    /// A request path the host resolved is `\\?\C:\u\.bravebot\sessions\x` and the home directory a
    /// caller holds is `C:\u`. Compared as components the two never nest, so the session records
    /// were taken for part of the refused state directory. The names are built with `join` so they
    /// nest the way a drive path does on a host that separates with a backslash, and this runs on
    /// any host. The entries of the state directory that are not read stay refused in either
    /// spelling.
    #[test]
    fn the_session_records_are_read_whichever_way_the_drive_path_is_spelled() {
        let home = PathBuf::from(r"C:\u");
        let verbatim_home = PathBuf::from(r"\\?\C:\u");
        for under_home in [&home, &verbatim_home] {
            let state = under_home.join(".bravebot");
            assert!(
                reads_readable_state(&state.join("sessions").join("x"), &home, None, false),
                "{state:?}"
            );
            assert!(
                !reads_readable_state(&state.join("sessions").join("x"), &home, None, true),
                "a write to the records is not a read of them: {state:?}"
            );
            for refused in ["sessions-old", "history", "permissions.json"] {
                assert!(
                    !reads_readable_state(&state.join(refused), &home, None, false),
                    "{refused} under {state:?}"
                );
            }
        }
    }

    /// A path of `MAX_PATH` characters or more keeps its `\\?\` prefix when it is resolved, since
    /// only that spelling can name it, and it is below a location the person wrote in the ordinary
    /// spelling. The comparison takes the prefix off whatever the length, so such a path is still
    /// found beneath the credential location, and a sibling that shares the name as a prefix is not.
    #[test]
    fn a_path_too_long_for_the_ordinary_spelling_is_still_beneath_a_location_written_in_it() {
        let long = PathBuf::from(r"\\?\C:\u")
            .join("a".repeat(MAX_PATH))
            .join("x");
        let location = Path::new(r"C:\u");
        assert_eq!(
            without_verbatim_prefix(long.clone()),
            long,
            "the name that is handed to the system keeps its prefix"
        );
        assert!(under(&long, location));
        assert!(!same_path(&long, location));
        assert!(!under(&long, Path::new(r"C:\us")));
        assert!(!under(&long, Path::new(r"D:\u")));
    }

    /// A source of `MAX_PATH` characters or more beneath a protected place that is short. The long
    /// path keeps its `\\?\` prefix when it is resolved and the short place has none, so a
    /// comparison of the components as they stand finds neither beneath the other. The refusals of a
    /// request ([`judged_request`] and the rows a list adds) compare as [`under`] does, so the long
    /// path is found at a credential location, in `~/.ssh`, in the state directory and at a
    /// persistence location, and a sibling whose name starts the same way is not. The names are built
    /// with `join`, so they nest on any host.
    #[test]
    fn a_source_too_long_for_the_ordinary_spelling_is_refused_beneath_a_short_protected_place() {
        let home = PathBuf::from(r"C:\u");
        let long_home = PathBuf::from(r"\\?\C:\u");
        let long = "a".repeat(MAX_PATH);
        for (place, credential, persistence) in [
            (".aws", true, false),
            (".aws-other", false, false),
            (".config/fish", false, true),
            (".config/fish-other", false, false),
        ] {
            let path = long_home.join(place).join(&long).join("x");
            assert_eq!(
                meets_a_refused_location(&path, &home, None, false) == Some(Place::Credential),
                credential,
                "credential: {place}"
            );
            assert_eq!(
                meets_a_refused_location(&path, &home, None, true) == Some(Place::Persistence),
                persistence,
                "persistence: {place}"
            );
        }
        for (place, expected) in [
            (".ssh", Some(Reason::PrivateKey)),
            (".bravebot", Some(Reason::StateDirectory)),
            (".ssh-other", None),
            (".bravebot-other", None),
        ] {
            let path = long_home.join(place).join(&long).join("x");
            assert_eq!(
                refused_for_adding_reach(&path, Some(&home), None, false),
                expected,
                "{place}"
            );
        }
    }

    /// A name that is not text has no ordinary spelling to be given: reading it lossily and taking
    /// the prefix off would name the path that spells its replacement character, which is another
    /// file.
    #[cfg(unix)]
    #[test]
    fn a_verbatim_path_that_is_not_text_is_not_taken_for_its_lossy_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let invalid = PathBuf::from(OsStr::from_bytes(b"\\\\?\\C:\\work\\tool-\xff"));
        let lookalike = PathBuf::from("\\\\?\\C:\\work\\tool-\u{FFFD}");

        assert_eq!(without_verbatim_prefix(invalid.clone()), invalid);
        assert_eq!(
            without_verbatim_prefix(lookalike),
            PathBuf::from("C:\\work\\tool-\u{FFFD}")
        );
        assert!(!under(&invalid, Path::new("C:\\work\\tool-\u{FFFD}")));
    }

    /// An entry is resolved in the spelling a grant is written in, so a stage's session row and a
    /// person's `denyRead` of a file inside it can be found to meet. The file system is given
    /// what Windows returns, a `\\?\` path, since no other host returns one.
    #[test]
    fn an_entry_the_file_system_resolves_to_a_verbatim_path_is_kept_in_the_ordinary_spelling() {
        let verbatim = |path: &Path| match path == Path::new("secret.env") {
            true => Ok(PathBuf::from(r"\\?\C:\work\secret.env")),
            false => Err(io::Error::from(io::ErrorKind::NotFound)),
        };
        assert_eq!(
            resolved_through(Path::new("secret.env"), verbatim),
            PathBuf::from(r"C:\work\secret.env")
        );

        let beneath = |path: &Path| match path == Path::new("work") {
            true => Ok(PathBuf::from(r"\\?\C:\work")),
            false => Err(io::Error::from(io::ErrorKind::NotFound)),
        };
        assert_eq!(
            resolved_through(&Path::new("work").join("not-made-yet"), beneath),
            PathBuf::from(r"C:\work").join("not-made-yet"),
            "the part that is not on disk follows the part that is"
        );

        let network = |_: &Path| Ok(PathBuf::from(r"\\?\UNC\server\share\secret.env"));
        assert_eq!(
            resolved_through(Path::new("secret.env"), network),
            PathBuf::from(r"\\?\UNC\server\share\secret.env"),
            "a network path means something else without its prefix"
        );
    }

    fn denial(list: List, path: &str) -> Rules {
        Rules {
            items: vec![Item {
                list,
                entry: entry(path),
                state: State::InForce(vec![PathBuf::from(path)]),
            }],
        }
    }

    /// The `/` keeps each of these two components on every host, as it is on Windows, where it
    /// separates them as `\` does; a path with only `\` is one component to a Unix host.
    const GRANT: &str = r"C:\work";
    const GRANT_VERBATIM: &str = r"\\?\C:\work";
    const SECRET: &str = r"C:\work/secret.env";
    const SECRET_VERBATIM: &str = r"\\?\C:\work/secret.env";

    /// A refusal inside a grant is added however the grant and the refusal are each spelled. Left
    /// out, nothing in the policy holds the path back, and a backend that refuses a policy
    /// carrying a refusal it cannot apply (Windows) has none to refuse, so the stage starts and
    /// the program reads and writes the file.
    #[test]
    fn a_denial_inside_a_grant_is_added_whichever_way_each_is_spelled() {
        for (grant, denied) in [
            (GRANT, SECRET),
            (GRANT, SECRET_VERBATIM),
            (GRANT_VERBATIM, SECRET),
            (GRANT_VERBATIM, SECRET_VERBATIM),
        ] {
            let policy = SandboxPolicy::strict().allow_read(grant).allow_write(grant);
            let held = denial(List::DenyRead, denied).apply(policy.clone());
            assert_eq!(held.unreadable, [PathBuf::from(denied)], "{grant} {denied}");
            let held = denial(List::DenyWrite, denied).apply(policy);
            assert_eq!(held.unwritable, [PathBuf::from(denied)], "{grant} {denied}");
        }
    }

    /// The Windows backend cannot subtract from a grant, so it starts no stage whose policy holds a
    /// refusal. A refusal left out of the policy by a difference in spelling leaves it nothing to
    /// refuse, and the stage starts with the path readable and writable.
    #[test]
    fn a_stage_with_a_denial_inside_its_grant_is_refused_by_the_windows_backend() {
        use crate::windows::refusal_for;

        for (grant, denied) in [
            (GRANT, SECRET),
            (GRANT, SECRET_VERBATIM),
            (GRANT_VERBATIM, SECRET),
            (GRANT_VERBATIM, SECRET_VERBATIM),
        ] {
            let policy = SandboxPolicy::strict()
                .allow_subprocesses()
                .allow_read(grant)
                .allow_write(grant);
            assert!(refusal_for(&policy).is_none(), "{grant}");
            for list in [List::DenyRead, List::DenyWrite] {
                let held = denial(list, denied).apply(policy.clone());
                assert!(refusal_for(&held).is_some(), "{grant} {denied}");
            }
        }
    }

    /// A denial beneath the directory every stage is granted is one a backend that cannot subtract
    /// from a grant refuses a stage for, so it is found however the directory and the denial are
    /// each spelled. Neither the directory itself, a path beside it, nor an entry that adds reach
    /// is one.
    #[test]
    fn a_denial_beneath_a_grant_is_found_whichever_way_each_is_spelled() {
        for (directory, denied) in [
            (GRANT, SECRET),
            (GRANT, SECRET_VERBATIM),
            (GRANT_VERBATIM, SECRET),
            (GRANT_VERBATIM, SECRET_VERBATIM),
        ] {
            for list in [List::DenyRead, List::DenyWrite] {
                let rules = denial(list, denied);
                let found = rules.denials_beneath_a_grant(Path::new(directory));
                assert_eq!(found.len(), 1, "{list:?} {directory} {denied}");
                assert_eq!(found[0].entry.path, denied);
            }
            for list in [List::AllowRead, List::AllowWrite] {
                let rules = denial(list, denied);
                assert!(
                    rules
                        .denials_beneath_a_grant(Path::new(directory))
                        .is_empty(),
                    "{list:?} {directory} {denied}"
                );
            }
        }
        for (directory, denied) in [
            (GRANT, GRANT_VERBATIM),
            (GRANT_VERBATIM, GRANT),
            (GRANT, r"C:\workshop/secret.env"),
            (GRANT_VERBATIM, r"\\?\C:\elsewhere/secret.env"),
        ] {
            let rules = denial(List::DenyWrite, denied);
            assert!(
                rules
                    .denials_beneath_a_grant(Path::new(directory))
                    .is_empty(),
                "{directory} {denied}"
            );
        }
    }

    /// An allowance of the person's is a grant a stage holds too, so a denial beneath it is one a
    /// backend that cannot subtract refuses a stage for even where the session directory is
    /// elsewhere. A write is held back from a write row only: a denial of writing beneath an
    /// `allowRead` cuts nothing out, since nothing there is writable.
    #[test]
    fn a_denial_beneath_a_persons_allowance_is_found_for_the_kind_of_row_it_cuts() {
        let rules = |allow: List, deny: List| Rules {
            items: vec![
                Item {
                    list: allow,
                    entry: entry(GRANT),
                    state: State::InForce(vec![PathBuf::from(GRANT)]),
                },
                Item {
                    list: deny,
                    entry: entry(SECRET_VERBATIM),
                    state: State::InForce(vec![PathBuf::from(SECRET_VERBATIM)]),
                },
            ],
        };
        let elsewhere = Path::new(r"C:\session");
        for (allow, deny, found) in [
            (List::AllowWrite, List::DenyWrite, true),
            (List::AllowWrite, List::DenyRead, true),
            (List::AllowRead, List::DenyRead, true),
            (List::AllowRead, List::DenyWrite, false),
        ] {
            let held = rules(allow, deny);
            let denials = held.denials_beneath_a_grant(elsewhere);
            assert_eq!(!denials.is_empty(), found, "{allow:?} {deny:?}");
        }
        let refused = Rules {
            items: vec![
                Item {
                    list: List::AllowWrite,
                    entry: entry(GRANT),
                    state: State::Refused(Reason::TooBroad),
                },
                Item {
                    list: List::DenyWrite,
                    entry: entry(SECRET),
                    state: State::InForce(vec![PathBuf::from(SECRET)]),
                },
            ],
        };
        assert!(
            refused.denials_beneath_a_grant(elsewhere).is_empty(),
            "an allowance that is not in force grants nothing"
        );
    }

    /// The spelling is only compared, so a refusal in another directory is still not inside the
    /// grant: it holds back nothing and is not added.
    #[test]
    fn a_denial_outside_every_grant_is_not_added_in_either_spelling() {
        for grant in [GRANT, GRANT_VERBATIM] {
            for denied in [r"C:\elsewhere/secret.env", r"\\?\C:\elsewhere/secret.env"] {
                let policy = SandboxPolicy::strict().allow_read(grant).allow_write(grant);
                let held = denial(List::DenyRead, denied).apply(policy.clone());
                assert!(held.unreadable.is_empty(), "{grant} {denied}");
                assert_eq!(held.readable, [PathBuf::from(grant)], "{grant} {denied}");
                let held = denial(List::DenyWrite, denied).apply(policy);
                assert!(held.unwritable.is_empty(), "{grant} {denied}");
                assert_eq!(held.writable.len(), 1, "{grant} {denied}");
            }
        }
    }

    /// A row the stage brought for itself at or under a refusal is dropped whichever way the two
    /// are spelled, so a scope's row in the form `canonicalize` returns does not outlast the
    /// person's refusal of the same directory.
    #[test]
    fn a_row_at_or_under_a_refusal_is_dropped_whichever_way_each_is_spelled() {
        for (row, denied) in [
            (GRANT, GRANT_VERBATIM),
            (GRANT_VERBATIM, GRANT),
            (SECRET_VERBATIM, GRANT),
            (SECRET, GRANT_VERBATIM),
        ] {
            let policy = SandboxPolicy::strict().allow_read(row).allow_write(row);
            let held = denial(List::DenyRead, denied).apply(policy);
            assert!(held.readable.is_empty(), "{row} {denied}");
            assert!(held.writable.is_empty(), "{row} {denied}");
        }
    }

    /// The case the report describes, on the file system it happens on: the session row is the
    /// ordinary spelling and the entry resolves through `canonicalize`.
    #[cfg(windows)]
    #[test]
    fn a_denial_of_a_file_in_the_session_directory_is_added_on_windows() {
        let session = fresh("rules-windows-session");
        fs::write(session.join("secret.env"), b"").unwrap();
        let grant = without_verbatim_prefix(fs::canonicalize(&session).unwrap());
        let lists = Lists {
            deny_read: vec![entry("secret.env")],
            deny_write: vec![entry("secret.env")],
            ..Lists::default()
        };
        let rules = resolve(&lists, None, None, &session);
        assert!(rules.unapplied_denial().is_none());

        let policy = rules.apply(
            SandboxPolicy::strict()
                .allow_read(&grant)
                .allow_write(&grant),
        );

        let secret = grant.join("secret.env");
        assert_eq!(policy.unreadable, std::slice::from_ref(&secret));
        assert_eq!(policy.unwritable, std::slice::from_ref(&secret));
    }
}
