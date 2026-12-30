//! File decisions shared by a run and its delegates.
//!
//! Capture holds the short access lock across the decision it protects: the bytes a capture reads
//! and the label it gives them, or the revision check, trust lookup and reservation of an effect
//! entering. A capture does not hold it across a walk of a tree or across work that needs no
//! agreement with a decision, such as reading a backup of a path already reserved.
//! An entered effect publishes distrust before releasing that lock. Long effects keep a
//! path reservation, so unrelated captures proceed while that path remains quarantined.
//!
//! The lock is shared by captures that only read and exclusive for everything that enters or
//! completes an effect. Readers exclude effects and are excluded by them; they do not exclude
//! each other, because a reader changes no decision.
//!
//! Every delegate is seeded with the parent's one authority (`with_own_waits`), so the file
//! decisions are single and only the record of time spent waiting for the lock is the delegate's own.

use crate::label::Integrity;
use crate::trust::TrustStore;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[derive(Debug)]
struct State {
    trust: TrustStore,
    // Both keyed by `slot`, so every spelling the map reads as one path, and every canonically
    // equivalent spelling of it, is one entry.
    active: BTreeSet<String>,
    revision: u64,
    // How many `run` lines have started. A program opens files by itself, so no path it rewrites
    // is named to the authority, and this is the only record that one may have been.
    programs: u64,
    // One latest revision per distinct path for outstanding preview approvals.
    versions: BTreeMap<String, u64>,
}

impl State {
    /// What `key` is reserved and revised under: the key in the form its canonically equivalent
    /// spellings share, with case folded where the map reads two spellings differing only in case
    /// as one path (TRUST-4).
    ///
    /// Equivalent spellings share a slot whatever the volume does with them, because the slot only
    /// refuses a second writer and stales an approval. Reaching a file the volume holds apart costs
    /// a refusal of a write that could have gone ahead, never a write that should have been refused.
    ///
    /// Where case is folded the key goes through the one-letter fold first, which joins `\u{df}`
    /// with `\u{1e9e}`: the map reads a refusal about either as about the other, so a writer to
    /// one is a second writer to the other.
    fn slot(&self, key: &str) -> String {
        // Where the volume could not be asked the slot is shared as it would be on a volume that
        // folds, since a reservation only refuses a second writer and a spelling that was not
        // reserved is a write nobody refused. Each segment is read under the answer for its own
        // directory.
        self.trust.refusal_spelling(key)
    }

    /// Look up only whole-segment ancestors, including the special root rules.
    fn revision_of(&self, key: &str) -> u64 {
        let key = self.slot(key);
        let key = key.as_str();
        let mut latest = self.versions.get("/").copied().unwrap_or(0);
        if !crate::trust::is_absolute_key(key) {
            latest = latest.max(self.versions.get("").copied().unwrap_or(0));
        }
        let mut ancestor = key;
        while !ancestor.is_empty() {
            latest = latest.max(self.versions.get(ancestor).copied().unwrap_or(0));
            let Some((parent, _)) = ancestor.rsplit_once('/') else {
                break;
            };
            ancestor = parent;
        }
        latest
    }

    /// Record every effect, including one that leaves the effective trust unchanged.
    fn record_change(&mut self, key: String) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        let slot = self.slot(&key);
        self.versions.insert(slot, self.revision);
        self.revision
    }
}

/// What the authority knew of one path at one moment: its revision, and how many `run` lines had
/// started. Numbers only; two stamps are compared for equality and nothing else is read from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub struct Stamp {
    revision: u64,
    programs: u64,
}

// What a contract may say about a stamp: its two numbers. Spec functions exist only for Verus, so a
// build has neither, and neither is a function of `Stamp`'s own.
#[cfg(verus_keep_ghost)]
verus! {
pub closed spec fn spec_revision_of(s: &Stamp) -> u64 {
    s.revision
}

pub closed spec fn spec_programs_of(s: &Stamp) -> u64 {
    s.programs
}
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl Stamp {
    /// Whether a write prepared at `self` may go ahead where the path is stamped `now`.
    ///
    /// The revision must be as it was in every case: a write over a file the authority was told
    /// of a change to is refused. The count of `run` lines is compared only where `person_asked`,
    /// since only then did somebody see a preview that a program starting meanwhile may have made
    /// untrue (TRUST-4). Where nobody was asked, a `run` line another delegate started between the
    /// stamp and the write voids nothing. Numbers are compared and nothing else is read.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r ==> spec_revision_of(&self) == spec_revision_of(&now),
            (r && person_asked) ==> spec_programs_of(&self) == spec_programs_of(&now),
            (spec_revision_of(&self) == spec_revision_of(&now) && !person_asked) ==> r,
            (spec_revision_of(&self) == spec_revision_of(&now)
                && spec_programs_of(&self) == spec_programs_of(&now)) ==> r,
    ))]
    pub fn still_holds(self, now: Stamp, person_asked: bool) -> bool {
        self.revision == now.revision && (!person_asked || self.programs == now.programs)
    }

    /// A person's vouch also requires the file's metadata token to match its preview.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == (spec_revision_of(&self) == spec_revision_of(&now)
                && (!person_asked || (spec_programs_of(&self) == spec_programs_of(&now) && preview_matches))),
    ))]
    pub(crate) fn vouch_still_holds(
        self,
        now: Stamp,
        person_asked: bool,
        preview_matches: bool,
    ) -> bool {
        self.still_holds(now, person_asked) && (!person_asked || preview_matches)
    }
}

#[derive(Debug)]
struct Shared {
    access: RwLock<()>,
    state: Mutex<State>,
    /// The tool each capture that is blocked entering the boundary right now was made inside.
    blocked: Mutex<Vec<Option<&'static str>>>,
}

/// Live authority. Cloning shares decisions; `snapshot` makes an independent record.
///
/// A handle may be rooted elsewhere than the map is ([`FileAuthority::rooted_at`]): a relative name
/// is then a path beneath that root, and every decision is still filed under the full path.
#[derive(Debug, Clone)]
pub struct FileAuthority {
    shared: Arc<Shared>,
    root: Option<Arc<str>>,
    waits: Arc<Mutex<Vec<Wait>>>,
    /// Named on every wait this handle is the one to record, by [`FileAuthority::tagged`].
    tool: Option<&'static str>,
}

/// A span during which one capture was blocked from entering the boundary, on the monotonic clock.
///
/// Two instants, which tool's call it was blocked inside (where the handle that recorded it was
/// told), and nothing else: no path, label or bytes, so it may be carried, summed and shown
/// without a release. Core reads neither field to decide anything; `tool` is carried for
/// `bravebot_agent::timing` to add up by name once the span is handed back.
#[derive(Debug, Clone, Copy)]
pub struct Wait {
    pub start: std::time::Instant,
    pub end: std::time::Instant,
    pub tool: Option<&'static str>,
}

impl FileAuthority {
    pub fn new(trust: TrustStore) -> Self {
        Self {
            shared: Arc::new(Shared {
                access: RwLock::new(()),
                state: Mutex::new(State {
                    trust,
                    active: BTreeSet::new(),
                    revision: 0,
                    programs: 0,
                    versions: BTreeMap::new(),
                }),
                blocked: Mutex::new(Vec::new()),
            }),
            root: None,
            waits: Arc::new(Mutex::new(Vec::new())),
            tool: None,
        }
    }

    /// This authority, deciding the same things, that records the waits of its own captures apart
    /// from every other handle's.
    ///
    /// For a delegate: the figure a turn reports is the time that turn waited, and a delegate's wait
    /// is not the wait of the turn that started it (DELEGATE-18). Untagged, whatever tag the handle
    /// it is made from carries: a delegate's own calls name their own tool as they run, and it
    /// begins with none of them under way.
    #[must_use]
    pub fn with_own_waits(&self) -> Self {
        Self {
            shared: self.shared.clone(),
            root: self.root.clone(),
            waits: Arc::new(Mutex::new(Vec::new())),
            tool: None,
        }
    }

    /// This handle, naming `tool` on every wait it is the one to record from here.
    ///
    /// For a turn to say which tool's call a capture is blocked inside while it dispatches one, so
    /// a session that waited on `write_file` and one that waited on `run` are not read as the same
    /// figure. The boundary stays shared: tagging a handle changes nothing about who excludes whom,
    /// only what is written beside a wait this one goes on to record.
    #[must_use]
    pub fn tagged(&self, tool: &'static str) -> Self {
        Self {
            shared: self.shared.clone(),
            root: self.root.clone(),
            waits: self.waits.clone(),
            tool: Some(tool),
        }
    }

    /// How many blocked spans this handle's log holds, to read what a stretch of work added with
    /// [`FileAuthority::waits_after`].
    pub fn wait_mark(&self) -> usize {
        self.log().len()
    }

    /// The spans recorded after `mark`, oldest first: every capture through this handle's log that
    /// was blocked entering the boundary since then.
    pub fn waits_after(&self, mark: usize) -> Vec<Wait> {
        self.log().iter().skip(mark).copied().collect()
    }

    /// Every span in this handle's log, for a delegate to hand back when it ends.
    pub fn all_waits(&self) -> Vec<Wait> {
        self.log().clone()
    }

    /// Add spans a delegate that this handle's holder joined was blocked for, so they reach the
    /// holder's own parent when the holder ends. Durations only.
    pub fn record_waits(&self, spans: impl IntoIterator<Item = Wait>) {
        self.log().extend(spans);
    }

    fn log(&self) -> std::sync::MutexGuard<'_, Vec<Wait>> {
        self.waits.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// The tool each capture that is blocked entering the boundary at this moment was made inside,
    /// `None` for one made outside a tagged call, one entry per blocked capture.
    ///
    /// A span is recorded in [`FileAuthority::waits_after`] only once its capture has entered, so
    /// this is the one way to see that a capture is blocked now. A caller that has to release the
    /// boundary only after a particular call has reached it reads this, rather than guessing how
    /// long the call takes. Tool names only: no path, label or bytes, and core reads nothing here
    /// to decide anything.
    pub fn blocked_now(&self) -> Vec<Option<&'static str>> {
        self.blocked_log().clone()
    }

    fn blocked_log(&self) -> std::sync::MutexGuard<'_, Vec<Option<&'static str>>> {
        self.shared
            .blocked
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// Run `enter`, which blocks until the boundary is free, naming this capture in
    /// [`FileAuthority::blocked_now`] for as long as it blocks and recording the span it blocked.
    fn blocked_while<T>(&self, enter: impl FnOnce() -> T) -> T {
        let from = std::time::Instant::now();
        self.blocked_log().push(self.tool);
        let entered = enter();
        {
            let mut blocked = self.blocked_log();
            if let Some(at) = blocked.iter().position(|tool| *tool == self.tool) {
                blocked.remove(at);
            }
        }
        self.waited(from);
        entered
    }

    fn waited(&self, start: std::time::Instant) {
        let end = std::time::Instant::now();
        self.log().push(Wait {
            start,
            end,
            tool: self.tool,
        });
    }

    /// This authority, with a relative name read beneath `root` instead of the map's own root.
    ///
    /// For a delegate working in a checkout (CHECKOUT-7): its gates name a file as the checkout's
    /// root-relative path, and the decision has to be filed under the checkout's full path, where
    /// the rules copied there are. The decisions are the same ones, shared; only the spelling of a
    /// relative name differs. `root` is absolute.
    #[must_use]
    pub fn rooted_at(&self, root: &str) -> Self {
        Self {
            shared: self.shared.clone(),
            root: Some(Arc::from(crate::trust::normalise(root))),
            waits: self.waits.clone(),
            tool: self.tool,
        }
    }

    /// This authority spelling relative names as the map does, whatever root it was given.
    #[must_use]
    pub fn unrooted(&self) -> Self {
        Self {
            shared: self.shared.clone(),
            root: None,
            waits: self.waits.clone(),
            tool: self.tool,
        }
    }

    /// `path` as this handle reads it: a relative name under the handle's root, and anything else as
    /// it stands.
    fn spelled<'a>(&self, path: &'a str) -> std::borrow::Cow<'a, str> {
        let Some(root) = &self.root else {
            return std::borrow::Cow::Borrowed(path);
        };
        let named = crate::trust::normalise(path);
        if crate::trust::is_absolute_key(&named) {
            return std::borrow::Cow::Owned(named);
        }
        std::borrow::Cow::Owned(match (root.as_ref(), named.as_str()) {
            (root, "") => root.to_string(),
            ("/", below) => format!("/{below}"),
            (root, below) => format!("{root}/{below}"),
        })
    }

    /// Say of `to` and everything beneath it what is said of `from` and everything beneath it.
    ///
    /// Moves no revision: no path beneath `to` has been read or written before this, so no earlier
    /// answer or approval is about one, and moving it would quarantine the output of a command a
    /// sibling delegate is running on a decision that changed nothing for it.
    pub fn copy_beneath(&self, from: &str, to: &str) {
        let mut state = self.state();
        let (from, to) = (self.spelled(from), self.spelled(to));
        state.trust.copy_beneath(&from, &to);
    }

    /// Drop the rules at or beneath `under`, keeping those that distrust a path, and say whether
    /// any were kept.
    pub fn withdraw_beneath(&self, under: &str) -> bool {
        let mut state = self.state();
        let under = self.spelled(under);
        state.trust.withdraw_beneath(&under)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        let (mut state, poisoned) = match self.shared.state.lock() {
            Ok(state) => (state, self.shared.access.is_poisoned()),
            Err(error) => (error.into_inner(), true),
        };
        if poisoned {
            let paths: Vec<String> = state
                .trust
                .keyed()
                .filter(|(_, integrity)| integrity.is_some())
                .map(|(path, _)| path.to_string())
                .collect();
            for path in paths {
                state.trust.distrust(&path);
            }
        }
        state
    }

    /// Order a capture or effect entry against every other participant.
    /// Never keep this guard across a prompt, model request or process wait.
    pub fn capture(&self) -> FileCapture<'_> {
        let guard = match self.shared.access.try_write() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(error)) => error.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => self.blocked_while(|| {
                self.shared
                    .access
                    .write()
                    .unwrap_or_else(|error| error.into_inner())
            }),
        };
        FileCapture {
            authority: self,
            _guard: guard,
        }
    }

    /// Order a capture that only reads against every effect, and against nothing else that reads.
    ///
    /// Bytes and their label are still taken within one boundary no effect can enter, so no reader
    /// captures replacement bytes under an earlier grant. What it gives up is the exclusion between
    /// readers, which protected nothing: a read publishes no decision and reserves no path, and the
    /// handle it returns cannot enter an effect. Never keep this guard across a prompt, model
    /// request or process wait.
    pub fn capture_shared(&self) -> SharedCapture<'_> {
        let guard = match self.shared.access.try_read() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(error)) => error.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => self.blocked_while(|| {
                self.shared
                    .access
                    .read()
                    .unwrap_or_else(|error| error.into_inner())
            }),
        };
        SharedCapture { _guard: guard }
    }

    pub fn snapshot(&self) -> TrustStore {
        self.state().trust.clone()
    }

    /// One question about one path, answered under the state lock.
    ///
    /// A gate asking about a path does not need a copy of every rule, and a gate that asks
    /// several times in a row would take one copy per question. See [`TrustStore::integrity_of`]
    /// for what the answer means.
    pub fn integrity_of(&self, path: &str) -> Option<Integrity> {
        self.state().trust.integrity_of(&self.spelled(path))
    }

    /// [`TrustStore::distrusted_by_a_redirection`] for `path` as the authority spells it.
    pub fn distrusted_by_a_redirection(&self, path: &str) -> bool {
        self.state()
            .trust
            .distrusted_by_a_redirection(&self.spelled(path))
    }

    pub fn integrity_of_or(&self, path: &str, assumed: Option<Integrity>) -> Option<Integrity> {
        self.state()
            .trust
            .integrity_of_or(&self.spelled(path), assumed)
    }

    pub fn integrity_beneath(&self, path: &str) -> Option<Integrity> {
        self.state().trust.integrity_beneath(&self.spelled(path))
    }

    pub fn integrity_beneath_or(&self, path: &str, assumed: Integrity) -> Integrity {
        self.state()
            .trust
            .integrity_beneath_or(&self.spelled(path), assumed)
    }

    pub fn is_trusted(&self, path: &str) -> bool {
        self.state().trust.is_trusted(&self.spelled(path))
    }

    /// The key `begin` and `publish` will file `path` under.
    ///
    /// For a caller keeping its own record of the effects it entered. Two spellings of one path are
    /// one key, so a caller comparing the names it was handed would enter a second effect on a path
    /// it is already writing and be refused by its own reservation. Two spellings differing only in
    /// case on a volume that folds are two keys and one reservation, so a second effect through the
    /// other spelling is refused. So are two spellings that are canonically equivalent, on any
    /// volume.
    pub fn key(&self, path: &str) -> String {
        self.state().trust.key(&self.spelled(path))
    }

    /// Changes even when a write leaves the effective label unchanged.
    pub fn revision(&self) -> u64 {
        self.state().revision
    }

    /// Record that a `run` line is starting, which may rewrite any file its programs can reach.
    ///
    /// Moves no revision: a revision moving would quarantine the output of every command running
    /// beside this one, on a decision that changed nothing about the trust map. A path a line
    /// names as a destination is revised on its own, by [`FileCapture::begin`]; this is for the
    /// files a program opens without the line naming them.
    pub fn note_program_started(&self) {
        let mut state = self.state();
        state.programs = state.programs.wrapping_add(1);
    }

    /// How many `run` lines have started, for a caller that wants to know whether another has
    /// since.
    pub fn programs_started(&self) -> u64 {
        self.state().programs
    }

    /// What is known of `path` now: its revision and how many `run` lines have started.
    ///
    /// Taken under one lock, so the two numbers describe the same moment. A file is the same file
    /// it was only while both are as they were: its revision moves when the authority is told of a
    /// write to it, and the count moves when a program starts that may have written it without
    /// anybody being told.
    pub fn stamp_of(&self, path: &str) -> Stamp {
        let state = self.state();
        let key = state.trust.key(&self.spelled(path));
        Stamp {
            revision: state.revision_of(&key),
            programs: state.programs,
        }
    }

    /// A poisoned boundary cannot validate an earlier command proof.
    pub fn is_current(&self, revision: u64) -> bool {
        !self.shared.access.is_poisoned()
            && !self.shared.state.is_poisoned()
            && self.revision() == revision
    }

    pub fn revision_of(&self, path: &str) -> u64 {
        let state = self.state();
        let key = state.trust.key(&self.spelled(path));
        state.revision_of(&key)
    }

    pub fn publish(&self, path: &str, integrity: Integrity) -> bool {
        let path = self.spelled(path);
        let path = path.as_ref();
        let mut state = self.state();
        let key = state.trust.key(path);
        if integrity == Integrity::Trusted && state.active.contains(&state.slot(&key)) {
            return false;
        }
        match integrity {
            Integrity::Trusted => state.trust.trust(path),
            Integrity::Untrusted => state.trust.distrust(path),
        }
        state.record_change(key);
        true
    }

    /// Distrust `path` unless a rule about it alone already does, saying whether anything changed.
    ///
    /// For a decision made again every time a run starts. Publishing one already in force would
    /// move the revision, and a command whose output is labelled by the revision it started at
    /// would have that output quarantined by a decision that changed nothing.
    pub fn distrust_unless_distrusted(&self, path: &str) -> bool {
        let path = self.spelled(path);
        let path = path.as_ref();
        let mut state = self.state();
        let key = state.trust.key(path);
        if state
            .trust
            .keyed()
            .any(|(ruled, integrity)| ruled == key && integrity == Some(Integrity::Untrusted))
        {
            return false;
        }
        state.trust.distrust(path);
        state.record_change(key);
        true
    }

    /// Called under `capture`, immediately before entering a filesystem effect.
    /// Refuses overlapping writers; no approval is held while waiting on another effect.
    fn begin(&self, path: &str) -> Option<FileEffect> {
        self.begin_all(&[path])
    }

    /// [`FileAuthority::begin`] for a file with more than one name (TRUST-4): the effect reserves
    /// and distrusts every name in `paths`, or none of them. One name held by another writer
    /// refuses the whole entry and changes nothing.
    fn begin_all(&self, paths: &[&str]) -> Option<FileEffect> {
        let mut state = self.state();
        let keys: Vec<String> = paths
            .iter()
            .map(|path| state.trust.key(&self.spelled(path)))
            .collect();
        let mut slots: Vec<String> = Vec::new();
        for key in &keys {
            let slot = state.slot(key);
            if state.active.contains(&slot) {
                return None;
            }
            if !slots.contains(&slot) {
                slots.push(slot);
            }
        }
        state.active.extend(slots);
        // What the map said of each name before any is distrusted, so a name a person had distrusted
        // is known to have been when the effect completes (TRUST-4).
        let before: Vec<Option<Integrity>> = keys
            .iter()
            .map(|key| state.trust.integrity_of(key))
            .collect();
        let mut entered: Vec<(String, u64, Option<Integrity>, bool)> = Vec::new();
        // Read before the loop below distrusts each name, which drops the record.
        let marked: Vec<String> = keys
            .iter()
            .filter(|key| state.trust.distrusted_by_a_redirection(key))
            .cloned()
            .collect();
        for (key, before) in keys.into_iter().zip(before) {
            if entered.iter().any(|(held, _, _, _)| *held == key) {
                continue;
            }
            // A trust a person gave this name is still theirs once the write completes, so it
            // is known here, before the entry replaces it (HOST-15).
            let decided = state.trust.trusted_by_a_decision(&key);
            state.trust.distrust(&key);
            let revision = state.record_change(key.clone());
            entered.push((key, revision, before, decided));
        }
        Some(FileEffect {
            authority: self.clone(),
            entered,
            marked,
            redirection: None,
            completed: false,
        })
    }
}

/// A capture boundary held against effect entry and successful publication.
pub struct FileCapture<'a> {
    authority: &'a FileAuthority,
    _guard: RwLockWriteGuard<'a, ()>,
}

/// A capture boundary shared with other readers and held against every effect.
///
/// Carries no way to enter an effect, so holding one cannot change a decision.
pub struct SharedCapture<'a> {
    _guard: RwLockReadGuard<'a, ()>,
}

impl FileCapture<'_> {
    pub fn revision(&self) -> u64 {
        self.authority.revision()
    }

    pub fn revision_of(&self, path: &str) -> u64 {
        self.authority.revision_of(path)
    }

    /// What is known of `path` now: its revision and how many `run` lines have started.
    pub fn stamp_of(&self, path: &str) -> Stamp {
        self.authority.stamp_of(path)
    }

    /// Reserve a path before releasing this boundary to perform a write.
    pub fn begin(&self, path: &str) -> Option<FileEffect> {
        self.authority.begin(path)
    }

    /// Reserve every name of one file before releasing this boundary to perform a write. Refused
    /// when any of them is held by another writer.
    pub fn begin_all(&self, paths: &[&str]) -> Option<FileEffect> {
        self.authority.begin_all(paths)
    }
}

/// Dropping an unfinished effect leaves explicit distrust, including after an I/O error.
pub struct FileEffect {
    authority: FileAuthority,
    /// Each name of the file the effect entered, with the revision its entry recorded, what the
    /// map said of it just before, and whether a person's decision trusted it by a rule of its own.
    entered: Vec<(String, u64, Option<Integrity>, bool)>,
    /// The names among `entered` a redirection had already made untrusted at the entry.
    marked: Vec<String>,
    /// Set for a `run` redirection, saying whether the file was readable before the line.
    redirection: Option<bool>,
    completed: bool,
}

impl FileEffect {
    /// Say this effect is a `run` redirection, so a name it leaves untrusted records that as the
    /// reason (TRUST-4). `readable` is whether the file could be read before the line: one that
    /// could not was not made unreadable by the redirection.
    pub fn by_a_redirection(mut self, readable: bool) -> Self {
        self.redirection = Some(readable);
        self
    }

    /// Whether leaving `key` untrusted is to be recorded as the redirection's doing.
    fn redirected(&self, key: &str) -> bool {
        self.redirection
            .is_some_and(|readable| readable || self.marked.iter().any(|held| held == key))
    }

    pub fn complete(self, integrity: Integrity) {
        self.complete_keeping(integrity, &[], integrity);
    }

    /// [`FileEffect::complete`] for a write that put a new file at the name written, so the names
    /// in `kept`, hard links of the file that was replaced, still hold its old bytes. Each of them
    /// is completed as if `kept_integrity` had been written to it, which the caller gives as the
    /// integrity those bytes had: it is never trusted as the name written, and a trusted one gets
    /// what the rules over its directory say (TRUST-4).
    pub fn complete_keeping(
        mut self,
        integrity: Integrity,
        kept: &[&str],
        kept_integrity: Integrity,
    ) {
        // Held by its own handle, so the names can be asked about the effect while it is held.
        let authority = self.authority.clone();
        let _access = authority.capture();
        let mut state = authority.state();
        let kept: Vec<String> = kept
            .iter()
            .map(|path| state.trust.key(&self.authority.spelled(path)))
            .collect();
        // Every name is judged before any is recorded, so one name's record does not move the
        // revision another is compared with.
        //
        // The name the write was made through (the first) is trusted as it always was. Another
        // name of the file is given what the rules over its directory say and no more: the yes to
        // the write was about the first name, so a link or a second path inside a directory the
        // map distrusts stays distrusted (an exact trust rule would outrank the directory's), and
        // one inside a directory nobody ruled on is left undecided, which grants it nothing and
        // does not lower a read through the first name (TRUST-4). A name the map distrusted before
        // the effect entered, by a rule of its own or its directory's, is distrusted afterwards: the
        // entry replaced that rule with the effect's own, and the yes to the write was not about
        // this name.
        let mut settled: Vec<(&str, Option<Integrity>, bool)> = Vec::new();
        for (position, (key, revision, before, decided)) in self.entered.iter().enumerate() {
            let slot = state.slot(key);
            state.active.remove(&slot);
            let decision = completed_integrity(
                integrity,
                kept_integrity,
                kept.contains(key),
                position,
                state.revision_of(key) > *revision,
                *before,
                state.trust.integrity_of(parent_key(key)),
            );
            settled.push((key, decision, *decided));
        }
        for (key, decision, decided) in settled {
            let write_made = trusted_by_the_write(decision, decided);
            match decision {
                Some(Integrity::Trusted) if write_made => state.trust.trust_written(key),
                Some(Integrity::Trusted) => state.trust.trust(key),
                Some(Integrity::Untrusted) => {
                    state.trust.distrust(key);
                    if self.redirected(key) {
                        state.trust.mark_redirected(key);
                    }
                }
                None => state.trust.undecide(key),
            }
            state.record_change(key.to_string());
        }
        self.completed = true;
    }
}

/// What one name of a completed effect is recorded as (TRUST-4): `integrity` is what was written
/// through the first name, `kept_integrity` what the names in `kept` still hold, `position` the
/// name's place among the names the effect entered, `revision_moved` whether the name was changed
/// after the entry, `before` what the map said of it before the entry, and `parent` what the map
/// says of its directory. `None` leaves the name undecided.
///
/// A kept name is trusted only where the bytes it holds were trusted and its directory's rule
/// trusts it, so it never takes the trust of the name written. Untrusted bytes, and a name changed
/// after the entry, are distrusted. The name written is trusted where its bytes were. Any other
/// name the map distrusted before the entry stays distrusted, and the rest get their directory's
/// rule.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        (is_kept && r == Some(Integrity::Trusted))
            ==> (kept_integrity == Integrity::Trusted && parent == Some(Integrity::Trusted)),
        (if is_kept { kept_integrity } else { integrity }) == Integrity::Untrusted
            ==> r == Some(Integrity::Untrusted),
        revision_moved ==> r == Some(Integrity::Untrusted),
        (!is_kept && position == 0 && integrity == Integrity::Trusted && !revision_moved)
            ==> r == Some(Integrity::Trusted),
        ((is_kept || position != 0)
            && (if is_kept { kept_integrity } else { integrity }) == Integrity::Trusted
            && !revision_moved
            && before == Some(Integrity::Untrusted))
            ==> r == Some(Integrity::Untrusted),
        ((is_kept || position != 0)
            && (if is_kept { kept_integrity } else { integrity }) == Integrity::Trusted
            && !revision_moved
            && before != Some(Integrity::Untrusted))
            ==> r == parent,
))]
fn completed_integrity(
    integrity: Integrity,
    kept_integrity: Integrity,
    is_kept: bool,
    position: usize,
    revision_moved: bool,
    before: Option<Integrity>,
    parent: Option<Integrity>,
) -> Option<Integrity> {
    let held = if is_kept { kept_integrity } else { integrity };
    if held == Integrity::Untrusted {
        return Some(Integrity::Untrusted);
    }
    if revision_moved {
        return Some(Integrity::Untrusted);
    }
    if position == 0 && !is_kept {
        return Some(Integrity::Trusted);
    }
    if let Some(Integrity::Untrusted) = before {
        return Some(Integrity::Untrusted);
    }
    parent
}

/// Whether the trust a completed effect records for a name is one the write made (HOST-15):
/// `decision` is what `completed_integrity` gave the name, and `decided` whether a person's
/// decision trusted it by a rule of its own before the effect entered.
///
/// A trust is the write's only where the name is trusted and no decision already trusted it, so a
/// trust a person gave stays theirs and is shown to a paired device's ceiling. A name that is not
/// trusted holds no trust to mark.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == (decision == Some(Integrity::Trusted) && !decided),
))]
fn trusted_by_the_write(decision: Option<Integrity>, decided: bool) -> bool {
    if let Some(Integrity::Trusted) = decision {
        return !decided;
    }
    false
}

/// The directory a key is in, as a key: what decides the key where no rule is written about it.
fn parent_key(key: &str) -> &str {
    match key.rsplit_once('/') {
        Some(("", _)) => "/",
        Some((parent, _)) => parent,
        None => "",
    }
}

impl Drop for FileEffect {
    fn drop(&mut self) {
        if !self.completed {
            let mut state = self.authority.state();
            for (key, _, _, _) in &self.entered {
                let slot = state.slot(key);
                state.active.remove(&slot);
                state.trust.distrust(key);
                if self.redirected(key) {
                    state.trust.mark_redirected(key);
                }
                state.record_change(key.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TRUST-4: the revision is compared for every write, and the count of `run` lines only where a
    /// person was asked. The four cases are told apart by moving the revision and the count
    /// separately, so a comparison of either alone, of both for everyone, or of neither for the
    /// unasked case each fails one row.
    #[test]
    fn a_stamp_holds_by_revision_and_by_run_lines_only_where_a_person_was_asked() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        let stamped = authority.stamp_of("a.txt");
        assert!(stamped.still_holds(authority.stamp_of("a.txt"), true));
        assert!(stamped.still_holds(authority.stamp_of("a.txt"), false));

        authority.note_program_started();
        let after_a_line = authority.stamp_of("a.txt");
        assert!(
            !stamped.still_holds(after_a_line, true),
            "a line started while a person was asked did not void the answer"
        );
        assert!(
            stamped.still_holds(after_a_line, false),
            "a line started voided a write nobody was asked about"
        );

        authority.publish("a.txt", Integrity::Untrusted);
        let after_a_write = authority.stamp_of("a.txt");
        for person_asked in [true, false] {
            assert!(
                !stamped.still_holds(after_a_write, person_asked),
                "a moved revision did not void the write, person_asked {person_asked}"
            );
        }
    }

    /// A capture that had to wait for another guard records how long, and one that did not records
    /// nothing. Rejects an implementation that times every capture (a figure for a free boundary
    /// would be noise) and one that records nothing.
    #[test]
    fn a_blocked_capture_records_its_wait_and_a_free_one_does_not() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        let mark = authority.wait_mark();
        drop(authority.capture());
        drop(authority.capture_shared());
        assert!(
            authority.waits_after(mark).is_empty(),
            "a capture that was not blocked was recorded"
        );

        let held = authority.capture();
        let hold = std::time::Duration::from_millis(60);
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| drop(authority.capture()));
            let reader = scope.spawn(|| drop(authority.capture_shared()));
            std::thread::sleep(hold);
            drop(held);
            waiter.join().unwrap();
            reader.join().unwrap();
        });
        let waits = authority.waits_after(mark);
        assert_eq!(waits.len(), 2, "{waits:?}");
        for wait in &waits {
            assert!(
                wait.end.duration_since(wait.start) >= hold / 2,
                "the span is shorter than the time the guard was held: {wait:?}"
            );
        }
        assert_eq!(authority.all_waits().len(), 2);
        assert_eq!(authority.wait_mark(), mark + 2);
    }

    /// A capture is named in `blocked_now` with the tool its handle is tagged for from the moment
    /// it starts to block until it enters, and a capture that was not blocked is never named. Rejects
    /// an implementation that names every capture, one that never removes a name once the capture
    /// has entered, and one that drops the tag.
    #[test]
    fn a_blocked_capture_is_named_with_its_tool_until_it_enters() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        drop(authority.tagged("read_file").capture());
        assert!(
            authority.blocked_now().is_empty(),
            "a free capture was named"
        );

        let held = authority.capture();
        std::thread::scope(|scope| {
            let reading = authority.tagged("read_file");
            let writing = authority.tagged("write_file");
            let reader = scope.spawn(move || drop(reading.capture_shared()));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while authority.blocked_now() != [Some("read_file")] {
                assert!(
                    std::time::Instant::now() < deadline,
                    "{:?}",
                    authority.blocked_now()
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let writer = scope.spawn(move || drop(writing.capture()));
            while authority.blocked_now().len() != 2 {
                assert!(
                    std::time::Instant::now() < deadline,
                    "{:?}",
                    authority.blocked_now()
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let mut named = authority.blocked_now();
            named.sort();
            assert_eq!(named, [Some("read_file"), Some("write_file")]);
            drop(held);
            reader.join().unwrap();
            writer.join().unwrap();
        });
        assert!(
            authority.blocked_now().is_empty(),
            "a capture that had entered was still named"
        );
    }

    /// A handle with its own log shares the boundary and not the record, so a delegate's waits are
    /// not read as the waits of the turn that started it until they are handed back.
    #[test]
    fn a_handle_with_its_own_log_keeps_its_waits_apart() {
        let parent = FileAuthority::new(TrustStore::new("/work"));
        let child = parent.with_own_waits();
        let held = parent.capture();
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| drop(child.capture()));
            std::thread::sleep(std::time::Duration::from_millis(30));
            drop(held);
            waiter.join().unwrap();
        });
        assert_eq!(child.all_waits().len(), 1, "the boundary was not shared");
        assert!(parent.all_waits().is_empty(), "the child's wait leaked");
        parent.record_waits(child.all_waits());
        assert_eq!(parent.all_waits().len(), 1);
    }

    /// Ancestor decisions invalidate previews; sibling and descendant decisions do not.
    #[test]
    fn path_revisions_follow_whole_segment_ancestors() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        for path in ["/", ".", "src", "src-other", "src/file", "src/child"] {
            authority.publish(path, Integrity::Untrusted);
        }
        for (path, expected) in [
            ("/elsewhere", 1),
            ("other", 2),
            ("src", 3),
            ("src-other/file", 4),
            ("./src/file", 5),
            ("src/child/file", 6),
            ("src/childish", 3),
        ] {
            assert_eq!(authority.revision_of(path), expected, "{path}");
        }
        // A newer, less-specific decision still invalidates the file's preview.
        authority.publish(".", Integrity::Untrusted);
        assert_eq!(authority.revision_of("src/file"), 7);

        let relative = FileAuthority::new(TrustStore::new(""));
        relative.publish("", Integrity::Untrusted);
        assert_eq!(relative.revision_of("file"), 1);
        assert_eq!(relative.revision_of("/file"), 0);
        relative.publish("/", Integrity::Untrusted);
        assert_eq!(relative.revision_of("file"), 2);
        assert_eq!(relative.revision_of("/file"), 2);
    }

    /// One untrusted file does not taint its siblings, and one trusted file does not vouch for
    /// them: a directory marked by a write nobody was asked about would turn a single fetched page
    /// into a project the next turn may no longer edit, and the reverse would hand a whole tree
    /// the trust of the one file written into it.
    ///
    /// Through the effect a live write completes, which is the route every write in the workspace
    /// takes. The rows of TRUST-4's table that agree with the tree are pinned in `policy`, through
    /// the same effect.
    #[test]
    fn a_completed_write_records_the_file_and_no_directory_above_it() {
        for (tree, written) in [
            (Integrity::Trusted, Integrity::Untrusted),
            (Integrity::Untrusted, Integrity::Trusted),
        ] {
            let authority = FileAuthority::new(TrustStore::new("/work"));
            authority.publish(".", tree);

            let effect = authority.capture().begin("src/a.rs").unwrap();
            effect.complete(written);

            let trust = authority.snapshot();
            assert_eq!(
                trust.keyed().collect::<Vec<_>>(),
                vec![("/work", Some(tree)), ("/work/src/a.rs", Some(written))],
                "the write recorded a path other than the file it wrote: {tree:?} tree, {written:?} write"
            );
            // What that record means to a later read: neither the directory the file is in nor a
            // file beside it has a rule of its own, so both still answer with the tree's.
            for path in ["src", "src/b.rs"] {
                assert_eq!(
                    trust.integrity_of(path),
                    Some(tree),
                    "{path} took the trust of a write to src/a.rs: {tree:?} tree, {written:?} write"
                );
            }
        }
    }

    /// A completed write must respect a newer ancestor decision, without distrusting siblings.
    #[test]
    fn completion_observes_ancestor_decisions_but_not_sibling_decisions() {
        for (changed, trusted) in [("src", false), ("/", false), ("src-other", true)] {
            let authority = FileAuthority::new(TrustStore::new("/work"));
            let effect = authority.capture().begin("src/file").unwrap();
            authority.publish(changed, Integrity::Untrusted);
            effect.complete(Integrity::Trusted);
            assert_eq!(
                authority.snapshot().is_trusted("src/file"),
                trusted,
                "{changed}"
            );
        }
    }

    /// A writer that enters under two names of one file (TRUST-4) holds both: a second writer
    /// through either is refused, an entry refused for one name reserves none of the others, and
    /// an untrusted completion leaves every name untrusted. Rejects an entry that reserves only the
    /// first name, one that reserves the names before it finds a held one, and a completion that
    /// trusts or distrusts only the first.
    #[test]
    fn a_writer_under_two_names_reserves_and_distrusts_both() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        authority.publish("src", Integrity::Trusted);

        let held = authority.capture().begin_all(&["src/a", "src/b"]).unwrap();
        assert!(authority.capture().begin("src/b").is_none());
        assert!(authority.capture().begin("src/a").is_none());
        assert!(authority.capture().begin_all(&["src/c", "src/b"]).is_none());
        drop(held);

        let free = authority.capture().begin("src/c");
        assert!(
            free.is_some(),
            "a refused entry reserved the names it passed"
        );
        drop(free);

        authority.publish("src", Integrity::Trusted);
        let effect = authority.capture().begin_all(&["src/a", "src/b"]).unwrap();
        effect.complete(Integrity::Untrusted);
        assert!(!authority.snapshot().is_trusted("src/a"));
        assert!(!authority.snapshot().is_trusted("src/b"));
        assert!(authority.capture().begin("src/b").is_some());
    }

    /// TRUST-4: a name a write left holding the old bytes is completed with their integrity. A
    /// trusted body does not trust it, and trusted old bytes give it what its directory's rules
    /// say, which is nothing where no rule covers it. A completion that gives every name the
    /// body's integrity trusts `src/b` after the first effect, and one that trusts a kept name as
    /// the name written trusts `docs/b` after the second.
    #[test]
    fn a_name_left_holding_the_old_bytes_is_completed_with_their_integrity() {
        let mut trust = TrustStore::new("/work");
        trust.trust("src");
        let authority = FileAuthority::new(trust);

        let effect = authority.capture().begin_all(&["src/a", "src/b"]).unwrap();
        effect.complete_keeping(Integrity::Trusted, &["src/b"], Integrity::Untrusted);
        let map = authority.snapshot();
        assert_eq!(map.integrity_of("src/a"), Some(Integrity::Trusted));
        assert_eq!(map.integrity_of("src/b"), Some(Integrity::Untrusted));

        let effect = authority.capture().begin_all(&["src/a", "docs/b"]).unwrap();
        effect.complete_keeping(Integrity::Trusted, &["docs/b"], Integrity::Trusted);
        assert_eq!(authority.snapshot().integrity_of("docs/b"), None);
    }

    /// A completed write over a file a person trusted by a rule of its own leaves that trust a
    /// decision, and over a file nobody trusted leaves one a write made (HOST-15). Rejects a
    /// completion that marks every trust it leaves as a write's.
    #[test]
    fn a_write_over_a_file_a_person_trusted_leaves_their_trust_a_decision() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        authority.publish("kept.md", Integrity::Trusted);

        let effect = authority.capture().begin_all(&["kept.md"]).unwrap();
        effect.complete(Integrity::Trusted);
        let effect = authority.capture().begin_all(&["fresh.md"]).unwrap();
        effect.complete(Integrity::Trusted);

        let map = authority.snapshot();
        assert_eq!(map.integrity_of("kept.md"), Some(Integrity::Trusted));
        assert!(map.trusted_by_a_decision(&map.key("kept.md")));
        assert_eq!(map.integrity_of("fresh.md"), Some(Integrity::Trusted));
        assert!(map.trusted_by_a_write(&map.key("fresh.md")));
    }

    /// A completed trusted write trusts the name it was made through and gives every other name
    /// of the file no more than the rules over its directory give (TRUST-4). A link inside a
    /// distrusted directory stays distrusted: an exact trust rule on the link would outrank the
    /// directory's rule, so the file would read as trusted through it. Rejects a completion that
    /// trusts every entered key, and one that distrusts every other name whatever its directory
    /// says (a link in a trusted directory would then never be trusted).
    #[test]
    fn a_trusted_write_does_not_lift_another_name_out_of_a_distrusted_directory() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        authority.publish(".", Integrity::Trusted);
        authority.publish("vendor", Integrity::Untrusted);

        let effect = authority
            .capture()
            .begin_all(&["src/a", "vendor/link", "docs/link"])
            .unwrap();
        effect.complete(Integrity::Trusted);

        let map = authority.snapshot();
        assert_eq!(map.integrity_of("src/a"), Some(Integrity::Trusted));
        assert_eq!(
            map.integrity_of("vendor/link"),
            Some(Integrity::Untrusted),
            "a name inside a distrusted directory was trusted by a write through another name"
        );
        assert_eq!(
            map.integrity_of("docs/link"),
            Some(Integrity::Trusted),
            "a name in a trusted directory was not given that trust"
        );

        // The reverse: the write is made through the name inside the distrusted directory. That
        // name is the one the write was approved for, and the name in the trusted directory is
        // trusted only because its own directory is.
        let authority = FileAuthority::new(TrustStore::new("/work"));
        authority.publish(".", Integrity::Trusted);
        authority.publish("vendor", Integrity::Untrusted);
        let effect = authority
            .capture()
            .begin_all(&["vendor/a", "src/link", "vendor/second"])
            .unwrap();
        effect.complete(Integrity::Trusted);
        let map = authority.snapshot();
        assert_eq!(map.integrity_of("src/link"), Some(Integrity::Trusted));
        assert_eq!(
            map.integrity_of("vendor/second"),
            Some(Integrity::Untrusted),
            "a second name inside the distrusted directory was trusted"
        );
    }

    /// A trusted write completed through one name keeps an exact distrust on another name of the
    /// file, and an effect dropped without completing leaves every name distrusted and releases
    /// its reservations (TRUST-4). Rejects a completion that gives the other name what its
    /// directory says, and a drop that distrusts only the first name.
    #[test]
    fn an_exact_distrust_on_another_name_survives_completion_and_a_drop_distrusts_every_name() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        authority.publish(".", Integrity::Trusted);
        authority.publish("docs/link", Integrity::Untrusted);

        let effect = authority
            .capture()
            .begin_all(&["a.txt", "docs/link"])
            .unwrap();
        effect.complete(Integrity::Trusted);
        let map = authority.snapshot();
        assert_eq!(map.integrity_of("a.txt"), Some(Integrity::Trusted));
        assert_eq!(
            map.integrity_of("docs/link"),
            Some(Integrity::Untrusted),
            "a trusted write through a.txt lifted the distrust of docs/link"
        );

        // A name nobody had a rule against is still given its directory's trust.
        let effect = authority
            .capture()
            .begin_all(&["b.txt", "docs/other"])
            .unwrap();
        effect.complete(Integrity::Trusted);
        assert_eq!(
            authority.snapshot().integrity_of("docs/other"),
            Some(Integrity::Trusted)
        );

        // Dropped before completing: every name is distrusted and none stays reserved.
        authority.publish("c.txt", Integrity::Trusted);
        authority.publish("docs/third", Integrity::Trusted);
        let effect = authority
            .capture()
            .begin_all(&["c.txt", "docs/third"])
            .unwrap();
        assert!(authority.capture().begin("docs/third").is_none());
        drop(effect);
        let map = authority.snapshot();
        assert_eq!(map.integrity_of("c.txt"), Some(Integrity::Untrusted));
        assert_eq!(map.integrity_of("docs/third"), Some(Integrity::Untrusted));
        assert!(authority.capture().begin("docs/third").is_some());
    }

    /// A handle rooted in a checkout files a relative name under the checkout and leaves the
    /// working directory's own rule for the same name as it was (CHECKOUT-7, CHECKOUT-8).
    #[test]
    fn a_rooted_handle_files_a_relative_name_under_its_root() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        authority.publish(".", Integrity::Trusted);
        authority.copy_beneath("", "/state/c1");
        let rooted = authority.rooted_at("/state/c1");

        rooted.publish("src/a.rs", Integrity::Untrusted);

        assert_eq!(rooted.integrity_of("src/a.rs"), Some(Integrity::Untrusted));
        assert_eq!(rooted.key("src/a.rs"), "/state/c1/src/a.rs");
        assert_eq!(rooted.key(""), "/state/c1");
        assert_eq!(rooted.key("/work/src/a.rs"), "/work/src/a.rs");
        assert_eq!(
            authority.integrity_of("src/a.rs"),
            Some(Integrity::Trusted),
            "a write in the checkout distrusted the working directory's file"
        );
        assert_eq!(
            authority.integrity_of("/state/c1/src/a.rs"),
            Some(Integrity::Untrusted),
            "the decision was not filed under the checkout's full path"
        );
        assert_eq!(rooted.unrooted().key("src/a.rs"), "/work/src/a.rs");
    }

    /// Whitespace at an end of a name is part of it under a checkout's root too, so a name made of
    /// it is a file in the checkout and not the checkout itself, and a root that ends in it is a
    /// directory of its own.
    #[test]
    fn a_rooted_handle_keeps_whitespace_at_the_end_of_a_name_and_of_its_root() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        let rooted = authority.rooted_at("/state/c1");

        assert_eq!(rooted.key("./ "), "/state/c1/ ");
        assert_eq!(rooted.key("a.md "), "/state/c1/a.md ");
        assert_eq!(rooted.key(" a.md"), "/state/c1/ a.md");
        assert_eq!(rooted.key(""), "/state/c1");

        rooted.publish("./ ", Integrity::Trusted);
        assert_eq!(
            rooted.integrity_of("attacker.md"),
            None,
            "a rule about a file named with whitespace decided the checkout"
        );

        let spaced = authority.rooted_at("/state/c1 ");
        assert_eq!(spaced.key("a.md"), "/state/c1 /a.md");
        assert_eq!(spaced.key(""), "/state/c1 ");
    }

    /// On a volume that folds case, untrusted bytes written through one spelling of a file are
    /// read as untrusted under every spelling, whichever spelling the earlier trusted write used
    /// and whichever sorts first.
    #[test]
    fn an_untrusted_write_through_another_spelling_is_read_untrusted_under_both() {
        for (trusted, untrusted) in [
            ("Docs/a.md", "docs/a.md"),
            ("docs/a.md", "Docs/a.md"),
            ("README.md", "readme.md"),
        ] {
            let mut trust = TrustStore::new("/ws").folding_case(true);
            trust.trust(".");
            let authority = FileAuthority::new(trust);

            let effect = authority.capture().begin(trusted).unwrap();
            effect.complete(Integrity::Trusted);
            let effect = authority.capture().begin(untrusted).unwrap();
            effect.complete(Integrity::Untrusted);

            for spelling in [trusted, untrusted] {
                assert_eq!(
                    authority.integrity_of(spelling),
                    Some(Integrity::Untrusted),
                    "{spelling} read as trusted after untrusted bytes were written as {untrusted}"
                );
            }
        }
    }

    /// A writer through another spelling of a path being written is a second writer to that path
    /// on a volume that folds case, and is refused as one. Where the volume keeps the spellings
    /// apart they are two files, and each takes a writer of its own.
    #[test]
    fn a_second_writer_through_another_spelling_is_refused_while_the_first_is_open() {
        for folds in [true, false] {
            let authority = FileAuthority::new(TrustStore::new("/ws").folding_case(folds));

            let first = authority.capture().begin("Docs/a.md").unwrap();
            let second = authority.capture().begin("docs/a.md");
            assert_eq!(
                second.is_none(),
                folds,
                "folds case: {folds}, a second writer through docs/a.md while Docs/a.md is open"
            );
            drop(second);
            first.complete(Integrity::Trusted);
            assert!(authority.capture().begin("docs/a.md").is_some());
        }
    }

    /// `\u{df}` and `\u{1e9e}` are one name to the one-letter fold the map decides a trust and a
    /// refusal by, and two to the full fold alone. Where the volume folds case a writer through one
    /// is a second writer to the other (TRUST-4); where it keeps names apart they are two files.
    #[test]
    fn a_second_writer_through_the_other_sharp_s_is_refused_while_the_first_is_open() {
        for folds in [true, false] {
            for (first, second) in [
                ("docs/cla\u{1e9e}.md", "docs/cla\u{df}.md"),
                ("docs/cla\u{df}.md", "docs/cla\u{1e9e}.md"),
            ] {
                let authority = FileAuthority::new(TrustStore::new("/ws").folding_case(folds));
                let open = authority.capture().begin(first).unwrap();
                let refused = authority.capture().begin(second).is_none();
                assert_eq!(
                    refused, folds,
                    "folds case: {folds}, a second writer through {second} while {first} is open"
                );
                open.complete(Integrity::Trusted);
            }
        }
    }

    /// A decision made through another spelling of a path moves that path's revision on a volume
    /// that folds case, so an approval given for the path does not outlive it. A volume that keeps
    /// the spellings apart moves nothing for the other file.
    #[test]
    fn a_decision_through_another_spelling_moves_the_revision_of_the_path() {
        for folds in [true, false] {
            let mut trust = TrustStore::new("/ws").folding_case(folds);
            trust.trust(".");
            let authority = FileAuthority::new(trust);

            let approved_at = authority.revision_of("docs/a.md");
            let effect = authority.capture().begin("Docs/a.md").unwrap();
            effect.complete(Integrity::Trusted);
            assert_eq!(
                authority.revision_of("docs/a.md") != approved_at,
                folds,
                "folds case: {folds}, a write to Docs/a.md"
            );
            let approved_at = authority.revision_of("docs/a.md");
            authority.publish("DOCS", Integrity::Untrusted);
            assert_eq!(
                authority.revision_of("docs/a.md") != approved_at,
                folds,
                "folds case: {folds}, a decision about DOCS"
            );
        }
    }

    /// Untrusted bytes written through one form of a name are read as untrusted under every
    /// canonically equivalent form, whichever form an earlier trusted write used, on a volume that
    /// folds case and on one that does not. The map is not told whether the volume opens a file
    /// under both, so the refusal reaches both.
    #[test]
    fn an_untrusted_write_through_an_equivalent_spelling_is_read_untrusted_under_both() {
        for folds in [false, true] {
            for (trusted, untrusted) in [
                ("docs/cafe\u{301}.md", "docs/caf\u{e9}.md"),
                ("docs/caf\u{e9}.md", "docs/cafe\u{301}.md"),
            ] {
                let mut trust = TrustStore::new("/ws").folding_case(folds);
                trust.trust(".");
                let authority = FileAuthority::new(trust);

                let effect = authority.capture().begin(trusted).unwrap();
                effect.complete(Integrity::Trusted);
                let effect = authority.capture().begin(untrusted).unwrap();
                effect.complete(Integrity::Untrusted);

                for spelling in [trusted, untrusted] {
                    assert_eq!(
                        authority.integrity_of(spelling),
                        Some(Integrity::Untrusted),
                        "folds case {folds}: {spelling} read as trusted after untrusted bytes were written as {untrusted}"
                    );
                }
            }
        }
    }

    /// A writer through another form of a name being written is refused as a second writer to it,
    /// on every volume: the reservation only refuses, so a volume that holds the two forms apart
    /// loses a write that could have gone ahead and a volume that does not never takes two writers
    /// to one file. A name that differs by more than its form takes a writer of its own.
    #[test]
    fn a_second_writer_through_an_equivalent_spelling_is_refused_while_the_first_is_open() {
        for folds in [false, true] {
            let authority = FileAuthority::new(TrustStore::new("/ws").folding_case(folds));

            let first = authority.capture().begin("docs/cafe\u{301}.md").unwrap();
            let second = authority.capture().begin("docs/caf\u{e9}.md");
            assert!(
                second.is_none(),
                "folds case {folds}: a second writer through the precomposed form was let in"
            );
            drop(second);
            for other in ["docs/cafe.md", "docs/cafe\u{300}.md", "docs/caf\u{e8}.md"] {
                assert!(
                    authority.capture().begin(other).is_some(),
                    "folds case {folds}: {other} was refused as a writer to the name written"
                );
            }
            first.complete(Integrity::Trusted);
            assert!(authority.capture().begin("docs/caf\u{e9}.md").is_some());
        }
    }

    /// A decision made through one form of a name moves the revision of the path under every
    /// canonically equivalent form, so an approval given for the path does not outlive it, and
    /// moves nothing for a name that only looks alike.
    #[test]
    fn a_decision_through_an_equivalent_spelling_moves_the_revision_of_the_path() {
        for folds in [false, true] {
            let mut trust = TrustStore::new("/ws").folding_case(folds);
            trust.trust(".");
            let authority = FileAuthority::new(trust);

            let approved_at = authority.revision_of("docs/caf\u{e9}.md");
            let alike_approved_at = authority.revision_of("docs/cafe.md");
            let effect = authority.capture().begin("docs/cafe\u{301}.md").unwrap();
            effect.complete(Integrity::Trusted);
            assert_ne!(
                authority.revision_of("docs/caf\u{e9}.md"),
                approved_at,
                "folds case {folds}: a write to the decomposed form left an approval for the precomposed one standing"
            );
            assert_eq!(
                authority.revision_of("docs/cafe.md"),
                alike_approved_at,
                "folds case {folds}: a write to docs/cafe\u{301}.md moved the revision of docs/cafe.md"
            );

            let approved_at = authority.revision_of("docs/caf\u{e9}.md");
            authority.publish("DOCS/cafe\u{301}.md", Integrity::Untrusted);
            assert_eq!(
                authority.revision_of("docs/caf\u{e9}.md") != approved_at,
                folds,
                "folds case {folds}: a decision about DOCS/cafe\u{301}.md"
            );
        }
    }

    /// Making the copy moves no revision, since nothing beneath the checkout has been read.
    #[test]
    fn copying_a_subtree_moves_no_revision() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        authority.publish(".", Integrity::Trusted);
        let before = authority.revision();
        authority.copy_beneath("", "/state/c1");
        assert_eq!(authority.revision(), before);
        assert!(!authority.withdraw_beneath("/state/c1"));
        assert_eq!(authority.revision(), before);
    }

    /// Readers hold the boundary together. A second reader that waited for the first would make
    /// the reads of a round take turns again.
    #[test]
    fn readers_hold_the_boundary_at_the_same_time() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        let first = authority.capture_shared();
        let (sent, received) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _second = authority.capture_shared();
                sent.send(()).unwrap();
            });
            let arrived = received.recv_timeout(std::time::Duration::from_secs(5));
            drop(first);
            assert!(arrived.is_ok(), "a second reader waited for the first");
        });
    }

    /// A reader keeps an effect from entering until it is done, so no reader captures replacement
    /// bytes under an earlier grant. A shared capture that took no lock lets the effect in at once.
    #[test]
    fn an_effect_cannot_enter_while_a_reader_holds_the_boundary() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        let reader = authority.capture_shared();
        let (entered, noticed) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let effect = authority.capture().begin("src/a.rs").expect("a free path");
                entered.send(()).unwrap();
                effect.complete(Integrity::Trusted);
            });
            let early = noticed.recv_timeout(std::time::Duration::from_millis(300));
            drop(reader);
            let late = noticed.recv_timeout(std::time::Duration::from_secs(5));
            assert!(
                early.is_err(),
                "an effect entered while a reader held the boundary"
            );
            assert!(
                late.is_ok(),
                "the effect never entered once the reader was done"
            );
        });
    }

    /// A volume that could not be asked about case may hold `.env` and `.ENV` as one file, so a
    /// second writer under the other spelling is refused, as it is where the volume is known to fold.
    /// Where the volume is known to hold them apart, it is two files and the second writer enters.
    #[test]
    fn a_second_writer_is_refused_under_the_other_case_where_the_volume_could_not_be_asked() {
        use crate::trust::CaseFolding;
        for (case, refused) in [
            (CaseFolding::Keeps, false),
            (CaseFolding::Folds, true),
            (CaseFolding::Unknown, true),
        ] {
            let authority = FileAuthority::new(TrustStore::new("/ws").with_case_folding(case));
            let first = authority.capture().begin(".env");
            assert!(first.is_some(), "{case:?}");
            assert_eq!(
                authority.capture().begin(".ENV").is_none(),
                refused,
                "{case:?}: a second writer under the other case"
            );
        }
    }

    /// A second writer is refused under the other case only where the directory the name is looked
    /// up in folds. Rejects reading the root's answer for every segment in `slot`.
    #[test]
    fn a_slot_is_shared_by_the_answer_for_each_directory() {
        use crate::trust::{CaseFolding, CaseSource, DirectoryCase};
        struct Dirs(CaseFolding, CaseFolding);
        impl DirectoryCase for Dirs {
            fn folding_in(&self, directory: &str) -> CaseFolding {
                if directory == "/ws/D" { self.1 } else { self.0 }
            }
        }
        for (root, child, refused) in [
            (CaseFolding::Keeps, CaseFolding::Folds, true),
            (CaseFolding::Folds, CaseFolding::Keeps, false),
        ] {
            let source = CaseSource::asked(Dirs(root, child));
            let authority = FileAuthority::new(TrustStore::new("/ws").with_case_source(source));
            let first = authority.capture().begin("D/.env");
            assert!(first.is_some());
            assert_eq!(
                authority.capture().begin("D/.ENV").is_none(),
                refused,
                "{root:?} {child:?}"
            );
        }
    }

    /// An effect entering keeps a reader out until it has published its distrust, so the reader
    /// reads the path under the decision the effect made.
    #[test]
    fn a_reader_cannot_capture_while_an_effect_holds_the_boundary() {
        let authority = FileAuthority::new(TrustStore::new("/work"));
        let entering = authority.capture();
        let (captured, noticed) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _reader = authority.capture_shared();
                captured.send(()).unwrap();
            });
            let early = noticed.recv_timeout(std::time::Duration::from_millis(300));
            drop(entering);
            let late = noticed.recv_timeout(std::time::Duration::from_secs(5));
            assert!(
                early.is_err(),
                "a reader captured while an effect held the boundary"
            );
            assert!(
                late.is_ok(),
                "the reader never captured once the effect was done"
            );
        });
    }

    /// One `run` redirection into `path`, entered as `run` enters it and completed at `integrity`.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn redirect(authority: &FileAuthority, path: &str, integrity: Integrity) {
        let readable = authority.integrity_of(path) == Some(Integrity::Trusted);
        // A statement of its own: the capture is held until the end of the statement that takes
        // it, and completing takes it again.
        let effect = authority
            .capture()
            .begin(path)
            .expect("no other effect holds the path");
        effect.by_a_redirection(readable).complete(integrity);
    }

    fn a_vouched_project() -> FileAuthority {
        let mut trust = TrustStore::new("/work");
        trust.trust("");
        FileAuthority::new(trust)
    }

    /// The reason is recorded where a redirection made a readable file untrusted, and outlasts a
    /// second append, which enters by distrusting a name that is distrusted already.
    #[test]
    fn a_redirection_records_why_the_file_it_left_untrusted_is_untrusted() {
        let authority = a_vouched_project();
        redirect(&authority, "shared.md", Integrity::Untrusted);
        assert!(authority.distrusted_by_a_redirection("shared.md"));
        redirect(&authority, "shared.md", Integrity::Untrusted);
        assert!(
            authority.distrusted_by_a_redirection("shared.md"),
            "the second append lost the reason"
        );
        assert!(
            authority
                .snapshot()
                .distrusted_by_a_redirection("shared.md"),
            "the next turn's authority is built from the snapshot and would not hold the reason"
        );
        redirect(&authority, "kept.md", Integrity::Trusted);
        assert!(!authority.distrusted_by_a_redirection("kept.md"));
    }

    /// A file that was unreadable before the line is not unreadable because of it, whether a
    /// person's rule or a write is what had distrusted it.
    #[test]
    fn a_redirection_is_not_the_reason_for_a_distrust_it_found_in_force() {
        let authority = a_vouched_project();
        assert!(authority.publish("saved.html", Integrity::Untrusted));
        redirect(&authority, "saved.html", Integrity::Untrusted);
        assert!(!authority.distrusted_by_a_redirection("saved.html"));
    }

    /// Every rule written at the name replaces the reason with its own.
    #[test]
    fn a_later_rule_at_the_name_drops_the_redirection_as_the_reason() {
        for (rule, write) in [
            ("vouched", TrustStore::trust as fn(&mut TrustStore, &str)),
            ("vouched by a write", TrustStore::trust_written),
            ("distrusted", TrustStore::distrust),
            ("undecided", TrustStore::undecide),
        ] {
            let authority = a_vouched_project();
            redirect(&authority, "shared.md", Integrity::Untrusted);
            let mut trust = authority.snapshot();
            write(&mut trust, "shared.md");
            assert!(
                !trust.distrusted_by_a_redirection("shared.md"),
                "{rule}: the old reason survived"
            );
        }
        // A distrust from elsewhere after a vouch is not put down to the earlier line either.
        let authority = a_vouched_project();
        redirect(&authority, "shared.md", Integrity::Untrusted);
        let mut trust = authority.snapshot();
        trust.trust("shared.md");
        trust.distrust("shared.md");
        assert!(!trust.distrusted_by_a_redirection("shared.md"));
    }

    /// An effect dropped unfinished, which a cancelled or failed line leaves, distrusts the file
    /// and is the reason it is distrusted.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_redirection_that_never_completed_is_still_the_reason() {
        let authority = a_vouched_project();
        let effect = authority
            .capture()
            .begin("shared.md")
            .expect("no other effect holds the path")
            .by_a_redirection(true);
        drop(effect);
        assert_eq!(
            authority.integrity_of("shared.md"),
            Some(Integrity::Untrusted)
        );
        assert!(authority.distrusted_by_a_redirection("shared.md"));
    }

    /// Only a redirection records itself: the file tools enter the same way, and one that leaves a
    /// redirected file untrusted replaces the reason with its own.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_effect_that_is_not_a_redirection_records_no_reason() {
        let authority = a_vouched_project();
        redirect(&authority, "page.md", Integrity::Untrusted);
        let effect = authority
            .capture()
            .begin("page.md")
            .expect("no other effect holds the path");
        effect.complete(Integrity::Untrusted);
        assert!(!authority.distrusted_by_a_redirection("page.md"));
    }

    /// The reason is found under the spellings the distrust itself is read under.
    #[test]
    fn the_reason_is_found_under_every_spelling_the_distrust_is() {
        let mut trust = TrustStore::new("/work").folding_case(true);
        trust.trust("");
        let authority = FileAuthority::new(trust);
        redirect(&authority, "Shared.md", Integrity::Untrusted);
        assert_eq!(
            authority.integrity_of("shared.md"),
            Some(Integrity::Untrusted)
        );
        assert!(authority.distrusted_by_a_redirection("shared.md"));
    }
}
