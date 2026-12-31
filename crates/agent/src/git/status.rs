//! `status`: HEAD's tree against the index, and the index against the working tree, read the way
//! git's own status reads them, with nothing written back: no index refresh, no lock.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use gix_glob::pattern::Case;
use gix_hash::{Kind as HashKind, ObjectId};
use gix_object::Kind;
use gix_object::bstr::ByteSlice;
use gix_object::tree::EntryKind;

use super::config::parse_config;
use super::diff::family;
use super::out::{Out, in_scope, join};
use super::survey::{present, read_beneath, read_if_present};
use super::{Declined, Repository};
use bravebot_sandbox::beneath::{Kind as Listing, Listed};

const FLAG_ASSUME_VALID: u16 = 0x8000;
pub(super) const FLAG_EXTENDED: u16 = 0x4000;
pub(super) const EXTENDED_SKIP_WORKTREE: u16 = 0x4000;
const EXTENDED_INTENT_TO_ADD: u16 = 0x2000;

const MODE_FILE: u32 = 0o100644;
const MODE_EXECUTABLE: u32 = 0o100755;
const MODE_LINK: u32 = 0o120000;
const MODE_GITLINK: u32 = 0o160000;

/// Attribute names under which git converts a file's bytes on the way into the index, so that
/// comparing the file means running the conversion.
const CONVERTING: [&str; 6] = [
    "text",
    "eol",
    "crlf",
    "filter",
    "ident",
    "working-tree-encoding",
];

/// The stat data git records for an entry, each field as the index stores it: the low 32 bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Stat {
    ctime: (u32, u32),
    mtime: (u32, u32),
    ino: u32,
    uid: u32,
    gid: u32,
    size: u32,
}

impl Stat {
    #[cfg(unix)]
    pub(super) fn of(meta: &std::fs::Metadata) -> Stat {
        use std::os::unix::fs::MetadataExt;
        Stat {
            ctime: (meta.ctime() as u32, meta.ctime_nsec() as u32),
            mtime: (meta.mtime() as u32, meta.mtime_nsec() as u32),
            ino: meta.ino() as u32,
            uid: meta.uid(),
            gid: meta.gid(),
            size: meta.len() as u32,
        }
    }

    /// [`Stat::of`] for what `statat` answered, for an entry that cannot be opened, such as a link.
    #[cfg(unix)]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the index keeps the low 32 bits of each field, as `Stat::of` does"
    )]
    pub(super) fn of_stat(found: &rustix::fs::Stat) -> Stat {
        Stat {
            ctime: (found.st_ctime as u32, found.st_ctime_nsec as u32),
            mtime: (found.st_mtime as u32, found.st_mtime_nsec as u32),
            ino: found.st_ino as u32,
            uid: found.st_uid,
            gid: found.st_gid,
            size: found.st_size as u32,
        }
    }

    #[cfg(not(unix))]
    pub(super) fn of(meta: &std::fs::Metadata) -> Stat {
        Stat {
            // Git for Windows records a file's creation time as its ctime.
            ctime: since_epoch(meta.created()),
            mtime: modified(meta),
            size: meta.len() as u32,
            ..Stat::default()
        }
    }

    /// The ten stat words of an index entry with `mode`, in git's order. The device is left zero,
    /// as git compares it only when built to.
    pub(super) fn words(&self, mode: u32) -> [u32; 10] {
        [
            self.ctime.0,
            self.ctime.1,
            self.mtime.0,
            self.mtime.1,
            0,
            self.ino,
            mode,
            self.uid,
            self.gid,
            self.size,
        ]
    }

    /// Whether `now` shows no change from what the index recorded. Where this platform has no
    /// such field, it is not compared, as git for that platform leaves it zero. Off unix the
    /// creation time is not compared either.
    pub(super) fn unchanged(&self, now: &Stat) -> bool {
        if cfg!(unix) {
            self == now
        } else {
            self.mtime == now.mtime && self.size == now.size
        }
    }
}

pub(super) fn modified(meta: &std::fs::Metadata) -> (u32, u32) {
    since_epoch(meta.modified())
}

fn since_epoch(time: std::io::Result<std::time::SystemTime>) -> (u32, u32) {
    time.ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or((0, 0), |d| (d.as_secs() as u32, d.subsec_nanos()))
}

#[derive(Debug, Clone)]
pub(super) struct IndexEntry {
    pub(super) path: Vec<u8>,
    pub(super) stat: Stat,
    pub(super) mode: u32,
    pub(super) id: ObjectId,
    stage: u8,
    assume_valid: bool,
    pub(super) skip_worktree: bool,
    intent_to_add: bool,
}

fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// git's offset varint, as index version 4 prefixes each path with it.
fn varint(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut used = 0;
    let mut byte = *bytes.get(used)?;
    used += 1;
    let mut value = usize::from(byte & 0x7f);
    while byte & 0x80 != 0 {
        byte = *bytes.get(used)?;
        used += 1;
        value = value
            .checked_add(1)?
            .checked_mul(128)?
            .checked_add(usize::from(byte & 0x7f))?;
    }
    Some((value, used))
}

/// Whether git itself would check out `path`: relative, with no empty, `.` or `..` part and no
/// part that is `.git` in any case. One that is not could name a file outside the working tree.
fn safe_path(path: &[u8]) -> bool {
    !path.is_empty()
        && path.split(|b| *b == b'/').all(|part| {
            !part.is_empty()
                && part != b"."
                && part != b".."
                && !part.eq_ignore_ascii_case(b".git")
                && (!cfg!(windows) || !part.contains(&b'\\'))
        })
}

/// Parse `.git/index`, versions 2 to 4, declining the split and sparse layouts and any required
/// extension this reader does not know.
pub(super) fn parse_index(bytes: &[u8]) -> Result<Vec<IndexEntry>, Declined> {
    let bad = || Declined::Unreadable;
    if bytes.len() < 12 + 20 || &bytes[..4] != b"DIRC" {
        return Err(bad());
    }
    let version = be32(&bytes[4..8]);
    if !(2..=4).contains(&version) {
        return Err(Declined::Format);
    }
    let count = be32(&bytes[8..12]) as usize;
    let end = bytes.len() - 20;
    let checksum = &bytes[end..];
    if checksum.iter().any(|b| *b != 0) {
        let mut hasher = gix_hash::hasher(HashKind::Sha1);
        hasher.update(&bytes[..end]);
        let sum = hasher.try_finalize().map_err(|_| bad())?;
        if sum.as_bytes() != checksum {
            return Err(bad());
        }
    }
    let body = &bytes[..end];
    let mut at = 12;
    let mut entries = Vec::with_capacity(count.min(1 << 16));
    let mut previous: Vec<u8> = Vec::new();
    for _ in 0..count {
        let start = at;
        let fixed = body.get(at..at + 62).ok_or_else(bad)?;
        let word = |i: usize| be32(&fixed[i * 4..i * 4 + 4]);
        let stat = Stat {
            ctime: (word(0), word(1)),
            mtime: (word(2), word(3)),
            ino: word(5),
            uid: word(7),
            gid: word(8),
            size: word(9),
        };
        let mode = word(6);
        let id = ObjectId::try_from(&fixed[40..60]).map_err(|_| bad())?;
        let flags = u16::from_be_bytes([fixed[60], fixed[61]]);
        at += 62;
        let mut extended = 0u16;
        if flags & FLAG_EXTENDED != 0 {
            if version < 3 {
                return Err(bad());
            }
            let two = body.get(at..at + 2).ok_or_else(bad)?;
            extended = u16::from_be_bytes([two[0], two[1]]);
            at += 2;
        }
        let path = if version == 4 {
            let (strip, used) = varint(body.get(at..).ok_or_else(bad)?).ok_or_else(bad)?;
            at += used;
            let nul = body[at..].iter().position(|b| *b == 0).ok_or_else(bad)?;
            let keep = previous.len().checked_sub(strip).ok_or_else(bad)?;
            let mut path = previous[..keep].to_vec();
            path.extend_from_slice(&body[at..at + nul]);
            at += nul + 1;
            path
        } else {
            let rest = body.get(at..).ok_or_else(bad)?;
            let nul = rest.iter().position(|b| *b == 0).ok_or_else(bad)?;
            let path = rest[..nul].to_vec();
            at = start + ((at - start + nul + 8) & !7);
            path
        };
        if !safe_path(&path) {
            return Err(bad());
        }
        if !matches!(mode, MODE_FILE | MODE_EXECUTABLE | MODE_LINK | MODE_GITLINK) {
            return Err(bad());
        }
        previous.clone_from(&path);
        entries.push(IndexEntry {
            path,
            stat,
            mode,
            id,
            stage: ((flags >> 12) & 3) as u8,
            assume_valid: flags & FLAG_ASSUME_VALID != 0,
            skip_worktree: extended & EXTENDED_SKIP_WORKTREE != 0,
            intent_to_add: extended & EXTENDED_INTENT_TO_ADD != 0,
        });
    }
    while at < end {
        let header = body.get(at..at + 8).ok_or_else(bad)?;
        let size = be32(&header[4..8]) as usize;
        match &header[..4] {
            b"link" => return Err(Declined::SplitIndex),
            b"sdir" => return Err(Declined::SparseIndex),
            signature if signature[0].is_ascii_uppercase() => {}
            _ => return Err(Declined::Format),
        }
        at = at.checked_add(8 + size).ok_or_else(bad)?;
    }
    if at != end {
        return Err(bad());
    }
    Ok(entries)
}

/// The keys of `.git/config` status reads. None of them names a program.
struct Settings {
    filemode: bool,
    ignorecase: bool,
    symlinks: bool,
    /// Set to anything but false, which has git convert line endings of any file no attribute
    /// excludes.
    autocrlf: bool,
    quote_path: bool,
    untracked: Untracked,
}

/// `status.showUntrackedFiles`: list nothing, collapse a directory to one line, or every file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Untracked {
    No,
    Normal,
    All,
}

pub(super) fn boolean(value: Option<&[u8]>) -> Option<bool> {
    let Some(value) = value else {
        return Some(true);
    };
    match String::from_utf8_lossy(value)
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" | "" => Some(false),
        other => other.parse::<i64>().ok().map(|n| n != 0),
    }
}

impl Settings {
    fn read(git_dir: &Path, linked: bool) -> Result<Settings, Declined> {
        let mut settings = Settings {
            filemode: cfg!(unix),
            ignorecase: false,
            symlinks: true,
            // Git for Windows sets core.autocrlf in a system file this reader does not open.
            autocrlf: cfg!(windows),
            quote_path: true,
            untracked: Untracked::Normal,
        };
        // `config.worktree` beside the common directory is the main worktree's, which git in a linked
        // worktree does not read (CHECKOUT-4).
        let names: &[&str] = if linked {
            &["config"]
        } else {
            &["config", "config.worktree"]
        };
        for name in names {
            let Some(bytes) = read_if_present(git_dir, name)? else {
                continue;
            };
            let entries = parse_config(&bytes).ok_or(Declined::Format)?;
            for entry in entries {
                if entry.subsection.is_some() {
                    continue;
                }
                let value = entry.value.as_deref();
                let flag = || boolean(value).ok_or(Declined::Format);
                match (entry.section.as_str(), entry.key.as_str()) {
                    ("core", "bare") => {
                        if flag()? {
                            return Err(Declined::Bare);
                        }
                    }
                    ("core", "excludesfile" | "attributesfile") | ("attr", "tree") => {
                        return Err(Declined::Elsewhere);
                    }
                    ("core", "filemode") => settings.filemode = cfg!(unix) && flag()?,
                    ("core", "ignorecase") => settings.ignorecase = flag()?,
                    ("core", "symlinks") => settings.symlinks = flag()?,
                    ("core", "autocrlf") => settings.autocrlf = boolean(value) != Some(false),
                    ("core", "quotepath") => settings.quote_path = flag()?,
                    ("status", "showuntrackedfiles") => {
                        settings.untracked = match value {
                            Some(b"no") => Untracked::No,
                            Some(b"normal") => Untracked::Normal,
                            Some(b"all") => Untracked::All,
                            _ if flag()? => Untracked::Normal,
                            _ => Untracked::No,
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(settings)
    }
}

/// Where an attribute may have git convert a file, so a file there whose stat data changed is
/// reported as not compared rather than hashed as it stands on disk.
#[derive(Default)]
struct Attributes {
    /// Everything: a macro or a quoted pattern this reader does not resolve names a conversion.
    all: bool,
    /// Each pattern naming a conversion, with the directory of the file it came from.
    patterns: Vec<(String, gix_glob::Pattern)>,
    read_from: HashSet<String>,
    /// Directories whose attributes file is withheld, so any file beneath may be one git converts.
    withheld: Vec<String>,
}

impl Attributes {
    /// Read the `.gitattributes` of `dir`.
    fn add(&mut self, dir: &str, bytes: &[u8]) {
        self.read_from.insert(dir.to_owned());
        self.add_patterns(dir, bytes);
    }

    fn add_patterns(&mut self, dir: &str, bytes: &[u8]) {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        for line in bytes.lines() {
            let line = line.trim_start();
            if line.is_empty() || line[0] == b'#' {
                continue;
            }
            let (pattern, rest) = match line.find_byteset(b" \t") {
                Some(at) => (&line[..at], &line[at..]),
                None => (line, &b""[..]),
            };
            let converts = rest.fields().any(|token| {
                if token.starts_with(b"-") || token.starts_with(b"!") {
                    return false;
                }
                let name = token.split(|b| *b == b'=').next().unwrap_or_default();
                CONVERTING.iter().any(|c| c.as_bytes() == name)
            });
            let macro_or_quoted = line.starts_with(b"[attr]") || line.starts_with(b"\"");
            if macro_or_quoted {
                if converts || line.starts_with(b"\"") {
                    self.all = true;
                }
                continue;
            }
            if !converts {
                continue;
            }
            match gix_glob::Pattern::from_bytes_without_negation(pattern) {
                Some(parsed) => self.patterns.push((dir.to_owned(), parsed)),
                None => self.all = true,
            }
        }
    }

    fn converts(&self, path: &str, case: Case) -> bool {
        self.all
            || self.withheld.iter().any(|dir| {
                dir.is_empty()
                    || path
                        .strip_prefix(dir.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
            })
            || self.patterns.iter().any(|(dir, pattern)| {
                let relative = if dir.is_empty() {
                    Some(path)
                } else {
                    path.strip_prefix(dir.as_str())
                        .and_then(|rest| rest.strip_prefix('/'))
                };
                relative.is_some_and(|relative| {
                    let basename = relative.rfind('/').map(|at| at + 1);
                    pattern.matches_repo_relative_path(
                        relative.as_bytes().as_bstr(),
                        basename,
                        Some(false),
                        case,
                        gix_glob::wildmatch::Mode::NO_MATCH_SLASH_LITERAL,
                    )
                })
            })
    }
}

/// What the working tree holds at a tracked path, against its index entry.
#[derive(Debug, PartialEq, Eq)]
enum Worktree {
    Same,
    Changed(char),
    /// Comparing it means running a conversion or reading a submodule.
    NotCompared,
}

struct Walk<'a> {
    root: &'a Path,
    tracked: HashSet<Vec<u8>>,
    /// The names in `tracked` that the index holds unconflicted and not as a submodule.
    tracked_files: HashSet<Vec<u8>>,
    tracked_dirs: HashSet<Vec<u8>>,
    ignore: gix_ignore::Search,
    attributes: Attributes,
    case: Case,
    filter: Option<&'a str>,
    mode: Untracked,
    untracked: Vec<String>,
}

impl Walk<'_> {
    fn key(&self, path: &[u8]) -> Vec<u8> {
        if self.case == Case::Fold {
            path.to_ascii_lowercase()
        } else {
            path.to_vec()
        }
    }

    fn ignored(&self, path: &str, is_dir: bool) -> bool {
        self.ignore
            .pattern_matching_relative_path(path.as_bytes().as_bstr(), Some(is_dir), self.case)
            .is_some_and(|found| !found.pattern.is_negative())
    }

    /// Whether a regular file the deny rules withhold stands at `path`.
    fn withheld_file(&self, out: &Out<'_>, path: &str) -> bool {
        (out.withheld)(path)
            && std::fs::symlink_metadata(self.root.join(path))
                .is_ok_and(|meta| meta.file_type().is_file())
    }

    /// A regular file in the working tree, as long as it is one and not a link or a directory.
    fn regular(&self, out: &mut Out<'_>, path: &str) -> Result<Option<Vec<u8>>, Declined> {
        if (out.withheld)(path) {
            return Ok(None);
        }
        let full = self.root.join(path);
        match std::fs::symlink_metadata(&full) {
            Ok(meta) if meta.file_type().is_file() => {
                let mut file = open_as_seen(self.root, path, &meta)?.ok_or(Declined::Unreadable)?;
                let mut bytes = Vec::new();
                std::io::Read::read_to_end(&mut file, &mut bytes)
                    .map_err(|_| Declined::Unreadable)?;
                Ok(Some(bytes))
            }
            _ => Ok(None),
        }
    }

    /// List what is untracked beneath `dir`, or with `probe`, say only whether anything is,
    /// stopping at the first. `ignored_above` is set beneath an ignored directory that holds
    /// tracked files: git reads no ignore file there and ignores everything untracked.
    fn dir(
        &mut self,
        out: &mut Out<'_>,
        dir: &str,
        ignored_above: bool,
        probe: bool,
    ) -> Result<bool, Declined> {
        if out.late() {
            return Ok(false);
        }
        let attributes = join(dir, ".gitattributes");
        if !probe && self.withheld_file(out, &attributes) {
            out.withheld_any = true;
            self.attributes.withheld.push(dir.to_owned());
        } else if !probe && let Some(bytes) = self.regular(out, &attributes)? {
            self.attributes.add(dir, &bytes);
        }
        let ignore = join(dir, ".gitignore");
        let withheld_ignore = self.withheld_file(out, &ignore);
        if probe && withheld_ignore && !ignored_above && !self.ignored(&ignore, false) {
            // The ignore file is itself untracked here, so git lists the directory.
            return Ok(true);
        }
        // Without the patterns, nothing beneath is listed rather than what they would hide.
        out.withheld_any |= withheld_ignore && !probe && self.mode != Untracked::No;
        let ignored_above = ignored_above || withheld_ignore;
        let mut pushed = false;
        if !ignored_above && let Some(bytes) = self.regular(out, &ignore)? {
            self.ignore.add_patterns_buffer(
                &bytes,
                self.root.join(dir).join(".gitignore"),
                Some(self.root),
                gix_ignore::search::Ignore::default(),
            );
            pushed = true;
        }
        let found = self.entries(out, dir, ignored_above, probe);
        if pushed {
            self.ignore.patterns.pop();
        }
        found
    }

    fn entries(
        &mut self,
        out: &mut Out<'_>,
        dir: &str,
        ignored_above: bool,
        probe: bool,
    ) -> Result<bool, Declined> {
        #[cfg(test)]
        before_listing(dir);
        // Listed beneath a descriptor held on the working tree, one name at a time with no link
        // followed, so a directory replaced by a link after its parent listed it as a directory is
        // declined as a link rather than listed wherever the link points (GIT-8).
        let listing = match Listed::beneath(self.root, Path::new(dir)) {
            Ok(listing) => listing,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            // A refused open is told apart as a link by looking at the name without following it;
            // nothing is opened through it.
            Err(_) => {
                return match std::fs::symlink_metadata(self.root.join(dir)) {
                    Ok(meta) if meta.file_type().is_symlink() => Err(Declined::Linked),
                    _ => Err(Declined::Unreadable),
                };
            }
        };
        let mut children = listing.entries().map_err(|_| Declined::Unreadable)?;
        children.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, kind) in children {
            let Some(name) = name.to_str() else {
                out.withheld_any = true;
                continue;
            };
            if name == ".git" || (self.case == Case::Fold && name.eq_ignore_ascii_case(".git")) {
                continue;
            }
            let child = join(dir, name);
            if !in_scope(&child, self.filter) {
                continue;
            }
            let withheld = (out.withheld)(&child);
            let key = self.key(child.as_bytes());
            if self.mode == Untracked::No {
                if !withheld && kind == Listing::Directory && self.tracked_dirs.contains(&key) {
                    let ignored = ignored_above || self.ignored(&child, true);
                    self.dir(out, &child, ignored, false)?;
                }
                continue;
            }
            if withheld {
                out.withheld_any = true;
                continue;
            }
            if kind == Listing::Directory {
                // A directory standing where a tracked file was holds untracked files, which
                // `git status -uall` names. A submodule's directory is its own repository's to
                // list.
                if !probe
                    && self.tracked.contains(&key)
                    && (self.mode != Untracked::All || !self.tracked_files.contains(&key))
                {
                    continue;
                }
                if !probe && self.tracked_dirs.contains(&key) {
                    let ignored = ignored_above || self.ignored(&child, true);
                    self.dir(out, &child, ignored, false)?;
                    continue;
                }
                if ignored_above || self.ignored(&child, true) {
                    continue;
                }
                let nested = is_repository(&self.root.join(&child));
                let inside_filter = self.filter.is_some_and(|f| {
                    f.strip_prefix(child.as_str())
                        .is_some_and(|r| r.starts_with('/'))
                });
                if !probe && !nested && (inside_filter || self.mode == Untracked::All) {
                    self.dir(out, &child, false, false)?;
                    continue;
                }
                if nested || self.dir(out, &child, false, true)? {
                    if probe {
                        return Ok(true);
                    }
                    if within(&child, self.filter) {
                        self.untracked.push(format!("{child}/"));
                    }
                }
            } else {
                // Git lists no fifo, socket or device.
                if !matches!(kind, Listing::File | Listing::Link) {
                    continue;
                }
                if !probe && self.tracked.contains(&key) {
                    continue;
                }
                if ignored_above || self.ignored(&child, false) {
                    continue;
                }
                if probe {
                    return Ok(true);
                }
                if within(&child, self.filter) {
                    self.untracked.push(child);
                }
            }
            if out.late() {
                break;
            }
        }
        Ok(false)
    }
}

/// Hash a file's bytes, or a link's target, as the blob git would store for it unconverted.
fn hash_blob(
    source: &mut dyn std::io::Read,
    len: u64,
    out: &mut Out<'_>,
) -> Result<Option<ObjectId>, Declined> {
    let mut hasher = gix_hash::hasher(HashKind::Sha1);
    hasher.update(&gix_object::encode::loose_header(Kind::Blob, len));
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        if out.late() {
            return Ok(None);
        }
        let read = source.read(&mut buffer).map_err(|_| Declined::Unreadable)?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > len {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    if total != len {
        return Ok(Some(ObjectId::null(HashKind::Sha1)));
    }
    hasher
        .try_finalize()
        .map(Some)
        .map_err(|_| Declined::Unreadable)
}

struct Compare<'a> {
    root: &'a Path,
    settings: &'a Settings,
    attributes: &'a Attributes,
    case: Case,
    index_time: (u32, u32),
    real_dirs: HashSet<String>,
}

impl Compare<'_> {
    /// Whether each directory above `path` is a directory, not a link: git treats a file beneath a
    /// link as gone, and following one could read outside the working tree.
    fn leading_dirs_real(&mut self, path: &str) -> Result<bool, Declined> {
        let mut at = 0;
        while let Some(slash) = path[at..].find('/') {
            let dir = &path[..at + slash];
            at += slash + 1;
            if self.real_dirs.contains(dir) {
                continue;
            }
            match std::fs::symlink_metadata(self.root.join(dir)) {
                Ok(meta) if meta.file_type().is_dir() => {
                    self.real_dirs.insert(dir.to_owned());
                }
                Ok(_) => return Ok(false),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) =>
                {
                    return Ok(false);
                }
                Err(_) => return Err(Declined::Unreadable),
            }
        }
        Ok(true)
    }

    /// Whether an intent-to-add path still holds what git would add, reached through real
    /// directories: git counts a directory there as the file gone unless it is a repository.
    fn still_there(&mut self, path: &str) -> Result<bool, Declined> {
        let full = self.root.join(path);
        Ok(self.leading_dirs_real(path)?
            && present(&full)?
            && !std::fs::symlink_metadata(&full)
                .is_ok_and(|meta| meta.is_dir() && !is_repository(&full)))
    }

    fn worktree(
        &mut self,
        out: &mut Out<'_>,
        path: &str,
        entry: &IndexEntry,
    ) -> Result<Option<Worktree>, Declined> {
        if entry.skip_worktree || entry.assume_valid {
            return Ok(Some(Worktree::Same));
        }
        if !self.leading_dirs_real(path)? {
            return Ok(Some(Worktree::Changed('D')));
        }
        let full = self.root.join(path);
        let meta = match std::fs::symlink_metadata(&full) {
            Ok(meta) => meta,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                return Ok(Some(Worktree::Changed('D')));
            }
            Err(_) => return Err(Declined::Unreadable),
        };
        let kind = meta.file_type();
        if entry.mode == MODE_GITLINK {
            return Ok(Some(if kind.is_dir() {
                Worktree::NotCompared
            } else {
                Worktree::Changed('T')
            }));
        }
        if kind.is_symlink() {
            if entry.mode != MODE_LINK {
                return Ok(Some(Worktree::Changed('T')));
            }
            let target = std::fs::read_link(&full).map_err(|_| Declined::Unreadable)?;
            let target = target.as_os_str().as_encoded_bytes().to_vec();
            let len = target.len() as u64;
            return Ok(hash_blob(&mut target.as_slice(), len, out)?.map(|id| {
                if id == entry.id {
                    Worktree::Same
                } else {
                    Worktree::Changed('M')
                }
            }));
        }
        if !kind.is_file() {
            return Ok(Some(Worktree::Changed('D')));
        }
        if entry.mode == MODE_LINK && self.settings.symlinks {
            return Ok(Some(Worktree::Changed('T')));
        }
        if self.settings.filemode
            && entry.mode != MODE_LINK
            && executable(&meta) != (entry.mode == MODE_EXECUTABLE)
        {
            return Ok(Some(Worktree::Changed('M')));
        }
        let now = Stat::of(&meta);
        let racy = entry.stat.mtime >= self.index_time;
        // Git zeroes the recorded size of an entry it smudged as racy, so the stat says nothing.
        let smudged = entry.stat.size == 0 && entry.id != ObjectId::empty_blob(HashKind::Sha1);
        if entry.stat.unchanged(&now) && !racy && !smudged {
            return Ok(Some(Worktree::Same));
        }
        // As git does, a size other than the recorded one is a change without reading the file,
        // unless the recorded size is zero, which git writes for an entry it could not vouch for.
        if entry.stat.size != now.size && entry.stat.size != 0 {
            return Ok(Some(Worktree::Changed('M')));
        }
        if self.settings.autocrlf || self.attributes.converts(path, self.case) {
            return Ok(Some(Worktree::NotCompared));
        }
        let Some(mut file) = open_as_seen(self.root, path, &meta)? else {
            return Ok(Some(Worktree::NotCompared));
        };
        Ok(hash_blob(&mut file, meta.len(), out)?.map(|id| {
            if id == entry.id {
                Worktree::Same
            } else {
                Worktree::Changed('M')
            }
        }))
    }
}

#[cfg(unix)]
fn executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o100 != 0
}

#[cfg(not(unix))]
fn executable(_meta: &std::fs::Metadata) -> bool {
    false
}

fn tree_mode(kind: EntryKind) -> u32 {
    match kind {
        EntryKind::BlobExecutable => MODE_EXECUTABLE,
        EntryKind::Link => MODE_LINK,
        EntryKind::Commit => MODE_GITLINK,
        EntryKind::Blob | EntryKind::Tree => MODE_FILE,
    }
}

/// HEAD's tree as a flat map from each file's path to its mode and blob, descending only where the
/// filter reaches.
fn flatten(
    repo: &Repository,
    out: &mut Out<'_>,
    tree: ObjectId,
    prefix: &str,
    filter: Option<&str>,
    files: &mut BTreeMap<Vec<u8>, (u32, ObjectId)>,
) -> Result<(), Declined> {
    if out.late() {
        return Ok(());
    }
    for entry in repo.entries(Some(tree))?.into_values() {
        let Some(name) = entry.name else {
            out.withheld_any = true;
            continue;
        };
        let path = join(prefix, &name);
        if !in_scope(&path, filter) {
            continue;
        }
        if entry.kind == EntryKind::Tree {
            flatten(repo, out, entry.id, &path, filter, files)?;
        } else {
            files.insert(path.into_bytes(), (tree_mode(entry.kind), entry.id));
        }
    }
    Ok(())
}

/// Which side of a merge holds a path, as git's short status codes a conflict.
fn conflict(stages: u8) -> &'static str {
    match stages {
        0b001 => "DD",
        0b010 => "AU",
        0b011 => "UD",
        0b100 => "UA",
        0b101 => "DU",
        0b110 => "AA",
        _ => "UU",
    }
}

/// A path as git's short status writes it: in double quotes, with C escapes, where it holds a
/// space, a quote, a backslash, a control byte, or with `core.quotePath` on, a byte past ASCII.
fn quoted(path: &str, fully: bool) -> Cow<'_, str> {
    let escaped = |b: u8| b == b'"' || b == b'\\' || b < 0x20 || b == 0x7f || (fully && b >= 0x80);
    if !path.bytes().any(|b| b == b' ' || escaped(b)) {
        return Cow::Borrowed(path);
    }
    let mut text = String::from("\"");
    let mut plain = Vec::new();
    for b in path.bytes() {
        if !escaped(b) {
            plain.push(b);
            continue;
        }
        text.push_str(&String::from_utf8_lossy(&std::mem::take(&mut plain)));
        let named = match b {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            0x07 => "\\a",
            0x08 => "\\b",
            b'\t' => "\\t",
            b'\n' => "\\n",
            0x0b => "\\v",
            0x0c => "\\f",
            b'\r' => "\\r",
            _ => {
                let _ = write!(text, "\\{b:03o}");
                continue;
            }
        };
        text.push_str(named);
    }
    text.push_str(&String::from_utf8_lossy(&plain));
    text.push('"');
    Cow::Owned(text)
}

/// Whether `path` is the filter or beneath it: what git's pathspec lists, where [`in_scope`] also
/// admits the directories above the filter so a walk can reach it.
fn within(path: &str, filter: Option<&str>) -> bool {
    filter.is_none_or(|filter| {
        path == filter
            || path
                .strip_prefix(filter)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

/// Whether `dir` holds a repository of its own: a `.git` file pointing at one, or a `.git`
/// directory with a HEAD, either one reached through a link as git reaches it.
fn is_repository(dir: &Path) -> bool {
    let git = dir.join(".git");
    match std::fs::metadata(&git) {
        Ok(meta) if meta.is_file() => true,
        Ok(meta) if meta.is_dir() => std::fs::symlink_metadata(git.join("HEAD")).is_ok(),
        _ => false,
    }
}

/// The hook [`hold_listings`] sets, called with each directory a walk is about to list.
#[cfg(test)]
type ListingHook = Box<dyn Fn(&str)>;

#[cfg(test)]
thread_local! {
    static BEFORE_LISTING: std::cell::RefCell<Option<ListingHook>> =
        const { std::cell::RefCell::new(None) };
}

/// Run the hook [`hold_listings`] set with the directory a walk of the working tree or of `.git`
/// is about to list, after its parent listed it and before it is opened.
#[cfg(test)]
pub(super) fn before_listing(dir: &str) {
    BEFORE_LISTING.with(|hook| {
        if let Some(hook) = hook.borrow().as_ref() {
            hook(dir);
        }
    });
}

/// Makes the status walk on this thread call `hook` with each directory before it lists it, until
/// the returned value is dropped.
///
/// Only the Unix tests that swap a directory for a link use it, so it is not built elsewhere.
#[cfg(all(test, unix))]
pub(crate) fn hold_listings(hook: impl Fn(&str) + 'static) -> HeldListings {
    BEFORE_LISTING.with(|held| *held.borrow_mut() = Some(Box::new(hook)));
    HeldListings
}

/// What [`hold_listings`] returns.
#[cfg(all(test, unix))]
pub(crate) struct HeldListings;

#[cfg(all(test, unix))]
impl Drop for HeldListings {
    fn drop(&mut self) {
        BEFORE_LISTING.with(|held| *held.borrow_mut() = None);
    }
}

/// Open the file `seen` describes at `path` beneath `root`, or `None` if what stands there now is
/// another file: one swapped for a link since it was looked at, or reached through a directory on
/// the way swapped for a link, would otherwise be read wherever the link points, and one swapped
/// for a fifo would hold the open until a writer came. On Unix the open is made beneath a
/// descriptor held on `root` and follows no link on the way or at the name; elsewhere it is made by
/// path.
fn open_as_seen(
    root: &Path,
    path: &str,
    seen: &std::fs::Metadata,
) -> Result<Option<std::fs::File>, Declined> {
    #[cfg(unix)]
    {
        use bravebot_sandbox::beneath::Refused;
        use std::os::unix::fs::MetadataExt;
        let (file, opened) = match bravebot_sandbox::beneath::open(root, Path::new(path)) {
            Ok(found) => found,
            Err(Refused::Linked | Refused::Missing | Refused::NotNormal) => return Ok(None),
            Err(Refused::Unreadable(_)) => return Err(Declined::Unreadable),
        };
        if !opened.is_file() || (opened.dev(), opened.ino()) != (seen.dev(), seen.ino()) {
            return Ok(None);
        }
        Ok(Some(file))
    }
    #[cfg(not(unix))]
    {
        let _ = seen;
        std::fs::File::open(root.join(path))
            .map(Some)
            .map_err(|_| Declined::Unreadable)
    }
}

#[derive(Default)]
struct Tracked {
    zero: Option<IndexEntry>,
    stages: u8,
}

/// The entries of the repository's index and when it was last written, or none where there is no
/// index file.
fn read_index(repo: &Repository) -> Result<(Vec<IndexEntry>, (u32, u32)), Declined> {
    // Read through a descriptor held on the directory, so an index replaced with a link after the
    // survey checked it is declined rather than followed (GIT-8).
    match read_beneath(&repo.admin, "index")? {
        Some((bytes, meta)) => Ok((parse_index(&bytes)?, modified(&meta))),
        None => Ok((Vec::new(), (0, 0))),
    }
}

/// HEAD's files as a flat map, empty where there is no commit yet. Where the caller named a commit
/// to compare with, its files instead.
fn head_files(
    repo: &Repository,
    out: &mut Out<'_>,
    filter: Option<&str>,
) -> Result<BTreeMap<Vec<u8>, (u32, ObjectId)>, Declined> {
    let mut head = BTreeMap::new();
    match repo.base.map_or_else(|| repo.head(), Ok) {
        Ok(commit) => {
            let tree = repo.info(&commit)?.tree;
            flatten(repo, out, tree, "", filter, &mut head)?;
        }
        Err(Declined::NoCommits) => {}
        Err(other) => return Err(other),
    }
    Ok(head)
}

/// The tree entry kind a file mode names.
fn kind_of_mode(mode: u32) -> EntryKind {
    match mode & 0o170000 {
        0o120000 => EntryKind::Link,
        0o160000 => EntryKind::Commit,
        _ if mode & 0o100 != 0 => EntryKind::BlobExecutable,
        _ => EntryKind::Blob,
    }
}

/// Answer `staged`: what is in the index and not in HEAD, as the hunks `git diff --cached
/// --no-renames` prints.
///
/// Nothing is read from the working tree. A path in conflict and a path only marked with `git add
/// -N` hold no staged content, so each is named in a line of its own and given no hunks.
pub(super) fn staged(
    repo: &Repository,
    out: &mut Out<'_>,
    filter: Option<&str>,
) -> Result<(), Declined> {
    let (entries, _) = read_index(repo)?;
    let head = head_files(repo, out, filter)?;

    let mut index: BTreeMap<Vec<u8>, (u32, ObjectId)> = BTreeMap::new();
    let mut unmerged: Vec<Vec<u8>> = Vec::new();
    let mut skipped: HashSet<Vec<u8>> = HashSet::new();
    for entry in entries {
        if entry.stage != 0 {
            skipped.insert(entry.path.clone());
            unmerged.push(entry.path);
        } else if entry.intent_to_add {
            skipped.insert(entry.path);
        } else {
            index.insert(entry.path, (entry.mode, entry.id));
        }
    }

    let mut paths: Vec<&Vec<u8>> = head.keys().chain(index.keys()).collect();
    paths.sort();
    paths.dedup();
    for bytes in paths {
        if out.late() || (out.text.cut && out.text.full()) {
            break;
        }
        let Ok(path) = std::str::from_utf8(bytes) else {
            out.withheld_any = true;
            continue;
        };
        if !in_scope(path, filter) {
            continue;
        }
        let (old, new) = (head.get(bytes), index.get(bytes));
        // A conflicted or intent-to-add path has no entry at stage 0, which is not a deletion.
        if old == new || (new.is_none() && skipped.contains(bytes)) {
            continue;
        }
        if (out.withheld)(path) {
            out.withheld_any = true;
            continue;
        }
        if !out.room() {
            break;
        }
        let side =
            |entry: Option<&(u32, ObjectId)>| entry.map(|(mode, id)| (kind_of_mode(*mode), *id));
        match (side(old), side(new)) {
            (Some(x), Some(y)) if family(x.0) != family(y.0) => {
                repo.patch(out, path, Some(x), None)?;
                repo.patch(out, path, None, Some(y))?;
            }
            (x, y) => repo.patch(out, path, x, y)?,
        }
    }
    unmerged.sort();
    unmerged.dedup();
    for bytes in &unmerged {
        let Ok(path) = std::str::from_utf8(bytes) else {
            out.withheld_any = true;
            continue;
        };
        if in_scope(path, filter) && !(out.withheld)(path) {
            out.text.line(&format!("* Unmerged path {path}"));
        }
    }
    if out.text.lines == 0 && !out.timed_out && !out.withheld_any {
        out.text.line("(nothing is staged)");
    }
    Ok(())
}

/// Answer `status` for the repository at `repo`, whose working tree is the directory holding its
/// `.git`.
pub(super) fn answer(
    repo: &Repository,
    out: &mut Out<'_>,
    filter: Option<&str>,
) -> Result<(), Declined> {
    let git_dir = repo.git_dir.as_path();
    let root = repo.work_tree.as_deref().ok_or(Declined::NoRepository)?;
    let settings = Settings::read(git_dir, repo.linked)?;
    let case = if settings.ignorecase {
        Case::Fold
    } else {
        Case::Sensitive
    };

    let (entries, index_time) = read_index(repo)?;
    let head = head_files(repo, out, filter)?;

    let mut tracked: BTreeMap<Vec<u8>, Tracked> = BTreeMap::new();
    for entry in entries {
        let slot = tracked.entry(entry.path.clone()).or_default();
        if entry.stage == 0 {
            slot.zero = Some(entry);
        } else {
            slot.stages |= 1 << (entry.stage - 1);
        }
    }

    let mut walk = Walk {
        root,
        tracked: HashSet::new(),
        tracked_files: HashSet::new(),
        tracked_dirs: HashSet::new(),
        ignore: gix_ignore::Search::default(),
        attributes: Attributes::default(),
        case,
        filter,
        mode: match out.every_untracked {
            true => Untracked::All,
            false => settings.untracked,
        },
        untracked: Vec::new(),
    };
    for (path, entry) in &tracked {
        walk.tracked.insert(walk.key(path));
        if entry.zero.as_ref().is_some_and(|e| e.mode != MODE_GITLINK) {
            walk.tracked_files.insert(walk.key(path));
        }
        let mut at = 0;
        while let Some(slash) = path[at..].iter().position(|b| *b == b'/') {
            walk.tracked_dirs.insert(walk.key(&path[..at + slash]));
            at += slash + 1;
        }
    }
    if let Some(bytes) = read_if_present(git_dir, "info/exclude")? {
        walk.ignore.add_patterns_buffer(
            &bytes,
            git_dir.join("info").join("exclude"),
            None,
            gix_ignore::search::Ignore::default(),
        );
    }
    if let Some(bytes) = read_if_present(git_dir, "info/attributes")? {
        walk.attributes.add_patterns("", &bytes);
    }
    walk.dir(out, "", false, false)?;

    // A tracked attributes file gone from the working tree still applies, from the index.
    for (path, slot) in &tracked {
        let Some(entry) = &slot.zero else { continue };
        let Ok(path) = std::str::from_utf8(path) else {
            continue;
        };
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        if name == ".gitattributes"
            && (dir.is_empty() || in_scope(dir, filter))
            && !walk.attributes.read_from.contains(dir)
            && !walk.attributes.withheld.iter().any(|d| d == dir)
        {
            if (out.withheld)(path) {
                out.withheld_any = true;
                walk.attributes.withheld.push(dir.to_owned());
            } else {
                let bytes = repo.object(&entry.id, Kind::Blob)?;
                walk.attributes.add(dir, &bytes);
            }
        }
    }

    let mut compare = Compare {
        root,
        settings: &settings,
        attributes: &walk.attributes,
        case,
        index_time,
        real_dirs: HashSet::new(),
    };
    out.listing = Some(super::Listing::default());
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut not_compared: Vec<String> = Vec::new();
    let mut paths: Vec<&Vec<u8>> = head.keys().chain(tracked.keys()).collect();
    paths.sort();
    paths.dedup();
    for bytes in paths {
        if out.late() {
            break;
        }
        let Ok(path) = std::str::from_utf8(bytes) else {
            out.withheld_any = true;
            continue;
        };
        if !within(path, filter) {
            continue;
        }
        if (out.withheld)(path) {
            out.withheld_any = true;
            continue;
        }
        let slot = tracked.get(bytes);
        if let Some(slot) = slot
            && slot.stages != 0
        {
            rows.push((conflict(slot.stages).to_owned(), path.to_owned()));
            continue;
        }
        let entry = slot.and_then(|s| s.zero.as_ref());
        let staged = match (head.get(bytes), entry) {
            (None, Some(e)) if e.intent_to_add => ' ',
            (None, Some(_)) => 'A',
            (Some(_), None) => 'D',
            (Some((mode, id)), Some(e)) if *mode != e.mode || *id != e.id => {
                if (*mode & 0o170000) != (e.mode & 0o170000) {
                    'T'
                } else {
                    'M'
                }
            }
            _ => ' ',
        };
        let unstaged = match entry {
            None => ' ',
            Some(e) if e.intent_to_add => match compare.still_there(path)? {
                true => 'A',
                false => 'D',
            },
            Some(e) => match compare.worktree(out, path, e)? {
                None => break,
                Some(Worktree::Same) => ' ',
                Some(Worktree::Changed(code)) => code,
                Some(Worktree::NotCompared) => {
                    not_compared.push(path.to_owned());
                    ' '
                }
            },
        };
        if staged != ' ' || unstaged != ' ' {
            rows.push((format!("{staged}{unstaged}"), path.to_owned()));
        }
    }

    let mut untracked = std::mem::take(&mut walk.untracked);
    untracked.sort();
    if rows.is_empty() && untracked.is_empty() && not_compared.is_empty() && !out.timed_out {
        out.text.line(if out.withheld_any {
            "Nothing to commit among the paths this answer could read."
        } else {
            "Nothing to commit: the index matches HEAD and the working tree matches the index."
        });
        return Ok(());
    }
    for (code, path) in rows {
        if !out.room() {
            return Ok(());
        }
        out.text
            .line(&format!("{code} {}", quoted(&path, settings.quote_path)));
        if let Some(listing) = out.listing.as_mut() {
            match code.as_str() {
                // A conflict is left for the person.
                "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU" => out.listing_partial = true,
                // Comparing with a commit, a path it does not hold was never there to delete, as
                // one added to the index and deleted again (CHECKOUT-14).
                _ if code.contains('D') => {
                    if repo.base.is_none() || head.contains_key(path.as_bytes()) {
                        listing.removed.push(path.clone());
                    }
                }
                _ => listing.changed.push(path.clone()),
            }
        }
        out.shown.push(path);
    }
    for path in untracked {
        if !out.room() {
            return Ok(());
        }
        out.text
            .line(&format!("?? {}", quoted(&path, settings.quote_path)));
        match (path.ends_with('/'), out.listing.as_mut()) {
            // A directory git did not open lists no file in it.
            (true, _) => out.listing_partial = true,
            (false, Some(listing)) => listing.changed.push(path.clone()),
            (false, None) => {}
        }
        out.shown.push(path.trim_end_matches('/').to_owned());
    }
    if !not_compared.is_empty() {
        out.listing_partial = true;
    }
    if !not_compared.is_empty() && out.room() {
        let instead = if out.beside.holds(crate::tools::Named::Run) {
            "; use run with git status for these:"
        } else {
            ":"
        };
        out.text.line(&format!(
            "Not compared, since git would convert them on the way into the index (an attribute \
             or core.autocrlf asks for a filter or line-ending conversion, or an attributes file \
             above them is withheld), they are submodules, or they changed while being read{instead}"
        ));
        for path in not_compared {
            if !out.room() {
                return Ok(());
            }
            out.text
                .line(&format!("   {}", quoted(&path, settings.quote_path)));
            out.shown.push(path);
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::open_as_seen;

    /// Fails where the file is opened by its full path with `O_NOFOLLOW` alone, as `open_as_seen`
    /// did: a directory on the way swapped for a link is followed by the `symlink_metadata` the
    /// status takes and by the open alike, so the two agree on the outside file and its bytes are
    /// read and hashed.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_working_tree_file_behind_a_directory_swapped_for_a_link_is_not_read() {
        let base = crate::testutil::scratch_dir("status-open-as-seen-swap");
        std::fs::remove_dir_all(&base).ok();
        let root = base.join("root");
        let elsewhere = base.join("elsewhere");
        std::fs::create_dir_all(root.join("dir")).expect("root");
        std::fs::create_dir_all(&elsewhere).expect("elsewhere");
        std::fs::write(root.join("dir/file.txt"), "inside").expect("inside");
        std::fs::write(elsewhere.join("file.txt"), "outside").expect("outside");

        let seen = std::fs::symlink_metadata(root.join("dir/file.txt")).expect("seen");
        let mut file = open_as_seen(&root, "dir/file.txt", &seen)
            .expect("open")
            .expect("the file the status looked at is opened");
        let mut text = String::new();
        std::io::Read::read_to_string(&mut file, &mut text).expect("read");
        assert_eq!(text, "inside");

        std::fs::rename(root.join("dir"), base.join("moved")).expect("move");
        std::os::unix::fs::symlink(&elsewhere, root.join("dir")).expect("link");
        let seen = std::fs::symlink_metadata(root.join("dir/file.txt")).expect("seen");
        assert!(
            open_as_seen(&root, "dir/file.txt", &seen)
                .expect("open")
                .is_none(),
            "a file behind a directory swapped for a link was opened"
        );
        std::fs::remove_dir_all(&base).ok();
    }
}
