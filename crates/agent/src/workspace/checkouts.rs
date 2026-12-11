//! The session's list of checkouts: the records, the removal and restore paths, the trail event and
//! the delegate-facing info. Nothing here reads file content, labels a value or declassifies one.

use super::{ENDS_CHECKOUTS, Workspace, listed, locked, place_by_spelling};
use bravebot_core::delegate::CheckoutRefusal;
use bravebot_core::event::Sink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Which names the session wrote in the working directory, and when, counted in writes.
///
/// Names only, placed by their spelling as a checkout's candidates are. Nothing here reads a file.
#[derive(Debug, Default)]
pub(super) struct WorkingWrites {
    /// The number of writes recorded so far.
    pub(super) count: u64,
    /// For each name, the number of the last write to it.
    pub(super) last: std::collections::BTreeMap<String, u64>,
}

/// Maximum length in bytes of a session worktree's user-chosen name (WORKTREE-2).
pub const MAX_WORKTREE_NAME_LEN: usize = 64;

/// Whether `name` is a valid session worktree name (WORKTREE-2): 1 to 64 ASCII bytes, starting
/// with a letter or digit, containing only ASCII letters, digits, `.`, `_` and `-`.
pub fn worktree_name_valid(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_WORKTREE_NAME_LEN
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Keep `name` only when it satisfies [`worktree_name_valid`], otherwise drop it (WORKTREE-2).
pub fn sanitize_worktree_name(name: Option<&str>) -> Option<String> {
    name.filter(|s| worktree_name_valid(s)).map(str::to_owned)
}

/// Why a resumed session's worktree could not be restored (WORKTREE-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorktreeRestoreError {
    /// The worktree's directory or its repository `worktrees/<id>` entry is gone.
    Missing { id: String, name: Option<String> },
    /// The stored worktree entry did not pass the claim checks.
    Invalid {
        id: String,
        name: Option<String>,
        why: &'static str,
    },
    /// Another live session holds the lock on the worktree directory.
    Locked { id: String, name: Option<String> },
}

/// Filesystem identity of a worktree directory, recorded when the worktree is created and checked
/// on resume so a directory removed and recreated at the same `checkouts/<key>/w<n>` path never
/// inherits the prior worktree's trust grants (KEPT-001, WORKTREE-7).
///
/// Mirrors [TRUST-23](../../../../docs/specs/trust-map.md#TRUST-23): keeps the creation timestamp
/// when the filesystem reports one and, on Unix, the `(device, inode)` pair. Neither alone is
/// enough everywhere (Linux reuses freed inodes; macOS lets owners adjust birth times), while both
/// remain stable across commits made inside the worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorktreeIdentity {
    pub made_secs: Option<u64>,
    pub made_nanos: Option<u32>,
    pub device: Option<u64>,
    pub inode: Option<u64>,
}

impl WorktreeIdentity {
    /// Capture the directory identity of `directory` without following symlinks, or `None` if it
    /// is not a plain directory or the filesystem reports neither creation time nor Unix inode.
    pub fn of(directory: &Path) -> Option<Self> {
        let found = std::fs::symlink_metadata(directory).ok()?;
        if !found.file_type().is_dir() {
            return None;
        }
        let made = found
            .created()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
        let (made_secs, made_nanos) = match made {
            Some(duration) => (Some(duration.as_secs()), Some(duration.subsec_nanos())),
            None => (None, None),
        };
        #[cfg(unix)]
        let (device, inode) = {
            use std::os::unix::fs::MetadataExt as _;
            (Some(found.dev()), Some(found.ino()))
        };
        #[cfg(not(unix))]
        let (device, inode) = (None, None);
        if made_secs.is_none() && inode.is_none() {
            return None;
        }
        Some(Self {
            made_secs,
            made_nanos,
            device,
            inode,
        })
    }
}

/// A checkout the session made and has not removed, as the driver recorded it (CHECKOUT-21,
/// WORKTREE-6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionCheckout {
    /// Its number, `c1` and on for delegate checkouts, or `w1` and on for a session worktree.
    pub id: String,
    pub path: PathBuf,
    /// The commit it holds, in full.
    pub commit: String,
    /// The delegate it was made for, or `None` when it is the session's own worktree.
    pub delegate: Option<bravebot_core::delegate::DelegateId>,
    /// The optional display name given to `--worktree=<name>` (WORKTREE-2).
    pub name: Option<String>,
    /// Whether the driver recorded a file effect in it or a program started in it (CHECKOUT-15).
    pub worked_in: bool,
    pub candidates: Candidates,
    /// The `.git` directory it was made from. The checkout's HEAD is the `worktrees/<id>/` entry
    /// the driver wrote there, never what `<checkout>/.git` names (CHECKOUT-12).
    pub repository: PathBuf,
    /// What it took on disk when its delegate ended (CHECKOUT-15). `None` while that delegate
    /// runs, or for a session worktree.
    pub size: Option<crate::git::checkout::Size>,
    /// Whether its files were brought back into the working directory (OPEN-1).
    pub applied: bool,
    /// Relative paths left out of the checkout when it was made because a deny rule covered them
    /// (CHECKOUT-5, WORKTREE-5).
    pub left_out: Vec<String>,
    /// Filesystem identity of the worktree directory when it was created, checked on resume so a
    /// replaced directory at the same path cannot inherit its trust grants (KEPT-001).
    pub identity: Option<WorktreeIdentity>,
}

impl SessionCheckout {
    /// Whether this entry is the session's own worktree rather than a delegate's checkout.
    pub fn is_session_worktree(&self) -> bool {
        self.delegate.is_none()
    }
}

/// What the driver recorded doing in a checkout. One record for the delegate's workspace and the
/// session's list, so the list reads what the delegate did.
#[derive(Debug, Default)]
pub(super) struct Record {
    pub(super) worked_in: AtomicBool,
    pub(super) written: Mutex<Candidates>,
    pub(super) size: Mutex<Option<crate::git::checkout::Size>>,
    pub(super) applied: AtomicBool,
}

/// A checkout the session made, with what removing it takes.
#[derive(Debug, Clone)]
pub(super) struct Made {
    pub(super) id: String,
    pub(super) path: PathBuf,
    pub(super) key: String,
    pub(super) commit: String,
    pub(super) delegate: Option<bravebot_core::delegate::DelegateId>,
    pub(super) name: Option<String>,
    /// The repository it was made from, recorded so `/cd` does not change which one removes it.
    pub(super) git_dir: PathBuf,
    pub(super) record: Arc<Record>,
    /// How many working-directory writes had been recorded when it was made (CHECKOUT-14).
    pub(super) after: u64,
    /// The lock on its directory, held for as long as the session keeps it (CHECKOUT-16), wrapped
    /// in a shared mutex so `/bg` and leaving a worktree can release the underlying file
    /// descriptor immediately even if clones of `Workspace` still exist (WORKTREE-9).
    pub(super) claim: Arc<Mutex<Option<Arc<std::fs::File>>>>,
    /// Relative paths left out when the checkout was created because a deny rule covered them.
    pub(super) left_out: Vec<String>,
    /// Filesystem identity of the worktree directory when it was created (KEPT-001).
    pub(super) identity: Option<WorktreeIdentity>,
}

impl Made {
    pub(super) fn release_claim(&self) {
        *locked(&self.claim) = None;
    }

    pub(super) fn listed(&self) -> SessionCheckout {
        SessionCheckout {
            id: self.id.clone(),
            path: self.path.clone(),
            commit: self.commit.clone(),
            delegate: self.delegate,
            name: self.name.clone(),
            worked_in: self.record.worked_in.load(Ordering::SeqCst),
            candidates: locked(&self.record.written).clone(),
            repository: self.git_dir.clone(),
            size: *locked(&self.record.size),
            applied: self.record.applied.load(Ordering::SeqCst),
            left_out: self.left_out.clone(),
            identity: self.identity,
        }
    }

    /// Remove the checkout and its entry. Its rules go with it, except those that distrust a
    /// path, and its root leaves the history list once no rule of its own is left (CHECKOUT-8,
    /// CHECKOUT-12). `withdraw` takes them out of the map and says whether any remain.
    fn remove(
        &self,
        withdraw: impl FnOnce(&str) -> bool,
        listed: &Mutex<Vec<PathBuf>>,
        session_checkouts: &Mutex<Vec<Made>>,
    ) -> Result<(), crate::git::checkout::Refused> {
        crate::git::checkout::remove(&self.git_dir, &self.path, &self.id)?;
        locked(session_checkouts).retain(|made| made.path != self.path);
        if !withdraw(&self.key)
            && let Ok(mut listed) = listed.lock()
        {
            listed.retain(|root| root != &self.path);
        }
        Ok(())
    }
}

/// The system temporary directory's share of a session's checkouts, for a session with no state
/// directory to keep them in (CHECKOUT-6).
///
/// Ending the session takes the entry each checkout under it has in the repository's `worktrees/`
/// first, and then the directory with every checkout in it, which is `directory` going out of
/// scope. Taking the directory alone would leave an entry naming a checkout that is gone, and
/// taking each checkout in turn would wait for every tree to go, one after another.
#[derive(Debug)]
pub(super) struct TemporaryCheckouts {
    pub(super) directory: crate::scratch::SessionScratch,
    pub(super) git_dir: PathBuf,
}

impl Drop for TemporaryCheckouts {
    /// Remove the entries, which are small and which nothing is left naming once they are gone.
    /// The checkouts follow with `directory`, which waits for them as long as it waits for any
    /// directory: a quarter of a second at most on unix, where what is left is taken by the next
    /// session's sweep, and in full elsewhere (CHECKOUT-6).
    ///
    /// A failure is not reported, as [`crate::scratch::SessionScratch`]'s is not: what is left is
    /// what a session killed outright leaves. An interruption between the two leaves a directory
    /// with no entry naming it, which the sweep takes.
    fn drop(&mut self) {
        let Ok(entries) = std::fs::read_dir(self.directory.path()) else {
            return;
        };
        for entry in entries.flatten() {
            if let Some(id) = entry.file_name().to_str() {
                let _ = crate::git::checkout::remove_worktree_entry(&self.git_dir, id);
            }
        }
    }
}

/// Why `/checkouts remove` removed nothing (CHECKOUT-15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unremoved {
    /// The session keeps no checkout by that number.
    NoSuch,
    /// The working directory or a directory added by name is inside it.
    WorkedFrom,
    /// It is there and could not be removed.
    Stuck,
}

/// What happened to a checkout, as the trail words it (CHECKOUT-19).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happened {
    Made,
    Removed,
    /// A file a delegate wrote there came back into the working directory (CHECKOUT-14).
    Applied,
    /// The working directory's uncommitted changes were put into it (CHECKOUT-23).
    Carried,
}

/// Record in the trail that a checkout was made, carried into, applied from or removed
/// (CHECKOUT-19).
///
/// The event holds the checkout's path. The sink attributes it as it does any decision, to the run
/// whose gates it is recording, so a checkout a delegate's run made for a delegate of its own keeps
/// that run's number. The commit and the checkout's number are left out: the trail holds gate
/// names, capabilities, labels, paths, hosts and slot ids (TRACE-2). Both are in the session
/// record, against the path.
pub fn record_checkout<S: Sink + ?Sized>(sink: &mut S, happened: Happened, path: &Path) {
    let did = match happened {
        Happened::Made => "made",
        Happened::Removed => "removed",
        Happened::Applied => "applied from",
        Happened::Carried => "carried changes into",
    };
    sink.emit(bravebot_core::event::Event::GatePassed {
        gate: "checkout",
        detail: format!("{did} {}", path.display()),
    });
}

/// A checkout a delegate works in, as the driver recorded it (CHECKOUT-5, CHECKOUT-7).
#[derive(Debug)]
pub struct CheckoutInfo {
    pub(super) made: Made,
    pub(super) left_out: Vec<String>,
    /// The workspace the delegate's parent had, which is where sources are read from
    /// (CHECKOUT-9).
    pub(super) source: Workspace,
    /// What was carried into it from the working directory, set once by the call that gave the
    /// checkout to its delegate (CHECKOUT-23).
    pub(super) carried: std::sync::OnceLock<super::carry::Carried>,
}

impl CheckoutInfo {
    /// The `worktrees/<id>` entry the driver wrote in the repository's common directory when it
    /// made the checkout (CHECKOUT-12).
    pub(super) fn entry(&self) -> PathBuf {
        self.made.git_dir.join("worktrees").join(&self.made.id)
    }
}

/// The writes in a checkout, as the driver recorded them (CHECKOUT-13).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Candidates {
    /// The names a planner typed for files it wrote in the checkout, relative to it.
    pub named: std::collections::BTreeSet<String>,
    /// How many writes went through a reference. Only the planner's own count: where they landed
    /// is a name out of a directory nobody vouched for (WRITE-4), and nothing here compares it.
    pub referenced: usize,
}

/// Why a file in a checkout could not be read to be brought back (CHECKOUT-14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutRead {
    NoSuchCheckout,
    /// The driver recorded no write to the path in that checkout.
    NotACandidate,
    /// A link stands in the path's place, or on the way to it.
    Linked,
    NotAFile,
    NotText,
    TooLarge,
    /// A deny rule covers the path.
    Denied,
}

impl CheckoutRead {
    /// The driver's own sentence, which names no byte of any file.
    pub fn describe(self) -> &'static str {
        match self {
            Self::NoSuchCheckout => "the session keeps no such checkout",
            Self::NotACandidate => "the driver recorded no write to it in that checkout",
            Self::Linked => "a link stands in its place, and a link is not followed",
            Self::NotAFile => "it is not a file there any more",
            Self::NotText => "it is not text",
            Self::TooLarge => "it is too large to bring back",
            Self::Denied => "a deny rule covers it",
        }
    }
}

/// What became of a checkout when its delegate ended (CHECKOUT-15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retired {
    /// Something was done in it, so it stays.
    Kept,
    /// Nothing was, so it and its entry are gone.
    Removed,
    /// Nothing was done in it and it could not be removed.
    Stuck,
}

impl CheckoutInfo {
    /// The number the session gave it, `c1` and on.
    pub fn key(&self) -> &str {
        &self.made.key
    }

    pub fn id(&self) -> &str {
        &self.made.id
    }

    pub fn path(&self) -> &Path {
        &self.made.path
    }

    /// The commit it holds, in full.
    pub fn commit(&self) -> &str {
        &self.made.commit
    }

    /// The delegate the driver made it for, which is the one that starts in it. `None` when this
    /// is the session's own worktree rather than a delegate's checkout.
    pub fn made_for(&self) -> Option<bravebot_core::delegate::DelegateId> {
        self.made.delegate
    }

    /// Whether this checkout is the session's own worktree (WORKTREE-4).
    pub fn is_session_worktree(&self) -> bool {
        self.made.delegate.is_none()
    }

    /// The display name given to `--worktree=<name>`, if any (WORKTREE-2).
    pub fn name(&self) -> Option<&str> {
        self.made.name.as_deref()
    }

    /// The working directory it was made from.
    pub fn working_directory(&self) -> &Path {
        self.source.root()
    }

    /// The repository-relative paths a deny rule covered, which were not written.
    pub fn left_out(&self) -> &[String] {
        &self.left_out
    }

    /// What was carried into it from the working directory, where the call that gave it to a
    /// delegate asked for that (CHECKOUT-23).
    pub fn carried(&self) -> Option<&super::carry::Carried> {
        self.carried.get()
    }

    pub(super) fn set_carried(&self, carried: super::carry::Carried) {
        let _ = self.carried.set(carried);
    }

    /// Record that a file effect or a program happened in the checkout.
    pub fn mark_worked_in(&self) {
        self.made.record.worked_in.store(true, Ordering::SeqCst);
    }

    pub fn worked_in(&self) -> bool {
        self.made.record.worked_in.load(Ordering::SeqCst)
    }

    /// Record a write to `typed`, the name a planner gave the file, where it names one inside the
    /// checkout (CHECKOUT-13).
    ///
    /// Placed by its spelling alone. Following a link to where the file landed would record the
    /// link's target, a name the planner never typed and the repository supplied.
    pub fn record_typed(&self, typed: &str) {
        let Some(relative) = place_by_spelling(&self.made.path, typed) else {
            return;
        };
        self.mark_worked_in();
        self.written().named.insert(relative);
    }

    /// Record a write a planner made through a reference (CHECKOUT-13).
    pub fn record_through_a_reference(&self) {
        self.mark_worked_in();
        self.written().referenced += 1;
    }

    pub fn candidates(&self) -> Candidates {
        self.written().clone()
    }

    fn written(&self) -> std::sync::MutexGuard<'_, Candidates> {
        locked(&self.made.record.written)
    }

    /// What it took on disk as its delegate ended, measured by [`CheckoutInfo::retire`] where the
    /// checkout stayed (CHECKOUT-15). `None` before then.
    pub fn size(&self) -> Option<crate::git::checkout::Size> {
        *locked(&self.made.record.size)
    }

    /// End the checkout: remove it unless the record shows something was done in it. Its rules go
    /// with it, except those that distrust a path, which stay for as long as the session lasts
    /// (CHECKOUT-8, CHECKOUT-12). One that stays is measured, for the person (CHECKOUT-15).
    pub fn retire(&self, authority: &bravebot_core::file_authority::FileAuthority) -> Retired {
        let retired = if self.worked_in() {
            Retired::Kept
        } else {
            match self.made.remove(
                |key| authority.withdraw_beneath(key),
                &self.source.kept.checkouts,
                &self.source.kept.session_checkouts,
            ) {
                Ok(()) => return Retired::Removed,
                Err(_) => Retired::Stuck,
            }
        };
        use crate::git::checkout::{MEASURING, Size, size};
        let deadline = Instant::now() + MEASURING;
        // What git keeps for it in the repository goes when it does, so it counts too.
        let worktrees = self.made.git_dir.join("worktrees");
        let admin = if std::fs::symlink_metadata(&worktrees).is_ok_and(|meta| meta.is_dir()) {
            size(&worktrees.join(&self.made.id), deadline)
        } else {
            Size {
                bytes: 0,
                whole: false,
            }
        };
        let measured = size(&self.made.path, deadline).and(admin);
        *locked(&self.made.record.size) = Some(measured);
        retired
    }
}

/// Why a checkout cannot be made under a directory (CHECKOUT-7).
///
/// An added directory is named because a person typed it, or accepted it from a settings file
/// after being shown it, so saying it tells the planner nothing read from the repository.
pub(super) enum CheckoutOverlap {
    InsideWorkingDirectory,
    AddedHoldsWorkingDirectory(PathBuf),
    AddedHoldsCheckouts(PathBuf),
}

impl CheckoutOverlap {
    pub(super) fn cause(&self) -> CheckoutRefusal {
        match self {
            Self::InsideWorkingDirectory => CheckoutRefusal::InsideWorkingDirectory,
            Self::AddedHoldsWorkingDirectory(dir) => {
                CheckoutRefusal::OpenedHoldsWorkingDirectory(dir.display().to_string())
            }
            Self::AddedHoldsCheckouts(dir) => {
                CheckoutRefusal::OpenedHoldsCheckouts(dir.display().to_string())
            }
        }
    }

    pub(super) fn describe(&self) -> String {
        let way_out = |dir: &Path| {
            format!(
                "The person can close it with /add-dir close {} in the terminal, or start \
                 bravebot again without opening it.",
                dir.display()
            )
        };
        match self {
            Self::InsideWorkingDirectory => "it would sit inside the working directory".to_string(),
            Self::AddedHoldsWorkingDirectory(dir) => format!(
                "'{}', a directory opened beside the working directory, holds the working \
                 directory, so {ENDS_CHECKOUTS}, since a delegate in a checkout would still reach \
                 the working directory through it. {}",
                dir.display(),
                way_out(dir)
            ),
            Self::AddedHoldsCheckouts(dir) => format!(
                "'{}', a directory opened beside the working directory, holds the directory \
                 checkouts are made in, so every run that reaches it would reach the checkout. \
                 {}",
                dir.display(),
                way_out(dir)
            ),
        }
    }
}

impl Workspace {
    /// The checkout this workspace is the root of, whether a delegate's or the session's own
    /// worktree (CHECKOUT-7, WORKTREE-4).
    pub fn checkout(&self) -> Option<&CheckoutInfo> {
        self.checkout.as_deref()
    }

    /// The session's own worktree, where the session was started with `--worktree` or resumed into
    /// one (WORKTREE-4, WORKTREE-7).
    pub fn session_worktree(&self) -> Option<&CheckoutInfo> {
        self.checkout().filter(|info| info.is_session_worktree())
    }

    /// The project directory: the workspace root itself, or the working directory a worktree was
    /// made from (WORKTREE-6).
    pub fn project_root(&self) -> &Path {
        self.sources().root()
    }

    /// Explicitly release the directory lock on the session's active worktree (if any), closing
    /// the underlying file descriptor immediately even if clones of this `Workspace` still exist
    /// (WORKTREE-9).
    pub fn release_worktree_lock(&self) {
        if let Some(worktree) = self.session_worktree() {
            worktree.made.release_claim();
            let id = worktree.id();
            for made in locked(&self.kept.session_checkouts).iter() {
                if made.id == id {
                    made.release_claim();
                }
            }
        }
    }

    /// Leave the session worktree and return the project directory workspace, explicitly releasing
    /// the worktree directory lock and removing its entry from the active list while leaving the
    /// worktree on disk (WORKTREE-9).
    pub fn leave_session_worktree(&self) -> Workspace {
        self.release_worktree_lock();
        if let Some(worktree) = self.session_worktree() {
            let id = worktree.id();
            locked(&self.kept.session_checkouts).retain(|made| made.id != id);
        }
        self.sources().clone()
    }

    /// Forget delegate checkouts while keeping the session's own worktree and its lock, for
    /// `/clear` and `/handoff` inside a worktree session (WORKTREE-9).
    pub fn forget_delegate_checkouts(&self) {
        locked(&self.kept.session_checkouts).retain(|made| made.delegate.is_none());
    }

    pub(crate) fn checkout_handle(&self) -> Option<Arc<CheckoutInfo>> {
        self.checkout.clone()
    }

    /// The checkouts the session made and has not removed, oldest first (CHECKOUT-21). One whose
    /// directory is gone, removed by hand or only half removed, is not among them.
    pub fn session_checkouts(&self) -> Vec<SessionCheckout> {
        listed(&self.kept.session_checkouts)
    }

    /// The checkout the session keeps under `id` whose directory is still there. Where
    /// [`Workspace::session_checkouts`] lists them all, this finds one by its number.
    ///
    /// [`Workspace::written_since_checkout`] does not use it: a write recorded after a checkout
    /// was made is still a write once its directory has been removed by hand.
    pub(super) fn session_checkout(&self, id: &str) -> Option<Made> {
        locked(&self.kept.session_checkouts)
            .iter()
            .find(|made| made.id == id && made.path.exists())
            .cloned()
    }

    /// Say that the files of the session's checkout `id` were brought back into the working
    /// directory (OPEN-1).
    pub(crate) fn checkout_applied(&self, id: &str) {
        if let Some(made) = locked(&self.kept.session_checkouts)
            .iter()
            .find(|made| made.id == id)
        {
            made.record.applied.store(true, Ordering::SeqCst);
        }
    }

    /// Remove the session's checkout `id`, one [`Workspace::session_checkouts`] lists, and take
    /// its rules out of `trust` the way a delegate's ending does (CHECKOUT-15).
    ///
    /// Whether to ask first is the caller's, from what the list says: nothing here reads the
    /// checkout.
    ///
    /// One `/cd` or `/add-dir` reached is kept, for the reason [`Workspace::change_root`] refuses
    /// the session's own directory: every read, write and run there would fail afterwards.
    pub fn remove_session_checkout(
        &self,
        id: &str,
        trust: &mut bravebot_core::trust::TrustStore,
    ) -> Result<(), Unremoved> {
        let made = self.session_checkout(id).ok_or(Unremoved::NoSuch)?;
        if made.delegate.is_none()
            || std::iter::once(self.root.clone())
                .chain(self.added_directories())
                .any(|open| open.starts_with(&made.path))
        {
            return Err(Unremoved::WorkedFrom);
        }
        made.remove(
            |key| trust.withdraw_beneath(key),
            &self.kept.checkouts,
            &self.kept.session_checkouts,
        )
        .map_err(|_| Unremoved::Stuck)
    }

    /// Whether the session wrote `relative` in the working directory, by a name the planner typed,
    /// after checkout `id` was made (CHECKOUT-14). False where the session keeps no such checkout.
    ///
    /// The driver's own record of its writes. Whether the file differs from the checkout's is a
    /// comparison of bytes, which is the person's to make from the difference they are shown.
    pub fn written_since_checkout(&self, id: &str, relative: &str) -> bool {
        let Some(after) = locked(&self.kept.session_checkouts)
            .iter()
            .find(|made| made.id == id)
            .map(|made| made.after)
        else {
            return false;
        };
        locked(&self.kept.working_writes)
            .last
            .get(relative)
            .is_some_and(|last| *last > after)
    }

    /// Restore a resumed session's worktree, treating the record as a claim (WORKTREE-7).
    ///
    /// Verifies the worktree id (`w<number>`), canonical path under `state/checkouts/<project-key>`,
    /// plain directory (not a symlink), plain `.git/worktrees/<id>` entry (not a symlink),
    /// bidirectional `.git` <-> `.git/worktrees/<id>/gitdir` linkage, directory identity
    /// (`WorktreeIdentity`, KEPT-001), full commit object id, and (on Unix) acquires the exclusive
    /// directory lock so no two live sessions share one worktree.
    #[expect(
        clippy::too_many_lines,
        reason = "claim validation checks (id, path, directory, git entry, backlink, identity, commit, Unix lock) and workspace assembly stay sequential in one place"
    )]
    pub fn restore_session_worktree(
        &self,
        state: &Path,
        kept: &SessionCheckout,
    ) -> Result<Workspace, WorktreeRestoreError> {
        let name = sanitize_worktree_name(kept.name.as_deref());
        if !crate::git::checkout::is_worktree_id(&kept.id) {
            return Err(WorktreeRestoreError::Invalid {
                id: kept.id.clone(),
                name,
                why: "the recorded worktree id is not a worktree number",
            });
        }
        let whole_id = matches!(kept.commit.len(), 40 | 64)
            && kept.commit.bytes().all(|b| b.is_ascii_hexdigit());
        if !whole_id {
            return Err(WorktreeRestoreError::Invalid {
                id: kept.id.clone(),
                name,
                why: "the recorded commit is not a full object id",
            });
        }
        let project = self.project_root();
        let Ok(canonical_state) = state.canonicalize() else {
            return Err(WorktreeRestoreError::Invalid {
                id: kept.id.clone(),
                name,
                why: "the state directory could not be resolved",
            });
        };
        let expected = canonical_state
            .join("checkouts")
            .join(crate::home::key_for(project))
            .join(&kept.id);
        if kept.path != expected {
            return Err(WorktreeRestoreError::Invalid {
                id: kept.id.clone(),
                name,
                why: "the recorded path is not under this project's checkouts directory",
            });
        }
        match std::fs::symlink_metadata(&kept.path) {
            Ok(found) if found.file_type().is_dir() => {}
            Ok(_) => {
                return Err(WorktreeRestoreError::Invalid {
                    id: kept.id.clone(),
                    name,
                    why: "the worktree path is not a plain directory",
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(WorktreeRestoreError::Missing {
                    id: kept.id.clone(),
                    name,
                });
            }
            Err(_) => {
                return Err(WorktreeRestoreError::Invalid {
                    id: kept.id.clone(),
                    name,
                    why: "the worktree directory could not be read",
                });
            }
        }
        let git_dir = project.join(".git");
        let worktree_entry = git_dir.join("worktrees").join(&kept.id);
        match std::fs::symlink_metadata(&worktree_entry) {
            Ok(found) if found.file_type().is_dir() => {}
            Ok(_) => {
                return Err(WorktreeRestoreError::Invalid {
                    id: kept.id.clone(),
                    name,
                    why: "the repository worktree entry is not a plain directory",
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(WorktreeRestoreError::Missing {
                    id: kept.id.clone(),
                    name,
                });
            }
            Err(_) => {
                return Err(WorktreeRestoreError::Invalid {
                    id: kept.id.clone(),
                    name,
                    why: "the repository worktree entry could not be read",
                });
            }
        }
        verify_worktree_git_linkage(&kept.path, &worktree_entry).map_err(|why| {
            WorktreeRestoreError::Invalid {
                id: kept.id.clone(),
                name: name.clone(),
                why,
            }
        })?;
        let current_identity = WorktreeIdentity::of(&kept.path);
        match (kept.identity, current_identity) {
            (Some(recorded), Some(current)) if recorded == current => {}
            (Some(_), _) => {
                return Err(WorktreeRestoreError::Invalid {
                    id: kept.id.clone(),
                    name,
                    why: "the worktree directory was replaced since this session wrote its record",
                });
            }
            (None, Some(_)) => {
                return Err(WorktreeRestoreError::Invalid {
                    id: kept.id.clone(),
                    name,
                    why: "the recorded worktree carries no directory identity",
                });
            }
            (None, None) => {}
        }
        let claim = match crate::git::checkout::reclaim_checked(&kept.path) {
            Ok(claim) => claim,
            Err(crate::git::checkout::ReclaimError::Locked) => {
                return Err(WorktreeRestoreError::Locked {
                    id: kept.id.clone(),
                    name,
                });
            }
            Err(crate::git::checkout::ReclaimError::Unreadable) => {
                return Err(WorktreeRestoreError::Invalid {
                    id: kept.id.clone(),
                    name,
                    why: "the worktree directory could not be opened",
                });
            }
        };

        let source = self.sources().clone();
        let record = Record {
            worked_in: AtomicBool::new(kept.worked_in),
            written: Mutex::new(kept.candidates.clone()),
            size: Mutex::new(kept.size),
            applied: AtomicBool::new(kept.applied),
        };
        let entry = Made {
            id: kept.id.clone(),
            path: kept.path.clone(),
            key: source.trust_key(&kept.path.to_string_lossy()),
            commit: kept.commit.clone(),
            delegate: None,
            name,
            git_dir,
            record: Arc::new(record),
            after: 0,
            claim: Arc::new(Mutex::new(claim)),
            left_out: kept.left_out.clone(),
            identity: current_identity,
        };
        {
            let mut held = locked(&source.kept.session_checkouts);
            held.retain(|made| made.id != entry.id);
            held.push(entry.clone());
        }
        if let Ok(mut listed) = source.kept.checkouts.lock()
            && !listed.contains(&kept.path)
        {
            listed.push(kept.path.clone());
        }

        let mut worktree = source.clone();
        worktree.root_made = super::ScratchDirectory::observed(kept.path.clone());
        worktree.root = kept.path.clone();
        worktree.backups = Arc::new(Mutex::new(Vec::new()));
        worktree.rewind = Arc::default();
        worktree.memories = None;
        worktree.checkout = Some(Arc::new(CheckoutInfo {
            made: entry,
            left_out: kept.left_out.clone(),
            source,
            carried: std::sync::OnceLock::new(),
        }));
        Ok(worktree)
    }

    /// Bring back the checkouts a resumed session's record kept (CHECKOUT-16), and say which of
    /// them it could not.
    ///
    /// What the record says is read as a claim and not as an answer: a checkout is taken back only
    /// where its directory is the one this session would have made for that number, under
    /// `state`'s `checkouts/` for this working directory, is a directory and not a link, and has
    /// the `worktrees/<id>` entry in this repository's `.git`. Removing a checkout deletes that
    /// directory and that entry, so a record that named any other path would otherwise point the
    /// deletion at it. The commit has to be a full object id, since it is shown to the person and
    /// handed to the planner. The repository removing it is always this one, never one the record
    /// names.
    ///
    /// The numbers it holds are not made again. The rules a checkout needs came back with the
    /// map. A write to the working directory after the resume reads as one made since the
    /// checkout (CHECKOUT-14): the writes before it are not known, and saying too much is the safe
    /// way to be wrong.
    pub fn restore_session_checkouts(&self, state: &Path, kept: &[SessionCheckout]) -> Vec<String> {
        let project = self.project_root();
        let directory = state
            .canonicalize()
            .ok()
            .map(|state| state.join("checkouts").join(crate::home::key_for(project)));
        let git_dir = project.join(".git");
        let mut unplaced = Vec::new();
        for one in kept {
            if one.is_session_worktree() {
                continue;
            }
            let number = one
                .id
                .strip_prefix('c')
                .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|digits| digits.parse::<u64>().ok());
            let whole_id = matches!(one.commit.len(), 40 | 64)
                && one.commit.bytes().all(|b| b.is_ascii_hexdigit());
            let placed = match (&directory, number) {
                (Some(directory), Some(_)) if whole_id => {
                    one.path == directory.join(&one.id)
                        && std::fs::symlink_metadata(&one.path)
                            .is_ok_and(|found| found.file_type().is_dir())
                        && std::fs::symlink_metadata(git_dir.join("worktrees").join(&one.id))
                            .is_ok_and(|found| found.file_type().is_dir())
                }
                _ => false,
            };
            let mut held = locked(&self.kept.session_checkouts);
            if !placed || held.iter().any(|made| made.id == one.id) {
                if !held.iter().any(|made| made.id == one.id) {
                    unplaced.push(one.id.clone());
                }
                continue;
            }
            if let Some(number) = number {
                self.kept
                    .checkout_numbers
                    .fetch_max(number + 1, Ordering::SeqCst);
            }
            let record = Record {
                worked_in: AtomicBool::new(one.worked_in),
                written: Mutex::new(one.candidates.clone()),
                size: Mutex::new(one.size),
                applied: AtomicBool::new(one.applied),
            };
            held.push(Made {
                id: one.id.clone(),
                path: one.path.clone(),
                key: self.sources().trust_key(&one.path.to_string_lossy()),
                commit: one.commit.clone(),
                delegate: one.delegate,
                name: sanitize_worktree_name(one.name.as_deref()),
                git_dir: git_dir.clone(),
                record: Arc::new(record),
                after: 0,
                claim: Arc::new(Mutex::new(crate::git::checkout::reclaim(&one.path))),
                left_out: one.left_out.clone(),
                identity: one.identity,
            });
            if let Ok(mut listed) = self.kept.checkouts.lock() {
                listed.push(one.path.clone());
            }
        }
        unplaced
    }

    /// Remove what no session record lists and no running session holds under this working
    /// directory's key in `state`'s `checkouts/`, with the `worktrees/<id>` entries (CHECKOUT-16).
    /// `listed` says whether a record names an id. Answers the ids removed.
    ///
    /// Slow where a leftover holds a large build tree, so a caller runs it off the thread a
    /// session opens on.
    pub fn sweep_checkouts(&self, state: &Path, listed: &dyn Fn(&str) -> bool) -> Vec<String> {
        let Ok(state) = state.canonicalize() else {
            return Vec::new();
        };
        let project = self.project_root();
        let directory = state.join("checkouts").join(crate::home::key_for(project));
        crate::git::checkout::sweep(&project.join(".git"), &directory, listed)
    }

    /// The checkouts under this working directory's key in `state`'s `checkouts/` that `listed`
    /// does not name and this session does not keep, with their paths, by number (CHECKOUT-16).
    /// Removes nothing: it is what `/checkouts` names where the opening sweep removes none.
    pub fn unlisted_checkouts(
        &self,
        state: &Path,
        listed: &dyn Fn(&str) -> bool,
    ) -> Vec<(String, PathBuf)> {
        let Ok(state) = state.canonicalize() else {
            return Vec::new();
        };
        let project = self.project_root();
        let directory = state.join("checkouts").join(crate::home::key_for(project));
        let kept: Vec<String> = self.session_checkouts().into_iter().map(|c| c.id).collect();
        crate::git::checkout::unlisted(&directory, &|id| listed(id) || kept.iter().any(|k| k == id))
    }

    /// For starting over inside one process: the session beginning here has made no checkout, so
    /// the list empties for every clone. The checkouts themselves stay on disk.
    pub fn forget_session_checkouts(&self) {
        locked(&self.kept.session_checkouts).clear();
    }

    /// The workspace instructions, skills and definitions are read from: this one, or the
    /// working directory's where this one is a checkout (CHECKOUT-9).
    pub fn sources(&self) -> &Workspace {
        self.checkout
            .as_deref()
            .map_or(self, |checkout| &checkout.source)
    }

    /// Which tree the session opened keeps checkouts from being made under `directory`, if any
    /// does (CHECKOUT-7). A directory holding the working directory is named before one holding
    /// `directory`, since it is the one a person has to close in either case.
    pub(super) fn checkout_overlap(&self, directory: &Path) -> Option<CheckoutOverlap> {
        if directory.starts_with(&self.root) {
            return Some(CheckoutOverlap::InsideWorkingDirectory);
        }
        let added = self.added_directories();
        if let Some(dir) = added.iter().find(|dir| self.root.starts_with(dir)) {
            return Some(CheckoutOverlap::AddedHoldsWorkingDirectory(dir.clone()));
        }
        added
            .into_iter()
            .find(|dir| directory.starts_with(dir))
            .map(CheckoutOverlap::AddedHoldsCheckouts)
    }

    /// Record a write in the checkout this workspace is, where it is one: by the name the planner
    /// typed, or as one more write through a reference where it gave none.
    pub(crate) fn record_write(&self, typed: Option<&str>) {
        if let Some(typed) = typed {
            self.record_touch(typed);
        }
        let Some(checkout) = &self.checkout else {
            if let Some(relative) = typed.and_then(|typed| place_by_spelling(&self.root, typed)) {
                let mut writes = locked(&self.kept.working_writes);
                writes.count += 1;
                let count = writes.count;
                writes.last.insert(relative, count);
            }
            return;
        };
        match typed {
            Some(typed) => checkout.record_typed(typed),
            None => checkout.record_through_a_reference(),
        }
    }
}

/// Read a small plain file without following symlinks or blocking on a FIFO, returning `None` if
/// it is not a plain file, exceeds 4 KiB, or is not valid UTF-8.
fn read_small_plain_file(path: &Path) -> Option<String> {
    use std::io::Read as _;
    const LIMIT: u64 = 4096;
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > LIMIT {
        return None;
    }
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags};
        std::fs::File::from(
            rustix::fs::open(
                path,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .ok()?,
        )
    };
    #[cfg(not(unix))]
    let file = std::fs::File::open(path).ok()?;
    let opened_meta = file.metadata().ok()?;
    if !opened_meta.file_type().is_file() || opened_meta.len() > LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Verify bidirectional linkage between `<worktree>/.git` and `<project>/.git/worktrees/<id>/gitdir`
/// without following symlinks (KEPT-001, WORKTREE-7).
fn verify_worktree_git_linkage(
    worktree_path: &Path,
    worktree_entry: &Path,
) -> Result<(), &'static str> {
    let expected_entry = worktree_entry
        .canonicalize()
        .map_err(|_| "the repository worktree entry could not be resolved")?;
    let dot_git = worktree_path.join(".git");
    let expected_dot_git = dot_git
        .canonicalize()
        .map_err(|_| "the worktree .git file could not be resolved")?;

    let dot_git_text = read_small_plain_file(&dot_git)
        .ok_or("the worktree .git file is missing or not a plain file")?;
    let pointed = dot_git_text
        .trim()
        .strip_prefix("gitdir:")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("the worktree .git file does not name a gitdir")?;
    let pointed_path = {
        let raw = Path::new(pointed);
        if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            worktree_path.join(raw)
        }
    };
    let canonical_pointed = pointed_path
        .canonicalize()
        .map_err(|_| "the worktree .git gitdir target could not be resolved")?;
    if canonical_pointed != expected_entry {
        return Err("the worktree .git file does not point to this repository's worktree entry");
    }

    let admin_gitdir = worktree_entry.join("gitdir");
    let admin_text = read_small_plain_file(&admin_gitdir)
        .ok_or("the repository worktree gitdir file is missing or not a plain file")?;
    let back = admin_text.trim();
    if back.is_empty() {
        return Err("the repository worktree gitdir file is empty");
    }
    let back_path = {
        let raw = Path::new(back);
        if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            worktree_entry.join(raw)
        }
    };
    let canonical_back = back_path
        .canonicalize()
        .map_err(|_| "the repository worktree gitdir target could not be resolved")?;
    if canonical_back != expected_dot_git {
        return Err("the repository worktree entry does not point back to this worktree");
    }

    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::TemporaryCheckouts;
    use crate::scratch::SessionScratch;
    use crate::scratch::tests::{PATIENCE, a_removal_the_test_holds_up};
    use std::path::Path;

    /// A session's temporary checkouts `c1` and `c2`, each with a file in it and the entry the
    /// repository `git` keeps for it. `remove` is what removes their directory.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn two_checkouts(
        git: &Path,
        remove: impl Fn(&Path) + Send + Sync + 'static,
    ) -> TemporaryCheckouts {
        let directory = SessionScratch::for_checkouts()
            .expect("a checkouts directory")
            .removed_with(remove);
        for id in ["c1", "c2"] {
            std::fs::create_dir_all(directory.path().join(id).join("src")).expect("a checkout");
            std::fs::write(
                directory.path().join(id).join("src/lib.rs"),
                "fn main() {}\n",
            )
            .expect("a file in it");
            std::fs::create_dir_all(git.join("worktrees").join(id)).expect("its entry");
            std::fs::write(git.join("worktrees").join(id).join("gitdir"), "elsewhere\n")
                .expect("what the entry holds");
        }
        TemporaryCheckouts {
            directory,
            git_dir: git.to_path_buf(),
        }
    }

    /// The entries in `git` that name a checkout `directory` does not hold.
    fn entries_naming_a_missing_checkout(git: &Path, directory: &Path) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(git.join("worktrees")) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|id| !directory.join(id).is_dir())
            .collect()
    }

    /// CHECKOUT-6, TRUST-15: ending a session does not wait for its temporary checkouts to be
    /// removed. The removal here goes on only once the test lets it, after the drop has returned,
    /// so a drop that took each checkout itself, or that waited for the removal for as long as it
    /// takes, would return with the checkouts gone.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn leaving_does_not_wait_for_a_temporary_checkout_that_is_slow_to_go() {
        let git = tempfile::tempdir().expect("a repository");
        let (remove, began, release, finished) = a_removal_the_test_holds_up();
        let checkouts = two_checkouts(git.path(), remove);
        let directory = checkouts.directory.path().to_path_buf();

        drop(checkouts);

        began
            .recv_timeout(PATIENCE)
            .expect("the removal of the checkouts never began");
        for id in ["c1", "c2"] {
            assert!(
                directory.join(id).join("src/lib.rs").exists(),
                "leaving waited for checkout {id} to be removed"
            );
        }
        release.send(()).expect("let the removal go on");
        finished
            .recv_timeout(PATIENCE)
            .expect("the removal never finished once it was let go");
        assert!(
            !directory.exists(),
            "{} outlived the removal",
            directory.display()
        );
    }

    /// CHECKOUT-6: no entry in the repository names a checkout that is gone at the point the
    /// removal of the checkouts is held up, which is where a process ending would stop it, or once
    /// it has finished. An entry taken after its directory, or not taken, leaves one at that point.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn no_entry_names_a_checkout_that_is_gone_when_the_removal_stops() {
        let git = tempfile::tempdir().expect("a repository");
        let (remove, began, release, finished) = a_removal_the_test_holds_up();
        let checkouts = two_checkouts(git.path(), remove);
        let directory = checkouts.directory.path().to_path_buf();

        drop(checkouts);

        began
            .recv_timeout(PATIENCE)
            .expect("the removal of the checkouts never began");
        assert!(
            directory.join("c1").is_dir() && directory.join("c2").is_dir(),
            "the checkouts were removed before the removal was let go"
        );
        assert!(
            !git.path().join("worktrees/c1").exists() && !git.path().join("worktrees/c2").exists(),
            "an entry was still there when the removal of the checkouts began"
        );
        release.send(()).expect("let the removal go on");
        finished
            .recv_timeout(PATIENCE)
            .expect("the removal never finished once it was let go");
        assert_eq!(
            entries_naming_a_missing_checkout(git.path(), &directory),
            Vec::<String>::new()
        );
    }
}

#[cfg(test)]
mod worktree_name_tests {
    use super::{MAX_WORKTREE_NAME_LEN, sanitize_worktree_name, worktree_name_valid};

    #[test]
    fn worktree_name_validation_and_sanitization() {
        assert!(worktree_name_valid("fix-123"));
        assert!(worktree_name_valid("0_release.v1"));
        assert!(worktree_name_valid(&"a".repeat(MAX_WORKTREE_NAME_LEN)));

        for bad in [
            "",
            "-leading-dash",
            ".leading-dot",
            "_leading_underscore",
            "has space",
            "has/slash",
            "has\\backslash",
            "café",
            &"a".repeat(MAX_WORKTREE_NAME_LEN + 1),
        ] {
            assert!(!worktree_name_valid(bad), "expected invalid: {bad:?}");
            assert_eq!(sanitize_worktree_name(Some(bad)), None);
        }
        assert_eq!(
            sanitize_worktree_name(Some("feature_1.2-rc")),
            Some("feature_1.2-rc".to_string())
        );
        assert_eq!(sanitize_worktree_name(None), None);
    }
}
