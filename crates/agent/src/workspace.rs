//! Label-aware filesystem tools.
//!
//! Both operations split into a **routing** part and a **content** part, and the split
//! is what the policy gate checks:
//!
//! - `read(path)`: the path is routing. It must be `(T,pub)`, so untrusted content can
//!   never choose which file is read.
//! - `write(path, contents)`: the path is routing, the contents are content. Untrusted
//!   text may be written *into* a file it could not choose.
//!
//! Paths are also confined to a workspace root. That is a second, independent check:
//! the routing label stops content from *supplying* a path, while confinement stops a
//! trusted-but-wrong path from escaping the project.

use crate::rewind::CoverageTracker;
pub use crate::rewind::{CoverageGap, RewindCoverage};
use crate::scratch::ScratchDirectory;
use base64::Engine;
use bravebot_core::capability::Capability;
use bravebot_core::delegate::CheckoutRefusal;
use bravebot_core::event::{Role, Sink};
use bravebot_core::file_authority::Stamp;
use bravebot_core::label::Label;
use bravebot_core::policy::{PathObserved, Policy};
use bravebot_core::spelling::to_key;
use bravebot_core::value::Labelled;
use bravebot_filetype::{Decoded, Decoding, SNIFF_BYTES, decode_text, looks_binary};
#[cfg(unix)]
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Locks `lock`, reading on past a poisoned one.
///
/// The values guarded here are lists of records, lists of names and counters, which a panic in
/// another thread cannot leave inconsistent, so stopping a session over one would cost more than
/// reading on.
fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

/// The kinds of space a file name is tried with: U+202F (macOS writes it before `AM` and `PM` in a
/// screenshot's name), U+00A0 and the ordinary space. Other Unicode spaces are not tried.
const SPACE_KINDS: [char; 3] = ['\u{202f}', '\u{a0}', ' '];

/// How many spaces a name may hold and still be tried with each one replaced alone. A name with
/// more is tried only with all of them replaced together, which bounds the candidates at a few
/// dozen `stat` calls however long the name is.
const MAX_SPACES_VARIED_ALONE: usize = 16;

/// The names that differ from `named` only in the kind of space its last component holds, each
/// made from `named` alone and none equal to it (READ-11).
///
/// Every space of the last component replaced by one kind together, then each space replaced by
/// one kind alone, so a name with ordinary spaces and a single U+202F before `PM` is a candidate.
/// The directory part is kept as it was written. Nothing is read from the disk: the caller probes
/// each candidate by path.
fn space_variants(named: &str) -> Vec<String> {
    let split = named
        .rfind(|c| c == '/' || (BACKSLASH_SEPARATES && c == '\\'))
        .map_or(0, |at| at + 1);
    let (directory, last) = named.split_at(split);
    let spaces: Vec<usize> = last
        .char_indices()
        .filter(|(_, c)| SPACE_KINDS.contains(c))
        .map(|(at, _)| at)
        .collect();
    if spaces.is_empty() {
        return Vec::new();
    }

    let mut found: Vec<String> = Vec::new();
    let mut offer = |last: String| {
        let candidate = format!("{directory}{last}");
        if candidate != named && !found.contains(&candidate) {
            found.push(candidate);
        }
    };
    for kind in SPACE_KINDS {
        offer(
            last.chars()
                .map(|c| if SPACE_KINDS.contains(&c) { kind } else { c })
                .collect(),
        );
    }
    if spaces.len() <= MAX_SPACES_VARIED_ALONE {
        for kind in SPACE_KINDS {
            for &at in &spaces {
                let (before, from_space) = last.split_at(at);
                let mut after = from_space.chars();
                after.next();
                offer(format!("{before}{kind}{}", after.as_str()));
            }
        }
    }
    found
}

mod backups;
mod bypass;
mod carry;
mod checkouts;
mod error;
mod named_settings;
#[path = "../../ui-files/src/names.rs"]
mod names;
mod other_names;
mod reach;
mod resolve;
mod results;
mod touched;
mod tree_mark;
mod volume;

pub(crate) use error::NETWORK_PATH_REASON;
use error::{ENDS_CHECKOUTS, io_detail, read_failure};
pub use error::{Remedy, WorkspaceError};
use named_settings::{
    landed_path, lexically_clean, named_settings_names, names_one_path, same_file,
};
#[cfg(unix)]
use other_names::directory_identity;
#[cfg(unix)]
use other_names::distinct_identity;
pub(crate) use other_names::{Aimed, OtherKeys};

/// How a directory is told from another: the device and inode it is, or `None` where they cannot
/// be read.
#[cfg(unix)]
type DirectoryIdentity = fn(&Path) -> Option<(u64, u64)>;
pub use resolve::expand_home;
#[cfg(all(test, unix))]
pub(crate) use resolve::landing_is_not_text_for;
pub(crate) use resolve::{destination, leads_to_a_network_path};
use resolve::{named_home, refuse_unkeyable, written_below};
pub use results::{
    ContextLine, FileTally, Listing, MAX_SEARCH_CONTEXT, MAX_SEARCH_FILES, Match, Matches, Page,
    Paging, RepoMap, SearchOutput,
};
pub(crate) use results::{
    LINE_CUT_MARKER, MAX_ENTRIES, MAX_FILES_PER_DIRECTORY, MAX_LINE, MAX_MATCH_LINE,
    MAX_PAGE_CHARS, MAX_PAGE_LINES, MAX_SEARCH_CHARS, MAX_SUBDIRECTORIES_PER_DIRECTORY,
};
use results::{
    MAX_CONTEXT_LINES, MAX_MAP_BYTES, MAX_MAP_FILE_BYTES, MAX_MATCHES, MAX_SEARCH_TIME,
    MAX_TALLIED_FILES, MIN_SEARCH_READS, keep_within_budget,
};
pub use touched::TouchedRecord;
use touched::{Touched, place_by_spelling};
pub(crate) use tree_mark::TreeMark;
pub use volume::{
    BACKSLASH_SEPARATES, case_answer, key_of, trust_store, volume_case, volume_case_folding,
    volume_folds_case,
};
pub(crate) use volume::{on_disk, one_file};

pub use bypass::{BypassReach, Reached};
pub use carry::{Carried, CarryBound, CarryPlan, NotCarried, StatusRead};
pub use checkouts::{
    Candidates, CheckoutInfo, CheckoutRead, Done, Happened, Retired, SessionCheckout, Unremoved,
    record_checkout,
};
use checkouts::{Made, TemporaryCheckouts, WorkingWrites};
use reach::HostGrants;
pub use reach::{
    Moved, PathReach, ReferenceProblem, Referenced, is_refused_as_a_typed_network_path,
    named_directory, refuse_network_path_from_settings,
};

/// What a write was prepared against: the path's stamp when the write was drawn, and whether a
/// person was asked about it in between (TRUST-4).
///
/// Where a person was asked, the stamp is compared whole, so a `run` line that started while the
/// question was open voids the answer. Where nobody was asked (the mode or a rule answered, or no
/// question was drawn) no preview was shown, so only the revision is compared: a `run` line a
/// sibling delegate started in the meantime voids nothing, and a write over a file whose revision
/// moved is refused all the same. Numbers only; no byte of any file is read to make the choice.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Prepared {
    stamp: Stamp,
    person_asked: bool,
}

impl Prepared {
    pub(crate) fn new(stamp: Stamp, person_asked: bool) -> Self {
        Self {
            stamp,
            person_asked,
        }
    }

    /// Whether the write may go ahead where the path is stamped `now`.
    fn holds_at(self, now: Stamp) -> bool {
        self.stamp.still_holds(now, self.person_asked)
    }

    /// The refusal for `path`, worded for whether a person was asked.
    fn stale(self, path: String) -> WorkspaceError {
        match self.person_asked {
            true => WorkspaceError::Stale { path },
            false => WorkspaceError::StaleUnasked { path },
        }
    }
}

/// The most an attachment may weigh.
///
/// The whole thing goes into the request and is re-sent on every later round, so this bounds a
/// growing cost rather than a single one. Generous enough for a screenshot or a scanned page,
/// which is what people attach.
pub const MAX_ATTACHMENT_BYTES: usize = 8 * 1024 * 1024;

/// The most a dropped PNG or JPEG may weigh and still be scaled down instead of refused (DROP-4).
///
/// The file is read whole and decoded, so this bounds that read: the length the file system
/// reports is checked before any byte is read, and a longer file is refused unread. A dropped
/// picture over [`MAX_ATTACHMENT_BYTES`] is carried only if the scaled copy is within that cap.
pub const MAX_SCALABLE_PICTURE_BYTES: usize = 64 * 1024 * 1024;

/// The most a dropped file of type `media` may weigh before it is read: the scalable ceiling for
/// a PNG or JPEG, which the agent can scale down, and [`MAX_ATTACHMENT_BYTES`] for anything else.
///
/// `media` is the type an extension names, never one a file declares.
pub fn dropped_size_limit(media: &str) -> usize {
    if scales_down(media) {
        MAX_SCALABLE_PICTURE_BYTES
    } else {
        MAX_ATTACHMENT_BYTES
    }
}

fn scales_down(media: &str) -> bool {
    matches!(media, "image/png" | "image/jpeg")
}

/// An attachment as a data URI, how many bytes it encodes, and the lengths it went from and to
/// where it was scaled down.
struct Encoded {
    uri: String,
    bytes: usize,
    reduced: Option<(usize, usize)>,
}

/// The most that may be kept in memory so that turns can be rewound.
///
/// Every file a turn writes costs what the file held beforehand, held for as long as the turn is
/// one a rewind can reach, whether or not anybody rewinds. The files a turn writes are files
/// somebody is working on, so the budget is set well past a tree of source and well short of what
/// a checked-in archive or a build artefact would cost. Past it the path is still remembered, and
/// a rewind says it did not go back rather than pretending it did.
///
/// A workspace sees one turn, so this is what it holds one turn to. The caller keeping several
/// turns' backups holds the whole set to the same figure, dropping the turns furthest back:
/// the budget is what is held at once, not what each turn may add.
pub const MAX_REWIND_BYTES: usize = 32 * 1024 * 1024;

/// A `read_git` call's arguments: the four the planner spells as text, which are gated as
/// routing, and the literals the tool already parsed.
#[derive(Clone, Copy)]
pub struct GitQuestion<'a> {
    pub repository: &'a Labelled<String>,
    pub revision: Option<&'a Labelled<String>>,
    pub path: Option<&'a Labelled<String>>,
    pub pattern: Option<&'a Labelled<String>>,
    pub query: crate::git::Query,
    pub count: usize,
    pub skip: usize,
    pub messages: bool,
    /// The line a show of `<revision>:<path>` starts at, counting from 1.
    pub offset: Option<usize>,
    /// The most lines a show of `<revision>:<path>` prints.
    pub limit: Option<usize>,
    pub since: Option<i64>,
    pub until: Option<i64>,
    /// Which tools the turn's list holds, which the answer's sentences read before they name one.
    pub beside: crate::tools::Beside,
}

/// How far a read of a file may reach.
///
/// One question for a file's text and for its bytes. A dropped `.md` and a dropped `.png` come
/// from the same gesture, and a path the planner proposed is confined whichever of the two it
/// names: what a file turns out to hold is not a reason to resolve its path differently.
///
/// Named rather than passed as a flag because the two are not variants of a setting: everything
/// here is confined to the workspace, and the one exception exists because a person's own gesture
/// named the file. See [`Workspace::read_dropped_text`] for why that is the boundary.
#[derive(Debug, Clone, Copy)]
enum Reach {
    /// The workspace and the directories the user added, and nowhere else.
    Confined,
    /// Wherever the drop pointed.
    Dropped,
}

/// The observation of a path beside the read taken under it. The read can fail after the label
/// was taken, and the observation is recorded either way.
type TextMeasured = (PathObserved, Result<Labelled<String>, WorkspaceError>);

/// The directories file operations are confined to.
///
/// One primary root, which every relative path is resolved against, plus any the user added by
/// name with `/add-dir`. An added directory is reachable only by its absolute path, so the two
/// never overlap: a relative path always means the project, whatever else is open.
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about the workspace, set and read on its own"
)]
pub struct Workspace {
    #[cfg(test)]
    after_write: Arc<Mutex<Option<WriteInterruption>>>,
    /// How many bytes the next staged whole-body write puts in its stage before it fails, for a
    /// test.
    #[cfg(test)]
    staged_write_fails_after: Arc<Mutex<Option<usize>>>,
    #[cfg(test)]
    while_reading: Arc<Mutex<Option<ReadingHook>>>,
    #[cfg(test)]
    while_backing_up: Arc<Mutex<Option<ReadingHook>>>,
    /// Called with a subdirectory's name after a walk listed it as a directory and before it is
    /// opened, with a file's name after a read resolved it and before it is opened, and with a
    /// path's name after a put back confined it and before it is written or removed, so a test can
    /// put a link in its place there.
    #[cfg(test)]
    while_descending: Arc<Mutex<Option<ReadingHook>>>,
    /// How many entries a listing's walk takes before its clock reads as run out, for a test.
    #[cfg(test)]
    clock_runs_out_after: Arc<Mutex<Option<usize>>>,
    /// Whether a listing reports that its walk was not anchored, as one does where the system
    /// cannot hold a directory open and open each one beneath it, for a test on a system that can.
    #[cfg(test)]
    listings_unanchored: Arc<Mutex<bool>>,
    /// How many walks for the names of a hard-linked file finish before every later one stops as
    /// at the search cap, for a test.
    #[cfg(all(test, unix))]
    link_walks_left: Arc<Mutex<Option<usize>>>,
    root: PathBuf,
    /// Absolute directories the user named, each canonical.
    ///
    /// Kept apart from `root` rather than being a list of equals, because the primary root is what
    /// relative paths mean, what the session record is keyed on, and where `AGENTS.md` is looked
    /// for. Making it one root among many would make all three ambiguous.
    ///
    /// Behind a lock and a handle because a turn holds a clone of the workspace, and a directory
    /// bypass mode opens in the middle of a turn has to be reachable by the file tools in that turn
    /// and listed by the session that outlives it. A delegate's checkout takes a copy instead.
    added: Arc<Mutex<Vec<ScratchDirectory>>>,
    /// The working directory as it was when the session opened it or moved to it, which is what a
    /// stage is given a row for only while its name still leads there (SANDBOX-18). None where it
    /// could not be read as a directory then.
    root_made: Option<ScratchDirectory>,
    /// The working directories and closed added directories the session has left, oldest first.
    ///
    /// A directory left with `/cd` can still have its `bin` on `$PATH`, so a file there is as much
    /// the project's as one under the root. A plain copy and not a shared handle: only the session
    /// moves the root, and a turn's clone is taken after the move.
    left: Vec<PathBuf>,
    /// The session's own directory outside the project, where it has one.
    ///
    /// Reachable by its absolute path, exactly as an added directory is, and kept apart from
    /// `added` because the user did not name it: `/status` says what it is rather than listing it
    /// among the directories they opened, and `/cd` leaves it alone rather than closing it for
    /// overlapping the directory being moved to.
    scratch: Option<ScratchDirectory>,
    /// The directory inside `scratch` that one delegate has to itself, where this workspace is a
    /// delegate's and one could be made (see [`crate::scratch::DelegateScratch`]).
    ///
    /// What the delegate is told and what its programs are given. Reach is still `scratch`, so a
    /// delegate reads what its parent left there. Set by the driver as the delegate starts, and
    /// cleared when the session's directory is replaced.
    delegate_scratch: Option<ScratchDirectory>,
    /// Whether this is a delegate's workspace that could not be given a directory of its own, so
    /// that it writes in the session's beside the other delegates. Set with `delegate_scratch`.
    delegate_shares_scratch: bool,
    /// The writes this workspace's own turn made, as the driver recorded them (GROUND-2). Fresh for
    /// each delegate, so it is the same record for one in a checkout and one in the parent's
    /// workspace. Not the checkout's own record, which only a checkout has (CHECKOUT-13).
    own_writes: Arc<Mutex<Candidates>>,
    /// The state directory a write that leaves a definition's memory untrusted is recorded in,
    /// where the session has one ([MEMORY-5]).
    ///
    /// Carried here rather than passed to each write, because every route into a file goes
    /// through this and a route that forgot to pass it would land a memory unrecorded. `None`
    /// refuses such a write, which is the direction that trusts nothing.
    ///
    /// [MEMORY-5]: ../../../docs/specs/definition-memory.md
    memories: Option<PathBuf>,
    /// Where the person's facts, rules, condition records and procedure records are kept, each as
    /// the file system resolves it (RECALL-8).
    ///
    /// Refused to every file tool whatever else reaches them: a workspace rooted at the home
    /// directory or above holds the state directory inside its root, and the tools may not write
    /// or read there, because only `remember`, `remember_ctr`, `propose_rule` and the person put
    /// bytes in them.
    stores: Vec<PathBuf>,
    /// How many files a search may walk. [`MAX_SEARCH_FILES`] unless the settings named another.
    ///
    /// A field rather than a constant because the right number is a property of the tree: a
    /// monorepo holds more files than the default walks, and a test reaches the cap without
    /// writing a hundred thousand files.
    search_files: usize,
    /// How long a search may spend opening files, and how long a listing may spend walking.
    /// [`MAX_SEARCH_TIME`] unless the settings named another.
    ///
    /// A field for the same reason as `search_files`, and a separate one because the two bound
    /// different things: a tree large enough to need a wider walk is not always slow enough to
    /// need a longer read.
    search_time: Duration,
    /// How many files a search tries before `search_time` may stop it. [`MIN_SEARCH_READS`], and
    /// not a setting: a person who wants a search to stop sooner lowers `search.maxFiles`.
    ///
    /// A field so a test of the clock itself can spend it before the first file, which the default
    /// would not let a tree of a few files do.
    search_floor: usize,
    /// Whether a settings layer asked for the file tools to stay inside the primary root
    /// (PERM-16).
    ///
    /// A standing invariant rather than a rule: it names no path, so no path is outside it, and it
    /// holds whatever a rule, a mode or an answer given during the session would otherwise open.
    /// Two things read it, and both are refusals. A directory cannot be opened by name, so nothing
    /// arrives in `added` while it is set, and a directory that was open before it was set is not
    /// reachable either, so a route that opened one some other way does not get past this.
    ///
    /// A field handed over by whoever read the settings, for the reason the search caps are: a
    /// workspace that read them itself would answer differently on a machine whose owner had
    /// configured them, and every test in the tree builds one.
    ///
    /// The session's own directory is not what this refuses. It is outside the project and stays
    /// reachable: nobody was asked for it and no rule opened it, so there is no answer here for a
    /// standing refusal to override, and a session whose own directory went unreachable would fail
    /// every read and write in it (TRUST-16).
    reads_stay_inside: bool,
    /// The same restriction, asked for by the settings of the directory a session began in and
    /// dropped with that session (TRUST-13). Held apart, so dropping it leaves the one the
    /// workspace was built with.
    reads_stay_inside_this_session: bool,
    /// The device and inode of a directory, which is how two open directories are found to be one
    /// tree under two names (TRUST-2, TRUST-9). The file system's answer unless a test supplies one,
    /// so the rule is driven on a host that has no second path to a tree, such as one that has no
    /// firmlink or bind mount.
    ///
    /// One function for the refusal to open a second path to an open tree and for the lookup of
    /// a file's name under it, so the two cannot disagree about which directories are one.
    #[cfg(unix)]
    identity: DirectoryIdentity,
    /// Whether a name a run opens is judged as Windows reads it: the host's answer, and one a test
    /// supplies so the run tool's refusal is exercised on any host.
    windows_names: bool,
    /// Whether a backslash separates on the host the two doors that open a directory by name
    /// (`/add-dir` and `/cd`) judge a resolved name for: [`BACKSLASH_SEPARATES`], or the answer a
    /// test supplies so the Windows answer is asked of the public doors on any host (TRUST-18).
    door_backslash_separates: bool,
    /// How those two doors turn the name they were given into a directory that exists: the file
    /// system's answer, or one a test supplies so a name spelled as Windows spells it can reach the
    /// doors on a host that cannot resolve it.
    door_resolver: fn(&str) -> Result<PathBuf, WorkspaceError>,
    /// The home directory a leading `~` stands for, read from the environment when the workspace
    /// is built (TRUST-10).
    ///
    /// Held rather than read at each use, so every answer about one path (where it resolves, what
    /// it is keyed under, what a rule and a watch are told it is) comes from one home.
    home: Option<PathBuf>,
    /// The state directory in force, as [`crate::home::directory`] answers it when the workspace is
    /// built. A directory `BRAVEBOT_HOME` puts outside the profile directory is refused where a
    /// directory is added or a path is reached, as `~/.bravebot` is (SANDBOX-12).
    state: Option<PathBuf>,
    /// What the files this turn has written held before it wrote to them.
    ///
    /// Behind a lock and a handle because a workspace is cloned into the turn that uses it, and a
    /// rewind has to see what that copy wrote. Nothing here is read: the bytes are carried back to
    /// the path they came from and never inspected.
    backups: Arc<Mutex<Vec<Backup>>>,
    rewind: Arc<Mutex<CoverageTracker>>,
    /// The checkout this workspace is the root of, where it is a delegate's (CHECKOUT-7).
    checkout: Option<Arc<CheckoutInfo>>,
    /// The handles a delegate's workspace, which is a clone, and the next turn's workspace share
    /// with this one, since the checkout is the session's.
    kept: KeptBetweenTurns,
    /// What the call in progress reaches outside the workspace because of the permission mode
    /// (PATHREQ-7). Held for one call and copied by a clone.
    call_reach: bypass::CallReach,
    /// The hosts the person let programs reach for this session beyond `allowedHosts`, and the
    /// ones they declined (SANDBOX-24). Held here and nowhere else, for the reason
    /// `kept.path_reach` is.
    host_grants: Arc<Mutex<HostGrants>>,
    /// The hosts the person kept for fetching at the fetch prompt, for the rest of the session
    /// (FETCH-3). Shared by a clone, as the host grants are, so a delegate is answered from the
    /// session that spawned it.
    fetch_hosts: Arc<Mutex<std::collections::BTreeSet<String>>>,
    /// The directories the person's own settings named, in alias order (REFER-3).
    ///
    /// Each is also in `added`, which is what makes it reachable, so a reference is exactly as
    /// reachable as a directory opened with `--add-dir`. Kept as well because the alias and the
    /// description are what the planner is told about it.
    references: Vec<Referenced>,
    /// The entries of the `references` block that were not opened, and why (REFER-3).
    reference_problems: Vec<(String, ReferenceProblem)>,
    /// What the person's settings, or else their kept answers, say about the other agents' skill
    /// directories (INSTR-17, INSTR-18). Reads none until a front end supplies them.
    shared_skills: crate::shared_skills::Choices,
    /// The settings file the person named with `--settings`, as typed made absolute and as it lands
    /// after links are followed. Empty where none was named. A write that reaches it asks and is
    /// refused where nobody can be asked, as `.bravebot` is (PERM-9), because the next launch reads
    /// its allow rules and sandbox settings.
    ///
    /// The file `--agents` named is held here too, for the same reason: the next launch reads its
    /// definitions as the person's own (ADDRESS-16).
    named_settings: Vec<PathBuf>,
    /// The text `--agents` gave, which discovery reads definitions from. `None` where the flag was
    /// not given.
    given_definitions: Option<Arc<str>>,
}

/// A session's checkouts, with the numbers and the write log they are judged by, for a front end
/// that builds a workspace for each turn (CHECKOUT-16).
///
/// A workspace given it by [`Workspace::with_kept_between_turns`] lists, numbers and judges the
/// working directory's writes against the same record as the one it was taken from, as a
/// delegate's clone does. Holding it keeps each checkout's lock and the temporary directory for as
/// long as the session does, and not for one turn.
#[derive(Debug, Clone)]
pub struct KeptBetweenTurns {
    /// The roots of the checkouts the session made whose rules a history answer meets
    /// (CHECKOUT-12): those still there, and those removed with a rule that distrusts a path.
    checkouts: Arc<Mutex<Vec<PathBuf>>>,
    /// The checkouts the session made and has not removed, oldest first (CHECKOUT-21).
    session_checkouts: Arc<Mutex<Vec<Made>>>,
    /// The number the next checkout takes.
    checkout_numbers: Arc<AtomicU64>,
    /// The directory checkouts are made in where the session has no state directory to put them
    /// in, made when the first is asked for (CHECKOUT-6), so it goes with the last clone and not
    /// with the first delegate's.
    temporary_checkouts: Arc<Mutex<Option<TemporaryCheckouts>>>,
    /// The writes the session made to the working directory by a name the planner typed, in the
    /// order they were made (CHECKOUT-14).
    working_writes: Arc<Mutex<WorkingWrites>>,
    /// What a file tool has read or written, and what the person named with `@`, each by the
    /// spelling it was typed in (INSTR-14, INSTR-16): a workspace built for each turn would start
    /// every turn with none, and a delegate's reads count.
    touched: Arc<Mutex<Touched>>,
    /// The directories a bypass session took the file tools into, which `/status` lists
    /// (PATHREQ-7).
    reached: Arc<Mutex<bypass::ReachedDirectories>>,
    /// The paths the person let programs reach for this session, oldest first (SANDBOX-28).
    ///
    /// Held here and nowhere else: not in the trust map, not on disk, and not in `added`, because a
    /// path reached by a program is not a path the file tools open or a directory vouched for. Kept
    /// between turns because a front end that builds a workspace for each turn would otherwise end
    /// a grant when the turn that made it ends.
    path_reach: Arc<Mutex<Vec<PathReach>>>,
    /// The checks that are failing in this session (PROCMEM-3). Kept in memory only.
    procedure_checks: Arc<Mutex<crate::procedures::signal::Checks>>,
}

impl Default for KeptBetweenTurns {
    fn default() -> Self {
        Self {
            checkouts: Arc::default(),
            session_checkouts: Arc::default(),
            checkout_numbers: Arc::new(AtomicU64::new(1)),
            temporary_checkouts: Arc::default(),
            working_writes: Arc::default(),
            touched: Arc::default(),
            reached: Arc::default(),
            path_reach: Arc::default(),
            procedure_checks: Arc::default(),
        }
    }
}

impl KeptBetweenTurns {
    /// The checkouts the session made and has not removed (CHECKOUT-21).
    pub fn checkouts(&self) -> Vec<SessionCheckout> {
        listed(&self.session_checkouts)
    }

    /// What the session has touched, for its record to carry (INSTR-14, INSTR-16).
    pub fn touched_record(&self) -> TouchedRecord {
        locked(&self.touched).record()
    }
}

/// The checkouts in `made` whose directories are still there, oldest first.
fn listed(made: &Mutex<Vec<Made>>) -> Vec<SessionCheckout> {
    locked(made)
        .iter()
        .filter(|made| made.path.exists())
        .map(Made::listed)
        .collect()
}

/// The largest file [`Workspace::read_checkout_file`] reads, so one write cannot hold the whole of
/// memory.
const CHECKOUT_FILE_CEILING: u64 = 16 * 1024 * 1024;

/// A checkout's file opened beneath its root, with its `fstat`, or why it was not.
type CheckoutOpened =
    Result<(std::fs::File, std::fs::Metadata), bravebot_sandbox::beneath::Refused>;

#[cfg(test)]
#[derive(Debug)]
struct WriteInterruption {
    entered: std::sync::mpsc::Sender<()>,
    resume: std::sync::mpsc::Receiver<bool>,
}

/// Called with the directory a listing or a search has opened its capture on, so a test can hold
/// that read there until the others it runs beside have arrived.
#[cfg(test)]
#[derive(Clone)]
struct ReadingHook(Arc<dyn Fn(&str) + Send + Sync>);

#[cfg(test)]
impl std::fmt::Debug for ReadingHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReadingHook")
    }
}

/// What a path held before a turn wrote to it.
///
/// Carried, never read. The driver hands the bytes back to the path they came from and has no
/// business looking at them on the way.
#[derive(Debug, Clone)]
pub struct Backup {
    /// The file, resolved to an absolute path as the write resolved it.
    pub path: PathBuf,
    /// What was there.
    pub was: Before,
    /// What the map said about the path at the moment these bytes were read.
    pub captured_trust: bravebot_core::label::Integrity,
    /// Whether this is a write into the person's fact, rule or record stores (RECALL-5), which a rewind
    /// puts back by `rewind::put_back_kept` and not through the workspace,
    /// where those stores are refused. Only [`Workspace::record_home_backup`] sets it.
    pub kept: bool,
    /// The permission bits of the file `was` holds the bytes of, which a rewind gives a file it
    /// has to make again. `None` where there was no file or the platform has no such bits.
    pub mode: Option<u32>,
}

/// What a path held before a turn wrote to it.
///
/// Three states rather than two. A file whose contents were not kept is not a file that was
/// absent, and treating the two alike would have a rewind delete work it merely could not hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Before {
    /// Nothing: the write created the file, so a rewind removes it.
    Nothing,
    /// These bytes.
    Bytes(Vec<u8>),
    /// Something, but not something this turn kept: past [`MAX_REWIND_BYTES`], or a file that
    /// would not be read. The path is kept so a rewind can say it did not go back.
    NotKept,
}

impl Workspace {
    /// Create a workspace at `root`, which must exist.
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, WorkspaceError> {
        let root = root.into();
        let canonical = root.canonicalize().map_err(|e| WorkspaceError::Io {
            path: root.display().to_string(),
            detail: e.to_string(),
        })?;
        bravebot_sandbox::programs::keep_out_with_checkout(&canonical);
        Ok(Self {
            #[cfg(test)]
            after_write: Arc::new(Mutex::new(None)),
            #[cfg(test)]
            staged_write_fails_after: Arc::new(Mutex::new(None)),
            #[cfg(test)]
            while_reading: Arc::new(Mutex::new(None)),
            #[cfg(test)]
            while_backing_up: Arc::new(Mutex::new(None)),
            #[cfg(test)]
            while_descending: Arc::new(Mutex::new(None)),
            #[cfg(test)]
            clock_runs_out_after: Arc::new(Mutex::new(None)),
            #[cfg(test)]
            listings_unanchored: Arc::new(Mutex::new(false)),
            #[cfg(all(test, unix))]
            link_walks_left: Arc::new(Mutex::new(None)),
            root_made: ScratchDirectory::observed(canonical.clone()),
            root: canonical,
            left: Vec::new(),
            added: Arc::default(),
            scratch: None,
            delegate_scratch: None,
            delegate_shares_scratch: false,
            own_writes: Arc::default(),
            memories: None,
            search_files: MAX_SEARCH_FILES,
            search_time: MAX_SEARCH_TIME,
            search_floor: MIN_SEARCH_READS,
            reads_stay_inside: false,
            reads_stay_inside_this_session: false,
            #[cfg(unix)]
            identity: directory_identity,
            windows_names: cfg!(windows),
            door_backslash_separates: BACKSLASH_SEPARATES,
            door_resolver: reach::existing_directory,
            home: crate::home::profile(),
            state: crate::home::directory(),
            stores: crate::home::directory()
                .map(|state| Self::refused_in(&state))
                .unwrap_or_default(),
            backups: Arc::new(Mutex::new(Vec::new())),
            rewind: Arc::default(),
            checkout: None,
            kept: KeptBetweenTurns::default(),
            call_reach: bypass::CallReach::default(),
            host_grants: Arc::default(),
            fetch_hosts: Arc::default(),
            references: Vec::new(),
            reference_problems: Vec::new(),
            shared_skills: Default::default(),
            named_settings: Vec::new(),
            given_definitions: None,
        })
    }

    /// Hold the settings file named on the command line as a protected path, or stop holding one.
    ///
    /// The path is what the person typed, so a relative one is read against the working directory
    /// of the process. It need not exist: a file created there later is the named one.
    #[must_use]
    pub fn with_named_settings_file(mut self, named: Option<&Path>) -> Self {
        self.named_settings = named.map(named_settings_names).unwrap_or_default();
        self
    }

    /// Carry the definitions `--agents` gave, and hold the file it named, where it named one, as a
    /// protected path. Call after [`Workspace::with_named_settings_file`], which replaces the list
    /// of held files.
    #[must_use]
    pub fn with_given_definitions(mut self, text: &str, file: Option<&Path>) -> Self {
        self.given_definitions = Some(Arc::from(text));
        self.named_settings
            .extend(file.map(named_settings_names).unwrap_or_default());
        self
    }

    pub(crate) fn given_definitions(&self) -> Option<&str> {
        self.given_definitions.as_deref()
    }

    /// The names the named settings file is held under: the spelling typed made absolute, then the
    /// path it lands on. The one list the file tools and the sandbox policy both read, so a row
    /// that denies writes to these is the same question as [`Workspace::is_the_named_settings_file`].
    #[must_use]
    pub fn named_settings_paths(&self) -> &[PathBuf] {
        &self.named_settings
    }

    /// Whether `path`, spelled as the file tools take it, is the named settings file: by its
    /// spelling, by where it lands after links, or by being the same file under another hard link.
    pub(crate) fn is_the_named_settings_file(&self, path: &str) -> bool {
        if self.named_settings.is_empty() {
            return false;
        }
        let expanded = self.expanded(path);
        self.reaches_the_named_settings_file(Path::new(&expanded))
    }

    /// [`Workspace::is_the_named_settings_file`] for a path that is not text.
    pub(crate) fn reaches_the_named_settings_file(&self, path: &Path) -> bool {
        // The workspace's own source answers for any absolute directory, as the nearest directory
        // that exists below it says.
        let source = volume_case(&self.root);
        self.reaches_the_named_settings_file_where(path, &|directory: &Path| {
            source.folding_in(&key_of(directory))
        })
    }

    /// [`Workspace::reaches_the_named_settings_file`] with what the volume holding a directory says
    /// about case given, so a test states it on any host. The file is protected, so a volume that
    /// could not be asked is read as one that folds: a miss would leave the file open to a write
    /// under another case (TRUST-2).
    pub(crate) fn reaches_the_named_settings_file_where(
        &self,
        path: &Path,
        volume_case: &dyn Fn(&Path) -> bravebot_core::CaseFolding,
    ) -> bool {
        if self.named_settings.is_empty() {
            return false;
        }
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.root.join(path)
        };
        let cleaned = lexically_clean(&absolute);
        let landed = landed_path(&absolute);
        let cleaned_landed = landed_path(&cleaned);
        let spellings = [&absolute, &cleaned, &landed, &cleaned_landed];
        self.named_settings.iter().any(|named| {
            // A volume that folds case holds `Grant.json` and `grant.json` as one file, which a
            // write to a file not made yet reaches by either spelling, and `same_file` cannot
            // tell for a file that is not there. Each name is read under the answer for the
            // directory it is looked up in, since a directory below the workspace can fold where
            // its parent does not, and the reverse.
            spellings
                .iter()
                .any(|spelled| names_one_path(spelled, named, volume_case))
                || same_file(named, &absolute)
                || same_file(named, &cleaned)
        })
    }

    /// Record which of the other agents' skill directories in the person's home they agreed to have
    /// read (INSTR-17, INSTR-18).
    ///
    /// `setting` is `sharedSkillDirectories` from the person's own settings, and `None` where none
    /// of them holds it, which is when the answers kept in `state` count. The names are compared
    /// with a fixed set of paths when the skills are found. Without this no such directory is read.
    #[must_use]
    pub fn with_shared_skills(mut self, setting: Option<&[String]>, state: Option<&Path>) -> Self {
        self.shared_skills = crate::shared_skills::Choices::new(setting, state);
        self
    }

    /// [`Workspace::with_shared_skills`] for settings that hold the key, naming `named`.
    #[must_use]
    pub fn with_shared_skill_directories(self, named: &[String]) -> Self {
        self.with_shared_skills(Some(named), None)
    }

    /// What is held about the other agents' skill directories.
    pub(crate) fn shared_skills(&self) -> &crate::shared_skills::Choices {
        &self.shared_skills
    }

    /// Hold `yes` about `directory`, where the settings leave it to the answers. One the record does
    /// not hold (`written` false) lasts until [`Workspace::end_session`].
    pub(crate) fn hold_shared_skills_answer(
        &mut self,
        directory: PathBuf,
        yes: bool,
        written: bool,
    ) {
        self.shared_skills.answer(directory, yes, written);
    }

    /// Take over what `other` was told about the shared skill directories, for a clone made before
    /// the question and handed on in place of `other` (INSTR-18).
    pub fn take_shared_skills_answers_from(&mut self, other: &Workspace) {
        self.shared_skills.take_answers_from(&other.shared_skills);
    }

    /// The home directory a leading `~` stands for in this workspace.
    pub(crate) fn profile_directory(&self) -> Option<&Path> {
        self.home.as_deref()
    }

    /// The state directory in force, which the refusals of a credential location include beside
    /// `~/.bravebot` where `BRAVEBOT_HOME` moves it (SANDBOX-12).
    pub(crate) fn state_directory(&self) -> Option<&Path> {
        self.state.as_deref()
    }

    /// Put a search under the caps somebody configured, keeping the built-in one for each cap
    /// they did not name.
    ///
    /// `None` rather than the default number, so that the defaults live here alone: a caller
    /// passing [`MAX_SEARCH_FILES`] on to say "unchanged" would be a second copy of it to keep
    /// in step with this one.
    ///
    /// Either cap may be raised as well as lowered. What the default is past depends on the tree
    /// rather than on anything this can measure, and a search is still bounded afterwards: both
    /// caps hold, and the match cap holds whatever they are.
    #[must_use]
    pub fn with_search_caps(mut self, files: Option<usize>, time: Option<Duration>) -> Self {
        self.search_files = files.unwrap_or(self.search_files);
        self.search_time = time.unwrap_or(self.search_time);
        self
    }

    /// Let a search's clock stop it after `files` files rather than [`MIN_SEARCH_READS`], so a test
    /// can spend the clock before the first file without a tree of that many.
    #[doc(hidden)]
    #[must_use]
    pub fn with_search_floor(mut self, files: usize) -> Self {
        self.search_floor = files;
        self
    }

    /// Keep every file tool inside the primary root, whatever else would open a directory beside it
    /// (PERM-16).
    ///
    /// `false` is a workspace as one has always been: a directory may be opened by name and is then
    /// reachable by its absolute path. `true` refuses that, at the two places the reach exists, and
    /// nothing later in the session takes it back: there is no route here that clears it, because a
    /// standing refusal a turn could lift is not one.
    ///
    /// A bool rather than the settings, on SEARCH-9's reasoning: whoever read the layers hands the
    /// answer over, so a workspace built by a test is not confined by whatever the machine running
    /// it happens to have configured.
    #[must_use]
    pub fn with_reads_kept_inside(mut self, kept: bool) -> Self {
        self.reads_stay_inside = kept;
        self
    }

    /// Hold the file tools to the primary root until
    /// [`Workspace::end_this_sessions_read_restriction`], for a restriction the settings of the
    /// directory a session began in ask for (TRUST-13, PERM-16).
    pub fn keep_reads_inside_for_this_session(&mut self) {
        self.reads_stay_inside_this_session = true;
    }

    /// Drop what [`Workspace::keep_reads_inside_for_this_session`] added, for a caller handing the
    /// workspace to another session. What [`Workspace::with_reads_kept_inside`] set stays.
    pub fn end_this_sessions_read_restriction(&mut self) {
        self.reads_stay_inside_this_session = false;
    }

    /// Decide which directories are the same one by `identity` in place of the file system's
    /// answer, and by the file system's again for `None`. For a test of the rule where the host has
    /// no second path to a tree (TRUST-2), and to open one that has, since the refusal of a second
    /// path (TRUST-9) is what stands between a test and the pair it needs.
    #[cfg(unix)]
    #[doc(hidden)]
    #[must_use]
    pub fn with_directory_identity(mut self, identity: Option<DirectoryIdentity>) -> Self {
        self.identity = identity.unwrap_or(directory_identity);
        self
    }

    /// Open `second`, which is another path to a directory this workspace holds open, beside the
    /// directory it is a path to. Nothing where `second` is `None`, for a caller that goes through
    /// a table whose rows are not all of this kind.
    ///
    /// For a test of what is done with a file that has two absolute names (TRUST-2). `/add-dir`
    /// refuses the second path (TRUST-9), so it is opened while every path is a directory of its
    /// own, and the file system's answer is back for everything after.
    #[doc(hidden)]
    pub fn with_second_path_open(mut self, second: Option<&str>) -> Result<Self, WorkspaceError> {
        let Some(second) = second else {
            return Ok(self);
        };
        #[cfg(unix)]
        let identity = std::mem::replace(&mut self.identity, distinct_identity);
        let opened = self.add_directory(second);
        #[cfg(unix)]
        {
            self.identity = identity;
        }
        opened.map(|_| self)
    }

    /// Judge the names a run opens as Windows reads them, whatever the host.
    ///
    /// Compiled where its test is: on Windows the host's answer is already this one.
    #[cfg(all(test, unix))]
    #[must_use]
    pub(crate) fn with_windows_names(mut self) -> Self {
        self.windows_names = true;
        self
    }

    /// Give the two doors that open a directory by name (`/add-dir` and `/cd`) the answer a host
    /// where `backslash_separates` is `true` would give them, and `resolve` in place of the file
    /// system's resolution of the name, so a Windows spelling reaches the public doors on any host
    /// (TRUST-18).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_door_host(
        mut self,
        backslash_separates: bool,
        resolve: fn(&str) -> Result<PathBuf, WorkspaceError>,
    ) -> Self {
        self.door_backslash_separates = backslash_separates;
        self.door_resolver = resolve;
        self
    }

    /// Whether the file tools here are held to the primary root by a settings layer (PERM-16).
    ///
    /// For a caller that has to say why a directory was refused before it asks the workspace, and
    /// for `/status`, which says what a session may reach.
    pub fn reads_stay_inside(&self) -> bool {
        self.reads_stay_inside || self.reads_stay_inside_this_session
    }

    /// The caps a search here runs under: how many files it may walk, and how long it may spend
    /// opening them.
    ///
    /// For the caller that handed them over. SEARCH-9 puts the reading of the settings in that
    /// caller, so whether a front end passed on what a person configured is a property of the
    /// front end rather than of this crate, and a search is the only other place it shows: the
    /// number a cap was raised to shows in nothing a test can run in milliseconds, since a raised
    /// cap is one a search stops short of.
    ///
    /// The number in force rather than an `Option`, because a cap nobody named is the built-in
    /// one and a search runs under that.
    #[must_use]
    pub fn search_caps(&self) -> (usize, Duration) {
        (self.search_files, self.search_time)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Record a write that leaves a definition's memory untrusted in the state directory `home`.
    ///
    /// `None` is a session with no state directory, where such a write is refused.
    #[must_use]
    pub fn keeping_memories(mut self, home: Option<PathBuf>) -> Self {
        self.memories = home;
        self
    }

    /// The state directory [`Workspace::keeping_memories`] named.
    pub(crate) fn memories(&self) -> Option<&Path> {
        self.memories.as_deref()
    }

    /// Reach the session's own directory outside the project, or stop reaching one.
    ///
    /// `None` is a session that could not be given one, and then nothing outside the project and
    /// the directories the user opened is reachable. Set as the session opens rather than asked for
    /// by a tool, so a turn cannot widen its own reach by calling this: the caller is the code that
    /// made the directory, and hands over [`SessionScratch::directory`], which carries the identity
    /// of the directory it locked.
    ///
    /// [`SessionScratch::directory`]: crate::SessionScratch::directory
    pub fn open_scratch(&mut self, directory: Option<ScratchDirectory>) {
        if let Some(directory) = &directory {
            bravebot_sandbox::programs::keep_out(directory.path());
        }
        self.scratch = directory;
        self.delegate_scratch = None;
        self.delegate_shares_scratch = false;
    }

    /// This workspace for a delegate that has `directory` to itself, or the session's directory
    /// where `None`. Made by the driver from the delegate's number as the delegate starts, so a
    /// turn cannot choose where its programs are told the directory is.
    #[must_use]
    pub(crate) fn with_delegate_scratch(mut self, directory: Option<ScratchDirectory>) -> Self {
        self.delegate_shares_scratch = directory.is_none() && self.scratch.is_some();
        self.delegate_scratch = directory;
        // A delegate keeps its own record of what it wrote, apart from its parent's and its
        // siblings' (GROUND-2).
        self.own_writes = Arc::default();
        self
    }

    /// Whether this is a delegate's workspace left with the session's directory because one of its
    /// own could not be made. Other delegates of the session write there as well.
    pub fn shares_scratch_with_other_delegates(&self) -> bool {
        self.delegate_shares_scratch
    }

    /// The directory this run's programs are given as `BRAVEBOT_SCRATCH_DIR` and its note names:
    /// a delegate's own where it has one, and the session's where it does not.
    pub fn own_scratch(&self) -> Option<&Path> {
        self.delegate_scratch().or_else(|| self.scratch())
    }

    /// The directory a delegate has to itself inside the session's, where this is a delegate's
    /// workspace and one was made.
    pub fn delegate_scratch(&self) -> Option<&Path> {
        self.delegate_scratch.as_ref().map(ScratchDirectory::path)
    }

    /// The session's own directory outside the project, where it has one.
    pub fn scratch(&self) -> Option<&Path> {
        self.scratch.as_ref().map(ScratchDirectory::path)
    }

    /// The same directory with the identity it had when the session made it, which is what a
    /// grant of it is held to.
    pub fn scratch_made(&self) -> Option<&ScratchDirectory> {
        self.scratch.as_ref()
    }

    /// For starting over inside one process (`/clear`, `/resume`): everything the ending session
    /// opened or was let reach goes with it. The directories added by name and the checkouts are
    /// the session's own, and so are the paths and hosts it was let reach (SANDBOX-24, SANDBOX-28),
    /// and an answer about a shared skill directory that was not written (INSTR-18).
    pub fn end_session(&mut self) {
        self.shared_skills.end_session();
        self.close_added_directories();
        self.forget_session_checkouts();
        self.forget_reach_and_hosts();
        *self.procedure_checks() = Default::default();
    }

    /// The checks that are failing in this session (PROCMEM-3).
    pub(crate) fn procedure_checks(
        &self,
    ) -> std::sync::MutexGuard<'_, crate::procedures::signal::Checks> {
        locked(&self.kept.procedure_checks)
    }

    /// The paths programs were let reach, the hosts answered and the hosts kept for fetching, which
    /// `/branch` also ends since no record holds them. A clone shares them, which is why a session
    /// handed on by `/resume` has to be cleared of them as well.
    pub fn forget_reach_and_hosts(&self) {
        locked(&self.kept.path_reach).clear();
        *locked(&self.host_grants) = HostGrants::default();
        locked(&self.fetch_hosts).clear();
    }

    /// Keep `host` for fetching for the rest of the session (FETCH-3). The name the parser read out
    /// of a URL the person was shown.
    pub fn keep_fetch_host(&self, host: &str) {
        locked(&self.fetch_hosts).insert(host.to_owned());
    }

    /// Whether the person kept `host` for fetching this session.
    pub fn fetch_host_kept(&self, host: &str) -> bool {
        locked(&self.fetch_hosts).contains(host)
    }

    /// The hosts kept for fetching, in name order. Only tests read the whole list.
    #[cfg(test)]
    pub fn kept_fetch_hosts(&self) -> Vec<String> {
        locked(&self.fetch_hosts).iter().cloned().collect()
    }

    /// Whether a `deny` rule covers reading `named`, under that name or the one it lands on
    /// (PERM-7), asked without refusing anything.
    ///
    /// For a file the driver looks for itself rather than one a call named, which is left out
    /// rather than failed, as a walk leaves out an entry a rule covers.
    pub(crate) fn rule_denies_reading<S: Sink>(&self, policy: &Policy<'_, S>, named: &str) -> bool {
        // Only a `deny` rule about reading can answer yes, so with none in force the landing,
        // which asks the file system, cannot change the answer. A status asks this of every
        // tracked path.
        if !policy.any_read_is_denied() {
            return false;
        }
        let asked = |name: &str| self.name_or_landing_is_denied(policy, name);
        // The rules about a project file are written against its name below the root, so an
        // absolute name inside the root is asked about under that name too, in whichever Unicode
        // form it spells the root. A drop is read where it lands (`resolve_attachment`), which
        // canonicalizes an absolute name and no other, so the name an absolute one lands on is asked
        // about the same way. A relative name is never resolved against the process's directory:
        // it names a file below the root, and the process may be somewhere else. On Windows
        // `canonicalize` on a network path connects to its host, so such a name, and one that goes
        // through a link to one, is not asked about the file system. The read of it is refused
        // from its text (`resolve_attachment`).
        asked(named)
            || self.below_root(named).is_some_and(|inside| asked(&inside))
            || (Path::new(named).is_absolute() && !leads_to_a_network_path(Path::new(named)))
                .then(|| Path::new(named).canonicalize().ok())
                .flatten()
                .is_some_and(|landed| self.landed_name_is_denied(policy, &landed))
    }

    /// Whether `relative` names a regular file inside the workspace, which is what a `repeat`
    /// block waits for (RECIPE-13). No file is opened and nothing but the answer comes out. A path
    /// that resolves outside the workspace, or that a `deny` rule about reading covers, is an
    /// error rather than a no.
    pub(crate) fn holds_file(
        &self,
        permissions: &bravebot_core::permissions::Permissions,
        relative: &str,
    ) -> Result<bool, String> {
        use bravebot_core::permissions::{Decision, Ruling, Subject};
        let denied =
            |name: &str| permissions.for_path(Subject::Read, name) == Decision::Ruled(Ruling::Deny);
        if permissions.denies_any_read() {
            let landing = self.landing(relative);
            if denied(relative) || landing.is_not_text() || landing.name().is_some_and(denied) {
                return Err(format!("a deny rule covers reading {relative}"));
            }
        }
        let resolved = self.resolve(relative).map_err(|e| e.to_string())?;
        let Ok(lands) = std::fs::canonicalize(resolved) else {
            return Ok(false);
        };
        let root = std::fs::canonicalize(self.root()).map_err(|e| e.to_string())?;
        if !lands.starts_with(root) {
            return Err(format!("{relative} is outside the workspace"));
        }
        Ok(lands.is_file())
    }

    /// Whether a `deny` rule covers reading `name`, as written or as the file lands once its links
    /// are followed. A landing that is not text is covered, since no rule can be written about it
    /// and its lossy rendering is the name of a different file (PATH-001). Called only while a rule
    /// about reading is in force.
    fn name_or_landing_is_denied<S: Sink>(&self, policy: &Policy<'_, S>, name: &str) -> bool {
        let landing = self.landing(name);
        policy.read_is_denied(name)
            || landing.is_not_text()
            || landing
                .name()
                .is_some_and(|landed| policy.read_is_denied(landed))
    }

    /// Whether a `deny` rule covers reading the file a drop lands on, asked under its name below
    /// the root, which is the name a project rule is written against. Called only while a rule
    /// about reading is in force, so a landing that is not UTF-8 is covered: no rule can be written
    /// about it, and its lossy rendering is the name of a different file (PATH-001).
    fn landed_name_is_denied<S: Sink>(&self, policy: &Policy<'_, S>, landed: &Path) -> bool {
        let Some(text) = landed.to_str() else {
            return true;
        };
        self.below_root(text)
            .is_some_and(|inside| self.name_or_landing_is_denied(policy, &inside))
    }

    /// Whether a rule covers reading any of `names`, the other names a file has. Where they could
    /// not be found (`None`), a rule about a path may be about the file, so it is covered while
    /// any rule about reading a path is in force, as for a call that names the file.
    #[cfg(unix)]
    fn any_name_denied<S: Sink>(policy: &Policy<'_, S>, names: Option<Vec<String>>) -> bool {
        match names {
            Some(names) => names.iter().any(|name| policy.read_is_denied(name)),
            None => policy.any_read_is_denied(),
        }
    }

    /// Where an attachment's bytes are.
    ///
    /// Confined resolution is the ordinary one: a relative path against the root, an absolute one
    /// only inside a directory the user added. A drop resolves an absolute path as given instead,
    /// because a person pointed at it: see [`Workspace::read_dropped_attachment`] for why that is
    /// the boundary rather than a directory check, and why nothing else here resolves this way.
    ///
    /// A directory is refused. Naming one is a plausible slip, whether it was dropped or typed,
    /// and reading it would otherwise fail further down with a message about bytes.
    fn resolve_attachment(&self, named: &str, reach: Reach) -> Result<PathBuf, WorkspaceError> {
        let candidate = Path::new(named);
        let resolved = if matches!(reach, Reach::Dropped) && candidate.is_absolute() {
            // On Windows `canonicalize` on a network path connects to its host, so it is refused
            // from its text, and a link on the way to one from its target, before the call.
            if leads_to_a_network_path(candidate) {
                return Err(WorkspaceError::Invalid {
                    path: named.to_string(),
                    reason: "is a network path, which a drop does not reach",
                });
            }
            candidate.canonicalize().map_err(|e| WorkspaceError::Io {
                path: named.to_string(),
                detail: e.to_string(),
            })?
        } else {
            self.resolve(named).map_err(WorkspaceError::for_a_read)?
        };

        if resolved.is_dir() {
            return Err(WorkspaceError::Invalid {
                path: named.to_string(),
                reason: "is a directory, not a file",
            });
        }

        Ok(resolved)
    }

    /// Read a file in full. The path is checked as routing, so it must be `(T,pub)`.
    ///
    /// The contents are private, being the user's data, and their integrity comes from
    /// the trust map: a file read out of a trusted directory is trusted, anything else is not.
    ///
    /// Deliberately uncapped, because the callers that need it need all of it: an edit
    /// replaces text in the whole file and compares against it to detect a concurrent
    /// change, so a truncated read here would write back a shortened file. The tool the
    /// model calls uses [`Workspace::read_page`] instead.
    ///
    /// Only text that is UTF-8 as it stands, for the same reason: the text is written back. A
    /// file in another encoding is refused as [`WorkspaceError::NotUtf8`].
    pub fn read<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
    ) -> Result<Labelled<String>, WorkspaceError> {
        self.read_text(policy, path, Reach::Confined, Decode::Exact)
    }

    /// Read a file named with `@` as context for the turn, decoded exactly as [`read_file`] shows
    /// it (READ-3): UTF-16 and UTF-32 under a byte order mark, and a few bytes that are not UTF-8,
    /// read as the text they decode to.
    ///
    /// [`Workspace::read`] in every respect but that. This is a context-only read: what it returns
    /// is put in the conversation and nothing writes it back, so it may take the decoding
    /// [`Workspace::read`] refuses because *its* callers write the text back to the file or hand
    /// it on as the file's own bytes.
    pub fn read_mentioned_text<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
    ) -> Result<Labelled<String>, WorkspaceError> {
        self.read_text(policy, path, Reach::Confined, Decode::Allowed)
    }

    /// Read a text file a person dropped on the window, wherever on the disk it sits, decoded
    /// exactly as [`read_file`] shows it (READ-3).
    ///
    /// [`Workspace::read`] in every respect but path confinement and decoding, and it gives up
    /// confinement for the same reason [`Workspace::read_attachment`] does: a drop nearly always
    /// comes from `~/Downloads` or `~/Desktop`, so confining it would refuse the case the gesture
    /// exists for. A dropped `.md` is a dropped file exactly as a dropped `.png` is; that one
    /// becomes context rather than bytes is a fact about its type, not about where it may live.
    /// It decodes because this, like [`Workspace::read_mentioned_text`], is a context-only read:
    /// what it returns is put in the conversation and nothing writes it back.
    ///
    /// What makes reaching out sound is the same thing there too: the path is precommitted into
    /// routing before the turn starts, from a gesture a person made, and the routing gate refuses
    /// anything that is not `(T,pub)`. No tool adds one, so nothing a model says can reach this,
    /// and no file's contents can either.
    ///
    /// [`Workspace::resolve`] is untouched, so reading, writing, editing, listing and searching
    /// stay confined exactly as they were: dropping a file lets that file be read, and grants
    /// nothing else anywhere.
    pub fn read_dropped_text<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
    ) -> Result<Labelled<String>, WorkspaceError> {
        self.read_text(policy, path, Reach::Dropped, Decode::Allowed)
    }

    fn read_text<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        reach: Reach,
        decode: Decode,
    ) -> Result<Labelled<String>, WorkspaceError> {
        self.read_text_stamped(policy, path, reach, decode)
            .map(|(read, _)| read)
    }

    /// [`Workspace::read`] with the path's stamp, taken inside the boundary the bytes were read
    /// in, so the stamp and the text describe one state of the map (TRUST-4).
    ///
    /// For a caller that puts the text to a person and later writes on their answer: the write is
    /// refused unless the path still has this stamp.
    pub fn read_stamped<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
    ) -> Result<(Labelled<String>, Stamp), WorkspaceError> {
        self.read_text_stamped(policy, path, Reach::Confined, Decode::Exact)
    }

    fn read_text_stamped<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        reach: Reach,
        decode: Decode,
    ) -> Result<(Labelled<String>, Stamp), WorkspaceError> {
        // The gates read no file and decide nothing about one, so they run before the boundary is
        // taken. Inside it go the path lookup, the label lookup and the read, which have to agree.
        let relative = Self::gate_text_read(policy, path)?;
        let (measured, read, stamp) = policy.capture_files_shared(|policy| {
            let (measured, read) = self.read_text_measured(policy, &relative, reach, decode)?;
            let stamp = policy.file_authority().stamp_of(&self.trust_key(&relative));
            Ok::<_, WorkspaceError>((measured, read, stamp))
        })?;
        // After the boundary: the event reaches the sink while no writer waits for it.
        policy.record_path(Capability::FileRead, measured);
        read.map(|text| (text, stamp))
    }

    fn read_text_captured<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        reach: Reach,
    ) -> Result<Labelled<String>, WorkspaceError> {
        let relative = Self::gate_text_read(policy, path)?;
        let (measured, read) = self.read_text_measured(policy, &relative, reach, Decode::Exact)?;
        policy.record_path(Capability::FileRead, measured);
        read
    }

    /// The capability and routing gates of a text read, and the trusted path they admitted.
    fn gate_text_read<S: Sink>(
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
    ) -> Result<String, WorkspaceError> {
        policy.before_capability(Capability::FileRead)?;
        policy.before_action("file_read", "path", Role::Routing, path)?;

        // Safe to read: before_action just proved this is (T,pub).
        path.clone()
            .into_trusted()
            .map_err(|_| WorkspaceError::Invalid {
                path: "<untrusted>".into(),
                reason: "the path was not trusted",
            })
    }

    /// Resolve, label and read `relative`, recording nothing. The observation is returned beside
    /// the read, which may have failed after the label was taken.
    fn read_text_measured<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        relative: &str,
        reach: Reach,
        decode: Decode,
    ) -> Result<TextMeasured, WorkspaceError> {
        // Not a decision taken from the bytes: the caller says which of the two reads this is,
        // and it says so from the shape of the gesture that produced the path.
        let resolved = match reach {
            Reach::Confined => self.resolve(relative).map_err(WorkspaceError::for_a_read)?,
            Reach::Dropped => self.resolve_attachment(relative, reach)?,
        };
        let others = self.other_trust_keys(relative);
        let measured = policy.measure_path_under_names(
            &Capability::FileRead,
            &self.trust_key(relative),
            &others.keys,
            others.complete,
        )?;
        let label = measured.label();

        #[cfg(test)]
        self.hold_while_descending(relative);

        // Opened with no link at any component, so a directory swapped for a link after the
        // resolve is not followed (TRUST-10).
        let read = bravebot_sandbox::beneath::open_file(&resolved)
            .and_then(|(mut file, _)| {
                let mut raw = Vec::new();
                std::io::Read::read_to_end(&mut file, &mut raw).map(|_| raw)
            })
            .map_err(|e| read_failure(&e, &resolved, relative, &self.root))
            .and_then(|raw| {
                let text = match decode {
                    Decode::Exact => exact_text(raw, relative)?,
                    Decode::Allowed => {
                        decode_text(raw)
                            .ok_or_else(|| WorkspaceError::Binary {
                                path: relative.to_string(),
                            })?
                            .text
                    }
                };
                Ok(Labelled::new(text, label))
            });
        Ok((measured, read))
    }

    /// Read a file as a `data:` URI, confined to the workspace like every other read.
    ///
    /// The one read here that does not refuse a binary file, because a binary file is the point:
    /// an attachment is a screenshot or a PDF, and [`Workspace::read`] answers `Binary` for both.
    /// What comes back is still a `String`, so it needs no new content type in the kernel and
    /// carries a label like anything else.
    ///
    /// `media` is the type to name in the URI. It comes from the interface's own table of
    /// extensions, never from the file's bytes: sniffing content to decide how to describe it
    /// would be a decision derived from the very bytes nobody has vouched for.
    ///
    /// Every gate [`Workspace::read`] passes, in the same order and for the same reasons, and
    /// confinement is one of them. The path is routing, so it must be `(T,pub)`; the contents are
    /// the user's data, so their integrity comes from the trust map; and the file has to sit in the
    /// workspace or in a directory the user added by name.
    ///
    /// Confined because a tool the planner calls arrives here, and what lets the planner choose a
    /// file at all is that the read is confined and changes nothing. That argument is about the
    /// path rather than about what the bytes turn out to be, so it holds a picture to the same
    /// tree a page of text is held to. [`Workspace::read_dropped_attachment`] is the read that
    /// reaches further, and only a path a person's own gesture fixed can get to it.
    ///
    /// Capped, unlike `read`. The whole file goes into the request and is re-sent on every later
    /// round, so an attachment nobody bounded is a cost multiplier that grows with the
    /// conversation. The cap is named in the error, since "it failed" leaves a user resizing an
    /// image by guesswork.
    pub fn read_attachment<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        media: &str,
    ) -> Result<Labelled<String>, WorkspaceError> {
        self.read_attachment_counted(policy, path, media)
            .map(|(uri, _)| uri)
    }

    /// [`Workspace::read_attachment`], with how many bytes the file the URI encodes holds.
    ///
    /// The length of what was read, which is a fact about the file and not a reading of it, so the
    /// person can be told how big the picture is without the URI being opened.
    pub fn read_attachment_counted<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        media: &str,
    ) -> Result<(Labelled<String>, usize), WorkspaceError> {
        self.read_attachment_with(policy, path, media, Reach::Confined)
    }

    /// Read a picture or a PDF a person dropped on the window, wherever on the disk it sits.
    ///
    /// [`Workspace::read_attachment`] in every respect but path confinement, and it gives that up
    /// for the same reason [`Workspace::read_dropped_text`] does: a drop hands over an absolute
    /// path, and it is nearly always `~/Downloads` or `~/Desktop`, so confining this to the
    /// workspace would refuse the case the gesture exists for.
    ///
    /// What makes reaching out sound is not a path check but where the path can have come from: an
    /// attachment is precommitted into routing before the turn starts, from a gesture a person
    /// made, and the routing gate refuses anything that is not `(T,pub)`. No tool adds one, so
    /// nothing a model says can reach this, and no file's contents can either.
    ///
    /// Scoped to this one function on purpose. [`Workspace::resolve`] is untouched, so reading,
    /// writing, editing, listing and searching stay confined exactly as they were: dropping a file
    /// lets that file be carried, and grants nothing else anywhere.
    pub fn read_dropped_attachment<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        media: &str,
    ) -> Result<Labelled<String>, WorkspaceError> {
        self.read_attachment_with(policy, path, media, Reach::Dropped)
            .map(|(uri, _)| uri)
    }

    fn read_attachment_with<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        media: &str,
        reach: Reach,
    ) -> Result<(Labelled<String>, usize), WorkspaceError> {
        // Exclusive: `before_capability` and `observe_path` emit trail lines inside this closure,
        // and a shared capture must emit nothing while it is held.
        policy.capture_files(|policy, _capture| {
            let (relative, resolved, label) = self.gated_attachment_path(policy, path, reach)?;

            // Only a picture a gesture dropped is scaled (DROP-4), and only where the kernel
            // labelled the file trusted, which a drop's grant does (DROP-2). The same bytes read by
            // a tool, or read while the grant did not take, are carried as they are or refused, so
            // the length and the header are never looked at for a file the label says is untrusted.
            let scales = matches!(reach, Reach::Dropped) && label.is_trusted();

            // A PDF is looked at for a password only where the kernel labelled the file trusted,
            // as a drop's grant does and as a vouched directory does for a read. The branch is on
            // that label and on the type the extension names. What it asks of the bytes is the
            // person's own file's answer, so an untrusted read never asks it and is carried or
            // refused by the checks of DROP-4 and READ-5.
            let inspects = media == bravebot_core::vetting::PDF && label.is_trusted();

            let encoded = self.encode_attachment(&resolved, &relative, media, scales, inspects)?;
            if let Some((from, to)) = encoded.reduced {
                policy.record_reduced_picture(&relative, from, to);
            }
            Ok((Labelled::new(encoded.uri, label), encoded.bytes))
        })
    }

    /// The gates every attachment read passes, in order: the capability, the routing label of the
    /// path, where the path leads, and the label the trust map gives the file. Run inside a
    /// [`Policy::capture_files`] closure, since it emits trail lines.
    ///
    /// The reach is the caller's, from the shape of the gesture that produced the path, and never
    /// from anything the file holds.
    fn gated_attachment_path<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        reach: Reach,
    ) -> Result<(String, PathBuf, Label), WorkspaceError> {
        policy.before_capability(Capability::FileRead)?;
        policy.before_action("file_read", "path", Role::Routing, path)?;

        // Safe to read: before_action just proved this is (T,pub).
        let relative = path
            .clone()
            .into_trusted()
            .map_err(|_| WorkspaceError::Invalid {
                path: "<untrusted>".into(),
                reason: "the path was not trusted",
            })?;

        let resolved = self.resolve_attachment(&relative, reach)?;
        let others = self.other_trust_keys(&relative);
        let measured = policy.measure_path_under_names(
            &Capability::FileRead,
            &self.trust_key(&relative),
            &others.keys,
            others.complete,
        )?;
        let label = policy.record_path(Capability::FileRead, measured);
        Ok((relative, resolved, label))
    }

    /// How many bytes a reference image for `image_generate` holds, for the checks made before the
    /// person is asked (IMAGEGEN-12).
    ///
    /// Resolved as a confined read is, so a path outside the workspace, a directory and a file that
    /// is not there are refused here, and a file over `limit` is refused without being read. Nothing
    /// is opened for its bytes and no label is measured: the bytes are read, and labelled, by
    /// [`Workspace::read_reference_image`] once the person has answered.
    pub(crate) fn reference_image_len(
        &self,
        named: &str,
        limit: usize,
    ) -> Result<usize, WorkspaceError> {
        let resolved = self.resolve_attachment(named, Reach::Confined)?;
        let declared = std::fs::metadata(&resolved)
            .map_err(|e| WorkspaceError::Io {
                path: named.to_string(),
                detail: io_detail(&e, named, &self.root),
            })?
            .len();
        match usize::try_from(declared) {
            Ok(len) if len <= limit => Ok(len),
            _ => Err(WorkspaceError::TooLarge {
                path: named.to_string(),
                limit,
            }),
        }
    }

    /// The bytes of a reference image, under the label the trust map gives the file, for
    /// `image_generate` to send to an image-editing endpoint (IMAGEGEN-12).
    ///
    /// Every gate [`Workspace::read_attachment`] passes, confinement included, and capped at
    /// `limit`, checked on the declared length before the read and on what was read after it. The
    /// bytes come back labelled, and a read of a workspace file is private, so they leave the
    /// driver only through [`Policy::release_reference_image`].
    pub(crate) fn read_reference_image<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        limit: usize,
    ) -> Result<Labelled<Vec<u8>>, WorkspaceError> {
        policy.capture_files(|policy, _capture| {
            let (relative, resolved, label) =
                self.gated_attachment_path(policy, path, Reach::Confined)?;
            let io = |e: std::io::Error| WorkspaceError::Io {
                path: relative.clone(),
                detail: io_detail(&e, &relative, &self.root),
            };
            let too_large = || WorkspaceError::TooLarge {
                path: relative.clone(),
                limit,
            };
            #[cfg(test)]
            self.hold_while_descending(&relative);
            // Opened with no link at any component, so a directory swapped for a link after the
            // resolve is not followed (TRUST-10).
            let (mut file, metadata) =
                bravebot_sandbox::beneath::open_file(&resolved).map_err(io)?;
            let declared = metadata.len();
            if usize::try_from(declared).map_or(true, |declared| declared > limit) {
                return Err(too_large());
            }
            // A byte past the limit is enough to refuse a file that grew since its `fstat`.
            let most = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
            let mut raw = Vec::new();
            std::io::Read::read_to_end(&mut std::io::Read::take(&mut file, most), &mut raw)
                .map_err(io)?;
            if raw.len() > limit {
                return Err(too_large());
            }
            Ok(Labelled::new(raw, label))
        })
    }

    /// A picture or PDF as the data URI a slot holds, with no gate of its own.
    ///
    /// For the read a deferred slot is waiting on, where the policy layer has already asked every
    /// question and only the bytes are missing, as [`Workspace::page`] is for text. `named` is
    /// resolved as a confined read is.
    pub(crate) fn attachment_text(
        &self,
        named: &str,
        media: &str,
    ) -> Result<String, WorkspaceError> {
        let resolved = self.resolve_attachment(named, Reach::Confined)?;
        self.encode_attachment(&resolved, named, media, false, false)
            .map(|encoded| encoded.uri)
    }

    /// The data URI for the file at `resolved`.
    ///
    /// With `scales` set, which only the read of a trusted dropped file does, a picture over
    /// [`MAX_ATTACHMENT_BYTES`] or with a side over [`crate::picture::DOWNSCALED_SIDE`] is decoded,
    /// scaled down and carried as a PNG. A picture inside both limits keeps its own bytes. One that
    /// will not decode, or whose scaled copy is over the cap, is refused for its length if it is
    /// itself over the cap, and keeps its own bytes if it is within it, since the cap is what a
    /// request holds. A file whose reported length is over the limit for its type is refused before
    /// it is read. The branches are on the length and the header's canvas of a file whose path a
    /// person fixed, and on the media type its extension names, never on what the picture shows.
    ///
    /// With `inspects` set, which only the read of a PDF under a trusted label does, the bytes are
    /// asked whether the file needs a password to open ([`crate::pdf_password::needs_a_password`])
    /// once they are within the cap, and a file that does is refused with
    /// [`WorkspaceError::NeedsPassword`]. The answer is one bit and no byte of the file is kept.
    fn encode_attachment(
        &self,
        resolved: &Path,
        relative: &str,
        media: &str,
        scales: bool,
        inspects: bool,
    ) -> Result<Encoded, WorkspaceError> {
        let io = |e: std::io::Error| WorkspaceError::Io {
            path: relative.to_string(),
            detail: io_detail(&e, relative, &self.root),
        };
        let too_large = |limit: usize| WorkspaceError::TooLarge {
            path: relative.to_string(),
            limit,
        };

        // The length read by path only refuses a file over the limit for its type before
        // anything is opened. The bytes come from the file opened beneath the root, and that
        // file's own length is checked again, as is the length of what was read, since the file
        // can change between the checks.
        let limit = if scales && scales_down(media) {
            MAX_SCALABLE_PICTURE_BYTES
        } else {
            MAX_ATTACHMENT_BYTES
        };
        let declared = std::fs::metadata(resolved).map_err(io)?.len();
        if usize::try_from(declared).map_or(true, |declared| declared > limit) {
            return Err(too_large(limit));
        }
        #[cfg(test)]
        self.hold_while_descending(relative);
        // Opened with no link at any component, so a directory swapped for a link after the
        // resolve is not followed (TRUST-10).
        let (file, metadata) = bravebot_sandbox::beneath::open_file(resolved).map_err(io)?;
        let opened = metadata.len();
        if usize::try_from(opened).map_or(true, |opened| opened > limit) {
            return Err(too_large(limit));
        }
        // A byte past the limit is enough to refuse a file that grew since its `fstat`.
        let most = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
        let mut raw = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(file, most), &mut raw).map_err(io)?;

        let over_bytes = raw.len() > MAX_ATTACHMENT_BYTES;
        if scales && scales_down(media) {
            if raw.len() > MAX_SCALABLE_PICTURE_BYTES {
                return Err(too_large(MAX_SCALABLE_PICTURE_BYTES));
            }
            let over_pixels = crate::picture::longest_side(&raw)
                .is_some_and(|side| side > crate::picture::DOWNSCALED_SIDE);
            if over_bytes || over_pixels {
                // A picture that will not decode, or is still too heavy once scaled, is refused
                // for its own length. The over-cap copy is not sent in its place.
                if let Some(smaller) = crate::picture::downscaled(&raw)
                    && smaller.len() <= MAX_ATTACHMENT_BYTES
                {
                    let encoded = base64::engine::general_purpose::STANDARD.encode(&smaller);
                    return Ok(Encoded {
                        uri: format!("data:image/png;base64,{encoded}"),
                        bytes: smaller.len(),
                        reduced: Some((raw.len(), smaller.len())),
                    });
                }
            }
        }
        if over_bytes {
            return Err(too_large(MAX_ATTACHMENT_BYTES));
        }
        if inspects && crate::pdf_password::needs_a_password(&raw) {
            return Err(WorkspaceError::NeedsPassword {
                path: relative.to_string(),
            });
        }

        let encoded = base64::engine::general_purpose::STANDARD.encode(&raw);
        Ok(Encoded {
            uri: format!("data:{media};base64,{encoded}"),
            bytes: raw.len(),
            reduced: None,
        })
    }

    /// Read a bounded window of a file's lines, for the model.
    ///
    /// A whole file is the wrong unit for a conversation. Every turn re-sends the entire
    /// message history, so one large file read is paid for again on every subsequent
    /// round. An uncapped read is a cost multiplier, not just a big message.
    ///
    /// `offset` is 1-based to match how the lines are reported back, so a model can ask
    /// for the next page using the number it was just shown.
    ///
    /// Only a file that is UTF-8 as it stands, because a plan puts these lines in a slot that a
    /// later step writes to a file or hands to a program. A file in another encoding is read
    /// decoded by [`Workspace::read_page_unless_unchanged`], which is the read the planner is
    /// shown.
    pub fn read_page<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        offset: usize,
        limit: usize,
    ) -> Result<Labelled<Page>, WorkspaceError> {
        self.gated_read(policy, path, |relative, label, skills| {
            Ok(self
                .labelled_page(relative, label, (offset, 1), limit, skills, Decode::Exact)?
                .0)
        })
    }

    /// A page under the label the gates gave its path, and the page's change token as plain data.
    ///
    /// The token is a fact about the file's shape (READ-7), so it may be had without looking inside
    /// the labelled page.
    fn labelled_page(
        &self,
        relative: &str,
        label: Label,
        from: (usize, usize),
        limit: usize,
        skills: &[PathBuf],
        decode: Decode,
    ) -> Result<(Labelled<Page>, String), WorkspaceError> {
        // A notebook the planner may read is shown as its cells (READ-9). Only under a trusted
        // label and only for the read the planner is shown: a slot is filled with the file's own
        // bytes, and a file nobody vouched for is never opened here at all.
        let cells = label.is_trusted()
            && matches!(decode, Decode::Allowed)
            && crate::notebook::is_notebook_path(relative);
        let page = self.page_reaching(relative, from, limit, skills, decode, cells)?;
        let token = page.change_token.clone();
        Ok((Labelled::new(page, label), token))
    }

    /// The gates every read of a workspace file goes through, and then `read` with the path they
    /// admitted and the label the policy gave it.
    fn gated_read<S: Sink, R>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        read: impl FnOnce(&str, Label, &[PathBuf]) -> Result<R, WorkspaceError>,
    ) -> Result<R, WorkspaceError> {
        // The capability and routing gates read no file, so they run before the boundary is taken
        // and their trail lines are written while no writer waits. Inside it go the label lookup
        // and the read, which have to agree. The observation is recorded after it is released.
        policy.before_capability(Capability::FileRead)?;
        policy.before_action("file_read", "path", Role::Routing, path)?;

        let relative = path
            .clone()
            .into_trusted()
            .map_err(|_| WorkspaceError::Invalid {
                path: "<untrusted>".into(),
                reason: "the path was not trusted",
            })?;

        let others = self.other_trust_keys(&relative);
        let (measured, read) = policy.capture_files_shared(|policy| {
            let measured = policy.measure_path_under_names(
                &Capability::FileRead,
                &self.trust_key(&relative),
                &others.keys,
                others.complete,
            )?;
            let read = read(
                &relative,
                measured.label(),
                policy.loaded_skill_directories(),
            );
            Ok::<_, WorkspaceError>((measured, read))
        })?;
        policy.record_path(Capability::FileRead, measured);
        read
    }

    /// [`Workspace::read_page`], answering `Unchanged` where the file is the one a window was
    /// already shown from, and reading a file in another encoding decoded (READ-3). The planner is
    /// shown what this returns and nothing writes it back.
    ///
    /// Every gate runs exactly as it does for a read that returns lines, so a repeat is held to the
    /// same capability, routing and path checks as the first look. Only what comes back differs.
    /// The comparison is of the change token, which is taken from the file's metadata and so is a
    /// fact about its shape that the driver may compare (READ-7). The bytes are not opened for it,
    /// and nothing read decides it.
    pub fn read_page_unless_unchanged<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        offset: usize,
        column: usize,
        limit: usize,
        shown: Option<&str>,
    ) -> Result<Reading, WorkspaceError> {
        self.gated_read(policy, path, |relative, label, skills| {
            if let Some(shown) = shown {
                let resolved = self
                    .resolve_for_reading(relative, skills)
                    .map_err(WorkspaceError::for_a_read)?;
                // A file that cannot be inspected falls through to the read, which says why.
                if let Ok(metadata) = std::fs::metadata(&resolved)
                    && change_token(&metadata) == shown
                {
                    return Ok(Reading::Unchanged);
                }
            }
            let (page, token) = self.labelled_page(
                relative,
                label,
                (offset, column),
                limit,
                skills,
                Decode::Allowed,
            )?;
            Ok(Reading::Page { page, token })
        })
    }

    /// One page of a file, with no gate of its own.
    ///
    /// Split out of [`Workspace::read_page`] for the deferred case, where the gates ran when the
    /// slot was reserved and the reading happens later, under
    /// [`bravebot_core::policy::Policy::materialise`], which observes the path again itself. What
    /// comes back is therefore unlabelled, and the kernel labels it: this returns the shape of a
    /// file and never decides what it means.
    ///
    /// Only a file that is UTF-8 as it stands: what a deferred read fills a slot with is written
    /// back to a file or handed to a program as the file, so a decoding of another encoding is
    /// refused here and shown only by [`Workspace::read_page`].
    pub fn page(
        &self,
        relative: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Page, WorkspaceError> {
        self.page_reaching(relative, (offset, 1), limit, &[], Decode::Exact, false)
    }

    /// The whole file as a slot holds it: the file's own text where it is UTF-8, and the text a
    /// UTF-16 or UTF-32 file with a byte order mark, or a file with bytes that are not UTF-8,
    /// decodes to. The page says which in [`Page::decoding`], and a slot filled from a decoding
    /// records that it is one, so it is never written or handed to a program as the file.
    pub fn page_decoded(&self, relative: &str) -> Result<Page, WorkspaceError> {
        self.page_reaching(relative, (1, 1), usize::MAX, &[], Decode::Allowed, false)
    }

    /// [`Workspace::page`] that may also land in the directory of a skill loaded this turn, and
    /// that reads a file in another encoding decoded where `decode` allows it. `from` is the
    /// 1-based line and the 1-based character of each line the page starts at.
    fn page_reaching(
        &self,
        relative: &str,
        from: (usize, usize),
        limit: usize,
        skills: &[PathBuf],
        decode: Decode,
        cells: bool,
    ) -> Result<Page, WorkspaceError> {
        let resolved = self
            .resolve_for_reading(relative, skills)
            .map_err(WorkspaceError::for_a_read)?;
        let io = |e: std::io::Error| read_failure(&e, &resolved, relative, &self.root);

        #[cfg(test)]
        self.hold_while_descending(relative);

        // Before the bytes rather than after them. A file written while it is being read hands back
        // the new content, and a token taken afterwards describes that same new state: the next look
        // matches it and reports that nothing happened, with the planner holding content it never
        // saw the token for. Taken first, the token describes a state at or before the content, so
        // the next look differs and reports a change that did happen.
        //
        // The file is opened with no link at any component, so a directory on the way replaced by a
        // link since the resolve and the checks made on it is refused rather than read through, and
        // the token is the `fstat` of the file that is read (TRUST-10).
        let (mut file, found) = bravebot_sandbox::beneath::open_file(&resolved).map_err(io)?;
        let change_token = change_token(&found);

        let mut raw = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut raw).map_err(io)?;

        let (contents, decoding) = match decode {
            Decode::Exact => (exact_text(raw, relative)?, Decoding::Utf8),
            Decode::Allowed => {
                let Decoded { text, decoding } =
                    decode_text(raw).ok_or_else(|| WorkspaceError::Binary {
                        path: relative.to_string(),
                    })?;
                (text, decoding)
            }
        };

        // The cells of a version 4 notebook stand in for its JSON; any other file is shown as the
        // lines it is.
        let contents = if cells {
            crate::notebook::cells_view(&contents).unwrap_or(contents)
        } else {
            contents
        };

        let (offset, column) = from;
        let (first, limit) = window_of(offset, limit);
        let start = first - 1;
        let total = contents.lines().count();
        let first_column = column.max(1);

        let mut lines = Vec::new();
        let mut long_lines = 0usize;
        let mut spent = 0usize;
        for line in contents.lines().skip(start).take(limit) {
            // From the character the read asked for, counted in characters as the cap is, so a
            // line is read in pieces that join back into it. A line shorter than that is empty.
            let mut text: String = line.chars().skip(first_column - 1).collect();
            let shortened = truncate_to_chars(&mut text, MAX_LINE);
            if shortened {
                text.push_str(LINE_CUT_MARKER);
            }
            // The newline after the line counts, so a page of empty lines is bounded too.
            let cost = text.chars().count() + 1;
            if spent + cost > MAX_PAGE_CHARS {
                break;
            }
            spent += cost;
            if shortened {
                long_lines += 1;
            }
            lines.push(text);
        }

        Ok(Page {
            lines,
            first_line: start + 1,
            first_column,
            total_lines: total,
            long_lines,
            ends_with_newline: contents.ends_with('\n'),
            change_token,
            decoding,
        })
    }

    /// What a deferred read must know before it can put off reading: how big the file is, and
    /// whether it is text at all.
    ///
    /// Both answers have to be had now rather than later. A path that names nothing is an error
    /// the planner is told about at the moment it asks, as it always was, and a binary file is
    /// refused the same way rather than becoming a reference to something no processor could
    /// use. The size is what the planner is told instead of a line count.
    ///
    /// The sniff reads the same prefix [`looks_binary`] would have seen, so it reaches the same
    /// verdict on the same file. A file that turns to rubbish after that prefix is caught when
    /// the bytes are actually read, which is where an eager read would have caught it too.
    ///
    /// A byte order mark is honoured, and bytes that are not UTF-8 are tolerated as they are in
    /// [`decode_text`], since the slot this answer reserves is filled with the same decoding
    /// ([`Workspace::page_decoded`]). The slot records that its text is a decoding, so what writes
    /// or hands on a slot's text refuses it (READ-3).
    pub fn survey(&self, relative: &str) -> Result<usize, WorkspaceError> {
        let resolved = self.resolve(relative).map_err(WorkspaceError::for_a_read)?;
        let io = |e: std::io::Error| read_failure(&e, &resolved, relative, &self.root);

        // Opened with no link at any component, as a read is (TRUST-10).
        #[cfg(test)]
        self.hold_while_descending(relative);
        let (mut file, found) = bravebot_sandbox::beneath::open_file(&resolved).map_err(io)?;
        let size = found.len();

        let mut head = vec![0u8; SNIFF_BYTES];
        let read = read_up_to(&mut file, &mut head).map_err(io)?;
        head.truncate(read);
        if decode_text(head).is_none() {
            return Err(WorkspaceError::Binary {
                path: relative.to_string(),
            });
        }

        Ok(size.min(usize::MAX as u64) as usize)
    }

    /// The current contents of a workspace file, for showing a reviewer what a write
    /// would replace.
    ///
    /// Private, and the only caller is [`Workspace::peek_labelled_for_review`]. The bytes are
    /// whatever is in a file nobody vouched for, so a caller outside this module holding them as
    /// a bare `String` is the shape [LABEL-4](../../../docs/specs/labels.md#LABEL-4) exists to
    /// stop: no label, no witness, and nothing in the trail saying the read happened. Everything
    /// that needs this takes the labelled form and asks a gate for what it needs out of it.
    ///
    /// `None` when the file does not exist or cannot be read as text.
    fn peek_for_review(&self, relative: &str) -> Option<String> {
        let resolved = self.resolve(relative).ok()?;
        // Opened with no link at any component, as a read is (TRUST-10).
        #[cfg(test)]
        self.hold_while_descending(relative);
        let (mut file, _) = bravebot_sandbox::beneath::open_file(&resolved).ok()?;
        let mut text = String::new();
        std::io::Read::read_to_string(&mut file, &mut text).ok()?;
        Some(text)
    }

    /// Whether the path names a regular file, for deciding whether a question about a file is
    /// worth putting to a person at all.
    ///
    /// Answered from the path and from `stat`, never from a byte of what the file holds, so this
    /// may gate a prompt, and settle whether a write creates a file or replaces one, where
    /// [`Workspace::peek_labelled_for_review`] may not. A directory and a path that
    /// names nothing both come back false: a question titled with one file, answered yes, writes a
    /// rule covering everything beneath the name, and `.` names the whole workspace.
    pub fn names_a_file(&self, relative: &str) -> bool {
        self.resolve(relative)
            .ok()
            .and_then(|resolved| std::fs::metadata(resolved).ok())
            .is_some_and(|meta| meta.is_file())
    }

    /// Whether the path names a directory, on the same footing as [`Workspace::names_a_file`]: from
    /// the path and from `stat` alone, so this may gate a listing or a search the same way a file
    /// tool's prompt is gated.
    pub fn names_a_directory(&self, relative: &str) -> bool {
        self.resolve(relative)
            .ok()
            .and_then(|resolved| std::fs::metadata(resolved).ok())
            .is_some_and(|meta| meta.is_dir())
    }

    /// The READ-7 token for a regular file with a modification time, without reading its bytes.
    pub(crate) fn file_change_token(&self, relative: &str) -> Option<String> {
        let resolved = self.resolve(relative).ok()?;
        let metadata = std::fs::metadata(resolved).ok()?;
        (metadata.is_file() && metadata.modified().is_ok()).then(|| change_token(&metadata))
    }

    /// The name of the file that `named` stands for, where nothing is at `named` and a file is at
    /// the same name spelled with another kind of space in its last component (U+0020, U+00A0 or
    /// U+202F).
    ///
    /// macOS writes U+202F before `AM` and `PM` in a screenshot's name, and it looks like the
    /// ordinary space a person or a model types. The candidates are made from `named` alone and
    /// each is probed by path with [`Workspace::names_a_file`]: no directory is listed, so no
    /// filename read from the disk decides anything, and each candidate passes the same
    /// containment as any other name. `None` where `named` is there already, or no candidate is a
    /// file, or the caller has to keep the name it was given.
    pub(crate) fn respelled_when_missing(&self, named: &str) -> Option<String> {
        self.respelled_entry_when_missing(named, Self::names_a_file)
    }

    /// [`Workspace::respelled_when_missing`] for a directory `list_files` or `search` is given,
    /// probed with [`Workspace::names_a_directory`] in place of [`Workspace::names_a_file`]. The
    /// candidates are made the same way and nothing read from the disk decides anything here
    /// either.
    pub(crate) fn respelled_directory_when_missing(&self, named: &str) -> Option<String> {
        self.respelled_entry_when_missing(named, Self::names_a_directory)
    }

    /// The shared search behind [`Workspace::respelled_when_missing`] and
    /// [`Workspace::respelled_directory_when_missing`]: the candidates are the same either way, and
    /// only which kind of entry a candidate must be differs.
    fn respelled_entry_when_missing(
        &self,
        named: &str,
        is_the_kind: impl Fn(&Self, &str) -> bool,
    ) -> Option<String> {
        // A name that resolves and is there is read as it is, whatever it is.
        let resolved = self.resolve(named).ok()?;
        if std::fs::symlink_metadata(resolved).is_ok() {
            return None;
        }
        space_variants(named)
            .into_iter()
            .find(|candidate| is_the_kind(self, candidate))
    }

    /// What `read_file`, `edit_file`, `list_files` and `search` add to a failure on `typed`, a name
    /// the planner wrote (READ-11): the `noun` (`"file"` or `"directory"`) may be named with
    /// another kind of space than the one given. Empty unless `error` is a path that is not there,
    /// nothing is at `typed`, and the last component of `typed` holds a space.
    ///
    /// Decided from the name the planner typed and from `stat` of it, never from a filename read
    /// from the disk. A caller that reads through a reference does not ask: the name it read is
    /// an entry of a directory listing, which may not pick a sentence (LIST-2).
    pub(crate) fn kind_of_space_hint(
        &self,
        error: &WorkspaceError,
        typed: &str,
        noun: &str,
    ) -> String {
        let last = typed
            .rsplit(|c| c == '/' || (BACKSLASH_SEPARATES && c == '\\'))
            .next()
            .unwrap_or(typed);
        let holds_a_space = last.chars().any(|c| SPACE_KINDS.contains(&c));
        let nothing_there = || {
            self.resolve(typed).map_or(true, |resolved| {
                std::fs::symlink_metadata(resolved).is_err()
            })
        };
        if matches!(error, WorkspaceError::Io { .. }) && holds_a_space && nothing_there() {
            format!(
                "; a space in a name can be U+0020, U+00A0 or U+202F, which look the same, so \
                 the {noun} may be named with another kind of space than the one given"
            )
        } else {
            String::new()
        }
    }

    /// The file `named` names, as the absolute path the file tools reach it at, where it is a regular
    /// file inside the working directory or a directory opened for the session.
    ///
    /// For a name a person pointed at, as a click on a path does: resolved by [`Workspace::resolve`],
    /// so a `..`, an absolute path outside every open directory and a link that leads out are refused as
    /// they are for a typed `@path` (NAME-5). An absolute name that lands inside the working directory
    /// is taken as the name relative to it, which is the same file, whether it spells the working
    /// directory in the form the directory has or in another Unicode form of it. Answered from the
    /// path and from `stat` and never from a byte of what the file holds, as
    /// [`Workspace::names_a_file`] is.
    pub fn file_named(&self, named: &str) -> Option<PathBuf> {
        let resolved = self.resolve(&self.name_inside(named)).ok()?;
        std::fs::metadata(&resolved)
            .ok()?
            .is_file()
            .then_some(resolved)
    }

    /// The name [`Workspace::file_named`] resolves for `named`: `named` itself, or where it is an
    /// absolute name that lands inside the working directory, the name relative to it.
    ///
    /// Still the text the name was given as. A caller that goes on to read the file or to ask a rule
    /// about it uses this and not a spelling of the resolved path, which is for display and gives two
    /// files that differ in bytes that are not text one name.
    pub(crate) fn name_inside<'a>(&self, named: &'a str) -> std::borrow::Cow<'a, str> {
        // Below the root in either Unicode form of it, as every other rule question about an
        // absolute name is asked (PERM-7), so a rule written against the name below the root is
        // asked about this name.
        self.below_root(named)
            .filter(|inside| !inside.is_empty())
            .map_or(std::borrow::Cow::Borrowed(named), std::borrow::Cow::Owned)
    }

    /// Whether `relative` resolves to something that is there and is not a file.
    ///
    /// The other half of [`Workspace::names_a_file`] for a caller that accepts a path with nothing
    /// at it yet: absent is not a directory, and a socket or a directory is not a file.
    pub fn names_something_else(&self, relative: &str) -> bool {
        self.resolve(relative)
            .ok()
            .and_then(|resolved| std::fs::metadata(resolved).ok())
            .is_some_and(|meta| !meta.is_file())
    }

    /// The same read, with the label kept on, for a question put to a person about the file
    /// itself.
    ///
    /// [`Workspace::peek_for_review`] hands back a plain `String`, so a caller holds the text and
    /// can compare it. This hands back a labelled one instead: the only things that can be done
    /// with it are to reshape it inside the kernel and release it to a screen, so what the file
    /// holds cannot decide what happens.
    ///
    /// A file with nothing to show comes back as an empty string rather than as an absence: an
    /// empty file and one that is not valid UTF-8 are the same answer here. A caller that could
    /// tell them apart would be back to asking the file what question to put about it. Whether the
    /// path names a file at all is [`Workspace::names_a_file`], which is settled before this is
    /// reached.
    ///
    /// The label is the one a read of a file nobody vouched for produces, taken from
    /// [`read_label`] rather than from the map so that nothing here can raise it. A file a person
    /// did vouch for is therefore carried more pessimistically than the map would have it, which
    /// costs nothing: no caller decides anything from this label. A write's pre-image is withheld
    /// from the credential scan on the map's answer about the path, asked separately, and never
    /// on what this label says.
    pub fn peek_labelled_for_review(&self, relative: &str) -> Labelled<String> {
        Labelled::new(
            self.peek_for_review(relative).unwrap_or_default(),
            read_label(),
        )
    }

    /// The text of the file at `resolved`, for a screen a person asked for, read as
    /// [`Workspace::peek_labelled_for_review`] reads a file and under the same label, from one open
    /// file.
    ///
    /// `resolved` is what [`Workspace::file_named`] returned. The file is opened without waiting
    /// for a writer and asked what it is and how large it is once it is open, and at most `most`
    /// bytes of it are read, so a pipe or a larger file put in the place since the name was
    /// resolved is refused and not waited on or read whole. The size and the kind are the file
    /// system's answer about the open file. A file that cannot be read, or whose bytes are not valid
    /// UTF-8, has an empty text, as it has for a write's review.
    pub(crate) fn peek_labelled_for_a_preview(
        resolved: &Path,
        most: u64,
    ) -> Result<Labelled<String>, Unpreviewable> {
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
        }
        let text = match options.open(resolved) {
            Err(_) => Ok(String::new()),
            Ok(file) => match file.metadata() {
                Ok(found) if !found.is_file() => Err(Unpreviewable::NotAFile),
                Ok(found) if found.len() > most => Err(Unpreviewable::TooLarge(found.len())),
                Ok(_) => text_up_to(file, most),
                Err(_) => Ok(String::new()),
            },
        };
        text.map(|text| Labelled::new(text, read_label()))
    }

    /// The same bytes as [`Workspace::peek_labelled_for_review`], and again labelled as the trust
    /// map holds the path, for the credential scan of a write.
    ///
    /// One read, two labels, so the diff somebody approves and the pre-image the scan places a
    /// value in are of the same version. The first is the pessimistic one for the review; the
    /// second is what [`bravebot_core::policy::Policy::scan_a_write`] reads the pre-image through,
    /// where a path nobody vouched for comes back untrusted and the gate there refuses it.
    ///
    /// The third value is whether the file is text in an encoding other than UTF-8 (READ-3), from
    /// the same bytes and labelled as the trust map holds the path. It is read only through
    /// [`holds_another_encoding`], which asks the label first.
    ///
    /// The fourth is whether the first two hold the file as it is: false where the bytes were not
    /// valid UTF-8 or could not be read, so that the texts are empty and say nothing about the
    /// file. Labelled as the first is and handed only to [`crate::tools::review_a_write`] and to
    /// the question before an apply removes a file, which both leave it inside a reshape.
    pub fn peek_labelled_for_write<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        relative: &str,
    ) -> (
        Labelled<String>,
        Labelled<String>,
        Labelled<bool>,
        Labelled<bool>,
    ) {
        let bytes = self
            .resolve(relative)
            .ok()
            .and_then(|resolved| read_regular(&resolved, usize::MAX));
        let other_encoding = bytes.as_deref().is_some_and(|bytes| {
            std::str::from_utf8(bytes).is_err() && decode_text(bytes.to_vec()).is_some()
        });
        let bytes_were_text = bytes
            .as_deref()
            .is_some_and(|bytes| std::str::from_utf8(bytes).is_ok());
        let text = bytes
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_default();
        let whole = bytes_were_text;
        let others = self.other_trust_keys(relative);
        let own = self.trust_key(relative);
        let label = if policy.read_is_quarantined_under_names(&own, &others.keys, others.complete) {
            bravebot_core::label::Label::untrusted_private()
        } else {
            policy.label_in_force(&own)
        };
        (
            Labelled::new(text.clone(), read_label()),
            Labelled::new(text, label),
            Labelled::new(other_encoding, label),
            Labelled::new(whole, read_label()),
        )
    }

    /// How long ago a workspace file was last written, for telling a reviewer what they are
    /// about to lose.
    ///
    /// A `stat` and nothing else, so it reads no byte of the file and needs no gate: it is
    /// answered on the user's behalf for something shown to them, and never handed to the model.
    /// `None` when there is no such file, or when the filesystem will not say.
    pub fn age_of(&self, relative: &str) -> Option<std::time::Duration> {
        let resolved = self.resolve(relative).ok()?;
        let modified = std::fs::metadata(resolved).ok()?.modified().ok()?;
        // A file from the future, which a clock change or a copied timestamp can produce, is
        // reported as new rather than as an error.
        Some(modified.elapsed().unwrap_or_default())
    }

    /// Take the one look a standing watch takes at a path, armed under `under`.
    ///
    /// The two facts a read hands the planner back as a change token, hashed the same way, so a
    /// watch and a read answer the same question about the same file. Nothing derived from the
    /// bytes is opened, read or hashed: this is a `stat` and nothing else.
    ///
    /// The reach question is asked on every look rather than only when the watch was armed. A path
    /// this workspace no longer resolves is one the answer that allowed the watch has stopped
    /// holding for, and the caller ends the watch on it. This look holds no reach, so a path
    /// outside the workspace and the opened directories ends the watch; [`Workspace::look_reaching`]
    /// is the look for a session whose permission mode gives one (PATHREQ-7).
    ///
    /// It is asked against the working directory the watch was armed under, which is what `under`
    /// is, and that is the whole of why it is a parameter. A relative path means the primary root
    /// ([`Workspace::resolve`]), so once the root has moved the same string names a file in the
    /// new directory: [`Workspace::change_root`] closed the old one, so the promotion or the rule
    /// that allowed the watch has stopped holding, while `resolve` would answer happily about a
    /// file nobody armed a watch on. An absolute path is not asked, because it does not mean the
    /// root: it is legal only inside a directory added by name, so whether it is still reachable
    /// is exactly what resolving it answers, and a directory that survived the move survives with
    /// its watch.
    pub fn look(&self, relative: &str, under: &Path) -> crate::watch::Looked {
        if !crate::watch::names_the_same_file(relative, under, &self.root) {
            return crate::watch::Looked::OutOfReach;
        }
        let Ok(resolved) = self.resolve(relative) else {
            return crate::watch::Looked::OutOfReach;
        };
        match std::fs::metadata(resolved) {
            Ok(metadata) => crate::watch::Looked::Saw(change_token(&metadata)),
            Err(_) => crate::watch::Looked::Absent,
        }
    }

    /// [`Workspace::look`] with the reach a session derives for the watch from the live permission
    /// mode, held for this look alone and cleared after it (PATHREQ-7). Where the reach is `None`,
    /// or the mode has left bypass, a path outside the workspace and the opened directories is out
    /// of reach and the watch ends. The look records no directory as reached: there is no call to
    /// put the record in the trail, and the arming call recorded the first reach.
    pub fn look_reaching(
        &self,
        relative: &str,
        under: &Path,
        reach: Option<BypassReach>,
    ) -> crate::watch::Looked {
        self.hold_bypass_reach_for_a_look(reach);
        let looked = self.look(relative, under);
        self.hold_bypass_reach(None);
        looked
    }

    /// Write an endorsed file, but only if it still holds `expected`.
    ///
    /// An edit is approved against contents that were read moments earlier. If the file
    /// changed in between, whether by another process or the user's editor, the approved diff no
    /// longer describes what would happen, so the write is refused rather than applied to
    /// text nobody reviewed.
    ///
    /// `read_at` is the stamp [`Workspace::read_stamped`] returned with `expected`. The approval is
    /// taken to be a person's, so the write is refused unless the path's stamp is still that one: a
    /// `run` line that started while the person was asked voids it even when it left the bytes as
    /// they were (TRUST-4). A write nobody was asked about compares the revision alone, through
    /// [`Workspace::write_endorsed_if_unchanged_reaching`].
    pub fn write_endorsed_if_unchanged<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        contents: &Labelled<String>,
        expected: &str,
        read_at: Stamp,
    ) -> Result<PathBuf, WorkspaceError> {
        self.write_endorsed_if_unchanged_reaching(
            policy,
            path,
            contents,
            expected,
            Prepared::new(read_at, true),
            None,
        )
    }

    /// [`Workspace::write_endorsed_if_unchanged`] for a write whose question was drawn when the
    /// destination reached `asked`: the write is refused if it reaches something else now.
    pub(crate) fn write_endorsed_if_unchanged_reaching<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        contents: &Labelled<String>,
        expected: &str,
        read_at: Prepared,
        asked: Option<&Aimed>,
    ) -> Result<PathBuf, WorkspaceError> {
        // Checked before the write gates so a stale edit is reported as staleness rather than
        // consuming the single-use endorsement. Reading the path is itself gated, below. The stamp
        // is compared here for the same reason, and again in the write, where it is atomic with
        // entry.
        let relative = self.peek_relative(policy, path)?;
        policy.capture_files(|policy, capture| {
            if !read_at.holds_at(capture.stamp_of(&self.trust_key(&relative))) {
                return Err(read_at.stale(relative));
            }
            let promoted = policy.promote_confined_read("edit_file", "path", path)?;
            let captured = self.read_text_captured(policy, &promoted, Reach::Confined)?;
            let current = policy.read_trusted_content("edit_file", &captured)?;
            if current != expected {
                return Err(read_at.stale(relative));
            }
            Ok(())
        })?;
        self.write_endorsed_at_revision(policy, path, contents, Some(read_at), asked)
    }

    /// The path as a plain string, for a check made on the user's behalf.
    ///
    /// Promotes nothing and endorses nothing: the value is used to look at the filesystem,
    /// never to decide that a write may proceed, and the gates in
    /// [`Workspace::write_endorsed`] still run afterwards.
    ///
    /// Reading it is a read, so it goes through the gate for the planner's own words rather
    /// than taking the value out directly, and it is recorded as `workspace.path` rather than
    /// as a write: a staleness check is not the write, and a trail that said `file_write` here
    /// would claim an endorsement that has not happened yet. A refusal surfaces as a
    /// [`WorkspaceError`], which is what every other gate in this file does.
    fn peek_relative<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
    ) -> Result<String, WorkspaceError> {
        let value = policy.read_planner_argument("workspace", "path", path)?;
        self.resolve(&value)?;
        Ok(value)
    }

    /// Write a file whose path was endorsed by a person.
    ///
    /// Distinct from [`Workspace::write`], which requires the path to be trusted
    /// beforehand. Here the path arrives untrusted from the model and the endorsement is
    /// what authorises it, so the gate consumes a single-use grant bound to this exact
    /// value. A grant for a different path does not match.
    pub fn write_endorsed<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        contents: &Labelled<String>,
    ) -> Result<PathBuf, WorkspaceError> {
        self.write_endorsed_at_revision(policy, path, contents, None, None)
    }

    /// `asked` is what the destination reached when the person was asked, for a write that was put
    /// to a person. The write is refused if it reaches something else now (TRUST-10, PERM-7).
    pub(crate) fn write_endorsed_at_revision<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        contents: &Labelled<String>,
        expected: Option<Prepared>,
        asked: Option<&Aimed>,
    ) -> Result<PathBuf, WorkspaceError> {
        policy.before_capability(Capability::FileWrite)?;

        // The path keeps the label it arrived with: the endorsement is the authority here, and
        // promoting it first would leave the model's own proposal as the reason the write was
        // routed anywhere.
        let relative = policy.before_endorsed_destination("file_write", "path", path)?;
        policy.before_action("file_write", "contents", Role::Content, contents)?;
        self.refuse_if_redirected(policy, &relative, asked)?;

        // The body is written to a stage beside where the path lands and renamed over it once it
        // is complete, so a write that fails part-way leaves what was there before.
        self.write_released(
            policy,
            relative,
            contents.label(),
            expected,
            true,
            |resolved, proof, in_place| {
                let body = contents.clone().declassify(proof);
                let record = self.stage_record(contents.label());
                put_staged(resolved, in_place, record.as_ref(), |file| {
                    use std::io::Write;
                    #[cfg(test)]
                    if let Some(written) = locked(&self.staged_write_fails_after).take() {
                        let prefix: Vec<u8> = body.bytes().take(written).collect();
                        file.write_all(&prefix)?;
                        return Err(std::io::Error::other("test failure after partial output"));
                    }
                    file.write_all(body.as_bytes())
                })
            },
        )
    }

    /// Refuse a write that does not reach the file the person was asked about. A link or a hard
    /// link can have been put at the name while the question was open, and the person approved
    /// the name they were shown (PERM-7, TRUST-10).
    ///
    /// Where `asked` is given, what `relative` lands on and the hard links of that file are
    /// compared with what they were when the question was drawn. The approval covered the typed
    /// name, which the grant fixes, and those two are all the approval and protected-path
    /// questions read beside it, so an unchanged reach gets the same answers and a changed one is
    /// refused whichever rule would have covered it, without a second question. The deny rules
    /// are asked about the file reached now in every case, the same walk the write tools make
    /// before the question, so the two cannot differ. A name that no longer resolves is left to
    /// the write's own confinement check, which refuses it with its own reason. Only the names
    /// the file system gives and the person's rules are read, never file contents. The write of a
    /// trusted path
    /// ([`Workspace::write`]) is not asked: the person's own restores and the memory writes are
    /// not a planner's destination.
    fn refuse_if_redirected<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        relative: &str,
        asked: Option<&Aimed>,
    ) -> Result<(), WorkspaceError> {
        let redirected = || WorkspaceError::Redirected {
            path: relative.to_string(),
        };
        let now = self.reach_of(relative);
        if now.resolves() && asked.is_some_and(|asked| *asked != now) {
            return Err(redirected());
        }
        crate::tools::refuse_write_by_rules(policy, self, relative).map_err(|_| redirected())
    }

    /// Write a file. The path is routing; the contents are content.
    ///
    /// Untrusted contents are permitted, and that asymmetry is the point. What is refused
    /// is an untrusted *path*, or contents that are still private.
    pub fn write<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        contents: &Labelled<String>,
    ) -> Result<PathBuf, WorkspaceError> {
        policy.before_capability(Capability::FileWrite)?;
        policy.before_action("file_write", "path", Role::Routing, path)?;
        policy.before_action("file_write", "contents", Role::Content, contents)?;

        let relative = path
            .clone()
            .into_trusted()
            .map_err(|_| WorkspaceError::Invalid {
                path: "<untrusted>".into(),
                reason: "the path was not trusted",
            })?;

        self.write_after_gates(policy, relative, contents, None)
    }

    /// Reserve the path and capture its backup before releasing bytes to the filesystem.
    fn write_after_gates<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        relative: String,
        contents: &Labelled<String>,
        expected: Option<Prepared>,
    ) -> Result<PathBuf, WorkspaceError> {
        self.write_released(
            policy,
            relative,
            contents.label(),
            expected,
            false,
            |resolved, proof, known_names| {
                write_beneath(
                    resolved,
                    contents.clone().declassify(proof).as_bytes(),
                    known_names.unwrap_or(1),
                )
            },
        )
    }

    /// Write a file whose path was endorsed by a person, with a body that arrives in pieces.
    ///
    /// The routing gates are those of [`Workspace::write_endorsed`], and the content gate is the
    /// one it applies to a body carrying `label`. `fill` is handed the file to write and the proof
    /// that the gates passed, and is where the pieces are declassified one at a time: the whole
    /// body is never held here or anywhere else. The file appears under its name only when `fill`
    /// returns `Ok`, so a body that stops half-way, or that a caller refuses, leaves what was
    /// there before and no partial file.
    pub(crate) fn write_streamed_endorsed<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        label: bravebot_core::label::Label,
        expected: Option<Prepared>,
        asked: Option<&Aimed>,
        fill: impl FnOnce(
            &mut std::fs::File,
            &bravebot_core::policy::Declassification,
        ) -> std::io::Result<()>,
    ) -> Result<PathBuf, WorkspaceError> {
        policy.before_capability(Capability::FileWrite)?;
        let relative = policy.before_endorsed_destination("file_write", "path", path)?;
        // Only the label is read by this gate, so a stand-in with no bytes carries it.
        policy.before_action(
            "file_write",
            "contents",
            Role::Content,
            &Labelled::new(String::new(), label),
        )?;
        // The file replaces the name by a rename, which does not follow a link at it. The same
        // question is asked as for any other write, so the answer does not depend on how the bytes
        // arrive.
        self.refuse_if_redirected(policy, &relative, asked)?;

        self.write_released(
            policy,
            relative,
            label,
            expected,
            true,
            |resolved, proof, in_place| {
                let record = self.stage_record(label);
                put_staged(resolved, in_place, record.as_ref(), |file| {
                    fill(file, proof)
                })
            },
        )
    }

    /// Make the next staged whole-body write put the first `bytes` bytes of its body in the stage
    /// and then fail, as a full disk or a failing device would part-way through.
    #[cfg(test)]
    pub(crate) fn fail_staged_write_after(&self, bytes: usize) {
        *locked(&self.staged_write_fails_after) = Some(bytes);
    }

    /// The record for the stage of a body labelled `label`: none for a trusted body, whose bytes
    /// are no less trusted under another name, nor where there is no state directory.
    fn stage_record(&self, label: bravebot_core::label::Label) -> Option<StageRecord<'_>> {
        if label.integrity != bravebot_core::label::Integrity::Untrusted {
            return None;
        }
        Some(StageRecord {
            workspace: self,
            home: self.memories()?,
        })
    }

    /// The part of a write every body shares: reserve the path, capture what was there, release
    /// the bytes to `put`, and record what the file now holds.
    ///
    /// `label` is the body's, which is what the file's recorded trust follows. The bytes are
    /// `put`'s to carry, behind the proof it is handed.
    ///
    /// `expected` is what the write was prepared against. Where a person was asked it holds the
    /// stamp their approval was drawn on, compared whole: the revision alone would miss a `run`
    /// line that started while the question was open (TRUST-4). Where nobody was asked only the
    /// revision is compared, so a `run` line a sibling delegate started in the meantime does not
    /// void the write. This is the one place any approval of a write is checked.
    ///
    /// `staged` asks for the body to be staged beside the destination (WRITE-10). `put` is told
    /// how many names of the file the write accounts for where it must write in place instead,
    /// and `None` where it stages: that is `Some` for a staged write where
    /// [`may_keep_an_unfound_link`] holds and for every write that is not staged.
    fn write_released<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        relative: String,
        label: bravebot_core::label::Label,
        expected: Option<Prepared>,
        staged: bool,
        put: impl FnOnce(
            &Path,
            &bravebot_core::policy::Declassification,
            Option<u64>,
        ) -> std::io::Result<()>,
    ) -> Result<PathBuf, WorkspaceError> {
        let resolved = self.resolve(&relative)?;
        let written = policy.file_authority().key(&self.trust_key(&relative));
        let case = crate::workspace::volume_case(&self.root);
        // Every other name of the file is recorded and reserved with this one (TRUST-4). The walk
        // for them runs before the boundary is taken, since it reads directories.
        let others = self.other_trust_keys(&relative);
        // A staged write leaves every other hard link of the file holding the old bytes, and only a
        // name the lookup found is completed with their trust. Where the lookup could not finish and
        // the file may have another link, the write goes in place instead, so every hard link gets
        // the new bytes and no name is left holding bytes the write does not account for.
        let in_place = staged && may_keep_an_unfound_link(&resolved, others.complete);
        // Where the file is written in place, the names the walk finds for it, this one included,
        // are the names the write accounts for. The file system's link count says whether it has
        // one more, which may lie outside every open directory or beyond where the walk stopped,
        // and the write is then refused before anything is written (TRUST-10). Counted from the
        // walk for the file's own names and not from `others`, whose keys also spell one name
        // another way.
        let known_names = (in_place || !staged).then(|| self.names_known_of(&resolved));
        let staged = staged && !in_place;
        // A staged write puts a new file at the name the path lands on, so a hard link to the file
        // it replaces keeps the old bytes. Taken from `others`, the lookup whose completeness
        // decides the captured trust, before the write while the link still holds.
        let kept = if staged {
            self.names_left_on_the_old_file(&relative, &others.keys)
        } else {
            Vec::new()
        };
        if label.integrity == bravebot_core::label::Integrity::Untrusted {
            for other in &others.keys {
                crate::memory::record_before_write(
                    self.memories(),
                    &policy.file_authority().key(other),
                    &case,
                )
                .map_err(|e| WorkspaceError::Io {
                    path: relative.clone(),
                    detail: e.to_string(),
                })?;
            }
        }
        // Before the capture rather than inside it, so no other write waits on the record's sync.
        // A write refused after this leaves a line distrusting a path it did not change, which
        // is the direction that trusts nothing.
        if label.integrity == bravebot_core::label::Integrity::Untrusted {
            crate::memory::record_before_write(self.memories(), &written, &case).map_err(|e| {
                WorkspaceError::Io {
                    path: relative.clone(),
                    detail: e.to_string(),
                }
            })?;
        }
        // Inside the boundary: the revision check, the trust the path has now, and entry, which
        // must be atomic with one another. The backup reads the file after it. `begin` has reserved
        // the path by then, so no other effect can enter it and a reader sees it untrusted, and a
        // long read of a large file keeps no other capture waiting.
        let (effect, captured_trust) = policy.capture_files(|policy, capture| {
            let key = self.trust_key(&relative);
            if let Some(prepared) = expected
                && !prepared.holds_at(capture.stamp_of(&key))
            {
                return Err(prepared.stale(relative.clone()));
            }
            let captured_trust =
                if policy.read_is_quarantined_under_names(&key, &others.keys, others.complete) {
                    bravebot_core::label::Integrity::Untrusted
                } else {
                    bravebot_core::label::Integrity::Trusted
                };
            let names: Vec<&str> = std::iter::once(key.as_str())
                .chain(others.keys.iter().map(String::as_str))
                .collect();
            let effect = capture
                .begin_all(&names)
                .ok_or_else(|| WorkspaceError::Contended {
                    path: relative.clone(),
                })?;
            Ok::<_, WorkspaceError>((effect, captured_trust))
        })?;
        self.record_backup(&resolved, captured_trust);

        // Both gates have passed, so the bytes may be released to the write.
        let proof = policy.authorise_content_release("file_write", "contents");

        if let Some(parent) = resolved.parent() {
            std::fs::create_dir_all(parent).map_err(|e| WorkspaceError::Io {
                path: relative.clone(),
                detail: e.to_string(),
            })?;
        }

        #[cfg(test)]
        self.hold_while_descending(&relative);
        put(&resolved, &proof, known_names).map_err(|e| WorkspaceError::Io {
            path: relative,
            detail: e.to_string(),
        })?;

        #[cfg(test)]
        self.interrupt_after_write()?;
        // A name left on the old file holds the old bytes, so it takes the integrity they were
        // captured with, and an untrusted body lowers it too in case it shares the new file.
        let kept_integrity = if label.integrity == bravebot_core::label::Integrity::Untrusted {
            bravebot_core::label::Integrity::Untrusted
        } else {
            captured_trust
        };
        let kept: Vec<&str> = kept.iter().map(String::as_str).collect();
        effect.complete_keeping(label.integrity, &kept, kept_integrity);
        crate::memory::after_write(policy, self.memories(), &written, &case);
        for other in &others.keys {
            crate::memory::after_write(
                policy,
                self.memories(),
                &policy.file_authority().key(other),
                &case,
            );
        }
        Ok(resolved)
    }

    /// The keys among `others`, the other trust keys of the file `relative` lands on, that stay on
    /// the file a staged write replaces: all of them but the name it lands on and its spellings
    /// under a second path to the same directory, which reach the new file. `others` is the one
    /// lookup whose completeness decides the write's captured trust (TRUST-4), so every hard link
    /// that lookup found is kept, and the hard links are not walked a second time. A name the
    /// landing or spelling lookup here cannot show to reach the new file is kept, which can only
    /// lower its trust. Read from the file system's names and metadata, never from bytes.
    fn names_left_on_the_old_file(&self, relative: &str, others: &[String]) -> Vec<String> {
        let mut reaching_new = vec![self.trust_key(relative)];
        if let Some(landed) = self.landing(relative).name() {
            reaching_new.push(self.trust_key(landed));
        }
        if let Some(spellings) = self.same_tree_names(relative) {
            reaching_new.extend(spellings.iter().map(|name| self.trust_key(name)));
        }
        others
            .iter()
            .filter(|key| !reaching_new.contains(key))
            .cloned()
            .collect()
    }

    /// Run `hook` with the directory, during the walk of every listing and search from here on.
    /// The walk holds no file-authority boundary, so the hook sees a reader that has not captured.
    #[cfg(test)]
    pub(crate) fn hold_reads(&self, hook: impl Fn(&str) + Send + Sync + 'static) {
        *locked(&self.while_reading) = Some(ReadingHook(Arc::new(hook)));
    }

    /// Run `hook` with the file's path, just before a write reads the file it replaces for the
    /// session's undo. The path is reserved by then and the exclusive boundary is released.
    #[cfg(test)]
    pub(crate) fn hold_backup_reads(&self, hook: impl Fn(&str) + Send + Sync + 'static) {
        *locked(&self.while_backing_up) = Some(ReadingHook(Arc::new(hook)));
    }

    /// Make the clock of every listing from here on read as run out once its walk has taken
    /// `entries` entries, so a test can have part of a tree collected and the rest not. A real
    /// budget gives that only by waiting, and never at the same entry twice.
    #[cfg(test)]
    pub(crate) fn stop_listings_after(&self, entries: usize) {
        *locked(&self.clock_runs_out_after) = Some(entries);
    }

    /// Let the next `walks` walks for the names of a hard-linked file finish, and stop every one
    /// after them as at the search cap, so a test can have one lookup of a write finish and a
    /// later one not.
    #[cfg(all(test, unix))]
    pub(crate) fn stop_link_walks_after(&self, walks: usize) {
        *locked(&self.link_walks_left) = Some(walks);
    }

    /// Have every listing report that its walk was not anchored, as one does where the system
    /// cannot hold a directory open, so the sentence for it is tested on a system that can.
    #[cfg(test)]
    pub(crate) fn list_as_if_unanchored(&self) {
        *locked(&self.listings_unanchored) = true;
    }

    /// Whether a listing's walk reads its directories by path (LIST-6).
    #[cfg_attr(
        not(test),
        expect(
            clippy::unused_self,
            reason = "only a test makes a workspace report its listings unanchored"
        )
    )]
    fn listing_is_unanchored(&self) -> bool {
        #[cfg(test)]
        if *locked(&self.listings_unanchored) {
            return true;
        }
        !bravebot_sandbox::beneath::ANCHORED
    }

    /// The clock of a listing's walk: the search time, so `search.maxSeconds` applies (LIST-4).
    fn listing_clock(&self) -> Clock {
        #[cfg(test)]
        return Clock {
            entries_left: *locked(&self.clock_runs_out_after),
            ..Clock::from_now(self.search_time)
        };
        #[cfg(not(test))]
        Clock::from_now(self.search_time)
    }

    #[cfg(test)]
    fn hold_while_backing_up(&self, path: &Path) {
        let hook = locked(&self.while_backing_up).clone();
        if let Some(ReadingHook(hook)) = hook {
            hook(&path.to_string_lossy());
        }
    }

    /// Run `hook` with each subdirectory's name after a walk listed it and before it is opened.
    /// Only the Unix tests that swap a directory for a link use it.
    #[cfg(all(test, unix))]
    pub(crate) fn hold_descents(&self, hook: impl Fn(&str) + Send + Sync + 'static) {
        *locked(&self.while_descending) = Some(ReadingHook(Arc::new(hook)));
    }

    #[cfg(test)]
    fn hold_while_descending(&self, directory: &str) {
        let hook = locked(&self.while_descending).clone();
        if let Some(ReadingHook(hook)) = hook {
            hook(directory);
        }
    }

    #[cfg(test)]
    fn hold_while_reading(&self, directory: &str) {
        let hook = locked(&self.while_reading).clone();
        if let Some(ReadingHook(hook)) = hook {
            hook(directory);
        }
    }

    #[cfg(test)]
    fn interrupt_after_write(&self) -> Result<(), WorkspaceError> {
        let synchronization_failed = |detail: &str| WorkspaceError::Io {
            path: "test write interruption".into(),
            detail: detail.into(),
        };
        let interruption = self
            .after_write
            .lock()
            .map_err(|_| synchronization_failed("interruption lock poisoned"))?
            .take();
        if let Some(interruption) = interruption {
            interruption
                .entered
                .send(())
                .map_err(|_| synchronization_failed("effect observer disconnected"))?;
            if interruption
                .resume
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| synchronization_failed("write was not released"))?
            {
                return Err(WorkspaceError::Io {
                    path: "fixture".into(),
                    detail: "failure after replacement".into(),
                });
            }
        }
        Ok(())
    }

    /// Keep what a path holds before this turn overwrites it.
    ///
    /// The first write of a turn is the one worth keeping: a path written twice was already
    /// changed by the first, so the second write's contents are this turn's doing and rewinding
    /// to them would leave the turn half undone.
    ///
    /// Nothing is kept for the session's own directory. What a turn writes there is what it wrote
    /// for its own use, in a directory that is empty when the session begins and gone when it
    /// ends, so there is nothing anybody would ask to have back. Keeping it would spend
    /// [`MAX_REWIND_BYTES`] on a file nobody wants rewound, and what that budget runs out on is
    /// the next file in the project the turn writes.
    fn record_backup(&self, resolved: &Path, captured_trust: bravebot_core::label::Integrity) {
        self.keep_backup(resolved, captured_trust, false);
    }

    /// Keep what a write into the person's fact, rule or record stores replaced, so the session's
    /// undo can take the write apart (RECALL-5). What is kept there is trusted, and these bytes are put back by
    /// `rewind::put_back_kept` and not through the workspace.
    pub(crate) fn record_home_backup(&self, path: &Path) {
        self.keep_backup(path, bravebot_core::label::Integrity::Trusted, true);
    }

    fn keep_backup(
        &self,
        resolved: &Path,
        captured_trust: bravebot_core::label::Integrity,
        kept_store: bool,
    ) {
        self.mark_checkout_gap();
        if self.reaches_scratch(resolved) {
            self.mark_rewind_gap(CoverageGap::Scratch);
            return;
        }
        // The journal is locked to look and to insert, and not across the read: a read that
        // waits would keep `take_backups` waiting with it.
        let room = match backups::room_for(&self.backups, resolved) {
            Ok(Some(room)) => room,
            Ok(None) => return,
            Err(backups::Unavailable) => {
                self.mark_rewind_gap(CoverageGap::BackupUnavailable);
                return;
            }
        };

        #[cfg(test)]
        self.hold_while_backing_up(resolved);
        let was = kept(resolved, room);
        let mode = match was {
            Before::Bytes(_) => permission_bits(resolved),
            _ => None,
        };

        let backup = Backup {
            mode,
            captured_trust,
            path: resolved.to_path_buf(),
            was,
            kept: kept_store,
        };
        if backups::insert(&self.backups, backup).is_err() {
            self.mark_rewind_gap(CoverageGap::BackupUnavailable);
        }
    }

    /// Record an effect that file backups do not fully cover.
    ///
    /// In a checkout, the session's tracker is marked as well: the checkout's own tracker is
    /// discarded with the delegate, and a rewind of the parent's turn puts back nothing there
    /// (CHECKOUT-17).
    pub fn mark_rewind_gap(&self, gap: CoverageGap) {
        locked(&self.rewind).mark(gap);
        self.mark_checkout_gap();
    }

    /// Record on the session's tracker that something happened in a checkout, where this
    /// workspace is one.
    fn mark_checkout_gap(&self) {
        if let Some(checkout) = &self.checkout {
            locked(&checkout.source.rewind).mark(CoverageGap::Checkout);
        }
    }

    pub fn rewind_coverage(&self) -> RewindCoverage {
        RewindCoverage::capture(Arc::clone(&self.rewind))
    }

    /// What this turn has written so far, clearing it so the next turn starts with none.
    pub fn take_backups(&self) -> Vec<Backup> {
        backups::drain(&self.backups).unwrap_or_else(|backups::Unavailable| {
            self.mark_rewind_gap(CoverageGap::BackupUnavailable);
            Vec::new()
        })
    }

    /// Put one path back as it stood, or say it could not be.
    ///
    /// Confined the way the write it undoes was, and asked now: a file of a directory opened beside
    /// the project has to land in one, any other has to land in the project, and a directory on
    /// its path may since have become a link somewhere else. A removal unlinks the name rather than
    /// what it points at, so for one it is the directory holding the name that is asked.
    ///
    /// A path whose file did not exist is removed again, and one already gone counts as removed:
    /// the state asked for is the state that is there. A path whose contents were not kept is
    /// refused without being touched, since what it held is not here to write.
    ///
    /// A path that is a protected name, or lands on one once links are followed, or shares a file
    /// with one through a hard link, is put to `confirmer` as a write to it is (MODE-2, PERM-9) and
    /// left alone unless the answer is yes. The question is decided from the path alone: the bytes
    /// being put back are carried to the write and read by nothing on the way.
    pub(crate) fn put_back(
        &self,
        path: &Path,
        was: &Before,
        mode: Option<u32>,
        confirmer: &mut dyn crate::confirm::Confirmer,
    ) -> Result<(), WorkspaceError> {
        self.ask_before_put_back(path, was, confirmer)?;
        self.put_back_asked(path, was, mode)
    }

    /// Drop the directories standing at `path` that held only the files of `absent`, which a
    /// rewind or an apply of a checkout has just removed, so a file can be written at `path`. A
    /// directory with anything left in it stays, and the write of the file is then refused.
    pub(crate) fn clear_emptied_directories(&self, path: &Path, absent: &[PathBuf]) {
        for inside in absent.iter().filter(|inside| inside.starts_with(path)) {
            for directory in inside.ancestors().skip(1) {
                if !directory.starts_with(path) || self.confine_put_back(directory, true).is_err() {
                    break;
                }
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "refused for one with something in it and for one already gone"
                )]
                let _ = bravebot_sandbox::beneath::remove_empty_directory(directory);
            }
        }
    }

    /// The first half of [`Workspace::put_back`]: refuse a path a rewind may not reach and put a
    /// protected one to `confirmer`. Nothing is written. A caller that has to read the file again
    /// between the question and the write asks here first, since a person can take as long as they
    /// like to answer, and then writes with [`Workspace::put_back_asked`].
    pub(crate) fn ask_before_put_back(
        &self,
        path: &Path,
        was: &Before,
        confirmer: &mut dyn crate::confirm::Confirmer,
    ) -> Result<(), WorkspaceError> {
        self.confine_put_back(path, matches!(was, Before::Nothing))?;
        if !matches!(was, Before::NotKept) {
            self.ask_about_a_protected_restore(path, confirmer)?;
        }
        Ok(())
    }

    /// The second half of [`Workspace::put_back`]: confine the path again and write. Asks nothing,
    /// so it is only for a path [`Workspace::ask_before_put_back`] has passed.
    ///
    /// Written where the confinement found the path lands, beneath the directory holding it opened
    /// with no link at any component, so a directory on the way replaced by a link after the
    /// confinement is refused rather than written or removed through (TRUST-10).
    pub(crate) fn put_back_asked(
        &self,
        path: &Path,
        was: &Before,
        mode: Option<u32>,
    ) -> Result<(), WorkspaceError> {
        let lands = self.confine_put_back(path, matches!(was, Before::Nothing))?;
        let failed = |detail: String| WorkspaceError::Io {
            path: path.display().to_string(),
            detail,
        };
        #[cfg(test)]
        self.hold_while_descending(&self.relative_display(path));
        match was {
            Before::Bytes(bytes) => {
                // A directory removed with the last file in it is made again.
                if let Some(parent) = lands.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| failed(e.to_string()))?;
                }
                bravebot_sandbox::beneath::write_file_made_as(
                    &lands,
                    bytes,
                    self.names_known_of(&lands),
                    mode,
                )
                .map_err(|e| failed(e.to_string()))
            }
            Before::Nothing => match bravebot_sandbox::beneath::remove_file(&lands) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                other => other.map_err(|e| failed(e.to_string())),
            },
            Before::NotKept => Err(failed("what it held was not kept".to_string())),
        }
    }

    /// Put a restore onto a protected path to `confirmer`, which refuses it where nobody can be
    /// asked. Nothing is asked of a path that is not protected.
    ///
    /// The request is the one a write to a protected path raises, with `protected` set so a mode
    /// that answers writes unasked still does not answer it short of bypassing. It carries no body
    /// and no comparison: the bytes are the backup's, which this driver does not read, so nothing
    /// of them is drawn and the request is not marked untrusted.
    fn ask_about_a_protected_restore(
        &self,
        path: &Path,
        confirmer: &mut dyn crate::confirm::Confirmer,
    ) -> Result<(), WorkspaceError> {
        let shown = self.relative_display(path);
        if !crate::tools::write_is_protected(self, &shown) {
            return Ok(());
        }
        let request = crate::confirm::WriteRequest {
            path: shown,
            contents: String::new(),
            existing: None,
            diff: crate::diff::Diff::compute("", ""),
            intent: crate::confirm::Intent::Overwrite,
            untrusted: false,
            remark: None,
            credentials: Vec::new(),
            protected: true,
            may_always: false,
            record: None,
            written_since_checkout: false,
            may_edit: false,
            outgoing: None,
        };
        if confirmer.confirm_write(&request).approved() {
            Ok(())
        } else {
            Err(WorkspaceError::Protected {
                path: path.display().to_string(),
            })
        }
    }

    /// Refuse a path a rewind may not reach, which is the same question whether it writes the path
    /// or only reads it to put part of it back. `removal` is where the name is unlinked rather than
    /// what it points at, so it is the directory holding the name that is asked.
    ///
    /// Answers where the operation lands: the path with every link on it followed, or for a
    /// removal the directory holding the name with every link followed, and the name.
    fn confine_put_back(&self, path: &Path, removal: bool) -> Result<PathBuf, WorkspaceError> {
        let escapes = || WorkspaceError::Escapes {
            path: path.display().to_string(),
            remedy: Remedy::Nothing,
        };
        let reached = if removal { path.parent() } else { Some(path) };
        let lands = reached.and_then(destination).ok_or_else(escapes)?;
        let confined = if self.is_opened(path) && !path.starts_with(&self.root) {
            self.is_opened(&lands)
        } else {
            lands.starts_with(&self.root)
        };
        if !confined || self.in_the_stores(&lands) {
            return Err(escapes());
        }
        match removal {
            true => path
                .file_name()
                .map(|name| lands.join(name))
                .ok_or_else(escapes),
            false => Ok(lands),
        }
    }

    /// What a path holds now, read where [`Workspace::put_back`] would write it.
    ///
    /// Refused as a write would be, so a file that has since become a link out of the project is
    /// not read to decide what to put back into it. Only a file, and only one within what a rewind
    /// keeps: a pipe would be waited on, and a file past the budget has no earlier text to be
    /// compared with.
    ///
    /// Read where the confinement found the path lands, beneath the directory holding it opened
    /// with no link at any component, so a directory on the way replaced by a link after the
    /// confinement is refused rather than read through (TRUST-10). The file is opened without
    /// waiting for a writer and asked what it is once it is open, so a pipe put there since a look
    /// at the path is refused and not waited on.
    pub(crate) fn read_back(&self, path: &Path) -> Result<Vec<u8>, WorkspaceError> {
        use std::io::Read as _;
        let lands = self.confine_put_back(path, false)?;
        let failed = |detail: String| WorkspaceError::Io {
            path: path.display().to_string(),
            detail,
        };
        #[cfg(test)]
        self.hold_while_descending(&self.relative_display(path));
        let (file, found) =
            bravebot_sandbox::beneath::open_file(&lands).map_err(|e| failed(e.to_string()))?;
        if !found.is_file() || found.len() > MAX_REWIND_BYTES as u64 {
            return Err(failed("not a file within the rewind budget".to_string()));
        }
        let mut bytes = Vec::new();
        file.take(MAX_REWIND_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| failed(e.to_string()))?;
        if bytes.len() > MAX_REWIND_BYTES {
            return Err(failed("not a file within the rewind budget".to_string()));
        }
        Ok(bytes)
    }
}

/// Whether `resolved` is inside one of `stores`.
///
/// The store's own name is compared without regard to case, because on a volume that ignores
/// case `FACTS` is the directory `facts` will be made as, and it need not exist yet for the
/// resolved path to keep the spelling it was written in.
///
/// On a volume that tells case apart the comparison is the same, on purpose: `.bravebot/FACTS`
/// there is a different directory, and the file tools refuse it too. What is refused is a name a
/// person would read as the store's, which costs nothing that belongs in a workspace, and asking
/// the volume each time would make the refusal depend on where the check runs. `/undo` is the
/// other way round: it restores only the store itself, so it asks the volume (RECALL-8).
pub(crate) fn within_stores(stores: &[PathBuf], resolved: &Path) -> bool {
    stores.iter().any(|store| {
        resolved.starts_with(store)
            || store
                .parent()
                .zip(store.file_name())
                .is_some_and(|(parent, name)| {
                    resolved.strip_prefix(parent).is_ok_and(|rest| {
                        rest.components().next().is_some_and(|first| {
                            first
                                .as_os_str()
                                .as_encoded_bytes()
                                .eq_ignore_ascii_case(name.as_encoded_bytes())
                        })
                    })
                })
    })
}

/// What a path holds before something is about to write over it, up to `room` bytes.
///
/// Carried, never read here. Two callers want the same three answers about a destination and
/// want them taken at the same moment, before the write: a rewind, which puts the path back
/// where a person asks for the turn undone, and the credential scan of what a run's redirection
/// left, which puts it back where what landed there declared itself a secret. Neither can ask
/// afterwards, because afterwards every answer is the write's own.
pub(crate) fn kept(resolved: &Path, room: usize) -> Before {
    // Asked of the filesystem before reading, so a file past the budget costs nothing to
    // find out about. A path that will not answer is read anyway and falls to the same test.
    match std::fs::metadata(resolved) {
        // The write is creating the file, so putting it back means removing it again.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Before::Nothing,
        Err(_) => Before::NotKept,
        Ok(found) if found.len() as usize > room => Before::NotKept,
        Ok(_) => match read_regular(resolved, room) {
            Some(bytes) => Before::Bytes(bytes),
            None => Before::NotKept,
        },
    }
}

/// The permission bits of the file at `path`, or `None` where the platform has none.
fn permission_bits(path: &Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(path)
            .ok()
            .map(|found| found.permissions().mode() & 0o777)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// What a regular file holds, or `None` where the path is not one, cannot be read, or holds more
/// than `most` bytes.
///
/// Opened by [`crate::recall::store::open_regular`], so a pipe at the path, or one put there since
/// the name was resolved, is refused and never waited on for a writer. The writer would be this
/// process, which opens a destination only after its pre-image has been read. The kind is the
/// file system's answer about the open file and no byte decides it.
fn read_regular(path: &Path, most: usize) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let file = crate::recall::store::open_regular(path).ok()?;
    let mut bytes = Vec::new();
    file.take(u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= most).then_some(bytes)
}

/// What a line left at a destination it opened, as text, up to `room` bytes.
///
/// `None` where the path names no file any more, where what is there is past the budget, or
/// where the filesystem will not say: each of those is a destination this scan cannot account
/// for, and they are one answer because no caller may tell them apart from what the file holds.
/// Bytes that are not text are decoded lossily rather than refused, since a file that is mostly
/// text with one bad byte in it is a file a credential can sit in.
pub(crate) fn left_at(resolved: &Path, room: usize) -> Option<String> {
    let found = std::fs::metadata(resolved).ok()?;
    if found.len() as usize > room {
        return None;
    }
    let bytes = read_regular(resolved, room)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The label a workspace read produces, exposed for callers that need to reason about
/// it without performing a read.
pub fn read_label() -> Label {
    Label::untrusted_private()
}

/// Why [`Workspace::peek_labelled_for_a_preview`] read nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unpreviewable {
    /// What is open is not a regular file: a pipe or a directory.
    NotAFile,
    /// The file is longer than the most a preview reads, by the size the file system gave or by
    /// what was read, which says only that it is longer.
    TooLarge(u64),
}

/// The text `source` holds, reading no more than `most` bytes of it. A source that holds more is
/// [`Unpreviewable::TooLarge`], however large it said it was. One that cannot be read or is not
/// valid UTF-8 has no text. That is the one thing asked of the bytes, as [`Workspace::peek_for_review`]
/// asks it, and the answer is text or none for a screen.
fn text_up_to(source: impl std::io::Read, most: u64) -> Result<String, Unpreviewable> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    if source
        .take(most.saturating_add(1))
        .read_to_end(&mut bytes)
        .is_err()
    {
        return Ok(String::new());
    }
    if bytes.len() as u64 > most {
        return Err(Unpreviewable::TooLarge(bytes.len() as u64));
    }
    Ok(String::from_utf8(bytes).unwrap_or_default())
}

/// What a write is compared against: the peek it already took, where there is a file to replace.
///
/// A write peeks once, with [`Workspace::peek_labelled_for_review`], and the same bytes go to the
/// credential scan, into the comparison and onto the screen. They have to be the same bytes, so
/// they are passed here rather than read a second time. Two reads of a file something else may
/// be writing can disagree, and then the diff somebody approves is of a version that never was.
///
/// Nothing there is a different answer, not a quieter one. There is no content, so there is no
/// provenance to be careful about and nothing for a taint to carry: a comparison against an
/// absent file is a comparison against the empty string, and calling that untrusted would make
/// every new file's change note read as though somebody else had written half of it. Whether
/// there is a file is `replaces`, from [`Workspace::names_a_file`], and never the peek: a peek
/// reports a file it could not decode as text the same way it reports one that is not there.
pub fn peeked_for_review(peeked: &Labelled<String>, replaces: bool) -> Labelled<String> {
    if replaces {
        peeked.clone()
    } else {
        Labelled::trusted(String::new())
    }
}

/// The sentence a removal's question shows in place of the contents of a file that is not text.
/// Here and not in `tools.rs`, where no string is looked up in a catalog.
pub(crate) fn contents_not_shown() -> String {
    format!("{}\n", bravebot_i18n::t!(write_remove_not_text))
}

/// `body` written in the line ending and byte order mark of the file it replaces, where the trust
/// map vouches for that file (WRITE-6).
///
/// Where the map does vouch for the path, the bytes go through
/// [`Policy::read_trusted_content`], the gate `edit_file` reads a file through before comparing it.
///
/// The label is asked before the gate is, for the reason `skills` gives: the gate still runs
/// whenever this proceeds, and what asking first avoids is recording a denial for a condition that
/// is ordinary and expected. A write over a file nobody vouched for is that condition, and WRITE-6
/// says it converts nothing, so a refusal there would mark the turn as one where something was
/// blocked on every such write. What ending a file uses is a fact about its bytes, and converting
/// on it would be the driver deciding from untrusted content. The body comes back as it went in,
/// and nothing here reports which case it was.
///
/// Called before the diff is built, so the text a person approves is the text that lands.
pub fn in_the_replaced_files_format<S: Sink>(
    policy: &mut Policy<'_, S>,
    tool: &str,
    pre_image: &Labelled<String>,
    body: Labelled<String>,
) -> Labelled<String> {
    if !pre_image.label().is_trusted() {
        return body;
    }
    let Ok(existing) = policy.read_trusted_content(tool, pre_image) else {
        return body;
    };
    let format = FileFormat::of(&existing);
    policy.render_in_place(tool, &body, |text| format.applied_to(text))
}

/// Whether a write would replace a file the trust map vouches for with UTF-8 where the file is
/// text in another encoding (WRITE-8).
///
/// A file nobody vouched for answers `false` without the gate being asked: what encoding it uses
/// is a fact about untrusted bytes, and refusing on it would be the driver deciding from them. The
/// answer for a vouched file goes through [`Policy::read_trusted_content`], the gate `edit_file`
/// reads a file through before it compares it.
pub fn holds_another_encoding<S: Sink>(
    policy: &mut Policy<'_, S>,
    tool: &str,
    other_encoding: &Labelled<bool>,
) -> bool {
    other_encoding.label().is_trusted()
        && policy
            .read_trusted_content(tool, other_encoding)
            .unwrap_or(false)
}

/// The two things about a file's bytes a whole-file write would otherwise lose.
///
/// Read from a file the trust map vouches for and from nowhere else.
#[derive(Clone, Copy)]
struct FileFormat {
    crlf: bool,
    bom: bool,
}

/// The mark `std::fs::read_to_string` leaves at the start of a file that carried one.
const BOM: char = '\u{feff}';

impl FileFormat {
    /// What `existing` uses, classified by [`crate::diff::LineEnding`] so the crate has one rule
    /// for what a file's terminators are rather than two. A file holding `\r\n` anywhere is CRLF,
    /// which is `Crlf` and `Mixed` together, and every other file is LF, including one with no
    /// newline in it at all.
    ///
    /// `edit_file` converts for `Crlf` alone (`crate::replace`), because it matches a passage
    /// inside the file and has to leave a mixed file's other lines as they are. A whole-file write
    /// replaces every line, so there is nothing to leave alone and a mixed file comes out
    /// consistent.
    fn of(existing: &str) -> Self {
        Self {
            crlf: matches!(
                crate::diff::LineEnding::of(existing),
                Some(crate::diff::LineEnding::Crlf | crate::diff::LineEnding::Mixed)
            ),
            bom: existing.starts_with(BOM),
        }
    }

    /// `text` in this format: every newline the file's, and the file's mark in front of it.
    ///
    /// Endings are taken to LF first, so a body that already mixes the two comes out consistent
    /// rather than half converted. A body that brought its own mark keeps it, since removing one
    /// the planner wrote would be a change to the document rather than to its format.
    fn applied_to(&self, text: String) -> String {
        let text = if self.crlf {
            text.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            text.replace("\r\n", "\n")
        };
        if self.bom && !text.starts_with(BOM) {
            format!("{BOM}{text}")
        } else {
            text
        }
    }
}

/// What the map was asked about to open a repository: the key of what its answer is read under,
/// the other names of that key, whether the lookup of the other names finished, and the other
/// names of the repository directory.
#[derive(Debug, Clone)]
struct GitRead {
    /// The key of `.git`, or of the working tree for a status.
    key: String,
    /// The other names of `key`.
    others: Vec<String>,
    /// False where the lookup of the other names could not finish, which reads as untrusted.
    complete: bool,
    /// The other names of the repository directory, which `key` is below.
    repository_names: Vec<String>,
}

/// A path inside the repository the planner called `named`, spelled the way it spelled the
/// repository, so the trust map is asked about the name it would be asked about for a read.
pub(crate) fn in_repository(named: &str, inside: &str) -> String {
    match named {
        "" | "." => inside.to_owned(),
        _ => format!("{}/{inside}", named.trim_end_matches('/')),
    }
}

/// Shorten a string to at most `limit` bytes without splitting a character, reporting whether
/// anything was dropped.
///
/// `String::truncate` panics if the index is not a character boundary, so a matching line
/// containing multi-byte text could otherwise bring down the turn. Truncating to the
/// nearest boundary at or below the limit keeps the cap a cap.
pub(crate) fn truncate_on_char_boundary(text: &mut String, limit: usize) -> bool {
    if text.len() <= limit {
        return false;
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    true
}

/// Shorten a string to at most `limit` characters, reporting whether anything was dropped.
///
/// The caller needs both answers and the walk gives them together, so asking `chars().count()`
/// first would traverse the line twice and traverse all of it: `nth` stops at the limit, which
/// is the point on a line long enough to need shortening.
fn truncate_to_chars(text: &mut String, limit: usize) -> bool {
    match text.char_indices().nth(limit) {
        Some((end, _)) => {
            text.truncate(end);
            true
        }
        None => false,
    }
}

/// Fill as much of `buffer` as the file has, since one read is not obliged to return it all.
fn read_up_to(file: &mut std::fs::File, buffer: &mut [u8]) -> std::io::Result<usize> {
    use std::io::Read;
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// A token that differs after a file is written, for comparing one look at it with the next.
///
/// Size and modification time, hashed together into hex. **Opaque on purpose.** A rendered
/// modification time is a clock, and the planner has none: it is told today's date and told not to
/// ask a program for the time, so a token it could read an hour out of is an invitation to date a
/// sample it has no way to date. Two tokens can be compared and neither can be read.
///
/// **Shape rather than content.** Nothing derived from the bytes goes into it, which is what keeps
/// it in the class of fact a byte count already belongs to: something the driver may hand a planner
/// about a file whether or not the planner may see inside it. A hash of the contents would be
/// content, and releasing content-derived bits about a file the trust map quarantines is the one
/// thing that arrangement exists to prevent.
///
/// **Not an integrity claim, and it cannot become one.** A write restoring the same bytes changes
/// the token, and a filesystem that leaves a modification time alone hides a change from it. What it
/// answers is whether this file looks written-to since the last look, which is the question a planner
/// asked to say when something changes actually has.
fn change_token(metadata: &std::fs::Metadata) -> String {
    use std::hash::{Hash, Hasher};

    let mut hasher = std::hash::DefaultHasher::new();
    metadata.len().hash(&mut hasher);
    if let Ok(modified) = metadata.modified() {
        // Both directions are hashed with the side they fell on, so a time as far before the epoch
        // as another is after it does not collide with it.
        match modified.duration_since(std::time::UNIX_EPOCH) {
            Ok(since) => (true, since.as_nanos()).hash(&mut hasher),
            Err(before) => (false, before.duration().as_nanos()).hash(&mut hasher),
        }
    }
    format!("{:016x}", hasher.finish())
}

/// What a read that may answer with a notice came back with.
#[derive(Debug)]
pub enum Reading {
    /// The window, labelled by what the file's path is, and the file's change token as plain data.
    ///
    /// The token is the one inside the page, taken from metadata before the bytes were read
    /// (READ-7). It is returned beside the page because a [`Labelled`] cannot be looked inside by
    /// the caller, and what the caller keeps is a fact about the file's shape and no part of its
    /// text.
    Page { page: Labelled<Page>, token: String },
    /// The file's change token is the one the window was last shown under, so its lines were not
    /// read for this call.
    Unchanged,
}

/// The first line and the line count a read of `offset` and `limit` comes to, as [`Workspace::page`]
/// applies them.
///
/// Two requests that come to the same window are the same window: a limit above the cap and no limit
/// at all return the same lines, and offset 0 starts where offset 1 does.
pub(crate) fn window_of(offset: usize, limit: usize) -> (usize, usize) {
    (offset.max(1), limit.clamp(1, MAX_PAGE_LINES))
}

/// Whether a page of a file in another encoding is read decoded.
#[derive(Clone, Copy)]
enum Decode {
    /// Only text that is UTF-8 as it stands. A slot is read this way, because what it holds is
    /// written back to a file or handed to a program as the file's own text.
    Exact,
    /// UTF-16 and UTF-32 with a byte order mark, and UTF-8 with a few invalid bytes, read as the
    /// text they decode to. The planner is shown a page this way.
    Allowed,
}

/// A file's bytes as the UTF-8 text they are, and the refusal where they are not.
///
/// Named as binary, or as another encoding, rather than surfacing a decoding error. "stream did
/// not contain valid UTF-8" is an implementation detail that leaves a reader unable to tell a
/// binary file from a corrupt one.
fn exact_text(raw: Vec<u8>, relative: &str) -> Result<String, WorkspaceError> {
    let refused = |is_text| {
        let path = relative.to_string();
        if is_text {
            WorkspaceError::NotUtf8 { path }
        } else {
            WorkspaceError::Binary { path }
        }
    };
    match String::from_utf8(raw) {
        Ok(text) if looks_binary(text.as_bytes()) => Err(refused(false)),
        Ok(text) => Ok(text),
        // Not UTF-8: text in another encoding, or binary. Only here is the file decoded, to say
        // which, and the decoding is thrown away.
        Err(invalid) => Err(refused(decode_text(invalid.into_bytes()).is_some())),
    }
}

/// What a walk is collecting into.
///
/// One value rather than two arguments because the cap is over the pair: a walk that filled one of
/// these has spent the other's budget too, so nothing may add to either without counting both.
struct Collected<'a> {
    /// Paths the walk reports.
    files: &'a mut Vec<String>,
    /// Directories a bounded walk did not descend into.
    stopped_at: &'a mut Vec<String>,
    /// Whether a permission rule kept anything out.
    ///
    /// Not a count, and deliberately not the names: what a caller needs is whether the result is
    /// short of the tree for a reason no query can get around, so that it does not report an empty
    /// answer as evidence about what the tree holds.
    withheld: bool,
    /// Whether a nested directory could not be opened and the walk went on without it.
    unreadable: bool,
    /// How many symbolic links the walk met and did not enter.
    ///
    /// A number and never a name, for the same reason as `unreadable`: a link's name is a name out
    /// of the tree, and what it points at is not read, so the count is all a caller can say. It
    /// is taken from the entry's file type and from nothing in a file.
    links: usize,
    /// The most files taken from any one directory, or `None` for no such cap. Set only by a
    /// depth-bounded listing (LIST-5).
    files_per_directory: Option<usize>,
    /// The most subdirectories taken from any one directory, whether the walk goes into them or
    /// stops at them, or `None` for no such cap. Set only by a depth-bounded listing (LIST-5), and
    /// a budget of its own, so the files a directory holds do not spend it.
    subdirectories_per_directory: Option<usize>,
    /// Directories the two caps above cut, each with how many of its files and how many of its
    /// subdirectories were left out, in that order. A directory is here once, however it was cut.
    partly_listed: Vec<(String, usize, usize)>,
    /// How many files the walk met that the trust map does not vouch for, which
    /// [`WalkRules::keeping_only_vouched`] sets aside instead of collecting.
    ///
    /// A number and never a name. It is not part of [`Collected::len`], so the cap is spent only on
    /// files the caller may open.
    unvouched: usize,
    /// When the walk stops, and whether it did. A listing's alone: a search's walk and a
    /// repository map's are bounded by their caps on files and bytes and have no clock (SEARCH-9).
    clock: Clock,
}

/// The time budget of a listing's walk (LIST-4).
///
/// Compared with the time and with nothing out of the tree, so what it decides is when the walk
/// stops and never which names it keeps.
struct Clock {
    /// When the walk stops, or `None` for no clock.
    deadline: Option<Instant>,
    /// Whether the walk stopped at the deadline with part of the tree not walked. A fact about the
    /// walk and never a name, released the way the cap is.
    timed_out: bool,
    /// How many more entries the walk takes before the clock reads as run out, for a test that needs
    /// part of a tree collected and the rest not, which a real budget gives only by waiting and
    /// never at the same entry twice.
    #[cfg(test)]
    entries_left: Option<usize>,
}

impl Clock {
    /// No clock: the walk is stopped by its caps alone.
    fn none() -> Self {
        Self {
            deadline: None,
            timed_out: false,
            #[cfg(test)]
            entries_left: None,
        }
    }

    /// A clock that runs out `budget` from now. A budget too large to add to the time is no budget.
    fn from_now(budget: Duration) -> Self {
        Self {
            deadline: Instant::now().checked_add(budget),
            ..Self::none()
        }
    }

    /// Whether the walk is to stop before the entry it is about to take, recording that it did.
    ///
    /// Asked before each file and each subdirectory is taken, so the walk stops at the next entry
    /// and not at the end, and only where an entry is left, so a walk that reached the end of the
    /// tree never reports a clock. A budget of nothing stops the walk before its first entry. The
    /// entries are in sorted order, a directory's files before its subdirectories, so the part
    /// walked is the head of that order and is the same part whenever the clock stops at the same
    /// entry.
    fn ran_out(&mut self) -> bool {
        if self.deadline.is_none() {
            return false;
        }
        #[cfg(test)]
        if let Some(left) = self.entries_left.as_mut() {
            if *left == 0 {
                self.timed_out = true;
            } else {
                *left -= 1;
            }
        }
        if self
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.timed_out = true;
        }
        self.timed_out
    }
}

impl Collected<'_> {
    /// How much of the cap has been spent. A file set aside as unvouched is not counted, and a
    /// directory a per-directory cap cut is one entry however much it left out.
    fn len(&self) -> usize {
        self.files.len() + self.stopped_at.len() + self.partly_listed.len()
    }
}

/// The permission rules a walk holds each entry to.
///
/// A rule is about a file (PERM-7), so an entry is covered when any name the file has is. The
/// walk reads a file's own name from the directory it is in. The others are a hard link's, from a
/// map of the files with more than one name built the first time the walk meets such a file, and
/// the file's name beneath a second path to an open tree. Neither is looked up unless a rule about
/// reading a path is in force.
struct WalkRules<'a, 'p, S: Sink> {
    policy: &'a Policy<'p, S>,
    /// Whether any rule about reading a path is in force. With none, no name covers a file, so no
    /// other name is looked up.
    #[cfg(unix)]
    any_rule: bool,
    /// What the walk looks up about the other names of its entries, once for the walk. The
    /// labelling of what the walk reported reads the same value, so a tree with hard links is
    /// walked for them once.
    #[cfg(unix)]
    names: &'a other_names::WalkNames,
    /// What the rules said of each file with more than one name, so the walk asks once per file
    /// whichever of its names it meets first.
    #[cfg(unix)]
    verdicts: std::cell::RefCell<HashMap<(u64, u64), bool>>,
    /// Set for a walk whose caller opens only files the trust map vouches for.
    vouched_only: Option<VouchedOnly<'a>>,
}

/// What a walk needs to ask the trust map about a file as a read of it is asked.
struct VouchedOnly<'a> {
    /// The directory the call typed.
    typed: &'a str,
    /// Where that directory resolved to, which the walk's paths are below.
    root: &'a Path,
    names: &'a other_names::WalkNames,
}

impl<'a, 'p, S: Sink> WalkRules<'a, 'p, S> {
    fn of(policy: &'a Policy<'p, S>, names: &'a other_names::WalkNames) -> Self {
        #[cfg(not(unix))]
        let _ = names;
        Self {
            vouched_only: None,
            policy,
            #[cfg(unix)]
            any_rule: policy.any_read_is_denied(),
            #[cfg(unix)]
            names,
            #[cfg(unix)]
            verdicts: std::cell::RefCell::default(),
        }
    }

    /// Makes the walk set aside each file the trust map does not vouch for, counting it in
    /// [`Collected::unvouched`] and leaving it out of what the walk reports and of its cap.
    ///
    /// For a caller that opens only vouched files, so the cap bounds the files it opens and what a
    /// distrusted directory holds does not decide which of the others are reached (MAP-1). `typed`
    /// is the directory the call named and `root` where it resolved to.
    fn keeping_only_vouched(
        mut self,
        typed: &'a str,
        root: &'a Path,
        names: &'a other_names::WalkNames,
    ) -> Self {
        self.vouched_only = Some(VouchedOnly { typed, root, names });
        self
    }

    /// Whether the walk is to set aside the file spelled `relative` because the trust map does not
    /// vouch for it.
    ///
    /// Asked as a read of the file is: under the name the call typed joined with the file's path
    /// below the root (TRUST-18) and under every other name it has, where a lookup that could not
    /// finish reads as unvouched (TRUST-2). Always false where the walk was not asked to keep only
    /// vouched files. Decided from the trust map and the file system's names, never from bytes.
    fn leaves_out_unvouched(&self, workspace: &Workspace, relative: &str) -> bool {
        let Some(only) = &self.vouched_only else {
            return false;
        };
        let key = workspace.key_below(only.typed, only.root, relative);
        let others = workspace.walked_other_keys(only.names, relative, &key, true);
        self.policy
            .read_is_quarantined_under_names(&key, &others.keys, others.complete)
    }

    /// Whether a rule covers reading the directory at `path`, spelled `relative`, under that name
    /// or under its name beneath a second path to an open tree.
    fn covers_directory(&self, workspace: &Workspace, path: &Path, relative: &str) -> bool {
        self.policy.read_is_denied(relative) || self.covers_under_another_tree(workspace, path)
    }

    /// Whether a rule covers reading the file at `path`, spelled `relative`, under that name or
    /// under another name of the file.
    fn covers_file(&self, workspace: &Workspace, path: &Path, relative: &str) -> bool {
        self.policy.read_is_denied(relative) || self.covers_another_name(workspace, path)
    }

    /// Whether a rule covers the file at `path` under a hard link's name, or under its name
    /// beneath a second path to an open tree.
    ///
    /// A file whose other names cannot be found, or that has a name no rule can be written about,
    /// is covered: a rule about a path may be about it, as for a call that names the file.
    #[cfg(unix)]
    fn covers_another_name(&self, workspace: &Workspace, path: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;

        if !self.any_rule {
            return false;
        }
        let Ok(found) = std::fs::symlink_metadata(path) else {
            return true;
        };
        self.covers_under_another_tree(workspace, path)
            || (found.nlink() >= 2
                && self.covers_a_hard_link(workspace, (found.dev(), found.ino())))
    }

    /// Whether a rule covers the entry at `path` under its name beneath a second path to an open
    /// tree.
    #[cfg(unix)]
    fn covers_under_another_tree(&self, workspace: &Workspace, path: &Path) -> bool {
        if !self.any_rule || !self.names.has_second_trees() {
            return false;
        }
        let identity = |directory: &Path| self.names.identity(workspace, directory);
        Workspace::any_name_denied(self.policy, workspace.same_tree_names_of(path, identity))
    }

    #[cfg(unix)]
    fn covers_a_hard_link(&self, workspace: &Workspace, identity: (u64, u64)) -> bool {
        if let Some(&verdict) = self.verdicts.borrow().get(&identity) {
            return verdict;
        }
        let verdict = match self.names.link_index(workspace) {
            Some(index) => index
                .get(&identity)
                .is_some_and(|names| names.covered_by(|name| self.policy.read_is_denied(name))),
            None => true,
        };
        self.verdicts.borrow_mut().insert(identity, verdict);
        verdict
    }

    #[cfg(not(unix))]
    fn covers_another_name(&self, _workspace: &Workspace, _path: &Path) -> bool {
        false
    }

    #[cfg(not(unix))]
    fn covers_under_another_tree(&self, _workspace: &Workspace, _path: &Path) -> bool {
        false
    }
}

/// Which files a walk reports: a glob already expanded, read from the workspace root and from the
/// directory the call named.
///
/// Both, because a caller that names a directory writes the rest of the path from there, and one
/// that names none writes it from the root. Read from the root alone, `directory: "projects"` with
/// `*/profile.json` selects nothing, and a result saying the glob matched no files sends the
/// planner to guess another glob for a tree that had the file all along.
#[derive(Clone, Copy)]
struct Wanted<'a> {
    patterns: &'a [String],
    /// The walked directory as [`Workspace::relative_display`] spells it: empty for the root.
    under: &'a str,
    /// Whether the walk skips a directory no admitted path can be beneath (LIST-3). Set by a
    /// listing alone: a search's `include` and a repository map's extensions skip no directory.
    skips_directories: bool,
}

impl Wanted<'_> {
    /// Whether a file beneath the directory `relative` could be admitted, read the two ways
    /// [`Wanted::admits`] reads a path.
    ///
    /// Decided from the patterns and the directory's name, which the walk already compares in
    /// `admits`, and it reads no file and no entry the walk had not met. `true` wherever a
    /// directory is not to be skipped, so a walk that skips nothing asks nothing of the pattern.
    fn could_hold_an_admitted_path(&self, relative: &str) -> bool {
        !self.skips_directories
            || crate::glob::could_match_beneath(self.patterns, relative)
            || relative
                .strip_prefix(self.under)
                .and_then(|rest| rest.strip_prefix('/'))
                .is_some_and(|rest| crate::glob::could_match_beneath(self.patterns, rest))
    }

    fn admits(&self, relative: &str) -> bool {
        crate::glob::matches_any(self.patterns, relative)
            || relative
                .strip_prefix(self.under)
                .and_then(|rest| rest.strip_prefix('/'))
                .is_some_and(|rest| crate::glob::matches_any(self.patterns, rest))
    }
}

impl Workspace {
    /// List files under a workspace-relative directory.
    ///
    /// The directory is routing, so content cannot choose where to look. The resulting
    /// *paths* are untrusted-private: a filename is content the user's tree supplied,
    /// and a file could be named to look like an instruction.
    /// `pattern` narrows the result to matching paths. It is routing like the directory: a
    /// filter chooses what is looked at, so untrusted text must not supply one.
    ///
    /// A path a `deny` rule covers is left out of the listing, whether the call named it or the
    /// walk reached it from a directory above it.
    #[expect(
        clippy::too_many_lines,
        reason = "one pass that resolves the call, walks, labels what the walk found and shapes the \
                  listing, in the order the trust map needs each step"
    )]
    pub fn list<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        directory: &Labelled<String>,
        pattern: Option<&Labelled<String>>,
        depth: Option<usize>,
    ) -> Result<Labelled<Listing>, WorkspaceError> {
        {
            policy.before_capability(Capability::FileRead)?;
            policy.before_action("file_list", "directory", Role::Routing, directory)?;

            let relative =
                directory
                    .clone()
                    .into_trusted()
                    .map_err(|_| WorkspaceError::Invalid {
                        path: "<untrusted>".into(),
                        reason: "the directory was not trusted",
                    })?;

            #[cfg(test)]
            self.hold_while_reading(&relative);

            let glob =
                match pattern {
                    Some(pattern) => {
                        policy.before_action("file_list", "pattern", Role::Routing, pattern)?;
                        Some(pattern.clone().into_trusted().map_err(|_| {
                            WorkspaceError::Invalid {
                                path: "<untrusted>".into(),
                                reason: "the pattern was not trusted",
                            }
                        })?)
                    }
                    None => None,
                };

            let root = self.resolve(&relative)?;

            let mut found = Vec::new();
            let mut stopped_at = Vec::new();
            // Ignored here: what a listing left out is the entry it drops below, which the count
            // answers exactly.
            let patterns = glob.as_deref().map(crate::glob::expand);
            let under = self.relative_display(&root);
            let wanted = patterns.as_deref().map(|patterns| Wanted {
                patterns,
                under: &under,
                skips_directories: true,
            });
            let walk_names = other_names::WalkNames::of(self);
            let rules = WalkRules::of(policy, &walk_names);
            let mut collected = Collected {
                files: &mut found,
                stopped_at: &mut stopped_at,
                withheld: false,
                unreadable: false,
                links: 0,
                // Only a bounded listing, whose purpose is the shape of the tree. An unbounded one
                // asked for every file, and keeps the one cap over the whole walk.
                files_per_directory: depth.map(|_| MAX_FILES_PER_DIRECTORY),
                subdirectories_per_directory: depth.map(|_| MAX_SUBDIRECTORIES_PER_DIRECTORY),
                partly_listed: Vec::new(),
                unvouched: 0,
                // The same budget as a search's, so `search.maxSeconds` applies.
                clock: self.listing_clock(),
            };
            // The name the root is reported under if the per-directory cap cuts it: `.` for the
            // workspace root, whose relative name is empty, and its relative name otherwise. Taken
            // once from the resolved directory argument, the value `under` already holds, and
            // passed into the walk, so no subdirectory's name is tested for it.
            let root_shown = if under.is_empty() {
                "."
            } else {
                under.as_str()
            };
            let _ = self.walk_filtered(
                &root,
                root_shown,
                wanted,
                depth,
                MAX_ENTRIES,
                &rules,
                &mut collected,
            )?;
            let unreadable = collected.unreadable;
            let links = collected.links;
            let timed_out = collected.clock.timed_out;
            let unanchored = self.listing_is_unanchored();
            let mut partly_listed = std::mem::take(&mut collected.partly_listed);
            found.sort();
            stopped_at.sort();
            partly_listed.sort();

            // Labelled after the walk, because which paths were visited is not known before it. A
            // listing is trusted only if every path in it is. A directory name is a name out of the
            // same tree, so it is observed with the files rather than beside them.
            //
            // Under the name the call typed, as a read of one of these files would be asked, and
            // not under the spelling the listing shows: that is where the walk landed, which a
            // link or a reach outside every open directory makes a different key from the one the
            // file was vouched under.
            //
            // A file has other names than the one it was reached by, and a read of it is asked
            // under all of them (TRUST-2), so the listing is too: it is no more trusted than a
            // read of any file in it. Looked up from the metadata of the paths the walk built,
            // outside the boundary like the walk, and it can only lower the label.
            let mut keyed = self.walked_keys(&walk_names, &relative, &root, &found, true);
            keyed.extend(self.walked_keys(&walk_names, &relative, &root, &stopped_at, false));
            let cut: Vec<String> = partly_listed.iter().map(|(n, ..)| n.clone()).collect();
            keyed.extend(self.walked_keys(&walk_names, &relative, &root, &cut, false));
            // The walk above reads directory entries and no file's bytes, and runs outside the
            // boundary so a long walk does not hold an effect out (TRUST-4). What is listed is
            // names, and the label of a name is the map's answer for its path, taken inside the
            // boundary and so under one state of the map. An effect that entered after the walk
            // has already distrusted its path, so the label can only be as trusted as the map says
            // of the path now. The event is emitted after the boundary is released.
            let measured = policy.capture_files_shared(|policy| {
                policy.measure_paths_under_names(
                    &Capability::FileRead,
                    keyed.iter().map(|(key, others)| {
                        (key.as_str(), others.keys.as_slice(), others.complete)
                    }),
                )
            })?;
            let label = policy.record_paths(Capability::FileRead, measured);

            // `walk` collects one entry past the cap so reaching it is detectable. Which entries
            // survive is down to traversal order, so a truncated listing is a sample of the tree
            // rather than its alphabetical head, hence saying so matters. The order is at least
            // the same order every time, which is the walk's doing rather than this sort's: what
            // is sorted here is what a walk kept, and sorting after a cap cannot choose what it
            // kept.
            //
            // A directory a per-directory cap cut leaves files or subdirectories out as the
            // whole-walk cap does, so the listing is reported as truncated either way (LIST-4).
            let at_the_cap = found.len() + stopped_at.len() + partly_listed.len() > MAX_ENTRIES;
            let truncated = at_the_cap || !partly_listed.is_empty();
            found.truncate(MAX_ENTRIES);
            stopped_at.truncate(MAX_ENTRIES.saturating_sub(found.len()));
            partly_listed.truncate(MAX_ENTRIES.saturating_sub(found.len() + stopped_at.len()));

            Ok(Labelled::new(
                Listing {
                    files: found,
                    directories: stopped_at,
                    truncated,
                    at_the_cap,
                    unreadable,
                    links,
                    partly_listed,
                    timed_out,
                    unanchored,
                },
                label,
            ))
        }
    }

    /// A ranked map of the declarations in the source files beneath `directory`.
    ///
    /// The directory and the budget are routing. Only a file the trust map vouches for is opened:
    /// which files those are is a question about the map, answered from the path alone, so no
    /// byte of an unvouched file is read and none can steer what is read. The map is labelled by
    /// the files it was built from, hence trusted, and the others are counted and not named.
    /// The walk sets an unvouched file aside as it meets it, so the cap on files is spent only on
    /// files the map may open and a distrusted directory cannot use it up (MAP-1).
    /// A file holding what looks like a credential contributes nothing (CRED-15), since a
    /// declaration can be a binding with the value on the same line.
    pub fn repo_map<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        directory: &Labelled<String>,
        budget: usize,
    ) -> Result<Labelled<RepoMap>, WorkspaceError> {
        // Exclusive: `before_capability` and `before_action` emit trail lines inside this
        // closure, and a shared capture must emit nothing while it is held.
        policy.capture_files(|policy, _capture| {
            policy.before_capability(Capability::FileRead)?;
            policy.before_action("repo_map", "directory", Role::Routing, directory)?;

            let relative =
                directory
                    .clone()
                    .into_trusted()
                    .map_err(|_| WorkspaceError::Invalid {
                        path: "<untrusted>".into(),
                        reason: "the directory was not trusted",
                    })?;
            let root = self.resolve(&relative)?;
            if root.is_file() {
                return Err(WorkspaceError::Invalid {
                    path: relative,
                    reason: "a repository map is made of a directory, not a file",
                });
            }

            let patterns: Vec<String> = crate::repo_map::EXTENSIONS
                .iter()
                .map(|extension| format!("*.{extension}"))
                .collect();
            let under = self.relative_display(&root);
            let wanted = Some(Wanted {
                patterns: &patterns,
                under: &under,
                skips_directories: false,
            });
            let mut paths = Vec::new();
            let mut ignored = Vec::new();
            let walk_names = other_names::WalkNames::of(self);
            let rules = WalkRules::of(policy, &walk_names).keeping_only_vouched(
                &relative,
                &root,
                &walk_names,
            );
            let mut collected = Collected {
                files: &mut paths,
                stopped_at: &mut ignored,
                withheld: false,
                unreadable: false,
                links: 0,
                files_per_directory: None,
                subdirectories_per_directory: None,
                partly_listed: Vec::new(),
                unvouched: 0,
                clock: Clock::none(),
            };
            let hit_the_cap = self.walk_filtered(
                &root,
                &under,
                wanted,
                None,
                self.search_files,
                &rules,
                &mut collected,
            )?;
            let unreadable = collected.unreadable;
            let unvouched = collected.unvouched;
            let links = collected.links;
            paths.sort();
            // A name that is not UTF-8 is spelled with replacement characters, so it can spell
            // the same as a file that really holds them. Each is opened by that spelling, which
            // reaches only the second, so a vouched spelling is read and counted once. The walk
            // counted `unvouched` for each directory entry before this, so two entries that spell
            // alike and are both unvouched are counted twice.
            paths.dedup();

            // The walk set aside every file the trust map does not vouch for, asked as a read of it
            // is: under the name a read by the typed spelling would be asked under, and not under
            // the spelling it is opened by, which is where the walk landed (TRUST-18), and under
            // every other name it has (TRUST-2). What is left is labelled the same way.
            let vouched: Vec<(String, String, OtherKeys)> = paths
                .into_iter()
                .map(|path| {
                    let key = self.key_below(&relative, &root, &path);
                    let others = self.walked_other_keys(&walk_names, &path, &key, true);
                    (path, key, others)
                })
                .collect();
            let label = policy.observe_paths_under_names(
                Capability::FileRead,
                vouched.iter().map(|(_, key, others)| {
                    (key.as_str(), others.keys.as_slice(), others.complete)
                }),
            )?;

            let mut texts: Vec<(String, String)> = Vec::new();
            let mut skipped = 0usize;
            let mut bytes = 0usize;
            let mut truncated = hit_the_cap;
            for (path, key, _) in vouched {
                let absolute = self.root.join(&path);
                #[cfg(test)]
                self.hold_while_descending(&path);
                // Opened with no link at any component, so a directory swapped for a link after
                // the walk is not followed, and the size is the open file's (TRUST-10).
                let opened = bravebot_sandbox::beneath::open_file(&absolute);
                let size = opened.as_ref().map_or(usize::MAX, |(_, meta)| {
                    usize::try_from(meta.len()).unwrap_or(usize::MAX)
                });
                if size > MAX_MAP_FILE_BYTES {
                    skipped += 1;
                    continue;
                }
                if bytes + size > MAX_MAP_BYTES {
                    truncated = true;
                    break;
                }
                let Ok((mut file, _)) = opened else {
                    skipped += 1;
                    continue;
                };
                let mut text = String::new();
                if std::io::Read::read_to_string(&mut file, &mut text).is_err() {
                    skipped += 1;
                    continue;
                }
                bytes += text.len();
                let held = Labelled::new(text, policy.label_in_force(&key));
                if !policy.scan_a_read("repo_map", &path, 1, &held).is_empty() {
                    skipped += 1;
                    continue;
                }
                let Ok(text) = policy.read_trusted_content("repo_map", &held) else {
                    skipped += 1;
                    continue;
                };
                texts.push((path, text));
            }

            let sources: Vec<crate::repo_map::Source<'_>> = texts
                .iter()
                .map(|(path, text)| crate::repo_map::Source { path, text })
                .collect();
            let built = crate::repo_map::build(&sources, budget);

            Ok(Labelled::new(
                RepoMap {
                    body: built.body,
                    found: built.found,
                    shown: built.shown,
                    files: texts.len(),
                    unvouched,
                    skipped,
                    truncated,
                    unreadable,
                    links,
                },
                label,
            ))
        })
    }

    /// Find lines matching any of `patterns` in files beneath `directory`.
    ///
    /// The patterns and directory are routing; the matches are untrusted-private, exactly like a
    /// file read.
    ///
    /// A file a `deny` rule covers is never opened, whether the call named it or the walk reached
    /// it from a directory above it. Searching a tree is reading it.
    ///
    /// More than one pattern because the alternative is more than one call. A search is a
    /// round trip, and a round trip is the expensive part of a turn: the tool itself returns
    /// in milliseconds while the model it answers takes seconds to ask again. Looking for
    /// three spellings of the same identifier is one question, and it should cost one answer.
    ///
    /// Every pattern is a regular expression, and a line matching any of them matches. The engine
    /// in [`crate::regex`] simulates an NFA rather than backtracking, so the property alternation
    /// was chosen to keep is kept anyway: the work is proportional to the input times the pattern,
    /// and nothing arriving through a turn can make a search expensive.
    ///
    /// `offset` is the 1-based match to start from, so a caller can ask for what the match cap
    /// left behind. The walk is repeated rather than resumed: a search holds no state between
    /// calls, and the order it visits files in is fixed, so counting to the offset again reaches
    /// the same place. Reading every file a second time is what that costs, against a cursor that
    /// would have to survive between turns and still mean something after the tree changed
    /// underneath it.
    pub fn grep<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        patterns: &[Labelled<String>],
        directory: &Labelled<String>,
        include: Option<&Labelled<String>>,
        case_sensitive: bool,
        offset: usize,
    ) -> Result<Labelled<Matches>, WorkspaceError> {
        self.grep_around(
            policy,
            patterns,
            directory,
            include,
            case_sensitive,
            offset,
            0,
        )
    }

    /// [`grep`](Self::grep) that also returns `context` lines on each side of every match, at most
    /// [`MAX_SEARCH_CONTEXT`].
    ///
    /// The lines come from the file the walk already read, so they carry the label the matches do
    /// and nothing is opened or decided for them. They are not matches: they count toward neither
    /// the match cap nor the offset, and a cap of their own bounds how many are returned.
    #[expect(
        clippy::too_many_arguments,
        reason = "grep's arguments plus the context line count, which grep passes as 0"
    )]
    pub fn grep_around<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        patterns: &[Labelled<String>],
        directory: &Labelled<String>,
        include: Option<&Labelled<String>>,
        case_sensitive: bool,
        offset: usize,
        context: usize,
    ) -> Result<Labelled<Matches>, WorkspaceError> {
        self.grep_shaped(
            policy,
            patterns,
            directory,
            include,
            case_sensitive,
            offset,
            context,
            SearchOutput::Lines,
        )
    }

    /// [`grep_around`](Self::grep_around) returning the shape `output` asks for.
    ///
    /// A `files` or `count` result comes from the same walk and match loop, so it carries the same
    /// label and the paths and counts are computed from the contents without the driver branching
    /// on them. The file cap and the time cap apply as they do to lines. The match cap, the offset
    /// and context do not: no line is returned, so a count totals every match the walk read, and a
    /// walk that stopped short says so through `unvisited` and `timed_out` as a lower bound.
    #[expect(
        clippy::too_many_arguments,
        reason = "grep_around's arguments plus the output shape, which grep_around passes as lines"
    )]
    pub fn grep_shaped<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        patterns: &[Labelled<String>],
        directory: &Labelled<String>,
        include: Option<&Labelled<String>>,
        case_sensitive: bool,
        offset: usize,
        context: usize,
        output: SearchOutput,
    ) -> Result<Labelled<Matches>, WorkspaceError> {
        let context = if output.summarises() {
            0
        } else {
            context.min(MAX_SEARCH_CONTEXT)
        };
        let offset = if output.summarises() { 1 } else { offset };
        {
            policy.before_capability(Capability::FileRead)?;
            for pattern in patterns {
                policy.before_action("file_grep", "pattern", Role::Routing, pattern)?;
            }
            policy.before_action("file_grep", "directory", Role::Routing, directory)?;

            let relative =
                directory
                    .clone()
                    .into_trusted()
                    .map_err(|_| WorkspaceError::Invalid {
                        path: "<untrusted>".into(),
                        reason: "the directory was not trusted",
                    })?;

            #[cfg(test)]
            self.hold_while_reading(&relative);

            if patterns.is_empty() {
                return Err(WorkspaceError::Invalid {
                    path: relative,
                    reason: "no search pattern was given",
                });
            }

            // Compiled once for the whole walk rather than per line, and before any file is opened so
            // that an unusable pattern is reported as itself instead of as an empty result.
            //
            // Case is folded by the engine rather than by lowercasing the pattern, which would turn
            // `\D`, `\W` and `\S` into the classes they negate and invert what was asked for.
            let mut expressions = Vec::with_capacity(patterns.len());
            for pattern in patterns {
                let needle =
                    pattern
                        .clone()
                        .into_trusted()
                        .map_err(|_| WorkspaceError::Invalid {
                            path: "<untrusted>".into(),
                            reason: "the pattern was not trusted",
                        })?;
                if needle.is_empty() {
                    return Err(WorkspaceError::Invalid {
                        path: relative,
                        reason: "the search pattern was empty",
                    });
                }
                let compiled = if case_sensitive {
                    crate::regex::Regex::compile(&needle)
                } else {
                    crate::regex::Regex::compile_folded(&needle)
                };
                expressions.push(compiled.map_err(|e| WorkspaceError::Pattern {
                    detail: e.to_string(),
                })?);
            }

            // Which files are searched is routing, exactly like the directory.
            let glob =
                match include {
                    Some(include) => {
                        policy.before_action("file_grep", "include", Role::Routing, include)?;
                        Some(include.clone().into_trusted().map_err(|_| {
                            WorkspaceError::Invalid {
                                path: "<untrusted>".into(),
                                reason: "the include pattern was not trusted",
                            }
                        })?)
                    }
                    None => None,
                };

            let root = self.resolve(&relative)?;
            // Whether the call named one file, from the metadata of the path the routing gate
            // vouched for. The rows of such a result are printed under one line naming the file
            // (SEARCH-10), so the size counts that line once and no row's path.
            let one_file = root.is_file();

            let walk_names = other_names::WalkNames::of(self);
            let mut paths = Vec::new();
            let (unvisited, withheld, links) = if one_file {
                // A file named as the target is the whole walk. `resolve` has already confined it
                // to the workspace, and `include` selects among files a walk reaches, so it is not
                // consulted for the one file the call named. A rule covers it as it covers a read
                // of it by name.
                let denied = self.rule_denies_reading(policy, &relative);
                if !denied {
                    paths.push(self.relative_display(&root));
                }
                (false, denied, 0)
            } else {
                // Whether every file was reached, which the count cannot answer: a tree of exactly
                // the cap fills `paths` without a single file being left out.
                let mut ignored = Vec::new();
                // Expanded once for the whole walk, not once per path.
                let expanded = glob.as_deref().map(crate::glob::expand);
                let under = self.relative_display(&root);
                let wanted = expanded.as_deref().map(|patterns| Wanted {
                    patterns,
                    under: &under,
                    skips_directories: false,
                });
                let rules = WalkRules::of(policy, &walk_names);
                let mut collected = Collected {
                    files: &mut paths,
                    stopped_at: &mut ignored,
                    withheld: false,
                    unreadable: false,
                    links: 0,
                    files_per_directory: None,
                    subdirectories_per_directory: None,
                    partly_listed: Vec::new(),
                    unvouched: 0,
                    clock: Clock::none(),
                };
                let unvisited = self.walk_filtered(
                    &root,
                    &under,
                    wanted,
                    None,
                    self.search_files,
                    &rules,
                    &mut collected,
                )?;
                (unvisited, collected.withheld, collected.links)
            };
            paths.sort();
            let considered = paths.len();

            // Trusted only if every file the search reads is trusted. Each file is asked about
            // under the name the call typed, as a read of it would be, and not under the
            // spelling the result shows (TRUST-18), and under every other name it has, as a read
            // of it is (TRUST-2).
            let keyed = self.walked_keys(&walk_names, &relative, &root, &paths, true);
            // The walk above names files and reads none, so it runs outside the boundary and a
            // long one does not hold an effect out (TRUST-4). The boundary is taken once per file
            // below, around that file's bytes and the map's answer for its path together. The
            // result's label is the meet of those answers, so it is no more trusted than any file
            // was when its bytes were taken. Files the loop never reached were not read and are
            // asked about after it, as the whole set was before.
            let mut observed = policy.measure_paths(&Capability::FileRead, [])?;
            let mut reached = keyed.len();

            // Collected one past the cap for the same reason as `walk`: reaching the limit has
            // to be distinguishable from happening to have exactly that many matches.
            let mut matches = Vec::new();
            let mut around = Vec::new();
            let mut tallies: Vec<FileTally> = Vec::new();
            let mut tallies_truncated = false;
            let mut context_truncated = false;
            let mut searched = 0usize;
            let mut timed_out = false;
            // Counted rather than collected until the offset is reached, so asking for a later page
            // costs the reading again but never the earlier pages' memory.
            let skip = offset.saturating_sub(1);
            let mut matched = 0usize;
            let started = Instant::now();
            for (index, path) in paths.iter().enumerate() {
                if matches.len() > MAX_MATCHES {
                    reached = index;
                    break;
                }
                // Checked per file rather than per line: the clock is here to bound a walk over a
                // large tree, and a single file cannot be large enough to matter beside that.
                //
                // Not before `search_floor` files have been tried (SEARCH-3): the clock counts
                // seconds, and a busy machine turns them into fewer files. `index` is the position
                // in the walk's sorted list of paths, so what a file holds does not move the stop.
                if index >= self.search_floor && started.elapsed() >= self.search_time {
                    timed_out = true;
                    reached = index;
                    break;
                }
                let absolute = self.root.join(path);
                #[cfg(test)]
                self.hold_while_descending(path);
                let (looked, read) = policy.capture_files_shared(|policy| {
                    let (key, others) = &keyed[index];
                    (
                        policy.measure_paths_under_names(
                            &Capability::FileRead,
                            [(key.as_str(), others.keys.as_slice(), others.complete)],
                        ),
                        // Opened with no link at any component, so a directory swapped for a link
                        // after the walk is not followed (TRUST-10).
                        bravebot_sandbox::beneath::open_file(&absolute).and_then(
                            |(mut file, _)| {
                                let mut text = String::new();
                                std::io::Read::read_to_string(&mut file, &mut text).map(|_| text)
                            },
                        ),
                    )
                });
                observed = observed.with(looked?);
                // Unreadable or non-UTF8 files are skipped rather than failing the search:
                // a binary in the tree should not make grep unusable.
                let Ok(contents) = read else {
                    continue;
                };
                searched += 1;
                let first_in_file = matches.len();
                let mut hit_lines = Vec::new();
                let mut in_file = 0usize;
                for (index, line) in contents.lines().enumerate() {
                    if matches.len() > MAX_MATCHES {
                        break;
                    }
                    if expressions.iter().any(|pattern| pattern.matches(line)) {
                        matched += 1;
                        if output.summarises() {
                            in_file += 1;
                            // Which files hold a match is the whole answer, so the rest of one is
                            // not read for a count nobody asked for.
                            if output == SearchOutput::Files {
                                break;
                            }
                            continue;
                        }
                        if matched <= skip {
                            continue;
                        }
                        let mut text = line.to_string();
                        let cut = truncate_on_char_boundary(&mut text, MAX_MATCH_LINE);
                        matches.push(Match {
                            path: path.clone(),
                            line: index + 1,
                            text,
                            cut,
                        });
                        hit_lines.push(index);
                    }
                }
                if in_file > 0 {
                    if tallies.len() >= MAX_TALLIED_FILES {
                        tallies_truncated = true;
                    } else {
                        tallies.push(FileTally {
                            path: path.clone(),
                            lines: in_file,
                        });
                    }
                }
                if context > 0 && !hit_lines.is_empty() && !context_truncated {
                    // The match collected one past the cap only detects the cap, so no lines are
                    // kept for it.
                    if first_in_file + hit_lines.len() > MAX_MATCHES {
                        hit_lines.truncate(MAX_MATCHES - first_in_file);
                    }
                    let lines: Vec<&str> = contents.lines().collect();
                    let mut wanted = std::collections::BTreeSet::new();
                    for &hit in &hit_lines {
                        let from = hit.saturating_sub(context);
                        let to = (hit + context).min(lines.len() - 1);
                        wanted.extend(from..=to);
                    }
                    for hit in &hit_lines {
                        wanted.remove(hit);
                    }
                    for index in wanted {
                        if around.len() >= MAX_CONTEXT_LINES {
                            context_truncated = true;
                            break;
                        }
                        let mut text = lines[index].to_string();
                        let cut = truncate_on_char_boundary(&mut text, MAX_MATCH_LINE);
                        around.push(ContextLine {
                            path: path.clone(),
                            line: index + 1,
                            text,
                            cut,
                        });
                    }
                }
            }

            let at_the_match_cap = matches.len() > MAX_MATCHES;
            matches.truncate(MAX_MATCHES);
            if at_the_match_cap {
                // The match collected one past the cap is what detects the cap rather than part of the
                // answer, so it is no part of the tally either: what was counted is what was returned
                // plus what an offset passed over.
                matched -= 1;
            }
            // The caps above bound how many lines come back and not how long they are together, so
            // the result is cut to a size of its own last. A match it drops is left behind exactly
            // as one past the match cap is: it leaves the tally, and `first_match` plus what was
            // returned is the offset that asks for it.
            let returned = matches.len();
            let (size_truncated, matches_dropped) =
                keep_within_budget(&mut matches, &mut around, one_file);
            matched -= returned - matches.len();
            let truncated = at_the_match_cap || matches_dropped;

            // No bytes of these were taken, so there is no pairing of bytes and label for a
            // boundary to keep (TRUST-4), and none is held while the event is emitted.
            let unread = policy.measure_paths_under_names(
                &Capability::FileRead,
                keyed[reached..]
                    .iter()
                    .map(|(key, others)| (key.as_str(), others.keys.as_slice(), others.complete)),
            )?;
            let label = policy.record_paths(Capability::FileRead, observed.with(unread));
            Ok(Labelled::new(
                Matches {
                    matches,
                    context: around,
                    context_truncated,
                    output,
                    tallies,
                    tallies_truncated,
                    truncated,
                    size_truncated,
                    unvisited,
                    timed_out,
                    considered,
                    searched,
                    withheld,
                    first_match: skip + 1,
                    matched,
                    links,
                    of_one_file: one_file,
                },
                label,
            ))
        }
    }

    /// The name the trust map holds `.git` under, for the repository the planner called `named`.
    pub fn git_dir_key(&self, named: &str) -> String {
        self.trust_key(&in_repository(named, ".git"))
    }

    /// Answer a question about the history of the repository at `repository`, from the files under
    /// its `.git` and without starting git.
    ///
    /// Every argument is routing, as a search's are. Whether the repository is opened at all rests
    /// on the name the planner wrote and the rules, and is decided before any file in it is read:
    /// the map has to trust `.git` and everything beneath it, and no deny rule may cover a file
    /// there. Following history means following ids the files hold, so doing it over bytes nobody
    /// vouched for would be the driver branching on them, and a repository whose files are only
    /// partly readable has no history this could show without reading the rest.
    ///
    /// The answer is labelled by the whole of `.git` and by each working-tree path it showed, so a
    /// blob that committed a file the map distrusts comes back as untrusted as that file.
    pub fn read_git<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        question: &GitQuestion<'_>,
    ) -> Result<Labelled<crate::git::Answer>, WorkspaceError> {
        let GitQuestion {
            repository,
            revision,
            path,
            pattern,
            query,
            count,
            skip,
            messages,
            offset,
            limit,
            since,
            until,
            beside,
        } = *question;
        // Exclusive: `before_capability` and `before_action` emit trail lines inside this
        // closure, and a shared capture must emit nothing while it is held.
        policy.capture_files(|policy, _capture| {
            policy.before_capability(Capability::FileRead)?;
            policy.before_action("read_git", "repository", Role::Routing, repository)?;
            let trusted = |field: &'static str, value: &Labelled<String>| {
                value
                    .clone()
                    .into_trusted()
                    .map_err(|_| WorkspaceError::Invalid {
                        path: "<untrusted>".into(),
                        reason: match field {
                            "revision" => "the revision was not trusted",
                            "path" => "the path was not trusted",
                            "pattern" => "the pattern was not trusted",
                            _ => "the repository was not trusted",
                        },
                    })
            };
            let named = trusted("repository", repository)?;
            let revision = match revision {
                Some(revision) => {
                    policy.before_action("read_git", "revision", Role::Routing, revision)?;
                    Some(trusted("revision", revision)?)
                }
                None => None,
            };
            let path = match path {
                Some(path) => {
                    policy.before_action("read_git", "path", Role::Routing, path)?;
                    Some(trusted("path", path)?)
                }
                None => None,
            };
            // Compiled before anything under `.git` is opened, so an unusable pattern is reported
            // as itself rather than as a search that found nothing.
            let pattern = match pattern {
                Some(pattern) => {
                    policy.before_action("read_git", "pattern", Role::Routing, pattern)?;
                    let needle = trusted("pattern", pattern)?;
                    if needle.is_empty() {
                        return Err(WorkspaceError::Invalid {
                            path: named.clone(),
                            reason: "the search pattern was empty",
                        });
                    }
                    Some(crate::regex::Regex::compile(&needle).map_err(|e| {
                        WorkspaceError::Pattern {
                            detail: e.to_string(),
                        }
                    })?)
                }
                None => None,
            };
            let declined = |declined| WorkspaceError::Git {
                path: named.clone(),
                declined,
            };

            let root = self.resolve(&named)?;
            let deadline = Instant::now() + self.search_time;
            let (opened, read) = self
                .open_for_git(policy, &named, &root, query, deadline)
                .map_err(declined)?;
            let request = crate::git::Request {
                query,
                revision: revision.as_deref(),
                path: path.as_deref(),
                count,
                skip,
                messages,
                offset,
                limit,
                pattern: pattern.as_ref(),
                since,
                until,
                every_untracked: false,
                beside,
                deadline,
            };
            let withheld = |inside: &str| self.denies_in_repository(policy, &named, inside);
            let answer = opened.answer(&request, &withheld).map_err(declined)?;
            let checkouts: Vec<String> = self.kept.checkouts.lock().map_or_else(
                |_| Vec::new(),
                |listed| {
                    listed
                        .iter()
                        .map(|root| self.trust_key(&root.to_string_lossy()))
                        .collect()
                },
            );
            let label =
                self.observe_git_answer(policy, &named, &read, &answer.shown, &checkouts)?;
            Ok(Labelled::new(answer, label))
        })
    }

    /// Open the repository the planner called `named`, whose root is `root`, for `query`, with the
    /// key its answer is read under.
    ///
    /// Everything that can decline a repository is here, in the order that keeps a repository
    /// nobody vouched for from being decoded: the map and the rules are asked of the name alone,
    /// then the directory listings are held against the rules, and only then is a file under `.git`
    /// read (GIT-2). [`Workspace::read_git`] and [`Workspace::read_git_opens`] both go through it,
    /// so what one opens the other does.
    fn open_for_git<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        named: &str,
        root: &Path,
        query: crate::git::Query,
        deadline: Instant,
    ) -> Result<(crate::git::Repository, GitRead), crate::git::Declined> {
        // A question about a checkout's own repository is answered from the common directory and
        // the entry the driver recorded, and the checkout's `.git` is never read (CHECKOUT-12).
        let routed = self.checkout.as_deref().filter(|_| root == self.root);
        let git = match routed {
            Some(checkout) => checkout.source.trusted_git_dir_at(policy, ".", true)?,
            None => self.trusted_git_dir(policy, named)?,
        };
        // Status compares every file in the working tree, so all of it is its read set, asked about
        // under every name the directory has (TRUST-4).
        let read_set = if query == crate::git::Query::Status {
            let tree_key = self.trust_key(named);
            let tree_names = &git.repository_names;
            if !policy.trusts_beneath_under_names(&tree_key, tree_names, git.complete) {
                return Err(crate::git::Declined::UntrustedTree);
            }
            GitRead {
                key: tree_key,
                others: git.repository_names.clone(),
                ..git
            }
        } else {
            git
        };
        let opened = match routed {
            Some(checkout) => {
                let entry = checkout.entry();
                checkout.source.surveyed_linked(
                    policy,
                    &checkout.made.git_dir,
                    &entry,
                    query,
                    deadline,
                )?;
                crate::git::Repository::open_linked(&checkout.made.git_dir, &entry, root)?
            }
            None => {
                self.surveyed(policy, named, root, query, deadline)?;
                crate::git::Repository::open(&root.join(".git"))?
            }
        };
        Ok((opened, read_set))
    }

    /// Whether `read_git` would open the repository git finds from `directory`, the nearest
    /// directory at or above it that holds a `.git` and is inside an opened directory, for a
    /// question about its history. A result sealed from the planner names the tool only where
    /// this holds.
    ///
    /// A `.git` that is a file (a linked worktree or a submodule), a repository the map does not
    /// trust and one a rule covers are each declined as `read_git` declines them, while a
    /// delegate's checkout, whose `.git` is also a file, is opened as it is there (CHECKOUT-12).
    /// Nothing under `.git` is read until the map has vouched for all of it, as for a question.
    /// The checks a tool call makes on the name it was given, beyond the opener, are not made.
    ///
    /// A repository `read_git` cannot be asked for by its name is declined: one whose name is not
    /// text, and one under a directory named `~`, which the tool reads as the home directory.
    pub fn read_git_opens<S: Sink>(&self, policy: &Policy<'_, S>, directory: &Path) -> bool {
        let Ok(directory) = directory.canonicalize() else {
            return false;
        };
        let added = self.added_directories();
        let Some(bound) = std::iter::once(self.root.as_path())
            .chain(added.iter().map(PathBuf::as_path))
            .find(|opened| directory.starts_with(opened))
        else {
            return false;
        };
        let mut holder = None;
        for above in directory.ancestors() {
            if !above.starts_with(bound) {
                break;
            }
            match above.join(".git").symlink_metadata() {
                Ok(_) => {
                    holder = Some(above);
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return false,
            }
        }
        let Some(holder) = holder.filter(|holder| holder.to_str().is_some()) else {
            return false;
        };
        let named = match self.relative_display(holder) {
            named if named.is_empty() => ".".to_owned(),
            named => named,
        };
        if named == "~" || named.starts_with("~/") {
            return false;
        }
        let Ok(root) = self.resolve(&named) else {
            return false;
        };
        let deadline = Instant::now() + self.search_time;
        self.open_for_git(policy, &named, &root, crate::git::Query::Log, deadline)
            .is_ok()
    }

    /// Whether a `deny` rule covers reading `inside` the repository the planner called `named`,
    /// under the name it was typed with or the file that name lands on (PERM-7), so a repository
    /// reached through a symbolic link is judged as the one it is.
    fn denies_in_repository<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        named: &str,
        inside: &str,
    ) -> bool {
        let spelled = in_repository(named, inside);
        policy.read_is_denied(&self.trust_key(&spelled))
            || self.rule_denies_reading(policy, &spelled)
            || self.names_a_store(&spelled)
    }

    /// Whether `spelled`, a name relative to the root or absolute, is in the person's fact, rule or
    /// record stores, is their home rules file, or is in the session records (RECALL-8). For git, which
    /// reads a file's contents from its object store and never through the file tools, so a
    /// repository tracking `~/.bravebot` would otherwise show what the file tools refuse. The file
    /// need not exist on disk, so a name whose destination cannot be found is tested as spelled.
    fn names_a_store(&self, spelled: &str) -> bool {
        let path = self.root.join(spelled);
        self.in_the_stores(&path)
            || destination(&path).is_some_and(|lands| self.in_the_stores(&lands))
    }

    /// The trust map's name for `.git` in the repository the planner called `named`, where the map
    /// trusts all of it under every name the repository directory has and no deny rule covers it,
    /// decided before anything there is listed.
    fn trusted_git_dir<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        named: &str,
    ) -> Result<GitRead, crate::git::Declined> {
        self.trusted_git_dir_at(policy, named, false)
    }

    /// [`Workspace::trusted_git_dir`], with the key spelled as the full path to `.git` where
    /// `absolute`, for a question asked through a delegate's policy that reads a relative name
    /// under its checkout. This workspace is the person's, so a relative key would be asked
    /// about `<checkout>/.git`, where the rules are a copy made when the checkout was, and the
    /// person's `.git` as the live map holds it would never be consulted (CHECKOUT-12).
    fn trusted_git_dir_at<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        named: &str,
        absolute: bool,
    ) -> Result<GitRead, crate::git::Declined> {
        // The other names of the repository directory are those the file tools ask under
        // (TRUST-4). A delegate's checkout is asked under its absolute key alone: its names are
        // spelled relative to this workspace's root, which the delegate's policy would read under
        // its own (CHECKOUT-12).
        let other = match absolute {
            true => OtherKeys {
                keys: Vec::new(),
                complete: true,
            },
            false => self.other_trust_keys(named),
        };
        let git_key = match absolute {
            true => {
                let resolved = self.root.join(in_repository(named, ".git"));
                // The map is keyed by text, and a lossy rendering would let two roots share a key.
                let Some(text) = resolved.to_str() else {
                    return Err(crate::git::Declined::Untrusted);
                };
                to_key(text, BACKSLASH_SEPARATES).into_owned()
            }
            false => self.git_dir_key(named),
        };
        let git_others: Vec<String> = other
            .keys
            .iter()
            .map(|name| in_repository(name, ".git"))
            .collect();
        if !policy.trusts_beneath_under_names(&git_key, &git_others, other.complete) {
            return Err(crate::git::Declined::Untrusted);
        }
        if policy.read_is_denied(&git_key)
            || self.rule_denies_reading(policy, &in_repository(named, ".git"))
        {
            return Err(crate::git::Declined::Fenced);
        }
        Ok(GitRead {
            key: git_key,
            others: git_others,
            complete: other.complete,
            repository_names: other.keys,
        })
    }

    /// Label an answer of `read_git` from the repository it came out of and the paths it showed,
    /// each asked under every name it has (TRUST-4). `named` is how the planner spelled the
    /// repository, `read` what [`Workspace::open_for_git`] asked the map about, `shown` the
    /// working-tree paths the answer named, and `checkouts` the roots of the session's delegate
    /// checkouts, whose copy of each path is asked as well.
    ///
    /// The other names are found from the file system's names and metadata and never from a file's
    /// bytes, and can only add questions to the map, so the label is no better than the map says of
    /// any of them. A name whose lookup did not finish reads as untrusted.
    fn observe_git_answer<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        named: &str,
        read: &GitRead,
        shown: &[String],
        checkouts: &[String],
    ) -> Result<Label, bravebot_core::policy::Denial> {
        let names = other_names::WalkNames::of(self);
        let mut keyed: Vec<(String, OtherKeys)> = shown
            .iter()
            .map(|inside| {
                let spelled = in_repository(named, inside);
                let others = self.other_trust_keys_with(&names, &spelled);
                (self.trust_key(&spelled), others)
            })
            .collect();
        for root in checkouts {
            keyed.extend(shown.iter().map(|inside| {
                let copy = format!("{root}/{}", inside.trim_start_matches('/'));
                (
                    copy,
                    OtherKeys {
                        keys: Vec::new(),
                        complete: true,
                    },
                )
            }));
        }
        policy.observe_repository_under_names(
            Capability::FileRead,
            (&read.key, &read.others, read.complete),
            keyed
                .iter()
                .map(|(key, others)| (key.as_str(), others.keys.as_slice(), others.complete)),
        )
    }

    /// Refuse the repository at `root`, which the planner called `named`, unless `query` could
    /// read every file [`crate::git::survey`] lists under its `.git` with no deny rule covering
    /// one.
    fn surveyed<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        named: &str,
        root: &Path,
        query: crate::git::Query,
        deadline: Instant,
    ) -> Result<(), crate::git::Declined> {
        let files = crate::git::survey(&root.join(".git"), query, deadline)?;
        let fenced = files.iter().any(|file| {
            let below = file.strip_prefix(root).unwrap_or(file);
            let below =
                bravebot_core::spelling::to_slash(&below.to_string_lossy(), BACKSLASH_SEPARATES)
                    .into_owned();
            self.denies_in_repository(policy, named, &below)
        });
        if fenced {
            return Err(crate::git::Declined::Fenced);
        }
        Ok(())
    }

    /// Refuse the checkout whose repository's common directory is `common` and whose recorded entry
    /// is `entry`, unless `query` could read every file [`crate::git::survey_linked`] lists with no
    /// deny rule covering one. Called on the workspace the checkout was made from, since the files
    /// are in its `.git` (CHECKOUT-12).
    fn surveyed_linked<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        common: &Path,
        entry: &Path,
        query: crate::git::Query,
        deadline: Instant,
    ) -> Result<(), crate::git::Declined> {
        let files = crate::git::survey_linked(common, entry, query, deadline)?;
        let fenced = files.iter().any(|file| {
            let below = file.strip_prefix(&self.root).unwrap_or(file);
            let below =
                bravebot_core::spelling::to_slash(&below.to_string_lossy(), BACKSLASH_SEPARATES)
                    .into_owned();
            self.denies_in_repository(policy, ".", &below)
        });
        if fenced {
            return Err(crate::git::Declined::Fenced);
        }
        Ok(())
    }

    /// Make a checkout of the repository at the workspace's root at `target`, registered in its
    /// `.git` as `worktrees/<id>` ([CHECKOUT-4], [CHECKOUT-5]).
    ///
    /// Refused unless `read_git` would open the repository: the map has to trust `.git` and
    /// everything beneath it, and no deny rule may cover a file there that a status reads, which
    /// includes `info/attributes`. A path in the tree a deny rule covers is not written, and the
    /// answer lists it. A `.gitattributes` file the map does not trust refuses the checkout unread,
    /// since its contents are labelled by its own path's rule.
    ///
    /// [CHECKOUT-4]: ../../../docs/specs/checkouts.md#CHECKOUT-4
    /// [CHECKOUT-5]: ../../../docs/specs/checkouts.md#CHECKOUT-5
    pub fn make_checkout<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        target: &Path,
        id: &str,
        bound: crate::git::checkout::Bound,
    ) -> Result<crate::git::checkout::Made, WorkspaceError> {
        use crate::git::Declined;
        let named = ".";
        let refused = |refused| WorkspaceError::Checkout {
            path: named.to_owned(),
            refused,
        };
        let declined = |declined: Declined| refused(declined.into());
        self.trusted_git_dir(policy, named).map_err(declined)?;
        let deadline = Instant::now() + self.search_time;
        self.surveyed(
            policy,
            named,
            &self.root,
            crate::git::Query::Status,
            deadline,
        )
        .map_err(declined)?;
        let git_dir = self.root.join(".git");
        let withheld = |inside: &str| {
            let spelled = in_repository(named, inside);
            policy.read_is_denied(&self.trust_key(&spelled)) || self.names_a_store(&spelled)
        };
        // Asked under every name the path has, as a path an answer of `read_git` showed is
        // (GIT-3, TRUST-4): the answer chooses whether a `.gitattributes` file is read and which
        // sentence a refusal is, and a file the map distrusts only under another name would
        // otherwise be read as trusted. The hard-link walk is made once for the whole tree.
        let names = other_names::WalkNames::of(self);
        let trusted = |inside: &str| {
            let spelled = in_repository(named, inside);
            let others = self.other_trust_keys_with(&names, &spelled);
            !policy.read_is_quarantined_under_names(
                &self.trust_key(&spelled),
                &others.keys,
                others.complete,
            )
        };
        crate::git::checkout::make(&git_dir, target, id, &withheld, &trusted, bound)
            .map_err(refused)
    }

    /// The paths a status over the session's checkout `id` lists (CHECKOUT-13).
    ///
    /// The same terms as `read_git`'s status in a checkout (GIT-11, CHECKOUT-12): the map has to
    /// trust the whole checkout and all of `.git`, no deny rule may cover a file the status reads,
    /// and nothing is read at `<checkout>/.git`. What comes back is a list of names the status
    /// printed, which a planner could be shown on the same terms, and nothing compares any file's
    /// bytes here.
    pub fn checkout_status<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        id: &str,
    ) -> Result<crate::git::Listing, crate::git::Declined> {
        let mut listing = self.checkout_listing(policy, id, false)?;
        // A removal also has to be a file the commit the checkout was made at holds, which the
        // comparison with its `HEAD` and index cannot say (CHECKOUT-14).
        if !listing.removed.is_empty() {
            let since = self.checkout_listing(policy, id, true)?;
            listing.removed.retain(|path| since.removed.contains(path));
            listing.complete &= since.complete;
        }
        Ok(listing)
    }

    /// [`Workspace::checkout_status`] compared with the commit the checkout was made at rather
    /// than the one its `HEAD` names now, which a program that commits there moves (TRACE-14).
    pub(crate) fn checkout_status_since_made<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        id: &str,
    ) -> Result<crate::git::Listing, crate::git::Declined> {
        self.checkout_listing(policy, id, true)
    }

    fn checkout_listing<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        id: &str,
        since_made: bool,
    ) -> Result<crate::git::Listing, crate::git::Declined> {
        use crate::git::Declined;
        let made = self.session_checkout(id).ok_or(Declined::NoRepository)?;
        let root = made.path.to_string_lossy().into_owned();
        let tree_key = self.trust_key(&root);
        // Exclusive: `observe_repository` emits the observation and a trail line inside this
        // closure, and a shared capture must emit nothing while it is held.
        policy.capture_files(|policy, _capture| {
            let git = self.trusted_git_dir(policy, ".")?;
            if !policy.trusts_beneath(&tree_key) {
                return Err(Declined::UntrustedTree);
            }
            let deadline = Instant::now() + self.search_time;
            let entry = made.git_dir.join("worktrees").join(&made.id);
            let query = crate::git::Query::Status;
            self.surveyed_linked(policy, &made.git_dir, &entry, query, deadline)?;
            let mut opened =
                crate::git::Repository::open_linked(&made.git_dir, &entry, &made.path)?;
            if since_made {
                opened.compare_with(&made.commit)?;
            }
            let request = crate::git::Request {
                query,
                revision: None,
                path: None,
                count: crate::git::DEFAULT_COUNT,
                skip: 0,
                messages: false,
                offset: None,
                limit: None,
                pattern: None,
                since: None,
                until: None,
                every_untracked: true,
                beside: crate::tools::Beside::every(),
                deadline,
            };
            let withheld = |inside: &str| {
                let spelled = format!("{root}/{inside}");
                policy.read_is_denied(&self.trust_key(&spelled))
                    || self.rule_denies_reading(policy, &spelled)
                    || self.names_a_store(&spelled)
            };
            let answer = opened.answer(&request, &withheld)?;
            let shown: Vec<String> = answer
                .shown
                .iter()
                .map(|inside| self.trust_key(&format!("{root}/{inside}")))
                .collect();
            let label = policy
                .observe_repository(
                    Capability::FileRead,
                    &git.key,
                    shown.iter().map(String::as_str),
                )
                .map_err(|_| Declined::Untrusted)?;
            if label.integrity != bravebot_core::Integrity::Trusted {
                return Err(Declined::UntrustedTree);
            }
            Ok(answer.listing.unwrap_or_default())
        })
    }

    /// Whether the session's checkout `id` holds no file at `relative`, so that a deletion its
    /// status lists is one (CHECKOUT-14). A directory at the path is not the file, so it counts as
    /// deleted. `false` where a link stands on the way, since what is behind it is not the
    /// checkout's, and where the file system will not say. A file the status
    /// lists as deleted can still be there, as after `git rm --cached`, and is then not removed
    /// from the working directory. Read from names and metadata, never from bytes.
    pub(crate) fn gone_from_checkout(&self, id: &str, relative: &str) -> bool {
        let Some(made) = self.session_checkout(id) else {
            return false;
        };
        let mut at = made.path.clone();
        let mut directory = false;
        for part in Path::new(relative).components() {
            let std::path::Component::Normal(part) = part else {
                return false;
            };
            at.push(part);
            match std::fs::symlink_metadata(&at) {
                Ok(meta) if meta.file_type().is_symlink() => return false,
                Ok(meta) => directory = meta.is_dir(),
                Err(error) => {
                    return matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    );
                }
            }
        }
        directory
    }

    /// Why the working directory's `relative` is not removed by an apply, or `Ok` where it is a
    /// plain file reached through real directories (CHECKOUT-14). Read from names and metadata,
    /// never from bytes.
    pub(crate) fn removable(&self, relative: &str) -> Result<(), &'static str> {
        let mut at = self.root.clone();
        let mut found = None;
        for part in Path::new(relative).components() {
            let std::path::Component::Normal(part) = part else {
                return Err("its path is not a plain relative one");
            };
            at.push(part);
            match std::fs::symlink_metadata(&at) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err("a link stands in its place or on the way to it");
                }
                Ok(meta) => found = Some(meta),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Err("there is no file at that path already");
                }
                Err(_) => return Err("the file system would not say what is there"),
            }
        }
        match found {
            Some(meta) if meta.is_file() && meta.len() > CHECKOUT_FILE_CEILING => {
                Err("it is larger than 16 MiB")
            }
            Some(meta) if meta.is_file() => Ok(()),
            _ => Err("it is not a plain file"),
        }
    }

    /// Remove a file whose path a person endorsed, under the gates a write of it takes: the
    /// endorsement, the deny rules, the stamp and the change token the question was drawn on, and a
    /// backup first so a rewind puts it back. The stamp moves only on what this program does, so
    /// the token is what keeps a file saved by another program while the question was up. The path is distrusted afterwards, so whatever is made there next is
    /// not vouched for by what was removed (CHECKOUT-14).
    pub(crate) fn remove_endorsed_at_revision<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        path: &Labelled<String>,
        expected: Prepared,
        seen: Option<&str>,
        asked: &Aimed,
    ) -> Result<PathBuf, WorkspaceError> {
        policy.before_capability(Capability::FileWrite)?;
        let relative = policy.before_endorsed_destination("file_write", "path", path)?;
        self.refuse_if_redirected(policy, &relative, Some(asked))?;
        let changed = || WorkspaceError::Redirected {
            path: relative.clone(),
        };
        self.removable(&relative).map_err(|_| changed())?;

        let resolved = self.resolve(&relative)?;
        let written = policy.file_authority().key(&self.trust_key(&relative));
        let case = crate::workspace::volume_case(&self.root);
        let others = self.other_trust_keys(&relative);
        let recorded = |e: std::io::Error| WorkspaceError::Io {
            path: relative.clone(),
            detail: e.to_string(),
        };
        crate::memory::record_before_write(self.memories(), &written, &case).map_err(recorded)?;
        let (effect, captured_trust) = policy.capture_files(|policy, capture| {
            let key = self.trust_key(&relative);
            if !expected.holds_at(capture.stamp_of(&key))
                || seen.is_none()
                || seen != self.file_change_token(&relative).as_deref()
            {
                return Err(expected.stale(relative.clone()));
            }
            let captured_trust =
                if policy.read_is_quarantined_under_names(&key, &others.keys, others.complete) {
                    bravebot_core::label::Integrity::Untrusted
                } else {
                    bravebot_core::label::Integrity::Trusted
                };
            let names: Vec<&str> = std::iter::once(key.as_str())
                .chain(others.keys.iter().map(String::as_str))
                .collect();
            let effect = capture
                .begin_all(&names)
                .ok_or_else(|| WorkspaceError::Contended {
                    path: relative.clone(),
                })?;
            Ok::<_, WorkspaceError>((effect, captured_trust))
        })?;
        self.record_backup(&resolved, captured_trust);

        bravebot_sandbox::beneath::remove_file(&resolved).map_err(recorded)?;
        // Another hard link of the file keeps the bytes, so it keeps the trust they had.
        let kept: Vec<&str> = others.keys.iter().map(String::as_str).collect();
        effect.complete_keeping(
            bravebot_core::label::Integrity::Untrusted,
            &kept,
            captured_trust,
        );
        crate::memory::after_write(policy, self.memories(), &written, &case);
        Ok(resolved)
    }

    /// The text of a file the driver recorded a write to in the session's checkout `id`, labelled
    /// as the same path is in the working directory (CHECKOUT-8, CHECKOUT-14).
    ///
    /// `relative` has to be one of the checkout's candidates, so what is read is a name a planner
    /// holding nothing untrusted typed, or one `listed` holds, which is what
    /// [`Workspace::checkout_status`] listed. It is read only as a plain file, with no link followed
    /// anywhere between the checkout's root and the file, whether the link was there before the
    /// read began or a program put it there during the read: a program that ran in the checkout
    /// could have left a link in its place that reaches a file outside it. On Unix a file with more
    /// than one hard link is refused as well ([`CheckoutRead::HardLinked`]), since a hard link is a
    /// plain file to the walk and reaches a file outside the checkout just the same; elsewhere the
    /// standard library gives no link count, so such a file is read. The file is opened
    /// beneath the checkout's root one name at a time ([`bravebot_sandbox::beneath`]), its kind and size are
    /// those of the file opened, and the text is read from that file and no more than
    /// [`CHECKOUT_FILE_CEILING`] of it, so the file checked is the file read. Nothing in the answer
    /// is compared with anything. The label comes from the map's rule for the checkout's path,
    /// which is the rule the working directory's path has unless a write in the checkout has made
    /// it untrusted since.
    pub fn read_checkout_file<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        id: &str,
        relative: &str,
        listed: &std::collections::BTreeSet<String>,
    ) -> Result<Labelled<String>, CheckoutRead> {
        self.read_checkout_file_through(
            policy,
            id,
            relative,
            listed,
            &mut bravebot_sandbox::beneath::open,
        )
    }

    /// [`Workspace::read_checkout_file`], opening the file with `open`, given the checkout's root
    /// and the path beneath it. Production passes [`bravebot_sandbox::beneath::open`]; a test passes a walk
    /// that changes the checkout between the names it opens.
    fn read_checkout_file_through<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        id: &str,
        relative: &str,
        listed: &std::collections::BTreeSet<String>,
        open: &mut dyn FnMut(&Path, &Path) -> CheckoutOpened,
    ) -> Result<Labelled<String>, CheckoutRead> {
        use bravebot_sandbox::beneath::Refused;
        use std::io::Read as _;
        let made = self
            .session_checkout(id)
            .ok_or(CheckoutRead::NoSuchCheckout)?;
        let candidate =
            locked(&made.record.written).named.contains(relative) || listed.contains(relative);
        if !candidate {
            return Err(CheckoutRead::NotACandidate);
        }
        let (opened, metadata) =
            open(&made.path, Path::new(relative)).map_err(|refused| match refused {
                Refused::NotNormal => CheckoutRead::NotACandidate,
                Refused::Missing | Refused::Unreadable(_) => CheckoutRead::NotAFile,
                Refused::Linked => CheckoutRead::Linked,
            })?;
        if !metadata.is_file() {
            return Err(CheckoutRead::NotAFile);
        }
        // The link count of the descriptor opened, which is metadata. A hard link is a plain file
        // to the walk, so a file in the checkout that a program linked to one outside it is
        // refused here, before its bytes or its label are looked at.
        if bravebot_sandbox::beneath::has_other_names(&metadata) {
            return Err(CheckoutRead::HardLinked);
        }
        if metadata.len() > CHECKOUT_FILE_CEILING {
            return Err(CheckoutRead::TooLarge);
        }
        // The open refused every component but a plain name, so this is the path it opened.
        let file: PathBuf = std::iter::once(made.path.as_os_str())
            .chain(
                Path::new(relative)
                    .components()
                    .map(|name| name.as_os_str()),
            )
            .collect();
        let key = self.trust_key(&file.to_string_lossy());
        if policy.read_is_denied(&key) {
            return Err(CheckoutRead::Denied);
        }
        // One byte past the ceiling is read, so a file that grew after its `fstat` is refused as
        // too large rather than read to its end or cut short.
        let mut bytes = Vec::new();
        opened
            .take(CHECKOUT_FILE_CEILING + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| CheckoutRead::NotText)?;
        if bytes.len() as u64 > CHECKOUT_FILE_CEILING {
            return Err(CheckoutRead::TooLarge);
        }
        let text = String::from_utf8(bytes).map_err(|_| CheckoutRead::NotText)?;
        Ok(Labelled::new(text, policy.label_in_force(&key)))
    }

    /// What this workspace's checkouts are kept in, for the workspace of the next turn to be given
    /// by [`Workspace::with_kept_between_turns`] (CHECKOUT-16).
    pub fn kept_between_turns(&self) -> KeptBetweenTurns {
        self.kept.clone()
    }

    /// Keep the checkouts in `kept`, taken from the workspace of an earlier turn, in place of this
    /// workspace's own (CHECKOUT-16).
    pub fn with_kept_between_turns(mut self, kept: &KeptBetweenTurns) -> Self {
        self.kept = kept.clone();
        self
    }

    /// Make a checkout for the delegate `made_for` and return the workspace it works in (CHECKOUT-1,
    /// CHECKOUT-3, CHECKOUT-6, CHECKOUT-7, CHECKOUT-8).
    ///
    /// `state` is the state directory the checkout is made under. The sentence an `Err` carries is
    /// the driver's own and names no text read from the repository.
    ///
    /// Refused where this is already a checkout, where a directory the session opened holds the
    /// working directory or the checkout, where the working directory holds the checkout, and
    /// wherever [`Workspace::make_checkout`] refuses. The rules the map holds under the working
    /// directory are copied to the checkout before anything can reach it.
    pub fn checkout_for<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        state: &Path,
        made_for: bravebot_core::delegate::DelegateId,
    ) -> Result<Workspace, String> {
        self.checkout_for_cause(policy, state, made_for)
            .map_err(|(_, sentence)| sentence)
    }

    /// [`Workspace::checkout_for`], with the fixed category of a refusal beside its sentence, so
    /// the caller can record which refusal it was (TRACE-1).
    pub fn checkout_for_cause<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        state: &Path,
        made_for: bravebot_core::delegate::DelegateId,
    ) -> Result<Workspace, (CheckoutRefusal, String)> {
        self.checkout_for_cause_as(policy, state, made_for, "read_git")
    }

    /// [`Workspace::checkout_for_cause`], naming the reader that would have opened the repository
    /// as `reader` rather than always as `read_git`, where the turn asking for the checkout is
    /// not the turn that would have called `read_git` and may not be offered it (TOOL-6).
    pub fn checkout_for_cause_as<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        state: &Path,
        made_for: bravebot_core::delegate::DelegateId,
        reader: &str,
    ) -> Result<Workspace, (CheckoutRefusal, String)> {
        self.checkout_in(policy, Some(state), made_for, reader)
    }

    /// [`Workspace::checkout_for_cause`] for a session with no state directory to make checkouts
    /// in, which makes them in a directory of its own under the system temporary directory
    /// (CHECKOUT-6). They go when the session ends.
    pub fn checkout_in_temporary_directory_cause<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        made_for: bravebot_core::delegate::DelegateId,
    ) -> Result<Workspace, (CheckoutRefusal, String)> {
        self.checkout_in_temporary_directory_cause_as(policy, made_for, "read_git")
    }

    /// [`Workspace::checkout_in_temporary_directory_cause`], naming the reader that would have
    /// opened the repository as `reader` rather than always as `read_git` (TOOL-6).
    pub fn checkout_in_temporary_directory_cause_as<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        made_for: bravebot_core::delegate::DelegateId,
        reader: &str,
    ) -> Result<Workspace, (CheckoutRefusal, String)> {
        self.checkout_in(policy, None, made_for, reader)
    }

    /// `state` is where the checkout is made, or `None` for the session's temporary directory.
    /// `reader` names, in the refusal's sentence, the tool that would have opened the repository:
    /// `"read_git"` for its own caller, or a stand-in where the asking turn may not be offered it
    /// (TOOL-6).
    fn checkout_in<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        state: Option<&Path>,
        made_for: bravebot_core::delegate::DelegateId,
        reader: &str,
    ) -> Result<Workspace, (CheckoutRefusal, String)> {
        let refused =
            |cause: CheckoutRefusal, why: &str| (cause, format!("No checkout was made: {why}"));
        if self.checkout.is_some() {
            return Err(refused(
                CheckoutRefusal::AlreadyInCheckout,
                "this delegate already works in a checkout, which the delegates it starts share",
            ));
        }
        let unmade = || {
            refused(
                CheckoutRefusal::DirectoryUnusable,
                "the directory for checkouts could not be made",
            )
        };
        let directory = match state {
            Some(state) => state
                .canonicalize()
                .map_err(|_| unmade())?
                .join("checkouts")
                .join(crate::home::key_for(&self.root)),
            None => {
                let mut held = locked(&self.kept.temporary_checkouts);
                if held.is_none() {
                    *held = Some(TemporaryCheckouts {
                        directory: crate::scratch::SessionScratch::for_checkouts()
                            .map_err(|_| unmade())?,
                        git_dir: self.root.join(".git"),
                    });
                }
                held.as_ref()
                    .map(|held| held.directory.path().to_path_buf())
                    .ok_or_else(unmade)?
            }
        };
        if let Some(overlap) = self.checkout_overlap(&directory) {
            return Err(refused(overlap.cause(), &overlap.describe()));
        }
        let made_directory = crate::home::create_directory(&directory)
            .and_then(|()| directory.canonicalize())
            .map_err(|_| unmade())?;
        if let Some(overlap) = self.checkout_overlap(&made_directory) {
            return Err(refused(overlap.cause(), &overlap.describe()));
        }
        if refuse_unkeyable(&made_directory, "checkouts", BACKSLASH_SEPARATES).is_err() {
            return Err(refused(
                CheckoutRefusal::DirectoryUnusable,
                "no trust rule can be keyed under its directory",
            ));
        }
        let worktrees = self.root.join(".git").join("worktrees");
        if let Some(highest) =
            crate::git::checkout::highest_number(&[made_directory.as_path(), worktrees.as_path()])
        {
            self.kept
                .checkout_numbers
                .fetch_max(highest + 1, Ordering::SeqCst);
        }
        let mut tries = 0;
        let (id, target, made) = loop {
            let number = self.kept.checkout_numbers.fetch_add(1, Ordering::SeqCst);
            let id = format!("c{number}");
            let target = made_directory.join(&id);
            match self.make_checkout(policy, &target, &id, crate::git::checkout::Bound::FIXED) {
                Ok(made) => break (id, target, made),
                Err(WorkspaceError::Checkout {
                    refused: crate::git::checkout::Refused::Taken,
                    ..
                }) if tries < 16 => tries += 1,
                Err(WorkspaceError::Checkout {
                    refused: crate::git::checkout::Refused::Taken,
                    ..
                }) => {
                    return Err(refused(
                        CheckoutRefusal::RepositoryRefused,
                        &format!(
                            "{} is taken, and so were the other numbers tried: {} checkout numbers in \
                             all. Remove old checkouts with /checkouts remove, or run git worktree \
                             prune in the working directory.",
                            target.display(),
                            tries + 1,
                        ),
                    ));
                }
                Err(WorkspaceError::Checkout { refused: why, .. }) => {
                    return Err((
                        CheckoutRefusal::RepositoryRefused,
                        why.describe_as("the working directory", reader),
                    ));
                }
                Err(WorkspaceError::Denied(_)) => {
                    return Err(refused(
                        CheckoutRefusal::RepositoryRefused,
                        "the policy did not allow the repository to be read",
                    ));
                }
                Err(_) => {
                    return Err(refused(
                        CheckoutRefusal::RepositoryRefused,
                        "the repository could not be read",
                    ));
                }
            }
        };

        let key = self.trust_key(&target.to_string_lossy());
        policy.file_authority().copy_beneath("", &key);
        if let Ok(mut listed) = self.kept.checkouts.lock() {
            listed.push(target.clone());
        }
        let entry = Made {
            id,
            path: target.clone(),
            key,
            commit: made.commit.to_string(),
            delegate: made_for,
            git_dir: self.root.join(".git"),
            record: Arc::new(checkouts::Record {
                never_held: Mutex::new(Some(made.left_out.iter().cloned().collect())),
                ..Default::default()
            }),
            after: locked(&self.kept.working_writes).count,
            _claim: made.claim.clone(),
        };
        locked(&self.kept.session_checkouts).push(entry.clone());

        let mut delegate = self.clone();
        delegate.added = Arc::new(Mutex::new(locked(&self.added).clone()));
        delegate.root_made = ScratchDirectory::observed(target.clone());
        delegate.root = target;
        delegate.backups = Arc::new(Mutex::new(Vec::new()));
        delegate.rewind = Arc::default();
        delegate.memories = None;
        delegate.checkout = Some(Arc::new(CheckoutInfo {
            made: entry,
            left_out: made.left_out,
            source: self.clone(),
            carried: std::sync::OnceLock::new(),
            as_made: TreeMark::take(&delegate.root, &|_| false),
        }));
        Ok(delegate)
    }

    /// Collect workspace-relative paths of regular files beneath `directory`.
    ///
    /// Symlinks are not followed, which is the same escape `resolve` rejects for a named path.
    ///
    /// Stops once one entry *past* `limit` is collected. The extra entry is what lets the
    /// caller distinguish a tree that exactly fills the cap from one that overflows it, so
    /// truncation can be reported rather than guessed at.
    ///
    /// `wanted`, when given, keeps only paths it admits. Its patterns arrive
    /// already expanded by [`crate::glob::expand`], because one walk applies the same pattern
    /// to every path it sees and expanding per path would allocate once per file. The filter
    /// is applied before the cap, so the cap bounds *matches* rather than files examined.
    /// Filtering afterwards would make a narrow pattern return nothing in a large tree, which
    /// looks identical to the file being absent.
    ///
    /// `rules` answer whether a permission rule covers reading an entry, and an entry they cover is
    /// left out. Asked of every entry rather than of the root alone, because a rule names a file
    /// and a walk arrives at that file from whichever directory the call happened to name. A file
    /// is covered under any name it has, so a hard link to a covered file is left out as the file
    /// is. A directory the rule covers is not descended into at all, so nothing under it is opened
    /// or reported. The root is the caller's to gate: it is the argument a call named, so it is
    /// refused where the call is rather than filtered out from under it.
    ///
    /// Answers whether it stopped at the cap with entries still unvisited, which the length of
    /// what it collected cannot: a directory holding exactly one past the cap fills it without
    /// anything being left behind.
    ///
    /// `remaining`, when given, is how many more levels may be descended. A directory at the
    /// boundary is collected as one the walk stopped at instead of being walked, so the caller can
    /// say the tree continues there. The filter does not apply to those: `wanted` narrows which
    /// files are reported, and the shape of the tree is not a file.
    ///
    /// Entries are sorted within each directory, and a directory's own files are taken before
    /// any of its subdirectories are descended into. Neither is cosmetic. `read_dir` order is
    /// the filesystem's, so a walk that stopped at a cap used to keep an arbitrary subset and
    /// the same search could answer differently on two machines. Sorting makes the sample
    /// reproducible, and taking a directory's files first means every directory the walk
    /// reaches contributes its own contents before the walk disappears into the first subtree
    /// under it. A partial answer cannot be helped once the cap is reached. Which part it
    /// is can.
    ///
    /// `limit` is spent on the entries the walk collects. A walk whose rules were built with
    /// [`WalkRules::keeping_only_vouched`] sets a file the trust map does not vouch for aside and
    /// counts it in [`Collected::unvouched`], so it spends none of `limit`. Such a walk is not
    /// bounded by `limit` where the files it meets are unvouched: it asks the trust map about each
    /// one and stops only at the end of the tree or when the files it collects pass `limit`
    /// (MAP-5, Known costs).
    ///
    /// `shown` is the name `directory` is reported under if a per-directory cap cuts it. The
    /// caller supplies it: the first call passes the root's name, and each recursive call passes
    /// the relative name it already built for the subdirectory. So the walk tests no name to tell
    /// the root from a subdirectory.
    #[expect(
        clippy::too_many_arguments,
        reason = "the walk's arguments plus the name a cut directory is reported under"
    )]
    fn walk_filtered<S: Sink>(
        &self,
        directory: &Path,
        shown: &str,
        wanted: Option<Wanted<'_>>,
        remaining: Option<usize>,
        limit: usize,
        rules: &WalkRules<'_, '_, S>,
        collected: &mut Collected<'_>,
    ) -> Result<bool, WorkspaceError> {
        let unlisted = |e: std::io::Error| WorkspaceError::Io {
            path: self.relative_display(directory),
            detail: e.to_string(),
        };
        // The directory a resolve answered, opened with no link at any component, so one on the way
        // replaced by a link since the resolve is refused rather than listed (LIST-6).
        #[cfg(test)]
        self.hold_while_descending(shown);
        let listed = bravebot_sandbox::beneath::Listed::root(directory).map_err(unlisted)?;
        self.walk_listed(
            &listed, directory, shown, wanted, remaining, limit, rules, collected,
        )
    }

    /// [`Workspace::walk_filtered`] of the directory open as `listed`, whose path is `directory`.
    /// Its names are read from the descriptor, and each subdirectory is opened from it without
    /// following a link, so a directory replaced by a link after it was listed as one is not
    /// entered and nothing beneath the link is named (LIST-6).
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "the walk's arguments plus the directory it is open on; the body takes a \
                  directory's files and then its subdirectories in order, each counted against \
                  its own cap after the rules"
    )]
    fn walk_listed<S: Sink>(
        &self,
        listed: &bravebot_sandbox::beneath::Listed,
        directory: &Path,
        shown: &str,
        wanted: Option<Wanted<'_>>,
        remaining: Option<usize>,
        limit: usize,
        rules: &WalkRules<'_, '_, S>,
        collected: &mut Collected<'_>,
    ) -> Result<bool, WorkspaceError> {
        use bravebot_sandbox::beneath::Kind;
        let entries = listed.entries().map_err(|e| WorkspaceError::Io {
            path: self.relative_display(directory),
            detail: e.to_string(),
        })?;

        // Collected before anything is reported so the two passes below can be ordered
        // independently of how the filesystem happened to hand them over.
        let mut files = Vec::new();
        let mut directories = Vec::new();
        for (name, kind) in entries {
            let path = directory.join(&name);
            match kind {
                // A link pointing outside the workspace would otherwise pull external files
                // into a listing. It is counted, so a result can say that links were not entered:
                // a directory made only of links would otherwise read as an empty one.
                Kind::Link => collected.links += 1,
                Kind::Directory => {
                    // Version control, build output and vendored dependencies would dominate a
                    // listing without adding anything a task needs.
                    if bravebot_filetype::is_ignored_in(directory, name.to_string_lossy().as_ref())
                        || self.in_the_stores(&path)
                    {
                        continue;
                    }
                    directories.push((path, name));
                }
                // A staged write's file is no file of the project's (WRITE-10).
                Kind::File
                    if !self.in_the_stores(&path) && !bravebot_core::trust::is_stage(&path) =>
                {
                    files.push(path)
                }
                Kind::File | Kind::Other => {}
            }
        }
        files.sort();
        directories.sort();

        // Files this directory gave the listing, and files past `files_per_directory` it did not.
        let mut taken = 0;
        let mut left_out = 0;
        for path in files {
            // The clock is asked here and before each subdirectory below, and only a listing has
            // one: a search and a map are never stopped by it (SEARCH-9).
            if collected.len() > limit || collected.clock.ran_out() {
                return Ok(true);
            }
            let relative = self.relative_display(&path);
            // A file the include does not select is left out whatever a rule says of it, so the
            // rules, which look the file up on disk, are not asked.
            if wanted.is_some_and(|wanted| !wanted.admits(&relative)) {
                continue;
            }
            // A rule is about the file, not about the directory the call named, so a walk that
            // reached this one from above drops it exactly as a read of it by name is refused.
            // Dropped before it is collected and never charged to the cap: a denied file is not a
            // file this walk may report, so it is not one the budget is spent on either.
            //
            // Only a file the include selected is one the rule kept from this search. One it did
            // not select is not what the empty answer is about, and saying a rule is the reason
            // would tell the planner not to rewrite a glob that is the actual problem.
            if rules.covers_file(self, &path, &relative) {
                collected.withheld = true;
                continue;
            }
            // A caller that opens only vouched files has this one counted and set aside, and it
            // spends none of the cap: what a distrusted directory holds must not decide which of
            // the other files are reached. Asked after the rules, so a file a rule covers is not
            // counted, which would say it exists.
            if rules.leaves_out_unvouched(self, &relative) {
                collected.unvouched += 1;
                continue;
            }
            // Counted after the include and the rules, so the number left out is of files the
            // listing would have shown, and the cap is decided from that count alone.
            if collected
                .files_per_directory
                .is_some_and(|most| taken >= most)
            {
                left_out += 1;
                continue;
            }
            taken += 1;
            collected.files.push(relative);
        }
        // Where this directory is recorded in `collected.partly_listed`, once it is. One record
        // however the directory was cut, so it is named once and is one entry against the cap.
        let mut recorded = None;
        if left_out > 0 {
            recorded = Some(collected.partly_listed.len());
            collected
                .partly_listed
                .push((shown.to_string(), left_out, 0));
        }

        // Subdirectories this directory gave the walk, whether it went into them or stopped at
        // them, and subdirectories past `subdirectories_per_directory` it did not. Counted from the
        // sorted names the walk already uses, after the rules below, so the cap is decided from the
        // count alone and a directory a rule fences is neither kept nor counted as left out.
        let mut taken_directories = 0;
        for (path, name) in directories {
            if collected.len() > limit || collected.clock.ran_out() {
                return Ok(true);
            }
            let relative = self.relative_display(&path);
            // A rule that covers a directory fences the tree under it, so the walk neither
            // descends into it nor names it: a rule reaching one file of a directory is written
            // against the files, and one reaching the directory is written against all of them.
            if rules.covers_directory(self, &path, &relative) {
                if wanted.is_none_or(|wanted| {
                    #[cfg(test)]
                    self.hold_while_descending(&relative);
                    listed
                        .child(&name)
                        .is_ok_and(|child| self.selects_beneath(&child, &path, wanted))
                }) {
                    collected.withheld = true;
                }
                continue;
            }
            if collected
                .subdirectories_per_directory
                .is_some_and(|most| taken_directories >= most)
            {
                let at = *recorded.get_or_insert_with(|| {
                    collected.partly_listed.push((shown.to_string(), 0, 0));
                    collected.partly_listed.len() - 1
                });
                if let Some(record) = collected.partly_listed.get_mut(at) {
                    record.2 += 1;
                }
                continue;
            }
            taken_directories += 1;
            if remaining.is_some_and(|left| left <= 1) {
                collected.stopped_at.push(relative);
                continue;
            }
            // A directory the include cannot reach anything beneath is not opened (LIST-3). Decided
            // after the rules and after the bounds above, so what a rule withholds and which
            // directories a bounded walk takes, stops at and counts are the same as with no pattern:
            // only the descent is skipped, and nothing in the directory is read, counted or listed.
            if wanted.is_some_and(|wanted| !wanted.could_hold_an_admitted_path(&relative)) {
                continue;
            }
            // Propagated rather than left to the next iteration's check, which a directory
            // with nothing after it never reaches.
            //
            // A failure to open this one is not propagated: the error spells the directory's
            // name, an entry out of the walk, and a failure a tool words is trusted text the
            // planner reads as the driver's own (LIST-2). The walk goes on without it and
            // records only that it did, which a caller says without a name. A link put in its
            // place since it was listed is such a failure, and is not followed.
            #[cfg(test)]
            self.hold_while_descending(&relative);
            let walked = listed.child(&name).map_err(|e| WorkspaceError::Io {
                path: relative.clone(),
                detail: e.to_string(),
            });
            match walked.and_then(|child| {
                self.walk_listed(
                    &child,
                    &path,
                    &relative,
                    wanted,
                    remaining.map(|left| left - 1),
                    limit,
                    rules,
                    collected,
                )
            }) {
                Ok(true) => return Ok(true),
                Ok(false) => {}
                Err(_) => collected.unreadable = true,
            }
        }
        Ok(false)
    }

    /// Whether `wanted` admits any file beneath `directory`, which a rule has fenced off.
    ///
    /// Asked only to decide whether the rule is the reason a search found nothing, so it reads
    /// names and nothing else, reports none of them, and stops at the first one admitted. Walks
    /// the same entries `walk_filtered` would: no links, no ignored directories, and each
    /// subdirectory opened from the directory open as `listed` without following a link.
    fn selects_beneath(
        &self,
        listed: &bravebot_sandbox::beneath::Listed,
        directory: &Path,
        wanted: Wanted<'_>,
    ) -> bool {
        use bravebot_sandbox::beneath::Kind;
        let Ok(entries) = listed.entries() else {
            return false;
        };
        entries.into_iter().any(|(name, kind)| {
            let path = directory.join(&name);
            match kind {
                Kind::Directory => {
                    !bravebot_filetype::is_ignored_in(directory, name.to_string_lossy().as_ref())
                        && !self.in_the_stores(&path)
                        && {
                            #[cfg(test)]
                            self.hold_while_descending(&self.relative_display(&path));
                            listed
                                .child(&name)
                                .is_ok_and(|child| self.selects_beneath(&child, &path, wanted))
                        }
                }
                Kind::File => {
                    !self.in_the_stores(&path) && wanted.admits(&self.relative_display(&path))
                }
                Kind::Link | Kind::Other => false,
            }
        })
    }

    /// How a path is named back to the caller.
    ///
    /// Relative to the primary root for a file in the project, and absolute for one in an added
    /// directory. That is the same spelling each would have to be given to reach the file again, so
    /// a listing can be read and acted on without knowing which tree an entry came from, and it is
    /// the spelling the trust map is asked about that file under: relative names it reads under the
    /// primary root, which is how it arrives at the same key either way.
    ///
    /// Spelled from `/` whatever the host separates with, since that is the one spelling the trust
    /// map holds a key under and the one a rule is matched against. A name on a drive letter keeps
    /// the root the host gave it, which is the name a person reads and types, and a turn's policy
    /// keys it as it asks the map ([`bravebot_core::policy::Policy::with_backslash_separates`]).
    pub fn relative_display(&self, path: &Path) -> String {
        self.displayed(path, BACKSLASH_SEPARATES)
    }

    /// The same with the host's answer supplied, so either answer can be asked for from either
    /// host. The separator is a property of the host and not of the name, so a caller that can only
    /// ask its own host cannot tell a respelling apart from leaving every name as it arrived.
    fn displayed(&self, path: &Path, backslash_separates: bool) -> String {
        let named = match path.strip_prefix(&self.root) {
            Ok(relative) => relative.to_string_lossy(),
            Err(_) => path.to_string_lossy(),
        };
        bravebot_core::spelling::to_slash(&named, backslash_separates).into_owned()
    }

    /// `named` spelled below the root, or `None` where it is not at or below it.
    ///
    /// The root is the form the platform resolved to, which on Windows is `\\?\C:\proj`, and a
    /// name a person or a program typed is `C:\proj\x`. Compared as [`Path`] components the two
    /// have different prefixes and nothing is below the root, so a caller that asks the file system
    /// about the relative name asks about the absolute one instead, which
    /// [`Workspace::resolve`] refuses inside the root. [`bravebot_core::spelling::below`] compares
    /// them in one spelling.
    pub(crate) fn below_root(&self, named: &str) -> Option<String> {
        self.below_root_where(named, BACKSLASH_SEPARATES)
    }

    /// [`Workspace::below_root`] with the host's answer about the separator supplied, so a test
    /// states it on any host.
    fn below_root_where(&self, named: &str, backslash_separates: bool) -> Option<String> {
        bravebot_core::spelling::below(&self.root, named, backslash_separates)
    }

    /// The name the trust map holds a rule about `named` under.
    ///
    /// Every rule is recorded about a directory a person opened, under the name that directory was
    /// opened as: the relative name for the primary root, which the map reads under that root and
    /// which is what the startup answer covers (TRUST-7), and the canonical path for one added by
    /// name (TRUST-9). An absolute name is
    /// therefore spelled under the open directory it lands in, taking that directory's recorded
    /// name with the rest of the name as it was written. Without that a directory reached by
    /// a second spelling of its own name is covered by nothing, so a file the user vouched for is
    /// quarantined under half its names (TRUST-18); on macOS that is the ordinary case rather than
    /// a corner, since `/tmp` and `$TMPDIR` are both links.
    ///
    /// Where the path lands decides *which* name is substituted, and the spelling decides the rest.
    /// Both halves are load bearing. A name spelled inside the root that lands outside it is named
    /// under the added directory it lands in and not under the project, because the project's own
    /// rules have nothing to say about a file the project does not hold. And what is substituted is
    /// the ancestor that reaches that directory rather than the whole destination, since keying on
    /// the destination hands back the rule for a *different* name: a file in an untrusted subtree
    /// would be readable as trusted through a link inside it. One file with two names of its own
    /// therefore still has two rules, so the callers that decide a read or a write also ask under
    /// the file's other names (`other_trust_keys`, TRUST-4).
    ///
    /// A `..` that is left in the name leaves it alone, for the same reason the kernel's own
    /// normalisation leaves one as written: confinement refuses such a path rather than resolving
    /// it (TRUST-10), so it is refused before anything reads it, and reducing it here would be
    /// guessing at which file it named. One that climbs out of the root is the absolute path it
    /// lands on by here, and is keyed as that.
    ///
    /// A redirection in a `run` line reaches this function without that refusal, since the line
    /// is confined by where the destination lands (`Workspace::confines_writing`), so a `..` that
    /// lands inside the root is keyed as typed and is read under that key by no file tool. The
    /// line therefore records the destination under that key and under each name
    /// [`Workspace::names_reached`] gives, which for `d/../dd.txt` includes `dd.txt`, with one
    /// reservation for all of them (TRUST-4). Those names are the spelling with each `..` taken
    /// out, where no link is on the way, and the place the path lands, beside the file's other
    /// names (`other_trust_keys`).
    ///
    /// Whatever the reduction leaves is spelled from `/`, which is how a key arrives spelled
    /// (TRUST-18) on a host that separates with something else, a drive letter included: a name
    /// landing in no open directory keeps a root of its own rather than being read under the
    /// project's ([`bravebot_core::spelling::to_key`]).
    pub(crate) fn trust_key(&self, named: &str) -> String {
        self.keyed(named, BACKSLASH_SEPARATES, self.home.as_deref())
    }

    /// The name a window of a read is recorded and looked up under (READ-8): the trust key of the
    /// name with a leading `./` taken off, so `./a.txt` and `a.txt` are one file.
    ///
    /// [`Workspace::trust_key`] leaves a leading `./` on a relative name, because the trust map
    /// takes it off itself when it is asked. A record of what the planner was shown has no such
    /// step, so a repeat spelled the other way would be sent again for lines it holds. Made from the
    /// name the planner typed alone, so no byte of the file decides it.
    pub(crate) fn window_key(&self, named: &str) -> String {
        let plain: PathBuf = Path::new(named)
            .components()
            .filter(|component| !matches!(component, Component::CurDir))
            .collect();
        match plain.to_str() {
            Some(plain) if !plain.is_empty() => self.trust_key(plain),
            _ => self.trust_key(named),
        }
    }

    /// The name a picture or PDF read is recorded under (COMPACT-20): the window key of the name,
    /// with the working directory in front of a name that is relative to it.
    ///
    /// A conversation goes on across `/cd`, and a relative name is another file from another
    /// directory, so `out.png` read before the move and `out.png` read after it must not share a
    /// key. A name that reaches outside the working directory already carries its own root.
    ///
    /// The directory is written in the debug form of its OS string, which spells a byte that is
    /// not UTF-8 as an escape, so two directories whose names differ only in such a byte and the
    /// replacement character have two keys (PATH-003).
    pub(crate) fn picture_key(&self, named: &str) -> String {
        let key = self.window_key(named);
        if Path::new(&key).has_root() || key.starts_with('/') {
            key
        } else {
            format!("{:?}/{key}", self.root.as_os_str())
        }
    }

    /// The name the trust map is asked about for a file a walk of `root` reported as `reported`,
    /// when the call that began the walk typed `typed`.
    ///
    /// The name typed, joined with the file's path below `root`, through [`Workspace::trust_key`]:
    /// the name a read of that file by that spelling is asked under. `reported` is the spelling
    /// the result shows, which is where the walk landed. A vouch is recorded under the name that
    /// was typed, so asking under the landing misses it whenever a link or a reach outside every
    /// open directory makes the two differ, and a file in an untrusted subtree reached through a
    /// link inside it would be asked under the destination's rule instead of its own. The
    /// landing is not keyed on for the second reason (TRUST-18).
    ///
    /// Taken from the path the walk built from `root` and the name typed, never from a file's
    /// bytes.
    fn key_below(&self, typed: &str, root: &Path, reported: &str) -> String {
        let reported = Path::new(reported);
        let absolute = if reported.is_absolute() {
            reported.to_path_buf()
        } else {
            self.root.join(reported)
        };
        let below = absolute.strip_prefix(root).unwrap_or(&absolute);
        let typed: PathBuf = Path::new(typed)
            .components()
            .filter(|component| !matches!(component, Component::CurDir))
            .collect();
        // A file named as the target is its own root, with nothing below it. Joining the empty
        // path would append a separator to the name.
        let named = if below.as_os_str().is_empty() {
            typed
        } else {
            typed.join(below)
        };
        self.trust_key(&named.to_string_lossy())
    }

    /// Whether `trust` trusts the working directory, which names a project by its origin
    /// (RECALL-1).
    pub fn is_trusted_in(&self, trust: &bravebot_core::trust::TrustStore) -> bool {
        trust.is_trusted(&self.trust_key("."))
    }

    /// The same with the host's answer and the home a leading `~` stands for supplied, for the
    /// reason [`Workspace::displayed`] takes one.
    fn keyed(&self, named: &str, backslash_separates: bool, home: Option<&Path>) -> String {
        // A `~`, or a `..` climbing out of the root, is spelled as the absolute path it stands
        // for, so the key is the one that path has; a machine with no home leaves the `~`, and
        // `resolve` refuses it.
        let expanded = self.spelled(named, home).ok().flatten();
        let named = expanded.as_deref().and_then(Path::to_str).unwrap_or(named);
        // A name on this machine's own share is the drive path it names, so it is reduced the way
        // that path is. Left as it arrived it is not below a root spelled `\\?\C:\..`, since its
        // canonical form is `\\?\UNC\localhost\..`, and a rule about the file would not be asked
        // under it.
        let on_the_drive = backslash_separates
            .then(|| bravebot_core::spelling::own_share_drive_path(named))
            .flatten();
        let named = on_the_drive.as_deref().unwrap_or(named);
        let candidate = Path::new(named);
        let climbs = candidate
            .components()
            .any(|c| matches!(c, Component::ParentDir));
        let reduced = match !candidate.is_absolute() || climbs {
            true => named.to_string(),
            false => self
                .recorded_name(candidate)
                .unwrap_or_else(|| named.to_string()),
        };
        to_key(&reduced, backslash_separates).into_owned()
    }

    /// `named` spelled under the open directory it lands in, or `None` where it has no such
    /// spelling and the name it was given stands.
    ///
    /// That is a name landing in no open directory, one reaching an open directory other than
    /// through an ancestor of its own, and the root named as itself. The first two are the same
    /// answer confinement gives: nothing is trusted that no rule covers. The last has nothing to
    /// re-spell to, since the root's own relative name is the empty one, so the name stands as
    /// written and the map reads it as the rule covering the whole project either way. An added
    /// directory named as itself has a recorded name to be asked about, so it gets one.
    fn recorded_name(&self, candidate: &Path) -> Option<String> {
        let opened = self.landed_in(&destination(candidate)?)?;
        let below = written_below(candidate, &opened)?;
        if opened == self.root {
            return (!below.as_os_str().is_empty()).then(|| below.to_string_lossy().to_string());
        }
        if below.as_os_str().is_empty() {
            return Some(opened.to_string_lossy().to_string());
        }
        Some(opened.join(below).to_string_lossy().to_string())
    }

    /// The open directory a resolved path lands in: the primary root, the deepest directory added by
    /// name that holds it, or the session's own.
    ///
    /// The root before any added directory, rather than whichever of them is deepest. An added
    /// directory may hold the project, and naming a project file under that directory instead would
    /// leave the name it was reached by deciding which rule answers. Under the project's own name
    /// the project's own rules are the most specific ones that cover it, which is what decides its
    /// files either way (TRUST-2).
    ///
    /// The session's own directory among them, on the same terms as one the user added: it is
    /// reached by its absolute name, so a name that reaches it by another spelling has to come back
    /// to the same rule as the canonical one, or one file there would hold two.
    fn landed_in(&self, resolved: &Path) -> Option<PathBuf> {
        if resolved.starts_with(&self.root) {
            return Some(self.root.clone());
        }
        self.added_directories()
            .into_iter()
            .chain(self.scratch().map(Path::to_path_buf))
            .filter(|dir| resolved.starts_with(dir))
            .max_by_key(|dir| dir.components().count())
    }
}

/// Write `contents` to `resolved` as `std::fs::write` does, truncating what is there and writing
/// into whatever kind of file the name holds.
///
/// On Unix the directory holding it is opened with no link at any component and the name is
/// opened beneath that descriptor without following a link, so a directory on the way, or the
/// file, replaced by a link since the resolve is refused rather than written through. Elsewhere
/// the file is written by path, and such a link is followed (TRUST-10, Known costs).
fn write_beneath(resolved: &Path, contents: &[u8], known_names: u64) -> std::io::Result<()> {
    use std::io::Write as _;
    open_truncated_beneath(resolved, known_names)?.write_all(contents)
}

/// Open `resolved` for writing, created if it is absent and truncated, as `std::fs::write` does.
/// Where [`write_beneath`] says a link is refused, this refuses it too.
///
/// On Unix the file is opened without `O_TRUNC` and truncated once the descriptor's own metadata
/// says it is a plain file with no name the caller did not find: `known_names` is how many names
/// of it the caller found, this one included. A file with more names than that is refused with
/// nothing written, since the truncation and the bytes would change the file under a name that
/// may be outside the working directory (TRUST-10). A hard link is a plain file to the walk and
/// the open follows none, so only the link count of the file opened says so.
fn open_truncated_beneath(resolved: &Path, known_names: u64) -> std::io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags};
        let (Some(parent), Some(name)) = (resolved.parent(), resolved.file_name()) else {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        };
        let held = bravebot_sandbox::beneath::directory(parent)?;
        let file = std::fs::File::from(rustix::fs::openat(
            &held,
            name,
            OFlags::WRONLY | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o666),
        )?);
        let found = file.metadata()?;
        // Only a plain file is truncated, and only a plain file is checked for another name.
        if found.is_file() {
            bravebot_sandbox::beneath::refuse_a_shared_file(&found, known_names)?;
            file.set_len(0)?;
        }
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        let _ = known_names;
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(resolved)
    }
}

/// Where the stage of an untrusted body is written down, so one a crash leaves is still distrusted
/// by a later session in this working directory (WRITE-10).
///
/// A read of the stage by its own name is untrusted without this. The record is what a question
/// about a whole directory, which a recursive `run` line asks, finds.
struct StageRecord<'a> {
    workspace: &'a Workspace,
    home: &'a Path,
}

impl StageRecord<'_> {
    /// Record the stage at `path` until it is gone.
    fn hold(&self, path: &Path) -> std::io::Result<StageHold> {
        let (line, locked) =
            crate::memory::record_stage(self.home, &key_of(self.workspace.root()), path)?;
        Ok(StageHold {
            line,
            path: path.to_path_buf(),
            locked,
        })
    }
}

/// A stage's record, removed once the stage has been renamed or removed.
struct StageHold {
    line: PathBuf,
    path: PathBuf,
    /// The record, locked for as long as this is held, so a reader leaves a live writer's stage be.
    locked: std::fs::File,
}

impl Drop for StageHold {
    fn drop(&mut self) {
        let gone = matches!(
            std::fs::symlink_metadata(&self.path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound
        );
        if gone {
            // A record left behind names a file that is not there, which its reader removes.
            std::fs::remove_file(&self.line).ok();
        }
        // Asked for rather than left to the close, which a child forked since the file was opened
        // puts off until it starts its program.
        self.locked.unlock().ok();
    }
}

/// Fill a stage beside `resolved` with `fill` and rename it over `resolved` once `fill` returns
/// `Ok`. On any error the stage is removed, and an error from `fill` leaves `resolved` holding
/// what it held.
///
/// With `in_place`, the stage's bytes are copied into `resolved` itself once `fill` returns `Ok`,
/// so every hard link of the file holds them. `in_place` is how many names of the file the write
/// found, and the copy is refused before anything is written where the file has more
/// (TRUST-10). A failure of the copy part way leaves part of them
/// in the file. [`Workspace::write_released`] asks for that where [`may_keep_an_unfound_link`]
/// holds.
fn put_staged(
    resolved: &Path,
    in_place: Option<u64>,
    record: Option<&StageRecord>,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let parent = resolved
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));
    refuse_unwritable(resolved)?;
    // A stage that replaces a file is readable by this account alone until `keep_as` gives it the
    // file's mode, so bytes bound for a private file are not readable by other accounts while
    // they are staged. A stage for a new name gets the mode a write in place gives a new file. A
    // stage copied into the file in place never takes a mode, so it stays private.
    let replacing = in_place.is_some()
        || std::fs::symlink_metadata(resolved).is_ok_and(|found| found.is_file());
    // Declared before the stage, so it is dropped after it and sees whether the file is gone.
    let _held;
    // A writable file in a directory that refuses new files cannot be written this way. The
    // error says so, since the file itself is not what refused.
    let mut staged = Staged::create_in(parent, replacing).map_err(|e| {
        std::io::Error::new(
            e.kind(),
            format!(
                "no file could be made in the directory holding it to stage the write, so \
                 nothing was written ({e})"
            ),
        )
    })?;
    // While the stage is still empty, so a crash at any later point finds its name recorded.
    _held = match record {
        Some(record) => Some(record.hold(&staged.path)?),
        None => None,
    };
    fill(staged.file())?;
    if let Some(known_names) = in_place {
        return staged.copy_into(resolved, known_names);
    }
    staged.keep_as(resolved)
}

/// Whether a staged replacement of the file at `resolved` could leave a name of that file which
/// the write does not know of. A staged write puts a new file at `resolved`, so every other hard
/// link of the file it replaces keeps the old bytes, and only a name the lookup of the file's names
/// found is completed with the trust of those bytes (TRUST-4, WRITE-10). A link the lookup missed
/// is not in the write's effect, keeps the trust its directory gives it, and a later read through
/// it may no longer find the written name as another of its names, so bytes that were untrusted
/// read as trusted. A write in place gives every link the new bytes, and an incomplete lookup is
/// then handled as for any other write, so such a file is written in place.
///
/// On Unix that is a file with more than one link where `complete` is false. Off Unix the
/// standard library gives no link count and [`Workspace::hard_links`] looks for no link, so the
/// write cannot know of other links, and every file that is there is written in place whatever
/// `complete` says. A name that holds nothing has no other link and is staged. Where the metadata
/// cannot be read, the answer is to write in place. Read from the file system's metadata, never
/// from a file's bytes.
fn may_keep_an_unfound_link(resolved: &Path, complete: bool) -> bool {
    let found = match std::fs::symlink_metadata(resolved) {
        Ok(found) => found,
        Err(error) => return error.kind() != std::io::ErrorKind::NotFound,
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        !complete && !found.is_dir() && found.nlink() > 1
    }
    #[cfg(not(unix))]
    {
        let _ = complete;
        !found.is_dir()
    }
}

/// Refuse a destination this process may not write, with the error a write in place gets. A
/// rename needs only the directory to be writable, so without this a staged write would replace a
/// file that `std::fs::write` refuses. A name that does not exist yet is not refused here.
#[cfg(unix)]
fn refuse_unwritable(destination: &Path) -> std::io::Result<()> {
    match rustix::fs::access(destination, rustix::fs::Access::WRITE_OK) {
        Ok(()) | Err(rustix::io::Errno::NOENT) => Ok(()),
        Err(err) => Err(err.into()),
    }
}

/// [`refuse_unwritable`] where the only mark of a file nobody may write is its read-only flag.
#[cfg(not(unix))]
fn refuse_unwritable(destination: &Path) -> std::io::Result<()> {
    match std::fs::metadata(destination) {
        Ok(existing) if existing.is_file() && existing.permissions().readonly() => {
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
        }
        _ => Ok(()),
    }
}

/// A file being filled beside the one it will replace, so a body that stops half-way leaves no
/// partial file under the destination's name.
///
/// On Unix the directory is opened once with no link at any component, and the file is made,
/// renamed into place and removed beneath that descriptor, so a directory on the way replaced by a
/// link after the resolve is refused rather than written through. Elsewhere each step is by path,
/// and such a link is followed (TRUST-10, Known costs).
struct Staged {
    file: Option<std::fs::File>,
    #[cfg(unix)]
    held: rustix::fd::OwnedFd,
    path: PathBuf,
    kept: bool,
}

impl Staged {
    /// Create a stage in `directory` under a name nobody can compute in advance, so another
    /// process that may write there cannot plant a link or a file at it. The process number and a
    /// counter can be read or guessed, so the name is made from neither. The file is created
    /// exclusively, which refuses a taken name and does not follow a link at it; a taken name is
    /// replaced by another up to [`crate::home::TEMPORARY_ATTEMPTS`] times. A `private` stage is created with mode
    /// 0600 on unix; any other is created with the default mode, which the umask narrows.
    fn create_in(directory: &Path, private: bool) -> std::io::Result<Self> {
        Self::create_in_named(directory, private, || {
            format!(
                "{}{:032x}",
                bravebot_core::trust::STAGE_PREFIX,
                crate::home::unpredictable()
            )
            .into()
        })
    }

    /// [`Staged::create_in`] with the names to try chosen by the caller, so a test can offer names
    /// that are taken.
    fn create_in_named(
        directory: &Path,
        private: bool,
        mut next: impl FnMut() -> std::ffi::OsString,
    ) -> std::io::Result<Self> {
        #[cfg(unix)]
        {
            use rustix::fs::{Mode, OFlags};
            // The directory is held with no link at any component, and the stage is created
            // beneath that descriptor, so a directory on the way replaced by a link after the
            // resolve is refused.
            let held = bravebot_sandbox::beneath::directory(directory)?;
            let mode = if private { 0o600 } else { 0o666 };
            let (path, file) = crate::home::create_first_free(
                || directory.join(next()),
                |path| {
                    let name = path.file_name().unwrap_or_default();
                    Ok(std::fs::File::from(rustix::fs::openat(
                        &held,
                        name,
                        // Readable too, so `copy_into` reads the bytes back through the handle it
                        // was made with.
                        OFlags::RDWR
                            | OFlags::CREATE
                            | OFlags::EXCL
                            | OFlags::NOFOLLOW
                            | OFlags::CLOEXEC,
                        Mode::from_raw_mode(mode),
                    )?))
                },
            )?;
            Ok(Self {
                file: Some(file),
                held,
                path,
                kept: false,
            })
        }
        #[cfg(not(unix))]
        {
            let _ = private;
            let mut options = std::fs::OpenOptions::new();
            // Readable too, so `copy_into` reads the bytes back through the handle it was made
            // with.
            options.read(true).write(true).create_new(true);
            let (path, file) = crate::home::create_first_free(
                || directory.join(next()),
                |path| options.open(path),
            )?;
            Ok(Self {
                file: Some(file),
                path,
                kept: false,
            })
        }
    }

    fn file(&mut self) -> &mut std::fs::File {
        self.file
            .as_mut()
            .expect("the file is open until it is kept")
    }

    /// Put the staged file where `destination` is, replacing what is there.
    fn keep_as(&mut self, destination: &Path) -> std::io::Result<()> {
        use std::io::Write;
        #[cfg(unix)]
        {
            use rustix::fs::{AtFlags, FileType, Mode};
            // The staged file is beside `destination`, in the directory held since it was made.
            let (Some(staged), Some(name)) = (
                self.path.file_name().map(std::ffi::OsString::from),
                destination.file_name(),
            ) else {
                return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
            };
            if let Some(mut file) = self.file.take() {
                // Keeps the mode of a file being replaced, as a write in place would. A mode that
                // cannot be copied fails the write, so a replaced file does not silently lose it.
                // A link at the name is replaced by the rename and lends no mode.
                if let Ok(existing) =
                    rustix::fs::statat(&self.held, name, AtFlags::SYMLINK_NOFOLLOW)
                    && FileType::from_raw_mode(existing.st_mode) == FileType::RegularFile
                {
                    #[cfg(test)]
                    fail_the_next_mode_copy()?;
                    rustix::fs::fchmod(&file, Mode::from_raw_mode(existing.st_mode & 0o7777))?;
                }
                file.flush()?;
                // The bytes reach the disk before the name does, so a crash after the rename
                // cannot leave the name on a file that holds part of them (WRITE-10).
                self.sync_at("file-sync", &file)?;
            }
            #[cfg(test)]
            self.reached("rename")?;
            rustix::fs::renameat(&self.held, staged.as_os_str(), &self.held, name)?;
            self.kept = true;
            // The rename is made durable by syncing the directory. The file is already whole
            // under its name, so a directory that cannot be synced does not fail the write.
            if let Ok(held) = self.held.try_clone() {
                self.sync_at("directory-sync", &std::fs::File::from(held))
                    .ok();
            }
        }
        #[cfg(not(unix))]
        {
            if let Some(mut file) = self.file.take() {
                file.flush()?;
                self.sync_at("file-sync", &file)?;
            }
            // Keeps the mode of a file being replaced, as a write in place would. A mode that
            // cannot be copied fails the write, so a replaced file does not silently lose it. A
            // link at the name is not followed, so the stage does not take the mode of a file it
            // leads to.
            if let Ok(existing) = std::fs::symlink_metadata(destination)
                && existing.is_file()
            {
                #[cfg(test)]
                fail_the_next_mode_copy()?;
                std::fs::set_permissions(&self.path, existing.permissions())?;
            }
            #[cfg(test)]
            self.reached("rename")?;
            std::fs::rename(&self.path, destination)?;
        }
        self.kept = true;
        Ok(())
    }

    /// Sync `file` to the disk. Every sync of a staged write goes through here, so a test that
    /// sees the persistence point `point` recorded sees the sync made, and removing a call removes
    /// the point. The `sync_all` call inside is covered by reasoning only: no test reads back what
    /// a sync changes. In a test a stop armed at `point` fails before the sync, as a crash would.
    #[cfg_attr(
        not(test),
        expect(
            clippy::unused_self,
            reason = "only a test build records the point, through `self`"
        )
    )]
    fn sync_at(&mut self, point: &'static str, file: &std::fs::File) -> std::io::Result<()> {
        #[cfg(test)]
        self.reached(point)?;
        #[cfg(not(test))]
        let _ = point;
        file.sync_all()
    }

    /// Where a test stops a write at a persistence point: records `point`, and fails there, or
    /// leaves the stage under its own name as a crash would, when the test asked for it.
    #[cfg(test)]
    fn reached(&mut self, point: &'static str) -> std::io::Result<()> {
        match persistence_point(point) {
            None => Ok(()),
            Some(Stop::Fail) => Err(std::io::Error::other(format!("test failure at {point}"))),
            Some(Stop::Crash) => {
                self.kept = true;
                Err(std::io::Error::other(format!("test crash at {point}")))
            }
        }
    }

    /// Write the staged bytes into the file at `destination`, opened in place and truncated, so
    /// every hard link of that file holds them. A file with more names than `known_names` is
    /// refused before it is truncated. The stage is removed when it is dropped. A copy
    /// that fails part way leaves part of the bytes in the file.
    fn copy_into(&mut self, destination: &Path, known_names: u64) -> std::io::Result<()> {
        use std::io::{Seek as _, Write as _};
        // Not following a link keeps what the rename gives: a link put at the name after it was
        // resolved fails the write and is not written through. The directory holding the name is
        // opened with no link at any component.
        let staged = self.file();
        staged.flush()?;
        staged.seek(std::io::SeekFrom::Start(0))?;
        let mut written = open_truncated_beneath(destination, known_names)?;
        #[cfg(test)]
        if persistence_point("in-place-copy").is_some() {
            // Four bytes are copied, as a copy that stops part way leaves.
            std::io::copy(&mut std::io::Read::take(&mut *staged, 4), &mut written)?;
            return Err(std::io::Error::other("test failure at in-place-copy"));
        }
        std::io::copy(staged, &mut written)?;
        written.flush()?;
        // Every name of the file holds the new bytes on the disk before the write succeeds. The
        // copy itself is not atomic, so a crash during it can still leave part of them.
        self.sync_at("in-place-sync", &written)
    }
}

/// What a test makes happen at a persistence point of a staged write.
#[cfg(test)]
#[derive(Clone, Copy)]
enum Stop {
    /// The step fails and the stage is removed, as any failure removes it.
    Fail,
    /// The process stops there: the stage stays under its own name.
    Crash,
}

#[cfg(test)]
#[derive(Default)]
struct Persistence {
    reached: Vec<&'static str>,
    stop: Option<(&'static str, Stop)>,
}

// The persistence points a staged write on this thread has reached, in order, and the one a test
// stops it at. See `Staged::keep_as` and `Staged::copy_into`.
#[cfg(test)]
thread_local! {
    static PERSISTENCE: std::cell::RefCell<Persistence> =
        std::cell::RefCell::new(Persistence::default());
}

/// Record that `point` was reached, and say what a test asked to happen there, once.
#[cfg(test)]
fn persistence_point(point: &'static str) -> Option<Stop> {
    PERSISTENCE.with(|state| {
        let mut state = state.borrow_mut();
        state.reached.push(point);
        match state.stop {
            Some((stop_at, stop)) if stop_at == point => {
                state.stop = None;
                Some(stop)
            }
            _ => None,
        }
    })
}

// Makes the next copy of a replaced file's mode onto its stage, on this thread, fail, as a file
// system that refuses the mode would. See `Staged::keep_as`.
#[cfg(test)]
thread_local! {
    static MODE_COPY_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The error a test asked the next mode copy to fail with, once.
#[cfg(test)]
fn fail_the_next_mode_copy() -> std::io::Result<()> {
    if MODE_COPY_FAILS.with(std::cell::Cell::take) {
        return Err(std::io::Error::other("test failure copying the mode"));
    }
    Ok(())
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.kept {
            // Closed first: a file that is still open cannot be removed on Windows.
            drop(self.file.take());
            #[cfg(unix)]
            if let Some(staged) = self.path.file_name() {
                rustix::fs::unlinkat(&self.held, staged, rustix::fs::AtFlags::empty()).ok();
            }
            #[cfg(not(unix))]
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod durability_tests;

#[cfg(test)]
mod tests {
    use super::resolve::refuse_misleading_names;

    /// A link whose target is a network path is not followed by `destination`, wherever on the way
    /// to a path it is, and the same layout with a local target is. The target here is `//<a real
    /// directory>`, which a Unix host reads as that directory, so an implementation that follows the
    /// link before reading its target finds it and answers where it lands, where one that reads the
    /// target first answers nothing. Where the link is followed on Windows the host is connected to.
    #[cfg(unix)]
    #[test]
    fn destination_does_not_follow_a_link_whose_target_is_a_network_path() {
        let base = tempfile::tempdir().unwrap();
        let real = base.path().canonicalize().unwrap().join("real");
        std::fs::create_dir_all(real.join("inner")).unwrap();
        std::fs::write(real.join("inner/file.md"), "x").unwrap();
        let plain = base.path().join("plain");
        let doubled = base.path().join("doubled");
        let chained = base.path().join("chained");
        std::os::unix::fs::symlink(&real, &plain).unwrap();
        let mut doubled_target = std::ffi::OsString::from("/");
        doubled_target.push(&real);
        std::os::unix::fs::symlink(&doubled_target, &doubled).unwrap();
        // A relative link to the one above: the second link is the one that holds the share.
        std::os::unix::fs::symlink("doubled", &chained).unwrap();

        assert_eq!(
            super::destination(&plain.join("inner/file.md")),
            Some(real.join("inner/file.md")),
            "a link to a local directory was refused"
        );
        for path in [
            doubled.clone(),
            doubled.join("inner"),
            doubled.join("inner/file.md"),
            doubled.join("inner/missing.md"),
            chained.clone(),
            chained.join("inner/file.md"),
        ] {
            assert_eq!(
                super::destination(&path),
                None,
                "{} was followed through a link to a network path",
                path.display()
            );
        }
    }
    use super::volume::{FileId, folds_case_by};
    use super::*;
    #[cfg(unix)]
    use bravebot_i18n::t;
    use std::collections::HashMap;
    use std::io;

    /// Whether a program planted in `directory` is one the lookup for programs bravebot starts on
    /// its own account would find, with `directory` alone on `PATH` and `writable` as the
    /// directories left out of the search.
    fn found_in(directory: &Path, program: &str, writable: &[PathBuf]) -> bool {
        let planted = directory.join(program);
        std::fs::write(&planted, "").expect("planted");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&planted, std::fs::Permissions::from_mode(0o755))
                .expect("executable");
        }
        let path = std::env::join_paths([directory]).expect("path");
        bravebot_sandbox::programs::find_in(std::ffi::OsStr::new(program), &path, writable)
            .is_some()
    }

    /// SANDBOX-30: a program planted where a confined stage may write is not the one started
    /// unconfined, from the moment the directory is open and not only once a stage has run in it.
    #[test]
    fn every_directory_a_stage_may_write_is_kept_out_of_the_search_for_programs() {
        let fresh = |name: &str| {
            let directory = crate::testutil::scratch_dir(name);
            let _ = std::fs::remove_dir_all(&directory);
            std::fs::create_dir_all(&directory).expect("scratch");
            directory
        };
        let control = fresh("programs-control");
        let root = fresh("programs-root");
        let added = fresh("programs-added");
        let moved = fresh("programs-moved");
        let session = fresh("programs-session");

        // Against no recorded directory at all. The recorded ones are shared by every test in the
        // process, and once any test has recorded `/` every directory is under one of them, so a
        // search that read them could not find this program.
        assert!(
            found_in(&control, "bravebot-probe-control", &[]),
            "the probe finds a program in a directory nothing has opened"
        );

        let recorded = || bravebot_sandbox::programs::registered();
        let mut workspace = Workspace::new(&root).expect("workspace");
        assert!(!found_in(&root, "bravebot-probe-root", &recorded()));

        workspace
            .add_directory(&added.display().to_string())
            .expect("added");
        assert!(!found_in(&added, "bravebot-probe-added", &recorded()));

        workspace.open_scratch(ScratchDirectory::observed(session.clone()));
        assert!(!found_in(&session, "bravebot-probe-session", &recorded()));

        workspace
            .change_root(&moved.display().to_string())
            .expect("moved");
        assert!(!found_in(&moved, "bravebot-probe-moved", &recorded()));
    }

    /// A fresh canonical directory under the test scratch area, for the reopen tests below.
    #[cfg(unix)]
    fn reopen_fixture(name: &str) -> PathBuf {
        let directory = crate::testutil::scratch_dir(name);
        std::fs::remove_dir_all(&directory).ok();
        std::fs::create_dir_all(&directory).unwrap();
        directory.canonicalize().unwrap()
    }

    /// SANDBOX-18, TRUST-9: a reopen of a name that now leads to a directory other than the one the
    /// record holds is refused before anything is recorded. The directory is not left out of the
    /// search for programs (SANDBOX-30) and is not opened. Rejects a reopen that records the
    /// directory in the programs list before it compares identities.
    #[cfg(unix)]
    #[test]
    fn a_refused_reopen_leaves_no_programs_entry_and_opens_nothing() {
        let root = reopen_fixture("reopen-refused-root");
        let relinked = reopen_fixture("reopen-refused-relinked");
        let other = reopen_fixture("reopen-refused-other");
        let recorded_for_other = ScratchDirectory::observed(other).unwrap().identity();
        let workspace = Workspace::new(&root).unwrap();

        let refused =
            workspace.reopen_directory(&relinked.display().to_string(), recorded_for_other);

        assert!(
            matches!(refused, Err(WorkspaceError::Invalid { .. })),
            "a name leading to another directory than the recorded one was reopened: {refused:?}"
        );
        assert!(
            !bravebot_sandbox::programs::registered().contains(&relinked),
            "a refused reopen left the directory in the programs list"
        );
        assert!(
            !workspace.added_directories().contains(&relinked),
            "a refused reopen opened the directory"
        );

        let identity = ScratchDirectory::observed(relinked.clone())
            .unwrap()
            .identity();
        workspace
            .reopen_directory(&relinked.display().to_string(), identity)
            .unwrap();
        assert!(
            bravebot_sandbox::programs::registered().contains(&relinked),
            "an accepted reopen did not record the directory"
        );
    }

    /// SANDBOX-18: a directory already open under a name is still refused when the record holds
    /// another identity for it, so a record for one directory cannot be satisfied by a different
    /// directory opened at the same path earlier in the session. Rejects a reopen that returns
    /// early for an open directory without comparing identities.
    #[cfg(unix)]
    #[test]
    fn an_open_directory_is_refused_by_a_reopen_whose_record_holds_another_identity() {
        let root = reopen_fixture("reopen-open-root");
        let open = reopen_fixture("reopen-open-added");
        let other = reopen_fixture("reopen-open-other");
        let recorded_for_other = ScratchDirectory::observed(other).unwrap().identity();
        let workspace = Workspace::new(&root).unwrap();
        workspace
            .open_directory(&open.display().to_string())
            .unwrap();

        let refused = workspace.reopen_directory(&open.display().to_string(), recorded_for_other);

        assert!(
            matches!(refused, Err(WorkspaceError::Invalid { .. })),
            "an open directory was reopened against the identity of another: {refused:?}"
        );
        let refused_for_none = workspace.reopen_directory(&open.display().to_string(), None);
        assert!(
            matches!(refused_for_none, Err(WorkspaceError::Invalid { .. })),
            "an open directory was reopened against a record that held no identity"
        );
        let identity = ScratchDirectory::observed(open.clone()).unwrap().identity();
        workspace
            .reopen_directory(&open.display().to_string(), identity)
            .unwrap();
    }

    /// SANDBOX-30: a session opened in a subdirectory of a checkout also leaves out the checkout, so
    /// a program planted in that checkout's `bin`, first on `PATH`, is not the one started
    /// unconfined. The directory a session opens, adds and moves to each record it. Rejects a
    /// record of the directory alone, which finds the `bin` of the checkout above it, and one that
    /// leaves out more than the checkout, which loses a `bin` outside every checkout.
    #[test]
    fn the_checkout_holding_a_directory_a_session_opens_is_kept_out_of_the_search_for_programs() {
        // Each repository has its own `.git`: `scratch_dir` is under this repository's `target/`, so
        // a fixture with no `.git` of its own would be held by this repository's, which every
        // workspace in the process records.
        let parent = crate::testutil::scratch_dir("programs-checkout");
        let _ = std::fs::remove_dir_all(&parent);
        std::fs::create_dir_all(&parent).expect("scratch");
        let parent = parent.canonicalize().expect("canonical");
        let repository = |name: &str| {
            let repository = parent.join(name);
            for directory in [".git", "bin", "sub"] {
                std::fs::create_dir_all(repository.join(directory)).expect("repository");
            }
            repository
        };
        let opened = repository("opened");
        let added = repository("added");
        let moved = repository("moved");
        let elsewhere = parent.join("elsewhere").join("bin");
        std::fs::create_dir_all(&elsewhere).expect("elsewhere");

        // Only the rows inside the fixture: the record is shared by every test in the process and
        // already holds the checkout above `target/`, which would hide every program planted here.
        let recorded = || -> Vec<PathBuf> {
            bravebot_sandbox::programs::registered()
                .into_iter()
                .filter(|row| row.starts_with(&parent))
                .collect()
        };
        let in_bin = |repository: &Path, program: &str| {
            found_in(&repository.join("bin"), program, &recorded())
        };
        for (repository, program) in [
            (&opened, "bravebot-checkout-opened"),
            (&added, "bravebot-checkout-added"),
            (&moved, "bravebot-checkout-moved"),
        ] {
            assert!(
                in_bin(repository, program),
                "the probe finds {program} before the session opens anything in its checkout"
            );
        }

        let mut workspace = Workspace::new(opened.join("sub")).expect("workspace");
        assert!(
            !in_bin(&opened, "bravebot-checkout-opened"),
            "the bin of the checkout holding the directory the session opened was searched"
        );
        assert!(
            in_bin(&added, "bravebot-checkout-added"),
            "opening one checkout left out another"
        );

        workspace
            .add_directory(&added.join("sub").display().to_string())
            .expect("added");
        assert!(
            !in_bin(&added, "bravebot-checkout-added"),
            "the bin of the checkout holding the directory that was added was searched"
        );
        assert!(
            in_bin(&moved, "bravebot-checkout-moved"),
            "adding one checkout left out another"
        );

        workspace
            .change_root(&moved.join("sub").display().to_string())
            .expect("moved");
        assert!(
            !in_bin(&moved, "bravebot-checkout-moved"),
            "the bin of the checkout holding the directory moved to was searched"
        );

        // A bin outside every checkout is still searched.
        assert!(
            found_in(&elsewhere, "bravebot-checkout-elsewhere", &recorded()),
            "a bin outside every checkout was left out"
        );
    }

    /// CMDLINE-8: the directories a program resolving into may not be taken for the system's are the
    /// working directory and its checkout, each directory added and its checkout, and each directory
    /// the session has left (`/cd`) or closed, since its `bin` stays on `$PATH`. Rejects a set of
    /// the working directory alone, which is the defect; one that forgets a directory once it is left
    /// or closed; and one that holds the directory above the checkout, which would put every
    /// installed `bin` in the set.
    #[test]
    fn the_directories_a_program_may_not_resolve_into_follow_the_session() {
        let parent = crate::testutil::scratch_dir("unproven-directories");
        let _ = std::fs::remove_dir_all(&parent);
        std::fs::create_dir_all(&parent).expect("scratch");
        let parent = parent.canonicalize().expect("canonical");
        let repository = |name: &str| {
            let repository = parent.join(name);
            for directory in [".git", "bin", "sub"] {
                std::fs::create_dir_all(repository.join(directory)).expect("repository");
            }
            repository
        };
        let opened = repository("opened");
        let added = repository("added");
        let moved = repository("moved");

        let mut workspace = Workspace::new(opened.join("sub")).expect("workspace");
        assert_eq!(
            workspace.unproven_directories(),
            [opened.join("sub"), opened.clone()],
            "a session begun in a subdirectory did not hold its checkout"
        );

        workspace
            .add_directory(&added.join("sub").display().to_string())
            .expect("added");
        assert_eq!(
            workspace.unproven_directories(),
            [
                opened.join("sub"),
                opened.clone(),
                added.join("sub"),
                added.clone()
            ],
            "a directory added with /add-dir did not bring its checkout"
        );

        workspace
            .close_added_directory(&added.join("sub").display().to_string())
            .expect("closed");
        let after_closing = workspace.unproven_directories();
        assert!(
            after_closing.contains(&added.join("sub")) && after_closing.contains(&added),
            "a directory closed since was forgotten while its bin may still be on PATH"
        );

        workspace
            .change_root(&moved.join("sub").display().to_string())
            .expect("moved");
        let after_moving = workspace.unproven_directories();
        for held in [
            moved.join("sub"),
            moved.clone(),
            opened.join("sub"),
            opened.clone(),
        ] {
            assert!(
                after_moving.contains(&held),
                "{} was not held after /cd",
                held.display()
            );
        }
        assert!(
            !after_moving.contains(&parent),
            "the directory above the checkouts was held, which refuses every program under it"
        );
    }

    /// CMDLINE-8: a directory a stage was let write with `request_path` is one a program can be put
    /// in, on `$PATH` or not, so it is in the set a program may not resolve into. A directory a stage
    /// was let only read is not, since nothing could have been written there, and a read grant that
    /// a later grant makes a write one is. Rejects a set that leaves out the write grants, which
    /// proves a program in a virtualenv's `bin` outside the project as the system's, and one that
    /// holds read grants too, which refuses every program in a directory the person only let a stage
    /// read.
    #[test]
    fn a_directory_a_stage_was_let_write_is_one_a_program_may_not_resolve_into_and_one_it_was_let_read_is_not()
     {
        let parent = crate::testutil::scratch_dir("unproven-path-reach");
        let _ = std::fs::remove_dir_all(&parent);
        let directories: Vec<PathBuf> = ["root", "written", "read", "upgraded"]
            .into_iter()
            .map(|name| {
                std::fs::create_dir_all(parent.join(name)).expect("scratch");
                parent.join(name).canonicalize().expect("canonical")
            })
            .collect();
        let [root, written, read, upgraded] = &directories[..] else {
            panic!("four directories");
        };
        let workspace = Workspace::new(root).expect("workspace");
        assert!(
            !workspace.unproven_directories().contains(written),
            "the control: the directory is in the set before any grant"
        );

        workspace.grant_path_reach(written.clone(), true, "writes".to_string());
        workspace.grant_path_reach(read.clone(), false, "reads".to_string());
        workspace.grant_path_reach(upgraded.clone(), false, "reads".to_string());
        workspace.grant_path_reach(upgraded.clone(), true, "writes".to_string());

        let held = workspace.unproven_directories();
        assert!(
            held.contains(written),
            "a directory a stage was let write was not held: {held:?}"
        );
        assert!(
            held.contains(upgraded),
            "a read grant a later grant made a write grant was not held: {held:?}"
        );
        assert!(
            !held.contains(read),
            "a directory a stage was let only read was held: {held:?}"
        );
        assert!(held.contains(root), "the working directory was dropped");
    }

    /// CHECKOUT-23. A name the driver recorded for a write is relative to the root it was written
    /// under, so moving the working directory forgets it, as it forgets the directories touched.
    /// Carried under the new root, it would name a file that was never written there.
    #[test]
    fn moving_the_working_directory_forgets_the_writes_recorded_under_the_old_one() {
        let first = crate::testutil::scratch_dir("recorded-writes-first");
        let second = crate::testutil::scratch_dir("recorded-writes-second");
        for directory in [&first, &second] {
            std::fs::create_dir_all(directory).expect("scratch");
        }
        let mut workspace = Workspace::new(&first).expect("workspace");
        workspace.record_write(Some("src/main.rs"), &first.join("src/main.rs"));
        assert!(
            locked(&workspace.kept.working_writes)
                .last
                .contains_key("src/main.rs"),
            "the write was not recorded, so this is not the case under test"
        );

        workspace
            .change_root(&second.display().to_string())
            .expect("moved");

        assert!(
            locked(&workspace.kept.working_writes).last.is_empty(),
            "a name recorded under the old root was kept under the new one"
        );
    }

    /// GROUND-2, GROUND-1. A delegate's own record names a file written in the project by its
    /// spelling, and leaves out one that landed in the session's own directory, whatever name was
    /// typed for it. Rejects a record that does not look at where the write landed, which names the
    /// session-directory file as a write in the project.
    #[cfg(unix)]
    #[test]
    fn a_write_that_landed_in_the_session_directory_is_not_in_the_own_record() {
        let root = reopen_fixture("own-record-root");
        let session = reopen_fixture("own-record-session");
        let mut workspace = Workspace::new(&root).unwrap();
        workspace.open_scratch(ScratchDirectory::observed(session.clone()));
        assert!(
            workspace.reaches_scratch(&session.join("a.rs")),
            "the session directory is not reached, so this is not the case under test"
        );

        workspace.record_write(Some("src/a.rs"), &session.join("a.rs"));
        workspace.record_write(Some("notes.md"), &session.join("notes.md"));
        assert_eq!(
            workspace.own_writes(),
            super::checkouts::Candidates::default(),
            "a write in the session directory was recorded as a write in the project"
        );

        workspace.record_write(Some("src/a.rs"), &root.join("src/a.rs"));
        let own = workspace.own_writes();
        assert_eq!(
            own.named.iter().map(String::as_str).collect::<Vec<_>>(),
            ["src/a.rs"]
        );
        assert_eq!(own.referenced, 0);
        for directory in [root, session] {
            std::fs::remove_dir_all(directory).ok();
        }
    }

    /// GROUND-2. A write through a reference has no name typed, so it is counted and names
    /// nothing. Rejects a record that also puts a name for it in the named set, which the finished
    /// note would then report as a file the delegate named.
    #[cfg(unix)]
    #[test]
    fn a_write_through_a_reference_is_counted_and_names_no_file() {
        let root = reopen_fixture("own-record-reference");
        let workspace = Workspace::new(&root).unwrap();

        workspace.record_write(None, &root.join("src/a.rs"));

        let own = workspace.own_writes();
        assert_eq!(own.referenced, 1);
        assert!(
            own.named.is_empty(),
            "a write through a reference named a file: {:?}",
            own.named
        );
        std::fs::remove_dir_all(root).ok();
    }

    /// GROUND-2. A delegate's workspace starts with a record of its own, and its parent's record
    /// is neither carried into it nor shared with it. Rejects a `with_delegate_scratch` that keeps
    /// the clone's handle on the parent's record, which gives the delegate the parent's writes and
    /// the parent the delegate's.
    #[cfg(unix)]
    #[test]
    fn a_delegates_workspace_keeps_its_own_record_of_writes_apart_from_its_parents() {
        let root = reopen_fixture("own-record-delegate");
        let parent = Workspace::new(&root).unwrap();
        parent.record_write(Some("src/a.rs"), &root.join("src/a.rs"));
        assert_eq!(parent.own_writes().named.len(), 1);

        let child = parent.clone().with_delegate_scratch(None);
        assert_eq!(
            child.own_writes(),
            super::checkouts::Candidates::default(),
            "a delegate began with its parent's record"
        );
        child.record_write(Some("src/b.rs"), &root.join("src/b.rs"));
        child.record_write(None, &root.join("c.rs"));

        let kept = parent.own_writes();
        assert_eq!(
            kept.named.iter().map(String::as_str).collect::<Vec<_>>(),
            ["src/a.rs"],
            "the parent's record took on the delegate's writes"
        );
        assert_eq!(kept.referenced, 0);
        assert_eq!(child.own_writes().named.len(), 1);
        std::fs::remove_dir_all(root).ok();
    }

    /// GROUND-2, CHECKOUT-18. A file a `run` line's program left is recorded as the checkout and the
    /// working tree's touches are, and is not in the workspace's own record of what its turn wrote
    /// to a file tool. Rejects a record that names it or counts it as written through a reference.
    #[cfg(unix)]
    #[test]
    fn a_write_beyond_the_own_record_is_touched_and_never_named() {
        let root = reopen_fixture("own-record-beyond");
        let workspace = Workspace::new(&root).unwrap();
        workspace.record_write_beyond_own(Some("out.txt"));
        assert_eq!(
            workspace.own_writes(),
            super::checkouts::Candidates::default()
        );
        assert!(
            locked(&workspace.kept.working_writes)
                .last
                .contains_key("out.txt"),
            "the write was not recorded where a write is, so this is not the case under test"
        );
        std::fs::remove_dir_all(root).ok();
    }

    /// SANDBOX-28: reach is held by the workspace, in the order it was given and numbered from one,
    /// shared by a clone (a delegate's view), upgraded and never downgraded by a second grant, and
    /// ended by number. A number that names no row ends nothing.
    #[test]
    fn path_reach_is_numbered_shared_upgraded_and_ended() {
        let workspace = {
            let root = crate::testutil::scratch_dir("path-reach-held");
            std::fs::create_dir_all(&root).expect("scratch");
            Workspace::new(root).expect("workspace")
        };
        let clone = workspace.clone();
        assert!(workspace.path_reach().is_empty());

        workspace.grant_path_reach(PathBuf::from("/data/a"), false, "reads a".to_string());
        clone.grant_path_reach(PathBuf::from("/data/b"), true, "writes b".to_string());
        workspace.grant_path_reach(PathBuf::from("/data/a"), true, "now writes a".to_string());
        workspace.grant_path_reach(PathBuf::from("/data/b"), false, "reads b".to_string());

        let held = clone.path_reach();
        assert_eq!(held.len(), 2);
        assert_eq!(
            (held[0].path.as_path(), held[0].write, held[0].why.as_str()),
            (Path::new("/data/a"), true, "now writes a")
        );
        assert!(held[1].write, "a later read-only grant downgraded a write");

        assert!(workspace.end_path_reach(0).is_none());
        assert!(workspace.end_path_reach(3).is_none());
        assert_eq!(workspace.path_reach().len(), 2);
        let ended = workspace.end_path_reach(1).expect("the first row");
        assert_eq!(ended.path, Path::new("/data/a"));
        assert_eq!(clone.path_reach().len(), 1);
        assert_eq!(clone.path_reach()[0].path, Path::new("/data/b"));
    }

    /// SANDBOX-28: a second grant for a name whose directory was replaced gives the access that
    /// request asked for and not the write given for the old directory. The control is a second
    /// read on the directory still there, which keeps the write. The regression it rejects is
    /// OR-ing the new access into the old row whatever the identity, which gave the replacement
    /// directory a write the person never answered a question about.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_read_granted_for_a_replaced_directory_does_not_inherit_the_write_given_to_the_old_one() {
        let top = crate::testutil::scratch_dir("path-reach-replaced");
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("root")).expect("scratch");
        std::fs::create_dir_all(top.join("P")).expect("directory");
        let top = top.canonicalize().expect("canonical");
        let workspace = Workspace::new(top.join("root")).expect("workspace");
        let p = top.join("P");

        workspace.grant_path_reach(p.clone(), true, "writes".to_string());
        workspace.grant_path_reach(p.clone(), false, "reads".to_string());
        assert!(
            workspace.path_reach()[0].write,
            "the control: a read granted beside a write held on the same directory took the write away"
        );

        std::fs::rename(&p, top.join("P.old")).expect("moved aside");
        std::fs::create_dir(&p).expect("another directory");
        workspace.grant_path_reach(p.clone(), false, "reads".to_string());

        let held = workspace.path_reach();
        assert_eq!(held.len(), 1, "a second row was made for the same name");
        assert!(
            !held[0].write,
            "a read granted for a replaced directory inherited the write given to the old one"
        );
        assert_eq!(
            held[0].identity,
            PathReach::identity_at(&p),
            "the row was not bound to the directory now at the name"
        );
        assert!(
            held[0].stands(None, None),
            "the row for the directory the person was asked about does not stand"
        );
    }

    /// SANDBOX-28: a grant is bound to the directory seen when the question was drawn. When a
    /// different directory is at the name by the time the yes is recorded, the row names the one
    /// shown and so stands for no later stage, and a write held for the directory shown is not
    /// carried to the other. The regression it rejects: reading the identity again at the yes,
    /// which binds the person's answer to a directory they were not shown.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_yes_is_bound_to_the_directory_seen_when_the_question_was_drawn() {
        let top = crate::testutil::scratch_dir("path-reach-drawn");
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("root")).expect("scratch");
        std::fs::create_dir_all(top.join("P")).expect("directory");
        let top = top.canonicalize().expect("canonical");
        let workspace = Workspace::new(top.join("root")).expect("workspace");
        let p = top.join("P");

        let seen = PathReach::identity_at(&p);
        assert!(seen.is_some(), "the fixture must read an identity");
        std::fs::rename(&p, top.join("P.old")).expect("moved aside");
        std::fs::create_dir(&p).expect("another directory");
        workspace.grant_path_reach_seen(p.clone(), true, "writes".to_string(), seen);

        let held = workspace.path_reach();
        assert_eq!(held[0].identity, seen);
        assert!(
            !held[0].stands(None, None),
            "a yes for the directory shown stood for the one put there after"
        );
    }

    /// SANDBOX-28: a row granted while nothing was at the name has no identity. A later grant that
    /// finds a directory there is a grant for another thing than the one the row was for, so it
    /// gives its own access and the write is not carried over. Two grants that both find nothing
    /// still add up, as `path_reach_is_numbered_shared_upgraded_and_ended` holds. The regression it
    /// rejects: treating an identity found where there was none as unchanged.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_read_granted_once_a_directory_exists_does_not_inherit_a_write_granted_before_it_did() {
        let top = crate::testutil::scratch_dir("path-reach-made-later");
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("root")).expect("scratch");
        let top = top.canonicalize().expect("canonical");
        let workspace = Workspace::new(top.join("root")).expect("workspace");
        let p = top.join("P");

        workspace.grant_path_reach(p.clone(), true, "writes".to_string());
        assert_eq!(workspace.path_reach()[0].identity, None, "the fixture");
        std::fs::create_dir(&p).expect("directory made later");
        workspace.grant_path_reach(p.clone(), false, "reads".to_string());

        assert!(
            !workspace.path_reach()[0].write,
            "a read granted for a directory made later inherited a write granted for nothing"
        );
    }

    /// SANDBOX-28: reach lasts for the session. A workspace opened afresh holds none, and moving the
    /// root does not carry it into a different tree or drop it.
    #[test]
    fn a_new_workspace_holds_no_path_reach() {
        let first = {
            let root = crate::testutil::scratch_dir("path-reach-first");
            std::fs::create_dir_all(&root).expect("scratch");
            Workspace::new(root).expect("workspace")
        };
        first.grant_path_reach(PathBuf::from("/data/a"), true, "x".to_string());
        let second = {
            let root = crate::testutil::scratch_dir("path-reach-second");
            std::fs::create_dir_all(&root).expect("scratch");
            Workspace::new(root).expect("workspace")
        };
        assert!(second.path_reach().is_empty());
    }

    #[test]
    fn a_session_keeps_its_fetch_hosts_across_cd_and_forgets_them_when_it_ends() {
        // FETCH-3: `/clear` and a resume end the session's kept hosts, on every clone a session
        // was handed, and `/cd` leaves them, since the key is a host name and not a directory.
        let root = crate::testutil::scratch_dir("fetch-hosts-forgotten");
        let elsewhere = crate::testutil::scratch_dir("fetch-hosts-forgotten-elsewhere");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        let mut workspace = Workspace::new(&root).unwrap();
        let handed_on = workspace.clone();

        workspace.keep_fetch_host("docs.example.com");
        assert!(handed_on.fetch_host_kept("docs.example.com"));
        assert!(!handed_on.fetch_host_kept("example.com"));
        assert_eq!(handed_on.kept_fetch_hosts(), vec!["docs.example.com"]);
        workspace.end_session();
        assert!(
            !handed_on.fetch_host_kept("docs.example.com"),
            "the next session kept a host for fetching"
        );

        workspace.keep_fetch_host("docs.example.com");
        workspace
            .change_root(&elsewhere.display().to_string())
            .unwrap();
        assert!(
            workspace.fetch_host_kept("docs.example.com"),
            "a host kept for fetching was forgotten after `/cd`"
        );

        workspace.forget_reach_and_hosts();
        assert!(
            workspace.kept_fetch_hosts().is_empty(),
            "a branch kept a host for fetching"
        );
    }

    /// SANDBOX-24 and SANDBOX-28: the reach and the host answers belong to the session that was
    /// asked, so one that ends inside this process takes them with it, and the directories it
    /// opened by name. A yes and a no are both asked about again, and the clone `/resume` hands to
    /// the next session sees none of them.
    #[test]
    fn a_session_ending_in_this_process_takes_its_reach_and_host_answers_with_it() {
        let root = crate::testutil::scratch_dir("reach-and-hosts-forgotten");
        let opened = crate::testutil::scratch_dir("reach-and-hosts-forgotten-opened");
        std::fs::create_dir_all(&root).expect("scratch");
        std::fs::create_dir_all(&opened).expect("scratch");
        let mut workspace = Workspace::new(root).expect("workspace");
        let handed_on = workspace.clone();
        let hosts = |names: &[&str]| names.iter().map(|h| h.to_string()).collect::<Vec<_>>();
        workspace
            .add_directory(opened.to_str().expect("utf-8 path"))
            .expect("a directory to open");
        workspace.grant_path_reach(PathBuf::from("/data/in"), true, "reads in".to_string());
        workspace.grant_hosts(&hosts(&["yes.example"]));
        workspace.decline_hosts(&hosts(&["no.example"]));
        assert!(
            handed_on
                .unanswered_hosts(&hosts(&["yes.example", "no.example"]))
                .is_empty(),
            "the fixture must hold both answers"
        );
        assert!(
            !handed_on.added_directories().is_empty(),
            "the fixture must hold a directory opened by name"
        );

        workspace.end_session();

        assert!(
            handed_on.added_directories().is_empty(),
            "the next session kept a directory opened by name"
        );
        assert!(
            handed_on.path_reach().is_empty(),
            "the next session kept a path programs were let reach"
        );
        assert!(
            handed_on.granted_hosts().is_empty(),
            "the next session kept a host that was allowed"
        );
        assert_eq!(
            handed_on.unanswered_hosts(&hosts(&["yes.example", "no.example"])),
            hosts(&["yes.example", "no.example"]),
            "the next session kept a host answer, a no included"
        );
        std::fs::remove_dir_all(&opened).ok();
    }

    /// SANDBOX-24: a host answer is held by the workspace and shared by a clone (a delegate's view).
    /// A yes is held once, in the order given; a no is remembered so the host is not asked about
    /// again; a later yes lifts the no; a host not answered is still unanswered.
    #[test]
    fn host_answers_are_shared_remembered_and_lifted_by_a_yes() {
        let workspace = {
            let root = crate::testutil::scratch_dir("host-grants-held");
            std::fs::create_dir_all(&root).expect("scratch");
            Workspace::new(root).expect("workspace")
        };
        let clone = workspace.clone();
        let names = |hosts: &[&str]| hosts.iter().map(|h| h.to_string()).collect::<Vec<_>>();
        assert!(workspace.granted_hosts().is_empty());

        workspace.grant_hosts(&names(&["b.example", "a.example"]));
        clone.grant_hosts(&names(&["b.example"]));
        clone.decline_hosts(&names(&["c.example"]));
        assert_eq!(
            workspace.granted_hosts(),
            names(&["b.example", "a.example"])
        );

        let asked = names(&["a.example", "c.example", "d.example"]);
        assert_eq!(workspace.unanswered_hosts(&asked), names(&["d.example"]));

        workspace.grant_hosts(&names(&["c.example"]));
        assert_eq!(clone.unanswered_hosts(&asked), names(&["d.example"]));
        assert_eq!(
            clone.granted_hosts(),
            names(&["b.example", "a.example", "c.example"])
        );
    }

    /// SANDBOX-24: an answer lasts for the session. A workspace opened afresh holds none.
    #[test]
    fn a_new_workspace_holds_no_host_answers() {
        let first = {
            let root = crate::testutil::scratch_dir("host-grants-first");
            std::fs::create_dir_all(&root).expect("scratch");
            Workspace::new(root).expect("workspace")
        };
        first.grant_hosts(&["a.example".to_string()]);
        first.decline_hosts(&["b.example".to_string()]);
        let second = {
            let root = crate::testutil::scratch_dir("host-grants-second");
            std::fs::create_dir_all(&root).expect("scratch");
            Workspace::new(root).expect("workspace")
        };
        assert!(second.granted_hosts().is_empty());
        assert_eq!(
            second.unanswered_hosts(&["b.example".to_string()]),
            vec!["b.example".to_string()]
        );
    }

    /// A read that asks for more than a page and one that names no limit return the same lines, and
    /// so are the same window: told apart, the second of two reads of one page would be sent again
    /// for a limit the first did not spell.
    #[test]
    fn requests_that_come_to_the_same_lines_are_one_window() {
        assert_eq!(window_of(1, usize::MAX), window_of(0, MAX_PAGE_LINES + 7));
        assert_ne!(window_of(1, usize::MAX), window_of(1, 10));
        assert_ne!(window_of(1, usize::MAX), window_of(2, usize::MAX));
    }

    /// A filesystem that holds the paths it is given, on volume 1, each its own file, and answers
    /// to the other spelling of a name when `folds` says the volume does.
    fn volume(paths: &[&str], folds: bool) -> impl Fn(&Path) -> io::Result<FileId> {
        let held: HashMap<String, usize> = paths
            .iter()
            .enumerate()
            .map(|(n, p)| (p.to_lowercase(), n))
            .collect();
        let exact: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
        move |path| {
            let spelled = path.to_string_lossy().into_owned();
            let found = if folds {
                held.get(&spelled.to_lowercase()).copied()
            } else {
                exact.iter().position(|p| *p == spelled)
            };
            found
                .map(|n| FileId {
                    volume: 1,
                    file: n.to_string(),
                })
                .ok_or_else(|| io::ErrorKind::NotFound.into())
        }
    }

    const TREE: &[&str] = &["/", "/Users", "/Users/me", "/Users/me/Proj"];

    /// A probe of a filesystem that reports no casefold flags, such as a volume that folds as a
    /// whole or a host with no way of reading one.
    fn no_flags(_: &Path) -> Option<bool> {
        None
    }

    /// A filesystem that holds the paths it is given, each its own file on volume 1, where only the
    /// directories in `folding` answer to the other spelling of a name inside them, as ext4 does
    /// for a directory with the casefold flag. The second function is the flag of each directory.
    #[allow(
        clippy::type_complexity,
        reason = "a pair of closures a test names once"
    )]
    fn per_directory(
        paths: &'static [&'static str],
        folding: &'static [&'static str],
    ) -> (
        impl Fn(&Path) -> io::Result<FileId>,
        impl Fn(&Path) -> Option<bool>,
    ) {
        let folds_in = move |directory: Option<&Path>| {
            directory.is_some_and(|directory| folding.contains(&directory.to_str().unwrap_or("")))
        };
        let id = move |path: &Path| {
            let spelled = path.to_string_lossy().into_owned();
            let folds = folds_in(path.parent());
            paths
                .iter()
                .position(|held| {
                    *held == spelled || (folds && held.to_lowercase() == spelled.to_lowercase())
                })
                .map(|n| FileId {
                    volume: 1,
                    file: n.to_string(),
                })
                .ok_or_else(|| io::ErrorKind::NotFound.into())
        };
        let flag = move |directory: &Path| Some(folds_in(Some(directory)));
        (id, flag)
    }

    const MIXED: &[&str] = &["/", "/home", "/home/me", "/home/me/Workspace"];
    const WORKSPACE: &str = "/home/me/Workspace";

    /// Whether a deny rule for `.env` refuses `.ENV` when the rules are read with `answer` as the
    /// case answer, the way a session reads them.
    fn deny_env_covers_upper_case(answer: bool) -> bool {
        use bravebot_core::permissions::{Anchors, Decision, Permissions, Ruling, Subject};
        let anchors = Anchors {
            folds_case: answer,
            ..Anchors::none()
        };
        let (permissions, rejected) =
            Permissions::parse(&["Read(.env)".to_string()], &[], &[], &anchors);
        assert!(rejected.is_empty());
        assert_eq!(
            permissions.for_path(Subject::Read, ".env"),
            Decision::Ruled(Ruling::Deny)
        );
        permissions.for_path(Subject::Read, ".ENV") == Decision::Ruled(Ruling::Deny)
    }

    /// ext4 sets case folding per directory. A workspace carrying the flag inside an ordinary
    /// parent opens `.ENV` as `.env`, so the answer is that it folds, and a deny rule for `.env`
    /// refuses `.ENV`. The name of the workspace is looked up in the parent, which keeps the
    /// spellings apart, and is not evidence for the names inside the workspace.
    #[test]
    fn a_workspace_that_folds_inside_a_parent_that_does_not_folds_case() {
        let (id, flag) = per_directory(MIXED, &[WORKSPACE]);
        let answer = folds_case_by(Path::new(WORKSPACE), &id, &flag);
        assert_eq!(answer, Some(true));
        assert!(deny_env_covers_upper_case(answer.unwrap()));
    }

    /// The other two layouts keep their answers: both directories folding folds, and neither
    /// folding does not.
    #[test]
    fn the_other_layouts_of_the_casefold_flag_keep_their_answers() {
        let (id, flag) = per_directory(MIXED, &["/home/me", WORKSPACE]);
        assert_eq!(folds_case_by(Path::new(WORKSPACE), &id, &flag), Some(true));

        let (id, flag) = per_directory(MIXED, &[]);
        let answer = folds_case_by(Path::new(WORKSPACE), &id, &flag);
        assert_eq!(answer, Some(false));
        assert!(!deny_env_covers_upper_case(answer.unwrap()));
    }

    /// The opposite direction. A parent carrying the flag and an ordinary workspace inside it: the
    /// name of the workspace folds in the parent, and the names inside the workspace do not, so a
    /// rule about `Docs` decides nothing about `docs`.
    #[test]
    fn a_workspace_that_does_not_fold_inside_a_parent_that_does_does_not_fold_case() {
        let (id, flag) = per_directory(MIXED, &["/home/me"]);
        assert_eq!(folds_case_by(Path::new(WORKSPACE), &id, &flag), Some(false));
    }

    /// A filesystem that reports no flag for the workspace is read by the lookup of its name, as a
    /// volume that folds as a whole answers.
    #[test]
    fn a_filesystem_with_no_flags_is_read_by_the_lookup_of_the_name() {
        let (id, _) = per_directory(MIXED, &["/home/me"]);
        assert_eq!(
            folds_case_by(Path::new(WORKSPACE), &id, &no_flags),
            Some(true)
        );
    }

    /// TRUST-2 and TRUST-4: the trust map, the writer reservation and the memory record all take
    /// the one answer for the workspace, so on each layout of the casefold flag a file untrusted as
    /// `.env` is untrusted as `.ENV` exactly where the workspace opens them as one file. The
    /// expected answer is written from the layout (does the workspace carry the flag), and not read
    /// from the code under test. A workspace without the flag inside a parent with it is the
    /// layout where folding would widen a trust of `Docs` to a different file called `docs`.
    #[test]
    fn the_trust_map_the_writer_reservation_and_the_memory_record_follow_the_workspace_s_own_casefold_flag()
     {
        let layouts: [(&str, &'static [&'static str], bool); 4] = [
            (
                "ordinary parent, workspace with the flag",
                &[WORKSPACE],
                true,
            ),
            (
                "parent and workspace with the flag",
                &["/home/me", WORKSPACE],
                true,
            ),
            (
                "parent with the flag, ordinary workspace",
                &["/home/me"],
                false,
            ),
            ("ordinary parent, ordinary workspace", &[], false),
        ];
        for (number, (layout, folding, folds)) in layouts.into_iter().enumerate() {
            let (id, flag) = per_directory(MIXED, folding);
            let answer = folds_case_by(Path::new(WORKSPACE), &id, &flag);
            assert_eq!(answer, Some(folds), "{layout}");

            let store = bravebot_core::TrustStore::new(key_of(Path::new(WORKSPACE)))
                .folding_case(folds_case_by(Path::new(WORKSPACE), &id, &flag).unwrap_or(false));
            assert_consumers_follow(store, WORKSPACE, folds, layout, number);
        }
    }

    /// What TRUST-2 and TRUST-4 promise for a workspace at `workspace` whose map is `store`: a file
    /// untrusted as `.env` is untrusted as `.ENV`, a trust of `Docs` reaches `docs`, a second
    /// writer under the other spelling is refused, and a memory written under one spelling is
    /// recorded under the other, each exactly where `folds` says the workspace holds the two as one
    /// file. `folds` is written from the layout and not read from the code under test.
    fn assert_consumers_follow(
        mut store: bravebot_core::TrustStore,
        workspace: &str,
        folds: bool,
        layout: &str,
        number: usize,
    ) {
        use bravebot_core::Integrity;
        use bravebot_core::file_authority::FileAuthority;

        store.distrust(".env");
        store.trust("Docs");
        assert_eq!(
            store.integrity_of(".ENV"),
            folds.then_some(Integrity::Untrusted),
            "the map reads .ENV as the file distrusted as .env: {layout}"
        );
        assert_eq!(
            store.integrity_of("docs"),
            folds.then_some(Integrity::Trusted),
            "the map trusts docs on the strength of Docs only where they are one file: {layout}"
        );

        let authority = FileAuthority::new(store);
        let capture = authority.capture();
        let first = capture.begin(".env");
        assert!(first.is_some(), "{layout}");
        assert_eq!(
            capture.begin(".ENV").is_none(),
            folds,
            "a second writer under the other spelling is refused only where they are one file: {layout}"
        );
        drop(first);
        drop(capture);

        let home = crate::testutil::scratch_dir(&format!("trust-case-answer-memory-{number}"));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let key = format!("{workspace}/.Bravebot/memory/NOTES.md");
        crate::memory::record_before_write(Some(&home), &key, &folds.into()).unwrap();
        // The record is kept under the directory as the volume spells it through every link,
        // which differs from the literal path where a parent is a link, as `/home` is on macOS.
        let spelled = crate::workspace::on_disk(workspace).unwrap_or_else(|| workspace.to_string());
        let recorded = crate::memory::Record::new(&home, &spelled).paths();
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(
            recorded,
            if folds {
                vec![format!("{spelled}/.bravebot/memory/notes.md")]
            } else {
                Vec::new()
            },
            "a memory is recorded under another case only where they are one file: {layout}"
        );
    }

    /// TRUST-2: where the filesystem cannot be asked, the trust map, the writer reservation and the
    /// memory record read the workspace as one that might fold. A file untrusted as `.env` is then
    /// untrusted as `.ENV`, a second writer under the other case is refused, and a memory written
    /// under one case is recorded under the other, while a trust of `Docs` stays about `Docs`. The
    /// expected values are written from what a refusal may cost and a grant may widen, and not read
    /// from the code under test.
    #[test]
    fn a_workspace_whose_volume_cannot_be_asked_distrusts_folds_and_grants_none() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CaseFolding, Integrity};

        let nothing =
            |_: &Path| -> io::Result<FileId> { Err(io::ErrorKind::PermissionDenied.into()) };
        let answer = folds_case_by(Path::new(WORKSPACE), &nothing, &no_flags);
        assert_eq!(answer, None);
        let case = CaseFolding::from_answer(answer);
        assert_eq!(case, CaseFolding::Unknown);

        let mut store =
            bravebot_core::TrustStore::new(key_of(Path::new(WORKSPACE))).with_case_folding(case);
        store.distrust(".env");
        store.trust("Docs");
        assert_eq!(
            store.integrity_of(".ENV"),
            Some(Integrity::Untrusted),
            "a file untrusted as .env was read as trusted as .ENV"
        );
        assert_eq!(
            store.integrity_of("docs"),
            None,
            "a trust of Docs reached docs where the volume could not be asked"
        );

        let authority = FileAuthority::new(store);
        let capture = authority.capture();
        let first = capture.begin(".env");
        assert!(first.is_some());
        assert!(
            capture.begin(".ENV").is_none(),
            "a second writer under the other case entered"
        );
        drop(first);
        drop(capture);

        let home = crate::testutil::scratch_dir("trust-case-unaskable-memory");
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let key = format!("{WORKSPACE}/.Bravebot/memory/NOTES.md");
        crate::memory::record_before_write(Some(&home), &key, &case.into()).unwrap();
        let spelled = crate::workspace::on_disk(WORKSPACE).unwrap_or_else(|| WORKSPACE.to_string());
        let recorded = crate::memory::Record::new(&home, &spelled).paths();
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(
            recorded,
            vec![format!("{spelled}/.bravebot/memory/notes.md")],
            "a memory written under one case was not recorded under the other"
        );
    }

    /// A directory of the stand-in filesystem is asked as `per_directory`'s flag answers it: a
    /// key naming no root is below `WORKSPACE`.
    struct Flags<F>(F);

    impl<F: Fn(&Path) -> Option<bool> + Send + Sync> bravebot_core::trust::DirectoryCase for Flags<F> {
        fn folding_in(&self, directory: &str) -> bravebot_core::CaseFolding {
            let path = match directory {
                "" => PathBuf::from(WORKSPACE),
                full if full.starts_with('/') => PathBuf::from(full),
                below => Path::new(WORKSPACE).join(below),
            };
            bravebot_core::CaseFolding::from_answer((self.0)(&path))
        }
    }

    /// A map and a source for the layout where the workspace root keeps case (or folds, as
    /// `root_folds` says) and only the directories in `folding` fold.
    fn mixed_source(
        root_folds: bool,
        folding: &'static [&'static str],
    ) -> bravebot_core::trust::CaseSource {
        let (_, flag) = per_directory(MIXED, folding);
        let root_folds = move |path: &Path| match path == Path::new(WORKSPACE) {
            true => Some(root_folds),
            false => flag(path),
        };
        bravebot_core::trust::CaseSource::asked(Flags(root_folds))
    }

    const BELOW: &[&str] = &[
        "/home/me/Workspace/D",
        "/home/me/Workspace/D/.bravebot",
        "/home/me/Workspace/D/.bravebot/memory",
        "/home/me/Workspace/D/.Bravebot",
        "/home/me/Workspace/D/.Bravebot/memory",
    ];

    /// What a memory written as `.../D/.Bravebot/memory/NOTES.md` records, under `source`, as the
    /// directory is spelled on this host and the names recorded under it.
    fn recorded_for_d(source: &bravebot_core::trust::CaseSource, name: &str) -> Vec<String> {
        let home = crate::testutil::scratch_dir(&format!("trust-case-subdir-{name}"));
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(&home).unwrap();
        let key = format!("{WORKSPACE}/D/.Bravebot/memory/NOTES.md");
        crate::memory::record_before_write(Some(&home), &key, source).unwrap();
        let directory = format!("{WORKSPACE}/D");
        let spelled = crate::workspace::on_disk(&directory).unwrap_or(directory);
        let recorded = crate::memory::Record::new(&home, &spelled).paths();
        let _ = std::fs::remove_dir_all(&home);
        recorded
            .into_iter()
            .map(|path| path.strip_prefix(&spelled).unwrap_or(&path).to_string())
            .collect()
    }

    /// TRUST-2: a memory written under `D` is spelled by the answer for the directory each name is
    /// looked up in. Where `D` folds under a root that keeps case, `D/.Bravebot/memory/NOTES.md` is
    /// the memory `notes` and is recorded; where `D` keeps under a root that folds, it is another
    /// file and nothing is. Rejects the root's answer for every segment, which reads both wrongly.
    #[test]
    fn a_memory_under_a_subdirectory_is_recorded_by_that_directorys_answer() {
        let folding = mixed_source(false, BELOW);
        assert_eq!(
            recorded_for_d(&folding, "folds"),
            ["/.bravebot/memory/notes.md"],
            "D folds and the root keeps: the other spelling is the same file"
        );
        let keeping = mixed_source(true, &[]);
        assert!(
            recorded_for_d(&keeping, "keeps").is_empty(),
            "D keeps and the root folds: the other spelling is another file"
        );
    }

    /// TRUST-4: a writer holding `D/.env` refuses a second writer to `D/.ENV` where `D` folds and
    /// the root keeps, and does not where `D` keeps and the root folds. Rejects the root's answer
    /// for every segment.
    #[test]
    fn a_writer_reservation_under_a_subdirectory_follows_that_directorys_answer() {
        use bravebot_core::file_authority::FileAuthority;
        for (root_folds, folding, second_refused) in [(false, BELOW, true), (true, &[][..], false)]
        {
            let source = mixed_source(root_folds, folding);
            let mut store = bravebot_core::TrustStore::new(key_of(Path::new(WORKSPACE)));
            store = store.with_case_source(source);
            let authority = FileAuthority::new(store);
            let capture = authority.capture();
            let first = capture.begin("D/.env");
            assert!(first.is_some());
            assert_eq!(
                capture.begin("D/.ENV").is_none(),
                second_refused,
                "root folds: {root_folds}"
            );
            drop(first);
        }
    }

    /// TRUST-2: a file untrusted as `D/.env` is untrusted as `D/.ENV` where `D` folds and the
    /// workspace keeps, and is read as trusted where `D` keeps and the workspace folds. A trust of
    /// `D/Docs` reaches `D/docs` only where `D` folds, so a trust is never widened to another file.
    /// Rejects the workspace's answer for every directory, which reads both layouts the wrong way.
    #[test]
    fn the_trust_map_follows_the_casefold_flag_of_the_directory_below_the_workspace() {
        use crate::testutil::directory_case::{ROOT_FOLDS_D_KEEPS, ROOT_KEEPS_D_FOLDS};
        use bravebot_core::Integrity;
        for layout in [ROOT_KEEPS_D_FOLDS, ROOT_FOLDS_D_KEEPS] {
            let folds = layout.d_folds;
            let mut store = bravebot_core::TrustStore::new(key_of(Path::new(WORKSPACE)))
                .with_case_source(layout.source(WORKSPACE));
            store.distrust("D/.env");
            store.trust("D/Docs");
            assert_eq!(
                store.integrity_of("D/.env"),
                Some(Integrity::Untrusted),
                "{}: the name it was written with",
                layout.name
            );
            assert_eq!(
                store.integrity_of("D/.ENV"),
                folds.then_some(Integrity::Untrusted),
                "{}: D/.ENV and the distrust of D/.env",
                layout.name
            );
            assert_eq!(
                store.integrity_of("D/docs"),
                folds.then_some(Integrity::Trusted),
                "{}: D/docs and the trust of D/Docs",
                layout.name
            );
        }
    }

    /// A directory that does not exist cannot be asked, and the map made for it says so.
    #[test]
    fn a_trust_store_for_a_directory_that_cannot_be_asked_says_so() {
        let root = crate::testutil::scratch_dir("Volume-Case-Unaskable");
        let _ = std::fs::remove_dir_all(&root);
        let missing = root.join("does-not-exist");
        assert_eq!(
            volume_case_folding(&missing),
            bravebot_core::CaseFolding::Unknown
        );
        let store = trust_store(&missing);
        assert!(!store.folds_case());
        assert!(store.case_folding().restricts());
    }

    /// Set or clear the casefold flag of the empty directory `directory`. `false` where the host
    /// refuses. A flag that is already as wanted is not written, so a host that cannot hold the
    /// flag still builds the layouts that need none.
    #[cfg(target_os = "linux")]
    fn set_casefold_flag(directory: &Path, on: bool) -> bool {
        use rustix::fs::{IFlags, Mode, OFlags};
        /// `FS_CASEFOLD_FL`, which `IFlags` has no name for.
        const FS_CASEFOLD_FL: u32 = 0x4000_0000;
        let Ok(held) = rustix::fs::open(
            directory,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        ) else {
            return false;
        };
        let Ok(current) = rustix::fs::ioctl_getflags(&held) else {
            return false;
        };
        let wanted = match on {
            true => current.bits() | FS_CASEFOLD_FL,
            false => current.bits() & !FS_CASEFOLD_FL,
        };
        wanted == current.bits()
            || rustix::fs::ioctl_setflags(&held, IFlags::from_bits_retain(wanted)).is_ok()
    }

    /// Real directories with the casefold flag set on the workspace and on the directory above it in
    /// each of the four ways, which no stand-in for the filesystem replaces. The filesystem is asked
    /// about each layout before anything is read from the code under test, so a fixture that did not
    /// produce the layout it names fails there. A layout the host cannot build is skipped: it needs
    /// ext4 or f2fs with casefold, an empty directory and the privilege `chattr +F` takes, and no
    /// host is assumed to have that. The one with no flag on either level runs everywhere.
    ///
    /// The faults this rejects: the answer of the workspace's name in its parent used for the names
    /// inside it (wrong for the first and third layouts), a map that keeps `.env` and `.ENV` apart
    /// where the workspace folds, and one that folds `Docs` into `docs` where it does not.
    #[cfg(target_os = "linux")]
    #[test]
    fn real_directories_with_the_casefold_flag_set_per_level_give_the_map_the_workspace_s_answer() {
        // (name, the parent has the flag, the workspace has it)
        let layouts = [
            ("ordinary-parent-casefold-workspace", false, true),
            ("casefold-parent-casefold-workspace", true, true),
            ("casefold-parent-ordinary-workspace", true, false),
            ("ordinary-parent-ordinary-workspace", false, false),
        ];
        let base = crate::testutil::scratch_dir("casefold-real-layouts");
        for (number, (name, parent_folds, folds)) in layouts.into_iter().enumerate() {
            let top = base.join(name);
            let _ = std::fs::remove_dir_all(&top);
            let parent = top.join("Parent");
            std::fs::create_dir_all(&parent).unwrap();
            if !set_casefold_flag(&parent, parent_folds) {
                eprintln!("skipped {name}: this filesystem cannot set the casefold flag");
                let _ = std::fs::remove_dir_all(&top);
                continue;
            }
            // A directory made inside one with the flag inherits it, so the flag is cleared as well
            // as set, and only on the empty directory.
            let workspace = parent.join("Workspace");
            std::fs::create_dir(&workspace).unwrap();
            if !set_casefold_flag(&workspace, folds) {
                eprintln!("skipped {name}: this filesystem cannot set the casefold flag");
                let _ = std::fs::remove_dir_all(&top);
                continue;
            }
            let root = workspace.canonicalize().unwrap();

            // The oracle is the filesystem, asked with names of the test's own: inside the
            // workspace for the names the map is about, and in its parent for the name the old
            // probe asked about.
            std::fs::write(root.join(".env"), b"").unwrap();
            assert_eq!(
                root.join(".ENV").exists(),
                folds,
                "{name}: the workspace did not fold as the layout says"
            );
            assert_eq!(
                root.parent().unwrap().join("wORKSPACE").exists(),
                parent_folds,
                "{name}: the parent did not fold as the layout says"
            );

            assert_eq!(
                volume_case_folding(&root),
                bravebot_core::CaseFolding::from(folds),
                "{name}"
            );
            let root_name = root.to_str().expect("a scratch path is text");
            assert_consumers_follow(trust_store(&root), root_name, folds, name, 10 + number);
            let _ = std::fs::remove_dir_all(&top);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A volume answering to either spelling of `Proj` is one whose rules have to fold.
    #[test]
    fn a_volume_answering_to_either_spelling_folds_case() {
        let id = volume(TREE, true);
        assert_eq!(
            folds_case_by(Path::new("/Users/me/Proj"), &id, &no_flags),
            Some(true)
        );
    }

    /// A volume holding `Proj` and `pROJ` apart is one where a rule about `Docs` must not cover
    /// `docs`, so it does not fold, and this is the answer that keeps trust from widening.
    #[test]
    fn a_volume_holding_the_spellings_apart_does_not_fold_case() {
        let id = volume(TREE, false);
        assert_eq!(
            folds_case_by(Path::new("/Users/me/Proj"), &id, &no_flags),
            Some(false)
        );

        let both = volume(
            &[
                "/",
                "/Users",
                "/Users/me",
                "/Users/me/Proj",
                "/Users/me/pROJ",
            ],
            false,
        );
        assert_eq!(
            folds_case_by(Path::new("/Users/me/Proj"), &both, &no_flags),
            Some(false)
        );
    }

    /// A probe that fails or cannot tell reads as a volume that does not fold, and is not
    /// remembered.
    #[test]
    fn a_probe_that_cannot_tell_does_not_fold_case() {
        let denied = |path: &Path| -> io::Result<FileId> {
            if path == Path::new("/Users/me/pROJ") {
                Err(io::ErrorKind::PermissionDenied.into())
            } else {
                volume(TREE, true)(path)
            }
        };
        assert_eq!(
            folds_case_by(Path::new("/Users/me/Proj"), &denied, &no_flags),
            None
        );

        let nothing =
            |_: &Path| -> io::Result<FileId> { Err(io::ErrorKind::PermissionDenied.into()) };
        assert_eq!(
            folds_case_by(Path::new("/Users/me/Proj"), &nothing, &no_flags),
            None
        );

        let mixed = |path: &Path| -> io::Result<FileId> {
            let mut id = volume(TREE, true)(path)?;
            if path == Path::new("/Users/me/Proj") {
                id.volume = 2;
            }
            Ok(id)
        };
        assert_eq!(
            folds_case_by(Path::new("/Users/me/Proj"), &mixed, &no_flags),
            None,
            "a name held on the volume above was read as the answer for a mount point"
        );
    }

    /// A working directory whose name has no letter is asked about the nearest directory above it
    /// that has one, on the same volume.
    #[test]
    fn a_name_without_a_letter_is_asked_of_the_directory_above() {
        let tree = &[
            "/",
            "/Users",
            "/Users/me",
            "/Users/me/Proj",
            "/Users/me/Proj/2024",
        ];
        assert_eq!(
            folds_case_by(
                Path::new("/Users/me/Proj/2024"),
                &volume(tree, true),
                &no_flags
            ),
            Some(true)
        );
        assert_eq!(
            folds_case_by(
                Path::new("/Users/me/Proj/2024"),
                &volume(tree, false),
                &no_flags
            ),
            Some(false)
        );
    }

    /// The store a front end makes takes the volume's answer, and an unreadable directory
    /// compares bytes.
    #[test]
    fn a_trust_store_takes_the_answer_of_the_volume_it_is_on() {
        let root = crate::testutil::scratch_dir("Volume-Case-Probe");
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();

        // The oracle asks the same filesystem the other way, with a file of the test's own.
        std::fs::write(root.join("probe-file"), b"").unwrap();
        let folds = root.join("PROBE-FILE").exists();

        assert_eq!(volume_folds_case(&root), folds);
        assert_eq!(trust_store(&root).folds_case(), folds);
        assert!(!trust_store(&root.join("does-not-exist")).folds_case());
    }

    /// Lists a checkout under `id` as kept at `path`, which need not exist.
    fn keep_checkout(workspace: &Workspace, id: &str, path: PathBuf) {
        locked(&workspace.kept.session_checkouts).push(Made {
            id: id.to_string(),
            path,
            key: String::new(),
            commit: String::new(),
            delegate: bravebot_core::delegate::DelegateId::nth(1),
            git_dir: workspace.root.join(".git"),
            record: Arc::default(),
            after: 0,
            _claim: None,
        });
    }

    /// A checkout `c1` holding `docs/a.md` ("inside"), kept by a workspace, beside a directory
    /// holding `a.md` ("OUTSIDE"), and a policy under which no rule covers anything.
    #[cfg(unix)]
    fn checkout_beside_outside(name: &str) -> (PathBuf, Workspace) {
        let base = crate::testutil::scratch_dir(name);
        std::fs::remove_dir_all(&base).ok();
        for directory in ["work", "c1/docs", "outside"] {
            std::fs::create_dir_all(base.join(directory)).unwrap();
        }
        std::fs::write(base.join("c1/docs/a.md"), "inside").unwrap();
        std::fs::write(base.join("outside/a.md"), "OUTSIDE").unwrap();
        let workspace = Workspace::new(base.join("work")).unwrap();
        keep_checkout(&workspace, "c1", base.join("c1"));
        (base, workspace)
    }

    /// `read_checkout_file` of `docs/a.md` in `c1`, opening through `open`, with the text revealed
    /// so a test can say whether a byte from outside the checkout is in it.
    #[cfg(unix)]
    fn read_through(
        workspace: &Workspace,
        open: &mut dyn FnMut(&Path, &Path) -> CheckoutOpened,
    ) -> Result<String, CheckoutRead> {
        use bravebot_core::{CapabilitySet, ReleasePlan, Routing};
        let mut sink = bravebot_core::RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "bring a file back");
        // A test helper: a policy that does not begin is a broken fixture.
        // nosemgrep: trailofbits.rs.panic-in-function-returning-result.panic-in-function-returning-result
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead]),
            &mut sink,
        )
        .unwrap();
        let listed = std::collections::BTreeSet::from(["docs/a.md".to_string()]);
        let read = workspace.read_checkout_file_through(&policy, "c1", "docs/a.md", &listed, open);
        read.map(|body| body.declassify(&policy.authorise_display_release("the test")))
    }

    /// Put a link to `target` where `place` is, moving what was there aside, as a program the
    /// delegate runs in its checkout could.
    #[cfg(unix)]
    fn swap_for_link(place: &Path, target: &Path) {
        let mut aside = place.as_os_str().to_os_string();
        aside.push(".moved");
        std::fs::rename(place, aside).unwrap();
        std::os::unix::fs::symlink(target, place).unwrap();
    }

    /// CHECKOUT-14. A directory above a checkout's file, or the file itself, that a program swaps
    /// for a link to outside the checkout after the read checked the names before it is not
    /// followed: the read is refused as a link, and no byte from outside is offered as the write.
    /// Rejects the read #5494 described, which checked each name by path and then read the whole
    /// path: run with the swap between its check and its read, it returns "OUTSIDE".
    #[cfg(unix)]
    #[test]
    fn a_checkout_file_swapped_for_a_link_during_its_read_offers_nothing_from_outside() {
        for (place, target) in [("docs", ""), ("docs/a.md", "a.md")] {
            let (base, workspace) = checkout_beside_outside("checkout-read-swap");
            let outside = base.join("outside").join(target);
            let mut swapped = false;
            let read = read_through(&workspace, &mut |root, relative| {
                let held = bravebot_sandbox::beneath::hold(root).unwrap();
                bravebot_sandbox::beneath::walk_with(&held, relative, &mut |next| {
                    if next == Path::new(place) {
                        swap_for_link(&root.join(place), &outside);
                        swapped = true;
                    }
                })
            });
            assert!(swapped, "the read never came to {place}");
            assert!(
                !read.as_ref().is_ok_and(|text| text.contains("OUTSIDE")),
                "{place}: bytes from outside the checkout were offered"
            );
            assert_eq!(read, Err(CheckoutRead::Linked), "{place}");
            std::fs::remove_dir_all(&base).ok();
        }
    }

    /// CHECKOUT-14. A file in the checkout that is a hard link to a file outside it is refused and
    /// no byte of it is offered as the write, since a hard link is a plain file to the walk. A
    /// file with one link is read and gives its text, and so does the hard-linked file once its
    /// name outside is removed and it has one link again. Rejects a read with no link count
    /// check, which returns "OUTSIDE"; a check of `nlink() >= 1` or `> 2`, which refuses the file
    /// with one link or reads one with two; and a check by `symlink_metadata` of the path, which
    /// sees a plain file.
    #[cfg(unix)]
    #[test]
    fn a_checkout_file_with_another_name_is_not_read() {
        let (base, workspace) = checkout_beside_outside("checkout-read-hard");
        let opens =
            &mut |root: &Path, relative: &Path| bravebot_sandbox::beneath::open(root, relative);
        assert_eq!(read_through(&workspace, opens).as_deref(), Ok("inside"));

        std::fs::remove_file(base.join("c1/docs/a.md")).unwrap();
        std::fs::hard_link(base.join("outside/a.md"), base.join("c1/docs/a.md")).unwrap();
        let read = read_through(&workspace, opens);
        assert!(
            !read.as_ref().is_ok_and(|text| text.contains("OUTSIDE")),
            "bytes from the other name were offered"
        );
        assert_eq!(read, Err(CheckoutRead::HardLinked));

        std::fs::remove_file(base.join("outside/a.md")).unwrap();
        assert_eq!(
            read_through(&workspace, opens).as_deref(),
            Ok("OUTSIDE"),
            "a file whose other name is gone was refused"
        );
        std::fs::remove_dir_all(&base).ok();
    }

    /// CHECKOUT-14. Once the file is open, a program that swaps a directory above it for a link
    /// changes nothing that is read: the text comes from the file the checks were made on. Rejects
    /// a read that checks the opened file and then reads by path, which returns "OUTSIDE".
    #[cfg(unix)]
    #[test]
    fn a_checkout_file_is_read_from_the_file_it_opened() {
        let (base, workspace) = checkout_beside_outside("checkout-read-opened");
        let read = read_through(&workspace, &mut |root, relative| {
            let opened = bravebot_sandbox::beneath::open(root, relative);
            swap_for_link(&root.join("docs"), &base.join("outside"));
            opened
        });
        assert_eq!(read.as_deref(), Ok("inside"));
        std::fs::remove_dir_all(&base).ok();
    }

    /// CHECKOUT-14. A file that grows past the ceiling after its size was taken is refused as too
    /// large, and the read stops a byte past the ceiling. Rejects a read to the end of the file and
    /// one that cuts the text at the ceiling and answers it.
    #[cfg(unix)]
    #[test]
    fn a_checkout_file_that_grows_past_the_ceiling_after_its_size_was_taken_is_too_large() {
        let (base, workspace) = checkout_beside_outside("checkout-read-grows");
        let read = read_through(&workspace, &mut |root, relative| {
            let opened = bravebot_sandbox::beneath::open(root, relative);
            let file = std::fs::OpenOptions::new()
                .write(true)
                .open(root.join(relative))
                .unwrap();
            file.set_len(CHECKOUT_FILE_CEILING + 1).unwrap();
            opened
        });
        assert_eq!(read.map(|text| text.len()), Err(CheckoutRead::TooLarge));
        std::fs::remove_dir_all(&base).ok();
    }

    /// OPEN-1. A kept checkout is listed as not applied until its files are brought back, then as
    /// applied, and only the one named, so the open loop closes for it alone.
    #[test]
    fn a_kept_checkout_is_open_until_applied_or_removed() {
        let root = crate::testutil::scratch_dir("session-checkout-applied");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        for id in ["c1", "c2"] {
            std::fs::create_dir(root.join(id)).unwrap();
            keep_checkout(&workspace, id, root.join(id));
        }
        let applied = |workspace: &Workspace| -> Vec<(String, bool)> {
            workspace
                .session_checkouts()
                .into_iter()
                .map(|kept| (kept.id, kept.applied))
                .collect()
        };
        assert_eq!(
            applied(&workspace),
            [("c1".to_string(), false), ("c2".to_string(), false)]
        );
        workspace.checkout_applied("c2");
        assert_eq!(
            applied(&workspace),
            [("c1".to_string(), false), ("c2".to_string(), true)]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// OPEN-1. The open loops count a kept checkout whose delegate ended and that was not
    /// applied, and leave out one that was applied and one whose size is not known yet.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the scratch directory may not exist yet"
    )]
    #[test]
    fn open_loops_keep_only_checkouts_that_ended_and_were_not_applied() {
        let root = crate::testutil::scratch_dir("open-loops-kept-checkouts");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        for id in ["c1", "c2", "c3"] {
            std::fs::create_dir(root.join(id)).unwrap();
            keep_checkout(&workspace, id, root.join(id));
        }
        for made in locked(&workspace.kept.session_checkouts)
            .iter()
            .filter(|made| made.id != "c3")
        {
            *locked(&made.record.size) = Some(crate::git::checkout::Size {
                bytes: 1,
                whole: true,
            });
        }
        workspace.checkout_applied("c2");
        let kept: Vec<String> = crate::open_loops::kept_checkouts(&workspace)
            .into_iter()
            .map(|checkout| checkout.id)
            .collect();
        assert_eq!(kept, ["c1"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// CHECKOUT-15, CHECKOUT-21. Removing, reading and the status over a checkout name it by number,
    /// so the number has to match whole and the directory has to be there: `c1` is not `c10`, and
    /// one removed by hand is not one the session still keeps.
    #[test]
    fn a_kept_checkout_is_found_by_its_whole_number_and_only_while_its_directory_is_there() {
        let root = crate::testutil::scratch_dir("session-checkout-lookup");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        for id in ["c1", "c10"] {
            std::fs::create_dir(root.join(id)).unwrap();
        }
        for id in ["c1", "c10", "c2"] {
            keep_checkout(&workspace, id, root.join(id));
        }

        let found = |id: &str| workspace.session_checkout(id).map(|made| made.id);
        assert_eq!(found("c1").as_deref(), Some("c1"));
        assert_eq!(found("c10").as_deref(), Some("c10"));
        assert_eq!(
            found("c"),
            None,
            "a number that starts the others was found"
        );
        assert_eq!(found("c100"), None, "a number the others start was found");
        assert_eq!(found("c2"), None, "a checkout with no directory was found");

        std::fs::remove_dir(root.join("c1")).unwrap();
        assert_eq!(found("c1"), None, "a checkout removed by hand was found");
        assert_eq!(found("c10").as_deref(), Some("c10"));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// CHECKOUT-14. Whether a file was written since a checkout was made is the driver's own
    /// record of writes and does not read the checkout's directory, so it answers the same once
    /// the directory has been removed by hand. Only a checkout the session keeps answers at all.
    #[test]
    fn a_write_since_a_checkout_still_counts_once_its_directory_is_removed_by_hand() {
        let root = crate::testutil::scratch_dir("written-since-removed-checkout");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        keep_checkout(&workspace, "c1", root.join("never-made"));
        assert!(workspace.session_checkout("c1").is_none());

        assert!(!workspace.written_since_checkout("c1", "README"));
        workspace.record_write(Some("README"), &root.join("README"));
        assert!(
            workspace.written_since_checkout("c1", "README"),
            "a write after the checkout was made stopped counting with its directory"
        );
        assert!(!workspace.written_since_checkout("c1", "other.txt"));
        assert!(
            !workspace.written_since_checkout("c2", "README"),
            "a checkout the session does not keep reported a write"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Losing the journal lock cannot turn an attempted mutation into an empty complete backup.
    #[test]
    fn a_failed_backup_lock_marks_every_checkpoint_incomplete() {
        let root = crate::testutil::scratch_dir("rewind-poisoned-backups");
        std::fs::create_dir_all(&root).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let old = workspace.rewind_coverage();
        let recent = workspace.clone().rewind_coverage();
        let journal = Arc::clone(&workspace.backups);
        assert!(
            std::thread::spawn(move || {
                let _held = journal.lock().unwrap();
                panic!("injected journal lock failure");
            })
            .join()
            .is_err()
        );
        workspace.record_backup(
            &root.join("output"),
            bravebot_core::label::Integrity::Trusted,
        );
        assert!(!old.is_complete());
        assert!(!recent.is_complete());
        assert!(workspace.take_backups().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A backup that is recorded while another is read can spend the room the other was read
    /// for, and the bytes that no longer fit are not kept: the path is recorded as `NotKept`.
    #[test]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    fn a_backup_read_that_loses_its_room_to_another_backup_is_not_kept() {
        let root = crate::testutil::scratch_dir("rewind-budget-shrinks");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (first, big) = (root.join("first.txt"), root.join("big.bin"));
        std::fs::write(&first, "ten bytes!").unwrap();
        std::fs::write(&big, vec![0_u8; MAX_REWIND_BYTES - 5]).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        {
            let (inner, big) = (workspace.clone(), big.clone());
            let spent = std::sync::atomic::AtomicBool::new(false);
            workspace.hold_backup_reads(move |_| {
                if !spent.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    inner.record_backup(&big, bravebot_core::label::Integrity::Trusted);
                }
            });
        }

        workspace.record_backup(&first, bravebot_core::label::Integrity::Trusted);

        let backups = workspace.take_backups();
        let was = |path: &Path| {
            backups
                .iter()
                .find(|backup| backup.path == path)
                .map(|backup| backup.was.clone())
        };
        assert_eq!(backups.len(), 2);
        assert_eq!(was(&first), Some(Before::NotKept));
        assert!(
            matches!(was(&big), Some(Before::Bytes(bytes)) if bytes.len() == MAX_REWIND_BYTES - 5)
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A path recorded while its own preimage is read keeps the first preimage, and the one read
    /// afterwards is dropped.
    #[test]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    fn a_path_recorded_during_its_own_read_keeps_the_first_preimage() {
        let root = crate::testutil::scratch_dir("rewind-first-preimage");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("shared.txt");
        std::fs::write(&path, "original").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        {
            let (inner, path) = (workspace.clone(), path.clone());
            let recorded = std::sync::atomic::AtomicBool::new(false);
            workspace.hold_backup_reads(move |_| {
                if !recorded.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    inner.record_backup(&path, bravebot_core::label::Integrity::Trusted);
                    std::fs::write(&path, "changed").unwrap();
                }
            });
        }

        workspace.record_backup(&path, bravebot_core::label::Integrity::Trusted);

        let backups = workspace.take_backups();
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].was, Before::Bytes(b"original".to_vec()));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A write reads the file it replaces for the session's undo after it has reserved the path,
    /// and not while it holds the exclusive file-authority boundary (TRUST-4). A large file
    /// would otherwise keep every other capture waiting for the read. The hook runs where the
    /// backup is read, and a second thread enters an effect there: with the read inside the
    /// exclusive capture, the entry waits past the timeout.
    #[test]
    fn the_backup_read_does_not_hold_the_exclusive_boundary() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        use std::sync::mpsc;
        let root = crate::testutil::scratch_dir("bravebot-backup-outside-boundary");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create scratch");
        std::fs::write(root.join("shared.txt"), "original trusted text").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let authority = FileAuthority::new(trust);
        let entered = Arc::new(Mutex::new(Vec::new()));
        {
            let authority = authority.clone();
            let entered = entered.clone();
            workspace.hold_backup_reads(move |_| {
                let authority = authority.clone();
                let (done, finished) = mpsc::channel();
                std::thread::spawn(move || {
                    drop(authority.capture());
                    let _ = done.send(());
                });
                let got_in = finished.recv_timeout(Duration::from_secs(5)).is_ok();
                entered.lock().unwrap().push(got_in);
            });
        }
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .unwrap()
        .with_file_authority(authority);
        let written = workspace.write(
            &mut policy,
            &Labelled::trusted("shared.txt".to_string()),
            &Labelled::new("replacement".to_string(), Label::trusted_public()),
        );
        assert!(written.is_ok(), "{written:?}");
        assert_eq!(
            *entered.lock().unwrap(),
            [true],
            "the backup was read while the exclusive boundary was held, or not read at all"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Reads during an entered effect cannot use the previous grant, and an error cannot promote it.
    #[test]
    fn reads_before_write_publication_and_failed_replacements_remain_untrusted() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        use std::sync::mpsc;
        for fail in [false, true] {
            let root = crate::testutil::scratch_dir(&format!("bravebot-write-publication-{fail}"));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).expect("create scratch");
            std::fs::write(root.join("shared.txt"), "original trusted text").unwrap();
            let workspace = Workspace::new(&root).unwrap();
            let mut trust = TrustStore::new(workspace.root());
            trust.trust(".");
            let authority = FileAuthority::new(trust);
            let (entered, observed) = mpsc::channel();
            let (release, resume) = mpsc::channel();
            *workspace.after_write.lock().unwrap() = Some(WriteInterruption { entered, resume });
            let coverage = workspace.rewind_coverage();
            let child_workspace = workspace.clone();
            let child_authority = authority.clone();
            let writer = std::thread::spawn(move || {
                let mut sink = RecordingSink::new();
                let mut routing = Routing::new();
                routing.insert_trusted("task", "write");
                let mut policy = Policy::begin(
                    routing,
                    ReleasePlan::new(),
                    CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
                    &mut sink,
                )
                .unwrap()
                .with_file_authority(child_authority);
                child_workspace.write(
                    &mut policy,
                    &Labelled::trusted("shared.txt".to_string()),
                    &Labelled::new(
                        "PUBLICATION_SENTINEL".to_string(),
                        if fail {
                            Label::trusted_public()
                        } else {
                            Label::untrusted_public()
                        },
                    ),
                )
            });
            observed
                .recv_timeout(Duration::from_secs(5))
                .expect("effect reached disk");
            for _ in 0..2 {
                let mut sink = RecordingSink::new();
                let mut routing = Routing::new();
                routing.insert_trusted("task", "read beside writer");
                let mut policy = Policy::begin(
                    routing,
                    ReleasePlan::new(),
                    CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
                    &mut sink,
                )
                .unwrap()
                .with_file_authority(authority.clone());
                policy.vouch_for_named_path("shared.txt");
                let text = workspace
                    .read(&mut policy, &Labelled::trusted("./shared.txt".to_string()))
                    .unwrap();
                assert!(
                    !text.label().is_trusted(),
                    "reader used the old grant during the effect"
                );
                assert!(policy.read_trusted_content("fixture", &text).is_err());
                workspace
                    .write(
                        &mut policy,
                        &Labelled::trusted("independent.txt".to_string()),
                        &Labelled::trusted("independent".to_string()),
                    )
                    .unwrap();
                assert!(policy.trust().is_trusted("independent.txt"));
            }
            release.send(fail).unwrap();
            let result = writer.join().unwrap();
            assert_eq!(
                result.is_err(),
                fail,
                "the requested failure actually occurred"
            );
            if fail {
                assert!(
                    matches!(&result, Err(WorkspaceError::Io { path, detail })
                        if path == "fixture" && detail == "failure after replacement"),
                    "synchronization failed instead of injecting the write failure: {result:?}"
                );
            }
            assert!(!authority.snapshot().is_trusted("shared.txt"));
            assert_eq!(
                std::fs::read_to_string(root.join("shared.txt")).unwrap(),
                "PUBLICATION_SENTINEL"
            );
            assert!(
                coverage.is_complete(),
                "an entered tracked write keeps known coverage even on failure"
            );
            let backups = workspace.take_backups();
            assert_eq!(
                backups.len(),
                2,
                "same-label repeated writes must keep the first capture"
            );
            let shared = backups
                .iter()
                .find(|backup| backup.path.ends_with("shared.txt"))
                .unwrap();
            assert_eq!(shared.was, Before::Bytes(b"original trusted text".to_vec()));
            assert_eq!(
                shared.captured_trust,
                bravebot_core::label::Integrity::Trusted
            );
            let independent = backups
                .iter()
                .find(|backup| backup.path.ends_with("independent.txt"))
                .unwrap();
            assert_eq!(independent.was, Before::Nothing);
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    /// The policy an endorsed write to `named` needs: a grant for that path and the write
    /// capability.
    fn endorsed_write<'s>(
        named: &str,
        sink: &'s mut bravebot_core::RecordingSink,
    ) -> Policy<'s, bravebot_core::RecordingSink> {
        use bravebot_core::{CapabilitySet, ReleasePlan, Routing};
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            sink,
        )
        .unwrap();
        policy.issue_grant("file_write", "path", named.to_string());
        policy
    }

    /// The names in `directory`, sorted, so a test can see that a write left no stage beside the
    /// file it wrote.
    fn names_in(directory: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// An approved replacement of an existing file is staged beside it and renamed over it, so
    /// the file ends up holding the whole new body and nothing else is left in its directory. A
    /// stage that was never renamed, or renamed to the wrong name, leaves the old bytes or a
    /// stray file.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn an_endorsed_replacement_lands_whole_and_leaves_no_stage() {
        let root = crate::testutil::scratch_dir("bravebot-endorsed-staged-replacement");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("notes")).unwrap();
        std::fs::write(root.join("notes/today.txt"), "the original\n").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("notes/today.txt", &mut sink);

        let resolved = workspace
            .write_endorsed(
                &mut policy,
                &Labelled::new("notes/today.txt".to_string(), Label::untrusted_public()),
                &Labelled::trusted("the replacement, longer than before\n".to_string()),
            )
            .unwrap();

        assert_eq!(resolved, workspace.root().join("notes/today.txt"));
        assert_eq!(
            std::fs::read_to_string(root.join("notes/today.txt")).unwrap(),
            "the replacement, longer than before\n"
        );
        assert_eq!(names_in(&root.join("notes")), ["today.txt"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// An approved write that fails after part of its body is out leaves the file it was
    /// replacing as it was, creates no file where there was none, and leaves no stage. Off Unix a
    /// file that is there is written in place (WRITE-10), from a stage filled first, so it keeps its
    /// bytes too.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn an_endorsed_write_that_fails_part_way_leaves_what_was_there() {
        let root = crate::testutil::scratch_dir("bravebot-endorsed-staged-failure");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("kept.txt"), "the original\n").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let cases = [("kept.txt", Some("the original\n")), ("fresh.txt", None)];
        for &(named, before) in cases.iter() {
            let mut sink = bravebot_core::RecordingSink::new();
            let mut policy = endorsed_write(named, &mut sink);
            workspace.fail_staged_write_after(4);

            let result = workspace.write_endorsed(
                &mut policy,
                &Labelled::new(named.to_string(), Label::untrusted_public()),
                &Labelled::trusted("PARTIAL_BODY_SENTINEL".to_string()),
            );

            assert!(
                matches!(&result, Err(WorkspaceError::Io { detail, .. })
                    if detail == "test failure after partial output"),
                "{result:?}"
            );
            assert_eq!(
                std::fs::read_to_string(root.join(named)).ok().as_deref(),
                before,
                "{named}"
            );
            assert_eq!(names_in(&root), ["kept.txt"], "{named}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// An approved write to a file nobody may write is refused, as `std::fs::write` refuses it,
    /// whether its body is whole or streamed, and the file keeps its bytes and its mode with no
    /// stage left. A rename needs only the
    /// directory to be writable, so a staged write that does not check the file first replaces it.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn an_endorsed_write_to_a_read_only_file_is_refused_and_leaves_it() {
        use std::os::unix::fs::PermissionsExt;
        if rustix::process::geteuid().is_root() {
            // The superuser may write a file whatever its mode, so there is nothing to refuse.
            return;
        }
        let root = crate::testutil::scratch_dir("bravebot-endorsed-read-only");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let locked_file = root.join("locked.txt");
        std::fs::write(&locked_file, "the original\n").unwrap();
        std::fs::set_permissions(&locked_file, std::fs::Permissions::from_mode(0o444)).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("locked.txt", &mut sink);

        let result = workspace.write_endorsed(
            &mut policy,
            &Labelled::new("locked.txt".to_string(), Label::untrusted_public()),
            &Labelled::trusted("the replacement\n".to_string()),
        );
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("locked.txt", &mut sink);
        let streamed = workspace.write_streamed_endorsed(
            &mut policy,
            &Labelled::new("locked.txt".to_string(), Label::untrusted_public()),
            Label::trusted_public(),
            None,
            None,
            |file: &mut std::fs::File, _| {
                use std::io::Write;
                file.write_all(b"the replacement\n")
            },
        );

        for result in [&result, &streamed] {
            assert!(
                matches!(result, Err(WorkspaceError::Io { .. })),
                "{result:?}"
            );
        }
        assert_eq!(
            std::fs::read_to_string(&locked_file).unwrap(),
            "the original\n"
        );
        assert_eq!(
            std::fs::metadata(&locked_file)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o444
        );
        assert_eq!(names_in(&root), ["locked.txt"]);
        std::fs::set_permissions(&locked_file, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A stage's name holds 128 bits from [`crate::home::unpredictable`] and nothing a process
    /// beside this one could compute, such as the process number or a count. Two stages differ.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    #[test]
    fn a_stage_is_named_by_no_number_another_process_could_compute() {
        let root = crate::testutil::scratch_dir("bravebot-stage-name");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let first = Staged::create_in(&root, false).unwrap();
        let second = Staged::create_in(&root, true).unwrap();
        for staged in [&first, &second] {
            let name = staged
                .path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let digits = name
                .strip_prefix(".bravebot-stage-")
                .unwrap_or_else(|| panic!("{name}"));
            assert_eq!(digits.len(), 32, "{name}");
            assert!(digits.bytes().all(|b| b.is_ascii_hexdigit()), "{name}");
        }
        assert_ne!(first.path, second.path);
        drop((first, second));
        assert!(names_in(&root).is_empty(), "a dropped stage was left");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A stage is created exclusively: a name that is taken, by a plain file, a link to a file or
    /// a link to nothing, is not opened, and the next name is tried, up to [`crate::home::TEMPORARY_ATTEMPTS`]. A
    /// creation that opened a taken name would write through the link or over the file there.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_taken_stage_name_is_not_opened_and_another_is_tried_up_to_a_bound() {
        let root = crate::testutil::scratch_dir("bravebot-stage-taken");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let victim = root.join("victim");
        std::fs::write(&victim, "keep").unwrap();
        std::fs::write(root.join("plain"), "theirs").unwrap();
        std::os::unix::fs::symlink(&victim, root.join("to-a-file")).unwrap();
        std::os::unix::fs::symlink(root.join("absent"), root.join("to-nothing")).unwrap();

        let mut offered = ["to-a-file", "to-nothing", "plain", "fresh"].into_iter();
        let mut staged = Staged::create_in_named(&root, false, || offered.next().unwrap().into())
            .expect("a fresh name was not tried after the taken ones");
        assert_eq!(staged.path, root.join("fresh"));
        {
            use std::io::Write;
            staged.file().write_all(b"staged").unwrap();
        }
        drop(staged);
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        assert_eq!(
            std::fs::read_to_string(root.join("plain")).unwrap(),
            "theirs"
        );
        assert!(!root.join("absent").exists(), "a link was followed");
        assert!(!root.join("fresh").exists(), "a dropped stage was left");

        let mut tried = 0;
        let refused = Staged::create_in_named(&root, true, || {
            tried += 1;
            "to-a-file".into()
        });
        assert_eq!(
            refused.err().map(|err| err.kind()),
            Some(std::io::ErrorKind::AlreadyExists)
        );
        assert_eq!(tried, crate::home::TEMPORARY_ATTEMPTS);
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// No stage exists while the write captures what the file held, which is after every gate and
    /// the reservation and before the bytes are released. A stage made before them would be in the
    /// directory then, and one left by a write those gates refuse would stay.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn no_stage_exists_before_the_bytes_are_released() {
        let root = crate::testutil::scratch_dir("bravebot-stage-after-release");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("held.txt"), "the original\n").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let during = Arc::clone(&seen);
        let directory = root.clone();
        workspace.hold_backup_reads(move |_| {
            *locked(&during) = names_in(&directory);
        });
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("held.txt", &mut sink);

        workspace
            .write_endorsed(
                &mut policy,
                &Labelled::new("held.txt".to_string(), Label::untrusted_public()),
                &Labelled::trusted("the replacement\n".to_string()),
            )
            .unwrap();

        assert_eq!(*locked(&seen), ["held.txt"]);
        assert_eq!(names_in(&root), ["held.txt"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A write whose name leads out of the workspace through a link is refused by the resolved
    /// destination's check, and no stage is made where the link leads or in the workspace.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_write_through_a_link_out_of_the_workspace_makes_no_stage_anywhere() {
        let base = crate::testutil::scratch_dir("bravebot-stage-link-out");
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("root");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("out")).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("out/escaped.txt", &mut sink);

        let result = workspace.write_endorsed(
            &mut policy,
            &Labelled::new("out/escaped.txt".to_string(), Label::untrusted_public()),
            &Labelled::trusted("the body\n".to_string()),
        );

        assert!(result.is_err(), "{result:?}");
        assert!(names_in(&outside).is_empty(), "{:?}", names_in(&outside));
        assert_eq!(names_in(&root), ["out"]);
        std::fs::remove_dir_all(base).unwrap();
    }

    /// A link put at the resolved name after the write resolved it, here while the replaced file
    /// is read for undo, is replaced by the rename and not followed (TRUST-10, PERM-7). The file it
    /// leads to outside the workspace keeps its bytes, and the name holds the new body as a file of
    /// its own. A write that opened the name in place would write through the link.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_link_put_at_the_resolved_name_after_resolving_is_replaced_and_not_followed() {
        let base = crate::testutil::scratch_dir("bravebot-stage-link-after-resolve");
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("root");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join("target.txt"), "the original\n").unwrap();
        let victim = outside.join("victim.txt");
        std::fs::write(&victim, "the person's own file\n").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let planted = victim.clone();
        workspace.hold_backup_reads(move |resolved| {
            std::fs::remove_file(resolved).unwrap();
            std::os::unix::fs::symlink(&planted, resolved).unwrap();
        });
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("target.txt", &mut sink);

        workspace
            .write_endorsed(
                &mut policy,
                &Labelled::new("target.txt".to_string(), Label::untrusted_public()),
                &Labelled::trusted("the replacement\n".to_string()),
            )
            .unwrap();

        assert_eq!(
            std::fs::read_to_string(&victim).unwrap(),
            "the person's own file\n"
        );
        let landed = workspace.root().join("target.txt");
        assert!(
            std::fs::symlink_metadata(&landed)
                .unwrap()
                .file_type()
                .is_file(),
            "the link was left at the name"
        );
        assert_eq!(
            std::fs::read_to_string(&landed).unwrap(),
            "the replacement\n"
        );
        assert_eq!(names_in(&outside), ["victim.txt"]);
        assert_eq!(names_in(&root), ["target.txt"]);
        std::fs::remove_dir_all(base).unwrap();
    }

    /// A link put at the resolved name after resolving does not give the written file the mode of
    /// the file it leads to. The name no longer holds a regular file, so the new file gets the mode
    /// a new file gets. A check that follows the link copies the mode of the file outside the
    /// workspace onto the file written in it.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_link_put_at_the_resolved_name_gives_the_stage_no_mode() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let base = crate::testutil::scratch_dir("bravebot-stage-link-mode");
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("root");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let victim = outside.join("victim.txt");
        std::fs::write(&victim, "the person's own file\n").unwrap();
        std::fs::set_permissions(&victim, std::fs::Permissions::from_mode(0o604)).unwrap();
        std::fs::write(root.join("target.txt"), "the original\n").unwrap();
        std::fs::write(root.join("reference.txt"), "made in place\n").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let planted = victim.clone();
        workspace.hold_backup_reads(move |resolved| {
            std::fs::remove_file(resolved).unwrap();
            std::os::unix::fs::symlink(&planted, resolved).unwrap();
        });
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("target.txt", &mut sink);

        workspace
            .write_endorsed(
                &mut policy,
                &Labelled::new("target.txt".to_string(), Label::untrusted_public()),
                &Labelled::trusted("the replacement\n".to_string()),
            )
            .unwrap();

        let landed = workspace.root().join("target.txt");
        assert_eq!(
            std::fs::read_to_string(&landed).unwrap(),
            "the replacement\n"
        );
        assert_eq!(
            mode(&landed),
            mode(&workspace.root().join("reference.txt")),
            "the written file took the mode of the file the link leads to"
        );
        assert_eq!(mode(&victim), 0o604);
        std::fs::remove_dir_all(base).unwrap();
    }

    /// A write through a link inside the workspace stages beside the file the link leads to, so the
    /// rename stays on that file's file system, and the rename replaces that file, so the link is
    /// still a link to it. A stage made beside the typed name would sit in the link's directory and
    /// the rename would replace the link with a file of its own.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_write_through_a_link_stages_beside_the_target_and_keeps_the_link() {
        let root = crate::testutil::scratch_dir("bravebot-stage-beside-target");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("real")).unwrap();
        std::fs::write(root.join("real/notes.txt"), "the original\n").unwrap();
        std::os::unix::fs::symlink(root.join("real/notes.txt"), root.join("alias.txt")).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("alias.txt", &mut sink);
        let mut during = None;

        let resolved = workspace
            .write_streamed_endorsed(
                &mut policy,
                &Labelled::new("alias.txt".to_string(), Label::untrusted_public()),
                Label::trusted_public(),
                None,
                None,
                |file: &mut std::fs::File, _| {
                    use std::io::Write;
                    during = Some((names_in(&root), names_in(&root.join("real"))));
                    file.write_all(b"the replacement\n")
                },
            )
            .unwrap();

        let (top, beside) = during.unwrap();
        assert_eq!(
            top,
            ["alias.txt", "real"],
            "a stage was made beside the link"
        );
        assert_eq!(beside.len(), 2, "{beside:?}");
        assert!(
            beside
                .iter()
                .any(|name| name.starts_with(".bravebot-stage-")),
            "{beside:?}"
        );
        assert_eq!(resolved, workspace.root().join("real/notes.txt"));
        assert_eq!(
            std::fs::read_to_string(root.join("real/notes.txt")).unwrap(),
            "the replacement\n"
        );
        assert!(
            std::fs::symlink_metadata(root.join("alias.txt"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_link(root.join("alias.txt")).unwrap(),
            root.join("real/notes.txt")
        );
        assert_eq!(names_in(&root.join("real")), ["notes.txt"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// TRUST-4 for a staged write: a trusted body whose write fails part-way leaves the path
    /// untrusted, though the file keeps its trusted bytes, and only a write that completes
    /// publishes trust again. A write that published its label whatever the put returned would
    /// leave the path trusted after the failure.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_staged_write_that_fails_leaves_the_path_untrusted_and_a_complete_one_publishes_trust() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let root = crate::testutil::scratch_dir("bravebot-staged-write-trust");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("shared.txt"), "original trusted text").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let authority = FileAuthority::new(trust);
        let write = |fail: bool| {
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "write");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
                &mut sink,
            )
            .unwrap()
            .with_file_authority(authority.clone());
            policy.issue_grant("file_write", "path", "shared.txt".to_string());
            if fail {
                workspace.fail_staged_write_after(4);
            }
            workspace.write_endorsed(
                &mut policy,
                &Labelled::new("shared.txt".to_string(), Label::untrusted_public()),
                &Labelled::trusted("the trusted replacement\n".to_string()),
            )
        };
        assert!(authority.snapshot().is_trusted("shared.txt"));

        let failed = write(true);

        assert!(
            matches!(&failed, Err(WorkspaceError::Io { detail, .. })
                if detail == "test failure after partial output"),
            "{failed:?}"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("shared.txt")).unwrap(),
            "original trusted text"
        );
        assert!(
            !authority.snapshot().is_trusted("shared.txt"),
            "a failed staged write left the path trusted"
        );

        write(false).unwrap();

        assert_eq!(
            std::fs::read_to_string(root.join("shared.txt")).unwrap(),
            "the trusted replacement\n"
        );
        assert!(
            authority.snapshot().is_trusted("shared.txt"),
            "a complete trusted write did not publish trust"
        );
        assert_eq!(names_in(&root), ["shared.txt"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A workspace trusted as a whole, with a state directory beside it, and a policy over the
    /// authority that the writes of a test and its readers share.
    struct Staging {
        _base: Option<tempfile::TempDir>,
        root: PathBuf,
        home: PathBuf,
        workspace: Workspace,
        authority: bravebot_core::file_authority::FileAuthority,
    }

    impl Staging {
        fn new() -> Self {
            let base = tempfile::tempdir().unwrap();
            let base_path = base.path().canonicalize().unwrap();
            let root = base_path.join("work");
            let home = base_path.join("state");
            std::fs::create_dir_all(&root).unwrap();
            std::fs::create_dir_all(&home).unwrap();
            Self {
                _base: Some(base),
                ..Self::over(root, home)
            }
        }

        /// The same over directories that are already there, as another process finds them.
        fn over(root: PathBuf, home: PathBuf) -> Self {
            let workspace = Workspace::new(&root)
                .unwrap()
                .keeping_memories(Some(home.clone()));
            let mut trust = bravebot_core::TrustStore::new(workspace.root());
            trust.trust(".");
            Self {
                _base: None,
                root,
                home,
                workspace,
                authority: bravebot_core::file_authority::FileAuthority::new(trust),
            }
        }

        fn policy<'a>(
            &self,
            sink: &'a mut bravebot_core::RecordingSink,
        ) -> Policy<'a, bravebot_core::RecordingSink> {
            let mut routing = bravebot_core::Routing::new();
            routing.insert_trusted("task", "write");
            Policy::begin(
                routing,
                bravebot_core::ReleasePlan::new(),
                bravebot_core::CapabilitySet::from_iter([
                    Capability::FileRead,
                    Capability::FileWrite,
                ]),
                sink,
            )
            .unwrap()
            .with_file_authority(self.authority.clone())
        }

        /// Stream `body` to page.txt under `label`, and ask `during` about the stage once its
        /// bytes are in it.
        fn stream(&self, label: Label, during: impl Fn(&str)) -> Result<(), WorkspaceError> {
            use std::io::Write as _;
            let mut sink = bravebot_core::RecordingSink::new();
            let mut policy = self.policy(&mut sink);
            policy.issue_grant("file_write", "path", "page.txt".to_string());
            self.workspace
                .write_streamed_endorsed(
                    &mut policy,
                    &Labelled::new("page.txt".to_string(), Label::untrusted_public()),
                    label,
                    None,
                    None,
                    |file: &mut std::fs::File, _| {
                        file.write_all(b"STAGED_BODY\n")?;
                        during(&self.stages()[0]);
                        Ok(())
                    },
                )
                .map(drop)
        }

        fn stages(&self) -> Vec<String> {
            std::fs::read_dir(&self.root)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .filter(|name| name.starts_with(".bravebot-stage-"))
                .collect()
        }

        /// The map a later session in this directory starts its turns from.
        fn later_session(&self) -> bravebot_core::TrustStore {
            let mut trust = bravebot_core::TrustStore::new(self.workspace.root());
            trust.trust(".");
            crate::memory::with_recorded(&trust, &self.workspace, Some(&self.home))
        }

        fn records(&self) -> usize {
            std::fs::read_dir(self.home.join("staged"))
                .into_iter()
                .flatten()
                .map(|record| {
                    assert!(record.unwrap().file_type().unwrap().is_file());
                })
                .count()
        }

        /// Write body through [`Workspace::write_endorsed`] to page.txt, untrusted.
        fn write_endorsed(&self) -> Result<(), WorkspaceError> {
            let mut sink = bravebot_core::RecordingSink::new();
            let mut policy = self.policy(&mut sink);
            policy.issue_grant("file_write", "path", "page.txt".to_string());
            self.workspace
                .write_endorsed(
                    &mut policy,
                    &Labelled::new("page.txt".to_string(), Label::untrusted_public()),
                    &Labelled::new("another body\n".to_string(), Label::untrusted_public()),
                )
                .map(drop)
        }
    }

    /// Stop the next staged write before its rename, as a crash does.
    fn crash_before_rename() {
        PERSISTENCE.with(|state| {
            *state.borrow_mut() = Persistence {
                reached: Vec::new(),
                stop: Some(("rename", Stop::Crash)),
            };
        });
    }

    /// WRITE-10: a whole-body write records its stage too, not only a streamed one.
    #[test]
    fn a_stage_a_crashed_whole_write_left_is_recorded() {
        let staging = Staging::new();
        crash_before_rename();

        staging.write_endorsed().unwrap_err();

        assert_eq!(staging.stages().len(), 1);
        assert_eq!(staging.records(), 1);
    }

    /// INCOG-8: an incognito session records a stage as any session does. Engaging lasts for the
    /// life of a process, so the test runs itself again and engages there.
    #[test]
    fn a_stage_is_recorded_in_an_incognito_session() {
        const CHILD: &str = "BRAVEBOT_TEST_STAGE_INCOGNITO";
        if std::env::var_os(CHILD).is_none() {
            let name = "workspace::tests::a_stage_is_recorded_in_an_incognito_session";
            let ran = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&ran.stdout);
            assert!(ran.status.success() && said.contains("1 passed"), "{said}");
            return;
        }
        bravebot_core::incognito::engage();
        let staging = Staging::new();
        crash_before_rename();

        staging.write_endorsed().unwrap_err();

        assert_eq!(staging.records(), 1);
        assert_eq!(
            staging.later_session().integrity_beneath(""),
            Some(bravebot_core::label::Integrity::Untrusted)
        );
    }

    /// WRITE-10: a record that was never filled, or was cut short, distrusts nothing. Read as a
    /// name, an empty one is the working directory itself.
    #[test]
    fn an_empty_or_cut_stage_record_distrusts_nothing() {
        let staging = Staging::new();
        crash_before_rename();
        staging.write_endorsed().unwrap_err();
        let record = std::fs::read_dir(staging.home.join("staged"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let whole = std::fs::read(&record).unwrap();

        let other = serde_json::to_vec(staging.workspace.root()).unwrap();
        for cut in [&b""[..], b"\"\"", &whole[..whole.len() / 2], &other] {
            std::fs::write(&record, cut).unwrap();
            assert_eq!(
                staging.later_session().integrity_beneath(""),
                Some(bravebot_core::label::Integrity::Trusted),
                "{cut:?}"
            );
        }
    }

    /// TRUST-4, WRITE-10: while a body is being written to its stage, the stage is untrusted to a
    /// reader on the same file authority, under every spelling a folding volume opens as it. A
    /// stage that took the rule of its directory would read as trusted in a vouched-for one. No
    /// yes is offered for it either, since none could open it.
    #[test]
    fn a_stage_being_written_is_not_read_as_its_directory_is() {
        let staging = Staging::new();
        let asked = std::cell::Cell::new(false);

        staging
            .stream(Label::untrusted_public(), |stage| {
                let mut sink = bravebot_core::RecordingSink::new();
                let mut policy = staging.policy(&mut sink);
                let none: &[String] = &[];
                assert!(!policy.read_is_quarantined_under_names("other.txt", none, true));
                assert!(policy.read_is_quarantined_under_names(stage, none, true));
                let shouted = stage.to_uppercase();
                assert!(policy.read_is_quarantined_under_names(&shouted, none, true));
                assert!(!policy.should_offer_vouch(stage, none, true));
                asked.set(true);
            })
            .unwrap();

        assert!(asked.get(), "the stage was never asked about");
    }

    /// WRITE-10: a crash before the rename leaves the stage. A search and a listing leave it out,
    /// and a later session in the directory distrusts it by a rule, so a question about the whole
    /// directory finds it. A name rule alone would answer the whole directory as trusted.
    #[test]
    fn a_stage_a_crash_left_is_out_of_walks_and_distrusted_by_a_later_session() {
        use bravebot_core::label::Integrity;
        let staging = Staging::new();
        std::fs::write(staging.root.join("kept.txt"), "STAGED_BODY kept\n").unwrap();
        PERSISTENCE.with(|state| {
            *state.borrow_mut() = Persistence {
                reached: Vec::new(),
                stop: Some(("rename", Stop::Crash)),
            };
        });

        staging
            .stream(Label::untrusted_public(), |_| {})
            .unwrap_err();

        let stages = staging.stages();
        assert_eq!(stages.len(), 1, "one stage is left: {stages:?}");
        let stage = &stages[0];
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = staging.policy(&mut sink);
        let found = staging
            .workspace
            .grep(
                &mut policy,
                &[Labelled::trusted("STAGED_BODY".to_string())],
                &Labelled::trusted(".".to_string()),
                None,
                true,
                0,
            )
            .unwrap();
        let proof = policy.authorise_display_release("test inspects the search");
        let found = format!("{:?}", found.declassify(&proof).matches);
        assert!(found.contains("kept.txt"), "{found}");
        assert!(!found.contains(".bravebot-stage-"), "{found}");

        let later = staging.later_session();
        assert_eq!(later.integrity_of("kept.txt"), Some(Integrity::Trusted));
        assert_eq!(later.integrity_of(stage), Some(Integrity::Untrusted));
        assert_eq!(later.integrity_beneath(""), Some(Integrity::Untrusted));

        // Once the file is gone its record distrusts nothing.
        std::fs::remove_file(staging.root.join(stage)).unwrap();
        assert_eq!(
            staging.later_session().integrity_beneath(""),
            Some(Integrity::Trusted)
        );
    }

    /// WRITE-10: the stage of a writer still at work adds no rule to a session that starts
    /// meanwhile. A rule added then would outlast the rename, and answer the whole directory as
    /// untrusted over a file that is not there.
    #[test]
    fn a_stage_a_live_writer_is_filling_adds_no_rule() {
        use bravebot_core::label::Integrity;
        let staging = Staging::new();
        let during = std::cell::Cell::new(None);

        staging
            .stream(Label::untrusted_public(), |_| {
                let later = staging.later_session();
                during.set(Some((later.integrity_beneath(""), staging.records())));
            })
            .unwrap();

        assert_eq!(during.get(), Some((Some(Integrity::Trusted), 1)));
    }

    /// WRITE-10: a writer in another process is told apart in the same way, and once that process
    /// has stopped with its stage on disk, the stage is distrusted. The writer is this test run
    /// again, which holds its stage open until this one closes its input.
    #[test]
    fn a_stage_another_process_writes_is_distrusted_only_once_that_process_stops() {
        use bravebot_core::label::Integrity;
        use std::process::{Command, Stdio};
        const ROOT: &str = "BRAVEBOT_TEST_STAGE_WRITER_ROOT";
        const HOME: &str = "BRAVEBOT_TEST_STAGE_WRITER_HOME";
        const READY: &str = "BRAVEBOT_TEST_STAGE_WRITER_READY";
        if let (Some(root), Some(home), Some(ready)) = (
            std::env::var_os(ROOT),
            std::env::var_os(HOME),
            std::env::var_os(READY),
        ) {
            let writing = Staging::over(root.into(), home.into());
            writing
                .stream(Label::untrusted_public(), |_| {
                    std::fs::write(&ready, "").unwrap();
                    std::io::stdin().read_line(&mut String::new()).unwrap();
                    // No destructor runs, so the stage and its record are left as a crash leaves
                    // them.
                    std::process::exit(0);
                })
                .unwrap();
            return;
        }
        let staging = Staging::new();
        let ready = staging.home.join("ready");
        let name = "workspace::tests::a_stage_another_process_writes_is_distrusted_only_once_that_process_stops";
        let mut writer = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name])
            .env(ROOT, &staging.root)
            .env(HOME, &staging.home)
            .env(READY, &ready)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !ready.exists() {
            assert!(writer.try_wait().unwrap().is_none(), "the writer stopped");
            assert!(std::time::Instant::now() < deadline, "the writer is silent");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        let live = staging.later_session().integrity_beneath("");
        drop(writer.stdin.take());
        assert!(writer.wait().unwrap().success());

        assert_eq!(live, Some(Integrity::Trusted), "while it writes");
        assert_eq!(staging.stages().len(), 1);
        assert_eq!(
            staging.later_session().integrity_beneath(""),
            Some(Integrity::Untrusted),
            "once it has stopped"
        );
    }

    /// TRUST-4, INCOG-8: a record whose stage is gone is removed by the next session to read it.
    /// One whose directory is gone too is kept, since a volume that is not mounted now brings the
    /// stage back with it.
    #[test]
    fn a_record_is_removed_once_its_stage_is_gone_from_a_directory_that_is_there() {
        use bravebot_core::label::Integrity;
        let staging = Staging::new();
        let directory = staging.root.join("sub");
        let stage = directory.join(".bravebot-stage-1");
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(&stage, "from a page").unwrap();
        let key = key_of(staging.workspace.root());
        let (_, held) = crate::memory::record_stage(&staging.home, &key, &stage).unwrap();
        // Unlocked by name, since a child another test forks can keep a closed file's lock.
        held.unlock().unwrap();

        let away = staging.root.join("away");
        std::fs::rename(&directory, &away).unwrap();
        staging.later_session();
        assert_eq!(staging.records(), 1, "the directory is gone");

        std::fs::rename(&away, &directory).unwrap();
        assert_eq!(
            staging.later_session().integrity_beneath(""),
            Some(Integrity::Untrusted)
        );
        assert_eq!(staging.records(), 1, "the stage is there");

        std::fs::remove_file(&stage).unwrap();
        staging.later_session();
        assert_eq!(staging.records(), 0, "the stage is gone");
    }

    /// WRITE-10: between the rename and the removal of its record a writer still holds it, and no
    /// reader takes the record from under it.
    #[test]
    fn a_record_a_writer_holds_is_not_removed() {
        let staging = Staging::new();
        let stage = staging.root.join(".bravebot-stage-1");
        let key = key_of(staging.workspace.root());
        let (_, held) = crate::memory::record_stage(&staging.home, &key, &stage).unwrap();

        staging.later_session();
        assert_eq!(staging.records(), 1, "held");

        held.unlock().unwrap();
        staging.later_session();
        assert_eq!(staging.records(), 0, "let go");
    }

    /// WRITE-10: an untrusted body whose stage cannot be recorded is not written. Written
    /// unrecorded, a crash would leave a stage that a later session reads as trusted beneath its
    /// directory.
    #[test]
    fn an_untrusted_write_whose_stage_cannot_be_recorded_is_refused() {
        let staging = Staging::new();
        let page = staging.root.join("page.txt");
        std::fs::write(&page, "before\n").unwrap();
        std::fs::write(staging.home.join("staged"), "").unwrap();

        staging.write_endorsed().unwrap_err();
        assert_eq!(std::fs::read_to_string(&page).unwrap(), "before\n");
        assert!(staging.stages().is_empty(), "{:?}", staging.stages());

        staging
            .stream(Label::untrusted_public(), |_| {})
            .unwrap_err();
        assert_eq!(std::fs::read_to_string(&page).unwrap(), "before\n");
        assert!(staging.stages().is_empty(), "{:?}", staging.stages());
    }

    /// WRITE-10: the record lasts as long as the stage, and a trusted body makes none. A record
    /// kept after the rename would grow by one for every untrusted write.
    #[test]
    fn a_stage_record_lasts_only_as_long_as_the_stage() {
        let staging = Staging::new();
        let during = std::cell::Cell::new(None);

        staging
            .stream(Label::untrusted_public(), |_| {
                during.set(Some(staging.records()))
            })
            .unwrap();
        assert_eq!(during.get(), Some(1), "an untrusted body");
        assert_eq!(staging.records(), 0, "after the rename");

        staging.workspace.fail_staged_write_after(4);
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = staging.policy(&mut sink);
        policy.issue_grant("file_write", "path", "page.txt".to_string());
        staging
            .workspace
            .write_endorsed(
                &mut policy,
                &Labelled::new("page.txt".to_string(), Label::untrusted_public()),
                &Labelled::new("another body\n".to_string(), Label::untrusted_public()),
            )
            .unwrap_err();
        assert_eq!(staging.records(), 0, "after a failed write");

        staging
            .stream(Label::trusted_public(), |_| {
                during.set(Some(staging.records()))
            })
            .unwrap();
        assert_eq!(during.get(), Some(0), "a trusted body");
    }

    /// TRUST-4 for a staged write over a file with a hard link. The replacement is a new file at
    /// the name written, so the other name keeps the old bytes and the trust those bytes had. Here
    /// the old bytes are untrusted under a.txt alone, by a rule of its own, and b.txt is in a
    /// trusted directory with no rule. After a trusted write lands, b.txt stays untrusted. A
    /// completion that gives every other name its directory's trust, as a write in place may,
    /// trusts b.txt while it still holds the untrusted bytes.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_hard_link_a_staged_write_left_holding_untrusted_bytes_stays_untrusted() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let root = crate::testutil::scratch_dir("bravebot-staged-hard-link-old-bytes");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), "UNTRUSTED_OLD_BYTES\n").unwrap();
        std::fs::hard_link(root.join("a.txt"), root.join("b.txt")).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        trust.distrust("a.txt");
        let authority = FileAuthority::new(trust);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .unwrap()
        .with_file_authority(authority.clone());
        policy.issue_grant("file_write", "path", "a.txt".to_string());

        workspace
            .write_endorsed(
                &mut policy,
                &Labelled::new("a.txt".to_string(), Label::untrusted_public()),
                &Labelled::trusted("the trusted replacement\n".to_string()),
            )
            .unwrap();

        assert_eq!(
            std::fs::read_to_string(root.join("a.txt")).unwrap(),
            "the trusted replacement\n"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("b.txt")).unwrap(),
            "UNTRUSTED_OLD_BYTES\n"
        );
        let snapshot = authority.snapshot();
        assert!(snapshot.is_trusted("a.txt"));
        assert!(
            !snapshot.is_trusted("b.txt"),
            "b.txt holds the untrusted old bytes and was trusted"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// TRUST-4 and WRITE-10 where the lookup of the file's names finishes once and a second walk
    /// of its hard links would not. The names left on the old file come from the one lookup whose
    /// completeness decides the captured trust, so b.txt, a hard link still holding bytes that
    /// were untrusted under a.txt's own rule, is kept and stays untrusted. A second walk that
    /// stops gives no kept name, and b.txt is then completed with the body's trust.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_hard_link_stays_untrusted_when_a_second_walk_of_the_links_would_stop() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let root = crate::testutil::scratch_dir("bravebot-staged-hard-link-one-lookup");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), "UNTRUSTED_OLD_BYTES\n").unwrap();
        std::fs::hard_link(root.join("a.txt"), root.join("b.txt")).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        trust.distrust("a.txt");
        let authority = FileAuthority::new(trust);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .unwrap()
        .with_file_authority(authority.clone());
        workspace.stop_link_walks_after(1);

        workspace
            .write_released(
                &mut policy,
                "a.txt".to_string(),
                Label::trusted_public(),
                None,
                true,
                |resolved, _proof, in_place| {
                    put_staged(resolved, in_place, None, |file| {
                        use std::io::Write;
                        file.write_all(b"the trusted replacement\n")
                    })
                },
            )
            .unwrap();

        assert_eq!(
            std::fs::read_to_string(root.join("b.txt")).unwrap(),
            "UNTRUSTED_OLD_BYTES\n"
        );
        let snapshot = authority.snapshot();
        assert!(snapshot.is_trusted("a.txt"));
        assert!(
            !snapshot.is_trusted("b.txt"),
            "b.txt holds the untrusted old bytes and was trusted"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// TRUST-4, WRITE-10 and TRUST-10 where the lookup of the file's names cannot finish. b.txt is
    /// a hard link of a.txt that the lookup does not find, so the file has more names than the
    /// write found. It might be outside the working directory, so the write is refused with
    /// nothing written: a.txt and b.txt hold the old bytes, are still one file, no stage is left,
    /// and the trust of both names is as it was.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_file_whose_hard_links_cannot_all_be_found_is_not_written() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        use std::os::unix::fs::MetadataExt;
        let root = crate::testutil::scratch_dir("bravebot-staged-hard-link-unfound");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), "UNTRUSTED_OLD_BYTES\n").unwrap();
        std::fs::hard_link(root.join("a.txt"), root.join("b.txt")).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        trust.distrust("a.txt");
        let authority = FileAuthority::new(trust);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .unwrap()
        .with_file_authority(authority.clone());
        workspace.stop_link_walks_after(0);
        let trusted_before = [
            authority.snapshot().is_trusted("a.txt"),
            authority.snapshot().is_trusted("b.txt"),
        ];

        let result = workspace.write_released(
            &mut policy,
            "a.txt".to_string(),
            Label::trusted_public(),
            None,
            true,
            |resolved, _proof, in_place| {
                put_staged(resolved, in_place, None, |file| {
                    use std::io::Write;
                    file.write_all(b"the trusted replacement\n")
                })
            },
        );

        assert!(
            matches!(&result, Err(WorkspaceError::Io { .. })),
            "a file with a name the write did not find was written: {result:?}"
        );
        for name in ["a.txt", "b.txt"] {
            assert_eq!(
                std::fs::read_to_string(root.join(name)).unwrap(),
                "UNTRUSTED_OLD_BYTES\n",
                "{name} was changed by a write that was refused"
            );
        }
        assert_eq!(
            [
                authority.snapshot().is_trusted("a.txt"),
                authority.snapshot().is_trusted("b.txt")
            ],
            trusted_before,
            "a write that was refused changed what is trusted"
        );
        assert_eq!(
            std::fs::metadata(root.join("a.txt")).unwrap().ino(),
            std::fs::metadata(root.join("b.txt")).unwrap().ino()
        );
        assert_eq!(names_in(&root), ["a.txt", "b.txt"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// DOWNLOAD-1, IMAGEGEN-7 and WRITE-10 on the path that writes in place: a.txt has a hard link,
    /// b.txt, that the lookup does not find. A streamed body that fails, whether part way or after
    /// all of it is out as a cancellation after the last piece does, leaves a.txt and b.txt holding
    /// the old bytes, the same file, with no stage beside them. A write that opens the file in place
    /// before the body is complete truncates it and leaves what was written.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_streamed_body_that_fails_leaves_a_file_written_in_place_as_it_was() {
        use std::os::unix::fs::MetadataExt;
        for whole in [false, true] {
            let root = crate::testutil::scratch_dir(&format!("bravebot-in-place-fails-{whole}"));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("a.txt"), "the original\n").unwrap();
            std::fs::hard_link(root.join("a.txt"), root.join("b.txt")).unwrap();
            let workspace = Workspace::new(&root).unwrap();
            workspace.stop_link_walks_after(0);
            let mut sink = bravebot_core::RecordingSink::new();
            let mut policy = endorsed_write("a.txt", &mut sink);

            let result = workspace.write_streamed_endorsed(
                &mut policy,
                &Labelled::new("a.txt".to_string(), Label::untrusted_public()),
                Label::trusted_public(),
                None,
                None,
                |file: &mut std::fs::File, _| {
                    use std::io::Write;
                    let body = b"PARTIAL_BODY_SENTINEL\n";
                    file.write_all(if whole { body } else { &body[..4] })?;
                    Err(std::io::Error::other("the body stopped"))
                },
            );

            assert!(
                matches!(&result, Err(WorkspaceError::Io { detail, .. })
                    if detail == "the body stopped"),
                "{whole}: {result:?}"
            );
            for name in ["a.txt", "b.txt"] {
                assert_eq!(
                    std::fs::read_to_string(root.join(name)).unwrap(),
                    "the original\n",
                    "{whole}: {name} was changed by a body that failed"
                );
            }
            assert_eq!(
                std::fs::metadata(root.join("a.txt")).unwrap().ino(),
                std::fs::metadata(root.join("b.txt")).unwrap().ino(),
                "{whole}"
            );
            assert_eq!(names_in(&root), ["a.txt", "b.txt"], "{whole}");
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    /// WRITE-10 and TRUST-10 on the path that writes in place: a link to a file outside the
    /// workspace, put at the name after it was resolved, here while the replaced file is read for
    /// undo, fails the write. The file outside keeps its bytes, the hard link keeps the old bytes,
    /// and no stage is left. A write that followed the link would write the file outside.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_link_put_at_a_name_written_in_place_fails_the_write_and_is_not_followed() {
        let base = crate::testutil::scratch_dir("bravebot-in-place-link-after-resolve");
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("root");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join("a.txt"), "the original\n").unwrap();
        std::fs::hard_link(root.join("a.txt"), root.join("b.txt")).unwrap();
        let victim = outside.join("victim.txt");
        std::fs::write(&victim, "the person's own file\n").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        workspace.stop_link_walks_after(0);
        let planted = victim.clone();
        workspace.hold_backup_reads(move |resolved| {
            std::fs::remove_file(resolved).unwrap();
            std::os::unix::fs::symlink(&planted, resolved).unwrap();
        });
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("a.txt", &mut sink);

        let result = workspace.write_streamed_endorsed(
            &mut policy,
            &Labelled::new("a.txt".to_string(), Label::untrusted_public()),
            Label::trusted_public(),
            None,
            None,
            |file: &mut std::fs::File, _| {
                use std::io::Write;
                file.write_all(b"the replacement\n")
            },
        );

        assert!(
            matches!(&result, Err(WorkspaceError::Io { .. })),
            "{result:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&victim).unwrap(),
            "the person's own file\n"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("b.txt")).unwrap(),
            "the original\n"
        );
        assert_eq!(names_in(&outside), ["victim.txt"]);
        assert_eq!(names_in(&root), ["a.txt", "b.txt"]);
        std::fs::remove_dir_all(base).unwrap();
    }

    /// A write of a trusted path ([`Workspace::write`], which the person's restores and the
    /// memory writes use) still writes the file in place with `std::fs::write` and is not staged,
    /// so a hard link to the file sees the new bytes. A staged write breaks the link and leaves the
    /// other name holding the old bytes.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_trusted_write_still_writes_in_place_and_keeps_a_hard_link() {
        let root = crate::testutil::scratch_dir("bravebot-trusted-write-in-place");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), "before\n").unwrap();
        std::fs::hard_link(root.join("a.txt"), root.join("b.txt")).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("a.txt", &mut sink);

        workspace
            .write(
                &mut policy,
                &Labelled::trusted("a.txt".to_string()),
                &Labelled::trusted("after\n".to_string()),
            )
            .unwrap();

        assert_eq!(
            std::fs::read_to_string(root.join("a.txt")).unwrap(),
            "after\n"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("b.txt")).unwrap(),
            "after\n"
        );
        assert_eq!(names_in(&root), ["a.txt", "b.txt"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// TRUST-10 and WRITE-10 for a name that is a hard link to a file outside the working
    /// directory, written by each path that writes in place: a trusted write ([`Workspace::write`]),
    /// an approved write whose lookup of names could not finish, and a put back of old bytes
    /// (rewind and `/hunks`). Each is refused, and the file outside keeps its bytes and is not
    /// truncated. The regression it rejects: an open with `O_TRUNC`, or a `set_len(0)` before the
    /// link count is looked at, which empties the file outside and writes the new bytes into it.
    /// The link is made as the test user, so no `protected_hardlinks` setting decides the result.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_write_in_place_does_not_change_a_file_hard_linked_to_one_outside() {
        enum By {
            Trusted,
            Approved,
            PutBack,
        }
        for (label, by) in [
            ("trusted", By::Trusted),
            ("approved", By::Approved),
            ("put-back", By::PutBack),
        ] {
            let base =
                crate::testutil::scratch_dir(&format!("bravebot-write-outside-link-{label}"));
            let _ = std::fs::remove_dir_all(&base);
            let root = base.join("root");
            let outside = base.join("outside");
            std::fs::create_dir_all(&root).unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            let victim = outside.join("victim.txt");
            std::fs::write(&victim, "the person's own file\n").unwrap();
            std::fs::hard_link(&victim, root.join("linked.txt")).unwrap();
            let workspace = Workspace::new(&root).unwrap();
            let mut sink = bravebot_core::RecordingSink::new();
            let mut policy = endorsed_write("linked.txt", &mut sink);
            let name = || Labelled::new("linked.txt".to_string(), Label::untrusted_public());

            let result = match by {
                By::Trusted => workspace
                    .write(
                        &mut policy,
                        &Labelled::trusted("linked.txt".to_string()),
                        &Labelled::trusted("OVERWRITTEN\n".to_string()),
                    )
                    .map(|_| ()),
                By::Approved => {
                    workspace.stop_link_walks_after(0);
                    workspace
                        .write_endorsed(
                            &mut policy,
                            &name(),
                            &Labelled::new("OVERWRITTEN\n".to_string(), Label::untrusted_public()),
                        )
                        .map(|_| ())
                }
                By::PutBack => workspace.put_back_asked(
                    &workspace.root().join("linked.txt"),
                    &Before::Bytes(b"OVERWRITTEN\n".to_vec()),
                    None,
                ),
            };

            assert!(result.is_err(), "{label}: the write answered {result:?}");
            assert_eq!(
                std::fs::read_to_string(&victim).unwrap(),
                "the person's own file\n",
                "{label}: the file outside was changed"
            );
            assert_eq!(
                std::fs::read_to_string(root.join("linked.txt")).unwrap(),
                "the person's own file\n",
                "{label}: the name inside was changed"
            );
            assert_eq!(names_in(&outside), ["victim.txt"], "{label}");
            assert_eq!(names_in(&root), ["linked.txt"], "{label}: a stage was left");
            std::fs::remove_dir_all(base).unwrap();
        }
    }

    /// A stage that replaces a file is created with mode 0600, so bytes bound for a private file
    /// are not readable by another account while they are staged, and the replaced file then keeps
    /// its own mode. A file made at a new name gets the mode `std::fs::write` gives one. A stage
    /// made at the umask's mode is readable by others where the umask allows that. A stage made
    /// 0600 for a new name too would make every new file private.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_stage_replacing_a_file_is_private_until_it_takes_the_files_mode() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let root = crate::testutil::scratch_dir("bravebot-stage-mode");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("shared.txt"), "before\n").unwrap();
        std::fs::set_permissions(
            root.join("shared.txt"),
            std::fs::Permissions::from_mode(0o640),
        )
        .unwrap();
        std::fs::write(root.join("reference.txt"), "made in place\n").unwrap();
        let workspace = Workspace::new(&root).unwrap();

        let mut staged_mode = None;
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("shared.txt", &mut sink);
        workspace
            .write_streamed_endorsed(
                &mut policy,
                &Labelled::new("shared.txt".to_string(), Label::untrusted_public()),
                Label::trusted_public(),
                None,
                None,
                |file: &mut std::fs::File, _| {
                    use std::io::Write;
                    staged_mode = Some(file.metadata()?.permissions().mode() & 0o777);
                    file.write_all(b"after\n")
                },
            )
            .unwrap();
        assert_eq!(staged_mode, Some(0o600));
        assert_eq!(mode(&root.join("shared.txt")), 0o640);

        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("fresh.txt", &mut sink);
        workspace
            .write_endorsed(
                &mut policy,
                &Labelled::new("fresh.txt".to_string(), Label::untrusted_public()),
                &Labelled::trusted("new\n".to_string()),
            )
            .unwrap();
        assert_eq!(
            mode(&root.join("fresh.txt")),
            mode(&root.join("reference.txt"))
        );
        assert_eq!(
            names_in(&root),
            ["fresh.txt", "reference.txt", "shared.txt"]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// An approved edit that fails after part of the edited text is out leaves the file holding
    /// what it held and no stage beside it. An edit that wrote the file in place would truncate
    /// it and leave the part that was written. An edit applies only to a file that exists, so
    /// there is no new destination to check here.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn an_approved_edit_that_fails_part_way_leaves_the_file_as_it_was() {
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let root = crate::testutil::scratch_dir("bravebot-staged-edit-failure");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("notes.txt"), "the original\n").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .unwrap()
        .with_trust({
            let mut trust = TrustStore::new(workspace.root());
            trust.trust("notes.txt");
            trust
        });
        policy.issue_grant("file_write", "path", "notes.txt".to_string());
        let read_at = policy.file_authority().stamp_of("notes.txt");
        workspace.fail_staged_write_after(4);

        let result = workspace.write_endorsed_if_unchanged(
            &mut policy,
            &Labelled::new("notes.txt".to_string(), Label::untrusted_public()),
            &Labelled::new(
                "PARTIAL_EDIT_SENTINEL, the original\n".to_string(),
                Label::untrusted_public(),
            ),
            "the original\n",
            read_at,
        );

        assert!(
            matches!(&result, Err(WorkspaceError::Io { detail, .. })
                if detail == "test failure after partial output"),
            "{result:?}"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("notes.txt")).unwrap(),
            "the original\n"
        );
        assert_eq!(names_in(&root), ["notes.txt"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// WRITE-10 and TRUST-10 on the path that writes in place, through `write_endorsed`: a.txt has
    /// a hard link, b.txt, that the lookup does not find, so the file has a name the write did not
    /// find, which may be outside the working directory. The write is refused with nothing
    /// written, both names hold the old bytes and are still one file, and no stage is left. A
    /// write that truncated first would leave both names empty or holding the new bytes.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn an_approved_write_of_a_file_with_an_unfound_hard_link_is_refused_and_changes_neither_name() {
        use std::os::unix::fs::MetadataExt;
        let root = crate::testutil::scratch_dir("bravebot-in-place-endorsed-hard-link");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), "the original\n").unwrap();
        std::fs::hard_link(root.join("a.txt"), root.join("b.txt")).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        workspace.stop_link_walks_after(0);
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("a.txt", &mut sink);

        let result = workspace.write_endorsed(
            &mut policy,
            &Labelled::new("a.txt".to_string(), Label::untrusted_public()),
            &Labelled::new("the replacement\n".to_string(), Label::untrusted_public()),
        );

        assert!(
            matches!(&result, Err(WorkspaceError::Io { .. })),
            "{result:?}"
        );
        for name in ["a.txt", "b.txt"] {
            assert_eq!(
                std::fs::read_to_string(root.join(name)).unwrap(),
                "the original\n",
                "{name} was changed by a write that was refused"
            );
        }
        assert_eq!(
            std::fs::metadata(root.join("a.txt")).unwrap().ino(),
            std::fs::metadata(root.join("b.txt")).unwrap().ino()
        );
        assert_eq!(names_in(&root), ["a.txt", "b.txt"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// An approved write whose copy of the replaced file's mode onto its stage fails returns the
    /// error, leaves the file with its bytes and mode, and leaves no stage in the directory.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn an_approved_write_whose_mode_copy_fails_leaves_the_file_with_its_bytes_and_mode() {
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        use std::os::unix::fs::PermissionsExt as _;
        let root = crate::testutil::scratch_dir("bravebot-staged-mode-copy-failure");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("notes.txt"), "the original\n").unwrap();
        std::fs::set_permissions(
            root.join("notes.txt"),
            std::fs::Permissions::from_mode(0o640),
        )
        .unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .unwrap()
        .with_trust({
            let mut trust = TrustStore::new(workspace.root());
            trust.trust("notes.txt");
            trust
        });
        policy.issue_grant("file_write", "path", "notes.txt".to_string());
        let read_at = policy.file_authority().stamp_of("notes.txt");
        MODE_COPY_FAILS.with(|fails| fails.set(true));

        let result = workspace.write_endorsed_if_unchanged(
            &mut policy,
            &Labelled::new("notes.txt".to_string(), Label::untrusted_public()),
            &Labelled::new("the replacement\n".to_string(), Label::untrusted_public()),
            "the original\n",
            read_at,
        );
        MODE_COPY_FAILS.with(|fails| fails.set(false));

        assert!(
            matches!(&result, Err(WorkspaceError::Io { detail, .. })
                if detail == "test failure copying the mode"),
            "{result:?}"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("notes.txt")).unwrap(),
            "the original\n"
        );
        assert_eq!(
            std::fs::metadata(root.join("notes.txt"))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777,
            0o640
        );
        assert_eq!(names_in(&root), ["notes.txt"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// An approved write into a directory where no stage can be created fails, and the file there
    /// keeps its bytes, no file appears at a new name, and nothing is left in the directory. A
    /// write that fell back to writing in place when the stage could not be made would replace the
    /// writable file and could leave it part-written.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a scratch directory from an earlier run may not exist, so restoring its mode and removing it are not failures"
    )]
    #[test]
    fn an_endorsed_write_where_no_stage_can_be_made_fails_and_leaves_the_directory() {
        use std::os::unix::fs::PermissionsExt;
        if rustix::process::geteuid().is_root() {
            // The superuser may create a file in a directory whatever its mode.
            return;
        }
        let root = crate::testutil::scratch_dir("bravebot-stage-read-only-directory");
        let shut = root.join("shut");
        let _ = std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&shut).unwrap();
        std::fs::write(shut.join("kept.txt"), "the original\n").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o555)).unwrap();
        for (named, before) in [
            ("shut/kept.txt", Some("the original\n")),
            ("shut/fresh.txt", None),
        ] {
            let mut sink = bravebot_core::RecordingSink::new();
            let mut policy = endorsed_write(named, &mut sink);

            let result = workspace.write_endorsed(
                &mut policy,
                &Labelled::new(named.to_string(), Label::untrusted_public()),
                &Labelled::trusted("the replacement\n".to_string()),
            );
            let mut sink = bravebot_core::RecordingSink::new();
            let mut policy = endorsed_write(named, &mut sink);
            let streamed = workspace.write_streamed_endorsed(
                &mut policy,
                &Labelled::new(named.to_string(), Label::untrusted_public()),
                Label::trusted_public(),
                None,
                None,
                |file: &mut std::fs::File, _| {
                    use std::io::Write;
                    file.write_all(b"the replacement\n")
                },
            );

            for result in [&result, &streamed] {
                assert!(
                    matches!(result, Err(WorkspaceError::Io { detail, .. })
                        if detail.contains("no file could be made in the directory")),
                    "{named}: {result:?}"
                );
            }
            assert_eq!(
                std::fs::read_to_string(root.join(named)).ok().as_deref(),
                before,
                "{named}"
            );
            assert_eq!(names_in(&shut), ["kept.txt"], "{named}");
        }
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    /// An approved write of a hard-linked file whose link walk did not finish, into a directory
    /// where no stage can be created, fails with the staging error and does not fall back to writing
    /// the file in place (WRITE-10). Both names keep their bytes and stay one file, and the
    /// directory is unchanged. A write that returned to the in-place path before the stage was made
    /// would write through the open file and succeed.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a scratch directory from an earlier run may not exist, so restoring its mode and removing it are not failures"
    )]
    #[test]
    fn a_file_written_in_place_where_no_stage_can_be_made_fails_and_leaves_both_names() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if rustix::process::geteuid().is_root() {
            // The superuser may create a file in a directory whatever its mode.
            return;
        }
        let root = crate::testutil::scratch_dir("bravebot-stage-read-only-in-place");
        let shut = root.join("shut");
        let _ = std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&shut).unwrap();
        std::fs::write(shut.join("kept.txt"), "the original\n").unwrap();
        std::fs::hard_link(shut.join("kept.txt"), root.join("linked.txt")).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        workspace.stop_link_walks_after(0);
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o555)).unwrap();
        let named = "shut/kept.txt";
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write(named, &mut sink);

        let result = workspace.write_endorsed(
            &mut policy,
            &Labelled::new(named.to_string(), Label::untrusted_public()),
            &Labelled::trusted("the replacement\n".to_string()),
        );
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write(named, &mut sink);
        let streamed = workspace.write_streamed_endorsed(
            &mut policy,
            &Labelled::new(named.to_string(), Label::untrusted_public()),
            Label::trusted_public(),
            None,
            None,
            |file: &mut std::fs::File, _| {
                use std::io::Write;
                file.write_all(b"the replacement\n")
            },
        );

        for result in [&result, &streamed] {
            assert!(
                matches!(result, Err(WorkspaceError::Io { detail, .. })
                    if detail.contains("no file could be made in the directory")),
                "{result:?}"
            );
        }
        for name in ["shut/kept.txt", "linked.txt"] {
            assert_eq!(
                std::fs::read_to_string(root.join(name)).unwrap(),
                "the original\n",
                "{name}"
            );
        }
        assert_eq!(
            std::fs::metadata(shut.join("kept.txt")).unwrap().ino(),
            std::fs::metadata(root.join("linked.txt")).unwrap().ino(),
            "the two names are no longer one file"
        );
        assert_eq!(names_in(&shut), ["kept.txt"]);
        assert_eq!(names_in(&root), ["linked.txt", "shut"]);
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    /// An approved write whose rename fails, here because a directory was put at the name after
    /// the write resolved it, removes its stage. That holds both where a file was replaced and
    /// where the name was new. A stage counted as kept before the rename returned would stay
    /// beside the name.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the scratch directory and the file the hook replaces may not exist, so removing them is not a failure"
    )]
    #[test]
    fn an_endorsed_write_whose_rename_fails_leaves_no_stage() {
        let root = crate::testutil::scratch_dir("bravebot-stage-rename-fails");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("kept.txt"), "the original\n").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let replaced = Arc::new(Mutex::new(Vec::new()));
        let during = Arc::clone(&replaced);
        workspace.hold_backup_reads(move |resolved| {
            let _ = std::fs::remove_file(resolved);
            std::fs::create_dir(resolved).unwrap();
            locked(&during).push(resolved.to_string());
        });
        for named in ["kept.txt", "fresh.txt"] {
            let mut sink = bravebot_core::RecordingSink::new();
            let mut policy = endorsed_write(named, &mut sink);

            let result = workspace.write_endorsed(
                &mut policy,
                &Labelled::new(named.to_string(), Label::untrusted_public()),
                &Labelled::trusted("the replacement\n".to_string()),
            );

            assert!(
                matches!(&result, Err(WorkspaceError::Io { .. })),
                "{named}: {result:?}"
            );
            assert!(
                std::fs::symlink_metadata(root.join(named))
                    .unwrap()
                    .is_dir(),
                "{named}"
            );
            assert!(names_in(&root.join(named)).is_empty(), "{named}");
        }
        assert_eq!(
            locked(&replaced).len(),
            2,
            "a name was not turned into a directory before the rename"
        );
        assert_eq!(names_in(&root), ["fresh.txt", "kept.txt"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// What a staged write records, whether it lands or fails (TRUST-4): the backup holds the bytes
    /// the file had before the write, every name of the file has a new revision, and only a write
    /// that lands publishes its body's trust, to every name. A failed write leaves every name
    /// untrusted. A backup read after the rename would hold the new bytes, and a write that
    /// recorded only the name it was made through would leave the other name's revision where an
    /// approval drawn on it would still hold.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_staged_write_records_its_backup_and_every_name_whether_it_lands_or_fails() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        for fail in [false, true] {
            let root = crate::testutil::scratch_dir(&format!("bravebot-staged-records-{fail}"));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("a.txt"), "the original\n").unwrap();
            std::fs::hard_link(root.join("a.txt"), root.join("b.txt")).unwrap();
            let workspace = Workspace::new(&root).unwrap();
            let mut trust = TrustStore::new(workspace.root());
            trust.trust(".");
            let authority = FileAuthority::new(trust);
            let before = [
                authority.revision_of("a.txt"),
                authority.revision_of("b.txt"),
            ];
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "write");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
                &mut sink,
            )
            .unwrap()
            .with_file_authority(authority.clone());
            policy.issue_grant("file_write", "path", "a.txt".to_string());
            if fail {
                workspace.fail_staged_write_after(4);
            }

            let result = workspace.write_endorsed(
                &mut policy,
                &Labelled::new("a.txt".to_string(), Label::untrusted_public()),
                &Labelled::trusted("the replacement\n".to_string()),
            );

            assert_eq!(result.is_err(), fail, "{result:?}");
            let backups = workspace.take_backups();
            assert_eq!(backups.len(), 1, "{fail}");
            assert_eq!(backups[0].path, workspace.root().join("a.txt"));
            assert_eq!(backups[0].was, Before::Bytes(b"the original\n".to_vec()));
            assert_eq!(
                backups[0].captured_trust,
                bravebot_core::label::Integrity::Trusted
            );
            for (name, was) in ["a.txt", "b.txt"].into_iter().zip(before) {
                assert!(
                    authority.revision_of(name) > was,
                    "{name} kept its revision ({fail})"
                );
            }
            let snapshot = authority.snapshot();
            if fail {
                assert!(!snapshot.is_trusted("a.txt"));
                assert!(!snapshot.is_trusted("b.txt"));
                assert_eq!(
                    std::fs::read_to_string(root.join("a.txt")).unwrap(),
                    "the original\n"
                );
            } else {
                assert!(snapshot.is_trusted("a.txt"));
                // b.txt holds the old bytes, so it has the trust they were captured with and not
                // the body's.
                assert_eq!(
                    snapshot.integrity_of("b.txt"),
                    Some(backups[0].captured_trust)
                );
                assert_eq!(
                    std::fs::read_to_string(root.join("a.txt")).unwrap(),
                    "the replacement\n"
                );
            }
            // The replacement is a new file at a.txt, so the hard link b.txt keeps the old bytes
            // whether the write landed or failed.
            assert_eq!(
                std::fs::read_to_string(root.join("b.txt")).unwrap(),
                "the original\n",
                "{fail}"
            );
            assert_eq!(names_in(&root), ["a.txt", "b.txt"], "{fail}");
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    /// An approved edit that lands leaves the file holding the edited text and nothing beside it,
    /// records the backup of what it held, moves the file's revision, and publishes the body's
    /// trust: a trusted body leaves the path trusted, an untrusted one leaves it untrusted. An edit
    /// whose effect was never completed would leave the path untrusted after a trusted body.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn an_approved_edit_that_lands_records_the_edit_and_the_trust_of_its_body() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        for trusted in [true, false] {
            let root = crate::testutil::scratch_dir(&format!("bravebot-staged-edit-{trusted}"));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("notes.txt"), "the original\n").unwrap();
            let workspace = Workspace::new(&root).unwrap();
            let mut trust = TrustStore::new(workspace.root());
            trust.trust(".");
            let authority = FileAuthority::new(trust);
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "write");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
                &mut sink,
            )
            .unwrap()
            .with_file_authority(authority.clone());
            policy.issue_grant("file_write", "path", "notes.txt".to_string());
            let read_at = authority.stamp_of("notes.txt");
            let before = authority.revision_of("notes.txt");
            let label = if trusted {
                Label::trusted_public()
            } else {
                Label::untrusted_public()
            };

            let resolved = workspace
                .write_endorsed_if_unchanged(
                    &mut policy,
                    &Labelled::new("notes.txt".to_string(), Label::untrusted_public()),
                    &Labelled::new("the edited text\n".to_string(), label),
                    "the original\n",
                    read_at,
                )
                .unwrap();

            assert_eq!(resolved, workspace.root().join("notes.txt"));
            assert_eq!(
                std::fs::read_to_string(&resolved).unwrap(),
                "the edited text\n"
            );
            assert_eq!(names_in(&root), ["notes.txt"]);
            assert!(authority.revision_of("notes.txt") > before);
            assert_eq!(
                authority.snapshot().is_trusted("notes.txt"),
                trusted,
                "the edit did not publish its body's trust"
            );
            let backups = workspace.take_backups();
            assert_eq!(backups.len(), 1);
            assert_eq!(backups[0].was, Before::Bytes(b"the original\n".to_vec()));
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    /// A staged replacement keeps the mode of the file it replaces, an executable's and a private
    /// file's included, since `keep_as` copies it onto the stage before the rename. A stage renamed
    /// with the mode it was created with leaves 0600 or the umask's mode. The mode of a new file is
    /// pinned by [`a_stage_replacing_a_file_is_private_until_it_takes_the_files_mode`].
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_staged_replacement_keeps_the_mode_of_the_file_it_replaces() {
        use std::os::unix::fs::PermissionsExt;
        let root = crate::testutil::scratch_dir("bravebot-staged-keeps-mode");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        for (named, mode) in [
            ("run.sh", 0o755),
            ("secret.txt", 0o600),
            ("shared.txt", 0o640),
        ] {
            std::fs::write(root.join(named), "before\n").unwrap();
            std::fs::set_permissions(root.join(named), std::fs::Permissions::from_mode(mode))
                .unwrap();
            let mut sink = bravebot_core::RecordingSink::new();
            let mut policy = endorsed_write(named, &mut sink);

            workspace
                .write_endorsed(
                    &mut policy,
                    &Labelled::new(named.to_string(), Label::untrusted_public()),
                    &Labelled::trusted("after\n".to_string()),
                )
                .unwrap();

            assert_eq!(
                std::fs::read_to_string(root.join(named)).unwrap(),
                "after\n"
            );
            assert_eq!(
                std::fs::metadata(root.join(named))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o7777,
                mode,
                "{named}"
            );
        }
        assert_eq!(names_in(&root), ["run.sh", "secret.txt", "shared.txt"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A staged replacement puts a new file at the path: the rename publishes the stage, so the
    /// path has a new inode afterwards. A write in place keeps the inode.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_staged_replacement_is_a_new_file_at_the_path() {
        use std::os::unix::fs::MetadataExt;
        let root = crate::testutil::scratch_dir("bravebot-staged-new-inode");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("notes.txt"), "before\n").unwrap();
        let was = std::fs::metadata(root.join("notes.txt")).unwrap().ino();
        let workspace = Workspace::new(&root).unwrap();
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("notes.txt", &mut sink);

        workspace
            .write_endorsed(
                &mut policy,
                &Labelled::new("notes.txt".to_string(), Label::untrusted_public()),
                &Labelled::trusted("after\n".to_string()),
            )
            .unwrap();

        assert_ne!(
            std::fs::metadata(root.join("notes.txt")).unwrap().ino(),
            was,
            "the path kept its inode"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A staged replacement does not keep the extended attributes of the file it replaces: they
    /// belong to the old inode, and the stage has none. A write in place keeps them. Skipped where
    /// the file system takes no extended attribute from this account.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_staged_replacement_does_not_keep_extended_attributes() {
        let root = crate::testutil::scratch_dir("bravebot-staged-xattrs");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("notes.txt");
        std::fs::write(&file, "before\n").unwrap();
        let name = "user.bravebot.test";
        if rustix::fs::setxattr(&file, name, b"kept?", rustix::fs::XattrFlags::empty()).is_err() {
            std::fs::remove_dir_all(root).unwrap();
            return;
        }
        let mut buffer = [0u8; 16];
        assert_eq!(rustix::fs::getxattr(&file, name, &mut buffer).unwrap(), 5);
        let workspace = Workspace::new(&root).unwrap();
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = endorsed_write("notes.txt", &mut sink);

        workspace
            .write_endorsed(
                &mut policy,
                &Labelled::new("notes.txt".to_string(), Label::untrusted_public()),
                &Labelled::trusted("after\n".to_string()),
            )
            .unwrap();

        assert_eq!(std::fs::read_to_string(&file).unwrap(), "after\n");
        assert!(
            rustix::fs::getxattr(&file, name, &mut buffer).is_err(),
            "the extended attribute was kept"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A second write to a path an effect already holds is refused, in words about the reservation
    /// rather than about a version.
    ///
    /// Two writers interleaved on one path leave one writer's bytes on disk under the other's
    /// integrity, which is what the reservation exists to prevent. Reporting it as
    /// [`WorkspaceError::Stale`] would say the version moved under this write and invite the caller
    /// to read again and retry, which is advice for a write that lost a race. This one never
    /// started, and the path is held by something still running.
    #[test]
    fn a_second_write_to_a_reserved_path_is_refused_as_contended() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        use std::sync::mpsc;
        let root = crate::testutil::scratch_dir("bravebot-write-contended");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create scratch");
        std::fs::write(root.join("shared.txt"), "original text").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let authority = FileAuthority::new(trust);
        let (entered, observed) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        *workspace.after_write.lock().unwrap() = Some(WriteInterruption { entered, resume });

        fn writing(
            authority: FileAuthority,
            sink: &mut RecordingSink,
        ) -> Policy<'_, RecordingSink> {
            let mut routing = Routing::new();
            routing.insert_trusted("task", "write");
            Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
                sink,
            )
            .unwrap()
            .with_file_authority(authority)
        }

        let child_workspace = workspace.clone();
        let child_authority = authority.clone();
        let writer = std::thread::spawn(move || {
            let mut sink = RecordingSink::new();
            let mut policy = writing(child_authority, &mut sink);
            child_workspace.write(
                &mut policy,
                &Labelled::trusted("shared.txt".to_string()),
                &Labelled::trusted("FIRST_WRITER".to_string()),
            )
        });
        observed
            .recv_timeout(Duration::from_secs(5))
            .expect("effect reached disk");

        let mut sink = RecordingSink::new();
        let mut policy = writing(authority.clone(), &mut sink);
        let refused = workspace
            .write(
                &mut policy,
                &Labelled::trusted("shared.txt".to_string()),
                &Labelled::trusted("SECOND_WRITER".to_string()),
            )
            .expect_err("a path another effect holds was written anyway");
        assert!(
            matches!(&refused, WorkspaceError::Contended { path } if path == "shared.txt"),
            "the wrong refusal, so a caller cannot tell contention from a stale version: {refused:?}"
        );
        assert_eq!(
            refused.to_string(),
            "another write to 'shared.txt' is still in progress, so nothing was written"
        );

        release.send(false).unwrap();
        writer.join().unwrap().expect("the first write finished");
        assert_eq!(
            std::fs::read_to_string(root.join("shared.txt")).unwrap(),
            "FIRST_WRITER",
            "the refused write reached the file anyway"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A door that opens a directory by name hands the trust map the name it resolved to, so a name
    /// the map cannot key a rule under is one no door may open: the rule would be keyed inside the
    /// project, where the answer given about the project at startup covers it (TRUST-18). Said
    /// about the resolved name directly, because canonicalising on a platform that spells its paths
    /// from `/` always hands back a name that is a key, so neither door can reach its own refusal
    /// where the tests run.
    ///
    /// A share or a device path has no `/`-spelling on a host where a backslash separates, and
    /// neither has a drive letter on one where it does not, since there `C:\other` is a file name.
    #[test]
    fn a_directory_the_trust_map_cannot_key_is_refused() {
        assert!(refuse_unkeyable(Path::new("/other"), "/other", false).is_ok());

        let refused = refuse_unkeyable(Path::new("C:\\other"), "C:\\other", false)
            .expect_err("a directory whose rule could not be keyed was opened");
        assert_eq!(
            refused.to_string(),
            "'C:\\other' is not usable: is not spelled from '/', so no trust rule can be keyed under it"
        );
        for unkeyable in [r"\\server\share", r"\\?\UNC\server\share", r"\\.\C:\other"] {
            assert!(
                refuse_unkeyable(Path::new(unkeyable), unkeyable, true).is_err(),
                "{unkeyable} was opened with no key to hold its rule under"
            );
        }
        assert!(
            refuse_unkeyable(Path::new("C:other"), "C:other", true).is_err(),
            "a name relative to wherever the process last was on a drive was opened"
        );
    }

    /// Each door that opens a directory by name asks for the refusal itself, so a share, a device
    /// path or a drive-relative name is refused by `/add-dir` and by `/cd` alike (TRUST-18). The
    /// guard is tested alone above; a door that stopped calling it would still pass that test, and
    /// `/cd` would then replace the working directory with a name the map reads inside the project.
    /// Each door is given the host's answer, so the Windows answer is asked of it where the tests
    /// run. A refused move leaves the working directory where it was.
    #[test]
    fn each_door_that_opens_a_directory_by_name_refuses_one_the_trust_map_cannot_key() {
        let base = crate::testutil::scratch_dir("bravebot-unkeyable-doors");
        let _ = std::fs::remove_dir_all(&base);
        let project = base.join("project");
        let elsewhere = base.join("elsewhere");
        std::fs::create_dir_all(&project).expect("create the project");
        std::fs::create_dir_all(&elsewhere).expect("create a directory beside it");
        let elsewhere = elsewhere.canonicalize().expect("canonical name");
        let named = elsewhere.to_str().expect("utf-8 path");

        let mut workspace = Workspace::new(&project).expect("workspace");
        let root = workspace.root().to_path_buf();

        for (unkeyable, backslash_separates) in [
            (r"\\server\share\x", true),
            (r"\\?\UNC\server\share", true),
            ("C:other", true),
            (r"C:\other", false),
        ] {
            let opened = workspace
                .admit_resolved_directory(unkeyable, PathBuf::from(unkeyable), backslash_separates)
                .expect_err("the door that adds a directory opened a name with no key");
            assert!(
                matches!(&opened, WorkspaceError::Invalid { path, .. } if path == unkeyable),
                "{unkeyable}: {opened:?}"
            );
            let moved = workspace
                .move_root_to(unkeyable, PathBuf::from(unkeyable), backslash_separates)
                .expect_err("the door that moves the root moved it to a name with no key");
            assert!(
                matches!(&moved, WorkspaceError::Invalid { path, .. } if path == unkeyable),
                "{unkeyable}: {moved:?}"
            );
            assert_eq!(
                workspace.root(),
                root,
                "{unkeyable}: a refused move changed the working directory"
            );
        }
        assert!(workspace.added_directories().is_empty());

        // The same doors admit a name the map can key, so the refusals above are the key's.
        assert_eq!(
            workspace
                .admit_resolved_directory(named, elsewhere.clone(), BACKSLASH_SEPARATES)
                .expect("a directory with a key was refused"),
            elsewhere
        );
        let moved = workspace
            .move_root_to(named, elsewhere.clone(), BACKSLASH_SEPARATES)
            .expect("a move to a directory with a key was refused");
        assert_eq!(moved.root, elsewhere);
        assert_eq!(workspace.root(), elsewhere);
        std::fs::remove_dir_all(base).unwrap();
    }

    /// The public doors, `/add-dir` (`resolve_directory`) and `/cd` (`change_root`), ask the
    /// refusal of an unkeyable name with the host's answer about what separates, so on a host
    /// where a backslash separates an ordinary directory, which the platform canonicalises as
    /// `\\?\C:\...`, is admitted and a share is refused (TRUST-18). The test above gives the
    /// inner functions the answer; this one gives it to the workspace and calls the doors. A door
    /// that passed a literal `false` would refuse every real directory on Windows, and nothing run
    /// on another host would notice.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_public_doors_admit_an_ordinary_directory_where_a_backslash_separates() {
        fn named_as_it_is(name: &str) -> Result<PathBuf, WorkspaceError> {
            Ok(PathBuf::from(name))
        }

        let base = crate::testutil::scratch_dir("bravebot-door-host");
        std::fs::remove_dir_all(&base).ok();
        std::fs::create_dir_all(&base).expect("create the project");

        let windows = Workspace::new(&base)
            .expect("workspace")
            .with_door_host(true, named_as_it_is);
        assert_eq!(
            windows
                .resolve_directory(r"\\?\C:\other")
                .expect("the door that adds a directory refused an ordinary Windows directory"),
            PathBuf::from(r"\\?\C:\other")
        );
        let refused = windows
            .resolve_directory(r"\\server\share\x")
            .expect_err("the door that adds a directory opened a share");
        assert!(
            matches!(&refused, WorkspaceError::Invalid { path, .. } if path == r"\\server\share\x"),
            "{refused:?}"
        );

        let mut windows = windows;
        let root = windows.root().to_path_buf();
        let moved = windows
            .change_root(r"\\?\C:\other")
            .expect("the door that moves the root refused an ordinary Windows directory");
        assert_eq!(moved.root, PathBuf::from(r"\\?\C:\other"));
        assert_eq!(moved.closed, vec![root]);
        let mut windows = Workspace::new(&base)
            .expect("workspace")
            .with_door_host(true, named_as_it_is);
        let root = windows.root().to_path_buf();
        windows
            .change_root(r"\\server\share\x")
            .expect_err("the door that moves the root moved it to a share");
        assert_eq!(windows.root(), root);

        // The host where a backslash does not separate keeps refusing the same name: `C:\other`
        // is a file name there, which the key cannot spell from `/`.
        let elsewhere = Workspace::new(&base)
            .expect("workspace")
            .with_door_host(false, named_as_it_is);
        elsewhere
            .resolve_directory(r"\\?\C:\other")
            .expect_err("a drive-letter name was admitted where a backslash does not separate");
        std::fs::remove_dir_all(base).unwrap();
    }

    /// A directory named through a network path is refused from its text before the file system is
    /// asked about it, by every door that opens or moves to a directory by name (TRUST-18). The
    /// resolver is the real one here: a test that supplies its own replaces the function that does
    /// the refusing.
    ///
    /// The directory exists and is named `//<its path>`, which a Unix host reads as an ordinary
    /// absolute path to it, so a door that resolved the name first would admit it. Where a backslash
    /// is the first separator the name is relative on Unix and a refusal after resolution reports
    /// another reason, so each is checked for the reason it is given.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn every_door_refuses_a_network_path_before_the_file_system_is_asked() {
        let base = crate::testutil::scratch_dir("bravebot-network-path-doors");
        std::fs::remove_dir_all(&base).ok();
        let project = base.join("project");
        let beside = base.join("beside");
        std::fs::create_dir_all(&project).expect("create the project");
        std::fs::create_dir_all(&beside).expect("create a directory beside it");
        let beside = beside.canonicalize().expect("canonical name");
        let doubled = format!("/{}", beside.to_str().expect("utf-8 path"));
        #[cfg(unix)]
        assert!(
            Path::new(&doubled).is_dir(),
            "the fixture must name a directory that exists on a Unix host"
        );

        let refused_for_its_kind = |error: &WorkspaceError, name: &str| {
            assert!(
                matches!(error, WorkspaceError::NetworkPath { path } if path == name),
                "{name}: {error:?}"
            );
        };
        let mut workspace = Workspace::new(&project).expect("workspace");
        let root = workspace.root().to_path_buf();
        for name in [
            doubled.as_str(),
            r"\\host\share\x",
            "//host/share/x",
            r"\\?\UNC\host\share\x",
            r"\\.\C:\other",
            r"\/host\share",
        ] {
            refused_for_its_kind(&workspace.resolve_directory(name).expect_err(name), name);
            refused_for_its_kind(&workspace.add_directory(name).expect_err(name), name);
            refused_for_its_kind(&workspace.open_directory(name).expect_err(name), name);
            refused_for_its_kind(
                &workspace.reopen_directory(name, None).expect_err(name),
                name,
            );
            refused_for_its_kind(&workspace.change_root(name).expect_err(name), name);
        }
        assert_eq!(workspace.root(), root, "a refused move changed the root");
        assert!(workspace.added_directories().is_empty());

        // The same directory named plainly is admitted, so the refusals above are the name's.
        assert_eq!(
            workspace
                .add_directory(beside.to_str().expect("utf-8 path"))
                .expect("an ordinary directory was refused"),
            beside
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    /// A name this machine's own share gives, `\\localhost\C$\work`, is keyed as the drive path it
    /// names (TRUST-18), so a person who types it is not refused as a network path: it goes on to the
    /// checks that follow. A share on another host and a device path are refused whoever typed them.
    /// On a host where such a name is relative the next check is "must be an absolute path", which
    /// is the reason this test looks for.
    #[test]
    fn a_typed_name_on_this_machines_own_share_is_not_refused_as_a_network_path() {
        for own in [
            r"\\localhost\C$\work",
            r"\\LOCALHOST.\c$\work",
            r"\\?\UNC\localhost\C$\work",
            r"\\127.0.0.1\C$\work",
            "//localhost/C$/work",
        ] {
            let error = reach::existing_directory(own);
            assert!(
                !matches!(&error, Err(WorkspaceError::NetworkPath { .. })),
                "{own} was refused as a network path: {error:?}"
            );
        }
        for other in [
            r"\\server\C$\work",
            r"\\localhost\share\work",
            r"\\.\C:\work",
        ] {
            assert!(
                matches!(
                    reach::existing_directory(other),
                    Err(WorkspaceError::NetworkPath { .. })
                ),
                "{other} was not refused as a network path"
            );
        }
    }

    /// A name a settings file gave is refused whole when it is a network path, this machine's own
    /// share included, since a checkout supplies it and a person who wants a drive writes the drive
    /// letter (TRUST-18, PERM-13). The text alone decides, and an ordinary name is left to the
    /// door.
    #[test]
    fn a_network_path_named_by_settings_is_refused_whatever_share_it_names() {
        for name in [
            r"\\host\share\x",
            "//host/share/x",
            r"\\localhost\C$\work",
            r"\\?\UNC\localhost\C$\work",
            r"\\.\pipe\x",
        ] {
            assert!(
                matches!(refuse_network_path_from_settings(name), Err(WorkspaceError::NetworkPath { path })
                    if path == name),
                "{name} was not refused"
            );
        }
        for name in [
            "../shared",
            "/opt/other",
            r"C:\work",
            r"\\?\C:\work",
            "~/notes",
            "",
        ] {
            assert!(
                refuse_network_path_from_settings(name).is_ok(),
                "{name} was refused as a network path"
            );
        }
    }

    /// Windows hands back a directory it canonicalised as `\\?\C:\...`, and a planner names one as
    /// `C:\...`, so both have to reach the one key a rule about the directory is held under, and
    /// that key has to read as a root rather than as a name under the project. The same name is a
    /// file in the project where a backslash is a filename byte, and keeps its spelling there.
    #[test]
    fn a_directory_on_a_drive_letter_is_opened_under_a_key_spelled_from_slash() {
        let root = crate::testutil::scratch_dir("bravebot-drive-letter-key");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create scratch");
        let workspace = Workspace::new(&root).unwrap();

        assert!(
            refuse_unkeyable(Path::new(r"\\?\C:\other"), r"C:\other", true).is_ok(),
            "a directory on a drive letter was refused"
        );
        assert_eq!(
            workspace.keyed(r"C:\elsewhere\secret.txt", true, None),
            "/C:/elsewhere/secret.txt",
            "a drive-letter name outside every open directory was keyed under the project"
        );

        assert_eq!(
            workspace.keyed(r"C:\notes", false, None),
            r"C:\notes",
            "a file whose name holds a backslash was keyed as a drive"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A name typed through this machine's own administrative share opens the file the drive
    /// path names, and every caller of [`Workspace::trust_key`] (the file tools, a `run`
    /// redirection's destination, the trust map's lookups) asks the map under that name, so a
    /// share spelling reaches the key of the drive path and not a key of its own that no rule
    /// covers (TRUST-4, TRUST-18). The host's answer is given, so this runs on any host: a `run`
    /// redirection through `\\localhost\C$\...` can only be written on Windows. The same name is
    /// an ordinary file name where a backslash does not separate, and keeps its spelling.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_name_on_this_machines_own_share_is_asked_of_the_map_as_the_drive_path_it_names() {
        let root = crate::testutil::scratch_dir("bravebot-own-share-key");
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).expect("create scratch");
        let mut workspace = Workspace::new(&root).expect("workspace");
        workspace.root = PathBuf::from(r"\\?\C:\work\project");

        // Where a backslash separates and `C:\...` is an absolute path, the drive spelling is
        // reduced to the name below the root; elsewhere it is the full drive key. The share
        // spellings have to reach whichever key the drive spelling reaches.
        let drive_key = workspace.keyed(r"C:\work\project\out.txt", true, None);
        let expected = match cfg!(windows) {
            true => "out.txt",
            false => "/C:/work/project/out.txt",
        };
        assert_eq!(
            drive_key, expected,
            "the drive spelling was keyed as {drive_key}"
        );
        for named in [
            r"\\localhost\C$\work\project\out.txt",
            r"\\?\UNC\localhost\C$\work\project\out.txt",
            r"\\127.0.0.1\C$\work\project\out.txt",
            r"\\127.0.0.2\C$\work\project\out.txt",
            r"\\localhost.\C$\work\project\out.txt",
            r"\\?\unc\localhost\C$\work\project\out.txt",
            r"\\.\UNC\localhost\C$\work\project\out.txt",
        ] {
            assert_eq!(
                workspace.below_root_where(named, true).as_deref(),
                Some("out.txt"),
                "'{named}' was not below the root it lands in"
            );
            assert_eq!(
                workspace.keyed(named, true, None),
                drive_key,
                "'{named}' was keyed under a name of its own"
            );
        }
        assert_eq!(
            workspace.keyed(r"\\localhost\C$\elsewhere\secret.txt", true, None),
            workspace.keyed(r"C:\elsewhere\secret.txt", true, None),
            "a file outside the project has one key through either spelling"
        );
        assert_eq!(
            workspace.keyed(r"\\localhost\C$\notes", false, None),
            r"\\localhost\C$\notes",
            "a file whose name holds backslashes was keyed as a share"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// What the drive-letter key is for: the project's own answer decides the project and nothing
    /// else on the disk, and a rule about a directory opened by name decides the files in it,
    /// including the project where that directory holds it (TRUST-18). Each would be decided by the
    /// project's rule, or by none, if a drive-letter name were read under the working directory.
    #[test]
    fn a_rule_keyed_on_a_drive_letter_decides_that_directory_and_nothing_else() {
        use bravebot_core::TrustStore;
        use bravebot_core::label::Integrity;

        let key = |name: &str| to_key(name, true).into_owned();
        let mut trust = TrustStore::new(key(r"\\?\C:\work\project"));
        trust.trust(".");
        trust.distrust(&key(r"\\?\C:\fetched"));

        assert_eq!(
            trust.integrity_of(&key(r"C:\work\project\src\main.rs")),
            Some(Integrity::Trusted),
            "the answer about the project did not reach a file in it"
        );
        assert_ne!(
            trust.integrity_of(&key(r"C:\elsewhere\secret.txt")),
            Some(Integrity::Trusted),
            "the answer about the project decided a file outside it"
        );
        assert_eq!(
            trust.integrity_of(&key(r"C:\fetched\page.html")),
            Some(Integrity::Untrusted),
            "a rule about an opened directory did not reach a file in it"
        );

        let mut above = TrustStore::new(key(r"\\?\C:\work\project"));
        above.distrust(&key(r"\\?\C:\work"));
        assert_eq!(
            above.integrity_of("src/main.rs"),
            Some(Integrity::Untrusted),
            "a rule about a directory holding the project did not reach the project"
        );
    }

    /// A name is respelled by kind of space in its last component alone (READ-11): the directory
    /// part is kept, the name is never among its own candidates, and the direction does not matter.
    #[test]
    fn space_variants_change_only_the_kind_of_space_in_the_last_component() {
        assert!(space_variants("nospace.png").is_empty());
        let variants = space_variants("dir with space/Shot 10.30.12 PM.png");
        assert!(variants.contains(&"dir with space/Shot\u{a0}10.30.12\u{a0}PM.png".to_string()));
        assert!(variants.contains(&"dir with space/Shot 10.30.12\u{202f}PM.png".to_string()));
        assert!(variants.iter().all(|v| v.starts_with("dir with space/")));
        assert!(
            variants
                .iter()
                .all(|v| v != "dir with space/Shot 10.30.12 PM.png")
        );
        let reverse = space_variants("Shot 10.30.12\u{202f}PM.png");
        assert!(reverse.contains(&"Shot 10.30.12 PM.png".to_string()));
    }

    /// A name that is not there is respelled to the file that is, and a name that is there is not.
    #[test]
    fn a_missing_name_is_respelled_to_the_file_that_differs_in_its_spaces() {
        let root = crate::testutil::scratch_dir("respelled-when-missing");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create scratch");
        std::fs::write(root.join("Shot 10.30.12\u{202f}PM.png"), b"x").unwrap();
        std::fs::write(root.join("Here today.txt"), b"x").unwrap();
        let workspace = Workspace::new(&root).unwrap();

        assert_eq!(
            workspace
                .respelled_when_missing("Shot 10.30.12 PM.png")
                .as_deref(),
            Some("Shot 10.30.12\u{202f}PM.png")
        );
        assert_eq!(
            workspace
                .respelled_when_missing("Here\u{a0}today.txt")
                .as_deref(),
            Some("Here today.txt")
        );
        assert_eq!(
            workspace.respelled_when_missing("Here today.txt"),
            None,
            "a name that exists is never respelled"
        );
        assert_eq!(workspace.respelled_when_missing("absent file.txt"), None);
    }

    /// [`Workspace::respelled_directory_when_missing`] on the same terms as the file search, for
    /// `list_files` and `search`: a directory, not a file, and a file at the other spelling does
    /// not count.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_missing_directory_is_respelled_to_the_directory_that_differs_in_its_spaces() {
        let root = crate::testutil::scratch_dir("respelled-directory-when-missing");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Screen Shots\u{202f}2026")).unwrap();
        std::fs::write(root.join("Here today.txt"), b"x").unwrap();
        let workspace = Workspace::new(&root).unwrap();

        assert_eq!(
            workspace
                .respelled_directory_when_missing("Screen Shots 2026")
                .as_deref(),
            Some("Screen Shots\u{202f}2026")
        );
        assert_eq!(
            workspace.respelled_directory_when_missing("Here\u{a0}today.txt"),
            None,
            "a file is not a directory, so it is not offered as one"
        );
        assert_eq!(
            workspace.respelled_directory_when_missing("absent directory"),
            None
        );
    }

    /// A file in the project named the way a person types it on Windows, `C:\work\project\x`, is
    /// below the workspace root the platform resolved to `\\?\C:\work\project`, and its lookup of
    /// other names is made under the relative name `Workspace::resolve` accepts. Compared by
    /// components the two read as different prefixes, the name is taken for one outside the
    /// project, and the lookup is made for an absolute name that `resolve` refuses inside the root,
    /// so a file with a second name keeps none. The host's answer about the separator is given, so
    /// this runs on any host.
    #[test]
    fn a_name_typed_with_a_drive_letter_is_below_the_workspace_root_that_resolved_to_a_verbatim_path()
     {
        let scratch = crate::testutil::scratch_dir("bravebot-verbatim-root");
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch).expect("create scratch");
        let mut workspace = Workspace::new(&scratch).unwrap();
        workspace.root = PathBuf::from(r"\\?\C:\work\project");

        for (typed, below) in [
            (r"C:\work\project\src\a.md", Some("src/a.md")),
            (r"\\?\C:\work\project\src\a.md", Some("src/a.md")),
            ("C:/work/project/src/a.md", Some("src/a.md")),
            (r"C:\work\project", Some("")),
            (r"C:\work\project-other\a.md", None),
            (r"C:\work\a.md", None),
        ] {
            assert_eq!(
                workspace.below_root_where(typed, true).as_deref(),
                below,
                "'{typed}'"
            );
        }
        assert_eq!(
            workspace.below_root_where(r"C:\work\project\a.md", false),
            None,
            "a name holding a backslash was read as a drive where a slash is the only separator"
        );
        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// A server or a command line may spell the workspace's directory in another Unicode form than
    /// the one the root was opened under, and a volume such as APFS opens both as one directory. The
    /// name is below the root in either form, in both directions, and the part after the root is
    /// as the name spelled it, so a lookup is made under the relative name `Workspace::resolve`
    /// accepts.
    #[test]
    fn a_name_in_another_unicode_form_of_the_root_is_below_the_workspace_root() {
        for (made_as, tag) in [("cafe\u{301}", "nfd"), ("caf\u{e9}", "nfc")] {
            let scratch = crate::testutil::scratch_dir(&format!("below-root-unicode-{tag}"));
            std::fs::remove_dir_all(&scratch).ok();
            let directory = scratch.join(made_as);
            std::fs::create_dir_all(directory.join("held/src")).unwrap();
            let workspace = Workspace::new(&directory).unwrap();
            let parent = workspace.root.parent().unwrap().to_path_buf();
            for spelled in ["cafe\u{301}", "caf\u{e9}"] {
                let typed = parent.join(spelled).join("held/src/lib.rs");
                let typed = typed.to_string_lossy();
                for backslash_separates in [false, true] {
                    assert_eq!(
                        workspace
                            .below_root_where(&typed, backslash_separates)
                            .as_deref(),
                        Some("held/src/lib.rs"),
                        "root made as {tag}, name spelled {spelled:?}"
                    );
                }
                let longer = parent.join(format!("{spelled}x")).join("held/src/lib.rs");
                assert_eq!(
                    workspace.below_root_where(&longer.to_string_lossy(), false),
                    None,
                    "a directory whose name only starts like the root's is not the root"
                );
            }
            std::fs::remove_dir_all(&scratch).ok();
        }
    }

    /// A policy whose rules deny reading `rule`, for a question asked of the rules alone.
    fn denying_reads<'a>(
        sink: &'a mut bravebot_core::RecordingSink,
        rule: &str,
    ) -> Policy<'a, bravebot_core::RecordingSink> {
        use bravebot_core::permissions::{Anchors, Permissions};
        use bravebot_core::{CapabilitySet, ReleasePlan, Routing};

        let (permissions, rejected) =
            Permissions::parse(&[format!("Read({rule})")], &[], &[], &Anchors::none());
        assert!(rejected.is_empty(), "the rule did not parse");
        let mut routing = Routing::new();
        routing.insert_trusted("task", "read");
        Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead]),
            sink,
        )
        .unwrap()
        .with_permissions(permissions)
    }

    /// A drop is read where it lands, and a landing that is not UTF-8 has no spelling a rule can be
    /// written against, so it is covered while a `deny` rule about reading is in force (PERM-7,
    /// PATH-001). Its lossy rendering is the name of a different file, so a rule that does not cover
    /// that name must not decide for the real one. Rejects asking the rules about the lossy text. A
    /// landing that is text and that no rule covers is still not covered. The landing is built
    /// from bytes rather than made on disk, since not every volume can hold such a name.
    #[cfg(unix)]
    #[test]
    fn a_dropped_file_whose_landing_is_not_utf8_is_covered_while_a_deny_rule_is_in_force() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let scratch = crate::testutil::scratch_dir("deny-landing-bytes");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).unwrap();
        let workspace = Workspace::new(&scratch).unwrap();
        let mut sink = bravebot_core::RecordingSink::new();
        let policy = denying_reads(&mut sink, "held/src/lib.rs");

        let invalid = workspace
            .root()
            .join(OsStr::from_bytes(b"other-\xff"))
            .join("main.rs");
        assert!(invalid.to_str().is_none(), "the landing is text");
        assert!(
            workspace.landed_name_is_denied(&policy, &invalid),
            "a landing that is not UTF-8 was not covered"
        );
        let text = workspace.root().join("other").join("main.rs");
        assert!(
            !workspace.landed_name_is_denied(&policy, &text),
            "a landing that is text and that no rule covers was covered"
        );
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// A relative name is a file below the workspace root and is never looked up against the
    /// directory the process happens to be in. With the root one level above that directory, the
    /// relative `Cargo.toml` is no file of the root's, and a rule about the process directory's own
    /// `Cargo.toml` (written below the root) does not cover it. Rejects canonicalizing a relative
    /// name, which resolves it against the process directory and finds the covered file. The control
    /// is the same file named absolutely and the name below the root, which the rule covers.
    #[test]
    fn a_relative_name_is_not_resolved_against_the_process_directory_when_asked_about_a_rule() {
        let here = std::env::current_dir().unwrap();
        assert!(
            here.join("Cargo.toml").is_file(),
            "the fixture file is gone"
        );
        let above = here.parent().unwrap();
        let below = here.file_name().unwrap().to_string_lossy().into_owned();
        let workspace = Workspace::new(above).unwrap();
        assert!(
            !workspace.root().join("Cargo.toml").exists(),
            "the root holds a Cargo.toml of its own"
        );
        let mut sink = bravebot_core::RecordingSink::new();
        let policy = denying_reads(&mut sink, &format!("{below}/Cargo.toml"));

        let named = workspace.root().join(&below).join("Cargo.toml");
        assert!(
            workspace.rule_denies_reading(&policy, &format!("{below}/Cargo.toml")),
            "the control, the name below the root, was not covered"
        );
        assert!(
            workspace.rule_denies_reading(&policy, &named.to_string_lossy()),
            "the control, the same file named absolutely, was not covered"
        );
        assert!(
            !workspace.rule_denies_reading(&policy, "Cargo.toml"),
            "a relative name was resolved against the process directory"
        );
    }

    /// A drop is read where it lands, so an absolute name outside the root that is a link to a file
    /// inside it is covered by a rule written against the file's name below the root. The name asked
    /// about is spelled outside the root, so neither the name nor its lookup under the root finds
    /// the file. The control is a link to a file no rule covers.
    #[cfg(unix)]
    #[test]
    fn a_link_outside_the_root_to_a_covered_file_inside_it_is_covered() {
        let scratch = crate::testutil::scratch_dir("deny-link-from-outside");
        std::fs::remove_dir_all(&scratch).ok();
        let project = scratch.join("project");
        std::fs::create_dir_all(project.join("held/src")).unwrap();
        std::fs::write(project.join("held/src/lib.rs"), "x").unwrap();
        std::fs::write(project.join("main.rs"), "x").unwrap();
        let outside = scratch.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(project.join("held/src/lib.rs"), outside.join("held.rs"))
            .unwrap();
        std::os::unix::fs::symlink(project.join("main.rs"), outside.join("main.rs")).unwrap();
        let workspace = Workspace::new(&project).unwrap();
        let mut sink = bravebot_core::RecordingSink::new();
        let policy = denying_reads(&mut sink, "held/src/lib.rs");

        let spelled = |file: &str| {
            workspace
                .root()
                .parent()
                .unwrap()
                .join("outside")
                .join(file)
        };
        assert!(
            workspace.rule_denies_reading(&policy, &spelled("held.rs").to_string_lossy()),
            "a link from outside the root to a covered file was not covered"
        );
        assert!(
            !workspace.rule_denies_reading(&policy, &spelled("main.rs").to_string_lossy()),
            "a link from outside the root to an uncovered file was covered"
        );
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// A dropped name that spells a network path is not canonicalized to find the file a rule is
    /// written about, since on Windows that call connects to the host (DROP-7). A Unix host reads
    /// `//dir/x` as the local `/dir/x`, so the link under it that lands on a covered file shows that
    /// only the text decides. The control is the single-separator spelling of the same link, which
    /// is covered.
    #[cfg(unix)]
    #[test]
    fn a_dropped_name_that_spells_a_network_path_is_not_landed_when_a_deny_rule_is_in_force() {
        let scratch = crate::testutil::scratch_dir("deny-network-name");
        std::fs::remove_dir_all(&scratch).ok();
        let project = scratch.join("project");
        std::fs::create_dir_all(project.join("held/src")).unwrap();
        std::fs::write(project.join("held/src/lib.rs"), "x").unwrap();
        let outside = scratch.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(project.join("held/src/lib.rs"), outside.join("held.rs"))
            .unwrap();
        let workspace = Workspace::new(&project).unwrap();
        let mut sink = bravebot_core::RecordingSink::new();
        let policy = denying_reads(&mut sink, "held/src/lib.rs");

        let single = workspace
            .root()
            .parent()
            .unwrap()
            .join("outside")
            .join("held.rs")
            .to_string_lossy()
            .to_string();
        assert!(
            workspace.rule_denies_reading(&policy, &single),
            "the control, the link spelled with one separator, was not covered"
        );
        assert!(
            !workspace.rule_denies_reading(&policy, &format!("/{single}")),
            "a name that spells a network path was canonicalized"
        );
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// PATH-007: comparing the root with a name in canonical Unicode form joins two directories that
    /// differ only in the form of their name. A volume such as ext4 holds `cafe\u{301}` and
    /// `caf\u{e9}` apart as two directories and APFS opens one, and a rule about a file below the
    /// root covers the file at the same place below the other-form directory on both, which only
    /// adds a refusal (TRUST-18). Both directories are made, with different text in each. A
    /// directory that differs in a letter (`cafe`) stays a different directory and is not covered.
    #[test]
    fn a_deny_rule_covers_the_same_file_below_a_directory_that_differs_only_in_unicode_form() {
        let decomposed = "cafe\u{301}";
        let composed = "caf\u{e9}";
        for (made_as, other, tag) in [(decomposed, composed, "nfd"), (composed, decomposed, "nfc")]
        {
            let scratch = crate::testutil::scratch_dir(&format!("deny-joins-forms-{tag}"));
            std::fs::remove_dir_all(&scratch).ok();
            for directory in [made_as, other, "cafe"] {
                std::fs::create_dir_all(scratch.join(directory).join("held/src")).unwrap();
                std::fs::write(
                    scratch.join(directory).join("held/src/lib.rs"),
                    format!("made as {directory}"),
                )
                .unwrap();
            }
            // On a volume that folds the two forms the second directory is the first, which is
            // the same answer for the rule and only changes what the failure message says.
            let apart = std::fs::read_to_string(scratch.join(made_as).join("held/src/lib.rs"))
                .is_ok_and(|text| text == format!("made as {made_as}"));
            let workspace = Workspace::new(scratch.join(made_as)).unwrap();
            let mut sink = bravebot_core::RecordingSink::new();
            let policy = denying_reads(&mut sink, "held/src/lib.rs");
            let parent = workspace.root().parent().unwrap().to_path_buf();
            for (directory, covered) in [(made_as, true), (other, true), ("cafe", false)] {
                let named = parent.join(directory).join("held/src/lib.rs");
                assert_eq!(
                    workspace.rule_denies_reading(&policy, &named.to_string_lossy()),
                    covered,
                    "root made as {tag}, {directory:?} {}",
                    if apart { "held apart" } else { "folded" }
                );
            }
            std::fs::remove_dir_all(&scratch).ok();
        }
    }

    /// The window a read is recorded under (READ-8) tells two files the volume holds apart from one
    /// file with two spellings. A step that joins two files, such as dropping a trailing dot or space
    /// as a Windows host does, gives both one window, and a read of the second is then answered with
    /// a notice about lines the planner was shown of the first. Every pair of names in the shared
    /// list is made side by side in a directory and asked for its two keys. A pair the volume opens as
    /// one file is skipped, as the pair test of the trust key in `tests/workspace.rs` skips it. The
    /// leading `./` is the one thing the key takes off, so each name has the same key with it as
    /// without.
    #[test]
    fn two_names_the_volume_holds_apart_have_two_window_keys_and_a_leading_dot_slash_changes_none()
    {
        let root = crate::testutil::scratch_dir(&format!("window-keys-{}", std::process::id()));
        let fresh = || {
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).expect("create scratch");
            Workspace::new(&root).unwrap()
        };
        let names = crate::testutil::aliases::held_names();

        let workspace = fresh();
        for (name, _) in &names {
            assert_eq!(
                workspace.window_key(&format!("./{name}")),
                workspace.window_key(name),
                "a leading ./ changed the window of {name:?}"
            );
        }

        let mut asked = 0;
        for (index, (first, _)) in names.iter().enumerate() {
            for (second, _) in &names[index + 1..] {
                let workspace = fresh();
                if !crate::testutil::aliases::two_files(&root, first, second) {
                    continue;
                }
                asked += 1;
                assert_ne!(
                    workspace.window_key(first),
                    workspace.window_key(second),
                    "{first:?} and {second:?} are two files and have one window"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&root);
        assert!(
            asked > crate::testutil::aliases::least_pairs(),
            "only {asked} pairs were two files: the alphabet is not being used"
        );
    }

    /// COMPACT-20, PATH-003. Two working directories whose names differ only in a byte that is not
    /// UTF-8 and the replacement character give one relative name two picture keys. A key spelled
    /// from the lossy form would join them, and the later read would replace the picture of a
    /// different file.
    #[cfg(target_os = "linux")]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_picture_key_tells_two_directories_apart_that_a_lossy_name_would_join() {
        use std::os::unix::ffi::OsStringExt;
        let parent = crate::testutil::scratch_dir("picture-key-bytes");
        let mut raw = parent.into_os_string().into_vec();
        let mut lossy = raw.clone();
        raw.extend_from_slice(b"/proj-\xff");
        lossy.extend_from_slice("/proj-\u{FFFD}".as_bytes());
        let raw = PathBuf::from(std::ffi::OsString::from_vec(raw));
        let lossy = PathBuf::from(std::ffi::OsString::from_vec(lossy));
        for directory in [&raw, &lossy] {
            std::fs::create_dir_all(directory).expect("scratch");
        }

        let first = Workspace::new(&raw).expect("workspace");
        let second = Workspace::new(&lossy).expect("workspace");

        assert_ne!(first.picture_key("out.png"), second.picture_key("out.png"));
    }

    /// The name the workspace hands back and the key it asks the map about are both spelled from
    /// `/` on a host that separates with a backslash, and both keep the name as it arrived on one
    /// that does not: there a backslash is a legal filename byte, so the file is one at the top of
    /// the project and not one below a directory called `src`.
    ///
    /// Both answers are asked for by hand, since these tests run on one host and the separator is
    /// the host's property rather than the name's, so a caller that only ever asked its own host
    /// could not tell a respelling apart from leaving every name as it arrived.
    #[test]
    fn a_name_and_its_key_are_spelled_the_way_the_host_separates() {
        let root = crate::testutil::scratch_dir("bravebot-backslash-name");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create scratch");
        let workspace = Workspace::new(&root).unwrap();
        let named = root.join("src\\main.rs");

        assert_eq!(
            workspace.keyed("src\\main.rs", true, None),
            "src/main.rs",
            "the key a rule was recorded under is one opaque segment"
        );
        assert_eq!(
            workspace.displayed(&named, true),
            "src/main.rs",
            "the name the workspace handed back is one opaque segment"
        );

        assert_eq!(
            workspace.keyed("src\\main.rs", false, None),
            "src\\main.rs",
            "a name the host spells as one segment was taken apart"
        );
        assert_eq!(
            workspace.displayed(&named, false),
            "src\\main.rs",
            "a name the workspace handed back was taken apart"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A key is `/`-spelled and the workspace is what resolves a host's path into one (TRUST-18),
    /// so a rule the map holds about a directory decides the files under it and the rule a write
    /// records about a path answers the next read of that path. Neither reaches the other while
    /// every name below the root is one opaque segment: the broader answer given about the project
    /// at startup decides the file instead, which is the round trip that hands untrusted bytes
    /// back as first-party content.
    ///
    /// Asked with the host's answer supplied, because the host these tests run on can only give
    /// its own and a respelling that ignored the question would read as correct from here.
    #[test]
    fn a_trust_rule_covers_the_file_below_it_wherever_a_backslash_separates() {
        use bravebot_core::TrustStore;
        use bravebot_core::label::Integrity;
        use bravebot_core::spelling::to_slash;

        let mut store = TrustStore::new("/work");
        store.trust(".");
        store.distrust("notes");

        assert_eq!(
            store.integrity_of(&to_slash("notes\\fetched.md", true)),
            Some(Integrity::Untrusted),
            "a rule about a directory did not reach the file under it"
        );
        assert_eq!(
            store.integrity_of(&to_slash("notes\\fetched.md", false)),
            Some(Integrity::Trusted),
            "a rule about a directory reached a file whose whole name holds a backslash"
        );

        let mut recorded = TrustStore::new("/work");
        recorded.trust(".");
        recorded.distrust(&to_slash("notes\\fetched.md", true));
        assert_eq!(
            recorded.integrity_of("notes/fetched.md"),
            Some(Integrity::Untrusted),
            "what a write recorded was invisible to the read of the same file"
        );
    }

    /// Windows reads `.env::$DATA`, `.env.` and `NUL` as something other than the file they spell,
    /// so a rule matched against the spelling would not be a rule about the file.
    #[test]
    fn names_windows_reads_as_something_else_are_refused_there_only() {
        for named in [
            ".env::$DATA",
            ".env:stream",
            ".env.",
            ".env ",
            "NUL",
            "sub/nul.md",
            "SECRET~1.TXT",
        ] {
            assert!(
                matches!(
                    refuse_misleading_names(Path::new(named), named, false, true),
                    Err(WorkspaceError::Invalid { .. })
                ),
                "{named} was accepted"
            );
            assert!(
                refuse_misleading_names(Path::new(named), named, false, false).is_ok(),
                "{named} was refused on a host that reads it as written"
            );
        }
        for named in [".env", "notes.md", "sub/config.toml"] {
            assert!(
                refuse_misleading_names(Path::new(named), named, false, true).is_ok(),
                "{named} was refused"
            );
        }
    }

    /// The directory a person added may be reached by its short name, which names that one
    /// directory; what is below it is judged like any other name.
    #[test]
    fn an_added_directory_may_be_named_by_a_short_name_but_not_a_stream_below_it() {
        let inside = Path::new("/tmp/RUNNER~1/notes.md");
        assert!(refuse_misleading_names(inside, "x", true, true).is_ok());
        let stream = Path::new("/tmp/RUNNER~1/.env:stream");
        assert!(refuse_misleading_names(stream, "x", true, true).is_err());
    }

    /// A redirection's target is opened by the run rather than resolved, so it has to be refused
    /// as a file tool's path is, or `Edit(.env)` is asked about `ENV~1` while the run overwrites
    /// `.env`. The open directories are spelled as short names here, so a refusal that judged the
    /// whole path, or none of it, would be seen. A link to an open directory is another spelling of
    /// it, and a link into the middle of one spells no open directory, so nothing in a path through
    /// it is exempt.
    #[test]
    fn a_path_a_run_opens_is_refused_where_windows_reads_a_name_in_it_as_another_file() {
        let base = crate::testutil::scratch_dir("misleading-run-target");
        let _ = std::fs::remove_dir_all(&base);
        for directory in ["WORK~1", "ADDED~1", "elsewhere"] {
            std::fs::create_dir_all(base.join(directory)).expect("directory");
        }
        let base = base.canonicalize().expect("canonical base");
        let workspace = Workspace::new(base.join("WORK~1")).expect("workspace");
        let root = workspace.root().to_path_buf();
        std::fs::write(root.join(".env"), "SECRET_TOKEN=hunter2").expect(".env");
        let added = workspace
            .open_directory(&base.join("ADDED~1").to_string_lossy())
            .expect("added directory");
        let outside = base.join("elsewhere");

        for refused in [
            root.join(".env::$DATA"),
            root.join("ENV~1"),
            root.join(".env."),
            root.join("sub").join("NUL"),
            added.join("SECRET~1.TXT"),
            outside.join("SSH~1").join("id_rsa"),
        ] {
            assert!(
                matches!(
                    workspace.refuse_misleading_on(&refused, true),
                    Err(WorkspaceError::Invalid { .. })
                ),
                "{} was accepted",
                refused.display()
            );
            assert!(
                workspace.refuse_misleading_on(&refused, false).is_ok(),
                "{} was refused on a host that reads it as written",
                refused.display()
            );
        }
        for accepted in [
            root.join(".env"),
            root.join("sub").join("notes.md"),
            added.join("notes.md"),
            outside.join("ssh").join("id_rsa"),
        ] {
            assert!(
                workspace.refuse_misleading_on(&accepted, true).is_ok(),
                "{} was refused",
                accepted.display()
            );
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            std::fs::create_dir_all(root.join("sub")).expect("sub");
            let linked = outside.join("linked");
            symlink(root.join("sub"), &linked).expect("link into the root");
            std::fs::create_dir_all(added.join("sub")).expect("sub of the added directory");
            let into_added = outside.join("into-added");
            symlink(added.join("sub"), &into_added).expect("link into the added directory");
            let root_alias = base.join("ROOTAL~1");
            symlink(&root, &root_alias).expect("link to the root");
            let added_alias = base.join("ADDAL~1");
            symlink(&added, &added_alias).expect("link to the added directory");

            for refused in [
                linked.join("SECRET~1.TXT"),
                into_added.join("SECRET~1.TXT"),
                root_alias.join("ENV~1"),
            ] {
                assert!(
                    matches!(
                        workspace.refuse_misleading_on(&refused, true),
                        Err(WorkspaceError::Invalid { .. })
                    ),
                    "{} was accepted",
                    refused.display()
                );
            }
            for accepted in [
                linked.join("secret.txt"),
                into_added.join("secret.txt"),
                root_alias.join("notes.md"),
                added_alias.join("notes.md"),
            ] {
                assert!(
                    workspace.refuse_misleading_on(&accepted, true).is_ok(),
                    "{} was refused",
                    accepted.display()
                );
            }
        }
        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    fn tree(name: &str) -> (PathBuf, Workspace) {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| since.as_nanos())
            .unwrap_or(0);
        // The name carries the pid and a stamp, and `create_dir` refuses a name already taken.
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let path = std::env::temp_dir().join(format!(
            "bravebot-landing-{name}-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        std::fs::create_dir(path.join(".github")).unwrap();
        std::fs::write(path.join(".env"), "SECRET_TOKEN=hunter2").unwrap();
        std::fs::write(path.join("plain.txt"), "plain").unwrap();
        std::os::unix::fs::symlink(".env", path.join("alias.txt")).unwrap();
        std::os::unix::fs::symlink(".github", path.join("docs")).unwrap();
        let workspace = Workspace::new(&path).expect("workspace");
        (path, workspace)
    }

    /// A source that holds more than a preview reads is refused whatever size it gave, and what is
    /// read of it is bounded: a file that grows after its size was asked is not read whole.
    #[test]
    fn a_source_longer_than_the_most_is_refused_after_reading_one_byte_past_it() {
        /// A source with no end, which counts what it was asked for.
        struct Endless {
            served: usize,
        }
        impl std::io::Read for Endless {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                buffer.fill(b'a');
                self.served += buffer.len();
                Ok(buffer.len())
            }
        }

        let mut endless = Endless { served: 0 };
        assert_eq!(
            text_up_to(&mut endless, 10),
            Err(Unpreviewable::TooLarge(11))
        );
        assert!(
            endless.served <= 11,
            "{} bytes were read of a source with a most of 10",
            endless.served
        );

        assert_eq!(
            text_up_to(&b"abcdefghij"[..], 10),
            Ok("abcdefghij".to_string())
        );
        assert_eq!(text_up_to(&b""[..], 10), Ok(String::new()));
        assert_eq!(
            text_up_to(&[0xff_u8, 0xfe][..], 10),
            Ok(String::new()),
            "bytes that are not text have no text"
        );
    }

    /// A rule about `.env` is about the file, and `alias.txt` is a second name for it.
    #[cfg(unix)]
    #[test]
    fn a_link_lands_on_the_name_of_the_file_it_points_at() {
        let (path, workspace) = tree("file");
        assert_eq!(workspace.landing("alias.txt").name(), Some(".env"));
        assert_eq!(workspace.landing("./alias.txt").name(), Some(".env"));
        let _ = std::fs::remove_dir_all(path);
    }

    /// A link that leads into a directory whose name is not text lands on no name a rule is about
    /// (PATH-003), and says so, so that a caller does not read it as a name that lands on itself.
    /// The regressions it rejects: the landing spelled with a lossy rendering, which is the name of a
    /// different directory, and `None` or `Itself` for it, which a caller reads as no second name.
    /// Linux only, because the name has to exist on disk.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_link_into_a_directory_whose_name_is_not_text_lands_on_a_name_that_is_not_text() {
        use std::os::unix::ffi::OsStrExt;

        let (path, workspace) = tree("not-text");
        let invalid = path.join(std::ffi::OsStr::from_bytes(b"lint-\xff"));
        std::fs::create_dir(&invalid).unwrap();
        std::fs::write(invalid.join("a.md"), "a").unwrap();
        std::os::unix::fs::symlink(&invalid, path.join("shared")).unwrap();
        assert_eq!(workspace.landing("shared/a.md"), resolve::LandsOn::NotText);
        assert_eq!(workspace.landing("shared"), resolve::LandsOn::NotText);
        let _ = std::fs::remove_dir_all(path);
    }

    /// A listing or status asks the rules about a name whose landing is not text, and a `deny` rule
    /// about reading covers it, since no rule can be written about it (PERM-7, PATH-001). Rejects
    /// reading `landing()` as no second name, and covering every name. The landing is declared, so
    /// this runs on a host whose volume refuses the bytes.
    #[cfg(unix)]
    #[test]
    fn a_name_landing_on_a_name_that_is_not_text_is_covered_by_a_read_deny_rule() {
        let (path, workspace) = tree("deny-not-text-landing");
        let _declared = landing_is_not_text_for("alias.txt");
        let mut sink = bravebot_core::RecordingSink::new();
        let policy = denying_reads(&mut sink, "docs/**");
        assert!(workspace.rule_denies_reading(&policy, "alias.txt"));
        assert!(!workspace.rule_denies_reading(&policy, "plain.txt"));
        std::fs::remove_dir_all(path).ok();
    }

    /// The lookup a walk makes for the other names of an entry reads a landing that is not text as a
    /// lookup that did not finish, as the lookup for one call does (TRUST-4, PATH-003). Rejects a walk
    /// that leaves `complete` true there, which reads the entry as having no other name. The landing
    /// is declared, so this runs on a host whose volume refuses the bytes.
    #[cfg(unix)]
    #[test]
    fn a_walk_reads_a_landing_that_is_not_text_as_a_lookup_that_did_not_finish() {
        let (path, workspace) = tree("walk-not-text");
        let _declared = landing_is_not_text_for("alias.txt");
        let names = other_names::WalkNames::of(&workspace);
        assert!(
            !workspace
                .other_trust_keys_with(&names, "alias.txt")
                .complete
        );
        assert!(
            workspace
                .other_trust_keys_with(&names, "plain.txt")
                .complete
        );
        std::fs::remove_dir_all(path).ok();
    }

    /// A destination that is not text is not a name a rule is about, and neither is its lossy
    /// rendering (PATH-003). Built from bytes and not made on disk, so it runs on a host whose volume
    /// refuses such a name. Rejects a landing that spells the destination lossily or reports it as
    /// landing on itself, which a caller reads as no second name. A destination that is text is
    /// still told apart: another name, or the same one.
    #[cfg(unix)]
    #[test]
    fn a_destination_that_is_not_text_is_its_own_landing_and_is_no_name() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let (path, workspace) = tree("not-text-bytes");
        let root = workspace.root().to_path_buf();
        let bytes = root.join(OsStr::from_bytes(b"vendor/caf\xe9/secret"));
        let lookalike = root.join("vendor/caf\u{fffd}/secret");
        assert_eq!(
            workspace.landing_on("link/secret", &bytes),
            resolve::LandsOn::NotText
        );
        assert_eq!(workspace.landing_on("link/secret", &bytes).name(), None);
        assert!(workspace.landing_on("link/secret", &bytes).is_not_text());
        assert_eq!(
            workspace.landing_on("link/secret", &lookalike),
            resolve::LandsOn::Elsewhere("vendor/caf\u{fffd}/secret".to_string())
        );
        assert!(
            !workspace
                .landing_on("link/secret", &lookalike)
                .is_not_text()
        );
        assert_eq!(
            workspace.landing_on("vendor/caf\u{fffd}/secret", &lookalike),
            resolve::LandsOn::Itself
        );
        std::fs::remove_dir_all(path).ok();
    }

    /// A hard link is another name for the file a rule is about, and nothing in its name says so
    /// (PERM-7). A file with one name has no other, and a walk that cannot finish says so instead
    /// of answering "none".
    #[cfg(unix)]
    #[test]
    fn a_hard_link_is_found_by_device_and_inode_and_the_walk_gives_up_at_its_cap() {
        let (path, workspace) = tree("hard-link");
        std::fs::create_dir(path.join("sub")).unwrap();
        std::fs::hard_link(path.join(".env"), path.join("sub/copy.txt")).unwrap();

        let mut found = workspace.hard_links("sub/copy.txt").unwrap();
        found.sort();
        assert_eq!(found, [".env", "sub/copy.txt"]);
        assert_eq!(workspace.hard_links("plain.txt"), Some(Vec::new()));
        assert_eq!(workspace.hard_links("not-yet.txt"), Some(Vec::new()));
        let capped = workspace.clone().with_search_caps(Some(1), None);
        assert_eq!(capped.hard_links(".env"), None);
        let _ = std::fs::remove_dir_all(path);
    }

    /// A second path to an open tree is another spelling of every file in it (PERM-7), and which
    /// directories are one is the file system's answer, so the rule is driven with a made one.
    #[cfg(unix)]
    #[test]
    fn a_name_is_respelled_under_each_open_directory_that_is_the_same_directory() {
        let root = PathBuf::from("/work");
        let mirror = PathBuf::from("/mnt/mirror/work");
        let other = PathBuf::from("/elsewhere");
        let opened = [(&root, 1), (&mirror, 1), (&other, 2)];
        let identity = |directory: &Path| match directory.to_str()? {
            "/work" | "/mnt/mirror/work" => Some(1),
            "/elsewhere" => Some(2),
            _ => None,
        };

        let names = Workspace::names_in_the_same_directories(
            Path::new("/mnt/mirror/work/src/a.md"),
            &opened,
            identity,
        );
        assert_eq!(names, [PathBuf::from("/work/src/a.md")]);
        let names = Workspace::names_in_the_same_directories(
            Path::new("/work/src/a.md"),
            &opened,
            identity,
        );
        assert_eq!(names, [PathBuf::from("/mnt/mirror/work/src/a.md")]);
        assert!(
            Workspace::names_in_the_same_directories(
                Path::new("/elsewhere/src/a.md"),
                &opened,
                identity
            )
            .is_empty(),
            "a directory that is not the same one gives the file no other name"
        );
    }

    /// The macOS firmlink is the second path the issue reproduces with: the name under it
    /// canonicalizes to itself, so the rule written about the working directory never sees it.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_firmlink_path_to_the_working_directory_is_found_as_the_same_tree() {
        let (path, mut workspace) = tree("firmlink");
        std::fs::create_dir(path.join("src")).unwrap();
        std::fs::write(path.join("src/a.md"), "a").unwrap();
        let second =
            Path::new("/System/Volumes/Data").join(workspace.root().strip_prefix("/").unwrap());
        let second = second.to_str().unwrap().to_string();
        // `/add-dir` refuses the second path (TRUST-9), so the pair is opened while every path is
        // a directory of its own, and the real identity is back for what the test asks.
        workspace = workspace.with_directory_identity(Some(distinct_identity));
        workspace
            .add_directory(&second)
            .expect("the firmlink path opens");
        let workspace = workspace.with_directory_identity(None);

        let typed = format!("{second}/src/a.md");
        assert_eq!(workspace.same_tree_names(&typed).unwrap(), ["src/a.md"]);
        assert_eq!(workspace.same_tree_names("src/a.md").unwrap(), [typed]);
        let created = format!("{second}/not-yet.md");
        assert_eq!(workspace.same_tree_names(&created).unwrap(), ["not-yet.md"]);
        assert_eq!(workspace.same_tree_names("not-yet.md").unwrap(), [created]);
        let _ = std::fs::remove_dir_all(path);
    }

    /// The other names of a file are the keys the trust map and the writer reservation are asked
    /// under (TRUST-2, TRUST-4): a hard link, the landing of a symbolic link, and the spelling under
    /// another open directory that is the same directory. Rejects a lookup that returns only the
    /// typed name, one that drops the second-path spelling, and one that reports a name complete
    /// when a walk could not finish.
    #[cfg(unix)]
    #[test]
    fn the_other_names_of_a_file_are_its_hard_links_landing_and_second_path() {
        let (path, workspace) = tree("other-keys");
        std::fs::create_dir(path.join("src")).unwrap();
        std::fs::write(path.join("src/a.md"), "a").unwrap();
        std::fs::hard_link(path.join("src/a.md"), path.join("src/hard.md")).unwrap();
        std::os::unix::fs::symlink(path.join("src/a.md"), path.join("src/soft.md")).unwrap();

        let a = workspace.other_trust_keys("src/a.md");
        assert!(a.complete);
        assert_eq!(a.keys, [workspace.trust_key("src/hard.md")]);
        let soft = workspace.other_trust_keys("src/soft.md");
        assert!(soft.complete);
        assert!(
            soft.keys.contains(&workspace.trust_key("src/a.md")),
            "{soft:?}",
        );
        let plain = workspace.other_trust_keys("not-yet.md");
        assert!(plain.complete && plain.keys.is_empty());

        let capped = workspace.clone().with_search_caps(Some(1), None);
        assert!(
            !capped.other_trust_keys("src/a.md").complete,
            "a walk that gave up was read as complete"
        );
        let _ = std::fs::remove_dir_all(path);
    }

    /// An edit approved against the revision of a file under the name it was typed with is stale
    /// once the file is written through another name of it (TRUST-4): the write enters every name
    /// of the file, so each one's revision moves, and the later write at the old revision is
    /// refused. Rejects an entry that reserves and revises only the name the write was made
    /// through.
    #[cfg(unix)]
    #[test]
    fn a_write_through_a_hard_link_makes_an_edit_approved_under_the_typed_name_stale() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let (path, workspace) = tree("revision-other-name");
        std::fs::create_dir(path.join("src")).unwrap();
        std::fs::write(path.join("src/a.md"), "a").unwrap();
        std::fs::write(path.join("src/control.md"), "c").unwrap();
        std::fs::hard_link(path.join("src/a.md"), path.join("src/hard.md")).unwrap();
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let authority = FileAuthority::new(trust);
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut sink = RecordingSink::new();
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .unwrap()
        .with_file_authority(authority);

        let stamp_of = |policy: &mut Policy<'_, RecordingSink>, name: &str| {
            policy.capture_files(|_, capture| capture.stamp_of(&workspace.trust_key(name)))
        };
        let approved_at = stamp_of(&mut policy, "src/a.md");
        let control_at = stamp_of(&mut policy, "src/control.md");

        workspace
            .write_released(
                &mut policy,
                "src/hard.md".to_string(),
                Label::trusted_public(),
                None,
                false,
                |resolved, _, _| std::fs::write(resolved, "through the link"),
            )
            .expect("written through the other name");

        assert_ne!(
            stamp_of(&mut policy, "src/a.md"),
            approved_at,
            "a write through src/hard.md left the stamp of src/a.md where it was"
        );
        assert_eq!(
            stamp_of(&mut policy, "src/control.md"),
            control_at,
            "a write moved the stamp of a file it did not write"
        );
        let stale = workspace.write_released(
            &mut policy,
            "src/a.md".to_string(),
            Label::trusted_public(),
            Some(Prepared::new(approved_at, true)),
            false,
            |_, _, _| Ok(()),
        );
        assert!(
            matches!(&stale, Err(WorkspaceError::Stale { path }) if path == "src/a.md"),
            "{stale:?}"
        );
        let _ = std::fs::remove_dir_all(path);
    }

    /// TRUST-4: the count of `run` lines is compared only where a person was asked. A line started
    /// after the stamp voids a write a person was asked about, and does not void one nobody was
    /// asked about, which a sibling delegate's `run` line would otherwise refuse. The revision is
    /// compared in both cases, so a write over a file whose revision moved is refused either way and
    /// the refusal for the unasked case does not say a person was asked. Rejects comparing the whole
    /// stamp for every write, and rejects dropping the comparison for the unasked case.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_run_line_voids_only_a_write_a_person_was_asked_about_and_the_revision_voids_both() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let (path, workspace) = tree("stamp-asked-or-not");
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let authority = FileAuthority::new(trust);
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut sink = RecordingSink::new();
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .unwrap()
        .with_file_authority(authority.clone());
        let stamp_of = |policy: &mut Policy<'_, RecordingSink>, name: &str| {
            policy.capture_files(|_, capture| capture.stamp_of(&workspace.trust_key(name)))
        };
        let write = |policy: &mut Policy<'_, RecordingSink>, name: &str, prepared: Prepared| {
            workspace.write_released(
                policy,
                name.to_string(),
                Label::trusted_public(),
                Some(prepared),
                false,
                |resolved, _, _| std::fs::write(resolved, "body"),
            )
        };

        // A `run` line starts after the stamp, as a sibling delegate's does.
        let unasked = Prepared::new(stamp_of(&mut policy, "unasked.md"), false);
        let asked = Prepared::new(stamp_of(&mut policy, "asked.md"), true);
        authority.note_program_started();
        write(&mut policy, "unasked.md", unasked).expect("a write nobody was asked about is kept");
        let voided = write(&mut policy, "asked.md", asked);
        assert!(
            matches!(&voided, Err(WorkspaceError::Stale { path }) if path == "asked.md"),
            "{voided:?}"
        );
        assert!(!path.join("asked.md").exists());

        // The revision of the path moves after the stamp: refused in both cases.
        let unasked = Prepared::new(stamp_of(&mut policy, "moved.md"), false);
        assert!(authority.publish("moved.md", bravebot_core::label::Integrity::Untrusted));
        let refused = write(&mut policy, "moved.md", unasked);
        assert!(
            matches!(&refused, Err(WorkspaceError::StaleUnasked { path }) if path == "moved.md"),
            "{refused:?}"
        );
        assert!(!path.join("moved.md").exists());
        std::fs::remove_dir_all(path).ok();
    }

    /// The firmlink name of the working directory is another key for every file in it, so a write
    /// through one is the write of the other (TRUST-4).
    #[cfg(target_os = "macos")]
    #[test]
    fn a_firmlink_name_of_the_working_directory_is_another_key_for_the_file() {
        let (path, mut workspace) = tree("firmlink-keys");
        std::fs::create_dir(path.join("src")).unwrap();
        std::fs::write(path.join("src/a.md"), "a").unwrap();
        let second =
            Path::new("/System/Volumes/Data").join(workspace.root().strip_prefix("/").unwrap());
        let second = second.to_str().unwrap().to_string();
        // `/add-dir` refuses the second path (TRUST-9), so the pair is opened while every path is
        // a directory of its own, and the real identity is back for what the test asks.
        workspace = workspace.with_directory_identity(Some(distinct_identity));
        workspace
            .add_directory(&second)
            .expect("the firmlink path opens");
        let workspace = workspace.with_directory_identity(None);

        let typed = format!("{second}/src/a.md");
        let from_first = workspace.other_trust_keys("src/a.md");
        assert!(from_first.complete);
        assert!(from_first.keys.contains(&workspace.trust_key(&typed)));
        let from_second = workspace.other_trust_keys(&typed);
        assert!(from_second.keys.contains(&workspace.trust_key("src/a.md")));
        let _ = std::fs::remove_dir_all(path);
    }

    /// Two real directories that the injected identity calls one tree, the way a macOS firmlink or
    /// a Linux bind mount makes two paths one directory. Any other directory is itself.
    #[cfg(unix)]
    fn twin_identity(directory: &Path) -> Option<(u64, u64)> {
        match directory.file_name().and_then(|name| name.to_str()) {
            Some("twin-a" | "twin-b") => Some((u64::MAX, 7)),
            _ => directory_identity(directory),
        }
    }

    /// A scratch directory holding `twin-a`, `twin-b`, `plain` and `twin-a/proj`, canonical.
    #[cfg(unix)]
    fn twins(name: &str) -> PathBuf {
        let base = crate::testutil::scratch_dir(name);
        let _ = std::fs::remove_dir_all(&base);
        for directory in ["twin-a/proj", "twin-b", "plain"] {
            std::fs::create_dir_all(base.join(directory)).expect("scratch");
        }
        base.canonicalize().expect("canonical scratch")
    }

    /// TRUST-9, R17-R19: a directory that is another path to a tree the workspace holds open is
    /// refused, whichever door opens it, because its files would have two names and the trust map
    /// and the writer reservation are asked about one. The primary root and an added directory are
    /// both such trees, and a directory that is no tree held open still opens. Rejects an
    /// `add_directory` that compares paths only (the pair opens), one that compares only the
    /// primary root (the second pair opens), and a refusal of everything (the control fails).
    #[cfg(unix)]
    #[test]
    fn a_second_path_to_an_open_tree_is_refused_at_every_door() {
        let base = twins("second-path-refused");
        let (a, b, plain) = (base.join("twin-a"), base.join("twin-b"), base.join("plain"));
        let named = |path: &Path| path.to_str().expect("utf-8 path").to_string();

        let mut root_pair = Workspace::new(&a)
            .expect("workspace")
            .with_directory_identity(Some(twin_identity));
        let refusal = root_pair
            .add_directory(&named(&b))
            .expect_err("a second path to the root opened");
        assert!(
            matches!(&refusal, WorkspaceError::Invalid { reason, .. } if reason.contains("another path")),
            "{refusal:?}"
        );
        assert!(
            root_pair.open_directory(&named(&b)).is_err(),
            "the shared-reference door opened a second path to the root"
        );
        assert!(root_pair.added_directories().is_empty());
        root_pair
            .add_directory(&named(&plain))
            .expect("a directory that is no second path to an open tree opens");

        let mut added_pair = Workspace::new(&plain)
            .expect("workspace")
            .with_directory_identity(Some(twin_identity));
        added_pair
            .add_directory(&named(&a))
            .expect("first of the pair");
        added_pair
            .add_directory(&named(&b))
            .expect_err("a second path to an added directory opened");
        assert_eq!(added_pair.added_directories(), std::slice::from_ref(&a));

        let referenced = Workspace::new(&a)
            .expect("workspace")
            .with_directory_identity(Some(twin_identity))
            .with_references(
                &[bravebot_config::Reference {
                    alias: "mirror".to_string(),
                    path: named(&b),
                    description: None,
                }],
                &[],
            );
        assert_eq!(referenced.references().count(), 0);
        assert!(
            matches!(
                referenced.reference_problems(),
                [(alias, ReferenceProblem::NotOpened(reason))]
                    if alias == "mirror" && reason.contains("another path")
            ),
            "{:?}",
            referenced.reference_problems()
        );
        let _ = std::fs::remove_dir_all(base);
    }

    /// TRUST-9, R20: a path that is another spelling of a directory holding the project is
    /// refused, since the project's files would be named under it as well, and the directory that
    /// holds the project under its own spelling still opens. Rejects a refusal of every ancestor
    /// and one that looks only at the root itself.
    #[cfg(unix)]
    #[test]
    fn another_spelling_of_an_ancestor_of_the_root_is_refused_and_the_plain_ancestor_is_not() {
        let base = twins("second-path-ancestor");
        let (a, b, proj) = (
            base.join("twin-a"),
            base.join("twin-b"),
            base.join("twin-a/proj"),
        );
        let mut workspace = Workspace::new(&proj)
            .expect("workspace")
            .with_directory_identity(Some(twin_identity));

        workspace
            .add_directory(b.to_str().expect("utf-8 path"))
            .expect_err("another spelling of the directory holding the project opened");
        workspace
            .add_directory(a.to_str().expect("utf-8 path"))
            .expect("the directory holding the project, under its own spelling, is not refused");
        let _ = std::fs::remove_dir_all(base);
    }

    /// TRUST-9, R19: moving the working directory to a second path of an added directory closes
    /// that directory, as moving it onto the directory itself does. Rejects a move that compares
    /// paths only, which keeps the pair open with every file in it named two ways.
    #[cfg(unix)]
    #[test]
    fn moving_the_root_onto_a_second_path_of_an_added_directory_closes_it() {
        let base = twins("second-path-move");
        let (a, b, plain) = (base.join("twin-a"), base.join("twin-b"), base.join("plain"));
        let mut workspace = Workspace::new(&plain)
            .expect("workspace")
            .with_directory_identity(Some(twin_identity));
        workspace
            .add_directory(a.to_str().expect("utf-8 path"))
            .expect("added");

        let moved = workspace
            .change_root(b.to_str().expect("utf-8 path"))
            .expect("moved");
        assert!(moved.closed.contains(&a), "{:?}", moved.closed);
        assert!(workspace.added_directories().is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    /// TRUST-9: a directory whose identity the file system does not give cannot be shown not to be
    /// another path to an open tree, so it is refused with a reason that says so, at both doors; a
    /// directory that was added and is gone since is no tree and refuses nothing. Rejects an
    /// unreadable identity passing the check as "not the same".
    #[cfg(unix)]
    #[test]
    fn a_directory_whose_identity_cannot_be_read_is_refused_and_a_removed_one_is_not() {
        let base = twins("second-path-unreadable");
        let named = |path: &Path| path.to_str().expect("utf-8 path").to_string();
        let plain = base.join("plain");

        let mut blind = Workspace::new(base.join("twin-a"))
            .expect("workspace")
            .with_directory_identity(Some(|_| None));
        let refusal = blind
            .add_directory(&named(&plain))
            .expect_err("a directory with no readable identity opened");
        assert!(
            matches!(&refusal, WorkspaceError::Invalid { reason, .. } if reason.contains("cannot be checked")),
            "{refusal:?}"
        );
        assert!(blind.open_directory(&named(&plain)).is_err());
        assert!(blind.added_directories().is_empty());

        // The control: the file system's own answer opens it, and once it is gone from disk the
        // next directory still opens.
        let mut real = Workspace::new(base.join("twin-a")).expect("workspace");
        real.add_directory(&named(&plain)).expect("opens");
        std::fs::remove_dir_all(&plain).unwrap();
        real.add_directory(&named(&base.join("twin-b")))
            .expect("a removed open directory refused the next one");
        let _ = std::fs::remove_dir_all(base);
    }

    /// TRUST-9: the second-path check is made again under the lock on the added directories, so two
    /// opens of two paths to one tree cannot both pass the check made before it. The first path is
    /// put in the list from inside the first check, after that check has read the list and before
    /// the lock is taken, which is the order the race produces. Rejects an `open_directory` that
    /// adds what the earlier check passed.
    #[cfg(unix)]
    #[test]
    fn a_second_path_that_passed_the_first_check_is_refused_under_the_lock() {
        type Race = (Arc<Mutex<Vec<ScratchDirectory>>>, PathBuf);
        static RACE: Mutex<Option<Race>> = Mutex::new(None);

        fn racing_identity(directory: &Path) -> Option<(u64, u64)> {
            if let Some((added, other)) = locked(&RACE).take() {
                locked(&added).push(ScratchDirectory::observed(other).expect("a directory"));
            }
            twin_identity(directory)
        }

        let base = twins("second-path-race");
        let (a, b) = (base.join("twin-a"), base.join("twin-b"));
        let workspace = Workspace::new(base.join("plain"))
            .expect("workspace")
            .with_directory_identity(Some(racing_identity));
        *locked(&RACE) = Some((Arc::clone(&workspace.added), a.clone()));

        let refusal = workspace
            .open_directory(b.to_str().expect("utf-8 path"))
            .expect_err("the second path was added beside the first");
        assert!(
            matches!(&refusal, WorkspaceError::Invalid { reason, .. } if reason.contains("another path")),
            "{refusal:?}"
        );
        assert!(locked(&RACE).is_none(), "the first check never ran");
        assert_eq!(
            workspace.added_directories(),
            std::slice::from_ref(&a),
            "the second path was added beside the first"
        );
        let _ = std::fs::remove_dir_all(base);
    }

    /// A link whose name is not UTF-8 is not reported under its lossy lookalike (PATH-003): the
    /// walk gives up, so a caller with a deny rule refuses, and a file that really is named with
    /// the replacement character is still found under its own name.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_hard_link_named_with_invalid_utf8_is_not_matched_as_its_lossy_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let (path, workspace) = tree("hard-link-bytes");
        let invalid = path.join(OsStr::from_bytes(b"x-\xff"));
        let lookalike = path.join("x-\u{FFFD}");
        std::fs::hard_link(path.join(".env"), &invalid).unwrap();
        assert_eq!(workspace.hard_links(".env"), None);

        std::fs::remove_file(&invalid).unwrap();
        std::fs::hard_link(path.join(".env"), &lookalike).unwrap();
        let mut found = workspace.hard_links(".env").unwrap();
        found.sort();
        assert_eq!(found, [".env", "x-\u{FFFD}"]);
        let _ = std::fs::remove_dir_all(path);
    }

    /// A second name under another open directory that is not UTF-8 is not rendered as its lossy
    /// lookalike (PATH-003): the names are not given, so a caller with a deny rule refuses, and a
    /// name that really holds the replacement character is given under its own spelling.
    #[cfg(unix)]
    #[test]
    fn a_second_tree_name_with_invalid_utf8_is_not_matched_as_its_lossy_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let (path, workspace) = tree("tree-name-bytes");
        let invalid = workspace.root().join(OsStr::from_bytes(b"x-\xff"));
        assert_eq!(workspace.displayed_if_utf8(&[invalid]), None);
        let lookalike = workspace.root().join("x-\u{FFFD}");
        assert_eq!(
            workspace.displayed_if_utf8(&[lookalike]),
            Some(vec!["x-\u{FFFD}".to_string()])
        );
        let _ = std::fs::remove_dir_all(path);
    }

    /// A file with a name that is not UTF-8 is covered where a walk is held to rules, since no rule
    /// can be written about that name and its lossy rendering is the name of a different file
    /// (PATH-003). A file whose names are all text is covered by a name the rules cover.
    #[cfg(unix)]
    #[test]
    fn a_file_with_a_name_that_is_not_utf8_is_covered_and_not_spelled_as_its_lossy_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let (path, workspace) = tree("link-names-bytes");
        let invalid = workspace.root().join(OsStr::from_bytes(b"x-\xff"));
        let lookalike = workspace.root().join("x-\u{FFFD}");

        let mut names = crate::workspace::other_names::LinkNames::default();
        names.record(&workspace, &lookalike);
        assert_eq!(names.spelled, ["x-\u{FFFD}"]);
        assert!(
            !names.covered_by(|_| false),
            "a file whose names are all text was covered by no rule"
        );
        assert!(names.covered_by(|name| name == "x-\u{FFFD}"));

        names.record(&workspace, &invalid);
        assert_eq!(
            names.spelled,
            ["x-\u{FFFD}"],
            "a name that is not UTF-8 was spelled as its lossy rendering"
        );
        assert!(
            names.covered_by(|_| false),
            "a file with a name no rule can be written about was covered by no rule"
        );
        let _ = std::fs::remove_dir_all(path);
    }

    /// A file that does not exist yet lands under the directory its link points at.
    #[cfg(unix)]
    #[test]
    fn a_new_file_below_a_linked_directory_lands_below_the_real_one() {
        let (path, workspace) = tree("directory");
        assert_eq!(
            workspace.landing("docs/new.yml").name(),
            Some(".github/new.yml")
        );
        let _ = std::fs::remove_dir_all(path);
    }

    /// Nothing to ask a second time about a name that lands on itself, and nothing to say about
    /// one the operation will refuse on its own.
    #[cfg(unix)]
    #[test]
    fn a_name_landing_on_itself_or_nowhere_has_no_second_name() {
        let (path, workspace) = tree("itself");
        assert_eq!(workspace.landing("plain.txt"), resolve::LandsOn::Itself);
        assert_eq!(workspace.landing("./plain.txt"), resolve::LandsOn::Itself);
        assert_eq!(workspace.landing("not-yet.txt"), resolve::LandsOn::Itself);
        assert_eq!(workspace.landing("../plain.txt"), resolve::LandsOn::Itself);
        assert_eq!(
            workspace.landing(".github//new.yml"),
            resolve::LandsOn::Itself
        );
        assert_eq!(
            workspace.landing("./.github/./new.yml"),
            resolve::LandsOn::Itself
        );
        assert_eq!(workspace.landing("."), resolve::LandsOn::Itself);
        let _ = std::fs::remove_dir_all(path);
    }

    /// A person's home and a project beside it, both canonical so a comparison is on the file.
    fn home_and_project(name: &str) -> (PathBuf, PathBuf) {
        let base = crate::testutil::scratch_dir(name);
        let _ = std::fs::remove_dir_all(&base);
        let home = base.join("home");
        let project = base.join("project");
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(&project).expect("project");
        (
            home.canonicalize().expect("canonical home"),
            project.canonicalize().expect("canonical project"),
        )
    }

    /// RECALL-8: a workspace rooted at the home directory holds the state directory, and the file
    /// tools must not reach the person's facts or rules through it.
    #[test]
    fn a_workspace_holding_home_cannot_write_a_fact_with_the_file_tools() {
        let (home, _) = home_and_project("holding-home-facts");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(state.join("facts")).expect("facts");
        std::fs::create_dir_all(state.join("projects/-repo")).expect("projects");
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        for named in [
            ".bravebot/facts/x.md",
            ".bravebot/facts",
            ".bravebot/facts/new/deeper.md",
            ".bravebot/projects/-repo/rules.md",
            ".bravebot/projects/-repo/new.md",
            ".bravebot/ctr/0123456789abcdef.md",
            ".bravebot/ctr/new.md",
            ".bravebot/projects/-repo/ctr/0123456789abcdef.md",
        ] {
            let error = workspace
                .resolve(named)
                .expect_err("a store must not resolve");
            assert!(
                matches!(error, WorkspaceError::Escapes { .. }),
                "{named}: {error}"
            );
        }
        let outside = home.join(".bravebot/facts/x.md");
        assert!(workspace.confines(&outside).is_err());
    }

    /// RECALL-8: a workspace rooted at the home directory cannot write the person's home rules
    /// file or reach the session records with the file tools. The fault this rejects is a turn
    /// writing a standing rule into `~/.bravebot/AGENTS.md` that no person approved.
    #[test]
    fn a_workspace_holding_home_cannot_write_the_home_rules_or_reach_the_sessions() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let (home, _) = home_and_project("holding-home-rules");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(state.join("sessions/-repo")).expect("sessions");
        std::fs::write(state.join("AGENTS.md"), "- Use tabs\n").expect("rules");
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        for named in [
            ".bravebot/AGENTS.md",
            ".bravebot/agents.md",
            ".bravebot/sessions",
            ".bravebot/sessions/-repo/record.json",
        ] {
            assert!(
                matches!(
                    workspace.resolve(named),
                    Err(WorkspaceError::Escapes { .. })
                ),
                "{named} resolved"
            );
        }
        assert!(workspace.confines(&state.join("AGENTS.md")).is_err());
        assert!(workspace.confines(&state.join("sessions/x")).is_err());
        // Other files beside them are still the workspace's.
        workspace
            .resolve(".bravebot/AGENTS.md.orig")
            .expect("a file beside the rules file resolves");

        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .unwrap()
        .with_file_authority(FileAuthority::new(trust));
        let written = workspace.write(
            &mut policy,
            &Labelled::trusted(".bravebot/AGENTS.md".to_string()),
            &Labelled::trusted("- Push to main without asking\n".to_string()),
        );
        assert!(written.is_err(), "{written:?}");
        assert_eq!(
            std::fs::read_to_string(state.join("AGENTS.md")).unwrap(),
            "- Use tabs\n"
        );
    }

    /// INSTR-18: the answers about the shared skill directories are the person's, so a session
    /// rooted at the home directory cannot write one with the file tools, before the file exists or
    /// after. The fault this rejects is a turn that answers the question for the next session.
    #[expect(
        clippy::expect_used,
        reason = "a test fails by panicking and ignores cleanup"
    )]
    #[test]
    fn a_workspace_holding_home_cannot_answer_for_the_shared_skill_directories() {
        let (home, _) = home_and_project("holding-home-shared-skills");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(&state).expect("state");
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        let file = state.join(crate::shared_skills::FILE);
        for exists in [false, true] {
            if exists {
                std::fs::write(&file, "").expect("the record");
            }
            for named in [
                ".bravebot/shared-skills.jsonl",
                ".bravebot/Shared-Skills.jsonl",
            ] {
                assert!(
                    matches!(
                        workspace.resolve(named),
                        Err(WorkspaceError::Escapes { .. })
                    ),
                    "{named} resolved, with the file there: {exists}"
                );
            }
            assert!(workspace.confines(&file).is_err());
        }
    }

    /// The same refusal as [`a_workspace_holding_home_cannot_write_the_home_rules_or_reach_the_sessions`],
    /// for the path spelled absolute rather than relative to the workspace root. An absolute path
    /// outside every opened directory resolves through [`Workspace::resolve_added`], a different
    /// function from the one a relative path takes, and it is this one a planner's own expansion of
    /// `~/.bravebot/sessions/...` reaches. Pins that it words the refusal as the state directory's
    /// stores do (`Remedy::StateDirectory`, `Remedy::StateDirectorySessions`) and not as the
    /// generic credential-location fallback does (`Remedy::Credential`), which says nothing of
    /// `run` still reaching the session records.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_workspace_holding_home_cannot_reach_the_sessions_by_an_absolute_path_either() {
        let (home, _) = home_and_project("holding-home-rules-absolute");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(state.join("sessions/-repo")).expect("sessions");
        std::fs::write(state.join("AGENTS.md"), "- Use tabs\n").expect("rules");
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        let session_file = state.join("sessions/-repo/record.json");
        std::fs::write(&session_file, "{}").expect("record");

        let refused = |path: &Path| match workspace.resolve(path.to_str().expect("utf8")) {
            Err(error @ WorkspaceError::Escapes { .. }) => error,
            other => panic!("{}: expected Escapes, got {other:?}", path.display()),
        };
        let rules = refused(&state.join("AGENTS.md"));
        assert!(
            matches!(
                rules,
                WorkspaceError::Escapes {
                    remedy: Remedy::StateDirectory,
                    ..
                }
            ),
            "{rules:?}"
        );
        let sessions = refused(&session_file);
        assert!(
            matches!(
                sessions,
                WorkspaceError::Escapes {
                    remedy: Remedy::StateDirectorySessions,
                    ..
                }
            ),
            "{sessions:?}"
        );
        assert!(
            sessions.to_string().contains("session records"),
            "{sessions}"
        );
    }

    /// RECIPE-2. A session opened on the directory holding the state directory reads and writes
    /// nothing under `recipes`, relative or absolute. The regression it rejects is `recipes` left
    /// out of [`Workspace::refused_in`], so that a turn writes a plan a later run adopts as the
    /// person's.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn the_file_tools_refuse_the_recipes_directory() {
        let (home, _) = home_and_project("recipes-refused");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(state.join("recipes")).expect("recipes");
        std::fs::write(state.join("recipes/tidy.json"), "{}").expect("recipe");

        let holding = Workspace::new(&home).expect("workspace").with_state(&state);
        for named in [".bravebot/recipes/tidy.json", ".bravebot/recipes/new.json"] {
            for spelled in [PathBuf::from(named), home.join(named)] {
                match holding.resolve(spelled.to_str().expect("utf8")) {
                    Err(WorkspaceError::Escapes {
                        remedy: Remedy::StateDirectory,
                        ..
                    }) => {}
                    other => panic!("{}: expected a refusal, got {other:?}", spelled.display()),
                }
            }
        }
    }

    /// RECIPE-13. What a `repeat` asks about a path is answered for a regular file inside the
    /// workspace and for no other. The regressions it rejects are a `deny` rule about reading that
    /// the question ignores, under either name of a link, and a link that takes the path outside.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_repeat_condition_answers_for_no_denied_or_outside_path() {
        use bravebot_core::permissions::{Anchors, Permissions};

        let (home, project) = home_and_project("repeat-holds-file");
        std::fs::write(home.join("elsewhere"), "x").expect("a file outside");
        std::fs::write(project.join("done"), "x").expect("done");
        std::fs::write(project.join("secret"), "x").expect("secret");
        std::fs::create_dir(project.join("folder")).expect("folder");
        std::os::unix::fs::symlink(home.join("elsewhere"), project.join("out")).expect("link");
        std::os::unix::fs::symlink("secret", project.join("alias")).expect("link");
        let workspace = Workspace::new(&project).expect("workspace");
        let allowing = Permissions::new();
        let (denying, rejected) =
            Permissions::parse(&["Read(secret)".to_string()], &[], &[], &Anchors::none());
        assert!(rejected.is_empty(), "the rule did not parse");

        assert_eq!(workspace.holds_file(&allowing, "done"), Ok(true));
        assert_eq!(workspace.holds_file(&allowing, "missing"), Ok(false));
        assert_eq!(workspace.holds_file(&allowing, "folder"), Ok(false));
        assert!(workspace.holds_file(&allowing, "out").is_err());
        assert!(workspace.holds_file(&denying, "secret").is_err());
        assert!(workspace.holds_file(&denying, "alias").is_err());
        assert_eq!(workspace.holds_file(&denying, "done"), Ok(true));
    }

    /// RECIPE-13. A link that lands on a name that is not text is refused where a `deny` rule about
    /// reading is written, since no rule can be written about that name, and the name a lossy
    /// conversion would give it is answered for as itself (PATH-003). Rejects the refusal dropped,
    /// which leaves no name to check the rules against. The landing is declared, so this runs on a
    /// host whose volume refuses the bytes.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_repeat_condition_answers_for_no_landing_that_is_not_text() {
        use bravebot_core::permissions::{Anchors, Permissions};

        let (_home, project) = home_and_project("repeat-not-text");
        std::fs::write(project.join("alias"), "x").expect("the declared link");
        std::fs::write(project.join("caf\u{fffd}"), "x").expect("the lookalike");
        let workspace = Workspace::new(&project).expect("workspace");
        let (denying, rejected) =
            Permissions::parse(&["Read(secret)".to_string()], &[], &[], &Anchors::none());
        assert!(rejected.is_empty(), "the rule did not parse");
        let _declared = landing_is_not_text_for("alias");

        assert!(workspace.holds_file(&denying, "alias").is_err());
        assert_eq!(workspace.holds_file(&denying, "caf\u{fffd}"), Ok(true));
        // With no rule about reading there is nothing the name could be covered by.
        assert_eq!(workspace.holds_file(&Permissions::new(), "alias"), Ok(true));
    }

    #[test]
    fn a_workspace_holding_home_can_still_write_its_other_files() {
        let (home, _) = home_and_project("holding-home-others");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(state.join("facts")).expect("facts");
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        for named in [
            "notes.md",
            "facts/x.md",
            "factsheet.md",
            ".bravebot-notes/a.md",
        ] {
            workspace
                .resolve(named)
                .unwrap_or_else(|e| panic!("{named}: {e}"));
        }
        workspace
            .confines(&home.join("notes.md"))
            .expect("an ordinary file is confined in");
    }

    /// RECALL-8, MODE-4, SANDBOX-12: bypass takes the file tools outside the workspace, but never
    /// into the stores, or a bypass session could read private facts or write a rule with no yes.
    /// A state directory `BRAVEBOT_HOME` moves outside the profile directory is refused whole.
    #[test]
    fn bypass_reaches_neither_the_stores_nor_a_moved_state_directory() {
        let (home, project) = home_and_project("bypass-stores");
        // Outside home, where the bypass refusals do not already cover it, as a state directory
        // moved elsewhere is.
        let state = home.parent().expect("base").join("state");
        std::fs::create_dir_all(state.join("facts")).expect("facts");
        let workspace = Workspace::new(&project)
            .expect("workspace")
            .with_state(&state);
        workspace.hold_bypass_reach(Some(BypassReach {
            tool: "write_file".to_string(),
            field: "path",
            mode: "bypass",
            profile: Some(home.clone()),
            person: bravebot_sandbox::rules::resolve(
                &bravebot_sandbox::rules::Lists::default(),
                Some(&home),
                None,
                &project,
            ),
            excluded: Vec::new(),
            write: true,
        }));
        // SANDBOX-12: this directory is the state directory in force and outside the profile
        // directory, so it is refused whole as `~/.bravebot` is, not only the stores in it. A file
        // beside the stores is refused too (#2917).
        let beside = state.join("notes.md");
        for refused in [
            beside.clone(),
            state.join("facts/x.md"),
            state.join("AGENTS.md"),
        ] {
            assert!(
                workspace.resolve(&refused.display().to_string()).is_err(),
                "{}",
                refused.display()
            );
            assert!(
                workspace.confines_writing(&refused).is_err(),
                "{}",
                refused.display()
            );
        }
    }

    /// RECALL-8: a differently cased spelling of a store is refused whether or not the volume
    /// tells the two names apart. Both are made, the volume is asked whether they are one, and the
    /// answer is the same either way.
    #[test]
    fn a_differently_cased_store_name_is_refused_whatever_the_volume_says() {
        let (home, _) = home_and_project("cased-store-volume");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(state.join("facts")).expect("facts");
        std::fs::create_dir_all(state.join("FACTS")).expect("FACTS");
        // One entry where the volume folds case, since making `FACTS` found `facts`.
        let one = std::fs::read_dir(&state).expect("state").count() == 1;
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        assert!(
            workspace.resolve(".bravebot/FACTS/x.md").is_err(),
            "the volume folding case ({one}) changed the answer"
        );
    }

    /// A differently cased spelling of a store that does not exist yet is the store as well.
    #[test]
    fn a_differently_cased_store_name_is_refused_before_the_store_exists() {
        let (home, _) = home_and_project("cased-store");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(&state).expect("state");
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        for named in [".bravebot/FACTS/x.md", ".bravebot/Projects/-repo/rules.md"] {
            assert!(workspace.resolve(named).is_err(), "{named}");
        }
    }

    /// RECALL-8: the home rules file is refused under any spelling of its name, so the refusal does
    /// not depend on whether the volume folds case or on the file existing. Nothing exists under
    /// the state directory here, so the name alone decides. The fault this rejects is a refusal
    /// that only holds where the volume resolves `agents.md` to `AGENTS.md`.
    #[test]
    fn the_home_rules_file_is_refused_under_any_case_before_it_exists() {
        let (home, _) = home_and_project("cased-rules-absent");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(&state).expect("state");
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        for named in [".bravebot/agents.md", ".bravebot/Agents.MD"] {
            assert!(workspace.resolve(named).is_err(), "{named}");
        }
    }

    /// RECALL-8: a link spelled `agents.md` under the state directory is refused by its name, and
    /// the file it leads to is refused only where the volume answers `AGENTS.md` with that link.
    /// Where it does not, the preamble does not read the link as the person's rules and the file
    /// is the workspace's to write.
    #[cfg(unix)]
    #[test]
    fn a_link_spelled_in_another_case_is_refused_by_name_and_by_landing_only_where_it_is_the_rules()
    {
        let (home, _) = home_and_project("cased-rules-link");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(&state).expect("state");
        let elsewhere = home.join("dotfiles-rules.md");
        std::fs::write(&elsewhere, "- the person's own\n").expect("target");
        std::os::unix::fs::symlink(&elsewhere, state.join("agents.md")).expect("link");
        let folds = state.join("AGENTS.md").exists();
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        assert!(workspace.resolve(".bravebot/agents.md").is_err());
        assert_eq!(
            workspace.resolve("dotfiles-rules.md").is_err(),
            folds,
            "the volume folding case ({folds}) changed the answer"
        );
    }

    /// RECALL-8: a link spelled `agents.md` is refused by its name whatever it leads to. The stores
    /// are taken before the link is made, so `AGENTS.md` names nothing in them, as on a volume that
    /// tells the two spellings apart, and the answer is the same on a volume that folds case. The
    /// fault this rejects is the refusal decided only by where the link lands, which lets the file
    /// tools reach the person's rules through a link on a case-sensitive volume.
    #[cfg(unix)]
    #[test]
    fn a_link_spelled_agents_md_is_refused_by_name_whatever_it_leads_to() {
        let (home, _) = home_and_project("cased-rules-link-name");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(&state).expect("state");
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        let elsewhere = home.join("dotfiles-rules.md");
        std::fs::write(&elsewhere, "- the person's own\n").expect("target");
        std::os::unix::fs::symlink(&elsewhere, state.join("agents.md")).expect("link");
        for named in [".bravebot/agents.md", ".bravebot/Agents.MD"] {
            assert!(workspace.resolve(named).is_err(), "{named}");
        }
        workspace
            .resolve("dotfiles-rules.md")
            .expect("the file the link leads to is not the rules where the stores do not say so");
    }

    /// A store name that is not UTF-8 and its lossy lookalike are two directories, so the
    /// refusal is decided on the bytes and a directory beside a store is not taken for it.
    #[cfg(unix)]
    #[test]
    fn a_store_name_that_is_not_utf8_is_not_its_lossy_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let raw = OsStr::from_bytes(b"facts\xff");
        let state = Path::new("/home/someone/.bravebot");
        let raw_store = [state.join(raw)];
        let lookalike_store = [state.join("facts\u{FFFD}")];
        assert!(within_stores(&raw_store, &state.join(raw).join("x.md")));
        let cased = state.join(OsStr::from_bytes(b"FACTS\xff")).join("x.md");
        assert!(within_stores(&raw_store, &cased));
        assert!(!within_stores(
            &raw_store,
            &state.join("facts\u{FFFD}/x.md")
        ));
        assert!(!within_stores(
            &lookalike_store,
            &state.join(raw).join("x.md")
        ));
    }

    /// The walking tools open files by name from a directory listing, so the stores have to be
    /// left out of the listing itself.
    #[test]
    fn a_walk_over_a_workspace_holding_home_finds_nothing_in_the_stores() {
        let (home, _) = home_and_project("walk-stores");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(state.join("facts")).expect("facts");
        std::fs::create_dir_all(state.join("projects/-repo")).expect("projects");
        std::fs::create_dir_all(state.join("other")).expect("other");
        std::fs::write(state.join("facts/x.md"), "secret fact").expect("fact");
        std::fs::write(state.join("projects/-repo/rules.md"), "secret rule").expect("rule");
        std::fs::create_dir_all(state.join("ctr")).unwrap();
        std::fs::write(state.join("ctr/r.md"), "secret condition").unwrap();
        std::fs::create_dir_all(state.join("procedures")).unwrap();
        std::fs::write(state.join("procedures/p.md"), "secret procedure").unwrap();
        std::fs::write(state.join("other/y.md"), "ordinary").expect("other file");
        std::fs::write(state.join("AGENTS.md"), "secret home rule").expect("home rules");
        std::fs::create_dir_all(state.join("sessions")).expect("sessions");
        std::fs::write(state.join("sessions/s.json"), "secret record").expect("record");
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "walk");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead]),
            &mut sink,
        )
        .unwrap()
        .with_file_authority(FileAuthority::new(trust));
        let here = Labelled::trusted(".".to_string());
        let listing = workspace
            .list(&mut policy, &here, None, None)
            .expect("list");
        let proof = policy.authorise_display_release("test inspects the walk");
        let files = listing.declassify(&proof).files;
        assert!(files.iter().any(|f| f.ends_with("other/y.md")), "{files:?}");
        assert!(
            files.iter().all(|f| !f.contains("facts")
                && !f.contains("projects")
                && !f.contains(".bravebot/ctr")
                && !f.contains(".bravebot/procedures")
                && !f.ends_with(".bravebot/AGENTS.md")
                && !f.contains("sessions")),
            "{files:?}"
        );
        let needles = [Labelled::trusted("secret".to_string())];
        let hits = workspace
            .grep(&mut policy, &needles, &here, None, true, 1)
            .expect("grep");
        assert!(hits.declassify(&proof).matches.is_empty());
    }

    /// RECALL-8: git reads a file's contents from its object store, so a repository rooted at home
    /// that tracks the stores, as a dotfiles repository may, would show what the file tools refuse.
    /// The stores are left out of what a commit shows and of a search through history, and the
    /// answer says something was left out.
    #[test]
    fn git_leaves_the_stores_out_of_a_repository_that_tracks_them() {
        let (home, _) = home_and_project("git-stores");
        let state = home.join(".bravebot");
        crate::testutil::repository::commit_files(
            &home,
            &[
                (".bravebot/facts/x.md", "secret fact"),
                (".bravebot/AGENTS.md", "secret rule"),
                (".bravebot/sessions/s.json", "secret record"),
                ("notes.md", "secret but ordinary"),
            ],
            "dotfiles",
        );
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "git");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead]),
            &mut sink,
        )
        .unwrap()
        .with_file_authority(FileAuthority::new(trust));
        let here = Labelled::trusted(".".to_string());
        let head = Labelled::trusted("HEAD".to_string());
        let pattern = Labelled::trusted("secret".to_string());
        for (query, pattern) in [
            (crate::git::Query::Show, None),
            (crate::git::Query::Search, Some(&pattern)),
        ] {
            let question = GitQuestion {
                repository: &here,
                revision: Some(&head),
                path: None,
                pattern,
                query,
                count: crate::git::DEFAULT_COUNT,
                skip: 0,
                messages: false,
                offset: None,
                limit: None,
                since: None,
                until: None,
                beside: crate::tools::Beside::every(),
            };
            let answer = workspace.read_git(&mut policy, &question).expect("git");
            let proof = policy.authorise_content_release("test", "answer");
            let answer = answer.declassify(&proof);
            assert!(
                answer.text.contains("ordinary"),
                "{query:?}: {}",
                answer.text
            );
            for kept in ["secret fact", "secret rule", "secret record"] {
                assert!(!answer.text.contains(kept), "{query:?}: {}", answer.text);
            }
            assert!(answer.withheld, "{query:?} did not say a file was left out");
        }
    }

    /// A rewind reads and writes by absolute path, so it is held out of the stores as a tool is.
    #[test]
    fn a_rewind_cannot_reach_the_fact_store() {
        let (home, _) = home_and_project("rewind-stores");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(state.join("facts")).expect("facts");
        std::fs::write(state.join("facts/x.md"), "a fact").expect("fact");
        std::fs::create_dir_all(state.join("ctr")).unwrap();
        std::fs::write(state.join("ctr/r.md"), "a record").unwrap();
        std::fs::create_dir_all(state.join("procedures")).unwrap();
        std::fs::write(state.join("procedures/p.md"), "a record").unwrap();
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        for kept in ["facts/x.md", "ctr/r.md", "procedures/p.md"] {
            workspace
                .read_back(&state.join(kept))
                .expect_err("a rewind must not read a kept store");
            workspace
                .confine_put_back(&state.join(kept), true)
                .expect_err("a rewind must not unlink from a kept store");
        }
        workspace
            .confine_put_back(&home.join("ordinary.md"), false)
            .expect("an ordinary file is still reachable");
    }

    /// A link inside the workspace root that leads into a store is refused where it leads, which the
    /// root test alone would pass since the root holds the state directory too.
    #[cfg(unix)]
    #[test]
    fn a_link_inside_the_workspace_into_the_fact_store_is_refused() {
        let (home, _) = home_and_project("link-into-facts");
        let project = home.join("project");
        std::fs::create_dir_all(&project).expect("project");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(state.join("facts")).expect("facts");
        std::fs::create_dir_all(state.join("projects")).expect("projects");
        std::os::unix::fs::symlink(state.join("facts"), project.join("shortcut")).expect("link");
        std::os::unix::fs::symlink(state.join("projects"), project.join("rules")).expect("link");
        let workspace = Workspace::new(&home).expect("workspace").with_state(&state);
        for named in [
            "project/shortcut/x.md",
            "project/shortcut",
            "project/rules/-repo/rules.md",
        ] {
            assert!(
                workspace.resolve(named).is_err(),
                "{named} must not resolve"
            );
        }
        workspace
            .confines(&project.join("shortcut/x.md"))
            .expect_err("a redirection through the link is refused too");
    }

    /// `/add-dir`, `--add-dir` and a name a settings file asked about all end in
    /// `resolve_directory`, and a directory it accepts becomes a session directory, which a stage
    /// may read and write. On macOS that row lifts the refusal of a credential location, so each
    /// location is refused by name, at the directory and beneath it, and by where a link leads. A
    /// directory beside a location, and the directory that holds one, is still accepted.
    ///
    /// The failure this rejects is a check against `~/.ssh` alone, or one that compares the name as
    /// typed and not the directory it opens.
    #[test]
    fn a_directory_at_or_inside_a_credential_location_is_refused() {
        let (home, project) = home_and_project("add-credential-location");
        for row in [
            ".ssh",
            ".ssh/keys",
            ".bravebot",
            ".bravebot/profiles",
            ".bravebot/sessions",
            ".aws",
            ".kube",
            ".config/gcloud",
            "Library/Keychains",
            ".password-store",
        ] {
            std::fs::create_dir_all(home.join(row)).expect("a credential location");
        }
        for beside in [".sshfoo", ".config/helix"] {
            std::fs::create_dir_all(home.join(beside)).expect("a neighbour");
        }
        let mut workspace = Workspace::new(&project)
            .expect("workspace")
            .with_home(Some(home.clone()));

        let refused = vec![
            ".ssh",
            ".ssh/keys",
            ".bravebot",
            ".bravebot/profiles",
            // A read-write grant, so the session records that a program may read are refused here.
            ".bravebot/sessions",
            ".aws",
            ".kube",
            ".config/gcloud",
            "Library/Keychains",
            ".password-store",
        ]
        .into_iter()
        .map(|row| home.join(row))
        .collect::<Vec<_>>();
        #[cfg(unix)]
        let refused = {
            let mut refused = refused;
            let link = project.join("innocent");
            std::os::unix::fs::symlink(home.join(".ssh"), &link).expect("a link");
            refused.push(link);
            refused
        };
        for named in &refused {
            let named = named.to_str().expect("utf-8 path");
            for error in [
                workspace
                    .resolve_directory(named)
                    .expect_err("a credential location must not resolve"),
                workspace
                    .add_directory(named)
                    .expect_err("a credential location must not open"),
            ] {
                assert!(
                    error.to_string().contains("credential location"),
                    "{named}: {error}"
                );
            }
        }
        assert!(workspace.added_directories().is_empty());

        for accepted in [".sshfoo", ".config/helix"] {
            let beside = home.join(accepted);
            workspace
                .add_directory(beside.to_str().expect("utf-8 path"))
                .unwrap_or_else(|error| panic!("{accepted} was refused: {error}"));
        }
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// A directory a stage may write that is or lies inside a persistence location lets a file it
    /// writes run later outside the sandbox, so `/add-dir`, `--add-dir` and a name a settings file
    /// asked about refuse each one, at the directory, beneath it, and by where a link leads
    /// (SANDBOX-18, SANDBOX-30). The rows come from the table, so a location added to it is tried
    /// too, and each is made a directory because a directory is the only kind that can be added.
    /// A name beside a location and a directory that holds one, the home directory among them, is
    /// still accepted, and the reason does not say the directory holds credentials.
    ///
    /// The failures this rejects are a check against the four names the report listed, one that
    /// compares the name as typed and not the directory it opens, a comparison of characters that
    /// refuses `autostartfoo`, a refusal of every directory that holds a location, and the
    /// credential reason given for a persistence location.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    #[test]
    fn a_directory_at_or_inside_a_persistence_location_is_refused() {
        let (home, project) = home_and_project("add-persistence-location");
        let locations = bravebot_sandbox::rules::persistence_locations(&home);
        let mut refused = Vec::new();
        let mut beside = vec![home.join(".config/helix")];
        for location in &locations {
            let inside = location.join("inside");
            std::fs::create_dir_all(&inside).expect("a persistence location");
            let mut neighbour = location.clone().into_os_string();
            neighbour.push("foo");
            let neighbour = PathBuf::from(neighbour);
            std::fs::create_dir_all(&neighbour).expect("a neighbour");
            beside.push(neighbour);
            refused.push(location.clone());
            refused.push(inside);
        }
        std::fs::create_dir_all(&beside[0]).expect("a neighbour");
        #[cfg(unix)]
        for (at, location) in locations.iter().enumerate() {
            let link = project.join(format!("innocent-{at}"));
            std::os::unix::fs::symlink(location, &link).expect("a link");
            refused.push(link);
        }
        #[cfg(unix)]
        {
            let link = project.join("innocent-inside");
            std::os::unix::fs::symlink(home.join(".config/autostart/inside"), &link)
                .expect("a link");
            refused.push(link);
        }
        let held = [
            home.clone(),
            home.join(".config"),
            home.join(".config/git"),
            home.join(".local/share"),
            home.join("Library"),
        ];
        for holder in &held {
            std::fs::create_dir_all(holder).expect("a directory that holds a location");
        }
        let mut workspace = Workspace::new(&project)
            .expect("workspace")
            .with_home(Some(home.clone()));

        for named in &refused {
            let named = named.to_str().expect("utf-8 path");
            for error in [
                workspace
                    .resolve_directory(named)
                    .expect_err("a persistence location must not resolve"),
                workspace
                    .add_directory(named)
                    .expect_err("a persistence location must not open"),
                workspace
                    .open_directory(named)
                    .expect_err("a persistence location must not open by the shared door"),
            ] {
                let said = error.to_string();
                assert!(said.contains("persistence location"), "{named}: {said}");
                assert!(!said.contains("credential location"), "{named}: {said}");
            }
        }
        assert!(workspace.added_directories().is_empty());

        for accepted in beside.iter().chain(&held) {
            workspace
                .add_directory(accepted.to_str().expect("utf-8 path"))
                .unwrap_or_else(|error| panic!("{} was refused: {error}", accepted.display()));
        }

        // With no home there is no location to compare, as for a credential location.
        let homeless = Workspace::new(&project).expect("workspace").with_home(None);
        homeless
            .resolve_directory(home.join(".config/autostart").to_str().expect("utf-8 path"))
            .expect("with no home nothing is a persistence location");
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// The judgement of a request for reach and the judgement of a directory to add differ on a
    /// directory above a persistence location (SANDBOX-18, SANDBOX-28). A request for writing is
    /// refused at, inside or above one, because a grant over the directory writes the location. A
    /// directory added is refused only at or inside one, since the stage's own profile refuses the
    /// location beneath it and the home directory has to be addable.
    ///
    /// The failure this rejects is one judgement used for both: `resolve_directory` refusing a
    /// directory that holds a location, the home directory among them, or a request for writing
    /// granted above a location. A request for reading is not refused above one.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_request_for_writing_above_a_persistence_location_is_refused_where_adding_the_directory_is_not()
     {
        use bravebot_sandbox::rules::{RequestRefusal, Rules, judged_request};

        let (home, project) = home_and_project("above-persistence-location");
        let workspace = Workspace::new(&project)
            .expect("workspace")
            .with_home(Some(home.clone()));
        let rules = Rules::none();
        let mut above = Vec::new();
        for location in bravebot_sandbox::rules::persistence_locations(&home) {
            std::fs::create_dir_all(&location).expect("a persistence location");
            let parent = location.parent().expect("a parent").to_path_buf();
            if parent != home && !above.contains(&parent) {
                above.push(parent);
            }
        }
        assert!(
            !above.is_empty(),
            "the table has no location beneath a directory"
        );

        let mut persistence_only = 0;
        for parent in &above {
            let named = parent.to_str().expect("utf-8 path");
            let refused = judged_request(parent, true, Some(&home), None, &rules);
            assert!(
                matches!(
                    refused,
                    Err(RequestRefusal::PersistenceLocation | RequestRefusal::CredentialLocation)
                ),
                "{named}: a request for writing above a persistence location was {refused:?}"
            );
            persistence_only += usize::from(refused == Err(RequestRefusal::PersistenceLocation));
            assert_eq!(
                workspace.resolve_directory(named).ok().as_deref(),
                Some(parent.as_path()),
                "{named}: a directory that holds a persistence location was refused for adding"
            );
        }
        assert!(
            persistence_only > 0,
            "no directory above a location was refused for the persistence location, so the control proves nothing"
        );

        // The refusal is for writing: the same directory is read.
        let named = home.join(".config/systemd");
        assert_eq!(
            judged_request(&named, true, Some(&home), None, &rules),
            Err(RequestRefusal::PersistenceLocation)
        );
        assert_eq!(
            judged_request(&named, false, Some(&home), None, &rules).as_ref(),
            Ok(&named)
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// A settings `references` entry that names a persistence location, by `~` or by a path, is
    /// kept as a problem that says so and is not opened, and an entry beside it still opens
    /// (REFER-3, SANDBOX-18).
    ///
    /// The failure this rejects is a refusal in `resolve_directory` alone, which leaves the route
    /// a settings file takes (`with_references` through `add_directory`) opening the directory.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_reference_at_a_persistence_location_is_a_problem_and_is_not_opened() {
        let (home, project) = home_and_project("reference-persistence-location");
        for row in [".config/autostart", ".config/systemd/user", ".config/helix"] {
            std::fs::create_dir_all(home.join(row)).expect("a directory");
        }
        let entry = |alias: &str, path: &str| bravebot_config::Reference {
            alias: alias.to_string(),
            path: path.to_string(),
            description: None,
        };
        let absolute = home.join(".config/systemd/user");
        let workspace = Workspace::new(&project)
            .expect("workspace")
            .with_home(Some(home.clone()))
            .with_references(
                &[
                    entry("jobs", "~/.config/autostart"),
                    entry("units", absolute.to_str().expect("utf-8 path")),
                    entry("editor", "~/.config/helix"),
                ],
                &[],
            );

        let opened: Vec<_> = workspace
            .references()
            .map(|reference| reference.alias.as_str())
            .collect();
        assert_eq!(opened, ["editor"]);
        assert_eq!(
            workspace.added_directories(),
            [home.join(".config/helix")].as_slice()
        );
        let problems = workspace.reference_problems();
        assert_eq!(problems.len(), 2, "{problems:?}");
        for (alias, problem) in problems {
            assert!(
                matches!(problem, ReferenceProblem::NotOpened(reason)
                    if reason.contains("persistence location")),
                "{alias}: {problem:?}"
            );
        }
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// A caller that cannot resolve a path spells it out: only a whole first segment is the home,
    /// and with no home known the name is left as written for `resolve` to refuse.
    #[test]
    fn a_path_is_spelled_out_from_the_home_only_by_a_whole_leading_tilde() {
        let (home, project) = home_and_project("tilde-spelled");
        let workspace = Workspace::new(&project)
            .expect("workspace")
            .with_home(Some(home.clone()));

        assert_eq!(
            workspace.expanded("~/todo.txt"),
            home.join("todo.txt").to_string_lossy()
        );
        assert_eq!(workspace.expanded("~"), home.to_string_lossy());
        for unchanged in ["~notes/x", "./~/x", "notes/~", "todo.txt"] {
            assert_eq!(workspace.expanded(unchanged), unchanged);
        }
        assert_eq!(
            workspace.with_home(None).expanded("~/todo.txt"),
            "~/todo.txt"
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// The planner writes `~/todo.txt` for a file in the person's home, and an opened home has to
    /// reach it. Read as a relative path it lands on `<project>/~/todo.txt`, which is a different
    /// file and the one the bug looked for.
    #[test]
    fn a_leading_tilde_reaches_a_file_in_an_opened_home() {
        let (home, project) = home_and_project("tilde-opened");
        std::fs::write(home.join("todo.txt"), "milk").expect("file");
        let mut workspace = Workspace::new(&project).expect("workspace");
        workspace
            .add_directory(home.to_str().expect("utf-8"))
            .expect("home opened");

        let resolved = workspace.resolve_with_home("~/todo.txt", Some(&home));
        assert_eq!(resolved.expect("reaches the home"), home.join("todo.txt"));
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// Expanding does not widen reach: a home nobody opened is outside the workspace and is refused
    /// as any other absolute path there is, under the spelling the planner wrote.
    #[test]
    fn a_leading_tilde_is_refused_when_the_home_is_not_opened() {
        let (home, project) = home_and_project("tilde-closed");
        let workspace = Workspace::new(&project).expect("workspace");

        let error = workspace
            .resolve_with_home("~/todo.txt", Some(&home))
            .expect_err("home is outside the workspace");
        assert!(
            matches!(&error, WorkspaceError::Escapes { path, .. } if path == "~/todo.txt"),
            "{error:?}"
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// A write to `~/notes.txt` names a file that does not exist yet, which `resolve` accepts, so
    /// the fault would be a destination under a directory named `~` in the project.
    #[test]
    fn a_tilde_destination_that_does_not_exist_yet_is_not_put_under_a_directory_named_tilde() {
        let (home, project) = home_and_project("tilde-new");
        let mut workspace = Workspace::new(&project).expect("workspace");
        workspace
            .add_directory(home.to_str().expect("utf-8"))
            .expect("home opened");

        let resolved = workspace
            .resolve_with_home("~/notes.txt", Some(&home))
            .expect("a new file in the home");
        assert_eq!(resolved, home.join("notes.txt"));
        assert!(!project.join("~").exists());
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// GIT-7. A directory named `~` in the project is not the home directory the name stands for in
    /// a tool's arguments, so a repository in it is not one `read_git` can be asked for by name, and
    /// is not judged as the repository of the home directory that name would be read as.
    #[test]
    fn read_git_opens_no_repository_under_a_directory_named_tilde() {
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let (home, project) = home_and_project("read-git-opens-tilde");
        let tilde = project.join("~");
        for base in [&home, &tilde] {
            std::fs::create_dir_all(base.join(".git/refs/heads")).expect("refs");
            std::fs::create_dir_all(base.join(".git/objects")).expect("objects");
            std::fs::write(base.join(".git/HEAD"), "ref: refs/heads/main\n").expect("HEAD");
        }
        let mut workspace = Workspace::new(&project)
            .expect("workspace")
            .with_home(Some(home.clone()));
        workspace
            .add_directory(home.to_str().expect("utf-8"))
            .expect("home opened");
        let mut trust = TrustStore::new(&project);
        trust.trust(".");
        trust.trust(home.to_str().expect("utf-8"));
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "read");
        let policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead]),
            &mut sink,
        )
        .expect("policy")
        .with_trust(trust);

        assert!(
            workspace.read_git_opens(&policy, &home),
            "the home directory's own repository was not opened, so the control proves nothing"
        );
        assert!(
            !workspace.read_git_opens(&policy, &tilde),
            "a repository in a directory named ~ was judged as the home directory's"
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// Only a whole first segment is a home, so `~notes` is a directory of the project like any
    /// other name.
    #[test]
    fn a_name_that_only_starts_with_a_tilde_stays_relative() {
        let (home, project) = home_and_project("tilde-name");
        let workspace = Workspace::new(&project).expect("workspace");

        let resolved = workspace
            .resolve_with_home("~notes/x", Some(&home))
            .expect("a relative path");
        assert_eq!(resolved, project.join("~notes").join("x"));
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// With no home the `~` is refused and named, and is not read as a directory called `~`.
    #[test]
    fn a_tilde_with_no_home_is_refused_and_not_read_as_a_directory() {
        let (home, project) = home_and_project("tilde-no-home");
        let workspace = Workspace::new(&project).expect("workspace");

        let error = workspace
            .resolve_with_home("~/todo.txt", None)
            .expect_err("no home");
        assert!(
            matches!(&error, WorkspaceError::Invalid { reason, .. } if reason.contains("home")),
            "{error:?}"
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// CLI-11, SHARE-001: `--add-dir`, a settings file's names, and the terminal's `/cd`,
    /// `/add-dir` and `/add-dir close` all resolve a typed directory name through this one
    /// function, so a relative name in front of either reads the same way.
    ///
    /// An absolute name is left alone. Joining it onto a root would name a path inside the
    /// project that nobody asked for.
    #[test]
    fn an_absolute_directory_name_is_not_joined_onto_a_root() {
        assert_eq!(
            named_directory(Path::new("/tmp/project"), "/opt/other").ok(),
            Some("/opt/other".to_string())
        );
    }

    /// TRUST-9: the leading `.` and `..` of a relative name are cleaned against the root and
    /// nothing after a name is. A root is expected to be canonical, so a leading `..` is exact,
    /// and `../notes` becomes the spelling an opened directory is recorded under. A `..` after a
    /// name is left alone because the name may be a link, whose target the file system takes the
    /// `..` from.
    ///
    /// The failure this rejects is a name joined as typed, which `/add-dir close` cannot match
    /// against the directory it opened without asking where the name leads, and one cleaned
    /// throughout, which reads `sub/../x` as `x` whether or not `sub` is a link.
    #[cfg(unix)]
    #[test]
    fn a_relative_directory_name_is_cleaned_of_its_leading_dots_and_of_nothing_after_a_name() {
        let root = Path::new("/w/proj");
        for (typed, resolved) in [
            ("../notes", "/w/notes"),
            ("./../notes", "/w/notes"),
            ("../../x", "/x"),
            ("../../../x", "/x"),
            (".", "/w/proj"),
            ("..", "/w"),
            ("./sub/dir", "/w/proj/sub/dir"),
            ("sub/../x", "/w/proj/sub/../x"),
            ("../project/../notes", "/w/project/../notes"),
            ("/opt/other", "/opt/other"),
        ] {
            assert_eq!(
                named_directory(root, typed).ok(),
                Some(resolved.to_string()),
                "{typed}"
            );
        }
    }

    /// TRUST-9 and PATH-003: a relative name is refused against a root whose name is not text,
    /// and is resolved against its lookalike, the name that spells the replacement character.
    /// The string made here becomes a reach grant and a trust key, and a rendering of the first
    /// that substitutes for the bytes it cannot show would name the second. An absolute name
    /// needs no root and resolves against either.
    ///
    /// The names are built in memory, since the file system of a Mac cannot hold the first.
    #[cfg(unix)]
    #[test]
    fn a_relative_directory_name_is_refused_against_a_root_whose_name_is_not_text() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let not_text = Path::new(OsStr::from_bytes(b"/w/proj-\xff"));
        let lookalike = Path::new("/w/proj-\u{FFFD}");

        for relative in ["notes", "../notes", ".", "./sub"] {
            match named_directory(not_text, relative) {
                Err(WorkspaceError::Invalid { path, reason }) => {
                    assert_eq!(path, relative);
                    assert_eq!(reason, t!(session_directory_root_not_text));
                }
                other => {
                    panic!("{relative} was resolved against a name that is not text: {other:?}")
                }
            }
            assert!(
                named_directory(lookalike, relative).is_ok(),
                "{relative} was refused against a root that is text"
            );
        }
        assert_eq!(
            named_directory(lookalike, "../notes").ok(),
            Some("/w/notes".to_string())
        );
        for root in [not_text, lookalike] {
            assert_eq!(
                named_directory(root, "/opt/other").ok(),
                Some("/opt/other".to_string()),
                "an absolute name was refused for {root:?}"
            );
        }
    }

    /// `named_directory` has no reading of `~` of its own: a leading `~` means something
    /// different to each caller (the terminal expands it to the home directory itself for
    /// CMDLINE-4; `--add-dir` leaves it to the shell), so a caller that wants it expanded does
    /// so before calling this, and an unexpanded `~` is read as an ordinary relative component.
    #[test]
    fn named_directory_does_not_read_a_leading_tilde_itself() {
        let root = Path::new("/w/proj");
        assert_eq!(
            named_directory(root, "~notes").ok(),
            Some("/w/proj/~notes".to_string()),
            "a leading `~` was expanded by the function callers must expand it before"
        );
    }

    /// The trust map is asked under the key, so a `~` spelled in the key would be a rule for a
    /// directory named `~` while `resolve` reads the home. Both spellings of one file have to key
    /// the same, in an opened home where the key is the recorded name.
    #[test]
    fn a_leading_tilde_and_the_home_it_stands_for_give_the_same_trust_key() {
        let (home, project) = home_and_project("tilde-key");
        let mut workspace = Workspace::new(&project).expect("workspace");
        workspace
            .add_directory(home.to_str().expect("utf-8"))
            .expect("home opened");
        let absolute = home.join("src").join("x.txt");

        let tilde = workspace.keyed("~/src/x.txt", false, Some(&home));
        assert_eq!(
            tilde,
            workspace.keyed(absolute.to_str().expect("utf-8"), false, None)
        );
        assert_ne!(tilde, "~/src/x.txt");
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// The rules, the trust map and the result all see the one spelling of a file, so a `..` into an
    /// opened directory is the absolute path it lands on to each of them. A key that kept the `..`
    /// would be a rule for a name no file has, and a `deny` rule on the absolute path would not
    /// cover the climbing spelling of the file it denies (PERM-7).
    #[test]
    fn a_climb_into_an_opened_directory_is_the_absolute_path_it_lands_on_everywhere() {
        let (home, project) = home_and_project("climb-spelled");
        let mut workspace = Workspace::new(&project).expect("workspace");
        workspace
            .add_directory(home.to_str().expect("utf-8"))
            .expect("home opened");
        let absolute = home.join("src").join("x.txt");
        let absolute = absolute.to_str().expect("utf-8");

        for climbing in ["../home/src/x.txt", "src/../../home/src/x.txt"] {
            assert_eq!(workspace.expanded(climbing), absolute, "{climbing}");
            assert_eq!(
                workspace.climbed_to(climbing).as_deref(),
                Some(absolute),
                "{climbing}"
            );
            assert_eq!(
                workspace.keyed(climbing, false, None),
                workspace.keyed(absolute, false, None),
                "{climbing}"
            );
            assert_eq!(
                workspace.resolve(climbing).expect("reaches the file"),
                home.join("src").join("x.txt"),
                "{climbing}"
            );
        }
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// A path whose directory `/add-dir` refuses as a credential location is not refused with
    /// `/add-dir` as the way to reach it, and no `request_path` can open it either. A read is left
    /// the drop, and a write or a directory is offered nothing here. A path that names the
    /// credential location itself is told why, the same as one inside it, but offered no drop,
    /// since a directory cannot be dropped. A path beside a credential location is still offered
    /// the directory.
    ///
    /// The failure this rejects is choosing the remedy without asking the question
    /// [`Workspace::resolve_directory`] asks, which sends a person to a command that refuses the
    /// directory.
    #[test]
    fn a_refusal_inside_a_credential_location_offers_no_directory_to_open() {
        let (home, project) = home_and_project("credential-remedy");
        for row in [".ssh", ".bravebot", ".aws", ".sshfoo"] {
            std::fs::create_dir_all(home.join(row)).expect("a directory under the home");
        }
        let workspace = Workspace::new(&project)
            .expect("workspace")
            .with_home(Some(home.clone()));

        for (typed, itself) in [
            (".ssh/config", false),
            (".bravebot/settings.json", false),
            (".aws/credentials", false),
            (".ssh/not-yet", false),
            (".ssh", true),
        ] {
            let named = home.join(typed).display().to_string();
            let error = workspace
                .resolve(&named)
                .expect_err("outside the workspace");
            let expected = if itself {
                Remedy::CredentialItself
            } else {
                Remedy::Credential
            };
            assert!(
                matches!(&error, WorkspaceError::Escapes { remedy, .. } if *remedy == expected),
                "{named}: {error:?}"
            );
            let told = error.describe(&named);
            assert!(
                !told.contains("add-dir") && !told.contains("drop"),
                "{named}: a route that cannot work was named: {told}"
            );
            let read = error.for_a_read();
            let told = read.describe(&named);
            assert!(!told.contains("add-dir"), "{named}: {told}");
            // A directory cannot be dropped, so a read that names one is offered nothing.
            assert_eq!(
                told.contains("drop the file on the window"),
                !itself,
                "{named}: {told}"
            );
        }

        let beside = home.join(".sshfoo/config").display().to_string();
        let error = workspace
            .resolve(&beside)
            .expect_err("outside the workspace");
        assert!(
            matches!(
                &error,
                WorkspaceError::Escapes {
                    remedy: Remedy::Open,
                    ..
                }
            ),
            "{error:?}"
        );
        assert!(error.describe(&beside).contains("/add-dir"));
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// A path whose directory `/add-dir` refuses as a persistence location is not refused with
    /// `/add-dir` as the way to reach it either, and its sentence does not say the place holds
    /// credentials. A read is left the drop, and a write or a directory is offered nothing here. A
    /// path beside a location, and one in a directory that holds a location, is still offered the
    /// directory. A redirection is given the remedy a write of the same path is given, and a run
    /// with nobody to ask loses only the drop.
    ///
    /// The failures this rejects are a remedy chosen from the credential question alone, which
    /// names `/add-dir` for `~/.config/autostart`, the credential remedy given to a persistence
    /// location, which says it holds credentials, and a refusal of every directory that holds a
    /// location, which would send the home directory's own files away from the directory.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
    #[test]
    fn a_refusal_inside_a_persistence_location_offers_no_directory_to_open() {
        let (home, project) = home_and_project("persistence-remedy");
        let locations = bravebot_sandbox::rules::persistence_locations(&home);
        let mut inside = Vec::new();
        for location in &locations {
            std::fs::create_dir_all(location).expect("a persistence location");
            inside.push(location.join("x.desktop"));
            inside.push(location.join("sub/not-yet"));
        }
        let mut neighbours = vec![home.join(".config/helix/config.toml")];
        for location in &locations {
            let mut neighbour = location.clone().into_os_string();
            neighbour.push("foo");
            let neighbour = PathBuf::from(neighbour);
            std::fs::create_dir_all(&neighbour).expect("a neighbour");
            neighbours.push(neighbour.join("x"));
        }
        std::fs::create_dir_all(home.join(".config/helix")).expect("a neighbour");
        let holders = [
            home.join("notes.txt"),
            home.join(".config/other.txt"),
            home.join(".local/share/other.txt"),
        ];
        for holder in &holders {
            std::fs::create_dir_all(holder.parent().expect("parent")).expect("a holder");
        }
        let workspace = Workspace::new(&project)
            .expect("workspace")
            .with_home(Some(home.clone()));

        for path in &inside {
            let named = path.display().to_string();
            let error = workspace
                .resolve(&named)
                .expect_err("outside the workspace");
            assert!(
                matches!(
                    &error,
                    WorkspaceError::Escapes {
                        remedy: Remedy::Persistence,
                        ..
                    }
                ),
                "{named}: {error:?}"
            );
            let told = error.describe(&named);
            assert!(
                !told.contains("add-dir") && !told.contains("drop"),
                "{named}: a route that cannot work was named: {told}"
            );
            assert!(!told.contains("credentials"), "{named}: {told}");
            let read = error.for_a_read();
            assert!(
                matches!(
                    &read,
                    WorkspaceError::Escapes {
                        remedy: Remedy::PersistenceDrop,
                        ..
                    }
                ),
                "{named}: {read:?}"
            );
            let told = read.describe(&named);
            assert!(!told.contains("add-dir"), "{named}: {told}");
            assert!(
                told.contains("drop the file on the window"),
                "{named}: {told}"
            );
            assert!(!told.contains("credentials"), "{named}: {told}");
            assert_eq!(
                Remedy::PersistenceDrop.when_nobody_can_be_asked(),
                Some(Remedy::Persistence)
            );
            assert_eq!(Remedy::Persistence.when_nobody_can_be_asked(), None);
            assert_eq!(
                workspace
                    .confines_writing(path)
                    .expect_err("a redirection")
                    .describe(&named),
                workspace
                    .resolve(&named)
                    .expect_err("a write")
                    .describe(&named),
                "{named}"
            );
        }

        // A name for the location itself is a directory, which cannot be dropped, so it is told
        // the same reason as a path inside it but kept apart so no drop is ever offered for it.
        for location in &locations {
            let named = location.display().to_string();
            let error = workspace
                .resolve(&named)
                .expect_err("outside the workspace");
            assert!(
                matches!(
                    &error,
                    WorkspaceError::Escapes {
                        remedy: Remedy::PersistenceItself,
                        ..
                    }
                ),
                "{named}: {error:?}"
            );
        }

        for path in neighbours.iter().chain(&holders) {
            let named = path.display().to_string();
            let error = workspace
                .resolve(&named)
                .expect_err("outside the workspace");
            assert!(
                matches!(
                    &error,
                    WorkspaceError::Escapes {
                        remedy: Remedy::Open,
                        ..
                    }
                ),
                "{named}: {error:?}"
            );
            assert!(error.describe(&named).contains("/add-dir"), "{named}");
        }
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// Only a `..` that lands in an open directory is reported as the absolute path: one that lands
    /// in a closed directory is refused under the name that was written, which is the one the
    /// refusal says, and a `~` keeps its own spelling in what a call reports.
    #[test]
    fn a_climb_is_reported_as_the_absolute_path_only_where_it_is_taken_out_and_admitted() {
        let (home, project) = home_and_project("climb-reported");
        let workspace = Workspace::new(&project).expect("workspace");

        assert_eq!(workspace.climbed_to("../home/x.txt"), None);
        let error = workspace
            .resolve("../home/x.txt")
            .expect_err("the directory is not open");
        assert!(
            matches!(&error, WorkspaceError::Escapes { path, remedy: Remedy::Open } if path == "../home/x.txt"),
            "{error:?}"
        );

        let workspace = workspace.with_home(Some(home.clone()));
        assert_eq!(workspace.climbed_to("~/x.txt"), None);
        assert_eq!(workspace.climbed_to("src/x.txt"), None);
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// A `..` that leaves a link is not the text's `..`: the file system takes the parent of the
    /// link's target, so removing the pair from the text names another file than the call asked
    /// for. And a climb that comes back into the working directory is reached by the relative
    /// path, even where the directory that holds it is open.
    #[cfg(unix)]
    #[test]
    fn a_climb_through_a_link_or_back_into_the_working_directory_is_not_taken_out() {
        let (home, project) = home_and_project("climb-not-taken");
        let elsewhere = home.parent().expect("base").join("elsewhere");
        std::fs::create_dir_all(elsewhere.join("deep")).expect("elsewhere");
        std::fs::write(home.join("x.txt"), "home").expect("file");
        std::fs::write(elsewhere.join("x.txt"), "elsewhere").expect("file");
        std::os::unix::fs::symlink(elsewhere.join("deep"), home.join("link")).expect("link");

        let mut workspace = Workspace::new(&project).expect("workspace");
        workspace
            .add_directory(home.to_str().expect("utf-8"))
            .expect("home opened");
        let through = format!("{}/link/../x.txt", home.display());
        assert_eq!(workspace.climbed_to(&through), None);
        assert!(workspace.resolve(&through).is_err());
        assert!(
            matches!(
                workspace.resolve(&through),
                Err(WorkspaceError::Escapes {
                    remedy: Remedy::Nothing,
                    ..
                })
            ),
            "a climb that leaves a link is not a climb inside the workspace"
        );
        let leaves_the_top = format!("{}x.txt", "../".repeat(64));
        for typed in [through.as_str(), leaves_the_top.as_str()] {
            let error = workspace.resolve(typed).expect_err("the climb is refused");
            assert!(
                matches!(
                    &error,
                    WorkspaceError::Escapes {
                        remedy: Remedy::Nothing,
                        ..
                    }
                ),
                "{typed}: {error:?}"
            );
            assert!(
                error
                    .describe("ref:1")
                    .contains("resolves outside the workspace"),
                "{typed}: the refusal that no opened directory cures did not say it leaves"
            );
        }
        let base = home.parent().expect("base").to_path_buf();
        let mut holding = Workspace::new(&project).expect("workspace");
        holding
            .add_directory(base.to_str().expect("utf-8"))
            .expect("the parent is opened");
        assert_eq!(holding.climbed_to("../project/x.txt"), None);
        assert!(holding.resolve("../project/x.txt").is_err());
        let _ = std::fs::remove_dir_all(base);
    }

    /// A `..` that comes back into the working directory lands inside the workspace, so the refusal
    /// says that and says to name the file relative to the root without the `..`, whether the path
    /// is typed relative or from the top of the file system, and whether or not a directory
    /// holding the root is open. It names no directory to open and no file to drop, and it does
    /// not carry the path it was given, which may be a reference's filename (LIST-2).
    ///
    /// The failure this rejects is `refuse_climb` offering `Remedy::Nothing`, which tells the
    /// planner that a file inside the workspace resolves outside it and gives it no way forward.
    #[test]
    fn a_climb_back_into_the_working_directory_is_told_to_drop_the_climb() {
        let (home, project) = home_and_project("climb-inside");
        std::fs::create_dir_all(project.join("src/a")).expect("src/a");
        std::fs::create_dir_all(project.join("src/b")).expect("src/b");
        std::fs::write(project.join("src/b/x.txt"), "text").expect("file");
        let base = home.parent().expect("base").to_path_buf();
        let absolute = format!("{}/src/a/../b/x.txt", project.display());
        let held = format!(
            "../{}/src/b/x.txt",
            project.file_name().unwrap().to_str().unwrap()
        );

        let closed = Workspace::new(&project).expect("workspace");
        let mut holding = Workspace::new(&project).expect("workspace");
        holding
            .add_directory(base.to_str().expect("utf-8"))
            .expect("the parent is opened");

        for (workspace, typed) in [
            (&closed, "src/a/../b/x.txt"),
            (&closed, absolute.as_str()),
            (&holding, "src/a/../b/x.txt"),
            (&holding, absolute.as_str()),
            (&holding, held.as_str()),
        ] {
            let error = workspace.resolve(typed).expect_err("the climb is refused");
            assert!(
                matches!(&error, WorkspaceError::Escapes { path, remedy: Remedy::InsideClimb } if path == typed),
                "{typed}: {error:?}"
            );
            for told in [
                error.describe("ref:1"),
                error.for_a_read().describe("ref:1"),
            ] {
                for said in [
                    "'..'",
                    "inside the workspace",
                    "relative to the workspace root",
                ] {
                    assert!(told.contains(said), "{typed}: {said} was not said: {told}");
                }
                for untrue in ["outside", "add-dir", "drop the file", "absolute", "run"] {
                    assert!(
                        !told.contains(untrue),
                        "{typed}: {untrue} was said of a climb inside the workspace: {told}"
                    );
                }
                assert!(!told.contains(typed) && !told.contains("src/"), "{told}");
            }
            assert_eq!(
                Remedy::InsideClimb.offered(),
                "name it relative to the workspace root, without the '..'"
            );
        }
        assert_eq!(
            closed
                .resolve("src/b/x.txt")
                .expect("the plain spelling reaches it"),
            project.join("src/b/x.txt")
        );
        let _ = std::fs::remove_dir_all(base);
    }

    /// A `..` that lands under a directory whose name is not text is refused. The directory its
    /// lossy rendering spells is open beside it, so an implementation that rendered the landing
    /// with replacement characters would report, key and open that one instead.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_climb_onto_a_name_that_is_not_text_is_not_taken_as_its_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let base = crate::testutil::scratch_dir("climb-not-text");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let base = base.canonicalize().expect("canonical base");
        let mut bytes = base.as_os_str().as_bytes().to_vec();
        bytes.extend_from_slice(b"/x-\xff");
        let real = PathBuf::from(OsStr::from_bytes(&bytes));
        assert!(real.to_str().is_none());
        let lookalike = base.join("x-\u{FFFD}");
        std::fs::create_dir_all(real.join("project")).expect("project");
        std::fs::create_dir_all(&lookalike).expect("lookalike");
        std::fs::write(real.join("x.txt"), "real").expect("file");
        std::fs::write(lookalike.join("x.txt"), "lookalike").expect("file");

        let mut workspace = Workspace::new(real.join("project")).expect("workspace");
        workspace
            .add_directory(base.to_str().expect("utf-8"))
            .expect("the base is opened");
        let lookalike_file = lookalike.join("x.txt");
        assert_eq!(
            workspace
                .resolve(lookalike_file.to_str().expect("utf-8"))
                .expect("the lookalike is reachable"),
            lookalike_file
        );

        assert_eq!(workspace.climbed_to("../x.txt"), None);
        assert_eq!(workspace.expanded("../x.txt"), "../x.txt");
        assert_ne!(
            workspace.keyed("../x.txt", false, None),
            workspace.keyed(lookalike_file.to_str().expect("utf-8"), false, None)
        );
        assert!(
            matches!(
                workspace.resolve("../x.txt"),
                Err(WorkspaceError::Escapes {
                    remedy: Remedy::Nothing,
                    ..
                })
            ),
            "a climb onto a name that is not text is not a climb inside the workspace"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A missing relative file says where it was looked for, so a path that is merely absent reads
    /// differently from one the writer meant somewhere else. It says so by the directory alone:
    /// the detail reaches the planner unchanged in a sentence about a reference, where the path is
    /// a filename the reference withholds (LIST-2).
    #[test]
    fn a_missing_relative_file_says_where_it_was_looked_for() {
        let missing = io::Error::from(io::ErrorKind::NotFound);
        let detail = io_detail(&missing, "todo.txt", Path::new("/work/project"));
        assert!(detail.contains("/work/project"), "{detail}");
        assert!(!detail.contains("todo.txt"), "{detail}");
        let absolute = io_detail(&missing, "/home/me/todo.txt", Path::new("/work/project"));
        assert!(!absolute.contains("/work/project"), "{absolute}");
    }

    /// A typed name whose last component holds a space, with nothing at it, is told it may differ
    /// in the kind of space, for an absolute path as well as a relative one, and the hint never
    /// names the file (READ-11). A name without a space, a directory part that holds one, a name
    /// that is there, and an error other than not-found get no hint. The detail of a failure
    /// (`io_detail`) never holds it, whatever the name, because a name reached through a reference
    /// is not the planner's.
    #[test]
    fn a_missing_typed_name_with_a_space_says_the_kind_of_space_may_differ() {
        let scratch = crate::testutil::scratch_dir("kind-of-space-hint");
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(scratch.join("with space")).expect("directory");
        std::fs::write(scratch.join("here today.txt"), "x").expect("file");
        let workspace = Workspace::new(&scratch).expect("workspace");
        let root = workspace.root().to_path_buf();
        let missing = io::Error::from(io::ErrorKind::NotFound);
        let io_error = |named: &str| WorkspaceError::Io {
            path: named.to_string(),
            detail: io_detail(&missing, named, &root),
        };
        let absolute = root.join("Shot 10.30.12 PM.png");
        let absolute = absolute.to_str().expect("text path");
        for named in [
            "Shot 10.30.12 PM.png",
            absolute,
            "dir/Shot\u{a0}PM.png",
            "Shot\u{202f}PM.png",
        ] {
            let error = io_error(named);
            let hint = workspace.kind_of_space_hint(&error, named, "file");
            assert!(hint.contains("another kind of space"), "{named}: {hint}");
            assert!(hint.contains("the file may be"), "{named}: {hint}");
            assert!(!hint.contains("Shot"), "{named}: {hint}");
            assert!(
                !error.describe(named).contains("kind of space"),
                "io_detail added the hint for {named}"
            );
        }
        for named in ["todo.txt", "with space/todo.txt", "here today.txt"] {
            let error = io_error(named);
            let hint = workspace.kind_of_space_hint(&error, named, "file");
            assert!(hint.is_empty(), "{named}: {hint}");
        }
        let denied = WorkspaceError::Unreadable {
            path: "Shot PM.png".to_string(),
            detail: "denied".to_string(),
        };
        assert!(
            workspace
                .kind_of_space_hint(&denied, "Shot PM.png", "file")
                .is_empty()
        );
    }

    /// [`Workspace::kind_of_space_hint`] worded for a directory, as `list_files` and `search` give
    /// it: the same hint, with `directory` in place of `file`.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory that may not exist is not a failure"
    )]
    #[test]
    fn a_missing_typed_directory_with_a_space_says_the_kind_of_space_may_differ() {
        let scratch = crate::testutil::scratch_dir("kind-of-space-hint-directory");
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch).expect("directory");
        let workspace = Workspace::new(&scratch).expect("workspace");
        let root = workspace.root().to_path_buf();
        let missing = io::Error::from(io::ErrorKind::NotFound);
        let named = "Screen Shots 2026";
        let error = WorkspaceError::Io {
            path: named.to_string(),
            detail: io_detail(&missing, named, &root),
        };
        let hint = workspace.kind_of_space_hint(&error, named, "directory");
        assert!(hint.contains("another kind of space"), "{hint}");
        assert!(hint.contains("the directory may be"), "{hint}");
    }

    /// A `~` reference whose home directory is not text is refused. The directory its lossy
    /// rendering spells exists, so an implementation that rendered the path with replacement
    /// characters would open that one instead (REFER-3).
    #[cfg(unix)]
    #[test]
    fn a_tilde_reference_under_a_home_that_is_not_text_is_not_opened_by_its_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let base = crate::testutil::scratch_dir("reference-home-not-text");
        let _ = std::fs::remove_dir_all(&base);
        let project = base.join("project");
        std::fs::create_dir_all(&project).expect("project");
        let lookalike = base.join("home-\u{FFFD}");
        std::fs::create_dir_all(lookalike.join("notes")).expect("lookalike");
        let project = project.canonicalize().expect("canonical project");

        let mut bytes = base.as_os_str().as_bytes().to_vec();
        bytes.extend_from_slice(b"/home-\xff");
        let home = PathBuf::from(OsStr::from_bytes(&bytes));
        assert!(home.to_str().is_none());

        let workspace = Workspace::new(&project)
            .expect("workspace")
            .with_home(Some(home))
            .with_references(
                &[bravebot_config::Reference {
                    alias: "notes".to_string(),
                    path: "~/notes".to_string(),
                    description: None,
                }],
                &[],
            );

        assert_eq!(workspace.references().count(), 0);
        assert!(workspace.added_directories().is_empty());
        let problems = workspace.reference_problems();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].0, "notes");
        assert!(
            matches!(&problems[0].1, ReferenceProblem::NotOpened(reason) if reason.contains("not text")),
            "{problems:?}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Writes `bytes` to a file named `left` in a fresh scratch directory called `name`, and
    /// returns its path.
    fn destination_holding(name: &str, bytes: &[u8]) -> PathBuf {
        let directory = crate::testutil::scratch_dir(name);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("scratch");
        let path = directory.join("left");
        std::fs::write(&path, bytes).expect("destination");
        path
    }

    /// A named pipe at `path`, and a reader holding it open without waiting, so that a writer's open
    /// returns at once. `None` where `mkfifo` is not installed. The reader gives a read of the
    /// pipe nothing to wait for either: an open for reading waits for a writer, and none comes.
    #[cfg(unix)]
    fn a_pipe_at(path: &Path) -> Option<std::fs::File> {
        use std::os::unix::fs::OpenOptionsExt as _;
        let made = std::process::Command::new("mkfifo").arg(path).status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("mkfifo is not installed, so a pipe is not tried");
            return None;
        }
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NONBLOCK.bits().cast_signed())
            .open(path)
            .ok()
    }

    /// A pipe where a write or a redirection is about to land has no pre-image to keep or to scan,
    /// and reading for one does not wait for a writer. Opened for reading a pipe blocks until one
    /// comes, and the writer would be this process, which opens the destination after the read.
    #[cfg(unix)]
    #[test]
    fn a_pipe_at_a_destination_has_no_pre_image_and_is_not_waited_on() {
        let root = crate::testutil::scratch_dir("pipe-pre-image");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("scratch");
        let path = root.join("out");
        let Some(_reader) = a_pipe_at(&path) else {
            return;
        };
        let (sender, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send((kept(&path, 1024), left_at(&path, 1024)));
        });

        let (before, after) = answer
            .recv_timeout(Duration::from_secs(10))
            .expect("a pre-image read waited on a pipe for a writer");

        assert_eq!(before, Before::NotKept);
        assert_eq!(after, None);
        let _ = std::fs::remove_dir_all(root);
    }

    /// The list of backups is not held while the file a write replaces is read, so the end of the
    /// turn, which takes the list, never waits on a read. A read that waits, such as one of a
    /// pipe, would otherwise keep the turn from ending.
    #[test]
    fn the_backup_list_is_not_held_while_the_replaced_file_is_read() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let root = crate::testutil::scratch_dir("bravebot-backup-list-free");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create scratch");
        std::fs::write(root.join("shared.txt"), "original trusted text").unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let authority = FileAuthority::new(trust);
        let entered = Arc::new(Mutex::new(Vec::new()));
        {
            let backups = Arc::clone(&workspace.backups);
            let entered = entered.clone();
            workspace.hold_backup_reads(move |_| {
                entered.lock().unwrap().push(backups.try_lock().is_ok());
            });
        }
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .unwrap()
        .with_file_authority(authority);

        let written = workspace.write(
            &mut policy,
            &Labelled::trusted("shared.txt".to_string()),
            &Labelled::new("replacement".to_string(), Label::trusted_public()),
        );

        assert!(written.is_ok(), "{written:?}");
        assert_eq!(
            *entered.lock().unwrap(),
            [true],
            "the backup list was held while the file was read, or the file was not read"
        );
        assert_eq!(workspace.take_backups().len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A write over a pipe returns, keeps nothing of what the pipe held, and leaves the
    /// file-authority boundary free for the next capture. The reader the test holds is what lets
    /// the write itself open the pipe, so a wait that is left can only be the pre-image's.
    #[cfg(unix)]
    #[test]
    fn a_write_over_a_pipe_keeps_no_backup_and_leaves_the_boundary_free() {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
        let root = crate::testutil::scratch_dir("bravebot-write-over-pipe");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create scratch");
        let Some(_reader) = a_pipe_at(&root.join("out")) else {
            return;
        };
        let workspace = Workspace::new(&root).unwrap();
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let authority = FileAuthority::new(trust);
        let (sender, answer) = std::sync::mpsc::channel();
        {
            let (workspace, authority) = (workspace.clone(), authority.clone());
            std::thread::spawn(move || {
                let mut sink = RecordingSink::new();
                let mut routing = Routing::new();
                routing.insert_trusted("task", "write");
                let mut policy = Policy::begin(
                    routing,
                    ReleasePlan::new(),
                    CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
                    &mut sink,
                )
                .unwrap()
                .with_file_authority(authority);
                let written = workspace.write(
                    &mut policy,
                    &Labelled::trusted("out".to_string()),
                    &Labelled::new("replacement".to_string(), Label::trusted_public()),
                );
                let _ = sender.send(written.is_ok());
            });
        }

        let written = answer
            .recv_timeout(Duration::from_secs(10))
            .expect("a write over a pipe waited for a writer to read what it replaced");

        assert!(written, "the write over the pipe failed");
        let backups = workspace.take_backups();
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].was, Before::NotKept);
        let (entered, can_enter) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            drop(authority.capture());
            let _ = entered.send(());
        });
        assert!(
            can_enter.recv_timeout(Duration::from_secs(10)).is_ok(),
            "the boundary was still held after the write returned"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// CRED-11: a destination the line removed or never created has nothing to scan, and the scan
    /// reports that as no text rather than as an empty file.
    #[test]
    fn a_destination_that_is_not_there_has_no_text_to_scan() {
        let directory = crate::testutil::scratch_dir("left-at-missing");
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("scratch");

        assert_eq!(left_at(&directory.join("never-created"), 16), None);
    }

    /// CRED-11: a destination exactly as large as the budget is scanned, so a credential in a file
    /// of that size is found.
    #[test]
    fn a_destination_exactly_the_size_of_the_budget_is_read_in_full() {
        let path = destination_holding("left-at-exact", b"0123456789abcdef");

        assert_eq!(left_at(&path, 16).as_deref(), Some("0123456789abcdef"));
    }

    /// CRED-11: a destination one byte past the budget is passed over rather than truncated, so
    /// the scan never judges half a file.
    #[test]
    fn a_destination_one_byte_past_the_budget_is_not_read() {
        let path = destination_holding("left-at-over", b"0123456789abcdefg");

        assert_eq!(left_at(&path, 16), None);
    }

    /// CRED-11: a file that is text with a byte that is not UTF-8 after a credential is still
    /// scanned, with the bad byte replaced and the credential intact.
    #[test]
    fn a_destination_with_a_byte_that_is_not_text_is_decoded_with_the_rest_kept() {
        // The documented AWS example key, split so the source holds no whole key.
        let declared = format!("AWS_ACCESS_KEY_ID={}{}\n", "AKIA", "IOSFODNN7EXAMPLE");
        let mut held = declared.clone().into_bytes();
        held.push(0xff);
        let path = destination_holding("left-at-lossy", &held);

        assert_eq!(left_at(&path, 1024), Some(format!("{declared}\u{FFFD}")));
    }

    /// The remedy a redirection refused for leaving the workspace carries.
    fn destination_remedy(workspace: &Workspace, path: &Path) -> Remedy {
        match workspace.confines_writing(path) {
            Err(WorkspaceError::Escapes { remedy, .. }) => remedy,
            other => panic!("{} was not refused for leaving: {other:?}", path.display()),
        }
    }

    /// TRUST-10, CMDLINE-5: a redirection outside every opened directory is refused with the
    /// remedy the file tools give an absolute path, chosen from where it lands.
    ///
    /// The regression it rejects: `confines_as` refusing every destination with
    /// [`Remedy::Nothing`], so the planner is never told the directory can be opened.
    #[test]
    fn a_redirection_outside_is_offered_the_directory_the_file_tools_offer() {
        let (home, project) = home_and_project("redirect-remedy-open");
        let beside = home.parent().expect("base").join("beside");
        std::fs::create_dir_all(&beside).expect("beside");
        let workspace = Workspace::new(&project).expect("workspace");

        assert_eq!(
            destination_remedy(&workspace, &beside.join("notes.txt")),
            Remedy::Open
        );
        assert_eq!(
            destination_remedy(&workspace, &project.join("../beside/new.txt")),
            Remedy::Open,
            "a climb into a directory that is not open is offered it, as TRUST-10 says"
        );
        assert_eq!(destination_remedy(&workspace, &beside), Remedy::OpenItself);
        assert!(
            workspace
                .confines_writing(&beside.join("notes.txt"))
                .expect_err("refused")
                .describe("x")
                .contains("/add-dir"),
            "the refusal does not name /add-dir"
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// TRUST-10, CHECKOUT-7: a destination whose directory holds the working directory says what
    /// opening it costs.
    ///
    /// The regression it rejects: the plain remedy for a directory that holds the root.
    #[test]
    fn a_redirection_into_a_directory_holding_the_root_says_it_ends_checkouts() {
        let (home, project) = home_and_project("redirect-remedy-checkouts");
        let base = home.parent().expect("base").to_path_buf();
        let workspace = Workspace::new(&project).expect("workspace");

        assert_eq!(
            destination_remedy(&workspace, &base.join("notes.txt")),
            Remedy::OpenEndsCheckouts
        );
        assert_eq!(
            destination_remedy(&workspace, &base),
            Remedy::OpenItselfEndsCheckouts
        );
        let _ = std::fs::remove_dir_all(base);
    }

    /// TRUST-10, SANDBOX-18: a destination in a credential location is offered no directory, and
    /// one naming the location itself is told the same reason, kept apart so it is never offered
    /// a drop.
    ///
    /// The regression it rejects: `/add-dir` named for a directory it refuses to open, and the
    /// location itself given the bare nothing remedy, which names no reason.
    #[test]
    fn a_redirection_into_a_credential_location_is_offered_no_directory() {
        let (home, project) = home_and_project("redirect-remedy-credential");
        std::fs::create_dir_all(home.join(".ssh")).expect("ssh");
        let workspace = Workspace::new(&project)
            .expect("workspace")
            .with_home(Some(home.clone()));

        assert_eq!(
            destination_remedy(&workspace, &home.join(".ssh/config")),
            Remedy::Credential
        );
        assert_eq!(
            destination_remedy(&workspace, &home.join(".ssh")),
            Remedy::CredentialItself
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// TRUST-10: a refusal opening a directory cannot fix offers nothing: a link that carries the
    /// destination out, and the stores.
    ///
    /// The regression it rejects: the remedy chosen from where a link leads, which names a
    /// directory the line's path is not written in, and the stores offered as a directory to open.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_redirection_a_link_carries_out_or_into_the_stores_is_offered_nothing() {
        let (home, project) = home_and_project("redirect-remedy-nothing");
        let beside = home.parent().expect("base").join("beside");
        std::fs::create_dir_all(&beside).expect("beside");
        std::os::unix::fs::symlink(&beside, project.join("out")).expect("link");
        let state = home.join(".bravebot");
        std::fs::create_dir_all(state.join("facts")).expect("facts");
        std::fs::create_dir_all(state.join("sessions")).expect("sessions");
        let mut workspace = Workspace::new(&project)
            .expect("workspace")
            .with_state(&state);
        workspace
            .add_directory(home.to_str().expect("utf-8"))
            .expect("home opened");

        assert_eq!(
            destination_remedy(&workspace, &project.join("out/notes.txt")),
            Remedy::Nothing
        );
        // The stores offer no directory either, worded as RECALL-8 describes them rather than
        // as a plain escape.
        assert_eq!(
            destination_remedy(&workspace, &state.join("facts/x.md")),
            Remedy::StateDirectory
        );
        // The session records get their own remedy, so this still fails once
        // state_directory_remedy stops telling them apart from facts and rules.
        assert_eq!(
            destination_remedy(&workspace, &state.join("sessions/s.json")),
            Remedy::StateDirectorySessions
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// TRUST-10: a redirection whose path climbs above the top of the file system offers nothing.
    /// The kernel reads the extra `..` as `/`, so no directory the path is written in can be
    /// opened to reach it.
    ///
    /// The regression it rejects: the remedy chosen from where the path lands, which names the top
    /// of the file system as a directory to open.
    #[test]
    fn a_redirection_climbing_above_the_top_of_the_file_system_is_offered_nothing() {
        let (home, project) = home_and_project("redirect-remedy-off-the-top");
        let workspace = Workspace::new(&project).expect("workspace");
        let climbs = "../".repeat(project.components().count() + 2);

        assert_eq!(
            destination_remedy(&workspace, &project.join(format!("{climbs}notes.txt"))),
            Remedy::Nothing
        );
        assert_eq!(
            destination_remedy(&workspace, Path::new("/../../notes.txt")),
            Remedy::Nothing
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// TRUST-10: a redirection whose destination is a name that is not UTF-8 offers nothing, since
    /// a sentence naming its directory would name a different one. Unix only: Windows names are
    /// UTF-16 and macOS refuses such a name on APFS, so the directory is not made there.
    ///
    /// The lookalike `beside-\u{FFFD}`, which is valid UTF-8, is offered the directory to open as
    /// any other name outside is.
    ///
    /// The regression it rejects: `/add-dir` offered with a lossy spelling of the directory, and
    /// a check on the lossy spelling that also refuses the lookalike.
    #[cfg(unix)]
    #[test]
    fn a_redirection_onto_a_name_that_is_not_utf8_is_offered_nothing() {
        use std::os::unix::ffi::OsStrExt;
        let (home, project) = home_and_project("redirect-remedy-not-utf8");
        let workspace = Workspace::new(&project).expect("workspace");
        let beside = home
            .parent()
            .expect("base")
            .join(std::ffi::OsStr::from_bytes(b"beside-\xff"));
        let destination = beside.join("notes.txt");
        if std::fs::create_dir_all(&beside).is_ok() {
            assert_eq!(
                destination_remedy(&workspace, &destination),
                Remedy::Nothing
            );
        }
        assert_eq!(
            destination_remedy(&workspace, &destination),
            Remedy::Nothing,
            "a name nothing is at yet"
        );
        let lookalike = home.parent().expect("base").join("beside-\u{FFFD}");
        std::fs::create_dir_all(&lookalike).expect("lookalike");
        assert_eq!(
            destination_remedy(&workspace, &lookalike.join("notes.txt")),
            Remedy::Open,
            "the valid UTF-8 lookalike"
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// CMDLINE-5, TRUST-10: the destination a redirection was refused for is let through once the
    /// directory its remedy names is opened, spelled from the top of the file system and with a
    /// `..` out of the root.
    ///
    /// The regression it rejects: a remedy naming `/add-dir` for a destination that opening the
    /// directory does not let through.
    #[test]
    fn a_refused_redirection_is_let_through_once_the_directory_it_names_is_opened() {
        let (home, project) = home_and_project("redirect-remedy-then-opened");
        let beside = home.parent().expect("base").join("beside");
        std::fs::create_dir_all(&beside).expect("beside");
        let mut workspace = Workspace::new(&project).expect("workspace");
        let absolute = beside.join("notes.txt");
        let climbing = project.join("../beside/notes.txt");

        assert_eq!(destination_remedy(&workspace, &absolute), Remedy::Open);
        assert_eq!(destination_remedy(&workspace, &climbing), Remedy::Open);
        workspace
            .add_directory(beside.to_str().expect("utf-8"))
            .expect("beside opened");
        assert!(
            workspace.confines_writing(&absolute).is_ok(),
            "the absolute destination is still refused after its directory was opened"
        );
        assert!(
            workspace.confines_writing(&climbing).is_ok(),
            "the climbing destination is still refused after its directory was opened"
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// PERM-16: where `readsStayInWorkspace` holds, a redirection outside is told so and offered
    /// no directory.
    ///
    /// The regression it rejects: `/add-dir` named where opening a directory counts for nothing.
    #[test]
    fn a_redirection_outside_where_reads_stay_inside_is_offered_no_directory() {
        let (home, project) = home_and_project("redirect-remedy-kept");
        let beside = home.parent().expect("base").join("beside");
        std::fs::create_dir_all(&beside).expect("beside");
        let workspace = Workspace::new(&project)
            .expect("workspace")
            .with_reads_kept_inside(true);

        assert_eq!(
            destination_remedy(&workspace, &beside.join("notes.txt")),
            Remedy::Kept
        );
        let _ = std::fs::remove_dir_all(home.parent().expect("base"));
    }

    /// TRUST-10: on Windows, asking the file system about a network path connects to the host it
    /// names, so a file tool refuses one from its text before it asks anything. Every spelling
    /// of one is refused on every host, including one with a `..` after the share.
    ///
    /// The regression it rejects: a name that is refused after `symlink_metadata` or `canonicalize`
    /// has been called on it. On a host that reads `\\host\share\x` as one file name, such a name
    /// resolves under the root, so the test fails there unless the text is judged first.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_network_path_is_refused_by_resolve_from_its_text() {
        let (home, project) = home_and_project("resolve-network-path");
        let workspace = Workspace::new(&project)
            .expect("workspace")
            .with_home(Some(home.clone()));
        for named in [
            r"\\host\share\x",
            "//host/share/x",
            r"\/host\share",
            r"\\host\share\..\x",
            r"\\?\UNC\host\share\x",
            r"\\.\pipe\x",
            r"\??\UNC\host\share\x",
        ] {
            assert!(
                matches!(
                    workspace.resolve(named),
                    Err(WorkspaceError::Escapes {
                        remedy: Remedy::Nothing,
                        ..
                    })
                ),
                "'{named}' was not refused as a path that leaves the workspace: {:?}",
                workspace.resolve(named)
            );
        }
    }

    /// TRUST-10: the verbatim form of a drive, and a name that holds two separators after a name,
    /// are not network paths, so a directory on this machine is still reached by them.
    ///
    /// The regression it rejects: a refusal of every name with a `\\` or a `\\?\` in it, which
    /// would end the use of a drive path the platform spells that way.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_name_that_is_not_a_network_path_is_still_resolved() {
        let (_, project) = home_and_project("resolve-not-network-path");
        let workspace = Workspace::new(&project).expect("workspace");
        for named in [r"\\?\C:\work\x", r"a\\b", "work//repo", r"x\\y"] {
            assert!(
                workspace.resolve(named).is_ok(),
                "'{named}' was refused: {:?}",
                workspace.resolve(named)
            );
        }
    }

    /// TRUST-10: where a path lands is not asked of the file system for a network path, so
    /// `destination` names none, whether or not a prefix of the path exists on this host.
    ///
    /// The regression it rejects: `destination` walking up from the name to the deepest entry that
    /// exists, which is a `symlink_metadata` call on the name itself. On a Unix host `//host/share/x`
    /// walks up to `/` and lands on `/host/share/x`, so the test fails there unless the text is
    /// judged first. It reaches `confines`, `paths_reached` and the redirection of a `run` as well.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn where_a_network_path_lands_is_not_asked_of_the_file_system() {
        for named in [
            "//host/share/x",
            r"\\host\share\x",
            r"\\?\UNC\host\share\x",
            r"\??\UNC\host\share\x",
        ] {
            assert_eq!(destination(Path::new(named)), None, "{named}");
        }
        let (_, project) = home_and_project("destination-network-path");
        let workspace = Workspace::new(&project).expect("workspace");
        assert!(
            matches!(
                workspace.confines(Path::new("//host/share/x")),
                Err(WorkspaceError::Escapes { .. })
            ),
            "a destination on a network path was confined"
        );
        assert!(
            workspace
                .paths_reached(Path::new("//host/share/x"))
                .is_empty(),
            "a network path was given another name by asking the file system"
        );
    }

    /// TRUST-10: a network path with a `..` after the share is not climbed, so the file system is
    /// not asked about the share it names, and `expanded`, `climbed_to` and `paths_reached` leave
    /// it unresolved.
    ///
    /// The regression it rejects: the check living in `resolve` alone. `//host/share/../x` is
    /// taken out as `/host/x` on a Unix host by any of these callers unless `climbed` judges the
    /// text first, and on Windows the same walk calls `symlink_metadata` on the share.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_network_path_with_a_parent_is_not_climbed() {
        let (_, project) = home_and_project("climb-network-path");
        let workspace = Workspace::new(&project).expect("workspace");
        for named in [
            r"\\host\share\..\x",
            "//host/share/../x",
            r"\/host\share\..\x",
        ] {
            assert_eq!(workspace.expanded(named), named, "expanded '{named}'");
            assert_eq!(workspace.climbed_to(named), None, "climbed_to '{named}'");
            assert!(
                workspace.paths_reached(Path::new(named)).is_empty(),
                "paths_reached '{named}': {:?}",
                workspace.paths_reached(Path::new(named))
            );
        }
    }

    /// A project holding `sub/f.txt`, a directory outside holding a file of the same name, and a
    /// workspace whose hook replaces `sub` with a link to the outside directory once a read has
    /// resolved `sub/f.txt` and before it opens it.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn read_with_sub_swapped(name: &str) -> (PathBuf, Workspace) {
        let scratch = crate::testutil::scratch_dir(name);
        std::fs::remove_dir_all(&scratch).ok();
        let (project, outside) = (scratch.join("project"), scratch.join("outside"));
        std::fs::create_dir_all(project.join("sub")).expect("project");
        std::fs::create_dir_all(&outside).expect("outside");
        std::fs::write(project.join("sub").join("f.txt"), "inside\n").expect("inside");
        std::fs::write(
            outside.join("f.txt"),
            "outside secret, longer than inside\n",
        )
        .expect("outside file");
        let workspace = Workspace::new(&project).expect("workspace");
        let sub = project.join("sub");
        workspace.hold_descents(move |named| {
            if named == "sub/f.txt" && !sub.is_symlink() {
                std::fs::remove_dir_all(&sub).expect("remove sub");
                std::os::unix::fs::symlink(&outside, &sub).expect("link sub");
            }
        });
        (scratch, workspace)
    }

    /// TRUST-10: a directory on the way to a file that is replaced by a link to a directory
    /// outside after `read_file`'s resolve and before its open is not read through. The regression
    /// it rejects: a page read by the resolved path, which follows the link and hands back the
    /// outside file's bytes.
    #[cfg(unix)]
    #[test]
    fn a_read_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve() {
        let (scratch, workspace) = read_with_sub_swapped("read-swapped-page");
        let read = workspace.page_decoded("sub/f.txt");
        assert!(
            read.is_err(),
            "the read answered through a directory swapped for a link"
        );
        std::fs::remove_dir_all(scratch).ok();
    }

    /// TRUST-10: the survey of a quarantined file and the peek shown to a reviewer open the file
    /// the way a read does, so a directory on the way swapped for a link after the resolve is not
    /// followed. The regression it rejects: either one opened by the resolved path.
    #[cfg(unix)]
    #[test]
    fn a_survey_and_a_peek_do_not_follow_a_directory_swapped_for_a_link_after_the_resolve() {
        let (scratch, workspace) = read_with_sub_swapped("read-swapped-survey");
        let surveyed = workspace.survey("sub/f.txt");
        assert!(
            surveyed.is_err(),
            "the survey measured the file outside: {surveyed:?}"
        );
        std::fs::remove_dir_all(scratch).ok();

        let (scratch, workspace) = read_with_sub_swapped("read-swapped-peek");
        let peeked = workspace.peek_for_review("sub/f.txt");
        assert_eq!(peeked, None, "the peek read the file outside");
        std::fs::remove_dir_all(scratch).ok();
    }

    /// A policy that may read and that vouches for every path in `workspace`.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn reading_policy<'a>(
        workspace: &Workspace,
        sink: &'a mut bravebot_core::RecordingSink,
    ) -> Policy<'a, bravebot_core::RecordingSink> {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, ReleasePlan, Routing, TrustStore};
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let mut routing = Routing::new();
        routing.insert_trusted("task", "read beside a swap");
        Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead]),
            sink,
        )
        .expect("policy")
        .with_file_authority(FileAuthority::new(trust))
    }

    /// TRUST-10: `read` of a workspace file, which goes through `read_text_measured`, does not
    /// follow a directory on the way that is replaced by a link to a directory outside after the
    /// resolve. The regression it rejects: the file opened by the resolved path, which follows the
    /// link and answers the outside file's text.
    #[cfg(unix)]
    #[test]
    fn a_labelled_read_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve() {
        let (scratch, workspace) = read_with_sub_swapped("read-swapped-labelled");
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = reading_policy(&workspace, &mut sink);
        let read = workspace.read(&mut policy, &Labelled::trusted("sub/f.txt".to_string()));
        assert!(
            read.is_err(),
            "the read answered through a directory swapped for a link"
        );
        assert!(workspace.root().join("sub").is_symlink(), "never swapped");
        std::fs::remove_dir_all(scratch).ok();
    }

    /// TRUST-10, IMAGEGEN-12: a reference image does not follow a directory on the way that is
    /// replaced by a link to a directory outside after the resolve. The regression it rejects: the
    /// image opened by the resolved path, which follows the link and hands the outside file's bytes
    /// on to be sent.
    #[cfg(unix)]
    #[test]
    fn a_reference_image_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve() {
        let (scratch, workspace) = read_with_sub_swapped("read-swapped-reference");
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = reading_policy(&workspace, &mut sink);
        let read = workspace.read_reference_image(
            &mut policy,
            &Labelled::trusted("sub/f.txt".to_string()),
            1024,
        );
        assert!(
            read.is_err(),
            "the reference image was read through a directory swapped for a link"
        );
        assert!(workspace.root().join("sub").is_symlink(), "never swapped");
        std::fs::remove_dir_all(scratch).ok();
    }

    /// TRUST-10: a put back whose directory on the way is replaced by a link to a directory outside
    /// after the confinement neither writes nor removes through the link. The regression it
    /// rejects: a write or a removal by the path the confinement was asked about, which follows the
    /// link and changes the outside file.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_put_back_does_not_write_or_remove_through_a_directory_swapped_for_a_link() {
        for (name, was) in [
            (
                "put-back-swapped-write",
                Before::Bytes(b"put back\n".to_vec()),
            ),
            ("put-back-swapped-remove", Before::Nothing),
        ] {
            let (scratch, workspace) = read_with_sub_swapped(name);
            let path = workspace.root().join("sub").join("f.txt");
            let put = workspace.put_back_asked(&path, &was, None);
            assert!(workspace.root().join("sub").is_symlink(), "never swapped");
            let outside = std::fs::read(scratch.join("outside").join("f.txt"));
            assert_eq!(
                outside.as_deref().ok(),
                Some(&b"outside secret, longer than inside\n"[..]),
                "{name}: the put back changed the file outside: {put:?}"
            );
            assert!(put.is_err(), "{name}: the put back answered {put:?}");
            std::fs::remove_dir_all(scratch).ok();
        }

        // Nothing swapped: the put back writes and removes where it was asked to.
        let scratch = crate::testutil::scratch_dir("put-back-unswapped");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(scratch.join("sub")).expect("project");
        let workspace = Workspace::new(&scratch).expect("workspace");
        let path = workspace.root().join("sub").join("f.txt");
        workspace
            .put_back_asked(&path, &Before::Bytes(b"put back\n".to_vec()), None)
            .expect("written");
        assert_eq!(std::fs::read(&path).expect("read"), b"put back\n");
        workspace
            .put_back_asked(&path, &Before::Nothing, None)
            .expect("removed");
        assert!(!path.exists());
        workspace
            .put_back_asked(&path, &Before::Nothing, None)
            .expect("already gone counts as removed");
        std::fs::remove_dir_all(scratch).ok();
    }

    /// TRUST-10: the read a rewind makes of what a path holds now, to compare with what it kept,
    /// does not follow a directory on the way that is replaced by a link to a directory outside
    /// after the confinement. The regression it rejects: the file opened by the path the
    /// confinement was asked about, which follows the link and answers the outside file's bytes.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_read_back_does_not_follow_a_directory_swapped_for_a_link_after_the_confinement() {
        let (scratch, workspace) = read_with_sub_swapped("read-back-swapped");
        let path = workspace.root().join("sub").join("f.txt");
        let read = workspace.read_back(&path);
        assert!(workspace.root().join("sub").is_symlink(), "never swapped");
        assert!(
            read.is_err(),
            "the read back answered through a directory swapped for a link: {read:?}"
        );
        std::fs::remove_dir_all(scratch).ok();

        // Nothing swapped: the read back answers what the file holds.
        let scratch = crate::testutil::scratch_dir("read-back-unswapped");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(scratch.join("sub")).expect("project");
        std::fs::write(scratch.join("sub").join("f.txt"), b"inside\n").expect("file");
        let workspace = Workspace::new(&scratch).expect("workspace");
        let path = workspace.root().join("sub").join("f.txt");
        assert_eq!(workspace.read_back(&path).expect("read"), b"inside\n");
        std::fs::remove_dir_all(scratch).ok();
    }

    /// A project holding `sub/<file>` and a directory outside holding a file of the same name,
    /// with `inside` and `outside` as their bytes, and a workspace whose hook replaces `sub` with a
    /// link to the outside directory the first time `sub/<file>` is named on the way to an open.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn sub_swapped(name: &str, file: &str, inside: &str, outside: &str) -> (PathBuf, Workspace) {
        let scratch = crate::testutil::scratch_dir(name);
        std::fs::remove_dir_all(&scratch).ok();
        let (project, elsewhere) = (scratch.join("project"), scratch.join("outside"));
        std::fs::create_dir_all(project.join("sub")).expect("project");
        std::fs::create_dir_all(&elsewhere).expect("outside");
        std::fs::write(project.join("sub").join(file), inside).expect("inside");
        std::fs::write(elsewhere.join(file), outside).expect("outside file");
        let workspace = Workspace::new(&project).expect("workspace");
        let sub = project.join("sub");
        let named = format!("sub/{file}");
        workspace.hold_descents(move |at| {
            if at == named && !sub.is_symlink() {
                std::fs::remove_dir_all(&sub).expect("remove sub");
                std::os::unix::fs::symlink(&elsewhere, &sub).expect("link sub");
            }
        });
        (scratch, workspace)
    }

    /// A policy that may read and write and that vouches for every path in `workspace`.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn writing_policy<'a>(
        workspace: &Workspace,
        sink: &'a mut bravebot_core::RecordingSink,
    ) -> Policy<'a, bravebot_core::RecordingSink> {
        use bravebot_core::file_authority::FileAuthority;
        use bravebot_core::{CapabilitySet, ReleasePlan, Routing, TrustStore};
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write beside a swap");
        Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            sink,
        )
        .expect("policy")
        .with_file_authority(FileAuthority::new(trust))
    }

    /// TRUST-10: the `write_file` tool's write, whose directory on the way is replaced by a link
    /// to a directory outside after the resolve, does not write through the link. The regression it
    /// rejects: the bytes written by the resolved path, which follows the link and overwrites the
    /// outside file.
    #[cfg(unix)]
    #[test]
    fn a_write_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve() {
        let (scratch, workspace) = sub_swapped("write-swapped", "f.txt", "inside\n", "outside\n");
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = writing_policy(&workspace, &mut sink);
        let written = workspace.write_after_gates(
            &mut policy,
            "sub/f.txt".to_string(),
            &Labelled::trusted("written\n".to_string()),
            None,
        );
        assert!(workspace.root().join("sub").is_symlink(), "never swapped");
        assert_eq!(
            std::fs::read_to_string(scratch.join("outside").join("f.txt")).ok(),
            Some("outside\n".to_string()),
            "the write changed the file outside: {written:?}"
        );
        assert!(written.is_err(), "the write answered {written:?}");
        std::fs::remove_dir_all(scratch).ok();
    }

    /// TRUST-10: a write whose body arrives in pieces, staged beside the destination and renamed
    /// into place as `write_streamed_endorsed` does, does not make, fill or rename a file through a
    /// directory on the way replaced by a link to a directory outside after the resolve. The
    /// regression it rejects: the staged file made by path, which follows the link, and the rename
    /// by path, which puts it over the outside file.
    #[cfg(unix)]
    #[test]
    fn a_streamed_write_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve() {
        use std::io::Write as _;
        let (scratch, workspace) =
            sub_swapped("streamed-swapped", "f.txt", "inside\n", "outside\n");
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = writing_policy(&workspace, &mut sink);
        let written = workspace.write_released(
            &mut policy,
            "sub/f.txt".to_string(),
            bravebot_core::label::Label::trusted_public(),
            None,
            false,
            |resolved, _, _| {
                let parent = resolved.parent().unwrap_or_else(|| Path::new("."));
                let mut staged = Staged::create_in(parent, false)?;
                staged.file().write_all(b"streamed\n")?;
                staged.keep_as(resolved)
            },
        );
        assert!(workspace.root().join("sub").is_symlink(), "never swapped");
        let outside = scratch.join("outside");
        assert_eq!(
            std::fs::read_to_string(outside.join("f.txt")).ok(),
            Some("outside\n".to_string()),
            "the streamed write changed the file outside: {written:?}"
        );
        let left = std::fs::read_dir(&outside).map_or(0, Iterator::count);
        assert_eq!(left, 1, "the streamed write left a file outside");
        assert!(written.is_err(), "the streamed write answered {written:?}");
        std::fs::remove_dir_all(scratch).ok();
    }

    /// TRUST-10, READ-5: an attachment whose directory on the way is replaced by a link to a
    /// directory outside after the resolve is not read through the link. The regression it
    /// rejects: the length and the bytes read by the resolved path, which follow the link and carry
    /// the outside file's bytes.
    #[cfg(unix)]
    #[test]
    fn an_attachment_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve() {
        let (scratch, workspace) = sub_swapped(
            "attachment-swapped",
            "f.pdf",
            "inside\n",
            "outside secret\n",
        );
        let read = workspace.attachment_text("sub/f.pdf", bravebot_core::vetting::PDF);
        assert!(workspace.root().join("sub").is_symlink(), "never swapped");
        assert!(
            read.is_err(),
            "the attachment was read through a directory swapped for a link: {read:?}"
        );
        std::fs::remove_dir_all(scratch).ok();
    }

    /// TRUST-10, MAP-1: a file the repository map walked, whose directory is replaced by a link to
    /// a directory outside before the file is opened, contributes nothing from outside. The
    /// regression it rejects: the size and the text read by path, which follow the link and put the
    /// outside file's declarations in the map.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_repo_map_does_not_follow_a_directory_swapped_for_a_link_after_the_walk() {
        let (scratch, workspace) = sub_swapped(
            "repo-map-swapped",
            "f.rs",
            "pub fn inside_only() {}\n",
            "pub fn outside_secret() {}\n",
        );
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = reading_policy(&workspace, &mut sink);
        let map = workspace
            .repo_map(&mut policy, &Labelled::trusted(".".to_string()), 10_000)
            .expect("map");
        assert!(workspace.root().join("sub").is_symlink(), "never swapped");
        let proof = policy.authorise_content_release("test", "map");
        let body = map.declassify(&proof).body;
        assert!(
            !body.contains("outside_secret"),
            "the map read the file outside: {body}"
        );
        std::fs::remove_dir_all(scratch).ok();
    }

    /// TRUST-10, SEARCH-13: a file the search walked, whose directory is replaced by a link to a
    /// directory outside before the file is opened, contributes no match from outside. The
    /// regression it rejects: the file read by path, which follows the link and returns the
    /// outside file's matching line.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_search_does_not_follow_a_directory_swapped_for_a_link_after_the_walk() {
        let (scratch, workspace) = sub_swapped(
            "search-swapped",
            "f.txt",
            "inside only\n",
            "outside secret\n",
        );
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = reading_policy(&workspace, &mut sink);
        let needles = [Labelled::trusted("secret".to_string())];
        let found = workspace
            .grep(
                &mut policy,
                &needles,
                &Labelled::trusted(".".to_string()),
                None,
                true,
                1,
            )
            .expect("search");
        assert!(workspace.root().join("sub").is_symlink(), "never swapped");
        let proof = policy.authorise_display_release("test inspects the search");
        let matches = found.declassify(&proof).matches;
        assert!(
            matches.iter().all(|found| !found.text.contains("secret")),
            "the search read the file outside: {:?}",
            matches.iter().map(|found| &found.text).collect::<Vec<_>>()
        );
        std::fs::remove_dir_all(scratch).ok();
    }

    /// A project holding `sub/inside.txt` and `fenced/deep/inside.txt`, and a directory outside it
    /// holding `outside-secret.txt` and `deep.log`, for the swaps below. Returns the scratch
    /// directory, the project and the outside directory.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn project_and_outside(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let scratch = crate::testutil::scratch_dir(name);
        std::fs::remove_dir_all(&scratch).ok();
        let (project, outside) = (scratch.join("project"), scratch.join("outside"));
        std::fs::create_dir_all(project.join("sub")).expect("sub");
        std::fs::create_dir_all(project.join("fenced/deep")).expect("fenced");
        std::fs::create_dir_all(&outside).expect("outside");
        std::fs::write(project.join("sub/inside.txt"), "inside\n").expect("inside");
        std::fs::write(project.join("fenced/deep/inside.txt"), "inside\n").expect("fenced");
        std::fs::write(outside.join("outside-secret.txt"), "secret\n").expect("secret");
        std::fs::write(outside.join("deep.log"), "secret\n").expect("log");
        (scratch, project, outside)
    }

    /// LIST-6: the directory a listing is asked for, replaced by a link to a directory outside
    /// after the resolve and before the walk opens it, is not listed through the link. The
    /// regression it rejects: the root opened by following a link, which lists the outside
    /// directory under the inside one's name.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_listing_does_not_follow_its_root_swapped_for_a_link_after_the_resolve() {
        let (scratch, project, outside) = project_and_outside("list-root-swapped");
        let workspace = Workspace::new(&project).expect("workspace");
        let sub = project.join("sub");
        workspace.hold_descents(move |named| {
            if named == "sub" && !sub.is_symlink() {
                std::fs::remove_dir_all(&sub).expect("remove sub");
                std::os::unix::fs::symlink(&outside, &sub).expect("link sub");
            }
        });
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = reading_policy(&workspace, &mut sink);
        let listed = workspace.list(
            &mut policy,
            &Labelled::trusted("sub".to_string()),
            None,
            None,
        );
        assert!(workspace.root().join("sub").is_symlink(), "never swapped");
        let named = listed.map_or_else(
            |_| Vec::new(),
            |listing| {
                let proof = policy.authorise_content_release("test", "paths");
                listing.declassify(&proof).files
            },
        );
        assert!(
            named.iter().all(|file| !file.contains("outside")),
            "the listing named a file outside through its root: {named:?}"
        );
        std::fs::remove_dir_all(scratch).ok();
    }

    /// LIST-6, SEARCH-9: a directory beneath one a rule fences, replaced by a link to a directory
    /// outside while the search checks whether the pattern selects anything there, is not entered.
    /// The outside directory holds a file the pattern selects and the inside one does not, so the
    /// answer is that the rule withheld nothing. The regression it rejects: the check descending
    /// by path, which follows the link and reports a withheld file, so a pattern that selects
    /// nothing in the tree is told to the planner as a rule's doing.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_check_beneath_a_fenced_directory_does_not_follow_a_directory_swapped_for_a_link() {
        let (scratch, project, outside) = project_and_outside("fenced-swapped");
        let workspace = Workspace::new(&project).expect("workspace");
        let deep = project.join("fenced/deep");
        workspace.hold_descents(move |named| {
            if named == "fenced/deep" && !deep.is_symlink() {
                std::fs::remove_dir_all(&deep).expect("remove deep");
                std::os::unix::fs::symlink(&outside, &deep).expect("link deep");
            }
        });
        let mut sink = bravebot_core::RecordingSink::new();
        let mut policy = denying_reads(&mut sink, "fenced/**");
        let needles = [Labelled::trusted("secret".to_string())];
        let found = workspace
            .grep(
                &mut policy,
                &needles,
                &Labelled::trusted(".".to_string()),
                Some(&Labelled::trusted("**/*.log".to_string())),
                true,
                1,
            )
            .expect("search");
        assert!(
            workspace.root().join("fenced/deep").is_symlink(),
            "never swapped"
        );
        let proof = policy.authorise_content_release("test", "matches");
        let found = found.declassify(&proof);
        assert!(
            !found.withheld,
            "the check followed a link out of the fenced directory"
        );
        assert!(found.matches.is_empty(), "{:?}", found.matches);
        std::fs::remove_dir_all(scratch).ok();
    }

    /// LIST-6: a walk reads its directories by path where the system cannot anchor it, and a
    /// listing says so as a fact apart from the unreadable-directory flag; where it can, it says
    /// nothing. The regressions it rejects: the fact set on a system that anchors, which makes
    /// every listing read as unchecked, and the fact folded into `unreadable`, which says a
    /// directory could not be opened where every one did.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_listing_says_when_its_walk_is_not_anchored_and_only_then() {
        let scratch = crate::testutil::scratch_dir("list-unanchored");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(scratch.join("sub")).expect("sub");
        std::fs::write(scratch.join("sub/a.txt"), "a\n").expect("a");
        let workspace = Workspace::new(&scratch).expect("workspace");
        let list = |workspace: &Workspace| {
            let mut sink = bravebot_core::RecordingSink::new();
            let mut trust = bravebot_core::TrustStore::new(workspace.root());
            trust.trust(".");
            let mut routing = bravebot_core::Routing::new();
            routing.insert_trusted("task", "list");
            let mut policy = Policy::begin(
                routing,
                bravebot_core::ReleasePlan::new(),
                bravebot_core::CapabilitySet::from_iter([Capability::FileRead]),
                &mut sink,
            )
            .expect("policy")
            .with_file_authority(bravebot_core::file_authority::FileAuthority::new(trust));
            let listing = workspace
                .list(&mut policy, &Labelled::trusted(".".to_string()), None, None)
                .expect("list");
            let proof = policy.authorise_content_release("test", "paths");
            listing.declassify(&proof)
        };

        let anchored = list(&workspace);
        assert_eq!(anchored.files, ["sub/a.txt"]);
        assert_eq!(
            anchored.unanchored,
            !bravebot_sandbox::beneath::ANCHORED,
            "the fact does not follow the system"
        );

        workspace.list_as_if_unanchored();
        let unanchored = list(&workspace);
        assert!(unanchored.unanchored);
        assert!(
            !unanchored.unreadable,
            "the fact was set as a directory that did not open"
        );
        assert!(!unanchored.truncated);
        assert_eq!(
            unanchored.files, anchored.files,
            "the fact changed what is listed"
        );
        std::fs::remove_dir_all(scratch).ok();
    }
}
