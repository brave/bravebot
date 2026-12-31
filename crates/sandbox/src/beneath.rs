//! Opening a file beneath a directory held open, following no link on the way to it or at its
//! name.
//!
//! A path checked by name and then opened by name can be redirected between the two. A program that
//! replaces a directory already checked with a link makes the kernel follow the link when a later
//! call resolves the name again. Here each name is opened relative to the descriptor of the
//! directory before it: each directory with `O_DIRECTORY | O_NOFOLLOW` and the last name with
//! `O_NOFOLLOW | O_NONBLOCK`. The kind, size and mode come from `fstat` of the descriptor the walk
//! ended on, so the file checked is the file read. On Linux one `openat2` call with
//! `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS` does the same work, and the walk is used where the
//! kernel has no `openat2`. On a platform other than Unix each name is checked by path and the file
//! is opened by path, so a link swapped in between the two is followed (CHECKOUT-23, Known costs
//! "The open race is closed on Unix alone").

use std::ffi::OsStr;
use std::path::{Component, Path};

/// Why a path beneath a root was not opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The path holds something other than plain names (`..`, `.`, a root or a prefix), or it holds
    /// no name at all.
    NotNormal,
    /// Something on the way, or the last name, is not there, or something other than a directory
    /// and other than a link stands where a directory is needed.
    Missing,
    /// A link stands on the way or at the last name.
    Linked,
    /// The open or the `fstat` failed for another reason, such as a permission or a socket at the
    /// last name.
    Unreadable(std::io::ErrorKind),
}

/// The names of `relative`, refused unless every component is a plain name and there is one.
fn plain_names(relative: &Path) -> Result<Vec<&OsStr>, Refused> {
    let mut names = Vec::new();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(Refused::NotNormal);
        };
        names.push(name);
    }
    match names.is_empty() {
        true => Err(Refused::NotNormal),
        false => Ok(names),
    }
}

/// How each directory on the way is opened: as a directory, and never through a link.
#[cfg(unix)]
const DIRECTORY: rustix::fs::OFlags = rustix::fs::OFlags::RDONLY
    .union(rustix::fs::OFlags::DIRECTORY)
    .union(rustix::fs::OFlags::NOFOLLOW)
    .union(rustix::fs::OFlags::CLOEXEC);

/// How the last name is opened: never through a link, and without waiting for a writer when a
/// pipe stands there.
#[cfg(unix)]
const LAST: rustix::fs::OFlags = rustix::fs::OFlags::RDONLY
    .union(rustix::fs::OFlags::NOFOLLOW)
    .union(rustix::fs::OFlags::NONBLOCK)
    .union(rustix::fs::OFlags::CLOEXEC);

/// Open `relative` beneath `root`, following no link on the way or at the end, and answer the file
/// and its `fstat`.
///
/// `root` is a directory the caller has already judged, so a link in `root` itself is followed,
/// as opening it by name always did. Only the part beneath it is held to no links.
pub fn open(root: &Path, relative: &Path) -> Result<(std::fs::File, std::fs::Metadata), Refused> {
    #[cfg(unix)]
    {
        plain_names(relative)?;
        let held = hold(root).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => Refused::Missing,
            kind => Refused::Unreadable(kind),
        })?;
        open_in(&held, relative)
    }
    #[cfg(not(unix))]
    {
        by_name(root, relative)
    }
}

/// Whether the plain file whose `fstat` is `found` has a name besides the one it was opened by,
/// which is a hard link: the kernel gives such a name no mark a walk could refuse, so a caller that
/// must not read a file another name reaches asks this of the metadata of the descriptor it opened.
///
/// It reads the link count and nothing of the file's bytes. A directory's count is not a count of
/// names, so a caller asks it of a file only. Where the platform's standard library gives no link
/// count (not Unix) it answers `false`, so a hard link is read there (CHECKOUT-14, CHECKOUT-23,
/// Known costs "The open race is closed on Unix alone").
pub fn has_other_names(found: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        found.nlink() > 1
    }
    #[cfg(not(unix))]
    {
        let _ = found;
        false
    }
}

/// Refuse, from the metadata of a file already opened, a write in place that would change a file
/// with more names than the caller found: the kernel gives such a name no mark a walk could refuse,
/// and a name the caller did not find may be outside every directory the session may write, so the
/// truncation and the bytes would change a file the session was never given (TRUST-10, Known
/// costs). `known_names` is how many names of the file the caller found, the one written included,
/// and is 1 where it found none other. Nothing has been written when it answers `Err`.
///
/// Where the platform gives no link count (not Unix) it answers `Ok`, as [`has_other_names`] does.
pub fn refuse_a_shared_file(found: &std::fs::Metadata, known_names: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if found.nlink() > known_names.max(1) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the file has another name that was not found and may be outside the working \
                 directory, so it was not written in place and nothing was written",
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = (found, known_names);
    Ok(())
}

/// Open `root` as the directory a walk starts from. A link in `root` itself is followed.
#[cfg(unix)]
pub fn hold(root: &Path) -> std::io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::{Mode, OFlags};
    Ok(rustix::fs::open(
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?)
}

/// [`open`] beneath the directory open as `held`.
#[cfg(unix)]
pub fn open_in(
    held: &rustix::fd::OwnedFd,
    relative: &Path,
) -> Result<(std::fs::File, std::fs::Metadata), Refused> {
    #[cfg(target_os = "linux")]
    if let Some(answer) = resolve_beneath(held, &plain_names(relative)?) {
        return answer;
    }
    walk_with(held, relative, &mut |_| {})
}

/// `openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS`, which refuses a link anywhere on the way
/// or at the end in one call. `None` where the kernel has no `openat2` (before Linux 5.6) or a
/// filter in front of it refuses the call, and the walk is used instead.
#[cfg(target_os = "linux")]
fn resolve_beneath(
    held: &rustix::fd::OwnedFd,
    names: &[&OsStr],
) -> Option<Result<(std::fs::File, std::fs::Metadata), Refused>> {
    use rustix::fs::{Mode, ResolveFlags};
    use rustix::io::Errno;
    let path: std::path::PathBuf = names.iter().collect();
    match rustix::fs::openat2(
        held,
        &path,
        LAST,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
    ) {
        Ok(opened) => Some(described(opened)),
        // ENOSYS: no `openat2`. EPERM: a seccomp filter that does not know the call. EAGAIN: the
        // kernel saw a rename it could not rule out, which the walk does not need to.
        Err(Errno::NOSYS | Errno::PERM | Errno::AGAIN) => None,
        // `RESOLVE_NO_SYMLINKS` refuses a link in any place as a loop, and `RESOLVE_BENEATH`
        // refuses a way out of `held` as a cross-device move. A component that is not a directory
        // and not a link fails as not a directory.
        Err(Errno::LOOP | Errno::XDEV) => Some(Err(Refused::Linked)),
        Err(Errno::NOENT | Errno::NOTDIR) => Some(Err(Refused::Missing)),
        Err(error) => Some(Err(Refused::Unreadable(std::io::Error::from(error).kind()))),
    }
}

/// [`open_in`] one name at a time, calling `before_open` with the path of each name beneath
/// `held` after the directory it is in was opened and before the name is opened.
///
/// Production passes a function that does nothing. A test passes one that changes the entry, as a
/// program writing in the directory could. Public for the agent's swap tests; callers open with
/// [`open`] or [`open_in`].
#[cfg(unix)]
#[doc(hidden)]
pub fn walk_with(
    held: &rustix::fd::OwnedFd,
    relative: &Path,
    before_open: &mut dyn FnMut(&Path),
) -> Result<(std::fs::File, std::fs::Metadata), Refused> {
    use rustix::fs::Mode;
    let names = plain_names(relative)?;
    let Some((last, directories)) = names.split_last() else {
        return Err(Refused::NotNormal);
    };
    let mut at = std::path::PathBuf::new();
    let parent = descend(held, directories, &mut at, before_open, &mut refusal)?;
    let parent = parent.as_ref().unwrap_or(held);
    at.push(last);
    before_open(&at);
    let opened = rustix::fs::openat(parent, *last, LAST, Mode::empty())
        .map_err(|error| refusal(parent, last, error))?;
    described(opened)
}

/// Open each of `names` in turn as a directory beneath `held`, following no link, and answer the
/// last one opened, or `None` where there are no names and `held` is the directory.
///
/// `at` is extended by each name and passed to `before_open` before the name is opened. `failed`
/// turns a refused open into the caller's error, given the directory it was opened in and the
/// name.
#[cfg(unix)]
fn descend<E>(
    held: &rustix::fd::OwnedFd,
    names: &[&OsStr],
    at: &mut std::path::PathBuf,
    before_open: &mut dyn FnMut(&Path),
    failed: &mut dyn FnMut(&rustix::fd::OwnedFd, &OsStr, rustix::io::Errno) -> E,
) -> Result<Option<rustix::fd::OwnedFd>, E> {
    let mut opened: Option<rustix::fd::OwnedFd> = None;
    for name in names {
        at.push(name);
        before_open(at);
        let parent = opened.as_ref().unwrap_or(held);
        let next = rustix::fs::openat(parent, *name, DIRECTORY, rustix::fs::Mode::empty())
            .map_err(|error| failed(parent, name, error))?;
        opened = Some(next);
    }
    Ok(opened)
}

/// What the refused open of `name` in `parent` says about the path.
#[cfg(unix)]
fn refusal(parent: &rustix::fd::OwnedFd, name: &OsStr, error: rustix::io::Errno) -> Refused {
    use rustix::fs::{AtFlags, FileType};
    use rustix::io::Errno;
    match error {
        // `O_NOFOLLOW` refuses a link as a loop, and FreeBSD's as too many links.
        Errno::LOOP | Errno::MLINK => Refused::Linked,
        // `O_DIRECTORY` refuses what is not a directory, and some systems refuse a link that way
        // under `O_NOFOLLOW`. The name is looked at without following it to tell the two apart;
        // nothing was opened either way.
        Errno::NOTDIR => match rustix::fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(found) if FileType::from_raw_mode(found.st_mode) == FileType::Symlink => {
                Refused::Linked
            }
            _ => Refused::Missing,
        },
        Errno::NOENT => Refused::Missing,
        error => Refused::Unreadable(std::io::Error::from(error).kind()),
    }
}

/// The file open as `opened` and its `fstat`.
#[cfg(unix)]
fn described(opened: rustix::fd::OwnedFd) -> Result<(std::fs::File, std::fs::Metadata), Refused> {
    let file = std::fs::File::from(opened);
    let found = file
        .metadata()
        .map_err(|error| Refused::Unreadable(error.kind()))?;
    Ok((file, found))
}

/// Open `directory` for work relative to it, refusing a link at every component, from `/` for an
/// absolute path and from the working directory otherwise. `..` is refused, and `.`, a root and a
/// prefix are passed over.
#[cfg(unix)]
pub fn directory(directory: &Path) -> std::io::Result<rustix::fd::OwnedFd> {
    let start = rustix::fs::open(
        if directory.is_absolute() { "/" } else { "." },
        DIRECTORY,
        rustix::fs::Mode::empty(),
    )?;
    let mut names = Vec::new();
    for part in directory.components() {
        match part {
            Component::Normal(name) => names.push(name),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
            Component::ParentDir => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "a directory to write in is named without `..`",
                ));
            }
        }
    }
    let opened = descend(
        &start,
        &names,
        &mut std::path::PathBuf::new(),
        &mut |_| {},
        &mut |_, _, error| std::io::Error::from(error),
    )?;
    Ok(opened.unwrap_or(start))
}

/// The regular file at `resolved`, a path a resolve answered with every link on it followed, and
/// its `fstat`.
///
/// On Unix no component is followed where it is a link, so a directory on the way, or the file,
/// replaced by a link since the resolve is refused rather than read through. The last name is
/// opened without waiting for a writer, and a directory is refused as a read of one is, with
/// `EISDIR`, and anything else that is not a regular file is refused too. Elsewhere the file is
/// opened by path, and such a link is followed (TRUST-10, Known costs).
pub fn open_file(resolved: &Path) -> std::io::Result<(std::fs::File, std::fs::Metadata)> {
    #[cfg(unix)]
    {
        let (Some(parent), Some(name)) = (resolved.parent(), resolved.file_name()) else {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        };
        let held = directory(parent)?;
        let file = std::fs::File::from(rustix::fs::openat(
            &held,
            name,
            LAST,
            rustix::fs::Mode::empty(),
        )?);
        let found = file.metadata()?;
        if found.is_dir() {
            return Err(rustix::io::Errno::ISDIR.into());
        }
        if !found.is_file() {
            return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
        }
        Ok((file, found))
    }
    #[cfg(not(unix))]
    {
        let file = std::fs::File::open(resolved)?;
        let found = file.metadata()?;
        Ok((file, found))
    }
}

/// Write `contents` to `path`, a path a resolve answered with every link on it followed, creating
/// the file where nothing is there and replacing what a file there held.
///
/// On Unix the directory holding it is opened with no link at any component, and the file is
/// opened beneath that descriptor without following a link at its name, so a directory on the way
/// or the file replaced by a link since the resolve is refused rather than written through. A file
/// that is there keeps its mode, and a new one is made as `std::fs::write` makes one. A file with
/// more than `known_names` hard links is refused before it is truncated, since the write would
/// change the bytes under every name it has, one of which may be outside the working directory
/// ([`refuse_a_shared_file`], from the link count of the file opened). `known_names` is how many
/// names of the file the caller found in directories the session may write, each of which then
/// holds the new bytes (TRUST-4, WRITE-10), or 1.
/// Elsewhere the file is written by path, and such a link is followed (TRUST-10, Known costs).
pub fn write_file(path: &Path, contents: &[u8], known_names: u64) -> std::io::Result<()> {
    write_file_made_as(path, contents, known_names, None)
}

/// [`write_file`], giving a file this call creates the permission bits of `mode`. A file that is
/// already there keeps its own, and no set-id or sticky bit is taken from `mode`. Ignored off
/// Unix.
pub fn write_file_made_as(
    path: &Path,
    contents: &[u8],
    known_names: u64,
    mode: Option<u32>,
) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags};
        use std::io::Write as _;
        use std::os::unix::fs::PermissionsExt as _;
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        };
        let held = directory(parent)?;
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let mode = mode.map(|mode| mode & 0o777);
        // Created owner-only, so the file is never more open to others than `mode` says.
        let made = mode.and_then(|mode| {
            let owner = Mode::RUSR | Mode::WUSR;
            let opened = rustix::fs::openat(&held, name, flags | OFlags::EXCL, owner);
            Some((mode, opened.ok()?))
        });
        let mut file = match made {
            Some((mode, opened)) => {
                let file = std::fs::File::from(opened);
                file.set_permissions(std::fs::Permissions::from_mode(mode))?;
                file
            }
            None => std::fs::File::from(rustix::fs::openat(
                &held,
                name,
                flags,
                Mode::from_raw_mode(0o666),
            )?),
        };
        let found = file.metadata()?;
        if !found.is_file() {
            return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
        }
        refuse_a_shared_file(&found, known_names)?;
        file.set_len(0)?;
        file.write_all(contents)
    }
    #[cfg(not(unix))]
    {
        let _ = (known_names, mode);
        std::fs::write(path, contents)
    }
}

/// Remove the name `path`, a path a resolve answered for the directory holding it with every link
/// followed. A link at the name is removed and not what it points at.
///
/// On Unix the directory holding it is opened with no link at any component and the name is
/// unlinked beneath that descriptor, so a directory on the way replaced by a link since the resolve
/// is refused rather than removed through. Elsewhere the name is removed by path, and such a link
/// is followed (TRUST-10, Known costs).
pub fn remove_file(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        };
        let held = directory(parent)?;
        Ok(rustix::fs::unlinkat(
            &held,
            name,
            rustix::fs::AtFlags::empty(),
        )?)
    }
    #[cfg(not(unix))]
    {
        std::fs::remove_file(path)
    }
}

/// Remove the directory at `path` where it is empty, reached as [`remove_file`] reaches a name.
pub fn remove_empty_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        };
        let held = directory(parent)?;
        Ok(rustix::fs::unlinkat(
            &held,
            name,
            rustix::fs::AtFlags::REMOVEDIR,
        )?)
    }
    #[cfg(not(unix))]
    {
        std::fs::remove_dir(path)
    }
}

/// What a directory entry is, read from the entry and never from what a link there points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Directory,
    Link,
    /// A pipe, a socket, a device, or an entry whose kind could not be read.
    Other,
}

/// Whether a [`Listed`] is held on a descriptor, so a directory replaced by a link after it was
/// listed is refused. Where it is `false` every directory is read by path and such a link is
/// followed (LIST-6), and a caller that reports a listing says so.
pub const ANCHORED: bool = cfg!(unix);

/// A directory open for listing.
///
/// On Unix its names are read from a descriptor held on it, and a directory beneath it is opened
/// relative to that descriptor without following a link, so a directory replaced by a link after
/// it was listed as a directory is refused rather than listed. Elsewhere the directory is read by
/// path, and such a link is followed (TRUST-10, Known costs).
pub struct Listed {
    #[cfg(unix)]
    held: rustix::fd::OwnedFd,
    #[cfg(not(unix))]
    path: std::path::PathBuf,
}

impl Listed {
    /// `root`, a directory a resolve answered with every link on it followed, opened with no link
    /// at any component, so a directory on the way replaced by a link since the resolve is refused.
    pub fn root(root: &Path) -> std::io::Result<Self> {
        #[cfg(unix)]
        {
            Ok(Self {
                held: directory(root)?,
            })
        }
        #[cfg(not(unix))]
        {
            Ok(Self {
                path: root.to_path_buf(),
            })
        }
    }

    /// The directory `relative` beneath `root`, opened one name at a time from a descriptor held on
    /// `root` with no link followed, so a directory on the way replaced by a link after it was
    /// listed is refused. `root` is a directory the caller has already judged, and a link in it is
    /// followed, as [`open`] follows one. An empty `relative` is `root` itself.
    pub fn beneath(root: &Path, relative: &Path) -> std::io::Result<Self> {
        #[cfg(unix)]
        let mut listed = Self { held: hold(root)? };
        #[cfg(not(unix))]
        let mut listed = Self {
            path: root.to_path_buf(),
        };
        for component in relative.components() {
            let Component::Normal(name) = component else {
                return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
            };
            listed = listed.child(name)?;
        }
        Ok(listed)
    }

    /// The names in this directory other than `.` and `..`, each with its kind. An entry that
    /// cannot be read is an error, so a listing that is returned is the whole directory.
    pub fn entries(&self) -> std::io::Result<Vec<(std::ffi::OsString, Kind)>> {
        self.list(None).map(|found| found.unwrap_or_default())
    }

    /// [`Listed::entries`], stopped as soon as the directory is found to hold more than `limit`
    /// names, which is `Ok(None)`. Nothing past the first `limit + 1` names is read or held, so a
    /// directory filled by a program cannot take unbounded time or memory.
    pub fn entries_up_to(
        &self,
        limit: usize,
    ) -> std::io::Result<Option<Vec<(std::ffi::OsString, Kind)>>> {
        self.list(Some(limit))
    }

    /// The listing both [`Listed::entries`] and [`Listed::entries_up_to`] make: `None` where there
    /// is a limit and the directory holds more names than it.
    fn list(
        &self,
        limit: Option<usize>,
    ) -> std::io::Result<Option<Vec<(std::ffi::OsString, Kind)>>> {
        #[cfg(unix)]
        {
            use rustix::fs::{AtFlags, FileType};
            use std::os::unix::ffi::OsStrExt as _;
            let kind = |found: FileType| match found {
                FileType::RegularFile => Kind::File,
                FileType::Directory => Kind::Directory,
                FileType::Symlink => Kind::Link,
                _ => Kind::Other,
            };
            let mut found = Vec::new();
            for entry in rustix::fs::Dir::read_from(&self.held)? {
                let entry = entry?;
                let name = entry.file_name().to_bytes();
                if matches!(name, b"." | b"..") {
                    continue;
                }
                if limit.is_some_and(|limit| found.len() >= limit) {
                    return Ok(None);
                }
                let name = OsStr::from_bytes(name);
                // A file system that does not give an entry's kind in the listing has it read from
                // the entry, without following it.
                let listed = match entry.file_type() {
                    FileType::Unknown => {
                        rustix::fs::statat(&self.held, name, AtFlags::SYMLINK_NOFOLLOW)
                            .map_or(Kind::Other, |stat| {
                                kind(FileType::from_raw_mode(stat.st_mode))
                            })
                    }
                    listed => kind(listed),
                };
                found.push((name.to_os_string(), listed));
            }
            Ok(Some(found))
        }
        #[cfg(not(unix))]
        {
            let mut found = Vec::new();
            for entry in std::fs::read_dir(&self.path)? {
                let entry = entry?;
                if limit.is_some_and(|limit| found.len() >= limit) {
                    return Ok(None);
                }
                let listed = entry.file_type()?;
                let kind = if listed.is_symlink() {
                    Kind::Link
                } else if listed.is_dir() {
                    Kind::Directory
                } else if listed.is_file() {
                    Kind::File
                } else {
                    Kind::Other
                };
                found.push((entry.file_name(), kind));
            }
            Ok(Some(found))
        }
    }

    /// The `stat` of `name` in this directory, read from the entry without following a link there.
    /// A name that is not exactly one plain name is refused before anything is read.
    #[cfg(unix)]
    pub fn stat(&self, name: &OsStr) -> std::io::Result<rustix::fs::Stat> {
        one_name(name)?;
        Ok(rustix::fs::statat(
            &self.held,
            name,
            rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
        )?)
    }

    /// The directory `name` in this one, refused where a link or anything other than a directory
    /// is there, and where `name` is not exactly one plain name.
    pub fn child(&self, name: &OsStr) -> std::io::Result<Self> {
        one_name(name)?;
        #[cfg(unix)]
        {
            Ok(Self {
                held: rustix::fs::openat(&self.held, name, DIRECTORY, rustix::fs::Mode::empty())?,
            })
        }
        #[cfg(not(unix))]
        {
            let path = self.path.join(name);
            if !std::fs::symlink_metadata(&path)?.is_dir() {
                return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
            }
            Ok(Self { path })
        }
    }
}

/// Refuses `name` unless it is exactly one plain name: not empty, not `.` or `..`, not absolute,
/// and with no separator, so a [`Listed`] opens or reads nothing outside its directory.
fn one_name(name: &OsStr) -> std::io::Result<()> {
    let mut components = Path::new(name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(only)), None) if only == name => Ok(()),
        _ => Err(std::io::Error::from(std::io::ErrorKind::InvalidInput)),
    }
}

/// [`open`] where no descriptor can be held: each name is checked by path without following it,
/// and the file is then opened by path, so a link swapped in after the check is followed.
#[cfg(not(unix))]
fn by_name(root: &Path, relative: &Path) -> Result<(std::fs::File, std::fs::Metadata), Refused> {
    let mut at = root.to_path_buf();
    for name in plain_names(relative)? {
        at.push(name);
        let found = std::fs::symlink_metadata(&at).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => Refused::Missing,
            kind => Refused::Unreadable(kind),
        })?;
        if found.file_type().is_symlink() {
            return Err(Refused::Linked);
        }
    }
    let file = std::fs::File::open(&at).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => Refused::Missing,
        kind => Refused::Unreadable(kind),
    })?;
    let found = file
        .metadata()
        .map_err(|error| Refused::Unreadable(error.kind()))?;
    Ok((file, found))
}

#[cfg(all(test, unix))]
mod tests {
    #![expect(clippy::expect_used, reason = "a test fails by panicking")]
    use super::*;
    use std::io::Read as _;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    /// A root holding `a/b/file.txt` ("inside") and, beside it, a directory holding `file.txt` and
    /// `b/file.txt` ("secret"), which nothing beneath the root may read.
    fn trees(name: &str) -> (PathBuf, PathBuf) {
        let root = crate::testutil::scratch_dir(&format!("beneath-{name}"));
        let elsewhere = crate::testutil::scratch_dir(&format!("beneath-{name}-elsewhere"));
        for directory in [&root, &elsewhere] {
            std::fs::remove_dir_all(directory).ok();
            std::fs::create_dir_all(directory).expect("scratch");
        }
        std::fs::create_dir_all(root.join("a/b")).expect("inside");
        std::fs::write(root.join("a/b/file.txt"), "inside").expect("inside");
        std::fs::create_dir_all(elsewhere.join("b")).expect("elsewhere");
        std::fs::write(elsewhere.join("file.txt"), "secret").expect("secret");
        std::fs::write(elsewhere.join("b/file.txt"), "secret").expect("secret");
        (root, elsewhere)
    }

    fn remove(trees: &(PathBuf, PathBuf)) {
        std::fs::remove_dir_all(&trees.0).ok();
        std::fs::remove_dir_all(&trees.1).ok();
    }

    /// The text of the file an open answered.
    fn text(
        opened: Result<(std::fs::File, std::fs::Metadata), Refused>,
    ) -> Result<String, Refused> {
        let (mut file, _) = opened?;
        let mut read = String::new();
        file.read_to_string(&mut read)
            .map_err(|error| Refused::Unreadable(error.kind()))?;
        Ok(read)
    }

    /// Put a link to `target` where `place` is, moving what was there aside.
    fn swap_for_link(place: &Path, target: &Path) {
        let mut aside = place.as_os_str().to_os_string();
        aside.push(".moved");
        std::fs::rename(place, aside).expect("moved aside");
        symlink(target, place).expect("link");
    }

    /// CHECKOUT-14. A mode from a saved record gives a file it creates its permission bits and no
    /// set-id or sticky bit, and is not applied to a file already there. Rejects a write that takes
    /// the mode unmasked, and one that sets it on an existing file.
    #[test]
    fn a_mode_gives_only_permission_bits_and_only_to_a_new_file() {
        use std::os::unix::fs::PermissionsExt as _;
        let made = trees("made-as");
        let file = made.0.join("made.sh");
        let mode = |path: &Path| std::fs::metadata(path).map(|found| found.permissions().mode());

        write_file_made_as(&file, b"first", 1, Some(0o7755)).expect("a new file");
        assert_eq!(mode(&file).expect("made") & 0o7777, 0o755);
        write_file_made_as(&file, b"second", 1, Some(0o600)).expect("an existing file");
        assert_eq!(mode(&file).expect("kept") & 0o7777, 0o755);
        remove(&made);
    }

    /// CHECKOUT-23. A directory on the way that is replaced with a link to a directory outside the
    /// root, after the directory it is in was opened, is not followed: the open is refused as a
    /// link, and nothing outside is read. A directory replaced after it was itself opened is read
    /// from the descriptor the walk holds. Rejects a walk that opens the path by name from the
    /// root, with `O_NOFOLLOW` on the last name alone, and one that opens a directory without
    /// `O_NOFOLLOW`: both read "secret".
    #[test]
    fn a_directory_swapped_for_a_link_after_its_parent_was_opened_is_not_followed() {
        for (place, target) in [("a", ""), ("a/b", "b")] {
            let made = trees("directory-swap");
            let (root, elsewhere) = &made;
            let held = hold(root).expect("root");
            let mut swapped = false;
            let answer = walk_with(&held, Path::new("a/b/file.txt"), &mut |next| {
                if next == Path::new(place) {
                    swap_for_link(&root.join(place), &elsewhere.join(target));
                    swapped = true;
                }
            });
            assert!(swapped, "the walk never came to {place}");
            assert_eq!(
                text(answer),
                Err(Refused::Linked),
                "{place} swapped for a link was followed"
            );
            remove(&made);
        }

        // `a` replaced once it is open: the walk goes on in the directory it opened.
        let made = trees("directory-swap-held");
        let (root, elsewhere) = &made;
        let held = hold(root).expect("root");
        let answer = walk_with(&held, Path::new("a/b/file.txt"), &mut |next| {
            if next == Path::new("a/b") {
                swap_for_link(&root.join("a"), elsewhere);
            }
        });
        assert_eq!(text(answer).as_deref(), Ok("inside"));
        remove(&made);
    }

    /// CHECKOUT-23. The last name, replaced with a link to a file outside after the directory it is
    /// in was opened, is refused as a link and not read through. Rejects an open of the last name
    /// without `O_NOFOLLOW`, which reads "secret".
    #[test]
    fn a_last_name_swapped_for_a_link_after_its_directory_was_opened_is_refused() {
        let made = trees("last-swap");
        let (root, elsewhere) = &made;
        let held = hold(root).expect("root");
        let mut swapped = false;
        let answer = walk_with(&held, Path::new("a/b/file.txt"), &mut |next| {
            if next == Path::new("a/b/file.txt") {
                swap_for_link(&root.join(next), &elsewhere.join("file.txt"));
                swapped = true;
            }
        });
        assert!(swapped, "the walk never came to the last name");
        assert_eq!(text(answer), Err(Refused::Linked));
        remove(&made);
    }

    /// CHECKOUT-23. A link that stands on the way or at the end before the open starts is refused
    /// wherever it stands, by the open a caller makes (`openat2` on Linux) and by the walk. Rejects
    /// an open that follows a link in any one place.
    #[test]
    fn a_link_in_place_before_the_open_is_refused_wherever_it_stands() {
        for (place, target) in [("a", ""), ("a/b", "b"), ("a/b/file.txt", "file.txt")] {
            let made = trees("link-in-place");
            let (root, elsewhere) = &made;
            swap_for_link(&root.join(place), &elsewhere.join(target));
            let relative = Path::new("a/b/file.txt");
            assert_eq!(
                text(open(root, relative)),
                Err(Refused::Linked),
                "a link at {place} was followed by the open"
            );
            let held = hold(root).expect("root");
            assert_eq!(
                text(walk_with(&held, relative, &mut |_| {})),
                Err(Refused::Linked),
                "a link at {place} was followed by the walk"
            );
            remove(&made);
        }
    }

    /// CHECKOUT-23. A name that is not there, and a file where a directory is needed, are missing
    /// and not links, so a caller tells them from a link as `walk_plain` did. Rejects a walk that
    /// takes every refusal of `O_DIRECTORY` for a link.
    #[test]
    fn a_name_that_is_not_there_or_a_file_on_the_way_is_missing() {
        let made = trees("missing");
        let (root, _) = &made;
        for relative in ["a/none.txt", "a/b/file.txt/under", "none/file.txt"] {
            assert_eq!(
                text(open(root, Path::new(relative))),
                Err(Refused::Missing),
                "{relative}"
            );
            let held = hold(root).expect("root");
            assert_eq!(
                text(walk_with(&held, Path::new(relative), &mut |_| {})),
                Err(Refused::Missing),
                "{relative}"
            );
        }
        assert_eq!(
            text(open(root, Path::new("a/b/file.txt"))).as_deref(),
            Ok("inside")
        );
        remove(&made);
    }

    /// CHECKOUT-23. A pipe at the last name is opened without waiting for a writer, and its
    /// `fstat` says it is not a file. Rejects an open without `O_NONBLOCK`, which waits for a
    /// writer that never comes; the wait is bounded so that one fails rather than hangs.
    #[test]
    fn a_pipe_at_the_last_name_is_opened_without_waiting_for_a_writer() {
        use std::os::unix::fs::FileTypeExt as _;
        let made = trees("pipe");
        let (root, _) = &made;
        let pipe = root.join("a/b/pipe");
        let status = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(status.is_ok_and(|status| status.success()), "mkfifo failed");
        let (send, receive) = std::sync::mpsc::channel();
        let from = root.clone();
        std::thread::spawn(move || {
            let answer = open(&from, Path::new("a/b/pipe"))
                .map(|(_, found)| (found.file_type().is_fifo(), found.is_file()));
            send.send(answer).ok();
        });
        let answer = receive.recv_timeout(std::time::Duration::from_secs(10));
        if answer.is_err() {
            // Let the waiting open finish before failing.
            std::fs::OpenOptions::new().write(true).open(&pipe).ok();
        }
        assert_eq!(
            answer.ok(),
            Some(Ok((true, false))),
            "the open waited for a writer on the pipe"
        );
        remove(&made);
    }

    /// CHECKOUT-23. A socket at the last name cannot be opened and is unreadable, not missing and
    /// not a link, as `open_seen` answered it.
    #[test]
    fn a_socket_at_the_last_name_is_unreadable() {
        let made = trees("socket");
        let (root, _) = &made;
        let _socket = crate::testutil::socket_standing_at(&root.join("a/b/socket"));
        let answer = open(root, Path::new("a/b/socket")).map(|(_, found)| found);
        assert!(
            matches!(&answer, Err(Refused::Unreadable(kind)) if *kind != std::io::ErrorKind::NotFound),
            "a socket was answered as {answer:?}"
        );
        remove(&made);
    }

    /// CHECKOUT-23. A path with `..`, `.`, a root or no name at all is refused before anything is
    /// opened, so it reaches nothing outside the root. Rejects a walk that opens `..` or an
    /// absolute name relative to the root's descriptor: `openat` ignores the descriptor for an
    /// absolute name, and `..` is a directory and not a link, so both read "secret".
    #[test]
    fn a_name_with_a_parent_or_a_root_component_is_refused_before_anything_is_opened() {
        let made = trees("not-normal");
        let (root, elsewhere) = &made;
        assert_eq!(
            root.parent(),
            elsewhere.parent(),
            "the trees are not side by side"
        );
        let beside = elsewhere.file_name().expect("a name").to_string_lossy();
        let absolute = elsewhere.join("file.txt");
        let refused = [
            format!("../{beside}/file.txt"),
            format!("a/../../{beside}/file.txt"),
            absolute.to_string_lossy().into_owned(),
            "./a/b/file.txt".to_owned(),
            String::new(),
        ];
        for relative in &refused {
            assert_eq!(
                text(open(root, Path::new(relative))),
                Err(Refused::NotNormal),
                "{relative}"
            );
            let held = hold(root).expect("root");
            let mut opened = 0;
            assert_eq!(
                text(walk_with(&held, Path::new(relative), &mut |_| opened += 1)),
                Err(Refused::NotNormal),
                "{relative}"
            );
            assert_eq!(opened, 0, "{relative} was walked");
        }
        remove(&made);
    }

    /// CHECKOUT-15. A listing names every entry with its kind and leaves out `.` and `..`, and a
    /// bounded listing returns the names where the directory holds no more than the limit and
    /// `None` where it holds more, without listing the rest. Rejects a bounded listing that
    /// returns a cut list as if it were the whole directory, and one that reads past the limit.
    #[test]
    fn a_bounded_listing_is_whole_or_says_the_directory_is_larger() {
        let made = trees("bounded-listing");
        let (root, _) = &made;
        for name in ["one", "two", "three"] {
            std::fs::write(root.join("a").join(name), "x").expect("file");
        }
        // `a` holds `b`, `one`, `two` and `three`.
        let listed = Listed::beneath(root, Path::new("a")).expect("a");
        let mut all = listed.entries().expect("entries");
        all.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            all.iter()
                .map(|(name, kind)| (name.to_string_lossy().into_owned(), *kind))
                .collect::<Vec<_>>(),
            [
                ("b".to_owned(), Kind::Directory),
                ("one".to_owned(), Kind::File),
                ("three".to_owned(), Kind::File),
                ("two".to_owned(), Kind::File),
            ]
        );
        for limit in [4, 5, 100] {
            let mut within = listed
                .entries_up_to(limit)
                .expect("a listing")
                .expect("within the limit");
            within.sort_by(|a, b| a.0.cmp(&b.0));
            assert_eq!(within, all, "limit {limit}");
        }
        for limit in [0, 1, 3] {
            assert!(
                listed.entries_up_to(limit).expect("a listing").is_none(),
                "a directory of four names was listed within {limit}"
            );
        }
        remove(&made);
    }

    /// PATH-003. A listing returns a name that is not UTF-8 and the name with its replacement
    /// character beside it as two names, byte for byte. Rejects a listing that renders names
    /// lossily, which merges the two.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_listing_keeps_a_name_that_is_not_utf8_apart_from_its_lossy_lookalike() {
        use std::os::unix::ffi::OsStrExt as _;
        let made = trees("listing-non-utf8");
        let (root, _) = &made;
        let raw = OsStr::from_bytes(b"tool-\xff");
        let lossy = OsStr::new("tool-\u{FFFD}");
        for name in [raw, lossy] {
            std::fs::write(root.join("a").join(name), "x").expect("file");
        }
        let listed = Listed::beneath(root, Path::new("a")).expect("a");
        for names in [
            listed.entries().expect("entries"),
            listed
                .entries_up_to(10)
                .expect("a listing")
                .expect("within the limit"),
        ] {
            let names: Vec<_> = names.into_iter().map(|(name, _)| name).collect();
            assert!(names.iter().any(|name| name == raw), "{names:?}");
            assert!(names.iter().any(|name| name == lossy), "{names:?}");
        }
        remove(&made);
    }

    /// A name given to a listed directory's `stat` or `child` that is not exactly one plain name is
    /// refused before anything is opened. Rejects a `child` that passes the name to `openat`
    /// unchecked, which opens `..`, `.`, `a/b` and an absolute directory outside the root.
    #[test]
    fn a_listed_directory_refuses_a_name_that_is_not_one_plain_name() {
        let made = trees("listed-names");
        let (root, elsewhere) = &made;
        let listed = Listed::root(root).expect("root");
        let absolute = elsewhere.to_string_lossy().into_owned();
        for name in ["..", "a/b", absolute.as_str(), "", ".", "a/"] {
            let name = OsStr::new(name);
            assert_eq!(
                listed.child(name).err().map(|error| error.kind()),
                Some(std::io::ErrorKind::InvalidInput),
                "child {name:?}"
            );
            assert_eq!(
                listed.stat(name).err().map(|error| error.kind()),
                Some(std::io::ErrorKind::InvalidInput),
                "stat {name:?}"
            );
        }
        assert!(listed.child(OsStr::new("a")).is_ok());
        assert!(listed.stat(OsStr::new("a")).is_ok());
        remove(&made);
    }

    /// TRUST-10. A write over a name whose file has more hard links than the caller found is
    /// refused before the file is truncated, so the name outside the root keeps its bytes. A file
    /// with exactly the names the caller found is written, and every name holds the new bytes. A
    /// file with one name, and a name with no file, are written. Rejects a write that truncates
    /// and writes whatever the link count (the outside name holds "new"), one that refuses on a
    /// count of 2 or more whatever the caller found (the found pair is refused), and one that
    /// refuses a count above `known_names` after the truncation (the outside name is empty).
    #[test]
    fn a_write_over_a_file_with_a_name_the_caller_did_not_find_is_refused() {
        let made = trees("write-shared");
        let (root, elsewhere) = &made;
        let inside = root.join("a/b/file.txt");
        let outside = elsewhere.join("file.txt");
        let other = root.join("a/b/other.txt");

        std::fs::remove_file(&inside).expect("unlink");
        std::fs::hard_link(&outside, &inside).expect("hard link to a file outside the root");
        let refused = write_file(&inside, b"new", 1).expect_err("a shared file is refused");
        assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(
            std::fs::read_to_string(&outside).as_deref().ok(),
            Some("secret")
        );
        assert_eq!(
            std::fs::read_to_string(&inside).as_deref().ok(),
            Some("secret")
        );

        // The caller found both names: both hold the new bytes.
        write_file(&inside, b"new", 2).expect("every name found");
        assert_eq!(
            std::fs::read_to_string(&outside).as_deref().ok(),
            Some("new")
        );
        assert_eq!(
            std::fs::read_to_string(&inside).as_deref().ok(),
            Some("new")
        );

        // One name: written. No file: made.
        std::fs::write(&other, "old").expect("other");
        write_file(&other, b"fresh", 1).expect("one name");
        assert_eq!(
            std::fs::read_to_string(&other).as_deref().ok(),
            Some("fresh")
        );
        std::fs::remove_file(&other).expect("unlink");
        write_file(&other, b"made", 1).expect("a new file");
        assert_eq!(
            std::fs::read_to_string(&other).as_deref().ok(),
            Some("made")
        );
        remove(&made);
    }
}
