//! What a confined process is allowed to do, and how strongly that is enforced.

use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Directories whose every entry a write row does not reach on macOS, matched on any component of
/// a path beneath the row ([SANDBOX-14]). `bravebot_core::protected` holds the same names for the
/// file tools (PERM-9), and a test in `bravebot-agent` pins the two lists equal.
///
/// [SANDBOX-14]: ../../../docs/specs/sandboxing.md
pub const PROTECTED_DIRECTORIES: [&str; 3] = [".git", ".bravebot", ".husky"];

/// Files a write row does not reach on macOS wherever they are beneath it. See
/// [`PROTECTED_DIRECTORIES`].
pub const PROTECTED_FILES: [&str; 3] = [".gitmodules", ".gitconfig", ".pre-commit-config.yaml"];

/// The confinement a process should run under.
///
/// Deny-by-default: [`SandboxPolicy::strict`] permits nothing, and each allowance is
/// added explicitly. The alternative, starting permissive and subtracting, means a
/// forgotten subtraction silently grants access.
#[derive(Debug, Clone)]
pub struct SandboxPolicy {
    /// Paths the process may read: a directory with everything under it, or one file.
    /// Empty means no filesystem reads.
    pub readable: Vec<PathBuf>,
    /// Paths the process may not read although a read row above them grants it: a directory with
    /// everything under it, or one file.
    ///
    /// A read row at or beneath one of these lifts it for that row alone, so a credential
    /// directory is held back from every program except the one whose plan names it. A row that
    /// lies beneath no read row refuses nothing, and a backend refuses the policy for holding it
    /// ([`SandboxPolicy::denial_without_a_grant`]).
    pub unreadable: Vec<PathBuf>,
    /// Paths the process may not write although a write row above them grants it: a directory
    /// with everything under it, or one file.
    ///
    /// A write row beneath one of these is a narrower row and stands, and a row equal to one is
    /// withdrawn, so a person's refusal wins at the path it names. A read grant is not touched:
    /// what is refused here is the right to change the path, not to read it.
    pub unwritable: Vec<PathBuf>,
    /// Paths the process may write, each saying what it is where the caller means the
    /// program to create it. Empty means no filesystem writes.
    pub writable: Vec<WriteGrant>,
    /// Whether the process may open sockets.
    ///
    /// Normally false. Inference is brokered through the parent, so a confined
    /// process needs no network of its own, and without a socket, an instruction to
    /// exfiltrate data has nowhere to send it.
    pub allow_network: bool,
    /// The one loopback TCP port egress is limited to, where `allow_network` is true and the
    /// caller means a proxy on that port to be the only thing the process reaches by IP.
    ///
    /// `None` is egress to any address. A unix socket under a write row is reached as before, and
    /// no resolver is granted: the proxy resolves the names it is asked for.
    pub egress_only_to: Option<u16>,
    /// The unix socket the proxy behind `egress_only_to` also listens on, for a backend that
    /// holds the process in a network of its own and so cannot reach the proxy's port. Linux
    /// relays the port to this socket from inside that network, and only to a listener that the
    /// process building the command made: the proxy is one this process runs, and the relay ends
    /// a connection to any other socket. The other backends ignore it.
    pub egress_through: Option<PathBuf>,
    /// Whether the process may spawn children. False stops a confined process from
    /// launching an unconfined helper.
    pub allow_subprocesses: bool,
    /// The directory the process starts in, where not this process's own.
    ///
    /// Not a grant: a process started in a directory it may not read is refused its first
    /// read of it, so a caller that means the process to work there grants it too.
    pub starting_in: Option<PathBuf>,
    /// Whether a write row reaches the names in [`PROTECTED_DIRECTORIES`] and [`PROTECTED_FILES`]
    /// beneath it on macOS, where the default is that it does not ([SANDBOX-14]). Linux holds
    /// nothing back either way.
    ///
    /// [SANDBOX-14]: ../../../docs/specs/sandboxing.md
    pub git_directories_writable: bool,
    /// Whether the process may listen on a port of the loopback interface and connect to one. A
    /// process with `allow_network` connects to one already, so for it this adds listening.
    ///
    /// Only the macOS backend acts on it: its profile starts from a refusal of everything, so a
    /// server such as the one `sccache` starts, or a test that binds `127.0.0.1:0`, is refused
    /// there. Linux and Windows hold loopback by other rules and this field changes nothing for
    /// them. No address other than this machine's own is reached.
    pub allow_loopback: bool,
    /// Rows, read or write, that the caller judged where they lead and that a backend which opens
    /// a row by name must open without following a link in the last component of the name.
    ///
    /// A row opened by name attaches to wherever the name leads at that moment, so a row judged
    /// and then relinked would be granted at the target. A backend that can open a name as the
    /// thing it is, and not as what it leads to, refuses the policy where the name is now a link
    /// (SANDBOX-28). A row is on this list only because the caller judged it; a row the caller did
    /// not list is opened as it always was, since a base row such as `/bin` is a link on purpose.
    /// The callers are a toolchain row (a cache, an install or a configuration file) and the
    /// directory a local MCP server declared, which is judged where it leads before it is granted
    /// (SERVERS-10).
    /// The Linux backend acts on the list. The macOS backend ignores it: its profile matches the
    /// path a process ends up opening, so a row whose name became a link gives the target nothing.
    /// The Windows backend ignores it too, and nothing there takes its place: it writes its entry
    /// through the name, which the platform follows, so a name that became a link after the caller
    /// judged it and before the entry is written is given the entry at its new target. The
    /// caller's judgement when it builds the policy is the only check on Windows.
    pub not_through_a_link: Vec<PathBuf>,
    /// Files whose path a process must not take, change or replace, which the macOS profile holds
    /// by refusing the removal and the renaming of every directory above each one. A refusal of
    /// writes ([`SandboxPolicy::unwritable`]) at a path covers the path alone: Seatbelt lets a
    /// process rename a directory above it, or put another directory in the place of an empty
    /// one, and the name then leads to a file the refusal does not cover. Entries made and
    /// removed beside the file are not refused. The Linux and Windows backends ignore it.
    pub kept_in_place: Vec<PathBuf>,
}

impl SandboxPolicy {
    /// Permits nothing: no filesystem, no network, no children.
    pub fn strict() -> Self {
        Self {
            readable: Vec::new(),
            unreadable: Vec::new(),
            unwritable: Vec::new(),
            writable: Vec::new(),
            allow_network: false,
            egress_only_to: None,
            egress_through: None,
            allow_subprocesses: false,
            starting_in: None,
            git_directories_writable: false,
            allow_loopback: false,
            not_through_a_link: Vec::new(),
            kept_in_place: Vec::new(),
        }
    }

    /// Hold the file at `path` in place: no directory above it can be removed or renamed, and so
    /// replaced. Pair it with [`SandboxPolicy::deny_write`] at the same path. See
    /// [`SandboxPolicy::kept_in_place`].
    pub fn keep_in_place(mut self, path: impl Into<PathBuf>) -> Self {
        self.kept_in_place.push(path.into());
        self
    }

    /// Have a backend that opens rows by name open the row at `path` without following a link in
    /// its last component. See [`SandboxPolicy::not_through_a_link`].
    pub fn not_through_a_link(mut self, path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        if !self.not_through_a_link.contains(&path) {
            self.not_through_a_link.push(path);
        }
        self
    }

    pub fn allow_read(mut self, path: impl Into<PathBuf>) -> Self {
        self.readable.push(path.into());
        self
    }

    /// Refuse reading a path that a read row above it grants.
    ///
    /// Named for what it does to a broad grant: `allow_read("/")` followed by a row for each
    /// location that holds a credential is a program that reads the machine and not the keys. A
    /// read row at or beneath the path lifts the refusal for that row.
    pub fn deny_read(mut self, path: impl Into<PathBuf>) -> Self {
        self.unreadable.push(path.into());
        self
    }

    /// Refuse writing a path that a write row above it grants.
    ///
    /// The write counterpart of [`SandboxPolicy::deny_read`]: `allow_write` of a session
    /// directory followed by a row for the file inside it that a person keeps read-only. A write
    /// row beneath the path is a narrower grant and stands.
    pub fn deny_write(mut self, path: impl Into<PathBuf>) -> Self {
        self.unwritable.push(path.into());
        self
    }

    /// Permit writing a path, without saying what is there.
    ///
    /// For a path the caller knows is on disk, or one it would rather have left out than
    /// created: a row saying nothing is never created
    /// ([`SandboxPolicy::create_missing_write_rows`]).
    pub fn allow_write(mut self, path: impl Into<PathBuf>) -> Self {
        self.writable.push(WriteGrant {
            path: path.into(),
            kind: PathKind::Unsaid,
            listed: false,
        });
        self
    }

    /// Permit writing an entry that a listing of its directory produced.
    ///
    /// For the rows that stand for every entry of a directory except what is refused beneath it.
    /// They are the entries the directory had when it was listed, and one can be removed before a
    /// backend opens it. A backend that opens every row before it starts the process leaves out
    /// a listed row whose name is gone, where it refuses the policy over any other row. A path
    /// the caller named is not listed, whatever directory it is in.
    pub fn allow_write_listed(mut self, path: impl Into<PathBuf>) -> Self {
        self.writable.push(WriteGrant {
            path: path.into(),
            kind: PathKind::Unsaid,
            listed: true,
        });
        self
    }

    /// Permit writing a file, which the caller means the program to create where it is
    /// not there yet.
    pub fn allow_write_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.writable.push(WriteGrant {
            path: path.into(),
            kind: PathKind::File,
            listed: false,
        });
        self
    }

    /// Permit writing a directory, which the caller means the program to create where it
    /// is not there yet.
    pub fn allow_write_directory(mut self, path: impl Into<PathBuf>) -> Self {
        self.writable.push(WriteGrant {
            path: path.into(),
            kind: PathKind::Directory,
            listed: false,
        });
        self
    }

    /// Permit network access. Named to be conspicuous in review, because granting it
    /// removes the property that makes exfiltration structurally impossible.
    pub fn allow_network_egress(mut self) -> Self {
        self.allow_network = true;
        self
    }

    /// Permit network access to one loopback TCP port and nothing else by IP, for a stage whose
    /// hosts a proxy on that port decides.
    ///
    /// Named to be conspicuous in review: a backend that cannot hold a process to one port does
    /// not report [`Capabilities::egress_limited_to_a_port`] and refuses the policy, since
    /// falling back to open egress would leave the proxy something a program may go around.
    pub fn allow_network_egress_only_to(mut self, port: u16) -> Self {
        self.allow_network = true;
        self.egress_only_to = Some(port);
        self
    }

    /// Name the unix socket the proxy named by [`SandboxPolicy::allow_network_egress_only_to`]
    /// listens on as well, which a backend that runs the process in an empty network uses to
    /// bring the proxy's port into it. The socket is one the calling process listens on, and the
    /// bound name of its listener is this path.
    pub fn with_egress_through(mut self, socket: impl Into<PathBuf>) -> Self {
        self.egress_through = Some(socket.into());
        self
    }

    /// Permit listening on and connecting to a port of the loopback interface, and nothing
    /// that is not this machine. See [`SandboxPolicy::allow_loopback`].
    pub fn allow_loopback(mut self) -> Self {
        self.allow_loopback = true;
        self
    }

    /// Take the network back from a policy that granted it, for a stage a closed session gives
    /// none. Whatever resolver or socket the backend ties to egress goes with it.
    pub fn without_network_egress(mut self) -> Self {
        self.allow_network = false;
        self.egress_only_to = None;
        self.egress_through = None;
        self
    }

    pub fn allow_subprocesses(mut self) -> Self {
        self.allow_subprocesses = true;
        self
    }

    /// Let a write row reach a `.git`, a `.husky`, a `.bravebot` or one of the other protected
    /// names beneath it.
    ///
    /// Named to be conspicuous in review: a confined process that may write one of these may run
    /// code outside its confinement the next time anybody runs git or a hook there, which is
    /// what the default withholds. For a caller whose program is one a person asked to run
    /// against the repository, where a commit or a clone is the request.
    pub fn allow_git_directory_writes(mut self) -> Self {
        self.git_directories_writable = true;
        self
    }

    pub fn starting_in(mut self, directory: impl Into<PathBuf>) -> Self {
        self.starting_in = Some(directory.into());
        self
    }

    /// The part of this policy a backend can be asked to name, and what that left out.
    ///
    /// A caller assembling a policy out of paths whose existence is not its own to decide,
    /// a base every program gets and a list keyed on the tool a program turns out to be,
    /// names more paths than any one machine carries. A backend that cannot grant a path
    /// missing from the disk refuses the whole policy rather than confining a process to
    /// the rest of it, so on such a backend an unresolved policy is a program refused over
    /// a toolchain the machine never had.
    ///
    /// Left out rather than rescued: naming the directory holding an absent path grants
    /// over every other file in it, and creating one here would write where the caller
    /// asked for a grant rather than for a write. A caller that does mean a program to
    /// create a path says so in the row and creates it first
    /// ([`SandboxPolicy::create_missing_write_rows`]); whatever is still absent by the
    /// time this runs is left out.
    ///
    /// Nothing is added, nothing moves between the two lists, and the network and
    /// subprocess grants are carried as they were, so what comes back is a subset of what
    /// was wanted and never more.
    pub fn nameable_under(&self, capabilities: &Capabilities) -> Resolution {
        if capabilities.grants_paths_that_do_not_exist {
            return Resolution {
                policy: self.clone(),
                omitted: Vec::new(),
            };
        }

        let mut omitted = Vec::new();
        let readable = keep_the_paths_that_are_there(&self.readable, &mut omitted);
        let writable = keep_the_rows_that_are_there(&self.writable, &mut omitted);

        Resolution {
            policy: Self {
                readable,
                unreadable: self.unreadable.clone(),
                unwritable: self.unwritable.clone(),
                writable,
                allow_network: self.allow_network,
                egress_only_to: self.egress_only_to,
                egress_through: self.egress_through.clone(),
                allow_subprocesses: self.allow_subprocesses,
                starting_in: self.starting_in.clone(),
                git_directories_writable: self.git_directories_writable,
                allow_loopback: self.allow_loopback,
                not_through_a_link: self.not_through_a_link.clone(),
                kept_in_place: self.kept_in_place.clone(),
            },
            omitted,
        }
    }

    /// Create every write row that says what it names and is not on disk, where the
    /// backend cannot name a path that does not exist. Returns what it created.
    ///
    /// A row a program would have created for itself is the one [`SandboxPolicy::nameable_under`]
    /// costs something real: a toolchain cache on a machine that has not run that
    /// toolchain, or `~/.ssh/known_hosts` on a fresh account, each of which becomes a
    /// build or a push that fails rather than a program that does not start. Neither of
    /// the other two answers reaches it. Leaving it out is the failure itself, and
    /// naming the directory holding it grants over the private key beside
    /// `known_hosts`. What is left is to create it, which a caller can only do without
    /// guessing where the row says which of the two it is.
    ///
    /// Only where the backend needs it: a backend that grants an absent path is handed
    /// the row as written, so creating one there would write on the platform where no
    /// write was necessary, and a backend that confines nothing starts no process for a
    /// created path to be reached by.
    ///
    /// A row saying nothing is left alone, since the guess between an empty file and an
    /// empty directory is wrong half the time and a program that finds the wrong one
    /// fails on a path it was granted. A read row says nothing either, and needs to say
    /// nothing: there is nothing at an absent path to read.
    ///
    /// What is there already is untouched, contents and all, and a row this cannot
    /// create stays absent, so the resolution leaves it out and names it as it did
    /// before any row could say what it was.
    ///
    /// What comes back is the rows it created. A directory made to hold a file row is
    /// not a row and is not among them, and one made for a file that then could not be
    /// created is left where it is, since removing a directory this did not find empty
    /// is a worse thing to get wrong than leaving an empty one behind.
    ///
    /// Nothing calls this on a run, and every row a run builds says neither, so a call
    /// put in before [`SandboxPolicy::nameable_under`] today would create nothing. The
    /// rows that would say which of the two they are come from a per-program write list,
    /// which is not built, so wiring this needs that list first. SANDBOX-11 says the same.
    pub fn create_missing_write_rows(&self, capabilities: &Capabilities) -> Vec<PathBuf> {
        if capabilities.grants_paths_that_do_not_exist
            || capabilities.level == ConfinementLevel::None
        {
            return Vec::new();
        }

        let mut created = Vec::new();
        for row in &self.writable {
            if row.path.exists() {
                continue;
            }
            let made = match row.kind {
                PathKind::Unsaid => continue,
                PathKind::Directory => make_a_directory(&row.path).is_ok(),
                PathKind::File => make_a_file(&row.path).is_ok(),
            };
            if made {
                created.push(row.path.clone());
            }
        }
        created
    }

    /// The first refusal of a read that no read row grants, or that is not a path to refuse.
    ///
    /// A refusal is a subtraction, so one with nothing above it to subtract from reads as
    /// protection and protects nothing: the policy would look as though it held a credential back
    /// while the program never had it. A row counts as granted by one that is strictly above it, so
    /// a row equal to a refusal is the lift of it and not the grant it narrows. A relative row
    /// names whatever the process's directory is, which is no place a policy can mean.
    pub fn denial_without_a_grant(&self) -> Option<&Path> {
        self.unreadable
            .iter()
            .find(|denied| {
                !denied.is_absolute()
                    || !self
                        .readable
                        .iter()
                        .any(|row| strictly_beneath(denied, row))
            })
            .map(PathBuf::as_path)
    }

    /// The read rows a backend that cannot hold back a subdirectory grants instead of
    /// [`SandboxPolicy::readable`].
    ///
    /// Such a backend grants a directory with everything beneath it, so "the machine except this
    /// directory" has to be said as the entries of every directory above the refusal, one row
    /// each, with the refused one left out. A row equal to or beneath a refusal is a lift, and
    /// is kept whole because no refusal lies beneath it. A row with no refusal beneath it is kept
    /// whole.
    ///
    /// What is compared is names against the policy's fixed list and where a link leads, never
    /// what a file holds. A link is not followed and is not granted: a link is judged by the path
    /// it leads to, which is granted or not on its own account, so one that leads into a refused
    /// directory reaches nothing. A refused path that is itself a link is refused where it leads
    /// as well. A refusal that is not on disk still shapes the rows, so a directory made there
    /// during the run is outside every grant.
    ///
    /// Without a refusal every row is granted whole. A row above a refusal that cannot be listed
    /// is the error, naming the row: none of what it grants is among the rows, and the row is a
    /// path the caller named (SANDBOX-6).
    pub fn readable_by_enumeration(&self) -> std::io::Result<Enumeration> {
        let refused = with_their_resolved_spelling(&self.unreadable);
        enumerate(
            self.readable.iter().map(|row| (row, false)),
            &refused,
            &self.not_through_a_link,
        )
    }

    /// The write rows a backend that cannot hold back a subdirectory grants instead of
    /// [`SandboxPolicy::writable`].
    ///
    /// A write grant on such a backend carries the right to read beneath it, so a writable
    /// directory above a refusal would hand back what the read rows hold out. It is spread around
    /// the refusals the way [`SandboxPolicy::readable_by_enumeration`] spreads a read row, which
    /// leaves the directory itself without the right to make an entry directly in it.
    ///
    /// Without a refusal every row is granted whole. A row above a refusal that cannot be listed
    /// is the error, as in [`SandboxPolicy::readable_by_enumeration`], unless the caller passed it
    /// as listed: such a row is not a path anybody named, and adds nothing.
    pub fn writable_by_enumeration(&self) -> std::io::Result<Enumeration> {
        let withdrawn = with_their_resolved_spelling(&self.unwritable);
        let mut refused = with_their_resolved_spelling(&self.unreadable);
        refused.extend(withdrawn.iter().cloned());
        // A row equal to a refusal of writes is the person's refusal of the row itself, and one
        // beneath it is the narrower grant that stands.
        let rows = self
            .writable
            .iter()
            .filter(|row| !withdrawn.contains(&row.path))
            .map(|row| (&row.path, row.listed));
        enumerate(rows, &refused, &self.not_through_a_link)
    }

    /// Whether this policy would confine anything at all.
    ///
    /// A policy granting network, subprocesses, and write access to the root of a
    /// filesystem is not confinement; treating it as such would be the sort of accident
    /// that makes a sandbox decorative. A row counts as the root by where it resolves,
    /// so `/..` and `/tmp/..` are the root as much as `/` is. A refusal of a read that nothing
    /// grants is not confinement either ([`SandboxPolicy::denial_without_a_grant`]).
    pub fn is_meaningful(&self) -> bool {
        self.denial_without_a_grant().is_none()
            && (!self.allow_network
                || !self.allow_subprocesses
                || !self
                    .writable
                    .iter()
                    .any(|row| names_a_filesystem_root(&row.path)))
    }
}

/// The rows a backend that cannot hold back a subdirectory grants for one of a policy's two
/// lists, told apart by whether the caller named them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Enumeration {
    /// The rows the caller named that are granted whole.
    pub named: Vec<PathBuf>,
    /// The rows the caller named with a refusal beneath them. Each is granted as its entries in
    /// [`Enumeration::listed`], has no row of its own, and is still a path the caller named.
    pub above_a_refusal: Vec<PathBuf>,
    /// The entries a listing produced and the rows the caller passed as listed, apart from those
    /// the caller also named.
    pub listed: Vec<PathBuf>,
}

/// `rows`, each marked with whether the caller passed it as listed, spread around `refused`.
///
/// A row in `judged` ([`SandboxPolicy::not_through_a_link`]) that has a refusal beneath it is
/// listed, and a listing follows a link at the row, so the entries of wherever a relinked name now
/// leads would be granted. Such a row whose name is a link is the error, naming it (SANDBOX-28), or
/// adds nothing where the caller passed it as listed.
fn enumerate<'a>(
    rows: impl Iterator<Item = (&'a PathBuf, bool)>,
    refused: &[PathBuf],
    judged: &[PathBuf],
) -> std::io::Result<Enumeration> {
    let mut enumeration = Enumeration::default();
    for (row, listed) in rows {
        if !refused_beneath(row, refused) {
            if listed {
                enumeration.listed.push(row.clone());
            } else {
                enumeration.named.push(row.clone());
            }
            continue;
        }
        if judged.contains(row)
            && fs::symlink_metadata(row).is_ok_and(|found| found.file_type().is_symlink())
        {
            if listed {
                continue;
            }
            return Err(std::io::Error::other(format!(
                "{} is a link now, and the row was judged for where its name led",
                row.display()
            )));
        }
        let spread = list_around(row, refused, &mut enumeration.listed);
        if !listed {
            enumeration.above_a_refusal.push(row.clone());
            spread.map_err(|error| {
                std::io::Error::new(
                    error.kind(),
                    format!("failed to list {}: {error}", row.display()),
                )
            })?;
        }
    }
    for rows in [
        &mut enumeration.named,
        &mut enumeration.above_a_refusal,
        &mut enumeration.listed,
    ] {
        rows.sort();
        rows.dedup();
    }
    let named = &enumeration.named;
    enumeration
        .listed
        .retain(|path| named.binary_search(path).is_err());
    Ok(enumeration)
}

/// Whether a refusal lies beneath `path`, which makes a backend that grants a directory with
/// everything beneath it grant the entries of `path` instead of `path`.
fn refused_beneath(path: &Path, refused: &[PathBuf]) -> bool {
    refused
        .iter()
        .any(|refusal| strictly_beneath(refusal, path))
}

/// Whether `path` is beneath `ancestor` and not the same path, whichever of the ordinary and the
/// `\\?\` spelling of a Windows drive path each is in. A row can be the temporary directory or a
/// home the host resolved, which is verbatim, and a refusal is the person's own entry, which is
/// not, and compared as components the two never nest.
fn strictly_beneath(path: &Path, ancestor: &Path) -> bool {
    crate::rules::under(path, ancestor) && !crate::rules::same_path(path, ancestor)
}

/// `paths` and, for each that is on disk, where it leads, so a refusal written as a link is
/// held where the link goes as well as where it stands.
pub(crate) fn with_their_resolved_spelling(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut all = paths.to_vec();
    all.extend(paths.iter().filter_map(|path| fs::canonicalize(path).ok()));
    all
}

/// Whether a path resolves to the root of a filesystem: `/`, or on Windows a drive root
/// such as `C:\`.
///
/// An existing path is resolved through the filesystem, so a link that leads to the root
/// counts. A path that is not there is folded by its text, where `.` is dropped and `..`
/// removes the component before it.
pub(crate) fn names_a_filesystem_root(path: &Path) -> bool {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut rooted = false;
    let mut below_root = 0usize;
    for component in resolved.components() {
        match component {
            Component::Prefix(_) => {}
            Component::RootDir => rooted = true,
            Component::CurDir => {}
            Component::ParentDir => below_root = below_root.saturating_sub(1),
            Component::Normal(_) => below_root += 1,
        }
    }
    rooted && below_root == 0
}

/// A path a confined process may write, and what the row says is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteGrant {
    pub path: PathBuf,
    pub kind: PathKind,
    /// Whether the row is an entry a listing of its directory produced
    /// ([`SandboxPolicy::allow_write_listed`]). Such a row says nothing about what is at it.
    pub listed: bool,
}

/// What a write row says is at the path it names.
///
/// A grant is installed on what a path opens, so a backend that cannot name an absent
/// path needs the path to be there. This is how a caller says which of a file and a
/// directory it means, so that creating one is not a guess
/// ([`SandboxPolicy::create_missing_write_rows`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    /// The row names a path and says nothing about what is at it.
    Unsaid,
    /// The row names a file.
    File,
    /// The row names a directory.
    Directory,
}

/// What a wanted policy came to once the paths a backend cannot name were taken out.
#[derive(Debug, Clone)]
pub struct Resolution {
    /// The policy to hand to the backend.
    pub policy: SandboxPolicy,
    /// Every wanted path left out of it, each named once, readable rows first.
    ///
    /// Reported rather than dropped quietly: a program held to fewer paths than somebody
    /// granted it fails over a file it was meant to reach, and a caller that cannot say
    /// which path went has nothing to tell them.
    pub omitted: Vec<PathBuf>,
}

/// `path` as the rows that reach all of it except the refused paths beneath it.
///
/// A directory with no refusal beneath it is one row. One with a refusal beneath it, present or
/// not, is each of its entries, descended into the same way, so only the entries on the way to a
/// refusal are listed ([`list_around`]).
pub(crate) fn spread_around(
    path: &Path,
    refused: &[PathBuf],
    granted: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    if !refused_beneath(path, refused) {
        granted.push(path.to_path_buf());
        return Ok(());
    }
    list_around(path, refused, granted)
}

/// The entries of `path` as [`spread_around`] makes them, for a `path` with a refusal beneath it.
///
/// A failure to list `path` itself, at its start or at an entry, is the error, after every entry
/// that could be read is in `granted`. An entry this cannot list contributes nothing, since a
/// process that could not list it has no entries to name.
fn list_around(
    path: &Path,
    refused: &[PathBuf],
    granted: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    let mut failed = None;
    for entry in fs::read_dir(path)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                failed.get_or_insert(error);
                continue;
            }
        };
        let child = entry.path();
        let is_a_link = entry.file_type().is_ok_and(|kind| kind.is_symlink());
        if is_a_link || refused.contains(&child) {
            continue;
        }
        let _ = spread_around(&child, refused, granted);
    }
    failed.map_or(Ok(()), Err)
}

/// The rows of `paths` that are on disk, appending the rest to `omitted`.
///
/// Existence is read through the symlink, since a grant is installed on what a path opens
/// and a dangling one opens nothing.
fn keep_the_paths_that_are_there(paths: &[PathBuf], omitted: &mut Vec<PathBuf>) -> Vec<PathBuf> {
    let mut kept = Vec::with_capacity(paths.len());
    for path in paths {
        if path.exists() {
            kept.push(path.clone());
        } else if !omitted.contains(path) {
            omitted.push(path.clone());
        }
    }
    kept
}

/// An empty file at `path`, with the directory holding it if that is absent too.
///
/// Created rather than opened: a file that arrived between the check above and this call
/// holds something somebody wants, and truncating it is a loss a grant was never asked
/// to cause. `known_hosts` is the path that makes this concrete.
fn make_a_file(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        make_a_directory(parent)?;
    }
    #[cfg(windows)]
    {
        crate::windows::create_file_owner_only(path)
    }
    #[cfg(not(windows))]
    {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(OWNER_ONLY_FILE);
        }
        options.open(path).map(|_| ())
    }
}

/// An empty directory at `path`, and every directory above it that is absent.
///
/// Reachable by its owner and nobody else, which is narrower than a program creating it
/// under the usual umask would make it. The path is one nobody asked to have created, so
/// the account it is created on gains a directory it never made: `~/.ssh` is the one that
/// decides this, since the keys a fresh account is about to put in it are not for the rest
/// of the machine to list. Nothing is lost by it, because the confined process runs as the
/// same user.
///
/// On Windows the owner-only access list is passed to the call that creates each
/// directory, since the standard library's builder would leave each with the list its
/// parent hands down.
pub(crate) fn make_a_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        crate::windows::create_directory_owner_only(path)
    }
    #[cfg(not(windows))]
    {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(OWNER_ONLY_DIRECTORY);
        }
        builder.create(path)
    }
}

/// Read and written by the owner, and reached by nobody else.
#[cfg(unix)]
const OWNER_ONLY_FILE: u32 = 0o600;

/// Entered, read and written by the owner, and reached by nobody else.
#[cfg(unix)]
const OWNER_ONLY_DIRECTORY: u32 = 0o700;

/// The rows of `rows` whose path is on disk, appending the rest to `omitted`.
fn keep_the_rows_that_are_there(
    rows: &[WriteGrant],
    omitted: &mut Vec<PathBuf>,
) -> Vec<WriteGrant> {
    let mut kept = Vec::with_capacity(rows.len());
    for row in rows {
        if row.path.exists() {
            kept.push(row.clone());
        } else if !omitted.contains(&row.path) {
            omitted.push(row.path.clone());
        }
    }
    kept
}

/// How much confinement was actually achieved.
///
/// Reported rather than assumed: the guarantee genuinely differs across platforms, and
/// claiming a single uniform level would misrepresent the weakest one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfinementLevel {
    /// Kernel-enforced filesystem and network restrictions.
    Kernel,
    /// Restrictions enforced, but coarser than [`ConfinementLevel::Kernel`].
    Partial,
    /// No OS-level confinement available.
    None,
}

impl fmt::Display for ConfinementLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Kernel => f.write_str("kernel-enforced"),
            Self::Partial => f.write_str("partial"),
            Self::None => f.write_str("none"),
        }
    }
}

/// What a platform backend can actually deliver, so a caller can tell a user what they
/// got instead of implying every platform is equal.
#[derive(Debug, Clone)]
pub struct Capabilities {
    pub level: ConfinementLevel,
    /// Mechanisms in use, for the audit trail.
    pub mechanisms: Vec<&'static str>,
    /// Whether network denial is enforced by the kernel rather than by convention.
    pub network_denial_enforced: bool,
    /// Whether egress can be limited to one loopback port
    /// ([`SandboxPolicy::allow_network_egress_only_to`]), so that a program which ignores a
    /// proxy's variables cannot connect around it.
    pub egress_limited_to_a_port: bool,
    /// Whether a grant may name a path that does not exist yet.
    ///
    /// A caller assembling a policy out of paths whose existence is not its own to decide
    /// has three answers for one that is absent, and each costs something: creating the
    /// file writes where nothing was asked for, naming the directory holding it grants
    /// wider than the path, and leaving the grant out refuses the program a path somebody
    /// meant it to have. Which of the three is necessary is what this reports, asked of the
    /// backend rather than of the platform the build targets: a caller reading the platform
    /// instead pays one of those costs on the platform where neither was necessary.
    pub grants_paths_that_do_not_exist: bool,
    /// Whether a path can be held back from a directory a policy grants.
    ///
    /// A backend that cannot starts no stage whose policy refuses a path inside a grant, since
    /// nothing it could do would keep the program from the path. A caller reporting a person's
    /// refusal asks this of the backend, so it does not say a refusal is in force where the stage
    /// it applies to is refused.
    pub subtracts_from_a_grant: bool,
    /// Whether a connect to a unix socket that has a path is held to the policy's write rows
    /// (SANDBOX-3). Where it is not, a confined program reaches every such socket on the machine,
    /// the user's D-Bus, the agent `SSH_AUTH_SOCK` names and `docker.sock` among them.
    pub governs_sockets_with_a_path: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_permits_nothing() {
        let policy = SandboxPolicy::strict();
        assert!(policy.readable.is_empty());
        assert!(policy.writable.is_empty());
        assert!(!policy.allow_network);
        assert!(!policy.allow_subprocesses);
    }

    #[test]
    fn allowances_accumulate() {
        let policy = SandboxPolicy::strict()
            .allow_read("/workspace")
            .allow_write("/workspace/out");
        assert_eq!(policy.readable, vec![PathBuf::from("/workspace")]);
        assert_eq!(
            policy.writable,
            vec![WriteGrant {
                path: PathBuf::from("/workspace/out"),
                kind: PathKind::Unsaid,
                listed: false,
            }]
        );
    }

    #[test]
    fn a_strict_policy_is_meaningful() {
        assert!(SandboxPolicy::strict().is_meaningful());
    }

    /// Granting everything is not confinement, and must not be mistaken for it.
    #[test]
    fn granting_everything_is_not_meaningful() {
        let policy = SandboxPolicy::strict()
            .allow_network_egress()
            .allow_subprocesses()
            .allow_write("/");
        assert!(!policy.is_meaningful());
    }

    /// A grant of everything spelled another way is still a grant of everything: `..` at
    /// the root stays at the root, and a component folded away by `..` leaves the root.
    #[test]
    fn granting_everything_spelled_another_way_is_not_meaningful() {
        for spelling in [
            "/..",
            "/../..",
            "/./",
            "//",
            "/no-such-entry-in-root/..",
            "/no-such-a/no-such-b/../..",
        ] {
            let policy = SandboxPolicy::strict()
                .allow_network_egress()
                .allow_subprocesses()
                .allow_write(spelling);
            assert!(
                !policy.is_meaningful(),
                "{spelling} grants the whole filesystem"
            );
        }
    }

    /// A path that only looks like the root stays a confinement decision.
    #[test]
    fn a_grant_below_the_root_remains_meaningful() {
        for spelling in [
            "/no-such-entry-in-root",
            "/no-such-a/../no-such-b",
            "/no-such-a/no-such-b/..",
        ] {
            let policy = SandboxPolicy::strict()
                .allow_network_egress()
                .allow_subprocesses()
                .allow_write(spelling);
            assert!(policy.is_meaningful(), "{spelling} is not the root");
        }
    }

    /// A drive root is the whole of that drive.
    #[cfg(windows)]
    #[test]
    fn granting_a_drive_root_is_not_meaningful() {
        for spelling in ["C:\\", "C:\\..", "C:/"] {
            let policy = SandboxPolicy::strict()
                .allow_network_egress()
                .allow_subprocesses()
                .allow_write(spelling);
            assert!(!policy.is_meaningful(), "{spelling} grants the whole drive");
        }
    }

    /// Network alone is still confinement if the filesystem stays restricted.
    #[test]
    fn network_alone_remains_meaningful() {
        let policy = SandboxPolicy::strict()
            .allow_network_egress()
            .allow_read("/workspace");
        assert!(policy.is_meaningful());
    }

    /// A directory this checkout always has, so a test about an absent path is not
    /// quietly a test about a machine that happens to lack something.
    fn a_path_that_is_there() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
    }

    fn a_path_that_is_not_there() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("no-such-entry-in-this-crate")
    }

    /// The paths a policy's write rows name, for a test about which rows survived rather
    /// than about what each one says is there.
    fn written_paths(policy: &SandboxPolicy) -> Vec<PathBuf> {
        policy.writable.iter().map(|row| row.path.clone()).collect()
    }

    /// SANDBOX-18: the rows a caller judged where they lead stay marked through the resolution
    /// a backend that cannot name an absent path applies, and marking one twice is one mark. The
    /// regression it rejects is a resolution that rebuilds the policy without the list, which
    /// leaves the Linux backend following a link in a row that was judged, and a builder that
    /// appends a mark each time it is called.
    #[test]
    fn a_row_marked_as_judged_stays_marked_through_the_resolution() {
        let policy = SandboxPolicy::strict()
            .allow_write_directory("/a")
            .not_through_a_link("/a")
            .not_through_a_link("/a");
        assert_eq!(policy.not_through_a_link, vec![PathBuf::from("/a")]);
        assert!(SandboxPolicy::strict().not_through_a_link.is_empty());
        for grants_absent in [true, false] {
            let kept = policy.nameable_under(&capabilities(grants_absent)).policy;
            assert_eq!(
                kept.not_through_a_link,
                vec![PathBuf::from("/a")],
                "grants_absent={grants_absent}"
            );
        }
    }

    fn capabilities(grants_paths_that_do_not_exist: bool) -> Capabilities {
        Capabilities {
            level: ConfinementLevel::Kernel,
            mechanisms: vec!["a mechanism"],
            network_denial_enforced: true,
            egress_limited_to_a_port: false,
            grants_paths_that_do_not_exist,
            subtracts_from_a_grant: true,
            governs_sockets_with_a_path: true,
        }
    }

    /// What a platform with no confinement mechanism reports: no level, and no grant of
    /// any kind, absent path or otherwise.
    fn capabilities_of_a_backend_that_confines_nothing() -> Capabilities {
        Capabilities {
            level: ConfinementLevel::None,
            mechanisms: Vec::new(),
            network_denial_enforced: false,
            egress_limited_to_a_port: false,
            grants_paths_that_do_not_exist: false,
            subtracts_from_a_grant: true,
            governs_sockets_with_a_path: false,
        }
    }

    /// Resolution exists to pay the cost of an absent path only where a backend makes
    /// somebody pay it. A caller that stats regardless takes a grant away on the platform
    /// where the grant was installable, which is the cost the capability was added to
    /// avoid.
    #[test]
    fn a_backend_that_grants_an_absent_path_is_asked_for_the_policy_as_wanted() {
        let wanted = SandboxPolicy::strict()
            .allow_read(a_path_that_is_not_there())
            .allow_write(a_path_that_is_not_there());

        let resolved = wanted.nameable_under(&capabilities(true));

        assert_eq!(resolved.policy.readable, wanted.readable);
        assert_eq!(resolved.policy.writable, wanted.writable);
        assert!(
            resolved.omitted.is_empty(),
            "a backend that can name an absent path was told a path went missing"
        );
    }

    /// A profile is assembled from lists that name more paths than any one machine
    /// carries, so a backend refusing a policy over one of them refuses every program on a
    /// machine that lacks a toolchain some list knows. What the absent path must not do is
    /// take a path that is there with it.
    #[test]
    fn a_path_that_is_not_on_disk_is_left_out_and_named() {
        let wanted = SandboxPolicy::strict()
            .allow_read(a_path_that_is_there())
            .allow_read(a_path_that_is_not_there());

        let resolved = wanted.nameable_under(&capabilities(false));

        assert_eq!(resolved.policy.readable, vec![a_path_that_is_there()]);
        assert_eq!(resolved.omitted, vec![a_path_that_is_not_there()]);
    }

    /// Resolution decides what the policy names, so a path it keeps has to reach the
    /// backend saying what it said before. One that read a path into the writable list
    /// would grant a write nobody asked for, and the policy would still look like the one
    /// that was wanted.
    #[test]
    fn a_path_that_is_there_stays_in_the_list_it_was_named_in() {
        let wanted = SandboxPolicy::strict().allow_write(a_path_that_is_there());

        let resolved = wanted.nameable_under(&capabilities(false));

        assert!(
            resolved.policy.readable.is_empty(),
            "a path wanted for writing became readable"
        );
        assert_eq!(
            written_paths(&resolved.policy),
            vec![a_path_that_is_there()]
        );
    }

    /// The port egress is limited to is carried like the grant it narrows. Dropping it hands the
    /// backend a policy with egress to everywhere, and keeping it after the network is taken back
    /// leaves a port named on a policy that grants no egress.
    #[test]
    fn the_port_egress_is_limited_to_is_carried_and_goes_with_the_network() {
        let limited = SandboxPolicy::strict()
            .allow_read(a_path_that_is_there())
            .allow_network_egress_only_to(8123);
        assert!(limited.allow_network);
        assert_eq!(limited.egress_only_to, Some(8123));
        assert_eq!(
            limited
                .nameable_under(&capabilities(false))
                .policy
                .egress_only_to,
            Some(8123)
        );

        let relayed = limited.clone().with_egress_through("/run/proxy.sock");
        assert_eq!(
            relayed
                .nameable_under(&capabilities(false))
                .policy
                .egress_through,
            Some(PathBuf::from("/run/proxy.sock"))
        );
        assert_eq!(relayed.without_network_egress().egress_through, None);

        let taken_back = limited.without_network_egress();
        assert!(!taken_back.allow_network);
        assert_eq!(taken_back.egress_only_to, None);
        assert_eq!(SandboxPolicy::strict().egress_only_to, None);
        assert_eq!(
            SandboxPolicy::strict()
                .allow_network_egress()
                .egress_only_to,
            None
        );
    }

    /// The two grants that are not paths are the ones resolution has no business touching,
    /// and either direction of getting them wrong is a policy that is not the one a caller
    /// decided on: granting egress it withheld, or withholding what a stage needs while the
    /// record says the policy was applied.
    #[test]
    fn resolution_carries_the_network_and_subprocess_grants_unchanged() {
        let granted = SandboxPolicy::strict()
            .allow_read(a_path_that_is_there())
            .allow_network_egress()
            .allow_subprocesses()
            .nameable_under(&capabilities(false))
            .policy;
        assert!(granted.allow_network);
        assert!(granted.allow_subprocesses);

        let withheld = SandboxPolicy::strict()
            .allow_read(a_path_that_is_there())
            .nameable_under(&capabilities(false))
            .policy;
        assert!(!withheld.allow_network);
        assert!(!withheld.allow_subprocesses);
    }

    /// What the caller has to tell somebody is which path their program will not reach, and
    /// a path named twice because two lists wanted it is one path they cannot act on twice.
    #[test]
    fn a_path_wanted_for_reading_and_for_writing_is_named_once_when_it_is_left_out() {
        let wanted = SandboxPolicy::strict()
            .allow_read(a_path_that_is_not_there())
            .allow_write(a_path_that_is_not_there());

        let resolved = wanted.nameable_under(&capabilities(false));

        assert_eq!(resolved.omitted, vec![a_path_that_is_not_there()]);
        assert!(resolved.policy.readable.is_empty());
        assert!(resolved.policy.writable.is_empty());
    }

    /// A scratch directory of this test's own, empty, so a row created into it is
    /// created by the call under test and not by a run that went before.
    fn a_directory_of_this_tests_own(name: &str) -> PathBuf {
        let dir = crate::testutil::scratch_dir(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("the scratch directory is creatable");
        dir
    }

    /// A cache directory a build would have created for itself is a row the resolution
    /// would otherwise drop, and a program held to a policy missing it fails on a path
    /// somebody granted it.
    #[test]
    fn a_row_naming_a_directory_that_is_not_there_is_created_as_a_directory() {
        let dir = a_directory_of_this_tests_own("sandbox-policy-creates-a-directory");
        let wanted = dir.join("cache").join("registry");

        let created = SandboxPolicy::strict()
            .allow_write_directory(&wanted)
            .create_missing_write_rows(&capabilities(false));

        assert!(wanted.is_dir(), "the row was not created as a directory");
        assert_eq!(created, vec![wanted]);
    }

    /// `~/.ssh/known_hosts` is the row this fires on first: a file, not a directory, and
    /// a program handed a directory where it expects a file fails on a path it was
    /// granted just as surely as on one that is absent.
    #[test]
    fn a_row_naming_a_file_that_is_not_there_is_created_as_a_file() {
        let dir = a_directory_of_this_tests_own("sandbox-policy-creates-a-file");
        let wanted = dir.join("known_hosts");

        let created = SandboxPolicy::strict()
            .allow_write_file(&wanted)
            .create_missing_write_rows(&capabilities(false));

        assert!(wanted.is_file(), "the row was not created as a file");
        assert_eq!(
            fs::read(&wanted).expect("the created file is readable"),
            Vec::<u8>::new(),
            "the created file was not empty"
        );
        assert_eq!(created, vec![wanted]);
    }

    /// The directory holding a file row is as absent as the file on the machine this
    /// exists for: a fresh account has no `~/.ssh` either, and a row created without it
    /// is a row that was not created.
    #[test]
    fn a_file_row_is_created_with_the_directory_holding_it() {
        let dir = a_directory_of_this_tests_own("sandbox-policy-creates-a-parent");
        let wanted = dir.join("ssh").join("known_hosts");

        SandboxPolicy::strict()
            .allow_write_file(&wanted)
            .create_missing_write_rows(&capabilities(false));

        assert!(wanted.is_file(), "the row was not created as a file");
    }

    /// Which of a file and a directory a row means is the caller's to say, and a caller
    /// that did not say is one this cannot guess for: the wrong guess is a program that
    /// fails on a path it was granted, and it writes where nothing asked for a write.
    #[test]
    fn a_row_that_does_not_say_what_it_names_is_not_created() {
        let dir = a_directory_of_this_tests_own("sandbox-policy-says-nothing");
        let wanted = dir.join("nothing-says-what-this-is");

        let created = SandboxPolicy::strict()
            .allow_write(&wanted)
            .create_missing_write_rows(&capabilities(false));

        assert!(
            !wanted.exists(),
            "a row that said nothing was created anyway"
        );
        assert!(created.is_empty());
    }

    /// A listed row is an entry a directory had when it was listed. Creating the name again
    /// would put an entry on the user's disk that nothing asked for, in a directory the program
    /// is only meant to reach the other entries of.
    #[test]
    fn a_row_a_listing_produced_is_not_created() {
        let dir = a_directory_of_this_tests_own("sandbox-policy-listed-row");
        let gone = dir.join("an-entry-that-was-listed");

        let policy = SandboxPolicy::strict().allow_write_listed(&gone);
        let created = policy.create_missing_write_rows(&capabilities(false));

        assert!(!gone.exists(), "a listed row was created anyway");
        assert!(created.is_empty());
        assert!(policy.writable[0].listed);
        assert_eq!(policy.writable[0].kind, PathKind::Unsaid);
    }

    /// Creating a path costs a write on the user's disk, and a backend that grants a
    /// path which does not exist is handed the row as written, so paying that cost there
    /// is paying it on the platform where nothing needed it.
    #[test]
    fn a_backend_that_grants_an_absent_path_has_nothing_created_for_it() {
        let dir = a_directory_of_this_tests_own("sandbox-policy-nothing-to-create");
        let file = dir.join("known_hosts");
        let directory = dir.join("registry");

        let created = SandboxPolicy::strict()
            .allow_write_file(&file)
            .allow_write_directory(&directory)
            .create_missing_write_rows(&capabilities(true));

        assert!(!file.exists(), "a file was created where none was needed");
        assert!(
            !directory.exists(),
            "a directory was created where none was needed"
        );
        assert!(created.is_empty());
    }

    /// A backend that confines nothing refuses to start the process rather than running
    /// it unconfined, so a path created for it is a directory left on somebody's account
    /// for a program that never ran.
    #[test]
    fn a_backend_that_confines_nothing_has_nothing_created_for_it() {
        let dir = a_directory_of_this_tests_own("sandbox-policy-nothing-confines");
        let file = dir.join("known_hosts");
        let directory = dir.join("registry");

        let created = SandboxPolicy::strict()
            .allow_write_file(&file)
            .allow_write_directory(&directory)
            .create_missing_write_rows(&capabilities_of_a_backend_that_confines_nothing());

        assert!(
            !file.exists(),
            "a file was created for a process that cannot run"
        );
        assert!(
            !directory.exists(),
            "a directory was created for a process that cannot run"
        );
        assert!(created.is_empty());
    }

    /// A path created here is one nobody asked to have created, and the first one this
    /// fires on is the directory holding an ssh key. A program creating it for itself
    /// would use the umask, which on most accounts leaves it listable by everybody, and
    /// nothing tightens a directory that already exists afterwards.
    #[cfg(unix)]
    #[test]
    fn what_is_created_is_reachable_by_its_owner_and_nobody_else() {
        use std::os::unix::fs::PermissionsExt;

        let dir = a_directory_of_this_tests_own("sandbox-policy-owner-only");
        let known_hosts = dir.join("ssh").join("known_hosts");
        let cache = dir.join("registry");

        SandboxPolicy::strict()
            .allow_write_file(&known_hosts)
            .allow_write_directory(&cache)
            .create_missing_write_rows(&capabilities(false));

        let mode = |path: &PathBuf| {
            fs::metadata(path)
                .expect("the created path is there")
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode(&known_hosts), 0o600, "the created file");
        assert_eq!(
            mode(&dir.join("ssh")),
            0o700,
            "the directory created to hold it"
        );
        assert_eq!(mode(&cache), 0o700, "the created directory");
    }

    /// The same guarantee on Windows, where there is no mode. The access list of each path
    /// is read back with `icacls`: it has to carry the owner rights entry and name none of
    /// the groups a default list inherited from a profile directory names.
    #[cfg(windows)]
    #[test]
    fn what_is_created_is_reachable_by_its_owner_and_nobody_else_on_windows() {
        let dir = a_directory_of_this_tests_own("sandbox-policy-owner-only-windows");
        let known_hosts = dir.join("ssh").join("known_hosts");
        let cache = dir.join("registry");

        SandboxPolicy::strict()
            .allow_write_file(&known_hosts)
            .allow_write_directory(&cache)
            .create_missing_write_rows(&capabilities(false));

        for (what, path) in [
            ("the created file", known_hosts.clone()),
            ("the directory created to hold it", dir.join("ssh")),
            ("the created directory", cache.clone()),
        ] {
            let output = std::process::Command::new("icacls")
                .arg(&path)
                .output()
                .expect("icacls runs");
            let listing = String::from_utf8_lossy(&output.stdout).to_string();
            assert!(
                listing.contains("OWNER RIGHTS"),
                "{what} has no entry for its owner: {listing}"
            );
            for other in [
                "Everyone",
                "BUILTIN\\Users",
                "BUILTIN\\Administrators",
                "NT AUTHORITY\\Authenticated Users",
                "NT AUTHORITY\\SYSTEM",
            ] {
                assert!(
                    !listing.contains(other),
                    "{what} is reachable by {other}: {listing}"
                );
            }
        }
    }

    /// A row names a path this process has no business rewriting: `known_hosts` on an
    /// account that has one holds the keys a push is checked against, and a grant asked
    /// for nothing but the reach to write it.
    #[test]
    fn a_row_that_is_already_there_keeps_what_is_in_it() {
        let dir = a_directory_of_this_tests_own("sandbox-policy-leaves-what-is-there");
        let file = dir.join("known_hosts");
        fs::write(&file, b"a host key").expect("the file is writable");
        let directory = dir.join("registry");
        fs::create_dir_all(directory.join("cached")).expect("the directory is creatable");

        let created = SandboxPolicy::strict()
            .allow_write_file(&file)
            .allow_write_directory(&directory)
            .create_missing_write_rows(&capabilities(false));

        assert_eq!(
            fs::read(&file).expect("the file is readable"),
            b"a host key",
            "a row that was already there was rewritten"
        );
        assert!(
            directory.join("cached").is_dir(),
            "a directory that was already there lost what was under it"
        );
        assert!(
            created.is_empty(),
            "a row that was already there was reported as created"
        );
    }

    /// Creating a row is only worth anything if the resolution then keeps it, and it has
    /// to reach the backend saying what it said: a row that came back as one saying
    /// nothing is one nothing would create on the next run.
    #[test]
    fn a_row_created_first_is_in_the_policy_the_backend_is_handed() {
        let dir = a_directory_of_this_tests_own("sandbox-policy-created-then-resolved");
        let wanted = dir.join("registry");
        let policy = SandboxPolicy::strict().allow_write_directory(&wanted);

        policy.create_missing_write_rows(&capabilities(false));
        let resolved = policy.nameable_under(&capabilities(false));

        assert_eq!(
            resolved.policy.writable,
            vec![WriteGrant {
                path: wanted,
                kind: PathKind::Directory,
                listed: false,
            }]
        );
        assert!(
            resolved.omitted.is_empty(),
            "a row that was created was still left out"
        );
    }

    /// A machine can refuse a write for reasons of its own, and a row this could not
    /// create is a row that is still not there. Reporting it as created would hand the
    /// backend a path it cannot name, which is every program on that machine refused.
    #[test]
    fn a_row_that_could_not_be_created_is_left_out_and_named() {
        let dir = a_directory_of_this_tests_own("sandbox-policy-cannot-create");
        let in_the_way = dir.join("in-the-way");
        fs::write(&in_the_way, b"not a directory").expect("the file is writable");
        let wanted = in_the_way.join("known_hosts");

        let policy = SandboxPolicy::strict().allow_write_file(&wanted);
        let created = policy.create_missing_write_rows(&capabilities(false));
        let resolved = policy.nameable_under(&capabilities(false));

        assert!(
            created.is_empty(),
            "a row that was not created was reported"
        );
        assert!(resolved.policy.writable.is_empty());
        assert_eq!(resolved.omitted, vec![wanted]);
    }

    /// A machine laid out as `top/{bin,home/{.ssh,.aws,docs},etc}`, with a link beside the
    /// directories and `top` as the single read row.
    fn a_machine_with_a_home(name: &str) -> PathBuf {
        let top = a_directory_of_this_tests_own(name);
        for directory in ["bin", "home/.ssh", "home/.aws", "home/docs", "etc"] {
            fs::create_dir_all(top.join(directory)).expect("a directory of the machine");
        }
        fs::write(top.join("home/.ssh/id_ed25519"), "key").expect("a key");
        fs::write(top.join("home/.ssh/config"), "config").expect("a configuration");
        fs::write(top.join("home/docs/notes"), "notes").expect("a note");
        top
    }

    #[test]
    fn a_refusal_is_recorded_and_changes_nothing_else() {
        let policy = SandboxPolicy::strict()
            .allow_read("/")
            .deny_read("/home/a-person/.aws");

        assert_eq!(
            policy.unreadable,
            vec![PathBuf::from("/home/a-person/.aws")]
        );
        assert_eq!(policy.readable, vec![PathBuf::from("/")]);
        assert!(SandboxPolicy::strict().unreadable.is_empty());
    }

    /// The regression it rejects: a backend handed a policy that lost its refusals on the way,
    /// which reads the machine with nothing held back.
    #[test]
    fn a_policy_made_nameable_keeps_its_refusals() {
        let policy = SandboxPolicy::strict()
            .allow_read("/")
            .deny_read("/no/such/credential");

        let resolved = policy.nameable_under(&capabilities(false));

        assert_eq!(resolved.policy.unreadable, policy.unreadable);
        assert_eq!(resolved.omitted, Vec::<PathBuf>::new());
    }

    /// The regression it rejects: a refusal with nothing above it to subtract from, which reads
    /// as protection and protects nothing; or a lift mistaken for the grant it narrows.
    #[test]
    fn a_refusal_nothing_grants_is_not_meaningful() {
        let alone = SandboxPolicy::strict().deny_read("/home/a-person/.aws");
        let beside = SandboxPolicy::strict()
            .allow_read("/usr")
            .deny_read("/home/a-person/.aws");
        let lifted_only = SandboxPolicy::strict()
            .allow_read("/home/a-person/.aws")
            .deny_read("/home/a-person/.aws");
        let relative = SandboxPolicy::strict().allow_read("/").deny_read("secrets");
        let held = SandboxPolicy::strict()
            .allow_read("/")
            .deny_read("/home/a-person/.aws");

        assert_eq!(
            alone.denial_without_a_grant(),
            Some(Path::new("/home/a-person/.aws"))
        );
        assert!(!alone.is_meaningful());
        assert!(!beside.is_meaningful());
        assert!(!lifted_only.is_meaningful());
        assert!(!relative.is_meaningful());
        assert_eq!(held.denial_without_a_grant(), None);
        assert!(held.is_meaningful());
    }

    /// A row the host resolved is `\\?\C:\w` and a refusal a person wrote is `C:\w\secret`. Compared
    /// as components the two never nest, so the refusal is not found beneath the row and a backend
    /// that cannot hold back a subdirectory grants the row whole. The names are built with `join`
    /// so they nest the way a drive path does on a host that separates with a backslash, and this
    /// runs on any host. A sibling that shares the name as a prefix, another drive, and the same
    /// path in the other spelling are not beneath.
    #[test]
    fn a_refusal_is_beneath_a_row_whichever_way_the_drive_path_is_spelled() {
        let verbatim_row = Path::new(r"\\?\C:\w");
        let ordinary_row = Path::new(r"C:\w");
        let secret = PathBuf::from(r"C:\w").join("secret");
        let verbatim_secret = PathBuf::from(r"\\?\C:\w").join("secret");

        for row in [verbatim_row, ordinary_row] {
            for refusal in [&secret, &verbatim_secret] {
                assert!(
                    refused_beneath(row, std::slice::from_ref(refusal)),
                    "{refusal:?} under {row:?}"
                );
            }
        }
        for (row, refusal) in [
            (verbatim_row, PathBuf::from(r"C:\w")),
            (verbatim_row, PathBuf::from(r"\\?\C:\w")),
            (verbatim_row, PathBuf::from(r"C:\w-other").join("secret")),
            (verbatim_row, PathBuf::from(r"D:\w").join("secret")),
            (ordinary_row, PathBuf::from(r"\\?\C:\w")),
        ] {
            assert!(
                !refused_beneath(row, std::slice::from_ref(&refusal)),
                "{refusal:?} is not beneath {row:?}"
            );
        }
    }

    /// Every row an enumeration grants, named or listed.
    fn granted(enumeration: std::io::Result<Enumeration>) -> Vec<PathBuf> {
        let enumeration = enumeration.expect("each row lists");
        let mut rows = [enumeration.named, enumeration.listed].concat();
        rows.sort();
        rows
    }

    #[test]
    fn without_a_refusal_the_enumeration_is_the_read_rows() {
        let policy = SandboxPolicy::strict().allow_read("/").allow_read("/usr");

        assert_eq!(
            granted(policy.readable_by_enumeration()),
            vec![PathBuf::from("/"), PathBuf::from("/usr")]
        );
    }

    /// The regression it rejects: a backend that grants a directory with everything beneath it
    /// handed `/` and a refusal beneath it, which grants the refused directory too; or an
    /// enumeration that drops a sibling of the way to the refusal.
    #[test]
    fn the_entries_above_a_refusal_are_each_a_row_and_the_refusal_is_not() {
        let top = a_machine_with_a_home("sandbox-policy-enumerate");
        let policy = SandboxPolicy::strict()
            .allow_read(&top)
            .deny_read(top.join("home/.aws"));

        let rows = granted(policy.readable_by_enumeration());

        let mut expected = vec![
            top.join("bin"),
            top.join("etc"),
            top.join("home/.ssh"),
            top.join("home/docs"),
        ];
        expected.sort();
        assert_eq!(rows, expected);
    }

    /// The regression it rejects: a lift dropped, which is a public key and a configuration
    /// refused beside the private key they are lifted out of.
    #[test]
    fn a_row_beneath_a_refusal_is_kept_as_a_lift() {
        let top = a_machine_with_a_home("sandbox-policy-lift");
        let policy = SandboxPolicy::strict()
            .allow_read(&top)
            .deny_read(top.join("home/.ssh"))
            .allow_read(top.join("home/.ssh/config"));

        let rows = granted(policy.readable_by_enumeration());

        assert!(rows.contains(&top.join("home/.ssh/config")), "{rows:?}");
        assert!(!rows.contains(&top.join("home/.ssh")), "{rows:?}");
        assert!(
            !rows.contains(&top.join("home/.ssh/id_ed25519")),
            "{rows:?}"
        );
        assert!(rows.contains(&top.join("home/docs")), "{rows:?}");
    }

    /// The regression it rejects: a link followed or granted, so a link to a refused directory
    /// from a readable one reaches it. A link is judged by where it leads, which is granted or
    /// not on its own account.
    #[cfg(unix)]
    #[test]
    fn a_link_is_not_granted() {
        let top = a_machine_with_a_home("sandbox-policy-link");
        std::os::unix::fs::symlink(top.join("home/.aws"), top.join("home/docs/to-aws"))
            .expect("a link");
        std::os::unix::fs::symlink(top.join("home/.aws"), top.join("home/leads-to-aws"))
            .expect("a link");
        let policy = SandboxPolicy::strict()
            .allow_read(&top)
            .deny_read(top.join("home/.aws"));

        let rows = granted(policy.readable_by_enumeration());

        assert!(!rows.contains(&top.join("home/leads-to-aws")), "{rows:?}");
        assert!(rows.contains(&top.join("home/docs")), "{rows:?}");
    }

    /// The regression it rejects: a refusal that is itself a link, judged only where it stands,
    /// so the directory it leads to stays granted under its real name.
    #[cfg(unix)]
    #[test]
    fn a_refusal_that_is_a_link_is_refused_where_it_leads_as_well() {
        let top = a_machine_with_a_home("sandbox-policy-refused-link");
        std::os::unix::fs::symlink(top.join("home/.aws"), top.join("etc/aws")).expect("a link");
        let policy = SandboxPolicy::strict()
            .allow_read(&top)
            .deny_read(top.join("etc/aws"));

        let rows = granted(policy.readable_by_enumeration());

        assert!(!rows.contains(&top.join("home/.aws")), "{rows:?}");
        assert!(!rows.contains(&top.join("home")), "{rows:?}");
    }

    /// The regression it rejects: a refusal skipped because nothing is at it yet, which leaves a
    /// directory made there during the run inside the grant.
    #[test]
    fn a_refusal_that_is_not_on_disk_still_shapes_the_rows() {
        let top = a_machine_with_a_home("sandbox-policy-absent");
        let policy = SandboxPolicy::strict()
            .allow_read(&top)
            .deny_read(top.join("home/.kube"));

        let rows = granted(policy.readable_by_enumeration());

        assert!(!rows.contains(&top.join("home")), "{rows:?}");
        assert!(rows.contains(&top.join("home/.aws")), "{rows:?}");
        assert!(!rows.contains(&top.join("home/.kube")), "{rows:?}");
    }

    /// The regression it rejects: a write row left whole above a refusal, which on a backend that
    /// grants a directory with everything beneath it, reads included, hands back the credential
    /// directory the read rows hold out.
    #[test]
    fn a_write_row_above_a_refusal_is_spread_around_it() {
        let top = a_machine_with_a_home("sandbox-policy-writable");
        let policy = SandboxPolicy::strict()
            .allow_read(&top)
            .allow_write(top.join("home"))
            .allow_write(top.join("etc"))
            .deny_read(top.join("home/.aws"));

        let rows = granted(policy.writable_by_enumeration());

        assert!(!rows.contains(&top.join("home")), "{rows:?}");
        assert!(!rows.contains(&top.join("home/.aws")), "{rows:?}");
        assert!(rows.contains(&top.join("home/docs")), "{rows:?}");
        assert!(rows.contains(&top.join("home/.ssh")), "{rows:?}");
        assert!(rows.contains(&top.join("etc")), "{rows:?}");
    }

    /// The regression it rejects: a refusal of writes that leaves the row it narrows whole, which
    /// is a file the person kept read-only that a program still changes. The same refusal must
    /// leave the read rows alone, a row beneath it as the narrower grant, and a row at its own path
    /// withdrawn.
    #[test]
    fn a_write_row_above_a_write_refusal_is_spread_around_it() {
        let top = a_machine_with_a_home("sandbox-policy-unwritable");
        let policy = SandboxPolicy::strict()
            .allow_read(&top)
            .allow_write(top.join("home"))
            .allow_write(top.join("etc"))
            .allow_write(top.join("home/docs/notes"))
            .deny_write(top.join("home/docs"))
            .deny_write(top.join("etc"));

        let rows = granted(policy.writable_by_enumeration());

        assert!(!rows.contains(&top.join("home")), "{rows:?}");
        assert!(!rows.contains(&top.join("home/docs")), "{rows:?}");
        assert!(rows.contains(&top.join("home/.aws")), "{rows:?}");
        assert!(rows.contains(&top.join("home/.ssh")), "{rows:?}");
        assert!(
            rows.contains(&top.join("home/docs/notes")),
            "the narrower row was lost: {rows:?}"
        );
        assert!(
            !rows.contains(&top.join("etc")),
            "a row at the refused path was kept: {rows:?}"
        );
        assert_eq!(granted(policy.readable_by_enumeration()), vec![top.clone()]);
    }

    /// The regression it rejects: a named row above a refusal filed nowhere, which leaves a
    /// backend nothing to hold it to at the exec since it has no rule of its own; or an entry or a
    /// listed row that is also a named row filed with the listed ones only, which a backend leaves
    /// out when it has gone.
    #[test]
    fn an_enumeration_tells_the_rows_the_caller_named_from_the_entries_it_listed() {
        let top = a_machine_with_a_home("sandbox-policy-named-or-listed");
        let policy = SandboxPolicy::strict()
            .allow_read(&top)
            .allow_read(top.join("etc"))
            .deny_read(top.join("home/.aws"))
            .allow_write(top.join("home"))
            .allow_write(top.join("bin"))
            .allow_write_listed(top.join("bin"))
            .allow_write_listed(top.join("etc"));

        let readable = policy.readable_by_enumeration().expect("each row lists");
        let writable = policy.writable_by_enumeration().expect("each row lists");

        assert_eq!(readable.named, vec![top.join("etc")]);
        assert_eq!(readable.above_a_refusal, vec![top.clone()]);
        assert!(readable.listed.contains(&top.join("bin")), "{readable:?}");
        assert!(!readable.listed.contains(&top.join("etc")), "{readable:?}");
        assert_eq!(writable.named, vec![top.join("bin")]);
        assert_eq!(writable.above_a_refusal, vec![top.join("home")]);
        assert!(writable.listed.contains(&top.join("etc")), "{writable:?}");
        assert!(
            writable.listed.contains(&top.join("home/docs")),
            "{writable:?}"
        );
        assert!(!writable.listed.contains(&top.join("bin")), "{writable:?}");
    }

    /// The regression it rejects: a row the caller named above a refusal left out of the rows
    /// when it cannot be listed, which grants none of it while the policy reads as applied
    /// (SANDBOX-6). The row is a file, which no account can list. An entry on the way to a refusal
    /// is not a row anybody named, and neither is a row the caller passed as listed, so one of
    /// those that cannot be listed adds nothing and is no error: failing over it would refuse a
    /// stage over whatever else was changing that directory.
    #[test]
    fn a_named_row_above_a_refusal_that_cannot_be_listed_is_an_error_naming_it() {
        let top = a_directory_of_this_tests_own("sandbox-policy-unlistable");
        let named = top.join("notes");
        fs::write(&named, "notes").expect("a file");

        let read = SandboxPolicy::strict()
            .allow_read(&named)
            .deny_read(named.join("inside"));
        let write = SandboxPolicy::strict()
            .allow_read(&top)
            .allow_write(&named)
            .deny_write(named.join("inside"));
        for error in [
            read.readable_by_enumeration().expect_err("a read row"),
            write.writable_by_enumeration().expect_err("a write row"),
        ] {
            assert!(
                error.to_string().contains(&named.display().to_string()),
                "the error has to name the row: {error}"
            );
        }

        let entry = SandboxPolicy::strict()
            .allow_read(&top)
            .allow_write(&top)
            .deny_read(named.join("inside"));
        assert!(entry.readable_by_enumeration().is_ok());
        assert!(entry.writable_by_enumeration().is_ok());
        let listed = SandboxPolicy::strict()
            .allow_read(&top)
            .allow_write_listed(&named)
            .deny_write(named.join("inside"));
        assert!(listed.writable_by_enumeration().is_ok());
    }

    /// A judged row with a refusal beneath it is granted as its entries, and a listing follows a
    /// link at the row. A name relinked after the judgement is the error, naming the row, where the
    /// same row not judged is listed as it always was and a judged row that is a listed entry adds
    /// nothing. The rejected implementation lists every row it is given, which grants the entries
    /// of wherever the link leads.
    #[test]
    #[cfg(unix)]
    fn a_judged_row_above_a_refusal_that_became_a_link_is_an_error_and_one_not_judged_is_listed() {
        let top = a_directory_of_this_tests_own("sandbox-policy-judged-above-a-refusal");
        fs::create_dir_all(top.join("target/entry")).expect("the target is creatable");
        fs::create_dir_all(top.join("kept/entry")).expect("the control is creatable");
        std::os::unix::fs::symlink(top.join("target"), top.join("judged"))
            .expect("the row is relinkable");
        let below = |row: &str| top.join(row).join("refused");

        let judged = SandboxPolicy::strict()
            .allow_read(top.join("judged"))
            .deny_read(below("judged"))
            .not_through_a_link(top.join("judged"));
        let error = judged
            .readable_by_enumeration()
            .expect_err("a judged row that is a link must be refused");
        assert!(
            error
                .to_string()
                .contains(&top.join("judged").display().to_string()),
            "the error has to name the row: {error}"
        );
        let judged_write = SandboxPolicy::strict()
            .allow_read(&top)
            .allow_write(top.join("judged"))
            .deny_write(below("judged"))
            .not_through_a_link(top.join("judged"));
        assert!(judged_write.writable_by_enumeration().is_err());

        let listed = SandboxPolicy::strict()
            .allow_read(&top)
            .allow_write_listed(top.join("judged"))
            .deny_write(below("judged"))
            .not_through_a_link(top.join("judged"));
        let rows = granted(listed.writable_by_enumeration());
        assert!(!rows.contains(&top.join("judged")), "{rows:?}");
        assert!(!rows.contains(&top.join("judged/entry")), "{rows:?}");

        let not_judged = SandboxPolicy::strict()
            .allow_read(top.join("judged"))
            .deny_read(below("judged"));
        let rows = granted(not_judged.readable_by_enumeration());
        assert!(rows.contains(&top.join("judged/entry")), "{rows:?}");

        let control = SandboxPolicy::strict()
            .allow_read(top.join("kept"))
            .deny_read(below("kept"))
            .not_through_a_link(top.join("kept"));
        let rows = granted(control.readable_by_enumeration());
        assert!(rows.contains(&top.join("kept/entry")), "{rows:?}");

        let _ = fs::remove_dir_all(&top);
    }

    #[test]
    fn without_a_refusal_the_write_enumeration_is_the_write_rows() {
        let policy = SandboxPolicy::strict()
            .allow_write("/tmp")
            .allow_write("/work");

        assert_eq!(
            granted(policy.writable_by_enumeration()),
            vec![PathBuf::from("/tmp"), PathBuf::from("/work")]
        );
    }

    #[test]
    fn confinement_levels_render_for_the_audit_trail() {
        assert_eq!(ConfinementLevel::Kernel.to_string(), "kernel-enforced");
        assert_eq!(ConfinementLevel::None.to_string(), "none");
    }
}
