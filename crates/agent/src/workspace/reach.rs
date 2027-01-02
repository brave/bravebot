//! Which directories the workspace reaches, and what the session was let reach beyond them: opening
//! and closing a directory, moving the root, the `references` block, and the paths and hosts a
//! person granted. These work on typed names and the file system's answers about directories. None
//! of it reads a file's bytes or gives anything a label.

use super::{Workspace, WorkspaceError, destination, expand_home, locked, refuse_unkeyable};
use crate::scratch::ScratchDirectory;
use bravebot_core::spelling::own_share_drive_path;
use bravebot_filetype::network_path::is_network_path;
use bravebot_i18n::t;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// Refuse `found`, a directory as it stands at its resolved path, unless it is the directory a
/// session record holds `recorded` for (SANDBOX-18). The comparison is
/// [`ScratchDirectory::stands_as_recorded`].
fn refuse_unless_recorded(
    found: &ScratchDirectory,
    recorded: Option<(u64, u64)>,
    directory: &str,
) -> Result<(), WorkspaceError> {
    if found.stands_as_recorded(recorded) {
        return Ok(());
    }
    Err(WorkspaceError::Invalid {
        path: directory.to_string(),
        reason: t!(session_reopen_not_the_recorded_directory),
    })
}

/// Whether a directory name a person typed is refused as a network path before the file system is
/// asked about it: [`is_network_path`] answers `true` and the name is not this machine's own share,
/// which is keyed as the drive path it names (TRUST-18).
///
/// The text-only decision every door that takes a typed name shares: [`existing_directory`] refuses
/// on it, and the startup count of `--add-dir` names skips on it (CLI-11), so a name the count skips
/// is a name opening refuses, and one it counts is one opening admits (SHARE-001). The file system
/// lookup and the registration stay with each caller.
pub fn is_refused_as_a_typed_network_path(directory: &str) -> bool {
    is_network_path(directory) && own_share_drive_path(directory).is_none()
}

/// Why a network path is not opened. Given for every name [`is_network_path`] answers `true` for,
/// including `//x` on a host that reads it as an ordinary path. Carries no wording: the planner's
/// and a person's are chosen where it is shown ([`WorkspaceError::NetworkPath`]).
fn refused_as_a_network_path(directory: &str) -> WorkspaceError {
    WorkspaceError::NetworkPath {
        path: directory.to_string(),
    }
}

/// Refuse `directory`, a name that was not typed by a person here, where it is a network path
/// ([`is_network_path`]), this machine's own share (`\\localhost\C$\x`) included.
///
/// The strict check for every route whose names come from somewhere else: a settings file, an
/// editor's `additionalDirectories` (ACP-9) and the path a tool asks to be opened. Decided from the
/// text alone, before the name is joined, expanded or resolved, so no call on it reaches the host it
/// names. A checkout supplies the settings layers that are merged into `additionalDirectories`, so
/// the name is not one a person typed, and a person who wants a drive that is a share writes the
/// drive letter (TRUST-18, PERM-13). The person-typed rule is
/// [`is_refused_as_a_typed_network_path`].
pub fn refuse_network_path_from_settings(directory: &str) -> Result<(), WorkspaceError> {
    match is_network_path(directory) {
        true => Err(refused_as_a_network_path(directory)),
        false => Ok(()),
    }
}

/// The checks a directory name a person typed has to pass before anything is asked about where it
/// sits: not a network path, absolute, resolvable, and a directory, reported in that order. It
/// reads only the name and file system metadata and assigns no label. The caller's own earlier and
/// later checks stay with the caller, since their order decides which error a name that fails
/// several reports.
///
/// A network path is refused from its text, before `is_absolute` and `canonicalize`, because on
/// Windows resolving `\\host\share` connects to `host`. This machine's own share is not one that
/// reaches another host, and a person's typed `\\localhost\C$\work` is keyed as the drive path it
/// names (TRUST-18), so it goes on to be resolved. The name is judged as it was spelled, so a host
/// that reads `//x` as an ordinary path refuses it as well.
pub(super) fn existing_directory(directory: &str) -> Result<PathBuf, WorkspaceError> {
    if is_refused_as_a_typed_network_path(directory) {
        return Err(refused_as_a_network_path(directory));
    }
    let candidate = Path::new(directory);
    if !candidate.is_absolute() {
        return Err(WorkspaceError::Invalid {
            path: directory.to_string(),
            reason: "must be an absolute path",
        });
    }

    let canonical = candidate.canonicalize().map_err(|e| WorkspaceError::Io {
        path: directory.to_string(),
        detail: e.to_string(),
    })?;

    if !canonical.is_dir() {
        return Err(WorkspaceError::Invalid {
            path: directory.to_string(),
            reason: "must be a directory",
        });
    }
    Ok(canonical)
}

/// The name a person, a settings file, or `--add-dir` gave a directory, resolved against `root`,
/// as an absolute path.
///
/// A relative name means a path under `root`: a directory a session, a settings file, or
/// `--add-dir` names is one `/cd`, `/add-dir`, `/add-dir close` and `--add-dir` all read against
/// the working directory the same way, through this one function (CLI-11, TRUST-9), so
/// `--add-dir ../notes` and `/add-dir ../notes` cannot resolve apart.
///
/// The leading `.` and `..` of a relative name are cleaned against `root` here, and the
/// remaining components are appended in order. `root` is expected to be canonical, so it holds
/// no link for a `..` to step over, and `../notes` becomes `<parent of root>/notes`, which is
/// the spelling an opened directory is recorded under and so the one `/add-dir close` matches
/// before it asks the file system where the name leads. A `..` after a name is left alone, since
/// that name may be a link and the file system takes the `..` from the link's target (TRUST-10).
///
/// A relative name against a `root` that is not text is refused. The `String` this returns
/// becomes a reach grant and a trust key, and a rendering of `root` that replaces the bytes it
/// cannot show names another directory (PATH-002). A name that is already absolute needs no
/// `root`.
///
/// Not `~`. A leading `~` means something different to each caller: the terminal's `/cd` and
/// `/add-dir` expand it to the home directory themselves, for CMDLINE-4 (a `~` the person types
/// and a `~` the planner writes in a command line are to name the same file); `--add-dir` leaves
/// it to the shell, which ordinarily expands it before this is ever called, and a settings
/// file's own reading of it is [`Workspace::with_references`]'s to decide. A caller that wants a
/// leading `~` expanded does so before calling this.
pub fn named_directory(root: &Path, typed: &str) -> Result<String, WorkspaceError> {
    if Path::new(typed).is_absolute() {
        return Ok(typed.to_string());
    }
    let not_text = || WorkspaceError::Invalid {
        path: typed.to_string(),
        reason: t!(session_directory_root_not_text),
    };
    if root.to_str().is_none() {
        return Err(not_text());
    }

    let mut resolved = root.to_path_buf();
    let mut components = Path::new(typed).components().peekable();
    while let Some(leading) = components.peek() {
        match leading {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            _ => break,
        }
        components.next();
    }
    resolved.extend(components);
    resolved
        .into_os_string()
        .into_string()
        .map_err(|_| not_text())
}

/// A directory the person's settings named and the workspace opened (REFER-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Referenced {
    /// What the person calls it.
    pub alias: String,
    /// The directory, canonical.
    pub path: PathBuf,
    /// The person's own words about when to consult it.
    pub description: Option<String>,
}

/// Why an entry of the `references` block did not open (REFER-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceProblem {
    /// The settings reader could not use the entry.
    Unusable(bravebot_config::ReferenceFault),
    /// The directory could not be opened, for the reason carried.
    NotOpened(String),
}

/// One path the person let programs reach for the session (SANDBOX-28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathReach {
    pub path: PathBuf,
    /// Whether programs may write it as well as read it.
    pub write: bool,
    /// What the planner said it was for.
    pub why: String,
    /// The device and inode `path` had when the grant was made, read without following a link.
    /// None where nothing was at the path or the platform reports none, and then only the
    /// judgement of [`PathReach::stands`] applies.
    pub identity: Option<(u64, u64)>,
}

/// The device and inode of whatever is at `path`, without following a link.
fn identity_of(found: &std::fs::Metadata) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((found.dev(), found.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = found;
        None
    }
}

impl PathReach {
    /// A grant of `path`, with the identity it has now.
    pub fn new(path: PathBuf, write: bool, why: String) -> Self {
        let identity = Self::identity_at(&path);
        Self {
            path,
            write,
            why,
            identity,
        }
    }

    /// The device and inode of whatever is at `path` now, read without following a link. None
    /// where nothing is there or the platform reports none.
    pub fn identity_at(path: &Path) -> Option<(u64, u64)> {
        std::fs::symlink_metadata(path)
            .ok()
            .and_then(|found| identity_of(&found))
    }

    /// Whether the name still leads to what the person approved, judged as each stage starts
    /// (SANDBOX-28).
    ///
    /// A name with nothing at it holds, since a row opens nothing. Where something is at it, the
    /// name must not be a link, none of its parents may be one, it must be the device and inode
    /// approved, and with a `home` the request is judged again as a new one for the same access
    /// would be: it may not lead to a credential or persistence location, `~/.ssh` or the state
    /// directory, or a place above the home directory. Decided from file system metadata and the
    /// path alone.
    pub fn stands(&self, home: Option<&Path>, state: Option<&Path>) -> bool {
        let Ok(found) = std::fs::symlink_metadata(&self.path) else {
            return true;
        };
        if found.file_type().is_symlink() {
            return false;
        }
        if let Some(approved) = self.identity
            && identity_of(&found) != Some(approved)
        {
            return false;
        }
        if bravebot_sandbox::rules::resolved(&self.path) != self.path {
            return false;
        }
        home.is_none_or(|home| {
            bravebot_sandbox::rules::judged_request(
                &self.path,
                self.write,
                Some(home),
                state,
                &bravebot_sandbox::rules::Rules::none(),
            )
            .is_ok_and(|judged| judged == self.path)
        })
    }
}

/// The hosts a person answered a prompt about for the session (SANDBOX-24).
#[derive(Debug, Default)]
pub(super) struct HostGrants {
    /// Allowed, oldest first.
    allowed: Vec<String>,
    /// Declined, so the same host is not asked about again this session.
    declined: std::collections::BTreeSet<String>,
}

/// What changed when the working directory moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// The new primary root, canonical.
    pub root: PathBuf,
    /// Directories that were open and are not any more, in the order they closed, the one left
    /// behind first. Empty is possible: moving into a directory that was already open closes
    /// nothing but the root it replaces.
    pub closed: Vec<PathBuf>,
}

/// Whether two directories are the same tree, or one holds the other.
///
/// Component-wise, so `/work/srcfoo` is not taken to be inside `/work/src`. A test on the
/// characters would close a directory that merely shares a prefix with the new root's name.
fn overlaps(one: &Path, other: &Path) -> bool {
    one.starts_with(other) || other.starts_with(one)
}

impl Workspace {
    /// The directory a name would open, without opening it.
    ///
    /// Every reason a name cannot be opened is decided here, so a caller that has to show the path
    /// before opening one shows what opening it would actually reach: a name is canonicalized, so
    /// `shared` pointing at `/` is the filesystem root and not the spelling in front of it. A
    /// question about the spelling would be collecting an answer to a different question.
    ///
    /// A directory already inside the primary root is refused. It is reachable by its relative path
    /// already, and admitting it would give one file two spellings, one governed by the project's
    /// trust rules and one by its own.
    ///
    /// So is one whose resolved name the trust map cannot key a rule under, which is what a share
    /// resolves to on Windows: `refuse_unkeyable` says why.
    ///
    /// And so is the session's own directory, for the reason a directory inside the root is: it is
    /// reachable already, and adding it would put a rule the user wrote over a directory whose whole
    /// point is carrying none.
    ///
    /// So is a directory at or inside a credential location or a persistence location (SANDBOX-18,
    /// SANDBOX-30). A directory that holds one is not refused for it.
    ///
    /// A name that is a network path is refused before it is resolved, so no call reaches the host it
    /// names (TRUST-18). This machine's own share is let through to be resolved as the drive path it
    /// names, which is for a name a person typed: a name from a settings file is refused first by
    /// [`refuse_network_path_from_settings`].
    ///
    /// Every name is refused, before any of that, where a settings layer asked for the file tools to
    /// stay inside the workspace: see [`Workspace::with_reads_kept_inside`] and PERM-16. A caller
    /// that would have put the name to a person reports the refusal instead, which is what PERM-13
    /// already requires of a name that cannot be opened whatever the answer.
    pub fn resolve_directory(&self, directory: &str) -> Result<PathBuf, WorkspaceError> {
        // First, and without touching the filesystem: the refusal is a standing one, so it does not
        // depend on what is at the name or on which of the reasons below a name would have failed
        // for. Every door that opens a directory comes through here, `/add-dir`, `--add-dir` and a
        // name a settings file asked about alike, so this is the one place it has to be said
        // (PERM-16).
        if self.reads_stay_inside() {
            return Err(WorkspaceError::Invalid {
                path: directory.to_string(),
                // Not "is outside the workspace": the refusal is returned above without looking at
                // the name, so it is also given for a path inside the workspace, and a reason
                // stating where the path sits would be false there. What is true of every name is
                // that none opens while the key is set, which is also what tells somebody not to
                // try a different path.
                reason: "cannot be opened while permissions.readsStayInWorkspace keeps the file \
                         tools inside the workspace",
            });
        }
        let canonical = (self.door_resolver)(directory)?;
        self.admit_resolved_directory(directory, canonical, self.door_backslash_separates)
    }

    /// The refusals of [`Workspace::resolve_directory`] that look at where `canonical`, the name
    /// `directory` resolved to, sits. `backslash_separates` is the host's answer about what
    /// separates, which a caller outside the tests takes from the workspace's host answer
    /// (`BACKSLASH_SEPARATES` unless a test supplied one): asked of a name from another host, it
    /// lets the refusal of an unkeyable name be exercised everywhere.
    ///
    /// It refuses a directory inside the workspace, another path to an open tree, the session's own
    /// directory, a directory at or inside a credential location or a persistence location, and a
    /// name the trust map cannot key.
    pub(super) fn admit_resolved_directory(
        &self,
        directory: &str,
        canonical: PathBuf,
        backslash_separates: bool,
    ) -> Result<PathBuf, WorkspaceError> {
        if canonical.starts_with(&self.root) {
            return Err(WorkspaceError::Invalid {
                path: directory.to_string(),
                reason: "is already inside the workspace, so it can be named relatively",
            });
        }

        // The same tree under another name: a macOS firmlink, a Linux bind mount. Its files would
        // have two names, the name under the working directory and the name under this one, and the
        // trust map and the writer reservation are asked about one. Refused here with the other
        // refusals, since every door that opens a directory comes through this function (TRUST-9).
        #[cfg(unix)]
        if let Some(reason) = self.is_another_path_to_an_open_tree(&canonical) {
            return Err(WorkspaceError::Invalid {
                path: directory.to_string(),
                reason,
            });
        }

        if self.reaches_scratch(&canonical) {
            return Err(WorkspaceError::Invalid {
                path: directory.to_string(),
                reason: "is the session's own directory, which is reachable already",
            });
        }

        // A directory added here becomes a session directory, which a stage may read and write.
        // The macOS profile lets a row at a credential location lift the refusal of it, so the
        // location is refused here on every platform (SANDBOX-18).
        if self.home.as_deref().is_some_and(|home| {
            bravebot_sandbox::rules::inside_a_credential_location(
                &canonical,
                home,
                self.state.as_deref(),
            )
        }) {
            return Err(WorkspaceError::Invalid {
                path: directory.to_string(),
                reason: "is or lies inside a credential location, which cannot be added",
            });
        }

        // A file a stage writes in a persistence location runs later outside the sandbox, and a
        // row on a directory at or inside one keeps its write, so such a directory is refused here
        // on every platform as a credential location is (SANDBOX-18, SANDBOX-30). A directory that
        // holds a location is not inside one and is still added.
        if self.home.as_deref().is_some_and(|home| {
            bravebot_sandbox::rules::inside_a_persistence_location(&canonical, home)
        }) {
            return Err(WorkspaceError::Invalid {
                path: directory.to_string(),
                reason: "is or lies inside a persistence location, which cannot be added",
            });
        }

        refuse_unkeyable(&canonical, directory, backslash_separates)?;

        Ok(canonical)
    }

    /// Whether `canonical` is the session's own directory or a directory inside it.
    ///
    /// Not a directory that holds it: the temporary directory it sits in is one a person may open by
    /// name, and the answer they give about that is theirs to give.
    pub fn reaches_scratch(&self, canonical: &Path) -> bool {
        self.scratch()
            .is_some_and(|directory| canonical.starts_with(directory))
    }

    /// Also allow paths inside `directory`, which must exist.
    ///
    /// Returns the canonical path, which is what the caller records trust against and shows the
    /// user: the name they typed may be a symlink or contain `..`, and the rule has to be about the
    /// directory that was actually opened.
    pub fn add_directory(&mut self, directory: &str) -> Result<PathBuf, WorkspaceError> {
        self.open_directory(directory)
    }

    /// [`Workspace::add_directory`] through a shared reference, for the one route that opens a
    /// directory in the middle of a turn, where the turn holds a clone of the workspace and the
    /// session's own copy has to see the directory after it (PATHREQ-7).
    ///
    /// The directory is recorded by device and inode as it is added, and a stage is given a row
    /// for it only while its name still leads there (SANDBOX-18). The file tools hold the name
    /// that is returned.
    pub fn open_directory(&self, directory: &str) -> Result<PathBuf, WorkspaceError> {
        self.open_directory_as(directory, None)
    }

    /// [`Workspace::open_directory`] for a directory a session record holds, which opens only
    /// where `directory` still leads to the directory the record holds `recorded` for: its device
    /// and inode, or None where the record holds none (SANDBOX-18).
    ///
    /// The name is resolved once, and the resolved path is the one compared with `recorded` and
    /// the one the row is made for. A name that leads elsewhere now, or a record that holds no
    /// identity where this platform reads one, is refused and nothing is opened. The interval
    /// between this and the sandbox opening the row remains, as it does for any row.
    pub fn reopen_directory(
        &self,
        directory: &str,
        recorded: Option<(u64, u64)>,
    ) -> Result<PathBuf, WorkspaceError> {
        self.open_directory_as(directory, Some(recorded))
    }

    /// `expected` is what a record holds for the directory, where it is being reopened from one.
    fn open_directory_as(
        &self,
        directory: &str,
        expected: Option<Option<(u64, u64)>>,
    ) -> Result<PathBuf, WorkspaceError> {
        let canonical = self.resolve_directory(directory)?;

        // The programs list is written after the identity check and before the directory is open,
        // so a refused reopen leaves nothing behind and there is still no moment when a stage may
        // write a directory the programs list does not hold.
        let mut added = locked(&self.added);
        if let Some(open) = added.iter().find(|open| open.path() == canonical) {
            // Already open, as the directory it was when it was opened: that is the one the record
            // has to hold.
            if let Some(recorded) = expected {
                refuse_unless_recorded(open, recorded, directory)?;
            }
            bravebot_sandbox::programs::keep_out_with_checkout(&canonical);
        } else {
            // Asked again under the lock: two opens of two paths to one tree both pass the check in
            // `resolve_directory` while neither is in the list, and the second to take the lock
            // would otherwise add the pair (TRUST-9).
            #[cfg(unix)]
            {
                let held: Vec<PathBuf> =
                    added.iter().map(|open| open.path().to_path_buf()).collect();
                if let Some(reason) = self.refuse_a_second_path_among(&canonical, &held) {
                    return Err(WorkspaceError::Invalid {
                        path: directory.to_string(),
                        reason,
                    });
                }
            }
            // Recorded as the directory it is now, so a name that later leads elsewhere is not
            // taken for it (SANDBOX-18). A name that cannot be read as a directory is not opened.
            let made = ScratchDirectory::observed(canonical.clone()).ok_or_else(|| {
                WorkspaceError::Invalid {
                    path: directory.to_string(),
                    reason: "must be a directory",
                }
            })?;
            if let Some(recorded) = expected {
                refuse_unless_recorded(&made, recorded, directory)?;
            }
            bravebot_sandbox::programs::keep_out_with_checkout(&canonical);
            added.push(made);
        }
        Ok(canonical)
    }

    /// Whether `directory`, as [`Workspace::add_directory`] returned it, holds the working
    /// directory, so that no delegate is given a checkout while it is open (CHECKOUT-7).
    ///
    /// Decided from the two paths alone, both of which a person typed.
    pub fn ends_checkouts(&self, directory: &Path) -> bool {
        self.root.starts_with(directory)
    }

    /// Open every directory the person's settings name as a reference, and keep what each is for
    /// (REFER-3).
    ///
    /// Reachability and nothing else, as `--add-dir` is: no rule is recorded in the trust map, so
    /// what a reference holds is read on the footing of any file the person has not vouched for.
    /// A `~` starts a path from the home directory this workspace was built with. An entry that
    /// cannot be opened is kept as a problem for the caller to report and the rest still open, since
    /// one stale entry must not leave the others unavailable.
    #[must_use]
    pub fn with_references(
        mut self,
        entries: &[bravebot_config::Reference],
        unread: &[(String, bravebot_config::ReferenceFault)],
    ) -> Self {
        for (alias, fault) in unread {
            self.reference_problems
                .push((alias.clone(), ReferenceProblem::Unusable(*fault)));
        }
        for entry in entries {
            let opened = expand_home(&entry.path, self.home.as_deref())
                .map_err(|reason| WorkspaceError::Invalid {
                    path: entry.path.clone(),
                    reason,
                })
                .and_then(|expanded| match expanded {
                    // Refused rather than rendered with replacement characters, so the directory
                    // opened is the one the home directory and the entry name together.
                    Some(path) => match path.to_str() {
                        Some(text) => self.add_directory(text),
                        None => Err(WorkspaceError::Invalid {
                            path: entry.path.clone(),
                            reason: "expands to a path that is not text",
                        }),
                    },
                    None => self.add_directory(&entry.path),
                });
            match opened {
                Ok(path) => self.references.push(Referenced {
                    alias: entry.alias.clone(),
                    path,
                    description: entry.description.clone(),
                }),
                Err(error) => self.reference_problems.push((
                    entry.alias.clone(),
                    ReferenceProblem::NotOpened(error.to_string()),
                )),
            }
        }
        self
    }

    /// The references that opened and are still open, in alias order (REFER-3).
    ///
    /// A reference closed since, with `/add-dir close`, `/clear` or a `/cd` that overlapped it, is
    /// left out, so the planner is never told of a directory its file tools would refuse.
    pub fn references(&self) -> impl Iterator<Item = &Referenced> {
        let added = self.added_directories();
        self.references
            .iter()
            .filter(move |reference| added.contains(&reference.path))
    }

    /// Each open reference as the alias it is written under after an `@` and its directory
    /// (REFER-6).
    pub fn reference_sources(&self) -> Vec<(String, PathBuf)> {
        self.references()
            .map(|reference| (reference.alias.clone(), reference.path.clone()))
            .collect()
    }

    /// The entries that did not open, with the alias each was written under (REFER-3).
    pub fn reference_problems(&self) -> &[(String, ReferenceProblem)] {
        &self.reference_problems
    }

    /// The directories a file that a bare program name resolves to may not lie in if it is to be
    /// taken for one the system provides (CMDLINE-8): the working directory, every directory added
    /// by name and every directory the session has left or closed, each with the checkout that
    /// holds it ([`bravebot_sandbox::programs::with_checkout`]).
    ///
    /// A session begun in a subdirectory has the `bin` of the checkout above it on `$PATH` as readily
    /// as one begun at the root, and a directory left with `/cd` or closed keeps its `bin` there.
    /// Decided from the directories the person opened and from which of their ancestors hold a
    /// `.git`, never from a file's contents. Read when a line is about to run and not when the turn
    /// begins, since a directory can be added in the middle of one (PATHREQ-7).
    pub fn unproven_directories(&self) -> Vec<PathBuf> {
        let mut directories: Vec<PathBuf> = Vec::new();
        // A delegate in a checkout has the checkout as its root, so the working directory the
        // checkout was made from, which is the person's own tree, is among the directories it is
        // not in (CHECKOUT-7).
        let made_from = self
            .checkout()
            .map(|info| info.working_directory().to_path_buf());
        let open = std::iter::once(self.root.clone())
            .chain(self.added_directories())
            .chain(self.left.iter().cloned())
            .chain(made_from);
        for directory in open {
            for held in bravebot_sandbox::programs::with_checkout(&directory) {
                if !directories.contains(&held) {
                    directories.push(held);
                }
            }
        }
        // A directory a stage was allowed to write is one a program can be put in, whether or not
        // it is on `$PATH`, such as the `bin` of a virtualenv outside the project.
        for reach in self.path_reach() {
            if reach.write && !directories.contains(&reach.path) {
                directories.push(reach.path);
            }
        }
        directories
    }

    /// The directories added by name, in the order they were added.
    pub fn added_directories(&self) -> Vec<PathBuf> {
        locked(&self.added)
            .iter()
            .map(|open| open.path().to_path_buf())
            .collect()
    }

    /// The working directories and closed added directories the session has left, oldest first.
    ///
    /// A stage wrote in each while it was open and closing one does not remove what was written,
    /// so a file in one, or in the checkout that held it, is as much the plan's as one in a
    /// directory still open (SANDBOX-20). Not a row of any stage.
    pub fn left_directories(&self) -> Vec<PathBuf> {
        self.left.clone()
    }

    /// The working directory and every directory added by name, each as the directory it was when
    /// the session opened or added it, which is what a stage is given a row for only while its
    /// name still leads there (SANDBOX-18). The working directory comes first.
    ///
    /// A working directory that could not be read as a directory when it was recorded is left out,
    /// and so is given no row.
    pub fn session_directories(&self) -> Vec<ScratchDirectory> {
        self.root_made
            .iter()
            .cloned()
            .chain(locked(&self.added).iter().cloned())
            .collect()
    }

    /// The directories added by name, each as the directory it was when the session added it, in
    /// the order they were added. The working directory is not among them, as it is in
    /// [`Workspace::session_directories`]. A session record keeps these by device and inode, so a
    /// resume can tell a name that has been relinked (SANDBOX-18).
    pub fn added_session_directories(&self) -> Vec<ScratchDirectory> {
        locked(&self.added).iter().cloned().collect()
    }

    /// Let programs reach `path` for the rest of the session, bound to what is at the name now.
    /// See [`Workspace::grant_path_reach_seen`].
    pub fn grant_path_reach(&self, path: PathBuf, write: bool, why: String) {
        let seen = PathReach::identity_at(&path);
        self.grant_path_reach_seen(path, write, why, seen);
    }

    /// Let programs reach `path` for the rest of the session, bound to `seen`, the device and
    /// inode read when the question was drawn (SANDBOX-28). A name that leads elsewhere by the time
    /// a stage starts is then given no row, so a directory put at the name between the question and
    /// the yes is not granted.
    ///
    /// A second grant of a path already held keeps one row. It is writable if either grant was
    /// while `seen` is the identity the row holds, `None` included. Where it differs the row is
    /// another directory than the one the earlier grant was for, so the access is the new
    /// request's alone and a write given for the old directory does not carry over.
    pub fn grant_path_reach_seen(
        &self,
        path: PathBuf,
        write: bool,
        why: String,
        seen: Option<(u64, u64)>,
    ) {
        let mut held = locked(&self.kept.path_reach);
        let again = PathReach {
            path,
            write,
            why,
            identity: seen,
        };
        match held.iter_mut().find(|row| row.path == again.path) {
            Some(row) => {
                if row.identity == again.identity {
                    row.write |= again.write;
                } else {
                    row.write = again.write;
                }
                row.why = again.why;
                row.identity = again.identity;
            }
            None => held.push(again),
        }
    }

    /// The paths programs may reach by the person's leave, oldest first.
    pub fn path_reach(&self) -> Vec<PathReach> {
        locked(&self.kept.path_reach).clone()
    }

    /// Let programs reach `hosts` for the rest of the session, on top of the allowed-hosts list.
    ///
    /// Each is a name the sandbox crate accepted for a record. A host held already is not added
    /// twice. A host both declined and granted is not asked about, since a grant outranks a decline.
    pub fn grant_hosts(&self, hosts: &[String]) {
        let mut held = locked(&self.host_grants);
        for host in hosts {
            if !held.allowed.contains(host) {
                held.allowed.push(host.clone());
            }
        }
    }

    /// Remember that the person declined `hosts`, so they are not asked about them again.
    pub fn decline_hosts(&self, hosts: &[String]) {
        let mut held = locked(&self.host_grants);
        held.declined.extend(hosts.iter().cloned());
    }

    /// The hosts programs may reach by the person's leave, oldest first.
    pub fn granted_hosts(&self) -> Vec<String> {
        locked(&self.host_grants).allowed.clone()
    }

    /// Of `hosts`, those the person has neither allowed nor declined this session.
    pub fn unanswered_hosts(&self, hosts: &[String]) -> Vec<String> {
        let held = locked(&self.host_grants);
        hosts
            .iter()
            .filter(|host| !held.allowed.contains(host) && !held.declined.contains(*host))
            .cloned()
            .collect()
    }

    /// End the grant numbered `number`, counting from one in `path_reach` order.
    pub fn end_path_reach(&self, number: usize) -> Option<PathReach> {
        let mut held = locked(&self.kept.path_reach);
        (number >= 1 && number <= held.len()).then(|| held.remove(number - 1))
    }

    /// Work in `directory` from now on, which must exist.
    ///
    /// The primary root is what a relative path means, so moving it moves the whole of what this
    /// workspace is about. Returns the canonical path, and the directories that were open and are
    /// no longer, which the caller has to tell the user about: reach that goes quietly is reach
    /// somebody will discover by being refused a file they could read a minute ago.
    ///
    /// **Nothing may overlap the new root.** The directory left behind is closed, and so is any
    /// added directory inside the new root or containing it. That is not tidiness: a directory the
    /// root reaches is reachable already, and leaving it open would record a second open directory
    /// for a path under the root to be named under, with nothing to choose between them
    /// ([`Workspace::trust_key`]). An added directory that overlaps nothing is left open, since the
    /// user opened it by name and moving elsewhere does not withdraw that.
    ///
    /// **The session's own directory is not a working directory.** It is removed when the session
    /// ends, so a root inside it is a root that goes while the session is still using it, and every
    /// read, write and run afterwards fails against a directory that is no longer there.
    ///
    /// **Refused while the session keeps a checkout** (CHECKOUT-16). The checkout is keyed under
    /// the directory the session is in, and the record that lists it moves with the session, so a
    /// move would leave the checkout keyed under the directory it left. The refusal names each one.
    pub fn change_root(&mut self, directory: &str) -> Result<Moved, WorkspaceError> {
        let kept: Vec<String> = self
            .session_checkouts()
            .into_iter()
            .map(|checkout| checkout.id)
            .collect();
        if !kept.is_empty() {
            return Err(WorkspaceError::KeepsCheckouts { ids: kept });
        }
        let canonical = (self.door_resolver)(directory)?;
        self.move_root_to(directory, canonical, self.door_backslash_separates)
    }

    /// The part of [`Workspace::change_root`] that looks at where `canonical`, the name
    /// `directory` resolved to, sits, and the move itself. `backslash_separates` is the host's
    /// answer about what separates, which a caller outside the tests takes from the workspace's
    /// host answer (`BACKSLASH_SEPARATES` unless a test supplied one): asked of a name from another
    /// host, it lets the refusal of an unkeyable name be exercised everywhere.
    pub(super) fn move_root_to(
        &mut self,
        directory: &str,
        canonical: PathBuf,
        backslash_separates: bool,
    ) -> Result<Moved, WorkspaceError> {
        if canonical == self.root {
            return Err(WorkspaceError::Invalid {
                path: directory.to_string(),
                reason: "is already the working directory",
            });
        }

        // The key holds the file tools to the working directory, and moving the working directory
        // outward is how that reach grows without a name being opened: a parent contains whatever
        // `resolve_directory` refused beside the old root, so the move reaches by relocation what
        // the key refuses by name (PERM-16). Refused here rather than at the command, for the
        // reason `resolve_directory` refuses here: this is the one function a root moves through.
        if self.reads_stay_inside() && !canonical.starts_with(&self.root) {
            return Err(WorkspaceError::Invalid {
                path: directory.to_string(),
                reason: "is not inside the working directory, and \
                         permissions.readsStayInWorkspace keeps the file tools inside it",
            });
        }

        if self.reaches_scratch(&canonical) {
            return Err(WorkspaceError::Invalid {
                path: directory.to_string(),
                reason: "is the session's own directory, which the session removes when it ends",
            });
        }

        refuse_unkeyable(&canonical, directory, backslash_separates)?;

        bravebot_sandbox::programs::keep_out_with_checkout(&canonical);
        // The old root among them: it is a directory that was open, and after this it is not.
        let mut closed = vec![std::mem::replace(&mut self.root, canonical.clone())];
        self.root_made = ScratchDirectory::observed(canonical.clone());
        // Names relative to the root left behind mean nothing under the new one (INSTR-14, INSTR-16,
        // CHECKOUT-23).
        self.kept.touched = Arc::default();
        locked(&self.kept.working_writes).last.clear();
        {
            let mut added = locked(&self.added);
            let (overlapping, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut *added)
                .into_iter()
                .partition(|open| self.overlaps_the_root(open.path(), &canonical));
            *added = kept;
            closed.extend(overlapping.iter().map(|open| open.path().to_path_buf()));
        }
        // Whatever the new root is now reachable as itself, so it did not close.
        closed.retain(|open| *open != canonical);
        self.left.extend(closed.iter().cloned());

        Ok(Moved {
            root: canonical,
            closed,
        })
    }

    /// Whether the added directory `open` overlaps the root `canonical` is about to become: the
    /// same tree, or one holding the other, under the same spelling or another (TRUST-9). A second
    /// path to the new root stays open otherwise, with every file under it named two ways.
    fn overlaps_the_root(&self, open: &Path, canonical: &Path) -> bool {
        #[cfg(unix)]
        if Self::another_name_for_the_same_tree(canonical, open, self.identity) {
            return true;
        }
        overlaps(open, canonical)
    }

    /// Close every directory added by name, leaving only the primary root.
    ///
    /// For starting over inside one process: opening a directory is a grant, so it goes when the
    /// grants do. Leaving them open while the trust map that vouched for them was discarded would
    /// leave a tree reachable that nobody had vouched for.
    pub fn close_added_directories(&mut self) {
        let closed: Vec<PathBuf> = std::mem::take(&mut *locked(&self.added))
            .iter()
            .map(|open| open.path().to_path_buf())
            .collect();
        self.left.extend(closed);
    }

    /// Close one directory added by name, and return the name it was open under (TRUST-9).
    ///
    /// The caller withdraws the rule it recorded under that name, which is why the name comes back
    /// rather than the one typed: the rule is about the directory that was opened.
    ///
    /// `directory` is matched as it is spelled and, failing that, as it resolves now. The spelling
    /// comes first because the name a directory was opened under is the one `/status` shows, and
    /// a link put there since may resolve to another open directory. Resolving follows what
    /// still exists of the path, so a directory deleted since it was opened can still be closed
    /// under any name that reached it. A directory beneath another open one stays reachable
    /// through that one.
    pub fn close_added_directory(&mut self, directory: &str) -> Result<PathBuf, WorkspaceError> {
        let candidate = Path::new(directory);
        if !candidate.is_absolute() {
            return Err(WorkspaceError::Invalid {
                path: directory.to_string(),
                reason: "must be an absolute path",
            });
        }
        let mut added = locked(&self.added);
        let open = added
            .iter()
            .position(|open| open.path() == candidate)
            .or_else(|| {
                let resolved = destination(candidate)?;
                added.iter().position(|open| open.path() == resolved)
            })
            .ok_or_else(|| WorkspaceError::Invalid {
                path: directory.to_string(),
                reason: "is not a directory opened beside the working directory",
            })?;
        let closed = added.remove(open).path().to_path_buf();
        self.left.push(closed.clone());
        Ok(closed)
    }
}
