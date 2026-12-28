//! The walk's one open on POSIX: `openat` with `O_NOFOLLOW`, relative to the directory above.

use rustix::fs::{self as fd_fs, AtFlags, Mode, OFlags};
use std::fs::File;
use std::io;
use std::path::Path;

/// A POSIX name is read as it is written, so none spells one file and opens another.
pub fn misleads(_name: &str, _root: bool) -> bool {
    false
}

/// The directory a walk starts from, and the rest of `root` to descend by name.
///
/// Each component is opened without following links, except a symlink that is part of the
/// system temporary directory. macOS keeps that directory behind `/var` -> `/private/var`, and
/// a no-follow open of the link answers `ENOTDIR`, so a checkout there cannot be opened
/// otherwise. A link in the directory a person named is not part of that prefix, and stays
/// refused.
pub fn volume(root: &Path) -> io::Result<(File, &Path)> {
    volume_in(root, &followed_prefix())
}

/// [`volume`] with the directory whose symlink components may be followed.
///
/// The tests pass a made-up temporary directory, because building `/var` -> `/private/var`
/// needs a privilege this process does not have.
pub fn volume_in<'a>(root: &'a Path, prefix: &Path) -> io::Result<(File, &'a Path)> {
    let rest = root
        .strip_prefix("/")
        .map_err(|_| crate::invalid("Project root must be absolute"))?;
    if rest.as_os_str().is_empty() || rest.components().any(|part| part.as_os_str() == "..") {
        return Ok((File::open("/")?, rest));
    }
    let mut directory = File::open("/")?;
    let mut opened = Path::new("/").to_path_buf();
    let mut remaining = rest;
    while let Some((name, after)) = split_first(remaining) {
        if after.as_os_str().is_empty() {
            break;
        }
        opened.push(name);
        directory = open_ancestor(&directory, name, &opened, prefix)?;
        remaining = after;
    }
    Ok((directory, remaining))
}

/// The directory whose own symlink components may be followed: the system temporary directory.
fn followed_prefix() -> std::path::PathBuf {
    std::env::temp_dir()
}

fn split_first(path: &Path) -> Option<(&str, &Path)> {
    let name = path.components().next()?.as_os_str().to_str()?;
    let mut after = path.strip_prefix(name).unwrap_or(path);
    if let Ok(stripped) = after.strip_prefix("/") {
        after = stripped;
    }
    Some((name, after))
}

/// Open one ancestor. A symlink is followed only when it is part of [`followed_prefix`].
fn open_ancestor(parent: &File, name: &str, opened: &Path, prefix: &Path) -> io::Result<File> {
    match open(parent, name, OFlags::RDONLY | OFlags::DIRECTORY) {
        Ok(directory) => Ok(directory),
        Err(error) if not_a_directory(&error) && prefix.starts_with(opened) => {
            open_followed(parent, name)
        }
        Err(error) => Err(error),
    }
}

/// `O_NOFOLLOW` on a symlink to a directory answers `ENOTDIR` on macOS and on Linux.
fn not_a_directory(error: &io::Error) -> bool {
    error.raw_os_error() == Some(rustix::io::Errno::NOTDIR.raw_os_error())
}

fn open_followed(parent: &File, name: &str) -> io::Result<File> {
    fd_fs::openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map(File::from)
    .map_err(Into::into)
}

fn open(parent: &File, part: &str, flags: OFlags) -> io::Result<File> {
    // OwnedFd transfers ownership to File without raw descriptor handling.
    fd_fs::openat(
        parent,
        part,
        flags | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::RUSR | Mode::WUSR,
    )
    .map(File::from)
    .map_err(Into::into)
}

pub fn directory_at(parent: &File, part: &str, create: bool) -> io::Result<File> {
    if create {
        match fd_fs::mkdirat(parent, part, Mode::RWXU) {
            Ok(()) | Err(rustix::io::Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
    }
    open(parent, part, OFlags::RDONLY | OFlags::DIRECTORY)
}

pub fn open_at(parent: &File, part: &str) -> io::Result<File> {
    open(parent, part, OFlags::RDONLY)
}

/// A new private file, never one already there: `O_EXCL` refuses an existing file or link.
pub fn create_new_at(parent: &File, part: &str) -> io::Result<File> {
    open(parent, part, OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL)
}

pub fn rename_at(parent: &File, _file: &File, from: &str, to: &str) -> io::Result<()> {
    fd_fs::renameat(parent, from, parent, to).map_err(Into::into)
}

pub fn remove_at(parent: &File, _file: &File, name: &str) {
    let _ = fd_fs::unlinkat(parent, name, AtFlags::empty());
}
