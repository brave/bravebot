//! Replacing a file under the state directory through a temporary file beside it.
//!
//! The temporary file is created exclusively (`O_CREAT | O_EXCL`) under a name with a component a
//! stage cannot compute, so a link planted at a guessable name is not written through and the
//! file it leads to is not truncated (STATE-1). `bravebot-agent` has the same helper for its own
//! writers. This crate cannot call it: the layering table gives this crate no edge to the agent.

use std::io::Write as _;
use std::path::{Path, PathBuf};

/// How many names [`create_temporary_with`] tries before it gives up.
///
/// A name's random component is not one another process can compute, so a name that is taken was
/// planted on purpose and not a collision. Giving up after a few costs a stage that fills names
/// with links a failed write and nothing else.
const TEMPORARY_ATTEMPTS: usize = 16;

/// Write `text` over `target` through a temporary file beside it, so an interrupted write leaves
/// the file as it was and a reader never sees half of it.
///
/// The temporary file is readable only by this user. `permissions`, where given, are set on it
/// before the rename, so the file keeps the permissions of the one it replaces. The temporary file
/// is removed when any step fails.
pub(crate) fn replace(
    target: &Path,
    text: &str,
    permissions: Option<std::fs::Permissions>,
) -> std::io::Result<()> {
    let (temporary, mut file) = create_temporary(target)?;
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| {
            // Closed before the rename, which Windows refuses while a handle is open on either name.
            drop(file);
            match permissions {
                Some(permissions) => std::fs::set_permissions(&temporary, permissions),
                None => Ok(()),
            }
        })
        .and_then(|()| std::fs::rename(&temporary, target));
    if written.is_err() {
        std::fs::remove_file(&temporary).ok();
    }
    written
}

/// Create a file beside `target` that no other process had made, and return its name with the file
/// open for writing.
fn create_temporary(target: &Path) -> std::io::Result<(PathBuf, std::fs::File)> {
    create_temporary_with(target, exclusively)
}

/// [`create_temporary`] with the way the file is opened chosen by the caller.
///
/// `open` refuses a name that is taken with `AlreadyExists`, and a taken name is replaced by another
/// up to [`TEMPORARY_ATTEMPTS`] times before the error is returned.
fn create_temporary_with(
    target: &Path,
    open: impl Fn(&Path) -> std::io::Result<std::fs::File>,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    let mut last = None;
    for _ in 0..TEMPORARY_ATTEMPTS {
        let name = temporary_name(target);
        match open(&name) {
            Ok(file) => return Ok((name, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => last = Some(err),
            Err(err) => return Err(err),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::from(std::io::ErrorKind::AlreadyExists)))
}

/// `.`, the name of `target`, a component from [`unpredictable`] and `.tmp`, in the directory of
/// `target`: the name of the next temporary file.
fn temporary_name(target: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(target.file_name().unwrap_or_default());
    name.push(format!(".{:032x}.tmp", unpredictable()));
    target.with_file_name(name)
}

/// Create `path` readable only by this user, refusing a name that is taken, a link included.
fn exclusively(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)
}

/// A 128-bit value for a file name, as two 64-bit hashes.
///
/// Each half is a SipHash output under the keys of a new `RandomState`, which the standard library
/// takes from the operating system once per thread and steps on each call, over a counter, the
/// clock and the process number. It is not a cryptographic random number generator and is not
/// claimed to hold against a process that reads this one's memory. It needs no dependency, and two
/// calls in one process differ.
fn unpredictable() -> u128 {
    use std::hash::{BuildHasher as _, Hasher as _};
    static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let half = |half: u64| {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u64(half);
        hasher.write_u64(call);
        hasher.write_u128(nanos);
        hasher.write_u32(std::process::id());
        u128::from(hasher.finish())
    };
    (half(0) << 64) | half(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// STATE-1: a temporary file is created exclusively. A link standing at the name, whether it
    /// leads to a file or to nothing, makes the creation fail and the file it leads to is not
    /// opened. A creation that followed it would truncate the first and make the second.
    ///
    /// Rejects: `create(true).truncate(true)` in place of `create_new(true)`.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_temporary_file_is_not_created_through_a_link_standing_at_its_name() {
        let scratch = crate::testutil::scratch_dir("config-replace-exclusive");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("scratch");
        let victim = scratch.join("victim");
        std::fs::write(&victim, "keep").expect("victim");
        let to_a_file = scratch.join("to-a-file");
        let to_nothing = scratch.join("to-nothing");
        std::os::unix::fs::symlink(&victim, &to_a_file).expect("link");
        std::os::unix::fs::symlink(scratch.join("absent"), &to_nothing).expect("link");

        for planted in [&to_a_file, &to_nothing] {
            let refused = exclusively(planted).expect_err("a taken name was opened");
            assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
        }

        assert_eq!(std::fs::read_to_string(&victim).expect("read"), "keep");
        assert!(!scratch.join("absent").exists(), "a link was followed");
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// STATE-1: a name that is taken makes the write try another, and a stage that takes every name
    /// it is offered costs a failed write with `AlreadyExists` after `TEMPORARY_ATTEMPTS` tries.
    ///
    /// Rejects: a writer that tries one name, and one that tries without a bound.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_taken_temporary_name_is_replaced_by_another_up_to_a_bound() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let scratch = crate::testutil::scratch_dir("config-replace-retry");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("scratch");
        let target = scratch.join("file");
        let taken_once = AtomicUsize::new(0);
        let taken_always = AtomicUsize::new(0);

        let (name, _) = create_temporary_with(&target, |path| {
            if taken_once.fetch_add(1, Ordering::Relaxed) == 0 {
                return Err(std::io::ErrorKind::AlreadyExists.into());
            }
            exclusively(path)
        })
        .expect("a second name was not tried");
        assert_eq!(taken_once.load(Ordering::Relaxed), 2);
        assert!(name.exists());

        let refused = create_temporary_with(&target, |_| {
            taken_always.fetch_add(1, Ordering::Relaxed);
            Err(std::io::ErrorKind::AlreadyExists.into())
        })
        .expect_err("every name was taken");
        assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(taken_always.load(Ordering::Relaxed), TEMPORARY_ATTEMPTS);
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// STATE-1: no name of a temporary file is made from the process number and a count, which
    /// another process can compute. Many names for one file are all distinct, each is `.tmp` after
    /// 32 hexadecimal digits, and none is the old name made from the process number.
    ///
    /// Rejects: a component made from the process number, a counter, the clock or a fixed name,
    /// each padded to 32 digits, which the format alone passes. Read as two 64-bit halves, such a
    /// component has a half that is zero, constant or a few steps from the same half of the one
    /// before it, and a random component has none of those but with a probability of about 2^-28.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_temporary_name_is_not_derived_from_the_process_number() {
        let target = Path::new("/state/file");
        let pid = std::process::id().to_string();
        let mut seen = std::collections::HashSet::new();
        let mut halves: Vec<(u64, u64)> = Vec::new();
        for _ in 0..64 {
            let name = temporary_name(target);
            assert_eq!(name.parent(), target.parent());
            let name = name
                .file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned();
            let component = name
                .strip_prefix(".file.")
                .and_then(|rest| rest.strip_suffix(".tmp"))
                .unwrap_or_else(|| panic!("{name} is not .file.<component>.tmp"));
            assert_eq!(component.len(), 32, "{name}");
            assert!(
                component.bytes().all(|byte| byte.is_ascii_hexdigit()),
                "{name} is not 32 hexadecimal digits"
            );
            assert_ne!(component, pid, "{name} is made from the process number");
            assert!(seen.insert(name.clone()), "{name} was made twice");
            let (first, second) = component.split_at(16);
            halves.push((
                u64::from_str_radix(first, 16).expect("hexadecimal"),
                u64::from_str_radix(second, 16).expect("hexadecimal"),
            ));
        }
        for pair in halves[..8].windows(2) {
            let (first, second) = (pair[0], pair[1]);
            assert!(
                first.0.abs_diff(second.0) > 1 << 32,
                "two names in a row share their first half or step it: {first:x?} {second:x?}"
            );
            assert!(
                first.1.abs_diff(second.1) > 1 << 32,
                "two names in a row share their second half or step it: {first:x?} {second:x?}"
            );
        }
    }

    /// A failed rename removes the temporary file and leaves the file that was there.
    ///
    /// Rejects: a writer that leaves its temporary behind when the rename fails.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_failed_replacement_leaves_no_temporary_beside_the_file() {
        let scratch = crate::testutil::scratch_dir("config-replace-failed");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(scratch.join("target")).expect("a directory at the target");

        replace(&scratch.join("target"), "text", None).expect_err("a directory is not replaced");

        let left: Vec<_> = std::fs::read_dir(&scratch)
            .expect("a listing")
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        assert_eq!(left, [std::ffi::OsString::from("target")]);
        std::fs::remove_dir_all(&scratch).ok();
    }
}
