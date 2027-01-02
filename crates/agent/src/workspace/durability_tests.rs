//! Crash durability of a staged write (WRITE-10, EDIT-1): where the bytes and the rename are
//! synced, what a crash at each point leaves, and what a failure at each point removes.

use super::*;
use std::io::Write as _;

/// Make the next staged write on this thread stop at `point` as `stop` says, and forget the points
/// reached so far.
fn arm(point: &'static str, stop: Stop) {
    PERSISTENCE.with(|state| {
        *state.borrow_mut() = Persistence {
            reached: Vec::new(),
            stop: Some((point, stop)),
        };
    });
}

/// Forget the points reached so far and stop nowhere.
fn disarm() {
    PERSISTENCE.with(|state| *state.borrow_mut() = Persistence::default());
}

/// The persistence points the staged writes on this thread have reached since `arm` or `disarm`.
fn reached() -> Vec<&'static str> {
    PERSISTENCE.with(|state| state.borrow().reached.clone())
}

/// The names in `directory`, sorted.
fn names_in(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn put(path: &Path, in_place: bool, body: &'static [u8]) -> std::io::Result<()> {
    // The tests that write in place give the file a second name beside it, so two are known.
    put_staged(path, in_place.then_some(2), None, |file| {
        file.write_all(body)
    })
}

fn root() -> (tempfile::TempDir, PathBuf) {
    let base = tempfile::tempdir().unwrap();
    let root = base.path().canonicalize().unwrap();
    (base, root)
}

/// A replacement syncs the stage before it is renamed and, where the platform gives a directory
/// to sync, the directory after, for an existing destination and for a new one. A write that
/// syncs after the rename, or never, leaves the name on bytes that are not on the disk.
#[test]
fn a_replacement_syncs_the_file_before_the_rename_and_the_directory_after() {
    let (_base, root) = root();
    std::fs::write(root.join("old.txt"), "the original\n").unwrap();
    for name in ["old.txt", "fresh.txt"] {
        disarm();
        put(&root.join(name), false, b"the replacement\n").unwrap();
        let expected: &[&str] = if cfg!(unix) {
            &["file-sync", "rename", "directory-sync"]
        } else {
            &["file-sync", "rename"]
        };
        assert_eq!(reached(), expected, "{name}");
        assert_eq!(
            std::fs::read_to_string(root.join(name)).unwrap(),
            "the replacement\n"
        );
    }
    assert_eq!(names_in(&root), ["fresh.txt", "old.txt"]);
}

/// A crash or a failure at each persistence point of a replacement leaves the destination as the
/// complete old file, or no file where there was none, until the rename has happened, and the
/// complete new file after it. A crash leaves the stage under its own name, which is the known
/// cost; a failure removes it. A directory that cannot be synced after the rename does not fail
/// the write, since the new file is already whole under its name.
#[test]
fn a_crash_at_each_persistence_point_leaves_the_complete_old_file_or_the_complete_new_one() {
    // (point, stop, the write answers Ok, the new bytes landed, a stage is left)
    let mut cases = vec![
        ("file-sync", Stop::Crash, false, false, true),
        ("rename", Stop::Crash, false, false, true),
        ("file-sync", Stop::Fail, false, false, false),
        ("rename", Stop::Fail, false, false, false),
    ];
    if cfg!(unix) {
        cases.push(("directory-sync", Stop::Crash, true, true, false));
        cases.push(("directory-sync", Stop::Fail, true, true, false));
    }
    for (point, stop, answered, landed, stage_left) in cases {
        for existing in [true, false] {
            let (_base, root) = root();
            if existing {
                std::fs::write(root.join("f.txt"), "the original\n").unwrap();
            }
            arm(point, stop);

            let result = put(&root.join("f.txt"), false, b"the replacement\n");

            let label = format!("{point} existing={existing}");
            assert_eq!(result.is_ok(), answered, "{label}: {result:?}");
            let held = std::fs::read_to_string(root.join("f.txt")).ok();
            let expected = match (landed, existing) {
                (true, _) => Some("the replacement\n".to_string()),
                (false, true) => Some("the original\n".to_string()),
                (false, false) => None,
            };
            assert_eq!(held, expected, "{label}: a partial file is at the name");
            let others = names_in(&root).len() - usize::from(held.is_some());
            assert_eq!(others, usize::from(stage_left), "{label}");
        }
    }
}

/// The copy into a file written in place, which keeps every hard link of it holding the bytes,
/// syncs the file once it is whole. A copy that fails part way leaves the part it wrote under
/// every name of the file, which a replacement cannot, and a sync that fails fails the write with
/// the new bytes under every name. Both leave no stage. This is the limit WRITE-10 states for
/// that path: it is not complete-old-or-new.
#[cfg(unix)]
#[test]
fn a_file_written_in_place_syncs_after_the_copy_and_a_partial_copy_is_seen_through_every_name() {
    use std::os::unix::fs::MetadataExt;
    let cases = [
        (None, true, "the replacement\n"),
        (Some("in-place-copy"), false, "the "),
        (Some("in-place-sync"), false, "the replacement\n"),
    ];
    for (stop_at, answered, held) in cases {
        let (_base, root) = root();
        std::fs::write(root.join("a.txt"), "the original\n").unwrap();
        std::fs::hard_link(root.join("a.txt"), root.join("b.txt")).unwrap();
        match stop_at {
            Some(point) => arm(point, Stop::Fail),
            None => disarm(),
        }

        let result = put(&root.join("a.txt"), true, b"the replacement\n");

        let label = format!("{stop_at:?}: {result:?}");
        assert_eq!(result.is_ok(), answered, "{label}");
        for name in ["a.txt", "b.txt"] {
            let bytes = std::fs::read_to_string(root.join(name)).unwrap();
            assert_eq!(bytes, held, "{label}: {name}");
        }
        assert_eq!(
            std::fs::metadata(root.join("a.txt")).unwrap().ino(),
            std::fs::metadata(root.join("b.txt")).unwrap().ino(),
            "{label}: the file was replaced and not written in place"
        );
        assert_eq!(names_in(&root), ["a.txt", "b.txt"], "{label}");
        if stop_at.is_none() {
            assert_eq!(reached(), ["in-place-copy", "in-place-sync"]);
        }
    }
}

/// A body that fails before it is complete never reaches a persistence point, so a file written
/// in place keeps the old bytes under every name and nothing is synced. A write that began the
/// copy before the body was whole would pass through "in-place-copy".
#[cfg(unix)]
#[test]
fn a_body_that_fails_before_it_is_whole_reaches_no_persistence_point() {
    let (_base, root) = root();
    std::fs::write(root.join("a.txt"), "the original\n").unwrap();
    std::fs::hard_link(root.join("a.txt"), root.join("b.txt")).unwrap();
    disarm();

    let result = put_staged(&root.join("a.txt"), Some(2), None, |file| {
        file.write_all(b"PARTIAL")?;
        Err(std::io::Error::other("the body stopped"))
    });

    assert!(result.is_err());
    assert!(reached().is_empty(), "{:?}", reached());
    for name in ["a.txt", "b.txt"] {
        assert_eq!(
            std::fs::read_to_string(root.join(name)).unwrap(),
            "the original\n"
        );
    }
    assert_eq!(names_in(&root), ["a.txt", "b.txt"]);
}

/// An approved edit of a file reached through a symbolic link is made durable as a replacement
/// is: the stage beside the file the link leads to is synced and renamed over it, the link stays
/// a link, and a crash before the rename leaves the file with the bytes it had and the link
/// intact. A failure at the rename removes the stage.
#[cfg(unix)]
#[test]
fn an_approved_edit_through_a_link_is_synced_and_a_crash_before_the_rename_keeps_the_file() {
    use bravebot_core::{CapabilitySet, RecordingSink, ReleasePlan, Routing, TrustStore};
    for stop in [None, Some(Stop::Crash), Some(Stop::Fail)] {
        let (_base, root) = root();
        std::fs::create_dir_all(root.join("real")).unwrap();
        std::fs::write(root.join("real/notes.txt"), "the original\n").unwrap();
        std::os::unix::fs::symlink("real/notes.txt", root.join("notes.txt")).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "write");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .unwrap()
        .with_trust({
            let mut trust = TrustStore::new(workspace.root());
            trust.trust("notes.txt");
            trust
        });
        policy.issue_grant("file_write", "path", "notes.txt".to_string());
        let read_at = policy.file_authority().stamp_of("notes.txt");
        match stop {
            Some(stop) => arm("rename", stop),
            None => disarm(),
        }

        let result = workspace.write_endorsed_if_unchanged(
            &mut policy,
            &Labelled::new("notes.txt".to_string(), Label::untrusted_public()),
            &Labelled::new("the edited text\n".to_string(), Label::untrusted_public()),
            "the original\n",
            read_at,
        );

        let label = format!("{}", stop.is_some());
        let landed = stop.is_none();
        assert_eq!(result.is_ok(), landed, "{label}: {result:?}");
        let expected = if landed {
            "the edited text\n"
        } else {
            "the original\n"
        };
        assert_eq!(
            std::fs::read_to_string(root.join("real/notes.txt")).unwrap(),
            expected,
            "{label}"
        );
        assert!(
            std::fs::symlink_metadata(root.join("notes.txt"))
                .unwrap()
                .is_symlink(),
            "{label}: the link was replaced"
        );
        let stages = names_in(&root.join("real")).len() - 1;
        assert_eq!(
            stages,
            usize::from(matches!(stop, Some(Stop::Crash))),
            "{label}"
        );
        if landed {
            assert_eq!(reached(), ["file-sync", "rename", "directory-sync"]);
        }
    }
}
