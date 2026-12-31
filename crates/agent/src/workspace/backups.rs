//! The in-memory journal of what a turn's writes replaced, which a rewind puts back.
//!
//! Path equality and byte counts only. The bytes a backup holds are carried and never read, and
//! the read that fills a backup stays in `Workspace::keep_backup`, between [`room_for`] and
//! [`insert`], so the journal is not locked while a file is read.
//!
//! A journal whose lock is poisoned is [`Unavailable`], and the caller records that as a gap in
//! the rewind. These functions never use `locked`, which would unwrap the poison and let a failed
//! journal look like an empty one.

use super::{Backup, Before, MAX_REWIND_BYTES};
use std::path::Path;
use std::sync::Mutex;

/// The journal's lock was poisoned, so nothing can be recorded in it or taken from it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Unavailable;

/// How many bytes a backup of `path` may hold, or `None` where the journal has one already, which
/// is the first preimage and is kept as it is.
pub(super) fn room_for(
    journal: &Mutex<Vec<Backup>>,
    path: &Path,
) -> Result<Option<usize>, Unavailable> {
    let backups = journal.lock().map_err(|_| Unavailable)?;
    if backups.iter().any(|backup| backup.path == path) {
        return Ok(None);
    }
    Ok(Some(MAX_REWIND_BYTES.saturating_sub(bytes_held(&backups))))
}

/// Record `backup` unless its path was recorded while it was read, in which case the first
/// preimage stays and this one is dropped. Another backup may have spent the room it was read
/// for, so bytes that no longer fit are not kept and the path is recorded as [`Before::NotKept`].
pub(super) fn insert(journal: &Mutex<Vec<Backup>>, mut backup: Backup) -> Result<(), Unavailable> {
    let mut backups = journal.lock().map_err(|_| Unavailable)?;
    if backups.iter().any(|held| held.path == backup.path) {
        return Ok(());
    }
    let room = MAX_REWIND_BYTES.saturating_sub(bytes_held(&backups));
    if matches!(&backup.was, Before::Bytes(bytes) if bytes.len() > room) {
        backup.was = Before::NotKept;
    }
    backups.push(backup);
    Ok(())
}

/// Everything recorded so far, leaving the journal empty for the next turn.
pub(super) fn drain(journal: &Mutex<Vec<Backup>>) -> Result<Vec<Backup>, Unavailable> {
    let mut backups = journal.lock().map_err(|_| Unavailable)?;
    Ok(std::mem::take(&mut *backups))
}

/// The bytes the backups taken so far hold, which is what the budget is spent on.
fn bytes_held(backups: &[Backup]) -> usize {
    backups
        .iter()
        .map(|backup| match &backup.was {
            Before::Bytes(bytes) => bytes.len(),
            Before::Nothing | Before::NotKept => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_core::label::Integrity;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn backup(path: &str, was: Before) -> Backup {
        Backup {
            mode: None,
            path: PathBuf::from(path),
            was,
            captured_trust: Integrity::Trusted,
            kept: false,
        }
    }

    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn poisoned() -> Mutex<Vec<Backup>> {
        let journal = Arc::new(Mutex::new(Vec::new()));
        let held = Arc::clone(&journal);
        assert!(
            std::thread::spawn(move || {
                let _guard = held.lock().unwrap();
                panic!("injected journal lock failure");
            })
            .join()
            .is_err()
        );
        Arc::into_inner(journal).unwrap()
    }

    /// A path already in the journal has no room asked for, and one that is not has the budget
    /// less what the journal holds.
    #[test]
    fn room_is_the_budget_less_what_is_held_and_none_for_a_recorded_path() {
        let journal = Mutex::new(vec![backup("/a", Before::Bytes(vec![0; 10]))]);

        assert_eq!(room_for(&journal, Path::new("/a")), Ok(None));
        assert_eq!(
            room_for(&journal, Path::new("/b")),
            Ok(Some(MAX_REWIND_BYTES - 10))
        );
    }

    /// Only the bytes a backup holds count against the budget, not a path that was absent or
    /// whose contents were not kept.
    #[test]
    fn a_backup_without_bytes_spends_no_room() {
        let journal = Mutex::new(vec![
            backup("/a", Before::Nothing),
            backup("/b", Before::NotKept),
        ]);

        assert_eq!(
            room_for(&journal, Path::new("/c")),
            Ok(Some(MAX_REWIND_BYTES))
        );
    }

    /// A second backup of a path is dropped, so the first preimage is the one a rewind restores.
    #[test]
    fn inserting_a_recorded_path_keeps_the_first_preimage() {
        let journal = Mutex::new(Vec::new());

        insert(&journal, backup("/a", Before::Bytes(b"first".to_vec()))).unwrap();
        insert(&journal, backup("/a", Before::Bytes(b"second".to_vec()))).unwrap();

        let held = drain(&journal).unwrap();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].was, Before::Bytes(b"first".to_vec()));
    }

    /// Bytes read for room that another backup has since spent are not kept, and the path is
    /// still recorded so a rewind can say it did not go back.
    #[test]
    fn bytes_that_no_longer_fit_are_recorded_as_not_kept() {
        let journal = Mutex::new(vec![backup(
            "/big",
            Before::Bytes(vec![0; MAX_REWIND_BYTES - 5]),
        )]);

        insert(&journal, backup("/a", Before::Bytes(vec![0; 10]))).unwrap();
        insert(&journal, backup("/b", Before::Bytes(vec![0; 5]))).unwrap();
        insert(&journal, backup("/c", Before::Nothing)).unwrap();

        let held = drain(&journal).unwrap();
        let was = |path: &str| {
            held.iter()
                .find(|backup| backup.path == Path::new(path))
                .map(|backup| backup.was.clone())
        };
        assert_eq!(was("/a"), Some(Before::NotKept));
        assert_eq!(was("/b"), Some(Before::Bytes(vec![0; 5])));
        assert_eq!(was("/c"), Some(Before::Nothing));
    }

    /// Draining hands back everything and leaves the next turn with none.
    #[test]
    fn draining_empties_the_journal() {
        let journal = Mutex::new(vec![backup("/a", Before::Nothing)]);

        assert_eq!(drain(&journal).unwrap().len(), 1);

        assert!(drain(&journal).unwrap().is_empty());
    }

    /// A poisoned journal is reported at every operation and records nothing.
    #[test]
    fn a_poisoned_journal_is_unavailable_to_every_operation() {
        let journal = poisoned();

        assert_eq!(room_for(&journal, Path::new("/a")), Err(Unavailable));
        assert_eq!(
            insert(&journal, backup("/a", Before::Nothing)),
            Err(Unavailable)
        );
        assert_eq!(drain(&journal).map(|held| held.len()), Err(Unavailable));
    }
}
