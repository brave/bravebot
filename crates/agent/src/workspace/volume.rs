//! How the volume under the workspace spells and compares names: the separator the host uses,
//! the key a path is held under, and whether two spellings are one file or the volume folds case.
//! The probes ask the file system about names and read no file's bytes.

use super::destination;
use bravebot_core::CaseFolding;
use bravebot_core::spelling::to_key;
use bravebot_core::trust::{CaseSource, DirectoryCase};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Whether this host separates one segment of a path from the next with a backslash as well as with
/// a slash.
///
/// The one place the question is asked. The kernel takes the answer as data rather than asking for
/// itself, since it has no filesystem, so this is what [`crate::permissions::from_settings`] hands
/// it for the rules, what [`Workspace::trust_key`] and [`Workspace::relative_display`] hand it for
/// the map's keys, what a turn's policy spells every name it asks the map about under, and what a
/// resumed session's record is replayed under.
///
/// Every key the map holds is `/`-spelled (TRUST-18) and the host hands a path back separated its
/// own way, so without the respelling a name below the workspace root is one opaque segment
/// wherever the two differ: a rule the map holds about a directory does not reach the files under
/// it, the rule a write recorded about a path is invisible to the next read of that path, and the
/// broader answer given about the project at startup decides both.
pub const BACKSLASH_SEPARATES: bool = cfg!(windows);

/// The key the trust map holds a rule about `resolved` under, for a name the workspace resolved:
/// the primary root, a directory opened by name, or a file below either.
///
/// What a front end hands [`bravebot_core::TrustStore::new`] as the working directory and trusts a
/// directory added by name under, so the root's key is spelled as every key below it is and a rule
/// about a directory above the project reaches the project as it does where paths begin with `/`.
///
/// A name with no `/`-spelling, a share or a device path, is not one the workspace opens a
/// directory under ([`refuse_unkeyable`]), which is the direction that trusts nothing.
pub fn key_of(resolved: &Path) -> String {
    to_key(&resolved.to_string_lossy(), BACKSLASH_SEPARATES).into_owned()
}

/// The path the map key `key` names on this host, where it is a full one.
pub(super) fn host_path(key: &str) -> Option<&Path> {
    let path = match BACKSLASH_SEPARATES {
        true => key.strip_prefix('/').filter(|rest| {
            matches!(rest.as_bytes(), [letter, b':', b'/', ..] if letter.is_ascii_alphabetic())
        })?,
        false => Some(key).filter(|key| key.starts_with('/'))?,
    };
    Some(Path::new(path))
}

/// The map key `key`, spelled as the volume spells each part of it that exists and through every
/// link, which is how [`key_of`] spells a working directory there.
///
/// `None` for a key that names no full path on this host, or one that does not resolve.
pub(crate) fn on_disk(key: &str) -> Option<String> {
    destination(host_path(key)?).map(|resolved| key_of(&resolved))
}

/// Whether the map keys `one` and `other` name one file that is there now, as the volume says.
pub(crate) fn one_file(one: &str, other: &str) -> bool {
    let id = |key| host_path(key).map(file_id);
    matches!((id(one), id(other)), (Some(Ok(one)), Some(Ok(other))) if one == other)
}

/// An empty trust map for the workspace at `root`, comparing names the way the volume it is on
/// does (TRUST-2).
///
/// What a front end makes a map with, in place of [`bravebot_core::TrustStore::new`] and
/// [`key_of`] separately: the map cannot ask the volume, since `bravebot-core` performs no I/O.
#[must_use]
pub fn trust_store(root: &Path) -> bravebot_core::TrustStore {
    bravebot_core::TrustStore::new(key_of(root)).with_case_source(volume_case(root))
}

/// The answer to whether the names looked up directly inside a directory fold case, asked of the
/// filesystem per directory below `root` (TRUST-2, PERM-3).
///
/// A directory that does not exist takes the answer of its nearest existing ancestor, since a new
/// directory inherits the flag of its parent. Where `root` itself does not exist the answer is
/// [`CaseFolding::Unknown`] for every directory. The answer derives from the filesystem only.
#[must_use]
pub fn volume_case(root: &Path) -> CaseSource {
    static SHARED: OnceLock<Arc<Cache>> = OnceLock::new();
    let cache = SHARED.get_or_init(Default::default);
    CaseSource::asked(VolumeCase::new(root, Host, Arc::clone(cache)))
}

/// Whether the names looked up directly inside `root` are held two spellings differing only in
/// case as one file.
///
/// A filesystem can decide this per directory: ext4 and f2fs fold case in a directory carrying the
/// casefold flag, so the workspace can fold where its parent does not and the reverse. The answer
/// is therefore about the names inside `root`, and a name that is only looked up in `root`'s
/// parent is not evidence for them. On Linux the flag of `root` itself is read. Where the flag is
/// clear and the nearest lettered name folds in a directory that carries the flag, the folding
/// belongs to that directory and `root` does not fold. In every other case the name of `root` is
/// looked up in the other case, which is how a volume that folds as a whole answers.
///
/// `false` whenever that cannot be told, which is right for what a rule grants: a rule about `Docs`
/// covers `docs` where they are one file and would cover a different file where they are two. A rule
/// that withholds trust, a reservation of a path for a writer, a record of an untrusted file and a
/// permission rule in `deny` or `ask` are not served by that answer, since a volume that folds and
/// is read as one that does not costs a refused file read as open under another case. The first
/// three ask [`volume_case_folding`] and the permission rules ask [`case_answer`], which say when
/// the volume could not be asked.
///
/// The question is put with the working directory's own name, a path the person chose, and only
/// the answer of the filesystem is used. No file is created and no name in the tree is read.
#[must_use]
pub fn volume_folds_case(root: &Path) -> bool {
    volume_case_folding(root).folds()
}

/// [`volume_folds_case`] where `None` says the filesystem could not be asked, which is not the
/// answer that the names are kept apart.
///
/// A caller that grants or vouches reads `None` as no, since a fold widens what it reaches. A rule
/// that restricts reads it as yes ([`bravebot_core::permissions::Anchors::case_unknown`]): a
/// `Read(.env)` that compared bytes where the volume opens `.ENV` as the same file would leave the
/// file open to the planner, and a fold that is not needed covers a second file with a refusal and
/// grants nothing. `None` is not remembered, so a directory that could not be read is asked again.
#[must_use]
pub fn case_answer(root: &Path) -> Option<bool> {
    match volume_case_folding(root) {
        CaseFolding::Folds => Some(true),
        CaseFolding::Keeps => Some(false),
        CaseFolding::Unknown => None,
    }
}

/// What the volume under `root` says about case folding: that it holds two spellings differing only
/// in case as one file, that it holds them apart, or that it could not be asked (TRUST-2).
///
/// [`volume_folds_case`] with the failure kept. The trust map, the writer reservation and the memory
/// record read it, so a volume that cannot be asked is compared as one that might fold wherever
/// that only refuses, and as one that does not wherever it would grant. A failed probe is not
/// remembered, so the next call asks again.
#[must_use]
pub fn volume_case_folding(root: &Path) -> CaseFolding {
    volume_case(root).folding_in("")
}

/// What a directory says about the names looked up inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Flag {
    /// The filesystem reports flags and the casefold flag is set.
    Set,
    /// The filesystem reports flags and the casefold flag is clear.
    #[cfg_attr(
        not(target_os = "linux"),
        expect(
            clippy::allow_attributes,
            reason = "an expect of dead_code is unfulfilled in a test build, which uses the variant everywhere"
        ),
        allow(
            dead_code,
            reason = "only Linux reads a flag, tests build it everywhere"
        )
    )]
    Clear,
    /// The directory opened and the filesystem reports no flag (APFS, NTFS, FAT, or a host that
    /// cannot read one), so the volume's own answer decides.
    Unreported,
    /// The directory could not be opened.
    Unreadable,
}

/// What identifies a directory, and when it last changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stamp {
    /// The volume the directory is on, where the host reports one. `None` where it does not
    /// (Windows), so no two directories are taken to share a volume.
    pub(super) dev: Option<u64>,
    pub(super) ino: u64,
    /// Seconds and nanoseconds of the last change of the inode, where the host says.
    pub(super) ctime: Option<(i64, i64)>,
}

/// The filesystem as [`VolumeCase`] asks it, so a test can stand in for one.
pub(super) trait Disk: Send + Sync {
    /// The stamp of the directory `path`, following a link.
    fn stamp(&self, path: &Path) -> std::io::Result<Stamp>;
    fn flag(&self, path: &Path) -> Flag;
    fn id(&self, path: &Path) -> std::io::Result<FileId>;
}

/// The filesystem of this host.
pub(super) struct Host;

impl Disk for Host {
    #[cfg(unix)]
    fn stamp(&self, path: &Path) -> std::io::Result<Stamp> {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata(path)?;
        Ok(Stamp {
            dev: Some(meta.dev()),
            ino: meta.ino(),
            ctime: Some((meta.ctime(), meta.ctime_nsec())),
        })
    }

    #[cfg(not(unix))]
    fn stamp(&self, path: &Path) -> std::io::Result<Stamp> {
        std::fs::metadata(path).map(|_| Stamp {
            dev: None,
            ino: 0,
            ctime: None,
        })
    }

    fn flag(&self, path: &Path) -> Flag {
        casefold_flag(path)
    }

    fn id(&self, path: &Path) -> std::io::Result<FileId> {
        file_id(path)
    }
}

/// What an answer is remembered under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Key {
    /// A directory whose flag is reported: it cannot change without the inode changing its ctime,
    /// and a directory made again has another inode or ctime.
    Directory(u64, u64, i64, i64),
    /// A volume that reports no flag, where the answer is a property of the volume.
    Volume(u64),
}

/// What a [`VolumeCase`] remembers. A `Keeps` or `Folds` answer only, never `Unknown`.
#[derive(Default)]
pub(super) struct Cache(Mutex<HashMap<Key, bool>>);

impl Cache {
    fn get(&self, key: Key) -> Option<bool> {
        self.0.lock().ok()?.get(&key).copied()
    }

    fn put(&self, key: Key, folds: bool) {
        if let Ok(mut held) = self.0.lock() {
            held.insert(key, folds);
        }
    }
}

/// The [`DirectoryCase`] of the filesystem under `root`.
pub(super) struct VolumeCase<D> {
    root: PathBuf,
    disk: D,
    cache: Arc<Cache>,
}

impl<D: Disk> VolumeCase<D> {
    pub(super) fn new(root: &Path, disk: D, cache: Arc<Cache>) -> Self {
        Self {
            root: root.to_path_buf(),
            disk,
            cache,
        }
    }

    /// The directory a key names: `""` is the root, a full key is as it says, any other is below
    /// the root.
    fn resolve(&self, directory: &str) -> Option<PathBuf> {
        match directory {
            "" => Some(self.root.clone()),
            full if bravebot_core::trust::is_absolute_key(full) => {
                host_path(full).map(Path::to_path_buf)
            }
            below => Some(self.root.join(below)),
        }
    }

    /// `None` where the filesystem could not be asked.
    fn ask(&self, directory: &str) -> Option<bool> {
        let wanted = self.resolve(directory)?;
        // A root that is not there cannot be asked about, and nothing inside it is.
        self.disk.stamp(&self.root).ok()?;
        let mut at = wanted.as_path();
        let stamp = loop {
            match self.disk.stamp(at) {
                Ok(stamp) => break stamp,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => at = at.parent()?,
                Err(_) => return None,
            }
        };
        let by_directory = stamp
            .dev
            .zip(stamp.ctime)
            .map(|(dev, (sec, nsec))| Key::Directory(dev, stamp.ino, sec, nsec));
        // A host that reports no volume id has no volume to hold an answer under.
        let by_volume = stamp.dev.map(Key::Volume);
        if let Some(known) = by_directory
            .and_then(|key| self.cache.get(key))
            .or_else(|| by_volume.and_then(|key| self.cache.get(key)))
        {
            return Some(known);
        }
        match self.disk.flag(at) {
            Flag::Unreadable => None,
            flag @ (Flag::Set | Flag::Clear) => {
                let folds = flag == Flag::Set;
                if let Some(key) = by_directory {
                    self.cache.put(key, folds);
                }
                Some(folds)
            }
            Flag::Unreported => {
                let id = |path: &Path| self.disk.id(path);
                // An unknown volume is not the root's volume.
                let same_volume = self
                    .disk
                    .stamp(&self.root)
                    .is_ok_and(|r| r.dev.is_some() && r.dev == stamp.dev);
                let folds = match same_volume && self.disk.flag(&self.root) == Flag::Unreported {
                    // No extra probes: the volume's answer was asked of the root.
                    true => folds_case_by(&self.root, &id, &|_| None),
                    false => lookup_by(at, &id).map(|(folds, _)| folds),
                }?;
                if let Some(key) = by_volume {
                    self.cache.put(key, folds);
                }
                Some(folds)
            }
        }
    }
}

impl<D: Disk> DirectoryCase for VolumeCase<D> {
    fn folding_in(&self, directory: &str) -> CaseFolding {
        CaseFolding::from_answer(self.ask(directory))
    }

    /// The disk and the root decide every answer; the cache only remembers them.
    fn identity(&self) -> Option<String> {
        Some(format!(
            "{}:{}",
            std::any::type_name::<D>(),
            self.root.display()
        ))
    }
}

/// What the filesystem says a path is: the volume it is on and which file it names there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FileId {
    pub(super) volume: u64,
    pub(super) file: String,
}

#[cfg(unix)]
pub(super) fn file_id(path: &Path) -> std::io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path)?;
    Ok(FileId {
        volume: meta.dev(),
        file: meta.ino().to_string(),
    })
}

#[cfg(windows)]
pub(super) fn file_id(path: &Path) -> std::io::Result<FileId> {
    // A canonical path spells a file as the volume stores it, so two spellings of one file
    // canonicalise alike and two files never do.
    Ok(FileId {
        volume: 0,
        file: std::fs::canonicalize(path)?.to_string_lossy().into_owned(),
    })
}

#[cfg(not(any(unix, windows)))]
pub(super) fn file_id(_path: &Path) -> std::io::Result<FileId> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// `name` with the case of every letter reversed.
pub(super) fn swapped_case(name: &str) -> String {
    name.chars()
        .flat_map(|c| -> Vec<char> {
            if c.is_lowercase() {
                c.to_uppercase().collect()
            } else if c.is_uppercase() {
                c.to_lowercase().collect()
            } else {
                vec![c]
            }
        })
        .collect()
}

/// The casefold flag of the directory `directory`, which decides the names looked up inside it.
#[cfg(target_os = "linux")]
fn casefold_flag(directory: &Path) -> Flag {
    /// `FS_CASEFOLD_FL`, which `rustix::fs::IFlags` has no name for.
    const FS_CASEFOLD_FL: u32 = 0x4000_0000;
    use rustix::fs::{Mode, OFlags};
    let Ok(held) = rustix::fs::open(
        directory,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return Flag::Unreadable;
    };
    match rustix::fs::ioctl_getflags(&held) {
        Ok(flags) if flags.bits() & FS_CASEFOLD_FL != 0 => Flag::Set,
        Ok(_) => Flag::Clear,
        Err(_) => Flag::Unreported,
    }
}

/// Only Linux keeps the flag per directory in a way a process can read.
#[cfg(not(target_os = "linux"))]
fn casefold_flag(directory: &Path) -> Flag {
    match std::fs::read_dir(directory) {
        Ok(_) => Flag::Unreported,
        Err(_) => Flag::Unreadable,
    }
}

/// Whether the names looked up inside `root` fold case, from `flag`, the casefold flag of a
/// directory, and `id`, which the name of `root` or of the nearest directory above it with a letter
/// in its name is looked up through in the other case.
///
/// A set flag on `root` is the answer. Where it is clear, a name that folds in a directory with the
/// flag set is the folding of that directory, which `root` is not part of, so the answer is no.
/// Otherwise the lookup of the name is the answer, which is how a volume that folds as a whole
/// (APFS, NTFS, FAT) says so whether or not it reports a flag.
///
/// `None` where nothing could be asked or the filesystem gave no answer: an error, a name with no
/// letter anywhere on the path, or a directory that is a mount point, whose name lives on the
/// volume above it and so says nothing about the volume `root` is on. A caller reads that as
/// "does not fold" and does not remember it.
pub(super) fn folds_case_by(
    root: &Path,
    id: &dyn Fn(&Path) -> std::io::Result<FileId>,
    flag: &dyn Fn(&Path) -> Option<bool>,
) -> Option<bool> {
    let own = flag(root);
    if own == Some(true) {
        return Some(true);
    }
    let (answer, looked_up_in) = lookup_by(root, id)?;
    if own == Some(false) && answer && flag(looked_up_in) == Some(true) {
        return Some(false);
    }
    Some(answer)
}

/// Ask `id` whether the name of `root`, or of the nearest directory above it with a letter in its
/// name, is also the file named by the same name in the other case, and the directory the name was
/// looked up in.
///
/// `None` for the reasons [`folds_case_by`] gives.
fn lookup_by<'a>(
    root: &'a Path,
    id: &dyn Fn(&Path) -> std::io::Result<FileId>,
) -> Option<(bool, &'a Path)> {
    let volume = id(root).ok()?.volume;
    let mut dir = root;
    while let Some(parent) = dir.parent() {
        let here = id(dir).ok()?;
        if here.volume != volume || id(parent).ok()?.volume != volume {
            return None;
        }
        if let Some(name) = dir.file_name().and_then(|name| name.to_str()) {
            let flipped = swapped_case(name);
            if flipped != name {
                // A miss is the volume saying they are two names; another file under the other
                // spelling is the volume saying the same. Only the same file is one name.
                return match id(&parent.join(flipped)) {
                    Ok(other) => Some((other == here, parent)),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some((false, parent)),
                    Err(_) => None,
                };
            }
        }
        dir = parent;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const ROOT: &str = "/home/me/Workspace";

    /// A directory of the stand-in filesystem.
    #[derive(Clone, Copy)]
    struct Entry {
        dev: u64,
        ino: u64,
        ctime: Option<(i64, i64)>,
        flag: Flag,
    }

    fn entry(ino: u64, flag: Flag) -> Entry {
        Entry {
            dev: 1,
            ino,
            ctime: Some((100, 0)),
            flag,
        }
    }

    /// Directories that exist, and how many flags were read. Where `volume_folds` is set a name is
    /// found under either spelling, as a volume that folds as a whole does.
    struct Fake {
        dirs: Mutex<HashMap<PathBuf, Entry>>,
        volume_folds: bool,
        /// Whether a stamp carries a volume id, which a host such as Windows does not give.
        volume_id: bool,
        flags_read: AtomicUsize,
    }

    impl Fake {
        fn layout(root: Entry, children: &[(&str, Entry)]) -> Arc<Self> {
            Self::layout_on(false, root, children)
        }

        /// The ancestors of `ROOT` on volume 1, then the root and the children as given.
        fn layout_on(volume_folds: bool, root: Entry, children: &[(&str, Entry)]) -> Arc<Self> {
            Self::build(volume_folds, true, root, children)
        }

        fn build(
            volume_folds: bool,
            volume_id: bool,
            root: Entry,
            children: &[(&str, Entry)],
        ) -> Arc<Self> {
            let mut dirs = HashMap::new();
            for (path, ino) in [("/", 1), ("/home", 2), ("/home/me", 3)] {
                dirs.insert(PathBuf::from(path), entry(ino, Flag::Clear));
            }
            dirs.insert(PathBuf::from(ROOT), root);
            for (name, child) in children {
                dirs.insert(PathBuf::from(format!("{ROOT}/{name}")), *child);
            }
            Arc::new(Self {
                dirs: Mutex::new(dirs),
                volume_folds,
                volume_id,
                flags_read: AtomicUsize::new(0),
            })
        }

        fn find(&self, path: &Path) -> Option<Entry> {
            let dirs = self.dirs.lock().ok()?;
            let spelled = path.to_string_lossy().into_owned();
            dirs.iter()
                .find(|(held, _)| {
                    let held = held.to_string_lossy();
                    held == spelled
                        || (self.volume_folds && held.to_lowercase() == spelled.to_lowercase())
                })
                .map(|(_, entry)| *entry)
        }

        fn replace(&self, name: &str, entry: Entry) {
            if let Ok(mut dirs) = self.dirs.lock() {
                dirs.insert(PathBuf::from(format!("{ROOT}/{name}")), entry);
            }
        }

        fn reads(&self) -> usize {
            self.flags_read.load(Ordering::SeqCst)
        }
    }

    impl Disk for Arc<Fake> {
        fn stamp(&self, path: &Path) -> std::io::Result<Stamp> {
            self.find(path)
                .map(|e| Stamp {
                    dev: self.volume_id.then_some(e.dev),
                    ino: e.ino,
                    ctime: e.ctime,
                })
                .ok_or_else(|| std::io::ErrorKind::NotFound.into())
        }

        fn flag(&self, path: &Path) -> Flag {
            self.flags_read.fetch_add(1, Ordering::SeqCst);
            self.find(path).map_or(Flag::Unreadable, |e| e.flag)
        }

        fn id(&self, path: &Path) -> std::io::Result<FileId> {
            self.find(path)
                .map(|e| FileId {
                    volume: e.dev,
                    file: e.ino.to_string(),
                })
                .ok_or_else(|| std::io::ErrorKind::NotFound.into())
        }
    }

    fn asked(fake: &Arc<Fake>) -> VolumeCase<Arc<Fake>> {
        VolumeCase::new(Path::new(ROOT), Arc::clone(fake), Arc::default())
    }

    /// An ordinary root holding a directory with the flag: the child folds and the root keeps.
    /// Rejects the root's answer for every directory.
    #[test]
    fn an_ordinary_root_with_a_folding_child_answers_per_directory() {
        let fake = Fake::layout(entry(10, Flag::Clear), &[("Child", entry(11, Flag::Set))]);
        let case = asked(&fake);
        assert_eq!(case.folding_in(""), CaseFolding::Keeps);
        assert_eq!(case.folding_in("Child"), CaseFolding::Folds);
        assert_eq!(
            case.folding_in("Child"),
            CaseFolding::Folds,
            "from the cache"
        );
        assert_eq!(case.folding_in(""), CaseFolding::Keeps, "from the cache");
    }

    /// A map made for a root equals another made for the same root, which a map rebuilt from a
    /// saved record is compared to, and differs from one for another root. Rejects an equality by
    /// the shared `Arc` alone (the first assertion fails) and one that is always true (the second).
    #[test]
    fn trust_stores_for_one_root_are_equal_and_for_another_root_are_not() {
        let one = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        assert_eq!(trust_store(one.path()), trust_store(one.path()));
        assert_ne!(trust_store(one.path()), trust_store(other.path()));
        assert_eq!(volume_case(one.path()), volume_case(one.path()));
        assert_ne!(volume_case(one.path()), volume_case(other.path()));
    }

    /// A root with the flag holding a directory without it. Rejects the root's answer for every
    /// directory, from the other side.
    #[test]
    fn a_folding_root_with_a_keeping_child_answers_per_directory() {
        let fake = Fake::layout(entry(10, Flag::Set), &[("Child", entry(11, Flag::Clear))]);
        let case = asked(&fake);
        assert_eq!(case.folding_in(""), CaseFolding::Folds);
        assert_eq!(case.folding_in("Child"), CaseFolding::Keeps);
    }

    /// A directory that does not exist takes the answer of its nearest existing ancestor.
    #[test]
    fn a_missing_directory_takes_the_answer_of_its_nearest_existing_ancestor() {
        let fake = Fake::layout(entry(10, Flag::Clear), &[("Child", entry(11, Flag::Set))]);
        let case = asked(&fake);
        assert_eq!(case.folding_in("Child/New/Deeper"), CaseFolding::Folds);
        assert_eq!(case.folding_in("Other/New"), CaseFolding::Keeps);
    }

    /// A directory that cannot be opened is not known, and a root that is not there asks nothing.
    #[test]
    fn an_unreadable_directory_is_unknown() {
        let locked = entry(11, Flag::Unreadable);
        let fake = Fake::layout(entry(10, Flag::Clear), &[("Locked", locked)]);
        let case = asked(&fake);
        assert_eq!(case.folding_in("Locked"), CaseFolding::Unknown);
        assert_eq!(case.folding_in(""), CaseFolding::Keeps);
        let gone = VolumeCase::new(Path::new("/nowhere"), Arc::clone(&fake), Arc::default());
        assert_eq!(gone.folding_in(""), CaseFolding::Unknown);
    }

    /// A directory made again has another inode or ctime, so it is asked again. Rejects a cache
    /// keyed by the root or by the path alone.
    #[test]
    fn a_recreated_directory_is_asked_again() {
        let fake = Fake::layout(entry(10, Flag::Clear), &[("Child", entry(11, Flag::Set))]);
        let case = asked(&fake);
        assert_eq!(case.folding_in("Child"), CaseFolding::Folds);
        let before = fake.reads();
        assert_eq!(case.folding_in("Child"), CaseFolding::Folds);
        assert_eq!(
            fake.reads(),
            before,
            "an unchanged directory is not asked again"
        );

        fake.replace("Child", entry(12, Flag::Clear));
        assert_eq!(case.folding_in("Child"), CaseFolding::Keeps);

        let mut touched = entry(12, Flag::Set);
        touched.ctime = Some((200, 5));
        fake.replace("Child", touched);
        assert_eq!(case.folding_in("Child"), CaseFolding::Folds, "a new ctime");
    }

    /// A failed probe is not remembered, and a directory with no ctime is not remembered either.
    #[test]
    fn unknown_is_not_cached_and_no_ctime_means_no_entry() {
        let locked = entry(11, Flag::Unreadable);
        let fake = Fake::layout(entry(10, Flag::Clear), &[("Child", locked)]);
        let case = asked(&fake);
        assert_eq!(case.folding_in("Child"), CaseFolding::Unknown);
        fake.replace("Child", entry(11, Flag::Set));
        assert_eq!(case.folding_in("Child"), CaseFolding::Folds);

        let mut bare = entry(13, Flag::Set);
        bare.ctime = None;
        fake.replace("Bare", bare);
        assert_eq!(case.folding_in("Bare"), CaseFolding::Folds);
        let before = fake.reads();
        assert_eq!(case.folding_in("Bare"), CaseFolding::Folds);
        assert!(fake.reads() > before, "stored without a ctime");
    }

    /// Where no flag is reported on the same volume as the root, the volume's answer is the answer
    /// for every directory.
    #[test]
    fn an_unreported_flag_on_the_roots_volume_takes_the_volume_answer() {
        for folds in [true, false] {
            let child = entry(11, Flag::Unreported);
            let fake = Fake::layout_on(folds, entry(10, Flag::Unreported), &[("Child", child)]);
            let case = asked(&fake);
            let expected = CaseFolding::from(folds);
            assert_eq!(case.folding_in(""), expected);
            assert_eq!(case.folding_in("Child"), expected);
            assert_eq!(case.folding_in("Child/Missing"), expected);
        }
    }

    /// A host that reports no volume id and no flag shares one cache between roots. Each root keeps
    /// its own answer, so a root that keeps case is not read as one that folds because another asked
    /// first. Rejects an entry held under one shared volume key.
    #[test]
    fn a_host_with_no_volume_id_answers_each_root_for_itself() {
        let child = entry(11, Flag::Unreported);
        let folding = Fake::build(
            true,
            false,
            entry(10, Flag::Unreported),
            &[("Child", child)],
        );
        let keeping = Fake::build(
            false,
            false,
            entry(10, Flag::Unreported),
            &[("Child", child)],
        );
        let shared = Arc::<Cache>::default();
        let one = VolumeCase::new(Path::new(ROOT), folding, Arc::clone(&shared));
        let other = VolumeCase::new(Path::new(ROOT), keeping, shared);
        assert_eq!(one.folding_in(""), CaseFolding::Folds);
        assert_eq!(other.folding_in(""), CaseFolding::Keeps);
        assert_eq!(one.folding_in("Child"), CaseFolding::Folds);
        assert_eq!(other.folding_in("Child"), CaseFolding::Keeps);
    }

    /// A directory on another volume than the root, with no flag, is not told by the root's name.
    #[test]
    fn an_unreported_directory_on_another_volume_is_unknown() {
        let mut mount = entry(11, Flag::Unreported);
        mount.dev = 2;
        let fake = Fake::layout_on(true, entry(10, Flag::Unreported), &[("Mount", mount)]);
        let case = asked(&fake);
        assert_eq!(case.folding_in(""), CaseFolding::Folds);
        assert_eq!(case.folding_in("Mount"), CaseFolding::Unknown);
    }
}
