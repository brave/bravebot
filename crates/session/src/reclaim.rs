//! Provably-safe disk-space reclamation for Rust build caches and bravebot temporary directories
//! ([RECLAIM](../../../docs/specs/reclaim.md)).
//!
//! Dry-run by default ([`scan`]): nothing is removed until [`clean`] is called. Before removing
//! any item, [`clean`] re-runs every safety check and skips anything whose state changed. No
//! symlink is ever followed, no external program is started, and anything in doubt is kept.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bravebot_agent::git::checkout::is_checkout_id;
use serde::Serialize;

/// Default minimum untouched age for build caches and temporary directories (3 days).
pub const DEFAULT_MIN_AGE: Duration = Duration::from_secs(3 * 24 * 60 * 60);

/// Standard Cache Directory Tagging Specification signature prefix (43 bytes).
const CACHEDIR_TAG_SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";

/// Retry briefly on transient `flock` contention caused by another thread in this process
/// forking a child between `open(O_CLOEXEC)` and `execve()`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const CLOEXEC_GRACE: Duration = Duration::from_millis(100);

/// Maximum directory depth when scanning for Cargo `target/` directories.
const MAX_TARGET_DEPTH: usize = 4;

/// Maximum directories visited during one `target/` scan.
const MAX_DIRS_VISITED: usize = 20_000;

/// Maximum depth inspected for directory modification times beneath a candidate directory.
const MAX_MTIME_DEPTH: usize = 3;

/// Maximum subdirectories inspected when computing newest modification time.
const MAX_MTIME_DIRS: usize = 10_000;

/// Maximum shallow non-directory entries (`depth <= 1`) inspected when computing newest
/// modification time. Deeper directories (such as `target/debug/deps/`) can hold thousands of
/// artifacts and are covered by their own directory modification time.
const MAX_SHALLOW_FILES: usize = 2_000;

/// Time budget for measuring a single item.
const ITEM_TIMEOUT: Duration = Duration::from_secs(5);

/// Category of a reclaimable, kept, or failed item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Targets,
    Tmp,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Targets => "targets",
            Self::Tmp => "tmp",
        }
    }
}

/// Which item kinds to scan or clean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Targets,
    Tmp,
}

impl Filter {
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "all" => Some(Self::All),
            "targets" => Some(Self::Targets),
            "tmp" => Some(Self::Tmp),
            _ => None,
        }
    }

    pub fn includes(self, kind: Kind) -> bool {
        match self {
            Self::All => true,
            Self::Targets => kind == Kind::Targets,
            Self::Tmp => kind == Kind::Tmp,
        }
    }
}

/// One item that passed all safety checks (reclaimable in [`scan`], removed in [`clean`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    pub kind: Kind,
    pub path: PathBuf,
    pub bytes: u64,
    pub why: String,
}

/// One candidate item that was kept or failed to remove, with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Kept {
    pub kind: Kind,
    pub path: PathBuf,
    pub why: String,
}

/// Result of a dry-run [`scan`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ScanReport {
    pub items: Vec<Item>,
    pub kept: Vec<Kept>,
    pub total_bytes: u64,
}

impl ScanReport {
    /// Format the dry-run report as pretty JSON with `"mode": "dry-run"`.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        #[derive(Serialize)]
        struct Envelope<'a> {
            mode: &'static str,
            #[serde(flatten)]
            report: &'a ScanReport,
        }
        serde_json::to_string_pretty(&Envelope {
            mode: "dry-run",
            report: self,
        })
    }
}

/// Result of a [`clean`] run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CleanReport {
    pub removed: Vec<Item>,
    pub kept: Vec<Kept>,
    pub failed: Vec<Kept>,
    pub freed_bytes: u64,
}

impl CleanReport {
    /// Format the clean report as pretty JSON with `"mode": "clean"`.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        #[derive(Serialize)]
        struct Envelope<'a> {
            mode: &'static str,
            #[serde(flatten)]
            report: &'a CleanReport,
        }
        serde_json::to_string_pretty(&Envelope {
            mode: "clean",
            report: self,
        })
    }
}

/// Inputs governing a [`scan`] or [`clean`] run.
#[derive(Debug, Clone)]
pub struct Options {
    /// Project or explicitly requested directory to scan for stale Cargo `target/` directories.
    pub target_root: Option<PathBuf>,
    /// Whether to also scan `<state_dir>/checkouts/` for stale Cargo `target/` directories.
    pub scan_checkout_targets: bool,
    /// Bravebot state directory (used to locate `<state_dir>/checkouts/`).
    pub state_dir: Option<PathBuf>,
    /// Sessions root directory resolved via [`crate::sessions::sessions_root`].
    /// `None` fails closed for target items because live sessions cannot be checked.
    pub sessions_root: Option<PathBuf>,
    /// Temporary root directories to inspect for stale bravebot scratch directories.
    pub temp_roots: Vec<PathBuf>,
    /// Which kinds to include.
    pub filter: Filter,
    /// Minimum untouched age for `targets` and `tmp` items.
    pub min_age: Duration,
    /// Reference timestamp for age checks.
    pub now: SystemTime,
    /// Whether to inspect live processes on Linux (`/proc`) before approving removals.
    pub check_procs: bool,
    /// Whether this platform supports advisory directory locks and owner checks.
    /// Defaults to `true` on Linux and macOS and `false` on Windows.
    pub platform_supports_locks: bool,
}

impl Options {
    /// Build default options for the current environment.
    pub fn defaults(target_root: Option<PathBuf>, scan_checkout_targets: bool) -> Self {
        Self {
            target_root,
            scan_checkout_targets,
            state_dir: bravebot_agent::home::directory(),
            sessions_root: crate::sessions::sessions_root(),
            temp_roots: bravebot_agent::scratch::reclaim_places(),
            filter: Filter::All,
            min_age: DEFAULT_MIN_AGE,
            now: SystemTime::now(),
            check_procs: true,
            platform_supports_locks: cfg!(any(target_os = "linux", target_os = "macos")),
        }
    }
}

/// Resolve the target scan root for `bravebot reclaim` (RECLAIM-4).
///
/// - When `explicit` (`--path <dir>`) is given, verifies that it exists as a plain directory and
///   returns it.
/// - Otherwise walks up from `cwd` looking for a repository or Cargo project root (`.git` or
///   `Cargo.toml`), refusing to walk `home` or any ancestor above `home` unless `cwd` itself
///   directly holds `.git` or `Cargo.toml`. Returns `Ok(None)` when no project root is found.
pub fn resolve_target_root(
    explicit: Option<&Path>,
    cwd: Option<&Path>,
    home: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    if let Some(path) = explicit {
        if !is_plain_dir(path) {
            return Err(format!(
                "path `{}` is not an existing plain directory",
                path.display()
            ));
        }
        return Ok(Some(path.to_path_buf()));
    }
    let Some(cwd) = cwd else {
        return Ok(None);
    };
    let canonical_home = home.map(|h| h.canonicalize().unwrap_or_else(|_| h.to_path_buf()));
    let canonical_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());

    if is_project_root(&canonical_cwd) {
        return Ok(Some(canonical_cwd));
    }
    if canonical_home
        .as_deref()
        .is_some_and(|h| h.starts_with(&canonical_cwd))
    {
        // Current directory is `$HOME` or an ancestor of `$HOME` with no project marker of its own:
        // never walk `$HOME` broadly without an explicit `--path`.
        return Ok(None);
    }

    let mut cursor = canonical_cwd.parent();
    while let Some(dir) = cursor {
        if canonical_home
            .as_deref()
            .is_some_and(|h| h == dir || h.starts_with(dir))
        {
            break;
        }
        if is_project_root(dir) {
            return Ok(Some(dir.to_path_buf()));
        }
        cursor = dir.parent();
    }
    Ok(None)
}

fn is_project_root(dir: &Path) -> bool {
    has_plain_cargo_toml(dir) || std::fs::symlink_metadata(dir.join(".git")).is_ok()
}

/// Dry-run scan: inspect candidates and report what would be reclaimed or kept without deleting
/// anything (RECLAIM-1).
pub fn scan(options: &Options) -> ScanReport {
    let active_procs = if options.check_procs {
        collect_active_proc_paths()
    } else {
        Vec::new()
    };

    let mut items = Vec::new();
    let mut kept = Vec::new();

    if options.filter.includes(Kind::Targets) {
        scan_targets(options, &active_procs, &mut items, &mut kept);
    }
    if options.filter.includes(Kind::Tmp) {
        scan_tmp(options, &active_procs, &mut items, &mut kept);
    }

    let total_bytes = items
        .iter()
        .fold(0u64, |acc, item| acc.saturating_add(item.bytes));
    ScanReport {
        items,
        kept,
        total_bytes,
    }
}

/// Reclaim disk space: scan candidates, then re-verify every safety invariant immediately before
/// removing each item (RECLAIM-2).
pub fn clean(options: &Options) -> CleanReport {
    let scanned = scan(options);
    let mut removed = Vec::new();
    let mut kept = scanned.kept;
    let mut failed = Vec::new();

    let active_procs = if options.check_procs {
        collect_active_proc_paths()
    } else {
        Vec::new()
    };

    let mut live_checkout_cache: HashMap<String, Option<HashSet<String>>> = HashMap::new();
    let mut live_project_cache: HashMap<PathBuf, Option<bool>> = HashMap::new();

    for item in scanned.items {
        match item.kind {
            Kind::Targets => {
                match verify_target(
                    &item.path,
                    options,
                    &active_procs,
                    &mut live_checkout_cache,
                    &mut live_project_cache,
                ) {
                    Ok(_lock) => match std::fs::remove_dir_all(&item.path) {
                        Ok(()) => removed.push(item),
                        Err(error) => failed.push(Kept {
                            kind: Kind::Targets,
                            path: item.path,
                            why: format!("removal failed: {error}"),
                        }),
                    },
                    Err(why) => kept.push(Kept {
                        kind: Kind::Targets,
                        path: item.path,
                        why: why.to_string(),
                    }),
                }
            }
            Kind::Tmp => match verify_tmp(&item.path, options, &active_procs) {
                Ok(_claim) => match std::fs::remove_dir_all(&item.path) {
                    Ok(()) => removed.push(item),
                    Err(error) => failed.push(Kept {
                        kind: Kind::Tmp,
                        path: item.path,
                        why: format!("removal failed: {error}"),
                    }),
                },
                Err(why) => kept.push(Kept {
                    kind: Kind::Tmp,
                    path: item.path,
                    why: why.to_string(),
                }),
            },
        }
    }

    let freed_bytes = removed
        .iter()
        .fold(0u64, |acc, item| acc.saturating_add(item.bytes));
    CleanReport {
        removed,
        kept,
        failed,
        freed_bytes,
    }
}

fn scan_targets(
    options: &Options,
    active_procs: &[PathBuf],
    items: &mut Vec<Item>,
    kept: &mut Vec<Kept>,
) {
    let mut scan_roots: Vec<PathBuf> = Vec::new();
    if let Some(root) = options.target_root.as_deref()
        && is_plain_dir(root)
    {
        scan_roots.push(root.to_path_buf());
    }
    if options.scan_checkout_targets
        && let Some(state_dir) = options.state_dir.as_deref()
    {
        let checkouts = state_dir.join("checkouts");
        if is_plain_dir(&checkouts) {
            scan_roots.push(checkouts);
        }
    }

    let mut seen_targets: HashSet<PathBuf> = HashSet::new();
    let mut live_checkout_cache: HashMap<String, Option<HashSet<String>>> = HashMap::new();
    let mut live_project_cache: HashMap<PathBuf, Option<bool>> = HashMap::new();

    for root in scan_roots {
        let candidates = find_target_dirs(&root);
        for target in candidates {
            let dedup_key = target.canonicalize().unwrap_or_else(|_| target.clone());
            if !seen_targets.insert(dedup_key) {
                continue;
            }
            match verify_target(
                &target,
                options,
                active_procs,
                &mut live_checkout_cache,
                &mut live_project_cache,
            ) {
                Ok(_lock) => {
                    let bytes =
                        bravebot_agent::git::checkout::size(&target, Instant::now() + ITEM_TIMEOUT)
                            .bytes;
                    items.push(Item {
                        kind: Kind::Targets,
                        path: target,
                        bytes,
                        why: "stale Rust target cache directory".to_string(),
                    });
                }
                Err(why) => {
                    kept.push(Kept {
                        kind: Kind::Targets,
                        path: target,
                        why: why.to_string(),
                    });
                }
            }
        }
    }
}

fn find_target_dirs(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    let mut visited = 0usize;

    while let Some((dir, depth)) = stack.pop() {
        visited += 1;
        if visited > MAX_DIRS_VISITED {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_str()?.to_owned();
                Some((name, entry.path()))
            })
            .collect();
        children.sort_by(|a, b| a.0.cmp(&b.0));

        for (name, path) in children {
            if !is_plain_dir(&path) {
                continue;
            }
            if name == "target" {
                if has_valid_cachedir_tag(&path) && path.parent().is_some_and(has_plain_cargo_toml)
                {
                    found.push(path);
                }
                continue;
            }
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            if depth < MAX_TARGET_DEPTH {
                stack.push((path, depth + 1));
            }
        }
    }
    found.sort();
    found
}

/// Advisory lock guards held while a verified `target/` directory is removed.
struct TargetLocks {
    _checkout: Option<Arc<std::fs::File>>,
    _cargo_locks: Vec<std::fs::File>,
}

fn verify_target(
    target: &Path,
    options: &Options,
    active_procs: &[PathBuf],
    live_checkout_cache: &mut HashMap<String, Option<HashSet<String>>>,
    live_project_cache: &mut HashMap<PathBuf, Option<bool>>,
) -> Result<TargetLocks, &'static str> {
    if !is_plain_dir(target) {
        return Err("not a plain directory");
    }
    if !options.platform_supports_locks {
        return Err("no lock on this platform");
    }
    if !is_owned_by_current_user(target) {
        return Err("not owned by current user");
    }
    if !has_valid_cachedir_tag(target) {
        return Err("missing valid CACHEDIR.TAG");
    }
    let Some(project_dir) = target.parent() else {
        return Err("missing sibling Cargo.toml");
    };
    if !has_plain_cargo_toml(project_dir) {
        return Err("missing sibling Cargo.toml");
    }
    let Some(sessions_root) = options.sessions_root.as_deref() else {
        return Err("could not determine sessions root");
    };

    let mut held_lock: Option<Arc<std::fs::File>> = None;
    if let Some(state_dir) = options.state_dir.as_deref()
        && let Some((project_key, id, checkout_dir)) = enclosing_checkout(state_dir, target)
    {
        let live = live_checkout_cache
            .entry(project_key.clone())
            .or_insert_with(|| {
                crate::sessions::live_session_checkouts(sessions_root, &project_key)
            });
        let Some(live_ids) = live.as_ref() else {
            return Err("could not verify live session records");
        };
        if live_ids.contains(&id) {
            return Err("checkout held by a live session");
        }
        held_lock = acquire_checkout_lock(&checkout_dir)?;
    } else {
        let project_key = project_dir
            .canonicalize()
            .unwrap_or_else(|_| project_dir.to_path_buf());
        let live = live_project_cache
            .entry(project_key.clone())
            .or_insert_with(|| {
                crate::sessions::has_live_session_in_project(sessions_root, &project_key)
            });
        match live {
            None => return Err("could not verify live session records"),
            Some(true) => return Err("project held by a live session"),
            Some(false) => {}
        }
    }

    let cargo_locks = check_cargo_locks(target)?;

    if is_path_in_use_by_proc(target, active_procs) {
        return Err("in use by a running process");
    }
    is_old_enough(target, options.now, options.min_age)?;
    Ok(TargetLocks {
        _checkout: held_lock,
        _cargo_locks: cargo_locks,
    })
}

/// Non-blockingly lock any Cargo `.cargo-lock` files in `target/`, `target/<profile>/`, or
/// `target/<triple>/<profile>/` without following symlinks, so an active `cargo build` (including
/// on macOS where `/proc` is unavailable) keeps the target directory untouched (RECLAIM-4).
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn check_cargo_locks(target: &Path) -> Result<Vec<std::fs::File>, &'static str> {
    let mut candidates = Vec::new();
    candidates.push(target.join(".cargo-lock"));
    if let Ok(entries) = std::fs::read_dir(target) {
        for entry in entries.flatten() {
            let child = entry.path();
            if !is_plain_dir(&child) {
                continue;
            }
            candidates.push(child.join(".cargo-lock"));
            if let Ok(nested) = std::fs::read_dir(&child) {
                for sub in nested.flatten() {
                    let sub_path = sub.path();
                    if is_plain_dir(&sub_path) {
                        candidates.push(sub_path.join(".cargo-lock"));
                    }
                }
            }
        }
    }

    let mut held = Vec::new();
    for lock_path in candidates {
        let meta = match std::fs::symlink_metadata(&lock_path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err("cargo lock file unreadable"),
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let file = lock_cargo_file(&lock_path)?;
        held.push(file);
    }
    Ok(held)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn lock_cargo_file(path: &Path) -> Result<std::fs::File, &'static str> {
    use rustix::fs::{FlockOperation, Mode, OFlags};

    let file = std::fs::File::from(
        rustix::fs::open(
            path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(|_| "cargo lock file unreadable")?,
    );
    loop {
        match rustix::fs::flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => return Ok(file),
            Err(rustix::io::Errno::INTR) => {}
            Err(rustix::io::Errno::WOULDBLOCK) => return Err("cargo lock held by an active build"),
            Err(_) => return Err("could not check cargo lock"),
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn check_cargo_locks(_target: &Path) -> Result<Vec<std::fs::File>, &'static str> {
    Ok(Vec::new())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn acquire_checkout_lock(checkout_dir: &Path) -> Result<Option<Arc<std::fs::File>>, &'static str> {
    use bravebot_agent::git::checkout::{ReclaimError, reclaim_checked};

    let lock_deadline = Instant::now() + CLOEXEC_GRACE;
    loop {
        match reclaim_checked(checkout_dir) {
            Ok(Some(guard)) => return Ok(Some(guard)),
            Ok(None) => return Err("could not lock checkout directory"),
            Err(ReclaimError::Locked) if Instant::now() < lock_deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(ReclaimError::Locked) => return Err("checkout locked by a live session"),
            Err(ReclaimError::Unreadable) => return Err("checkout directory unreadable"),
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn acquire_checkout_lock(_checkout_dir: &Path) -> Result<Option<Arc<std::fs::File>>, &'static str> {
    Err("no lock on this platform")
}

fn scan_tmp(
    options: &Options,
    active_procs: &[PathBuf],
    items: &mut Vec<Item>,
    kept: &mut Vec<Kept>,
) {
    let mut seen_roots: HashSet<PathBuf> = HashSet::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();

    for root in &options.temp_roots {
        if !is_plain_dir(root) {
            continue;
        }
        let canon_root = root.canonicalize().unwrap_or_else(|_| root.clone());
        if !seen_roots.insert(canon_root) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        let mut candidates: Vec<PathBuf> = entries
            .flatten()
            .filter(|entry| bravebot_agent::scratch::is_reclaimable_name(&entry.file_name()))
            .map(|entry| entry.path())
            .collect();
        candidates.sort();

        for path in candidates {
            let dedup_key = path.canonicalize().unwrap_or_else(|_| path.clone());
            if !seen_paths.insert(dedup_key) {
                continue;
            }
            match verify_tmp(&path, options, active_procs) {
                Ok(_claim) => {
                    let bytes =
                        bravebot_agent::git::checkout::size(&path, Instant::now() + ITEM_TIMEOUT)
                            .bytes;
                    items.push(Item {
                        kind: Kind::Tmp,
                        path,
                        bytes,
                        why: "stale bravebot temporary directory".to_string(),
                    });
                }
                Err(why) => {
                    kept.push(Kept {
                        kind: Kind::Tmp,
                        path,
                        why: why.to_string(),
                    });
                }
            }
        }
    }
}

fn verify_tmp(
    path: &Path,
    options: &Options,
    active_procs: &[PathBuf],
) -> Result<Option<std::fs::File>, &'static str> {
    if !path
        .file_name()
        .is_some_and(bravebot_agent::scratch::is_reclaimable_name)
    {
        return Err("not a bravebot temporary directory");
    }
    if !is_plain_dir(path) {
        return Err("not a plain directory");
    }
    if !options.platform_supports_locks {
        return Err("no lock on this platform");
    }
    if !is_owned_by_current_user(path) {
        return Err("not owned by current user");
    }
    let claim = acquire_tmp_claim(path)?;

    if is_path_in_use_by_proc(path, active_procs) {
        return Err("in use by a running process");
    }
    is_old_enough(path, options.now, options.min_age)?;
    Ok(claim)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn acquire_tmp_claim(path: &Path) -> Result<Option<std::fs::File>, &'static str> {
    let lock_deadline = Instant::now() + CLOEXEC_GRACE;
    loop {
        match bravebot_agent::scratch::claim_abandoned(path) {
            Some(file) => return Ok(Some(file)),
            None if Instant::now() < lock_deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            None => return Err("locked or held by a live session"),
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn acquire_tmp_claim(_path: &Path) -> Result<Option<std::fs::File>, &'static str> {
    Err("no lock on this platform")
}

fn enclosing_checkout(state_dir: &Path, path: &Path) -> Option<(String, String, PathBuf)> {
    let checkouts = state_dir.join("checkouts");
    let canonical_checkouts = checkouts.canonicalize().unwrap_or(checkouts);
    let canonical_path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let rel = canonical_path.strip_prefix(&canonical_checkouts).ok()?;
    let mut parts = rel.components();
    let key = parts.next()?.as_os_str().to_str()?.to_owned();
    let id = parts.next()?.as_os_str().to_str()?.to_owned();
    if !is_checkout_id(&id) {
        return None;
    }
    let checkout_dir = canonical_checkouts.join(&key).join(&id);
    Some((key, id, checkout_dir))
}

fn is_plain_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_dir())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn is_owned_by_current_user(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| meta.uid() == rustix::process::geteuid().as_raw())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn is_owned_by_current_user(_path: &Path) -> bool {
    false
}

fn has_plain_cargo_toml(parent: &Path) -> bool {
    std::fs::symlink_metadata(parent.join("Cargo.toml"))
        .is_ok_and(|meta| meta.file_type().is_file())
}

fn has_valid_cachedir_tag(target_dir: &Path) -> bool {
    use std::io::Read as _;
    let tag_path = target_dir.join("CACHEDIR.TAG");
    let Ok(meta) = std::fs::symlink_metadata(&tag_path) else {
        return false;
    };
    if !meta.file_type().is_file() {
        return false;
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let mut file = {
        use rustix::fs::{Mode, OFlags};
        let Ok(fd) = rustix::fs::open(
            &tag_path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        ) else {
            return false;
        };
        let file = std::fs::File::from(fd);
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return false;
        }
        file
    };
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let mut file = match std::fs::File::open(&tag_path) {
        Ok(file) => file,
        Err(_) => return false,
    };

    let mut buf = [0u8; 43];
    let mut read = 0usize;
    while read < buf.len() {
        match file.read(&mut buf[read..]) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(_) => return false,
        }
    }
    read == CACHEDIR_TAG_SIGNATURE.len() && buf == *CACHEDIR_TAG_SIGNATURE
}

fn is_old_enough(dir: &Path, now: SystemTime, min_age: Duration) -> Result<(), &'static str> {
    let Some(newest) = dir_newest_mtime(dir) else {
        return Err("could not verify directory age");
    };
    let age = now.duration_since(newest).unwrap_or(Duration::ZERO);
    if age < min_age {
        return Err("modified recently");
    }
    Ok(())
}

/// Newest modification time across `dir` and subdirectories up to [`MAX_MTIME_DEPTH`], never
/// following symlinks.
///
/// At `depth <= 1`, every entry (file or directory) is stat'd so in-place modifications to
/// top-level files (such as `target/.cargo-lock` or scratch files) are observed, failing closed
/// (`None`) if more than [`MAX_SHALLOW_FILES`] non-directory entries appear. At deeper levels
/// (such as `target/debug/deps/`, which routinely holds thousands of build artifacts), directory
/// modification times are checked up to [`MAX_MTIME_DEPTH`] and [`MAX_MTIME_DIRS`] subdirectories,
/// failing closed on any read/stat error or cap overflow.
fn dir_newest_mtime(dir: &Path) -> Option<SystemTime> {
    let meta = std::fs::symlink_metadata(dir).ok()?;
    if !meta.file_type().is_dir() {
        return None;
    }
    let mut newest = meta.modified().ok()?;
    let mut dirs_visited = 0usize;
    let mut shallow_files = 0usize;
    let mut stack: Vec<(PathBuf, usize)> = vec![(dir.to_path_buf(), 0)];

    while let Some((current, depth)) = stack.pop() {
        let entries = std::fs::read_dir(&current).ok()?;
        for entry in entries {
            let entry = entry.ok()?;
            if depth >= 2 {
                // `DirEntry::file_type` never follows symlinks. Only inspect subdirectories here;
                // creating, renaming, or removing files inside `current` already updates
                // `current`'s own directory mtime.
                let file_type = entry.file_type().ok()?;
                if !file_type.is_dir() {
                    continue;
                }
                dirs_visited += 1;
                if dirs_visited > MAX_MTIME_DIRS {
                    return None;
                }
                let path = entry.path();
                let entry_meta = std::fs::symlink_metadata(&path).ok()?;
                let mtime = entry_meta.modified().ok()?;
                if mtime > newest {
                    newest = mtime;
                }
                if depth < MAX_MTIME_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else {
                let path = entry.path();
                let entry_meta = std::fs::symlink_metadata(&path).ok()?;
                let mtime = entry_meta.modified().ok()?;
                if mtime > newest {
                    newest = mtime;
                }
                if entry_meta.file_type().is_dir() {
                    dirs_visited += 1;
                    if dirs_visited > MAX_MTIME_DIRS {
                        return None;
                    }
                    stack.push((path, depth + 1));
                } else {
                    shallow_files += 1;
                    if shallow_files > MAX_SHALLOW_FILES {
                        return None;
                    }
                }
            }
        }
    }
    Some(newest)
}

#[cfg(target_os = "linux")]
fn collect_active_proc_paths() -> Vec<PathBuf> {
    collect_active_proc_paths_skipping(Some(std::process::id()))
}

#[cfg(target_os = "linux")]
fn collect_active_proc_paths_skipping(skip_pid: Option<u32>) -> Vec<PathBuf> {
    let Ok(procs) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut active = Vec::new();
    for entry in procs.flatten() {
        let Some(pid_str) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        if skip_pid == Some(pid) {
            continue;
        }
        let proc_dir = entry.path();
        if let Ok(cwd) = std::fs::read_link(proc_dir.join("cwd")) {
            active.push(cwd);
        }
        if let Ok(fds) = std::fs::read_dir(proc_dir.join("fd")) {
            for fd in fds.flatten() {
                if let Ok(target) = std::fs::read_link(fd.path())
                    && target.is_absolute()
                {
                    active.push(target);
                }
            }
        }
    }
    active
}

#[cfg(not(target_os = "linux"))]
fn collect_active_proc_paths() -> Vec<PathBuf> {
    Vec::new()
}

fn is_path_in_use_by_proc(target: &Path, active_procs: &[PathBuf]) -> bool {
    if active_procs.is_empty() {
        return false;
    }
    let canonical = target.canonicalize().ok();
    active_procs.iter().any(|proc_path| {
        proc_path == target
            || proc_path.starts_with(target)
            || canonical
                .as_deref()
                .is_some_and(|c| proc_path == c || proc_path.starts_with(c))
    })
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "tests fail by panicking")]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "bravebot-reclaim-test-{}-{}-{n}",
            label,
            std::process::id()
        ));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        dir.canonicalize().unwrap_or(dir)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn future_now() -> SystemTime {
        SystemTime::now() + DEFAULT_MIN_AGE + Duration::from_secs(600)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn make_cachedir_target(project: &Path) -> PathBuf {
        std::fs::create_dir_all(project).expect("create project");
        std::fs::write(project.join("Cargo.toml"), "[package]\nname = \"demo\"\n")
            .expect("write Cargo.toml");
        let target = project.join("target");
        std::fs::create_dir_all(&target).expect("create target");
        std::fs::write(
            target.join("CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55\n# created by cargo\n",
        )
        .expect("write CACHEDIR.TAG");
        std::fs::write(target.join("artifact.bin"), vec![0u8; 4096]).expect("write artifact");
        target
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn test_options(root: &Path, sessions_root: &Path) -> Options {
        Options {
            target_root: Some(root.to_path_buf()),
            scan_checkout_targets: false,
            state_dir: None,
            sessions_root: Some(sessions_root.to_path_buf()),
            temp_roots: Vec::new(),
            filter: Filter::All,
            min_age: DEFAULT_MIN_AGE,
            now: future_now(),
            check_procs: false,
            platform_supports_locks: true,
        }
    }

    /// RECLAIM-1: dry-run scan reports reclaimable targets and tmp items without deleting anything.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_dry_run_deletes_nothing_and_reports_targets_and_tmp() {
        use std::os::unix::fs::PermissionsExt;

        let root = temp_dir("dry-run");
        let project = root.join("proj");
        let target = make_cachedir_target(&project);
        let sessions_root = root.join("sessions");
        std::fs::create_dir_all(&sessions_root).expect("create sessions root");

        let tmp_root = root.join("tmp");
        std::fs::create_dir_all(&tmp_root).expect("create tmp root");
        let stale_tmp = tmp_root.join("bravebot-session-999999-1-1");
        std::fs::create_dir_all(&stale_tmp).expect("create stale tmp");
        std::fs::set_permissions(&stale_tmp, std::fs::Permissions::from_mode(0o700))
            .expect("chmod 0700");

        let mut opts = test_options(&project, &sessions_root);
        opts.temp_roots = vec![tmp_root];

        let report = scan(&opts);
        assert!(
            report
                .items
                .iter()
                .any(|i| i.kind == Kind::Targets && i.path == target),
            "expected target item in scan: {report:?}"
        );
        assert!(
            report
                .items
                .iter()
                .any(|i| i.kind == Kind::Tmp && i.path == stale_tmp),
            "expected tmp item in scan: {report:?}"
        );
        assert!(target.exists(), "dry-run must not delete target");
        assert!(stale_tmp.exists(), "dry-run must not delete tmp");

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-4: target reclaim requires CACHEDIR.TAG, sibling Cargo.toml, and minimum untouched age.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_targets_requires_cachedir_tag_cargo_toml_and_min_age() {
        let root = temp_dir("targets");
        let sessions_root = root.join("sessions");
        std::fs::create_dir_all(&sessions_root).expect("sessions root");

        // 1. Valid stale target.
        let valid_target = make_cachedir_target(&root.join("valid"));
        // 2. Missing CACHEDIR.TAG.
        let untagged = root.join("untagged").join("target");
        std::fs::create_dir_all(&untagged).expect("untagged");
        std::fs::write(root.join("untagged").join("Cargo.toml"), "[package]\n").expect("cargo");
        // 3. Missing Cargo.toml.
        let no_cargo = root.join("no-cargo").join("target");
        std::fs::create_dir_all(&no_cargo).expect("no_cargo");
        std::fs::write(
            no_cargo.join("CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55\n",
        )
        .expect("tag");

        let mut opts = test_options(&root, &sessions_root);
        opts.filter = Filter::Targets;

        // Recent: kept due to min_age.
        opts.now = SystemTime::now();
        let recent = scan(&opts);
        assert!(recent.items.is_empty(), "recent target must be kept");
        assert!(
            recent
                .kept
                .iter()
                .any(|k| k.path == valid_target && k.why.contains("recent")),
            "expected valid_target kept as recent: {:?}",
            recent.kept
        );

        // Old enough: only valid_target is removed.
        opts.now = future_now();
        let cleaned = clean(&opts);
        assert_eq!(cleaned.removed.len(), 1);
        assert_eq!(cleaned.removed[0].path, valid_target);
        assert!(cleaned.failed.is_empty());
        assert!(!valid_target.exists());
        assert!(untagged.exists());
        assert!(no_cargo.exists());

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-4: dir_newest_mtime fails closed when shallow files (`depth <= 1`) exceed
    /// MAX_SHALLOW_FILES.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_keeps_target_when_entry_cap_exceeded_fail_closed() {
        let root = temp_dir("mtime-cap");
        let sessions_root = root.join("sessions");
        std::fs::create_dir_all(&sessions_root).expect("sessions root");

        let project = root.join("huge");
        let target = make_cachedir_target(&project);
        let sub = target.join("deps");
        std::fs::create_dir_all(&sub).expect("deps");
        for i in 0..=MAX_SHALLOW_FILES {
            std::fs::write(sub.join(format!("f-{i}")), b"").expect("create entry");
        }

        let mut opts = test_options(&project, &sessions_root);
        opts.filter = Filter::Targets;

        let report = clean(&opts);
        assert!(
            report.removed.is_empty(),
            "target exceeding entry cap must not be removed: {report:?}"
        );
        assert!(
            report
                .kept
                .iter()
                .any(|k| k.path == target && k.why.contains("verify directory age")),
            "expected fail-closed age reason: {:?}",
            report.kept
        );
        assert!(target.exists());

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-4: a realistic Cargo `target/debug/deps/` directory with more than 2,000 files
    /// verifies age accurately via directory mtime rather than hitting the shallow file cap.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_handles_large_target_debug_deps_over_two_thousand_files() {
        let root = temp_dir("large-deps");
        let sessions_root = root.join("sessions");
        std::fs::create_dir_all(&sessions_root).expect("sessions root");

        let project = root.join("workspace");
        let target = make_cachedir_target(&project);
        let deps = target.join("debug").join("deps");
        std::fs::create_dir_all(&deps).expect("debug/deps");
        for i in 0..2_500usize {
            std::fs::write(deps.join(format!("crate_{i}.rlib")), b"").expect("create rlib");
        }

        let mut opts = test_options(&project, &sessions_root);
        opts.filter = Filter::Targets;

        // Recent: directory mtime on `target/debug/deps` keeps it as modified recently.
        opts.now = SystemTime::now();
        let recent = scan(&opts);
        assert!(
            recent.items.is_empty(),
            "recent large target must not be reclaimed: {recent:?}"
        );
        assert!(
            recent
                .kept
                .iter()
                .any(|k| k.path == target && k.why.contains("recent")),
            "expected recent age reason, not cap overflow: {:?}",
            recent.kept
        );

        // Old enough: reclaimed cleanly without failing on >2,000 files in debug/deps.
        opts.now = future_now();
        let cleaned = clean(&opts);
        assert_eq!(cleaned.removed.len(), 1, "{cleaned:?}");
        assert_eq!(cleaned.removed[0].path, target);
        assert!(!target.exists());

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-2, RECLAIM-4: fails closed when sessions_root is missing or unreadable, and
    /// honours live session locks under a chosen sessions root.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_keeps_target_when_sessions_root_missing_or_live_session_in_chosen_root() {
        let root = temp_dir("sessions-root");
        let project = root.join("proj");
        let target = make_cachedir_target(&project);

        // 1. Missing sessions_root (`None`) fails closed.
        let mut opts = Options {
            target_root: Some(project.clone()),
            scan_checkout_targets: false,
            state_dir: None,
            sessions_root: None,
            temp_roots: Vec::new(),
            filter: Filter::Targets,
            min_age: DEFAULT_MIN_AGE,
            now: future_now(),
            check_procs: false,
            platform_supports_locks: true,
        };
        let report = clean(&opts);
        assert!(report.removed.is_empty());
        assert!(
            report
                .kept
                .iter()
                .any(|k| k.path == target && k.why.contains("sessions root")),
            "expected fail-closed missing sessions root: {:?}",
            report.kept
        );
        assert!(target.exists());

        // 2. Non-existent sessions_root directory fails closed.
        opts.sessions_root = Some(root.join("does-not-exist"));
        let report = clean(&opts);
        assert!(report.removed.is_empty());
        assert!(target.exists());

        // 3. Chosen sessions root with a live locked session keeps the target.
        let chosen_sessions = root.join("chosen-sessions");
        let proj_sessions = chosen_sessions.join(crate::sessions::key_for(&project));
        std::fs::create_dir_all(&proj_sessions).expect("proj sessions");
        let id = "20261211-120000-abcdef";
        std::fs::write(proj_sessions.join(format!("{id}.json")), "{}").expect("record");
        let lock_file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(proj_sessions.join(format!("{id}.lock")))
            .expect("open lock");
        lock_file.try_lock().expect("acquire session lock");

        opts.sessions_root = Some(chosen_sessions);
        let report = clean(&opts);
        assert!(report.removed.is_empty());
        assert!(
            report
                .kept
                .iter()
                .any(|k| k.path == target && k.why.contains("live session")),
            "expected live session to keep target: {:?}",
            report.kept
        );
        assert!(target.exists());

        drop(lock_file);
        let cleaned = clean(&opts);
        assert_eq!(cleaned.removed.len(), 1);
        assert!(!target.exists());

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-4: targets inside a locked checkout are kept; unlocked checkout targets are
    /// removed while holding the checkout lock.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_keeps_target_in_locked_checkout_and_removes_when_unlocked() {
        let root = temp_dir("checkout-target");
        let state = root.join("state");
        let sessions_root = state.join("sessions");
        std::fs::create_dir_all(&sessions_root).expect("sessions");

        let checkout_dir = state.join("checkouts").join("proj-key").join("w1");
        let target = make_cachedir_target(&checkout_dir);

        let held =
            bravebot_agent::git::checkout::reclaim_checked(&checkout_dir).expect("lock checkout");
        let opts = Options {
            target_root: None,
            scan_checkout_targets: true,
            state_dir: Some(state.clone()),
            sessions_root: Some(sessions_root),
            temp_roots: Vec::new(),
            filter: Filter::Targets,
            min_age: DEFAULT_MIN_AGE,
            now: future_now(),
            check_procs: false,
            platform_supports_locks: true,
        };
        let report = clean(&opts);
        assert!(report.removed.is_empty());
        assert!(
            report
                .kept
                .iter()
                .any(|k| k.path == target && k.why.contains("locked")),
            "expected locked checkout target kept: {:?}",
            report.kept
        );
        assert!(target.exists());

        drop(held);
        let report = clean(&opts);
        assert_eq!(report.removed.len(), 1);
        assert_eq!(report.removed[0].path, target);
        assert!(!target.exists());

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-3, RECLAIM-4, RECLAIM-5: on platforms without advisory directory locks (Windows),
    /// items are kept with "no lock on this platform" and nothing is deleted.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_keeps_items_when_platform_lacks_locks() {
        use std::os::unix::fs::PermissionsExt;

        let root = temp_dir("no-locks");
        let project = root.join("proj");
        let target = make_cachedir_target(&project);
        let sessions_root = root.join("sessions");
        std::fs::create_dir_all(&sessions_root).expect("sessions");
        let tmp_root = root.join("tmp");
        std::fs::create_dir_all(&tmp_root).expect("tmp root");
        let stale_tmp = tmp_root.join("bravebot-session-999999-1-1");
        std::fs::create_dir_all(&stale_tmp).expect("stale tmp");
        std::fs::set_permissions(&stale_tmp, std::fs::Permissions::from_mode(0o700))
            .expect("chmod");

        let mut opts = test_options(&project, &sessions_root);
        opts.temp_roots = vec![tmp_root];
        opts.platform_supports_locks = false;

        let report = clean(&opts);
        assert!(report.removed.is_empty());
        assert!(
            report
                .kept
                .iter()
                .any(|k| k.path == target && k.why == "no lock on this platform"),
            "expected target kept on lockless platform: {:?}",
            report.kept
        );
        assert!(
            report
                .kept
                .iter()
                .any(|k| k.path == stale_tmp && k.why == "no lock on this platform"),
            "expected tmp kept on lockless platform: {:?}",
            report.kept
        );
        assert!(target.exists());
        assert!(stale_tmp.exists());

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-5: tmp reclaim only removes stale abandoned bravebot scratch dirs and keeps
    /// locked directories and unrelated names.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_tmp_only_removes_stale_abandoned_bravebot_dirs() {
        use rustix::fs::{FlockOperation, Mode, OFlags};
        use std::os::unix::fs::PermissionsExt;

        let root = temp_dir("tmp");
        let sessions_root = root.join("sessions");
        std::fs::create_dir_all(&sessions_root).expect("sessions");
        let tmp_root = root.join("tmp");
        std::fs::create_dir_all(&tmp_root).expect("tmp root");

        let stale = tmp_root.join("bravebot-session-999999-1-1");
        let locked = tmp_root.join("bravebot-session-999999-2-1");
        let unrelated = tmp_root.join("not-bravebot-1");
        for dir in [&stale, &locked, &unrelated] {
            std::fs::create_dir_all(dir).expect("create dir");
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).expect("chmod");
        }
        let lock_fd = rustix::fs::open(
            &locked,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .expect("open locked");
        rustix::fs::flock(&lock_fd, FlockOperation::NonBlockingLockExclusive).expect("flock");

        let mut opts = test_options(&root, &sessions_root);
        opts.target_root = None;
        opts.temp_roots = vec![tmp_root];
        opts.filter = Filter::Tmp;

        let report = clean(&opts);
        assert_eq!(report.removed.len(), 1);
        assert_eq!(report.removed[0].path, stale);
        assert!(!stale.exists());
        assert!(locked.exists(), "locked scratch dir must be kept");
        assert!(unrelated.exists(), "unrelated dir must be ignored");

        drop(lock_fd);
        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-6: reclaim never follows symlinks for targets or tmp directories.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_never_follows_symlinks_for_targets_or_tmp() {
        use std::os::unix::fs::symlink;

        let root = temp_dir("symlinks");
        let sessions_root = root.join("sessions");
        std::fs::create_dir_all(&sessions_root).expect("sessions");

        let real_target = make_cachedir_target(&root.join("real"));
        let decoy = root.join("decoy");
        std::fs::create_dir_all(&decoy).expect("decoy");
        std::fs::write(decoy.join("Cargo.toml"), "[package]\n").expect("cargo");
        symlink(&real_target, decoy.join("target")).expect("symlink target");

        let real_outside = root.join("precious");
        std::fs::create_dir_all(&real_outside).expect("precious");
        let tmp_root = root.join("tmp");
        std::fs::create_dir_all(&tmp_root).expect("tmp root");
        symlink(&real_outside, tmp_root.join("bravebot-session-999999-3-1")).expect("symlink tmp");

        let mut opts = test_options(&decoy, &sessions_root);
        opts.temp_roots = vec![tmp_root];

        let report = clean(&opts);
        assert!(report.removed.is_empty());
        assert!(real_target.exists(), "symlinked target must not be touched");
        assert!(
            real_outside.exists(),
            "symlinked tmp target must not be touched"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-2: clean re-verifies before deleting and records removal failures separately.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_re_verifies_before_deleting_on_clean_and_keeps_modified_target() {
        let root = temp_dir("reverify");
        let sessions_root = root.join("sessions");
        std::fs::create_dir_all(&sessions_root).expect("sessions");
        let project = root.join("proj");
        let target = make_cachedir_target(&project);

        let mut opts = test_options(&project, &sessions_root);
        opts.filter = Filter::Targets;

        let dry = scan(&opts);
        assert_eq!(dry.items.len(), 1);

        // Mutate state between scan and clean: remove CACHEDIR.TAG.
        std::fs::remove_file(target.join("CACHEDIR.TAG")).expect("remove tag");
        let cleaned = clean(&opts);
        assert!(cleaned.removed.is_empty());
        assert!(cleaned.failed.is_empty());
        assert!(
            target.exists(),
            "target missing CACHEDIR.TAG must not be removed"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-4: resolve_target_root finds a project root and refuses to scan `$HOME` broadly
    /// without an explicit `--path`.
    #[test]
    fn reclaim_resolve_target_root_refuses_home_without_explicit_path() {
        let root = temp_dir("resolve-root");
        let home = root.join("home");
        let proj = home.join("work").join("app");
        let nested = proj.join("src").join("deep");
        std::fs::create_dir_all(&nested).expect("nested");
        std::fs::write(proj.join("Cargo.toml"), "[package]\n").expect("cargo");

        // Running in `$HOME` returns None rather than walking every project under `$HOME`.
        assert_eq!(
            resolve_target_root(None, Some(&home), Some(&home)).expect("ok"),
            None
        );
        // Running inside a nested project directory resolves up to the project root.
        assert_eq!(
            resolve_target_root(None, Some(&nested), Some(&home)).expect("ok"),
            Some(proj.clone())
        );
        // Explicit `--path` overrides and validates existence.
        assert_eq!(
            resolve_target_root(Some(&home), Some(&home), Some(&home)).expect("ok"),
            Some(home.clone())
        );
        assert!(
            resolve_target_root(Some(&root.join("missing")), Some(&home), Some(&home)).is_err()
        );

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-2: Linux `/proc` inspection detects open descriptors under a candidate directory.
    #[test]
    #[cfg(target_os = "linux")]
    fn reclaim_proc_check_detects_open_descriptor_inside_target() {
        let root = temp_dir("proc-check");
        let project = root.join("proj");
        let target = make_cachedir_target(&project);
        let held_file = std::fs::File::open(target.join("artifact.bin")).expect("open artifact");

        let active = collect_active_proc_paths_skipping(None);
        assert!(
            is_path_in_use_by_proc(&target, &active),
            "expected /proc/self/fd to flag open file inside target"
        );

        drop(held_file);
        let active_after = collect_active_proc_paths_skipping(None);
        assert!(
            !is_path_in_use_by_proc(&target, &active_after),
            "expected closed file no longer flagged by /proc"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-4: an active Cargo build holding `flock` on `target/<profile>/.cargo-lock` or
    /// `target/.cargo-lock` keeps the target directory even when `/proc` checks are disabled (as
    /// on macOS).
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_keeps_target_when_cargo_lock_is_held() {
        use rustix::fs::FlockOperation;

        let root = temp_dir("cargo-lock");
        let sessions_root = root.join("sessions");
        std::fs::create_dir_all(&sessions_root).expect("sessions");
        let project = root.join("proj");
        let target = make_cachedir_target(&project);
        let profile_dir = target.join("debug");
        std::fs::create_dir_all(&profile_dir).expect("debug dir");
        let lock_path = profile_dir.join(".cargo-lock");
        let held_lock = std::fs::File::create(&lock_path).expect("create .cargo-lock");
        rustix::fs::flock(&held_lock, FlockOperation::NonBlockingLockExclusive)
            .expect("lock .cargo-lock");

        let mut opts = test_options(&project, &sessions_root);
        opts.filter = Filter::Targets;
        opts.check_procs = false;

        let dry = scan(&opts);
        assert!(
            dry.items.is_empty(),
            "locked cargo target must not be items"
        );
        assert!(
            dry.kept.iter().any(|k| k.why.contains("cargo lock")),
            "expected cargo lock keep reason: {:?}",
            dry.kept
        );
        let cleaned = clean(&opts);
        assert!(cleaned.removed.is_empty());
        assert!(target.exists());

        drop(held_lock);
        let cleaned_after = clean(&opts);
        assert_eq!(cleaned_after.removed.len(), 1);
        assert!(!target.exists());

        std::fs::remove_dir_all(&root).ok();
    }

    /// RECLAIM-4: when a live (locked) session record under the checkout's project key lists
    /// `w1`, an unlocked checkout's stale `target/` under `checkouts/<key>/w1` is kept with
    /// `"checkout held by a live session"` and remains on disk after `clean`.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reclaim_keeps_unlocked_checkout_target_when_live_session_record_lists_it() {
        let root = temp_dir("live-session-checkout-target");
        let state = root.join("state");
        let sessions_root = state.join("sessions");
        let project_key = "proj-key";
        let proj_sessions = sessions_root.join(project_key);
        std::fs::create_dir_all(&proj_sessions).expect("proj sessions");

        let checkout_dir = state.join("checkouts").join(project_key).join("w1");
        let target = make_cachedir_target(&checkout_dir);

        // Write a valid session record listing `worktree: "w1"` and lock only the session record
        // (leaving `checkout_dir` itself unlocked).
        let id = "20261211-120000-abcdef";
        let snapshot = bravebot_agent::Conversation::new().snapshot();
        let record_json = serde_json::json!({
            "id": id,
            "directory": root.join("project").display().to_string(),
            "title": "live worktree session",
            "started": 1_700_000_000u64,
            "updated": 1_700_000_000u64,
            "conversation": snapshot,
            "worktree": "w1"
        });
        std::fs::write(
            proj_sessions.join(format!("{id}.json")),
            serde_json::to_string(&record_json).expect("serialize record"),
        )
        .expect("write record");
        let lock_file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(proj_sessions.join(format!("{id}.lock")))
            .expect("open session lock");
        lock_file.try_lock().expect("acquire session lock");

        let opts = Options {
            target_root: None,
            scan_checkout_targets: true,
            state_dir: Some(state.clone()),
            sessions_root: Some(sessions_root),
            temp_roots: Vec::new(),
            filter: Filter::Targets,
            min_age: DEFAULT_MIN_AGE,
            now: future_now(),
            check_procs: false,
            platform_supports_locks: true,
        };
        let scanned = scan(&opts);
        assert!(
            scanned.items.is_empty(),
            "checkout listed by live session must not be reclaimable: {:?}",
            scanned.items
        );
        assert!(
            scanned
                .kept
                .iter()
                .any(|k| k.path == target && k.why == "checkout held by a live session"),
            "expected 'checkout held by a live session' keep reason: {:?}",
            scanned.kept
        );

        let cleaned = clean(&opts);
        assert!(cleaned.removed.is_empty());
        assert!(target.exists(), "target must remain on disk after clean");

        drop(lock_file);
        std::fs::remove_dir_all(&root).ok();
    }
}
