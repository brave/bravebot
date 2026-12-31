//! What a file tool reports when it cannot do what was asked: the error type and the wording of its
//! remedies. These are sentences about a name and what the file system said, with no [`Policy`], no
//! [`Labelled`] and no file content in them.

use super::named_home;
use bravebot_core::policy::Denial;
use bravebot_i18n::t;
use std::fmt;
use std::path::Path;

/// What a failed read says, where a missing file also says what a relative path was joined to.
///
/// "No such file or directory" alone reads as the file being absent, when the writer may have
/// meant another directory than the one the path was joined to.
///
/// Names the directory and not the path joined to it. [`WorkspaceError::describe`] passes the
/// detail through as it is, and a read through a reference was made on a filename the planner is
/// never told (LIST-2).
///
/// The only thing in the detail that depends on `named` is whether it is absolute or a home
/// reference, so no byte of a filename picks a sentence. A hint about the name, such as READ-11's
/// on the kind of space, is added by the one tool that has a name the planner typed, and not here,
/// because every read, edit and write reaches this function, some of them on a filename out of a
/// directory listing.
pub(super) fn io_detail(error: &std::io::Error, named: &str, root: &Path) -> String {
    let mut detail = error.to_string();
    if error.kind() != std::io::ErrorKind::NotFound {
        return detail;
    }
    if !Path::new(named).is_absolute() && !named_home(named) {
        detail = format!(
            "{detail}; a relative path is looked up under the working directory, {}",
            root.display()
        );
    }
    detail
}

/// The error of a read of `resolved`, which the caller reached by the name `named`.
///
/// A file that is not there, and a path that is there and is not a regular file, are
/// [`WorkspaceError::Io`]. A regular file the operating system would not let this process read,
/// and any other failure of the read, is [`WorkspaceError::Unreadable`]. Decided from the kind of
/// failure and from `stat` of the path, never from a byte of what the file holds.
pub(super) fn read_failure(
    error: &std::io::Error,
    resolved: &Path,
    named: &str,
    root: &Path,
) -> WorkspaceError {
    let detail = io_detail(error, named, root);
    let path = named.to_string();
    let not_a_file = error.kind() == std::io::ErrorKind::NotFound
        || match std::fs::metadata(resolved) {
            Ok(meta) => !meta.is_file(),
            Err(second) => second.kind() == std::io::ErrorKind::NotFound,
        };
    if not_a_file {
        WorkspaceError::Io { path, detail }
    } else {
        WorkspaceError::Unreadable { path, detail }
    }
}

#[derive(Debug)]
pub enum WorkspaceError {
    /// The policy refused the operation.
    Denied(Denial),
    /// The path resolved outside the workspace root.
    Escapes { path: String, remedy: Remedy },
    /// A restore onto a protected path (PERM-9) was not approved, either because the person said
    /// no or because nobody could be asked. Nothing was written.
    Protected { path: String },
    /// The path was not usable as a relative workspace path.
    Invalid { path: String, reason: &'static str },
    /// A directory name was refused as a network or device path, from its text, before the file
    /// system was asked about it (TRUST-18). The reason is not stored: the planner and an editor read
    /// [`NETWORK_PATH_REASON`], fixed words, from [`WorkspaceError::describe`], and a person reads
    /// the catalog's wording from [`WorkspaceError::for_a_person`], so a locale changes what a
    /// person is told and never what a tool answers.
    NetworkPath { path: String },
    /// The operation failed on disk.
    Io { path: String, detail: String },
    /// A file that is there and is a regular file could not be read: permission was refused or the
    /// disk reported an error. [`WorkspaceError::Io`] is the path that is absent or is not a file.
    Unreadable { path: String, detail: String },
    /// The file may have changed since the approval was drawn, because it was written or because a
    /// `run` line started meanwhile (TRUST-4), so the approved change no longer applies.
    Stale { path: String },
    /// The file was written, or a `run` line started, after a write nobody was asked about was
    /// prepared (TRUST-4). No question was put to a person, so nothing was voided by an answer;
    /// the call can be repeated.
    StaleUnasked { path: String },
    /// Another effect already holds the path, so this write was refused rather than interleaved.
    Contended { path: String },
    /// The destination leads to a different file now than when the person was asked, or a rule
    /// refuses the file it leads to now, so the write was refused (TRUST-10, PERM-7).
    Redirected { path: String },
    /// The file is not text, so there is nothing useful to return.
    Binary { path: String },
    /// The file is text in an encoding other than UTF-8. [`Workspace::read_page`] shows it
    /// decoded; a read whose text is written back or handed on as the file's own, an edit's or a
    /// slot's, refuses it.
    NotUtf8 { path: String },
    /// The attachment is larger than a request should carry.
    TooLarge { path: String, limit: usize },
    /// The PDF needs a password to open, so a request could not show it. Made only for a file the
    /// kernel labelled trusted, and carrying the path and nothing the file holds.
    NeedsPassword { path: String },
    /// The search pattern is not a regular expression this engine can match.
    Pattern { detail: String },
    /// `read_git` did not answer, for the reason carried.
    Git {
        path: String,
        declined: crate::git::Declined,
    },
    /// No checkout was made, for the reason carried.
    Checkout {
        path: String,
        refused: crate::git::checkout::Refused,
    },
    /// The working directory was not changed because the session keeps the checkouts carried, by
    /// their numbers (CHECKOUT-16).
    KeepsCheckouts { ids: Vec<String> },
}

impl WorkspaceError {
    /// Word this failure about `named`, which is the name the caller may say out loud.
    ///
    /// The path a failure carries is the one the call was made on, and a call made through a
    /// reference was made on a filename out of a directory nobody vouched for. A filename is
    /// content, which is LIST-1, and the reference exists so that the planner is never told
    /// one, which is LIST-2. A tool result that interpolated the name would put bytes an
    /// attacker chose into the planner's context inside a sentence the driver signs for, which
    /// is what LABEL-3 forbids. So every caller that reports one of these to the planner words
    /// it from here and passes the name it is entitled to say: `ref:1` for a reference, the
    /// path the planner typed otherwise.
    ///
    /// Written as a match over the whole enum rather than a substitution over what
    /// [`fmt::Display`] produced, so a variant added later with a path of its own has to say
    /// here which name it reports instead of inheriting a wording that leaks.
    ///
    /// [`WorkspaceError::Denied`] is the arm `named` does not reach: a denial carries a sentence
    /// the policy layer composed, and what may be in one is that layer's question rather than
    /// this one's.
    pub fn describe(&self, named: &str) -> String {
        self.describe_beside(named, crate::tools::Beside::every())
    }

    /// As [`Self::describe`], naming `read_file` on [`Self::NotUtf8`] only where `beside` says
    /// that tool is offered (TOOL-6).
    pub fn describe_beside(&self, named: &str, beside: crate::tools::Beside) -> String {
        match self {
            Self::Denied(d) => d.to_string(),
            Self::Escapes {
                remedy: Remedy::Nothing,
                ..
            } => format!("'{named}' resolves outside the workspace; refusing to touch it"),
            Self::Escapes {
                remedy: Remedy::StateDirectory,
                ..
            } => format!(
                "'{named}' is in the state directory, which holds the person's own rules, \
                 facts, condition records and procedure records and is closed to the file tools; \
                 refusing to touch \
                 it. Do not retry, and \
                 do not look for another way to the same file: work without it, or say in your \
                 reply what you needed it for"
            ),
            Self::Escapes {
                remedy: Remedy::StateDirectorySessions,
                ..
            } => format!(
                "'{named}' is in the session records, which are closed to the file tools; \
                 refusing to touch it. A program `run` starts can still read them, though not \
                 write them. Do not retry, and do not look for another way to the same file: \
                 work without it, or say in your reply what you needed it for"
            ),
            Self::Escapes {
                remedy: Remedy::Inside,
                ..
            } => format!(
                "'{named}' is inside the workspace, and a path there is named relative to the \
                 workspace root; refusing to touch it as typed. Name it without the workspace's \
                 own directory in front, or as '.' for the root itself"
            ),
            Self::Escapes {
                remedy: Remedy::InsideClimb,
                ..
            } => format!(
                "'{named}' contains '..' and lands inside the workspace, where a path is named \
                 relative to the workspace root; refusing to touch it as typed. Name it relative \
                 to the workspace root, without the '..'"
            ),
            // What the person can do is part of the sentence, since the planner cannot do it and has
            // otherwise been seen to reach the same file through `run` instead.
            Self::Escapes {
                remedy: Remedy::Open,
                ..
            } => format!(
                "'{named}' resolves outside the workspace; refusing to touch it. The person can \
                 open the directory it is in, with /add-dir in the terminal or --add-dir when \
                 starting bravebot, after which this path reaches it"
            ),
            Self::Escapes {
                remedy: Remedy::OpenOrDrop,
                ..
            } => format!(
                "'{named}' resolves outside the workspace; refusing to touch it. The person can \
                 open the directory it is in, with /add-dir in the terminal or --add-dir when \
                 starting bravebot, after which this path reaches it, or drop the file on the \
                 window to have it read with their next message"
            ),
            Self::Escapes {
                remedy: Remedy::OpenItself,
                ..
            } => format!(
                "'{named}' resolves outside the workspace; refusing to touch it. The person can \
                 open the directory this path names, with /add-dir in the terminal or --add-dir \
                 when starting bravebot, after which this path reaches it"
            ),
            Self::Escapes {
                remedy: Remedy::OpenItselfEndsCheckouts,
                ..
            } => format!(
                "'{named}' resolves outside the workspace; refusing to touch it. The person can \
                 open the directory this path names, with /add-dir in the terminal or --add-dir \
                 when starting bravebot, after which this path reaches it. That directory holds \
                 the working directory, and {ENDS_CHECKOUTS}"
            ),
            Self::Escapes {
                remedy: Remedy::OpenEndsCheckouts,
                ..
            } => format!(
                "'{named}' resolves outside the workspace; refusing to touch it. The person can \
                 open the directory it is in, with /add-dir in the terminal or --add-dir when \
                 starting bravebot, after which this path reaches it. That directory holds the \
                 working directory, and {ENDS_CHECKOUTS}"
            ),
            Self::Escapes {
                remedy: Remedy::DropOrOpenEndsCheckouts,
                ..
            } => format!(
                "'{named}' resolves outside the workspace; refusing to touch it. The person can \
                 drop the file on the window to have it read with their next message. Opening the \
                 directory it is in, with /add-dir in the terminal or --add-dir when starting \
                 bravebot, would also make this path reach it, but that directory holds the \
                 working directory, and {ENDS_CHECKOUTS}"
            ),
            Self::Escapes {
                remedy: Remedy::Credential | Remedy::CredentialItself,
                ..
            } => format!(
                "'{named}' resolves outside the workspace, in a place that holds credentials, \
                 which cannot be opened to the file tools; refusing to touch it"
            ),
            Self::Escapes {
                remedy: Remedy::CredentialDrop,
                ..
            } => format!(
                "'{named}' resolves outside the workspace, in a place that holds credentials, \
                 which cannot be opened to the file tools; refusing to touch it. The person can \
                 drop the file on the window to have it read with their next message"
            ),
            Self::Escapes {
                remedy: Remedy::Persistence | Remedy::PersistenceItself,
                ..
            } => format!(
                "'{named}' resolves outside the workspace, in a place a program reads at login or \
                 launch, which cannot be opened to the file tools; refusing to touch it"
            ),
            Self::Escapes {
                remedy: Remedy::PersistenceDrop,
                ..
            } => format!(
                "'{named}' resolves outside the workspace, in a place a program reads at login or \
                 launch, which cannot be opened to the file tools; refusing to touch it. The \
                 person can drop the file on the window to have it read with their next message"
            ),
            Self::Escapes {
                remedy: Remedy::Kept,
                ..
            } => format!(
                "'{named}' resolves outside the workspace, and permissions.readsStayInWorkspace \
                 keeps the file tools inside it; refusing to touch it"
            ),
            Self::Escapes {
                remedy: Remedy::Drop,
                ..
            } => format!(
                "'{named}' resolves outside the workspace, and permissions.readsStayInWorkspace \
                 keeps the file tools inside it; refusing to touch it. The person can drop the \
                 file on the window to have it read with their next message"
            ),
            Self::Invalid { reason, .. } => format!("'{named}' is not usable: {reason}"),
            Self::NetworkPath { .. } => {
                format!("'{named}' is not usable: {NETWORK_PATH_REASON}")
            }
            Self::Io { detail, .. } | Self::Unreadable { detail, .. } => {
                format!("'{named}': {detail}")
            }
            Self::Stale { .. } => {
                format!(
                    "'{named}' may have changed while the user was being asked about it, because \
                     the file was written or a command started, so nothing was written; read it \
                     again if its contents matter, then repeat the call"
                )
            }
            Self::StaleUnasked { .. } => {
                format!(
                    "'{named}' may have been written, or a command started, since this write was \
                     prepared, so nothing was written. This did not come from an approval \
                     question: nobody was asked. Repeat the call; read the file again first if \
                     its contents matter"
                )
            }
            Self::Contended { .. } => {
                format!("another write to '{named}' is still in progress, so nothing was written")
            }
            Self::Redirected { .. } => format!(
                "'{named}' leads to a different file than it did when the user was asked about it, \
                 so nothing was written. Do not retry, and do not look for another way to the same \
                 file: work without it, or say in your reply what you needed it for"
            ),
            Self::Protected { .. } => format!(
                "'{named}' is a protected path and the restore was not approved, so nothing was written"
            ),
            Self::Binary { .. } => {
                format!("'{named}' is a binary file, so it cannot be read as text")
            }
            Self::NotUtf8 { .. } => {
                if beside.holds(crate::tools::Named::ReadFile) {
                    format!(
                        "'{named}' is text in an encoding other than UTF-8, which this call does not \
                         handle: writing it back would change the file's encoding. read_file shows such \
                         a file decoded"
                    )
                } else {
                    format!(
                        "'{named}' is text in an encoding other than UTF-8, which this call does not \
                         handle: writing it back would change the file's encoding"
                    )
                }
            }
            Self::TooLarge { limit, .. } => format!(
                "'{named}' is larger than the {} MiB an attachment may be",
                limit / (1024 * 1024)
            ),
            Self::NeedsPassword { .. } => {
                format!("'{named}' needs a password to open, so it cannot be attached")
            }
            Self::Pattern { detail } => format!("the search pattern is not usable: {detail}"),
            Self::Git { declined, .. } => declined.describe(named),
            Self::Checkout { refused, .. } => refused.describe(named),
            Self::KeepsCheckouts { ids } => {
                let (noun, them) = if ids.len() == 1 {
                    ("checkout", "it")
                } else {
                    ("checkouts", "them")
                };
                format!(
                    "the session keeps {noun} {}; moving would leave {them} keyed under the \
                     directory the session is in, so remove {them} with /checkouts remove first",
                    ids.join(", "),
                )
            }
        }
    }

    /// The path this failure carries, which is the one the call was made on.
    ///
    /// Only [`fmt::Display`] reads it, and what [`fmt::Display`] writes is for a log, a trail or
    /// a person: all three are entitled to the real path, and a trail saying a file could not be
    /// read without saying which file would be the opposite problem. Every sentence the planner
    /// reads is worded through [`WorkspaceError::describe`] instead, for the reason written
    /// there.
    /// This refusal as a call that reads the file reports it, which may also name a drop.
    ///
    /// Only a remedy that opens a directory or keeps reads inside the workspace gains a drop.
    /// [`Remedy::Nothing`] is kept as it is, so a path a link carries out is told the same for a
    /// read as for a write, and a link cannot make a read name a drop.
    pub(super) fn for_a_read(self) -> Self {
        let Self::Escapes { path, remedy } = self else {
            return self;
        };
        let remedy = match remedy {
            Remedy::Open => Remedy::OpenOrDrop,
            Remedy::OpenEndsCheckouts => Remedy::DropOrOpenEndsCheckouts,
            Remedy::Kept => Remedy::Drop,
            Remedy::Credential => Remedy::CredentialDrop,
            Remedy::Persistence => Remedy::PersistenceDrop,
            other => other,
        };
        Self::Escapes { path, remedy }
    }

    fn carried_path(&self) -> &str {
        match self {
            Self::Denied(_) | Self::Pattern { .. } | Self::KeepsCheckouts { .. } => "",
            Self::Escapes { path, .. }
            | Self::Invalid { path, .. }
            | Self::NetworkPath { path }
            | Self::Io { path, .. }
            | Self::Unreadable { path, .. }
            | Self::Stale { path }
            | Self::StaleUnasked { path }
            | Self::Contended { path }
            | Self::Redirected { path }
            | Self::Protected { path }
            | Self::Binary { path }
            | Self::NotUtf8 { path }
            | Self::TooLarge { path, .. }
            | Self::NeedsPassword { path }
            | Self::Git { path, .. }
            | Self::Checkout { path, .. } => path,
        }
    }
}

/// What opening a directory that holds the working directory costs, in the words every sentence
/// the planner reads uses for it (CHECKOUT-7).
pub(super) const ENDS_CHECKOUTS: &str = "while one is open no delegate is given a checkout";

/// What a person can do so that a path refused for leaving the workspace reaches its file.
///
/// Chosen where the refusal is made, since only there is it known whether opening a directory would
/// make the same path work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remedy {
    /// None is offered: the path climbs with `..` through a link, off the top of the file system
    /// or onto a name that is not UTF-8; it is written inside the root or an opened directory and a
    /// link carries it out, whatever the link leads to; or what was refused is a
    /// rewind. A command's redirection is given the
    /// remedy a file tool's write to the same path is given.
    ///
    /// For a path a link carries out the remedy never follows where the link leads, since a link
    /// planted in a directory would then choose the sentence the planner reads.
    Nothing,
    /// The path is in the person's facts, rules, condition records or procedure records, or is the
    /// home rules file (RECALL-8). No route reaches it: it is not in the workspace a person could open, and the
    /// planner's own tools for this, `remember`, `remember_ctr` and `propose_rule`, take text rather
    /// than a path.
    StateDirectory,
    /// [`Remedy::StateDirectory`] for a path in the session records specifically, where a program
    /// a `run` starts still reads the directory (SANDBOX-12), though the file tools never do, in
    /// bypass or any other mode.
    StateDirectorySessions,
    /// The path lands inside the root and in no opened directory, where a directory cannot be
    /// opened, and is not written inside the root or an opened directory in a way a link carries
    /// it out of. It is named in some other way than relative to the root: from the top of the
    /// file system, through a link to the root that is written outside every directory that is
    /// reached, or through `~`. The relative spelling reaches the file,
    /// so the planner is told that and not that the path leaves the workspace, which it does not.
    Inside,
    /// The path has a `..` and lands inside the root. It does not leave the workspace, and the
    /// relative spelling without the `..` reaches the file, so the planner is told that. No
    /// directory is offered, since none can be opened inside the root, and the `..` is the fault,
    /// which [`Remedy::Inside`] does not say.
    InsideClimb,
    /// Opening the directory a file is in, or a name nothing is at yet would be created in, makes
    /// the same path reach it, for whatever the call does to it.
    Open,
    /// [`Remedy::Open`] for a call that reads the file, where dropping it is a second way to have
    /// it read. A drop only ever reads (DROP-3), so no other call is told of it.
    OpenOrDrop,
    /// [`Remedy::Open`] where the directory holds the working directory, so opening it leaves no
    /// delegate a checkout (CHECKOUT-7).
    OpenEndsCheckouts,
    /// [`Remedy::OpenOrDrop`] where the directory holds the working directory. The drop is named
    /// first, since it reaches the file and costs nothing.
    DropOrOpenEndsCheckouts,
    /// The path names a directory, which is opened as itself rather than through the directory it
    /// is in. This remedy names no drop for any call, since a directory cannot be dropped.
    OpenItself,
    /// [`Remedy::OpenItself`] where the directory holds the working directory, so opening it leaves
    /// no delegate a checkout (CHECKOUT-7).
    OpenItselfEndsCheckouts,
    /// The directory a file is in, or a name nothing is at yet would be created in, is or lies
    /// inside a credential location, which `/add-dir` and `request_path` both refuse (SANDBOX-18),
    /// so no directory is offered. A write is still pointed at the unconfined line where the
    /// session accepts one. A path that names such a directory itself is
    /// [`Remedy::CredentialItself`].
    Credential,
    /// [`Remedy::Credential`] for a call that reads the file, where a drop is the one way to have
    /// it read.
    CredentialDrop,
    /// [`Remedy::Credential`] for a path that names the credential location itself, rather than a
    /// path inside one. Kept apart so [`WorkspaceError::for_a_read`] does not name a drop for it:
    /// a directory cannot be dropped, the same reason [`Remedy::OpenItself`] is kept apart from
    /// [`Remedy::Open`].
    CredentialItself,
    /// The directory a file is in, or a name nothing is at yet would be created in, is or lies
    /// inside a persistence location, which `/add-dir` and `--add-dir` refuse (SANDBOX-18,
    /// SANDBOX-30), so no directory is offered. Chosen apart from [`Remedy::Credential`] because
    /// its sentence says the place holds credentials, which a startup or launcher directory does
    /// not. A write is still pointed at the unconfined line where the session accepts one. A path
    /// that names such a directory itself is [`Remedy::PersistenceItself`].
    Persistence,
    /// [`Remedy::Persistence`] for a call that reads the file, where a drop is the one way to have
    /// it read.
    PersistenceDrop,
    /// [`Remedy::Persistence`] for a path that names the persistence location itself, rather than
    /// a path inside one, for the reason [`Remedy::CredentialItself`] is kept apart from
    /// [`Remedy::Credential`].
    PersistenceItself,
    /// `permissions.readsStayInWorkspace` refuses opening a directory, and the call is not a read,
    /// which a drop would not serve (PERM-16).
    Kept,
    /// [`Remedy::Kept`] for a call that reads the file, where a drop is the one way to have it read.
    Drop,
}

impl Remedy {
    /// The remedy a run with nobody to ask is given in place of this one, where this one names a
    /// route only a person can take: opening a directory with `/add-dir` or `--add-dir`, which
    /// nobody is there to type, or dropping a file on the window (TRUST-10, CLI-1). `None` where
    /// this remedy names no such route.
    ///
    /// A route that opens a directory is said as none, so a refusal that would warn the planner
    /// about checkouts does not, since nothing opens the directory. A credential location and
    /// `permissions.readsStayInWorkspace` keep their meaning and lose only the drop.
    /// Decided from the remedy alone, never from anything a file or a program holds.
    pub fn when_nobody_can_be_asked(self) -> Option<Self> {
        match self {
            Self::Open
            | Self::OpenOrDrop
            | Self::OpenEndsCheckouts
            | Self::DropOrOpenEndsCheckouts
            | Self::OpenItself
            | Self::OpenItselfEndsCheckouts => Some(Self::Nothing),
            Self::CredentialDrop => Some(Self::Credential),
            Self::PersistenceDrop => Some(Self::Persistence),
            Self::Drop => Some(Self::Kept),
            Self::Nothing
            | Self::StateDirectory
            | Self::StateDirectorySessions
            | Self::Inside
            | Self::InsideClimb
            | Self::Credential
            | Self::CredentialItself
            | Self::Persistence
            | Self::PersistenceItself
            | Self::Kept => None,
        }
    }

    /// The remedy as the trail records it, beside the refusal the planner was told of.
    pub fn offered(self) -> &'static str {
        match self {
            Self::Nothing => "none",
            Self::StateDirectory => {
                "none, since it is in the person's own rules, facts, condition records or \
                 procedure records"
            }
            Self::StateDirectorySessions => {
                "none, since it is in the session records; a program run starts still reads them"
            }
            Self::Inside => "name it relative to the workspace root",
            Self::InsideClimb => "name it relative to the workspace root, without the '..'",
            Self::Open => "open its directory",
            Self::OpenOrDrop => "open its directory, or drop the file",
            Self::OpenEndsCheckouts => {
                "open its directory, which holds the working directory and so ends checkouts"
            }
            Self::DropOrOpenEndsCheckouts => {
                "drop the file, or open its directory, which holds the working directory and so \
                 ends checkouts"
            }
            Self::OpenItself => "open the directory itself",
            Self::OpenItselfEndsCheckouts => {
                "open the directory itself, which holds the working directory and so ends \
                 checkouts"
            }
            Self::Credential => "none, since its directory is or lies inside a credential location",
            Self::CredentialDrop => {
                "drop the file, since its directory is or lies inside a credential location"
            }
            Self::CredentialItself => "none, since the path is itself a credential location",
            Self::Persistence => {
                "none, since its directory is or lies inside a persistence location"
            }
            Self::PersistenceDrop => {
                "drop the file, since its directory is or lies inside a persistence location"
            }
            Self::PersistenceItself => "none, since the path is itself a persistence location",
            Self::Kept => {
                "none, since permissions.readsStayInWorkspace refuses opening its directory"
            }
            Self::Drop => {
                "drop the file, since permissions.readsStayInWorkspace refuses opening its directory"
            }
        }
    }
}

impl WorkspaceError {
    /// This failure as a person reads it on the terminal, in the language of the catalog.
    ///
    /// [`fmt::Display`] and [`WorkspaceError::describe`] stay in fixed words, since the planner and an
    /// editor read them and a locale must not change a tool's answer (LOCALE-1). A failure whose
    /// wording the catalog holds is worded from it here, and is the reason alone: the terminal
    /// message that carries it names the directory and says what was attempted, in the same
    /// catalog. Every other failure is as `Display` says.
    pub fn for_a_person(&self) -> String {
        match self {
            Self::NetworkPath { .. } => t!(session_directory_network_path).to_string(),
            other => other.to_string(),
        }
    }
}

/// Why a network or device path is not opened, in the words a tool or an editor is told. The
/// catalog's `session-directory-network-path` says the same to a person.
pub(crate) const NETWORK_PATH_REASON: &str = "is a network or device path, which is not opened";

impl fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.describe(self.carried_path()))
    }
}

impl std::error::Error for WorkspaceError {}

impl From<Denial> for WorkspaceError {
    fn from(value: Denial) -> Self {
        Self::Denied(value)
    }
}

#[cfg(test)]
mod tests {
    use super::WorkspaceError;
    use crate::tools::{Beside, Named};

    /// TOOL-6: `WorkspaceError::NotUtf8` names `read_file` only where the turn's list holds it.
    #[test]
    fn not_utf8_names_read_file_only_where_offered() {
        let error = WorkspaceError::NotUtf8 {
            path: "notes.txt".to_string(),
        };
        let with_read = error.describe_beside("notes.txt", Beside::every());
        let without_read =
            error.describe_beside("notes.txt", Beside::every().without(Named::ReadFile));
        assert!(
            with_read.contains("read_file shows such a file decoded"),
            "{with_read}"
        );
        assert!(
            without_read.contains("writing it back would change the file's encoding")
                && !without_read.contains("read_file"),
            "{without_read}"
        );
    }
}
