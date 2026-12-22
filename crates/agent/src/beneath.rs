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
pub(crate) enum Refused {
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
#[cfg_attr(
    all(unix, not(test)),
    expect(
        dead_code,
        reason = "read_checkout_file opens through this in the next change; a carry holds the root once and calls open_in"
    )
)]
pub(crate) fn open(
    root: &Path,
    relative: &Path,
) -> Result<(std::fs::File, std::fs::Metadata), Refused> {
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

/// Open `root` as the directory a walk starts from. A link in `root` itself is followed.
#[cfg(unix)]
pub(crate) fn hold(root: &Path) -> std::io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::{Mode, OFlags};
    Ok(rustix::fs::open(
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?)
}

/// [`open`] beneath the directory open as `held`.
#[cfg(unix)]
pub(crate) fn open_in(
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
/// program writing in the directory could.
#[cfg(unix)]
pub(crate) fn walk_with(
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
pub(crate) fn directory(directory: &Path) -> std::io::Result<rustix::fd::OwnedFd> {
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
}
