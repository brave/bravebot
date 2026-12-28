//! A checkout for a delegate: HEAD's tree written as a detached linked worktree of the repository,
//! by the driver and with no program started
//! ([CHECKOUT-5](../../../../docs/specs/checkouts.md#CHECKOUT-5)).
//!
//! What is refused before anything is written is
//! [CHECKOUT-4](../../../../docs/specs/checkouts.md#CHECKOUT-4). Whether the trust map lets the
//! repository be opened at all is the workspace's to decide, as it is for a read.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gix_hash::{Kind as HashKind, ObjectId};
use gix_object::bstr::ByteSlice;
use gix_object::tree::EntryKind;
use gix_object::{Kind, TreeRef};

use super::config::parse_config;
use super::out::join;
use super::status::{EXTENDED_SKIP_WORKTREE, FLAG_EXTENDED, Stat, boolean};
use super::survey::read_if_present;
use super::{Declined, Repository, TREE_DEPTH};

/// How much of a tree one checkout writes.
#[derive(Debug, Clone, Copy)]
pub struct Bound {
    /// The most files one checkout writes, and the most directories.
    pub files: usize,
    pub bytes: u64,
}

impl Bound {
    /// The bound every checkout is held to.
    pub const FIXED: Bound = Bound {
        files: 100_000,
        bytes: 2 << 30,
    };
}

/// A checkout that was made.
#[derive(Debug)]
pub struct Made {
    /// The commit whose tree it holds.
    pub commit: ObjectId,
    /// Repository-relative paths a deny rule covers, which were not written.
    pub left_out: Vec<String>,
    /// The claim the session holds on the directory for as long as it holds this, which keeps an
    /// opening session's sweep from taking it for a leftover (CHECKOUT-16). `None` on Windows.
    pub claim: Option<std::sync::Arc<std::fs::File>>,
}

/// Why no checkout was made.
///
/// Each sentence is worded here and carries only the name the caller passes, never text read out
/// of the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// `read_git` would not open the repository.
    Declined(Declined),
    /// git would write a file other than as it is stored.
    Converts(Conversion),
    /// An attributes file a deny rule covers, so whether it has git convert a file is unknown.
    AttributesWithheld,
    /// The refusal was caused by an entry at or under a path the map does not trust. Which check
    /// failed is not said, since the entry's name and size are content of that path
    /// ([CHECKOUT-4](../../../../docs/specs/checkouts.md#CHECKOUT-4)).
    Distrusted,
    /// More files than [`Bound::files`].
    TooManyFiles,
    /// More directories than [`Bound::files`], each name of one counted.
    TooManyDirectories,
    TooManyBytes,
    Name(Name),
    /// The checkout's directory, or its entry under `worktrees/`, already exists.
    Taken,
    /// A file or directory could not be written.
    Unwritable,
}

/// What would have git write a file other than as it is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conversion {
    Filter,
    Ident,
    Encoding,
    EolCrlf,
    AutoCrlf,
    CoreEol,
    /// A `text` attribute where the line ending written is CRLF, as it is on Windows unless
    /// `core.eol` is `lf`.
    Text,
}

/// An entry name git would refuse to check out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Name {
    Dot,
    Separator,
    DotGit,
    /// Not UTF-8, so no permission rule can be held against it.
    NotUtf8,
    /// Two paths the file system takes for one.
    Folded,
    /// A name Windows cannot hold as written, checked on Windows alone.
    Windows,
}

impl From<Declined> for Refused {
    fn from(declined: Declined) -> Self {
        Refused::Declined(declined)
    }
}

impl Refused {
    /// The sentence a delegate's caller reads, for a repository it called `named`, naming
    /// `read_git` itself.
    pub fn describe(&self, named: &str) -> String {
        self.describe_as(named, "read_git")
    }

    /// [`Refused::describe`], naming the reader a `Declined` names as `reader` rather than
    /// always as `read_git`.
    ///
    /// The caller gives a name the reading turn can act on, such as "the repository reader",
    /// where its tool list lacks `read_git` (TOOL-6): the turn asking for a checkout is not
    /// always the turn that would have called `read_git` itself.
    pub fn describe_as(&self, named: &str, reader: &str) -> String {
        let made = "No checkout was made";
        match self {
            Refused::Declined(declined) => format!(
                "{made}, because {reader} would not open the repository: {}",
                declined.describe_as(named, reader)
            ),
            Refused::Converts(conversion) => {
                let what = match conversion {
                    Conversion::Filter => "a filter attribute",
                    Conversion::Ident => "the ident attribute",
                    Conversion::Encoding => "a working-tree-encoding attribute",
                    Conversion::EolCrlf => "the attribute eol=crlf",
                    Conversion::AutoCrlf => "core.autocrlf",
                    Conversion::CoreEol => "core.eol=crlf",
                    Conversion::Text => "a text attribute, which writes CRLF here",
                };
                format!(
                    "{made}: {named} sets {what}, so git would write a file other than as it is \
                     stored."
                )
            }
            Refused::AttributesWithheld => format!(
                "{made}: a deny rule covers a .gitattributes file in {named}, so whether git \
                 would convert a file is unknown."
            ),
            Refused::Distrusted => format!(
                "{made}: the checkout of {named} was refused for an entry under a path the \
                 trust map does not trust."
            ),
            Refused::TooManyFiles => {
                format!("{made}: HEAD in {named} holds more files than a checkout writes.")
            }
            Refused::TooManyDirectories => {
                format!("{made}: HEAD in {named} holds more directories than a checkout walks.")
            }
            Refused::TooManyBytes => {
                format!("{made}: HEAD in {named} holds more bytes than a checkout writes.")
            }
            Refused::Name(name) => {
                let what = match name {
                    Name::Dot => "an entry named . or ..",
                    Name::Separator => "an entry whose name holds a path separator",
                    Name::DotGit => "an entry git takes for .git",
                    Name::NotUtf8 => "a path that is not UTF-8",
                    Name::Folded => "two paths this file system takes for one",
                    Name::Windows => "an entry whose name Windows cannot hold as written",
                };
                format!("{made}: HEAD in {named} holds {what}, which git refuses to check out.")
            }
            Refused::Taken => {
                format!("{made}: the checkout's directory or its entry in {named}/.git exists.")
            }
            Refused::Unwritable => format!("{made}: writing the checkout of {named} failed."),
        }
    }
}

/// The keys of `.git/config` that decide how a file is written. `config.worktree` is not read:
/// it is the main worktree's, and a linked worktree has its own.
pub(super) struct Settings {
    /// Whether git writes this checkout as Git for Windows does. It is the host's, so a test
    /// asks for either through [`Settings::read_for`] or [`make_for`].
    windows: bool,
    autocrlf: bool,
    eol: Option<Vec<u8>>,
    symlinks: bool,
}

impl Settings {
    /// The settings of the repository at `git_dir` as git reads them on Windows where `windows`
    /// and elsewhere where not, whatever the host is.
    pub(super) fn read_for(git_dir: &Path, windows: bool) -> Result<Settings, Refused> {
        let mut settings = Settings {
            windows,
            // Git for Windows sets core.autocrlf in a system file this reader does not open.
            autocrlf: windows,
            eol: None,
            symlinks: cfg!(unix),
        };
        let bytes = read_if_present(git_dir, "config")?.unwrap_or_default();
        let entries = parse_config(&bytes).ok_or(Declined::Format)?;
        for entry in entries {
            if entry.subsection.is_some() {
                continue;
            }
            let value = entry.value.as_deref();
            let flag = || boolean(value).ok_or(Refused::Declined(Declined::Format));
            match (entry.section.as_str(), entry.key.as_str()) {
                ("core", "attributesfile") | ("attr", "tree") => {
                    return Err(Declined::Elsewhere.into());
                }
                ("core", "autocrlf") => {
                    settings.autocrlf =
                        !value.is_some_and(|v| v.eq_ignore_ascii_case(b"input")) && flag()?;
                }
                ("core", "eol") => settings.eol = value.map(<[u8]>::to_ascii_lowercase),
                ("core", "symlinks") => settings.symlinks = flag()?,
                _ => {}
            }
        }
        if settings.autocrlf {
            return Err(Refused::Converts(Conversion::AutoCrlf));
        }
        if settings.eol.as_deref() == Some(b"crlf") {
            return Err(Refused::Converts(Conversion::CoreEol));
        }
        Ok(settings)
    }

    /// Whether a `text` attribute has git write CRLF.
    pub(super) fn text_converts(&self) -> bool {
        self.windows && self.eol.as_deref() != Some(b"lf")
    }
}

/// The first conversion an attributes file sets on any line, whatever path the line matches.
///
/// Every line counts, including a macro's definition, so a pattern no file in the tree matches
/// still refuses the checkout: telling which files a pattern matches is not needed to refuse.
pub(super) fn conversion(bytes: &[u8], text_converts: bool) -> Option<Conversion> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    for line in bytes.split(|b| *b == b'\n') {
        let line = line.trim_start();
        if line.is_empty() || line[0] == b'#' {
            continue;
        }
        let mut tokens = line
            .split(|b| matches!(b, b' ' | b'\t' | b'\r'))
            .filter(|t| !t.is_empty());
        // A quoted pattern may hold a space, so on its line every token is read as an attribute.
        if !line.starts_with(b"\"") {
            tokens.next();
        }
        for token in tokens {
            let (name, value) = match token.find_byte(b'=') {
                Some(at) => (&token[..at], Some(&token[at + 1..])),
                None => (token, None),
            };
            let found = match name {
                b"filter" => Some(Conversion::Filter),
                b"ident" => Some(Conversion::Ident),
                b"working-tree-encoding" => Some(Conversion::Encoding),
                b"eol" if value.is_some_and(|v| v.eq_ignore_ascii_case(b"crlf")) => {
                    Some(Conversion::EolCrlf)
                }
                b"text" if text_converts => Some(Conversion::Text),
                b"crlf" if text_converts && value != Some(b"input") => Some(Conversion::Text),
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

/// Whether git's checks take `name` for `.git`: in any case, as NTFS reads `git~1` or a name
/// ending in dots and spaces or holding a stream, and as HFS+ reads one holding a character it
/// ignores.
fn is_dot_git(name: &[u8]) -> bool {
    let ntfs = |stem: &[u8]| {
        name.len() >= stem.len()
            && name[..stem.len()].eq_ignore_ascii_case(stem)
            && name[stem.len()..]
                .iter()
                .take_while(|b| **b != b':')
                .all(|b| matches!(b, b'.' | b' '))
    };
    ntfs(b".git") || ntfs(b"git~1") || opens_as(name, ".git")
}

/// Whether a file system that ignores case, or HFS+, which also ignores some characters, opens
/// `name` as `file`.
fn opens_as(name: &[u8], file: &str) -> bool {
    let Ok(name) = std::str::from_utf8(name) else {
        return false;
    };
    let kept: String = name
        .chars()
        .filter(|c| {
            !matches!(
                *c as u32,
                0x200c..=0x200f | 0x202a..=0x202e | 0x206a..=0x206f | 0xfeff
            )
        })
        .collect();
    kept.eq_ignore_ascii_case(file)
}

/// Whether Windows holds `name` as written, as Git for Windows checks before writing one: no
/// character it reserves, which takes in `:` and so a drive prefix, no dot or space at the end,
/// and no device name.
fn windows_holds(name: &[u8]) -> bool {
    if name.iter().any(|b| *b < 0x20 || b"<>:\"|?*".contains(b)) {
        return false;
    }
    if matches!(name.last(), Some(b'.' | b' ')) {
        return false;
    }
    let stem = name.split(|b| *b == b'.').next().unwrap_or_default();
    let stem = stem.trim_ascii_end();
    let numbered = |device: &[u8]| {
        stem.len() == 4 && stem[..3].eq_ignore_ascii_case(device) && matches!(stem[3], b'1'..=b'9')
    };
    let device = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device.as_bytes()));
    !(device || numbered(b"COM") || numbered(b"LPT"))
}

/// Why git would refuse to check out an entry named `name`, with Windows' rules where `windows`.
pub(super) fn check_name(name: &[u8], windows: bool) -> Result<(), Name> {
    if name.is_empty() || name == b"." || name == b".." {
        return Err(Name::Dot);
    }
    if name.contains(&b'/') || name.contains(&0) || (windows && name.contains(&b'\\')) {
        return Err(Name::Separator);
    }
    if is_dot_git(name) {
        return Err(Name::DotGit);
    }
    if std::str::from_utf8(name).is_err() {
        return Err(Name::NotUtf8);
    }
    if windows && !windows_holds(name) {
        return Err(Name::Windows);
    }
    Ok(())
}

/// `refused`, or [`Refused::Distrusted`] where the map does not trust `path`, the path of the entry
/// the refusal is about (the tree's own path where it is about a tree). The choice rests on the
/// map's answer for the path and on nothing the entry holds.
fn refusal_at(trusted: &dyn Fn(&str) -> bool, path: &str, refused: Refused) -> Refused {
    let asked = if path.is_empty() { "." } else { path };
    if trusted(asked) {
        refused
    } else {
        Refused::Distrusted
    }
}

/// The path the map is asked about for the entry `name` of the tree at `prefix`: its own path where
/// the name can be keyed, and the tree's where it cannot (empty, `.`, `..`, a separator, a NUL or
/// bytes that are not UTF-8).
fn keyed_path(prefix: &str, name: &[u8]) -> String {
    match std::str::from_utf8(name) {
        Ok(text) if !matches!(text, "" | "." | "..") && !text.contains(['/', '\0']) => {
            join(prefix, text)
        }
        _ => prefix.to_owned(),
    }
}

/// One entry of HEAD's tree that is not a tree.
struct Planned {
    path: String,
    kind: EntryKind,
    id: ObjectId,
    left_out: bool,
}

/// Every non-tree entry of `tree`, with each refusal decided before anything is written.
fn plan(
    repo: &Repository,
    tree: ObjectId,
    withheld: &dyn Fn(&str) -> bool,
    trusted: &dyn Fn(&str) -> bool,
    settings: &Settings,
    bound: Bound,
) -> Result<Vec<Planned>, Refused> {
    let mut planned = Vec::new();
    let mut bytes: u64 = 0;
    // Counted because a tree may name one subtree many times, and each is walked again.
    let mut dirs = 0usize;
    // Indexes into `planned` of the attributes files, which are read once the walk is over.
    let mut attributes = Vec::new();
    // Whether any entry counted so far is at or under a path the map does not trust. A bound passed
    // over such a tree is passed by the total, so the refusal is told as the fixed one.
    let mut counted_distrusted = false;
    let mut pending = vec![(tree, String::new(), 0usize)];
    while let Some((tree, prefix, depth)) = pending.pop() {
        if depth > TREE_DEPTH {
            return Err(refusal_at(trusted, &prefix, Declined::Unreadable.into()));
        }
        let data = repo
            .object(&tree, Kind::Tree)
            .map_err(|e| refusal_at(trusted, &prefix, e.into()))?;
        let listed = TreeRef::from_bytes(&data, HashKind::Sha1)
            .map_err(|_| refusal_at(trusted, &prefix, Declined::Unreadable.into()))?;
        let mut names = HashSet::new();
        for entry in listed.entries {
            let name: &[u8] = entry.filename;
            let keyed = keyed_path(&prefix, name);
            check_name(name, settings.windows)
                .map_err(|why| refusal_at(trusted, &keyed, Refused::Name(why)))?;
            if !names.insert(name) {
                return Err(refusal_at(trusted, &keyed, Refused::Name(Name::Folded)));
            }
            let path = join(&prefix, std::str::from_utf8(name).unwrap_or_default());
            counted_distrusted = counted_distrusted || !trusted(&path);
            let told = |refused: Refused| match counted_distrusted {
                true => Refused::Distrusted,
                false => refused,
            };
            let kind = entry.mode.kind();
            let id = entry.oid.to_owned();
            if kind == EntryKind::Tree {
                dirs += 1;
                if dirs > bound.files {
                    return Err(told(Refused::TooManyDirectories));
                }
                pending.push((id, path, depth + 1));
                continue;
            }
            if planned.len() >= bound.files {
                return Err(told(Refused::TooManyFiles));
            }
            if kind != EntryKind::Commit {
                let size = match repo
                    .objects
                    .header(&id)
                    .map_err(|e| refusal_at(trusted, &path, e.into()))?
                {
                    Some((Kind::Blob, size)) => size,
                    _ => {
                        return Err(refusal_at(trusted, &path, Declined::Unreadable.into()));
                    }
                };
                bytes = bytes.saturating_add(size);
                if bytes > bound.bytes {
                    return Err(told(Refused::TooManyBytes));
                }
            }
            let left_out = withheld(&path);
            if opens_as(name, ".gitattributes")
                && kind != EntryKind::Link
                && kind != EntryKind::Commit
            {
                attributes.push(planned.len());
            }
            planned.push(Planned {
                path,
                kind,
                id,
                left_out,
            });
        }
    }
    // Second pass: the bounds have held for the whole tree, so an attributes file is read only
    // from a tree the checkout may write. The map is asked first, so that a file under a path it
    // does not trust is the fixed refusal whether or not a deny rule also covers it: the
    // withheld refusal says the file exists.
    for at in attributes {
        let file = &planned[at];
        if !trusted(&file.path) {
            return Err(Refused::Distrusted);
        }
        if file.left_out {
            return Err(Refused::AttributesWithheld);
        }
        let blob = repo.object(&file.id, Kind::Blob)?;
        if let Some(found) = conversion(&blob, settings.text_converts()) {
            return Err(Refused::Converts(found));
        }
    }
    planned.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(planned)
}

/// Make a checkout of the repository at `git_dir` at `target`, a directory that must not exist
/// yet, registered as `worktrees/<id>`. `withheld` says, for a repository-relative path, whether
/// a deny rule covers it; such a path is not written. `trusted` says whether the map trusts it;
/// a `.gitattributes` file it does not trust refuses the checkout without being read, and a
/// refusal caused by an entry at or under a path it does not trust is [`Refused::Distrusted`]
/// whatever check failed.
///
/// The repository is one [`super::survey`] has passed, as for [`Repository::open`]. Nothing is
/// written until every refusal is decided, except that two paths the file system takes for one
/// are found by writing them, and a checkout refused then is removed with its `worktrees/` entry.
pub fn make(
    git_dir: &Path,
    target: &Path,
    id: &str,
    withheld: &dyn Fn(&str) -> bool,
    trusted: &dyn Fn(&str) -> bool,
    bound: Bound,
) -> Result<Made, Refused> {
    make_for(git_dir, target, id, withheld, trusted, bound, cfg!(windows))
}

/// [`make`] for a host that writes files as Git for Windows does where `windows` and as git does
/// elsewhere where not, whatever the host is, so a test reaches both from any host.
pub(super) fn make_for(
    git_dir: &Path,
    target: &Path,
    id: &str,
    withheld: &dyn Fn(&str) -> bool,
    trusted: &dyn Fn(&str) -> bool,
    bound: Bound,
    windows: bool,
) -> Result<Made, Refused> {
    make_with(
        (git_dir, target, id),
        (withheld, trusted),
        bound,
        windows,
        &mut |_| {},
    )
}

/// Which paths a checkout withholds and which it trusts, as [`make`] takes them.
type Judges<'a> = (&'a dyn Fn(&str) -> bool, &'a dyn Fn(&str) -> bool);

/// [`make`] that calls `before_put` with the path of each entry after the directory it goes in was
/// opened and before the entry is created there.
///
/// Production passes a function that does nothing. A test passes one that replaces a directory of
/// the checkout with a link, as a program writing in the checkout could.
pub(super) fn make_with(
    (git_dir, target, id): (&Path, &Path, &str),
    (withheld, trusted): Judges<'_>,
    bound: Bound,
    windows: bool,
    before_put: &mut dyn FnMut(&Path),
) -> Result<Made, Refused> {
    let repo = Repository::open(git_dir)?;
    let settings = Settings::read_for(git_dir, windows)?;
    if let Some(bytes) = read_if_present(git_dir, "info/attributes")?
        && let Some(found) = conversion(&bytes, settings.text_converts())
    {
        return Err(Refused::Converts(found));
    }
    let commit = repo.head()?;
    let tree = repo.info(&commit)?.tree;
    let planned = plan(&repo, tree, withheld, trusted, &settings, bound)?;

    let worktrees = git_dir.join("worktrees");
    if std::fs::symlink_metadata(&worktrees).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(Declined::Linked.into());
    }
    let admin = worktrees.join(id);
    let claim = create_claimed(target)?;
    let claimed = std::fs::create_dir_all(&worktrees)
        .map_err(|_| Refused::Unwritable)
        .and_then(|()| create_dir(&admin).map_err(|e| taken_or(e, Refused::Taken)));
    if let Err(refused) = claimed {
        let _ = std::fs::remove_dir_all(target);
        return Err(refused);
    }
    let written = Writing::new(&repo, target, &settings, trusted, before_put)
        .and_then(|made| made.write(&planned, &admin, commit));
    if let Err(refused) = written {
        let _ = std::fs::remove_dir_all(target);
        let _ = std::fs::remove_dir_all(&admin);
        return Err(refused);
    }
    Ok(Made {
        commit,
        left_out: planned
            .into_iter()
            .filter(|p| p.left_out)
            .map(|p| p.path)
            .collect(),
        claim: claim.map(std::sync::Arc::new),
    })
}

/// The mode a checkout's directory is at while a session holds it, and the only one the sweep
/// takes.
#[cfg(unix)]
const CLAIMED: u32 = 0o700;

/// The mode it is made at, before its lock is held. A sweep arriving between the two steps finds
/// a mode it leaves alone.
#[cfg(unix)]
const UNCLAIMED: u32 = 0o500;

/// The mode a session keeps the directory at where it could not lock it, so no sweep takes it.
#[cfg(unix)]
const UNCLAIMABLE: u32 = 0o1700;

/// Make the checkout's directory and, on Unix, lock it before anything is written there
/// (CHECKOUT-16). It is made at [`UNCLAIMED`], locked, and only then opened to its owner.
#[cfg(unix)]
fn create_claimed(target: &Path) -> Result<Option<std::fs::File>, Refused> {
    use rustix::fs::{FlockOperation, Mode, OFlags};
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let mut builder = std::fs::DirBuilder::new();
    builder.mode(UNCLAIMED);
    builder
        .create(target)
        .map_err(|e| taken_or(e, Refused::Taken))?;
    let opened = rustix::fs::open(
        target,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map(std::fs::File::from);
    let directory = match opened {
        Ok(directory) => directory,
        Err(_) => {
            let _ = std::fs::remove_dir(target);
            return Err(Refused::Unwritable);
        }
    };
    let deadline = Instant::now() + Duration::from_secs(1);
    let locked = loop {
        match rustix::fs::flock(&directory, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => break true,
            Err(rustix::io::Errno::INTR) => {}
            Err(rustix::io::Errno::WOULDBLOCK) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => break false,
        }
    };
    let mode = if locked { CLAIMED } else { UNCLAIMABLE };
    if directory
        .set_permissions(std::fs::Permissions::from_mode(mode))
        .is_err()
    {
        let _ = std::fs::remove_dir(target);
        return Err(Refused::Unwritable);
    }
    Ok(Some(directory))
}

#[cfg(not(unix))]
fn create_claimed(target: &Path) -> Result<Option<std::fs::File>, Refused> {
    create_dir(target).map_err(|e| taken_or(e, Refused::Taken))?;
    Ok(None)
}

/// Take the lock on a checkout's directory a resume brought back, so a session opening beside this
/// one does not take it for a leftover. `None` where the directory is not one this account's
/// session made, or on Windows.
#[cfg(unix)]
pub fn reclaim(target: &Path) -> Option<std::sync::Arc<std::fs::File>> {
    use rustix::fs::{FlockOperation, Mode, OFlags};
    let directory = std::fs::File::from(
        rustix::fs::open(
            target,
            OFlags::RDONLY
                | OFlags::DIRECTORY
                | OFlags::NOFOLLOW
                | OFlags::CLOEXEC
                | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .ok()?,
    );
    rustix::fs::flock(&directory, FlockOperation::NonBlockingLockExclusive).ok()?;
    Some(std::sync::Arc::new(directory))
}

#[cfg(not(unix))]
pub fn reclaim(_target: &Path) -> Option<std::sync::Arc<std::fs::File>> {
    None
}

/// Remove each directory under `directory`, a workspace's `checkouts/<key>`, that is a checkout
/// no session record lists and no running session holds, with its `worktrees/<id>` entry in
/// `git_dir` (CHECKOUT-16). Answers the ids it removed.
///
/// Takes only a plain `c<number>` name, a directory and not a link, owned by whoever owns
/// `directory`, still at the mode a claimed checkout is left at, and whose lock it holds through
/// the removal. Every failure leaves a directory where it is: the cost of that is disk, and the
/// cost of the other answer is a live session's files. `git_dir` has to be a directory and not a
/// link, since the removal reaches into it. Nothing is removed on Windows.
#[cfg(unix)]
pub fn sweep(git_dir: &Path, directory: &Path, listed: &dyn Fn(&str) -> bool) -> Vec<String> {
    use rustix::fs::{FlockOperation, Mode, OFlags};
    use std::os::unix::fs::MetadataExt;
    let mut taken = Vec::new();
    let is_dir =
        |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_dir());
    if !is_dir(git_dir) || !is_dir(directory) {
        return taken;
    }
    let Some(owner) = std::fs::symlink_metadata(directory).ok().map(|m| m.uid()) else {
        return taken;
    };
    let Ok(entries) = std::fs::read_dir(directory) else {
        return taken;
    };
    for entry in entries.flatten() {
        let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let numbered = id
            .strip_prefix('c')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if !numbered || listed(&id) {
            continue;
        }
        let path = entry.path();
        let Ok(held) = rustix::fs::open(
            &path,
            OFlags::RDONLY
                | OFlags::DIRECTORY
                | OFlags::NOFOLLOW
                | OFlags::CLOEXEC
                | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map(std::fs::File::from) else {
            continue;
        };
        // Held through the removal, so two sessions opening at once do not both take it.
        if rustix::fs::flock(&held, FlockOperation::NonBlockingLockExclusive).is_err() {
            continue;
        }
        let Ok(found) = held.metadata() else {
            continue;
        };
        if found.uid() != owner || found.mode() & 0o7777 != CLAIMED {
            continue;
        }
        if remove(git_dir, &path, &id).is_ok() {
            taken.push(id);
        }
    }
    taken
}

#[cfg(not(unix))]
pub fn sweep(_git_dir: &Path, _directory: &Path, _listed: &dyn Fn(&str) -> bool) -> Vec<String> {
    Vec::new()
}

/// The checkouts under `directory`, a workspace's `checkouts/<key>`, that `listed` does not name,
/// by number (CHECKOUT-16). Answers each with its id and path, and removes nothing.
///
/// Takes a plain `c<number>` name that is a directory and not a link, as [`sweep`] does. Where no
/// lock can say whether another session holds one, as on Windows, naming it is all that is safe.
pub fn unlisted(directory: &Path, listed: &dyn Fn(&str) -> bool) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut found: Vec<(u64, String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_str()?.to_owned();
            let number: u64 = id
                .strip_prefix('c')
                .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))?
                .parse()
                .ok()?;
            let path = entry.path();
            let plain = std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_dir());
            (plain && !listed(&id)).then_some((number, id, path))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, id, path)| (id, path)).collect()
}

/// The most entries of one directory [`highest_number`] reads, so a directory holding a great many
/// names costs a bounded read.
const NUMBERS_READ: usize = 10_000;

/// The most digits of a number [`highest_number`] takes, so no name moves a session's numbering
/// further than a million.
const NUMBER_DIGITS: usize = 6;

/// The highest `n` among the entries named `c<n>` in `directories`, a workspace's
/// `checkouts/<key>` and the repository's `worktrees/` (CHECKOUT-5). Answers `None` where none is.
///
/// Reads names only, never what is in an entry, and takes a plain `c` and up to six digits and
/// nothing else, whether the entry is a directory, a file or a link. A directory that is a link, or
/// is not readable, holds no number.
pub fn highest_number(directories: &[&Path]) -> Option<u64> {
    let mut highest = None;
    for directory in directories {
        let plain =
            std::fs::symlink_metadata(directory).is_ok_and(|found| found.file_type().is_dir());
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        if !plain {
            continue;
        }
        for entry in entries.flatten().take(NUMBERS_READ) {
            let name = entry.file_name();
            let Some(digits) = name.to_str().and_then(|name| name.strip_prefix('c')) else {
                continue;
            };
            if digits.is_empty()
                || digits.len() > NUMBER_DIGITS
                || !digits.bytes().all(|b| b.is_ascii_digit())
            {
                continue;
            }
            if let Ok(number) = digits.parse::<u64>() {
                highest = highest.max(Some(number));
            }
        }
    }
    highest
}

/// Remove a checkout [`make`] made: its directory and its `worktrees/<id>` entry, and nothing else.
///
/// A link is never followed. A `worktrees` directory that is one is left alone, as [`make`] would
/// not have written through it, and so is an `id` that is not a plain name.
pub fn remove(git_dir: &Path, target: &Path, id: &str) -> Result<(), Refused> {
    let entry = entry_of(git_dir, id)?;
    gone(target)?;
    gone(&entry)
}

/// Remove the `worktrees/<id>` entry [`make`] wrote for a checkout, and nothing else, so that no
/// entry names a checkout once its directory is taken whole by something else.
///
/// The refusals are [`remove`]'s: a link is never followed, and an `id` that is not a plain name,
/// or a `worktrees` directory that is a link, is left alone.
pub fn remove_worktree_entry(git_dir: &Path, id: &str) -> Result<(), Refused> {
    gone(&entry_of(git_dir, id)?)
}

/// Where the entry for checkout `id` is, where `id` is a plain name and `worktrees` is not a link.
fn entry_of(git_dir: &Path, id: &str) -> Result<PathBuf, Refused> {
    let plain = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric());
    let worktrees = git_dir.join("worktrees");
    if !plain
        || std::fs::symlink_metadata(&worktrees).is_ok_and(|meta| meta.file_type().is_symlink())
    {
        return Err(Declined::Linked.into());
    }
    Ok(worktrees.join(id))
}

/// Remove `path` and what is in it. A path that is not there is removed.
fn gone(path: &Path) -> Result<(), Refused> {
    match std::fs::remove_dir_all(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Refused::Unwritable),
        _ => Ok(()),
    }
}

/// Why a file was not put into, or taken out of, a checkout by [`carry`] or [`uncarry`]
/// ([CHECKOUT-23](../../../../docs/specs/checkouts.md#CHECKOUT-23)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carry {
    /// A name on the way is one the checkout refuses to hold, as it refuses one in HEAD's tree.
    Name(Name),
    /// A link, or a file where a directory has to be, stands on the way, or a directory stands
    /// where the file goes. Nothing is followed and no directory is replaced.
    InTheWay,
    /// The source held more than the limit it was given.
    TooMuch,
    /// A file or directory could not be written or removed.
    Unwritable,
}

/// What a file is written under, beside its place, before it replaces the one a checkout holds. The
/// process and a count follow it, so no name a tree holds is the one taken.
const CARRYING: &str = ".bravebot-carrying";

/// Put what `source` holds, up to `limit` bytes, at `relative` in the checkout at `target`, as a
/// file readable by its owner alone, and runnable by it where `executable`, and answer how many
/// bytes that was.
///
/// The bytes go from one file to the other and the driver holds none of them. They are written
/// beside the place and moved into it, so a copy that fails leaves what the checkout had there, and
/// the directories the copy made are removed again. A file or a link the checkout already holds at
/// that place is replaced. Each directory on the way is made, at the mode a checkout's directories
/// have, or found to be a directory and not a link, and every name on the way is held to what a
/// checkout's own names are held to, before anything is made.
///
/// On Unix every directory on the way is opened from the one above it without following a link,
/// and the file is made, moved and removed relative to the directory that holds it, so a directory
/// replaced by a link after it was checked is refused rather than written through. Elsewhere the
/// writes are made by path, and such a link is followed (CHECKOUT-23, Known costs).
pub fn carry(
    target: &Path,
    relative: &str,
    source: &mut impl std::io::Read,
    executable: bool,
    limit: u64,
) -> Result<u64, Carry> {
    carry_with(target, relative, source, executable, limit, &mut |_| {})
}

/// [`carry`] that calls `before_open` with the path of each directory on the way after it is
/// checked and before it is entered, and with the file's path before it is written. Production
/// passes a function that does nothing; a test passes one that puts a link in a directory's place.
pub(crate) fn carry_with(
    target: &Path,
    relative: &str,
    source: &mut impl std::io::Read,
    executable: bool,
    limit: u64,
    before_open: &mut dyn FnMut(&Path),
) -> Result<u64, Carry> {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let parts: Vec<&str> = relative.split('/').collect();
    for part in &parts {
        check_name(part.as_bytes(), cfg!(windows)).map_err(Carry::Name)?;
    }
    let beside = format!(
        "{CARRYING}-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    );
    let Some((last, on_the_way)) = parts.split_last() else {
        return Err(Carry::InTheWay);
    };
    #[cfg(unix)]
    {
        carry_beneath(
            target,
            on_the_way,
            last,
            &beside,
            source,
            (executable, limit),
            before_open,
        )
    }
    #[cfg(not(unix))]
    {
        let _ = (on_the_way, last);
        carry_by_path(
            target,
            &parts,
            &beside,
            source,
            executable,
            limit,
            before_open,
        )
    }
}

/// What is at `name` in the directory open as `held`, read without following a link.
#[cfg(unix)]
fn kind_at(
    held: &rustix::fd::OwnedFd,
    name: &str,
) -> Result<rustix::fs::FileType, rustix::io::Errno> {
    rustix::fs::statat(held, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)
        .map(|stat| rustix::fs::FileType::from_raw_mode(stat.st_mode))
}

/// The directory `name` in the one open as `held`, refused where a link stands there.
#[cfg(unix)]
fn enter(held: &rustix::fd::OwnedFd, name: &str) -> Result<rustix::fd::OwnedFd, Carry> {
    use rustix::fs::OFlags;
    rustix::fs::openat(
        held,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|_| Carry::Unwritable)
}

/// [`carry_with`] on Unix, through directory descriptors held from `target` down.
#[cfg(unix)]
fn carry_beneath(
    target: &Path,
    on_the_way: &[&str],
    last: &str,
    beside: &str,
    source: &mut impl std::io::Read,
    (executable, limit): (bool, u64),
    before_open: &mut dyn FnMut(&Path),
) -> Result<u64, Carry> {
    let mut chain =
        vec![bravebot_sandbox::beneath::directory(target).map_err(|_| Carry::Unwritable)?];
    // The depth of each directory made here, which is also the index in `chain` of the one above it.
    let mut made: Vec<usize> = Vec::new();
    let done = carry_steps(
        (&mut chain, &mut made),
        target,
        (on_the_way, last, beside),
        source,
        (executable, limit),
        before_open,
    );
    if done.is_err() {
        for depth in made.iter().rev() {
            if let (Some(parent), Some(name)) = (chain.get(*depth), on_the_way.get(*depth)) {
                rustix::fs::unlinkat(parent, *name, rustix::fs::AtFlags::REMOVEDIR).ok();
            }
        }
    }
    done
}

/// The steps of [`carry_beneath`]: each directory it opens is pushed on `chain`, and the depth of
/// each one it makes on `made`, so the caller can take the made ones out again where a step fails.
#[cfg(unix)]
fn carry_steps(
    (chain, made): (&mut Vec<rustix::fd::OwnedFd>, &mut Vec<usize>),
    target: &Path,
    (on_the_way, last, beside): (&[&str], &str, &str),
    source: &mut impl std::io::Read,
    (executable, limit): (bool, u64),
    before_open: &mut dyn FnMut(&Path),
) -> Result<u64, Carry> {
    use rustix::fs::{AtFlags, FileType, Mode, OFlags};
    use rustix::io::Errno;
    let mut at = target.to_path_buf();
    for (depth, part) in on_the_way.iter().enumerate() {
        at.push(part);
        let parent = chain.last().ok_or(Carry::Unwritable)?;
        match kind_at(parent, part) {
            Ok(FileType::Directory) => {}
            Ok(_) => return Err(Carry::InTheWay),
            Err(Errno::NOENT) => {
                rustix::fs::mkdirat(parent, *part, Mode::from_raw_mode(0o700))
                    .map_err(|_| Carry::Unwritable)?;
                made.push(depth);
            }
            Err(_) => return Err(Carry::Unwritable),
        }
        before_open(&at);
        let child = enter(parent, part)?;
        chain.push(child);
    }
    let parent = chain.last().ok_or(Carry::Unwritable)?;
    match kind_at(parent, last) {
        Ok(FileType::Directory) => return Err(Carry::InTheWay),
        Ok(_) | Err(Errno::NOENT) => {}
        Err(_) => return Err(Carry::Unwritable),
    }
    at.push(last);
    before_open(&at);
    let mut file = std::fs::File::from(
        rustix::fs::openat(
            parent,
            beside,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(if executable { 0o700 } else { 0o600 }),
        )
        .map_err(|_| Carry::Unwritable)?,
    );
    let copied = std::io::copy(
        &mut std::io::Read::take(&mut *source, limit.saturating_add(1)),
        &mut file,
    );
    drop(file);
    let moved = match copied {
        Ok(copied) if copied > limit => Err(Carry::TooMuch),
        Ok(copied) => rustix::fs::renameat(parent, beside, parent, last)
            .map(|()| copied)
            .map_err(|_| Carry::Unwritable),
        Err(_) => Err(Carry::Unwritable),
    };
    if moved.is_err() {
        rustix::fs::unlinkat(parent, beside, AtFlags::empty()).ok();
    }
    moved
}

/// [`carry_with`] where no directory descriptor can be held: by path.
#[cfg(not(unix))]
fn carry_by_path(
    target: &Path,
    parts: &[&str],
    beside: &str,
    source: &mut impl std::io::Read,
    executable: bool,
    limit: u64,
    before_open: &mut dyn FnMut(&Path),
) -> Result<u64, Carry> {
    let mut at = target.to_path_buf();
    // Made only after every name on the way is checked, so a refused name leaves no directory.
    let mut missing = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        at.push(part);
        let last = index + 1 == parts.len();
        if !missing.is_empty() {
            if !last {
                missing.push(at.clone());
            }
            continue;
        }
        match std::fs::symlink_metadata(&at) {
            Ok(found) if last && !found.file_type().is_dir() => {}
            Ok(found) if !found.file_type().is_dir() || last => return Err(Carry::InTheWay),
            Ok(_) => before_open(&at),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if !last {
                    missing.push(at.clone());
                }
            }
            Err(_) => return Err(Carry::Unwritable),
        }
    }
    let mut made = Vec::new();
    let done = missing
        .iter()
        .try_for_each(|directory| create_dir(directory).map(|()| made.push(directory.clone())))
        .map_err(|_| Carry::Unwritable)
        .and_then(|()| {
            let beside = at.with_file_name(beside);
            before_open(&at);
            let copied = new_file(&beside, executable).and_then(|mut file| {
                std::io::copy(
                    &mut std::io::Read::take(&mut *source, limit.saturating_add(1)),
                    &mut file,
                )
            });
            let moved = match copied {
                Ok(copied) if copied > limit => Err(Carry::TooMuch),
                Ok(copied) => std::fs::rename(&beside, &at)
                    .map(|()| copied)
                    .map_err(|_| Carry::Unwritable),
                Err(_) => Err(Carry::Unwritable),
            };
            if moved.is_err() {
                let _ = std::fs::remove_file(&beside);
            }
            moved
        });
    if done.is_err() {
        for directory in made.iter().rev() {
            let _ = std::fs::remove_dir(directory);
        }
    }
    done
}

/// Take the file or link at `relative` out of the checkout at `target`, and the directories that
/// leave empty, and say whether there was one.
///
/// Nothing is followed: a link on the way, or a directory where the file is, is left alone and
/// refused. A path the checkout does not hold is not an error, since it is already as asked.
///
/// On Unix each directory on the way is opened from the one above it without following a link,
/// and the file and the emptied directories are removed relative to the directory that holds
/// them, so a directory replaced by a link after it was checked is refused rather than removed
/// through. Elsewhere they are removed by path, and such a link is followed (CHECKOUT-23, Known
/// costs).
pub fn uncarry(target: &Path, relative: &str) -> Result<bool, Carry> {
    uncarry_with(target, relative, &mut |_| {})
}

/// [`uncarry`] that calls `before_open` with the path of each directory on the way after it is
/// checked and before it is entered, and with the file's path before it is removed.
pub(crate) fn uncarry_with(
    target: &Path,
    relative: &str,
    before_open: &mut dyn FnMut(&Path),
) -> Result<bool, Carry> {
    #[cfg(unix)]
    {
        use rustix::fs::{AtFlags, FileType};
        use rustix::io::Errno;
        let parts: Vec<&str> = relative.split('/').collect();
        for part in &parts {
            check_name(part.as_bytes(), cfg!(windows)).map_err(Carry::Name)?;
        }
        let Some((last, on_the_way)) = parts.split_last() else {
            return Ok(false);
        };
        let mut at = target.to_path_buf();
        let mut chain =
            vec![bravebot_sandbox::beneath::directory(target).map_err(|_| Carry::Unwritable)?];
        for part in on_the_way {
            at.push(part);
            let parent = chain.last().ok_or(Carry::Unwritable)?;
            match kind_at(parent, part) {
                Ok(FileType::Directory) => {}
                Ok(_) => return Err(Carry::InTheWay),
                Err(Errno::NOENT) => return Ok(false),
                Err(_) => return Err(Carry::Unwritable),
            }
            before_open(&at);
            let child = enter(parent, part)?;
            chain.push(child);
        }
        let parent = chain.last().ok_or(Carry::Unwritable)?;
        match kind_at(parent, last) {
            Ok(FileType::Directory) => return Err(Carry::InTheWay),
            Ok(_) => {}
            Err(Errno::NOENT) => return Ok(false),
            Err(_) => return Err(Carry::Unwritable),
        }
        at.push(last);
        before_open(&at);
        rustix::fs::unlinkat(parent, *last, AtFlags::empty()).map_err(|_| Carry::Unwritable)?;
        // Directories only this file held go with it, as they would from a working directory it
        // was deleted from. One that holds anything else stays, and the checkout itself is never
        // removed: `chain` without its last entry holds each directory above one on the way.
        for (above, name) in chain.iter().rev().skip(1).zip(on_the_way.iter().rev()) {
            if rustix::fs::unlinkat(above, *name, AtFlags::REMOVEDIR).is_err() {
                break;
            }
        }
        Ok(true)
    }
    #[cfg(not(unix))]
    {
        uncarry_by_path(target, relative, before_open)
    }
}

/// [`uncarry_with`] where no directory descriptor can be held: by path.
#[cfg(not(unix))]
fn uncarry_by_path(
    target: &Path,
    relative: &str,
    before_open: &mut dyn FnMut(&Path),
) -> Result<bool, Carry> {
    let mut at = target.to_path_buf();
    let mut parts = relative.split('/').peekable();
    while let Some(part) = parts.next() {
        check_name(part.as_bytes(), cfg!(windows)).map_err(Carry::Name)?;
        at.push(part);
        let last = parts.peek().is_none();
        match std::fs::symlink_metadata(&at) {
            Ok(found) if last && !found.file_type().is_dir() => {
                before_open(&at);
                remove_entry(&at, &found)?;
                // Directories only this file held go with it, as they would from a working
                // directory it was deleted from. One that holds anything else stays.
                let mut above = at.parent();
                while let Some(directory) = above.filter(|directory| *directory != target) {
                    if std::fs::remove_dir(directory).is_err() {
                        break;
                    }
                    above = directory.parent();
                }
                return Ok(true);
            }
            Ok(found) if !found.file_type().is_dir() || last => return Err(Carry::InTheWay),
            Ok(_) => before_open(&at),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err(Carry::Unwritable),
        }
    }
    Ok(false)
}

/// Remove the file or link `found` describes at `path`. A link to a directory is removed as a
/// directory on Windows, where it is one.
#[cfg(not(unix))]
fn remove_entry(path: &Path, found: &std::fs::Metadata) -> Result<(), Carry> {
    std::fs::remove_file(path)
        .or_else(|error| match found.file_type().is_symlink() {
            true => std::fs::remove_dir(path),
            false => Err(error),
        })
        .map_err(|_| Carry::Unwritable)
}

/// How long measuring one checkout may take. It holds up the delegate's parent as the delegate
/// ends. A five-gigabyte build directory of 30,000 files is walked in a fraction of a second with
/// the file system's cache warm.
pub const MEASURING: Duration = Duration::from_secs(2);

/// What a checkout takes on disk, for a person deciding whether to remove it
/// ([CHECKOUT-15](../../../../docs/specs/checkouts.md#CHECKOUT-15)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// The bytes the file system gives everything beneath it. On Unix a file with several names
    /// is counted once. On Windows each name is counted, at the file's length.
    pub bytes: u64,
    /// Whether every directory was read. Where one was not, or the walk stopped at its deadline,
    /// `bytes` is a lower bound.
    pub whole: bool,
}

/// A size rounded the way a person reads it, in the one unit it is shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Amount {
    /// Whole kilobytes, rounded up.
    Kilobytes(u64),
    /// Tenths of a megabyte.
    Megabytes(u64),
    /// Tenths of a gigabyte.
    Gigabytes(u64),
}

impl Size {
    /// Kilobytes under a megabyte, megabytes under a gigabyte and gigabytes from there, the unit
    /// chosen after rounding so that a size just short of a megabyte reads as `1.0 MB`.
    pub fn amount(&self) -> Amount {
        let kilobytes = self.bytes.div_ceil(1 << 10);
        if kilobytes < 1 << 10 {
            return Amount::Kilobytes(kilobytes);
        }
        let tenths = |unit: u64| {
            let tenths = (u128::from(self.bytes) * 10 + u128::from(unit) / 2) / u128::from(unit);
            u64::try_from(tenths).unwrap_or(u64::MAX)
        };
        match tenths(1 << 20) {
            megabytes if megabytes < 10 << 10 => Amount::Megabytes(megabytes),
            _ => Amount::Gigabytes(tenths(1 << 30)),
        }
    }

    /// The amount as a person reads it in the catalog they chose: `5.3 MB` in English, `5,3 Mo` where
    /// the catalog says so. A lower bound is the caller's to say, since the words that mark one
    /// belong to the sentence the size sits in.
    pub fn said(&self) -> String {
        use bravebot_i18n::t;
        let tenths = |tenths: u64| {
            format!(
                "{}{}{}",
                tenths / 10,
                t!(number_decimal_separator),
                tenths % 10
            )
        };
        match self.amount() {
            Amount::Kilobytes(kilobytes) => t!(kilobytes, size = kilobytes.to_string()),
            Amount::Megabytes(megabytes) => t!(megabytes, size = tenths(megabytes)),
            Amount::Gigabytes(gigabytes) => t!(gigabytes, size = tenths(gigabytes)),
        }
    }

    /// Both sizes together, whole only where both are.
    pub fn and(self, other: Size) -> Size {
        Size {
            bytes: self.bytes.saturating_add(other.bytes),
            whole: self.whole && other.whole,
        }
    }
}

/// Measure the directory at `target`, stopping at `deadline`.
///
/// No link is followed, so a link counts as itself and not as what it names, and a link in place
/// of `target` is not measured at all. Nothing is decided from a name: a build directory is
/// counted like any other, since that is where the size is.
///
/// On Unix each directory is listed from a descriptor opened beneath one held on `target`, one name
/// at a time with no link followed, so a directory replaced by a link after its parent listed it,
/// which a stage can do to a checkout in the system temporary directory (CHECKOUT-6), is not
/// measured and the size is a lower bound. Elsewhere each directory is listed by path, and such a
/// link is followed.
pub fn size(target: &Path, deadline: Instant) -> Size {
    let mut size = Size {
        bytes: 0,
        whole: true,
    };
    if !std::fs::symlink_metadata(target).is_ok_and(|meta| meta.is_dir()) {
        size.whole = false;
        return size;
    }
    #[cfg(unix)]
    measure_beneath(target, deadline, &mut size);
    #[cfg(not(unix))]
    measure_by_path(target, deadline, &mut size);
    size
}

/// [`size`] on Unix. A file with two names is counted once, since a build hard-links what it
/// produces, and each entry counts the blocks given it, which is what `du` counts.
#[cfg(unix)]
fn measure_beneath(target: &Path, deadline: Instant, size: &mut Size) {
    use bravebot_sandbox::beneath::Listed;
    use rustix::fs::FileType;
    let mut counted = HashSet::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        #[cfg(test)]
        super::status::before_listing(&relative.to_string_lossy());
        let Ok((listed, entries)) = Listed::beneath(target, &relative)
            .and_then(|listed| listed.entries().map(|entries| (listed, entries)))
        else {
            size.whole = false;
            continue;
        };
        for (name, _) in entries {
            if Instant::now() >= deadline {
                size.whole = false;
                return;
            }
            let Ok(found) = listed.stat(&name) else {
                size.whole = false;
                continue;
            };
            if FileType::from_raw_mode(found.st_mode) == FileType::Directory {
                pending.push(relative.join(&name));
            } else if found.st_nlink >= 2 && !counted.insert((found.st_dev, found.st_ino)) {
                continue;
            }
            let blocks = u64::try_from(found.st_blocks).unwrap_or(0);
            size.bytes = size.bytes.saturating_add(blocks.saturating_mul(512));
        }
    }
}

/// [`size`] where no descriptor can be held: each directory is listed by path.
#[cfg(not(unix))]
fn measure_by_path(target: &Path, deadline: Instant, size: &mut Size) {
    let mut pending = vec![target.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            size.whole = false;
            continue;
        };
        for entry in entries {
            if Instant::now() >= deadline {
                size.whole = false;
                return;
            }
            // `DirEntry::metadata` does not follow a link.
            let Ok((path, meta)) = entry.and_then(|entry| Ok((entry.path(), entry.metadata()?)))
            else {
                size.whole = false;
                continue;
            };
            if meta.is_dir() {
                pending.push(path);
            }
            size.bytes = size.bytes.saturating_add(meta.len());
        }
    }
}

fn taken_or(error: std::io::Error, taken: Refused) -> Refused {
    if error.kind() == std::io::ErrorKind::AlreadyExists {
        taken
    } else {
        Refused::Unwritable
    }
}

/// A directory created rather than adopted, readable by its owner alone.
fn create_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = std::fs::DirBuilder::new();
    builder.create(path)
}

/// A file created rather than adopted, readable by its owner alone, and runnable by its owner
/// where `executable`, since the owner's execute bit is the one git compares.
#[cfg(not(unix))]
fn create_file(path: &Path, executable: bool, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    new_file(path, executable)?.write_all(bytes)
}

/// [`new_file`] for `name` in the directory open as `held`, refused where anything, a link
/// included, is already there.
#[cfg(unix)]
fn new_file_at(
    held: &rustix::fd::OwnedFd,
    name: &str,
    executable: bool,
) -> std::io::Result<std::fs::File> {
    use rustix::fs::{Mode, OFlags};
    Ok(std::fs::File::from(rustix::fs::openat(
        held,
        name,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(if executable { 0o700 } else { 0o600 }),
    )?))
}

#[cfg(not(unix))]
fn new_file(path: &Path, executable: bool) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, if executable { 0o700 } else { 0o600 });
    #[cfg(not(unix))]
    let _ = executable;
    options.open(path)
}

/// A link to `target`, which carries its own path's label, so whether one can be made does not
/// rest on what it holds: a NUL, which no link holds, is written as `_`, and on Windows bytes that
/// are not UTF-8 as U+FFFD. On Unix [`Writing::put`] makes the link beneath the checkout's
/// descriptor in the same way.
#[cfg(windows)]
fn create_link(target: &[u8], path: &Path) -> std::io::Result<()> {
    let target = String::from_utf8_lossy(target).replace('\0', "_");
    std::os::windows::fs::symlink_file(target, path)
}

struct Writing<'a> {
    repo: &'a Repository,
    target: &'a Path,
    /// The checkout's directory, held open so that each entry is created beneath it one name at a
    /// time and a directory of the checkout replaced with a link is refused rather than written
    /// through (CHECKOUT-23).
    #[cfg(unix)]
    held: rustix::fd::OwnedFd,
    settings: &'a Settings,
    trusted: &'a dyn Fn(&str) -> bool,
    /// Directories this checkout created, as the tree spells them.
    dirs: HashSet<String>,
    before_put: &'a mut dyn FnMut(&Path),
}

/// One index entry: a path, the mode the tree gives it and the stat data of what was written.
struct Row<'a> {
    path: &'a str,
    mode: u32,
    id: ObjectId,
    stat: Stat,
    skip_worktree: bool,
}

impl<'a> Writing<'a> {
    fn new(
        repo: &'a Repository,
        target: &'a Path,
        settings: &'a Settings,
        trusted: &'a dyn Fn(&str) -> bool,
        before_put: &'a mut dyn FnMut(&Path),
    ) -> Result<Self, Refused> {
        Ok(Writing {
            repo,
            target,
            #[cfg(unix)]
            held: bravebot_sandbox::beneath::hold(target).map_err(|_| Refused::Unwritable)?,
            settings,
            trusted,
            dirs: HashSet::new(),
            before_put,
        })
    }

    fn write(mut self, planned: &[Planned], admin: &Path, commit: ObjectId) -> Result<(), Refused> {
        let mut rows = Vec::with_capacity(planned.len());
        for entry in planned {
            let mode = match entry.kind {
                EntryKind::BlobExecutable => 0o100755,
                EntryKind::Link => 0o120000,
                EntryKind::Commit => 0o160000,
                _ => 0o100644,
            };
            let mut row = Row {
                path: &entry.path,
                mode,
                id: entry.id,
                stat: Stat::default(),
                skip_worktree: entry.left_out,
            };
            if entry.left_out {
                rows.push(row);
                continue;
            }
            // A failure writing an entry is told as the fixed refusal where the entry's path is
            // one the map does not trust: a name the file system takes for another, one it cannot
            // hold and a size it cannot take are all facts about that entry.
            match self.put(entry) {
                Ok(Some(stat)) => row.stat = stat,
                Ok(None) => {}
                Err(refused) => return Err(refusal_at(self.trusted, &entry.path, refused)),
            }
            rows.push(row);
        }

        let unwritable = |_| Refused::Unwritable;
        let checkout = absolute(self.target)?;
        let entry = absolute(admin)?;
        std::fs::write(admin.join("HEAD"), format!("{}\n", commit.to_hex())).map_err(unwritable)?;
        std::fs::write(admin.join("commondir"), "../..\n").map_err(unwritable)?;
        std::fs::write(admin.join("gitdir"), format!("{checkout}/.git\n")).map_err(unwritable)?;
        std::fs::write(admin.join("index"), index(&rows)?).map_err(unwritable)?;
        let gitdir = format!("gitdir: {entry}\n");
        #[cfg(unix)]
        {
            use std::io::Write as _;
            new_file_at(&self.held, ".git", false)
                .and_then(|mut file| file.write_all(gitdir.as_bytes()))
                .map_err(unwritable)
        }
        #[cfg(not(unix))]
        create_file(&self.target.join(".git"), false, gitdir.as_bytes()).map_err(unwritable)
    }

    /// Write one entry and the directories above it beneath the checkout's descriptor, answering
    /// the stat data of what was written, or `None` for a submodule's empty directory.
    ///
    /// Each directory is created and then opened relative to the one above it without following a
    /// link, so a directory replaced with a link after it was made is refused, and nothing is
    /// created through it.
    #[cfg(unix)]
    fn put(&mut self, entry: &Planned) -> Result<Option<Stat>, Refused> {
        use rustix::fs::{AtFlags, Mode, OFlags};
        let folded = || Refused::Name(Name::Folded);
        let taken = |error: rustix::io::Errno| taken_or(error.into(), folded());
        let (directories, name) = match entry.path.rsplit_once('/') {
            Some((directories, name)) => (Some(directories), name),
            None => (None, entry.path.as_str()),
        };
        let mut opened: Option<rustix::fd::OwnedFd> = None;
        let mut spelled = String::new();
        for part in directories.into_iter().flat_map(|d| d.split('/')) {
            if !spelled.is_empty() {
                spelled.push('/');
            }
            spelled.push_str(part);
            let parent = opened.as_ref().unwrap_or(&self.held);
            if self.dirs.insert(spelled.clone()) {
                rustix::fs::mkdirat(parent, part, Mode::from_raw_mode(0o700)).map_err(taken)?;
            }
            let next = rustix::fs::openat(
                parent,
                part,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| Refused::Unwritable)?;
            opened = Some(next);
        }
        let parent = opened.as_ref().unwrap_or(&self.held);
        (self.before_put)(&self.target.join(&entry.path));
        match entry.kind {
            EntryKind::Commit => {
                rustix::fs::mkdirat(parent, name, Mode::from_raw_mode(0o700)).map_err(taken)?;
                Ok(None)
            }
            EntryKind::Link if self.settings.symlinks => {
                let blob = self.repo.object(&entry.id, Kind::Blob)?;
                let target: Vec<u8> = blob
                    .iter()
                    .map(|b| if *b == 0 { b'_' } else { *b })
                    .collect();
                rustix::fs::symlinkat(target.as_slice(), parent, name).map_err(taken)?;
                let found = rustix::fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)
                    .map_err(|_| Refused::Unwritable)?;
                Ok(Some(Stat::of_stat(&found)))
            }
            kind => {
                use std::io::Write as _;
                let blob = self.repo.object(&entry.id, Kind::Blob)?;
                let mut file = new_file_at(parent, name, kind == EntryKind::BlobExecutable)
                    .map_err(|e| taken_or(e, folded()))?;
                file.write_all(&blob).map_err(|_| Refused::Unwritable)?;
                let meta = file.metadata().map_err(|_| Refused::Unwritable)?;
                Ok(Some(Stat::of(&meta)))
            }
        }
    }

    /// Write one entry and the directories above it, answering the stat data of what was written,
    /// or `None` for a submodule's empty directory. By path: a directory of the checkout replaced
    /// with a link after it was made is written through (CHECKOUT-23, Known costs "The open race is
    /// closed on Unix alone").
    #[cfg(not(unix))]
    fn put(&mut self, entry: &Planned) -> Result<Option<Stat>, Refused> {
        let folded = || Refused::Name(Name::Folded);
        self.parents(&entry.path)?;
        let path = self.target.join(&entry.path);
        (self.before_put)(&path);
        match entry.kind {
            EntryKind::Commit => create_dir(&path).map_err(|e| taken_or(e, folded()))?,
            EntryKind::Link if self.settings.symlinks => {
                let blob = self.repo.object(&entry.id, Kind::Blob)?;
                create_link(&blob, &path).map_err(|e| taken_or(e, folded()))?;
            }
            kind => {
                let blob = self.repo.object(&entry.id, Kind::Blob)?;
                let executable = kind == EntryKind::BlobExecutable;
                create_file(&path, executable, &blob).map_err(|e| taken_or(e, folded()))?;
            }
        }
        if entry.kind == EntryKind::Commit {
            return Ok(None);
        }
        let meta = std::fs::symlink_metadata(&path).map_err(|_| Refused::Unwritable)?;
        Ok(Some(Stat::of(&meta)))
    }

    /// Create each directory above `path` not yet created, refusing one something already holds.
    #[cfg(not(unix))]
    fn parents(&mut self, path: &str) -> Result<(), Refused> {
        let mut at = 0;
        while let Some(slash) = path[at..].find('/') {
            let dir = &path[..at + slash];
            if self.dirs.insert(dir.to_owned()) {
                create_dir(&self.target.join(dir))
                    .map_err(|e| taken_or(e, Refused::Name(Name::Folded)))?;
            }
            at += slash + 1;
        }
        Ok(())
    }
}

/// A path written into git's files, which name each other by absolute path.
fn absolute(path: &Path) -> Result<String, Refused> {
    let path: PathBuf = std::path::absolute(path).map_err(|_| Refused::Unwritable)?;
    let text = path.to_str().ok_or(Refused::Unwritable)?;
    Ok(if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.to_owned()
    })
}

/// `.git/index` for `rows`: version 2, or 3 where an entry carries skip-worktree, which is an
/// extended flag.
fn index(rows: &[Row<'_>]) -> Result<Vec<u8>, Refused> {
    let extended = rows.iter().any(|row| row.skip_worktree);
    let mut out = b"DIRC".to_vec();
    out.extend_from_slice(&(if extended { 3u32 } else { 2 }).to_be_bytes());
    out.extend_from_slice(&(rows.len() as u32).to_be_bytes());
    for row in rows {
        let start = out.len();
        for word in row.stat.words(row.mode) {
            out.extend_from_slice(&word.to_be_bytes());
        }
        out.extend_from_slice(row.id.as_bytes());
        let mut flags = row.path.len().min(0xfff) as u16;
        if row.skip_worktree {
            flags |= FLAG_EXTENDED;
        }
        out.extend_from_slice(&flags.to_be_bytes());
        if row.skip_worktree {
            out.extend_from_slice(&EXTENDED_SKIP_WORKTREE.to_be_bytes());
        }
        out.extend_from_slice(row.path.as_bytes());
        let padded = (out.len() - start + 8) & !7;
        out.resize(start + padded, 0);
    }
    let mut hasher = gix_hash::hasher(HashKind::Sha1);
    hasher.update(&out);
    let sum = hasher.try_finalize().map_err(|_| Refused::Unwritable)?;
    out.extend_from_slice(sum.as_bytes());
    Ok(out)
}
