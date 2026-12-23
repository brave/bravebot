//! Scratch directories, and the stream decisions a test makes, for tests.

#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::process::ConfinedChild;
use crate::process::{Stream, Streams};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::io::Read;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::os::unix::net::UnixListener;
use std::path::PathBuf;

/// For a test that cares only about how a confined process exited.
pub(crate) fn nothing_attached() -> Streams {
    Streams {
        stdin: Stream::Null,
        stdout: Stream::Null,
        stderr: Stream::Null,
    }
}

/// For a test that reads what a confined process printed.
///
/// Its stderr is this process's, so a diagnostic from a process that failed reaches the
/// test output instead of being read as part of what the test is asserting on.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn capturing_stdout() -> Streams {
    Streams {
        stdin: Stream::Null,
        stdout: Stream::Piped,
        stderr: Stream::Inherited,
    }
}

/// Everything a confined process wrote to its standard output, once it has exited.
///
/// Read lossily, since a variable a machine running this holds may be bytes that are not
/// text, and that is not something for a test about confinement to fail on.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn printed_by(child: &mut ConfinedChild) -> String {
    let mut printed = Vec::new();
    child
        .take_stdout()
        .expect("the stdout of a process started with a pipe for it")
        .read_to_end(&mut printed)
        .expect("the confined process's stdout is readable");
    assert!(
        child.wait().expect("should wait").success(),
        "the confined process failed, so what it printed says nothing"
    );
    String::from_utf8_lossy(&printed).into_owned()
}

/// The names of the variables a confined process running `env` reported, without the
/// values, so a failure prints what arrived and not what a machine running this holds.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn variable_names_received_by(child: &mut ConfinedChild) -> Vec<String> {
    printed_by(child)
        .lines()
        .map(|line| {
            line.split_once('=')
                .map_or(line, |(name, _)| name)
                .to_owned()
        })
        .collect()
}

/// The shared choice of where a test's scratch directories go. The search for programs leaves
/// the system temporary directory out (SANDBOX-30), so the root is outside it when the checkout
/// is inside it. The file says how it chooses and is included by the crates that need it.
#[path = "../test-support/scratch_root.rs"]
mod scratch_root;

/// An absolute path under the scratch root, which is the workspace `target/test-scratch/` unless
/// the checkout is under the system temporary directory (see `test-support/scratch_root.rs`).
///
/// Tests built these under [`std::env::temp_dir`] before. That directory is shared
/// between users and between processes with different privileges, so a fixed name
/// under it collides whenever two checkouts run the tests at once, and it is the
/// insecure-temporary-file pattern the security scan flags. `target/` is
/// per-checkout and already ignored by git.
///
/// Nothing is created here: callers make and remove the directory as they already did.
pub(crate) fn scratch_dir(name: &str) -> PathBuf {
    scratch_root::scratch_dir(name)
}

/// `path`, which exists, spelled relative to the directory the tests run in, which is the
/// crate's own. For a test that needs a relative `PATH` entry reaching a fixture.
pub(crate) fn relative_to_the_crate(path: &std::path::Path) -> PathBuf {
    scratch_root::relative_to_current_directory(path)
}

/// A new directory under the temporary directory holding `dirs`, with its links followed.
///
/// For a test that binds a unix socket: a socket path must fit in `sun_path` (104 bytes on
/// macOS, 108 on Linux), which a checkout's [`scratch_dir`] need not leave room for. The name is
/// this process's id, a clock reading and a count of the directories this process has made, and
/// the directory is created rather than reused, so no two tests share one.
#[cfg(unix)]
pub(crate) fn a_directory_for_sockets(dirs: &[&str]) -> PathBuf {
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.subsec_nanos())
        .unwrap_or_default();
    // nosemgrep: rust.lang.security.temp-dir.temp-dir
    let scratch = std::env::temp_dir().join(format!("bb{}-{stamp}-{made}", std::process::id()));
    std::fs::create_dir(&scratch).expect("the scratch directory is creatable");
    for dir in dirs {
        std::fs::create_dir_all(scratch.join(dir)).expect("the scratch directory is creatable");
    }
    scratch
        .canonicalize()
        .expect("the scratch directory is there")
}

/// A listening unix socket that stands at `place`.
///
/// A socket path must fit in `sun_path` (104 bytes on macOS), which a path under a deep checkout
/// need not. The socket is bound through a short symlink in the temporary directory that points at
/// the directory of `place`, so it is created at `place` itself, on whatever filesystem that is.
/// The symlink is removed once the socket is bound.
///
/// The temporary directory can itself be long, for example a session scratch directory under
/// `/private/var/folders`, and then no link in it is short enough. The link is then made in `/tmp`.
#[cfg(unix)]
pub(crate) fn socket_standing_at(place: &std::path::Path) -> std::os::unix::net::UnixListener {
    // nosemgrep: rust.lang.security.temp-dir.temp-dir
    let temporary = std::env::temp_dir();
    socket_standing_at_through(place, &[temporary, PathBuf::from("/tmp")])
}

/// [`socket_standing_at`] with the directories a link may be made in, tried in order. A directory
/// in which the link cannot be made, or in which the socket path is too long, is passed over.
#[cfg(unix)]
#[expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a test fails by panicking"
)]
fn socket_standing_at_through(
    place: &std::path::Path,
    link_dirs: &[PathBuf],
) -> std::os::unix::net::UnixListener {
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    for dir in link_dirs {
        let link = dir.join(format!("bb{}-{made}.link", std::process::id()));
        std::fs::remove_file(&link).ok();
        if std::os::unix::fs::symlink(place.parent().expect("a directory"), &link).is_err() {
            continue;
        }
        let bound = std::os::unix::net::UnixListener::bind(
            link.join(place.file_name().expect("a file name")),
        );
        std::fs::remove_file(&link).expect("link removed");
        if let Ok(listener) = bound {
            return listener;
        }
    }
    panic!("no directory of {link_dirs:?} gives a socket path that fits in sun_path");
}

/// A socket listening at `dir/s`, which can be asked whether a connection arrived without
/// waiting for one.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn listening_in(dir: &std::path::Path) -> (PathBuf, UnixListener) {
    let path = dir.join("s");
    let listener = UnixListener::bind(&path).expect("a socket to connect to");
    listener
        .set_nonblocking(true)
        .expect("the listener can be polled");
    (path, listener)
}

/// Whether a connection is waiting on `listener`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn arrived(listener: &UnixListener) -> bool {
    match listener.accept() {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => false,
        Err(error) => panic!("the listener failed: {error}"),
    }
}
