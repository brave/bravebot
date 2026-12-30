//! What a one-shot run given `--idempotency-key` keeps so a retry does not run it again (CLI-47).
//!
//! Two files a key, under [`DIRECTORY`] in the state directory, both named by the digest of the
//! key: a lock the run holds for as long as it lives, and a record of the request and, once the run
//! has ended, of what it ended with. The operating system releases the lock when its process ends,
//! however it ends, which is how a record with no result and no holder is known to be left by a run
//! that died.
//!
//! A request is matched by a digest of the command line and the working directory, both the
//! person's own. Nothing the run read is part of it, and nothing the record holds decides anything
//! but whether this key has been used, for what, and whether it has ended.

use bravebot_agent::home;
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The directory inside the state directory that holds the records.
pub const DIRECTORY: &str = "idempotency";

/// The lock held while a key's lock file is opened and taken, or removed. Never removed itself.
const GUARD: &str = ".guard";

/// The form of a record. One written in another form is not read as this one.
const VERSION: u32 = 1;

/// Which request a key was used for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request(String);

impl Request {
    /// The request made by `arguments` in `directory`.
    ///
    /// Each part is preceded by its length, so two command lines whose words join to the same bytes
    /// are two requests.
    pub fn new(directory: &Path, arguments: &[OsString]) -> Self {
        let mut bytes = Vec::new();
        let parts =
            std::iter::once(directory.as_os_str()).chain(arguments.iter().map(OsString::as_os_str));
        for part in parts {
            let part = part.as_encoded_bytes();
            bytes.extend_from_slice(&(part.len() as u64).to_le_bytes());
            bytes.extend_from_slice(part);
        }
        Self(home::digest(&bytes))
    }
}

/// What a run ended with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    /// The status the run exited with.
    pub status: u8,
    /// The result object of CLI-12, as the line the run renders it to.
    pub result: String,
    /// Whether the run ended with a reply to write, which a turn that failed did not. Kept so that
    /// nothing about the reply has to be read to say it again.
    pub replied: bool,
}

impl Outcome {
    /// The string the result object holds under `name`, or `None` where it holds none.
    pub fn text(&self, name: &str) -> Option<String> {
        let kept: serde_json::Value = serde_json::from_str(&self.result).ok()?;
        kept.get(name)?.as_str().map(str::to_string)
    }
}

#[derive(Serialize, Deserialize)]
struct Record {
    version: u32,
    request: String,
    outcome: Option<Outcome>,
}

/// What asking for a key came to.
#[derive(Debug)]
pub enum Claimed {
    /// This process holds the key and is to run the request. `took_over` says an earlier run held
    /// it and ended without a result.
    Owner { claim: Claim, took_over: bool },
    /// The request has already ended.
    Replay(Outcome),
    /// The key was used for another request.
    Conflict,
}

/// A key this process holds until it is dropped.
#[derive(Debug)]
pub struct Claim {
    record: PathBuf,
    lock: PathBuf,
    request: String,
    /// Whether dropping this removes the record: it was made by this claim and nothing was sent.
    forget: Cell<bool>,
    /// Whether this claim made the record, rather than taking over an earlier run's.
    fresh: bool,
    _held: File,
}

impl Claim {
    /// The request is about to be sent, so the record stays whatever happens from here.
    pub fn dispatched(&self) {
        self.forget.set(false);
    }

    /// Nothing was sent after all, so a record this claim made is removed when it is dropped. One
    /// taken over stays, since the earlier run may have sent the request.
    pub fn unsent(&self) {
        self.forget.set(self.fresh);
    }

    /// Keep what the run ended with.
    pub fn complete(&self, outcome: &Outcome) -> io::Result<()> {
        write(&self.record, &self.request, Some(outcome.clone()))?;
        self.forget.set(false);
        Ok(())
    }
}

impl Drop for Claim {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a record that cannot be removed is a pending one, which the next run with this key takes over"
    )]
    fn drop(&mut self) {
        if self.forget.get() {
            let Some(_guard) = self
                .record
                .parent()
                .and_then(|directory| guard(directory).ok())
            else {
                return;
            };
            let _ = std::fs::remove_file(&self.record);
            let _ = std::fs::remove_file(&self.lock);
        }
    }
}

/// Ask for `key` under the state directory `state`, waiting for a run that holds it for the same
/// request. `waiting` is called once before the wait begins.
///
/// A record last written before `expired_before`, which no run holds, is past the retention period
/// and leaves the key unused, whether or not a sweep has reached it (STATE-4). `None` expires
/// nothing.
///
/// A key used for another request is a conflict whether or not that run has ended. A record that
/// cannot be read is an error, never a key nobody has used: running again is what the key is there
/// to prevent.
pub fn claim(
    state: &Path,
    key: &str,
    request: &Request,
    expired_before: Option<SystemTime>,
    waiting: impl FnOnce(),
) -> io::Result<Claimed> {
    let directory = state.join(DIRECTORY);
    home::create_directory(&directory)?;
    let name = home::digest(key.as_bytes());
    let record = directory.join(format!("{name}.json"));
    let lock = directory.join(format!("{name}.lock"));

    let expired =
        |record: &Path| expired_before.is_some_and(|cutoff| written_before(record, cutoff));

    let mut waiting = Some(waiting);
    loop {
        // Read before the lock is asked for: a different request is refused without waiting, and
        // an ended one is replayed without contending with anyone.
        if !expired(&record)
            && let Some(found) = read(&record)?
        {
            if found.request != request.0 {
                return Ok(Claimed::Conflict);
            }
            if let Some(outcome) = found.outcome {
                return Ok(Claimed::Replay(outcome));
            }
        }
        // Opened and taken under the guard, which a removal holds too, so a lock taken here is on
        // the file the name leads to. The guard is kept until the record is written.
        let guarded = guard(&directory)?;
        let held = open_lock(&lock)?;
        match held.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                // Whoever holds the key wrote its record under the guard, so it is there to read
                // now, and another request is not made to wait for a run it will be refused after.
                if read(&record)?.is_some_and(|found| found.request != request.0) {
                    return Ok(Claimed::Conflict);
                }
                drop(guarded);
                if let Some(say) = waiting.take() {
                    say();
                }
                // Only to sleep until the holder is gone: the file may have been removed by now,
                // so the key is asked for again from the start.
                held.lock()?;
                continue;
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
        // Asked once held, so a run that has just written its result is not taken for an old one.
        if expired(&record) {
            std::fs::remove_file(&record)?;
        }
        let took_over = match read(&record)? {
            Some(found) if found.request != request.0 => return Ok(Claimed::Conflict),
            Some(Record {
                outcome: Some(outcome),
                ..
            }) => return Ok(Claimed::Replay(outcome)),
            Some(_) => true,
            None => {
                write(&record, &request.0, None)?;
                false
            }
        };
        return Ok(Claimed::Owner {
            claim: Claim {
                record,
                lock,
                request: request.0.clone(),
                forget: Cell::new(!took_over),
                fresh: !took_over,
                _held: held,
            },
            took_over,
        });
    }
}

fn open_lock(path: &Path) -> io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn guard(directory: &Path) -> io::Result<File> {
    let file = open_lock(&directory.join(GUARD))?;
    file.lock()?;
    Ok(file)
}

fn read(path: &Path) -> io::Result<Option<Record>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let unreadable = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} is not a record this version reads", path.display()),
        )
    };
    let record: Record = serde_json::from_slice(&bytes).map_err(|_| unreadable())?;
    if record.version != VERSION {
        return Err(unreadable());
    }
    Ok(Some(record))
}

fn write(path: &Path, request: &str, outcome: Option<Outcome>) -> io::Result<()> {
    let record = Record {
        version: VERSION,
        request: request.to_string(),
        outcome,
    };
    home::replace(path, serde_json::to_vec(&record)?)
}

/// Whether the file at `path` is one, and was last written before `cutoff`.
fn written_before(path: &Path, cutoff: SystemTime) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|found| {
        found.is_file() && found.modified().is_ok_and(|written| written < cutoff)
    })
}

/// Remove the records under `state` that were last written before `cutoff`, with the lock beside
/// each, returning how many records went (STATE-4). A key a run holds stays at any age. A lock or a
/// temporary file with no record goes by its own age.
pub(crate) fn remove_unwritten_since(state: &Path, cutoff: SystemTime) -> usize {
    let directory = state.join(DIRECTORY);
    // A link standing as the directory is not followed out of the state directory.
    if !std::fs::symlink_metadata(&directory).is_ok_and(|found| found.is_dir()) {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return 0;
    };
    let Ok(_guard) = guard(&directory) else {
        return 0;
    };
    let old = |path: &Path| written_before(path, cutoff);
    let mut removed = 0;
    for path in entries.flatten().map(|entry| entry.path()) {
        if !old(&path) {
            continue;
        }
        match path.extension().and_then(|extension| extension.to_str()) {
            Some("json") => {
                let lock = path.with_extension("lock");
                let Ok(held) = open_lock(&lock) else {
                    continue;
                };
                // Asked again once held, since the run that held it may have just written it.
                if held.try_lock().is_ok() && old(&path) && std::fs::remove_file(&path).is_ok() {
                    removed += 1;
                    remove(&lock);
                }
            }
            Some("lock") if !path.with_extension("json").exists() => {
                if File::open(&path).is_ok_and(|held| held.try_lock().is_ok()) {
                    remove(&path);
                }
            }
            Some("tmp") => remove(&path),
            _ => {}
        }
    }
    removed
}

#[expect(
    clippy::let_underscore_must_use,
    reason = "a sweep leaves what it cannot remove for the next one"
)]
fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a test fails by panicking"
)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn request(prompt: &str) -> Request {
        Request::new(Path::new("/work"), &["-p".into(), prompt.into()])
    }

    fn outcome() -> Outcome {
        Outcome {
            status: 4,
            result: r#"{"reply":"done","refusals":[{"gate":"write"}]}"#.to_string(),
            replied: true,
        }
    }

    fn owned(state: &Path, key: &str, asked: &Request) -> (Claim, bool) {
        match claim(state, key, asked, None, || panic!("nobody holds it")).expect("a claim") {
            Claimed::Owner { claim, took_over } => (claim, took_over),
            other => panic!("expected to own the key: {other:?}"),
        }
    }

    fn records(state: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(state.join(DIRECTORY))
            .expect("the directory")
            .map(|entry| entry.expect("an entry").file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A retry must get the first run's answer, and another request under the key must not be given
    /// it.
    #[test]
    fn an_ended_request_is_replayed_and_another_request_conflicts() {
        let state = tempfile::tempdir().expect("a state directory");
        let (claimed, took_over) = owned(state.path(), "k", &request("go"));
        assert!(!took_over);
        claimed.dispatched();
        claimed.complete(&outcome()).expect("kept");
        drop(claimed);

        let again = claim(state.path(), "k", &request("go"), None, || panic!("ended"));
        assert!(matches!(again, Ok(Claimed::Replay(kept)) if kept == outcome()));
        let other = claim(state.path(), "k", &request("stop"), None, || {
            panic!("ended")
        });
        assert!(matches!(other, Ok(Claimed::Conflict)));
        let (_, took_over) = owned(state.path(), "another", &request("stop"));
        assert!(!took_over);
    }

    /// Two commands read as one request would give the second the first one's answer.
    #[test]
    fn the_same_words_split_otherwise_or_run_elsewhere_are_another_request() {
        let one = Request::new(Path::new("/work"), &["ab".into(), "c".into()]);
        let split = Request::new(Path::new("/work"), &["a".into(), "bc".into()]);
        let elsewhere = Request::new(Path::new("/other"), &["ab".into(), "c".into()]);
        assert_ne!(one, split);
        assert_ne!(one, elsewhere);
    }

    /// A duplicate that did not wait would send the request a second time.
    #[test]
    fn a_duplicate_waits_for_the_holder_and_is_given_its_result() {
        let state = tempfile::tempdir().expect("a state directory");
        let (claimed, _) = owned(state.path(), "k", &request("go"));
        claimed.dispatched();

        let (waiting, began) = mpsc::channel();
        let path = state.path().to_path_buf();
        let (answered, answer) = mpsc::channel();
        let duplicate = std::thread::spawn(move || {
            let given = claim(&path, "k", &request("go"), None, || {
                waiting.send(()).expect("send")
            });
            answered.send(given).expect("send");
        });
        began
            .recv_timeout(Duration::from_secs(10))
            .expect("the duplicate waits");
        // A different request is refused while the first is still running, without waiting.
        let other = claim(state.path(), "k", &request("stop"), None, || {
            panic!("no wait")
        });
        assert!(matches!(other, Ok(Claimed::Conflict)));
        assert!(!duplicate.is_finished());

        claimed.complete(&outcome()).expect("kept");
        drop(claimed);
        let given = answer
            .recv_timeout(Duration::from_secs(10))
            .expect("the duplicate is released")
            .expect("a claim");
        assert!(matches!(given, Claimed::Replay(kept) if kept == outcome()));
    }

    /// A killed run would otherwise hold its key with no result to give.
    #[test]
    fn a_key_whose_holder_ended_without_a_result_is_taken_over() {
        let state = tempfile::tempdir().expect("a state directory");
        let (claimed, _) = owned(state.path(), "k", &request("go"));
        claimed.dispatched();
        drop(claimed);

        let other = claim(state.path(), "k", &request("stop"), None, || panic!("free"));
        assert!(matches!(other, Ok(Claimed::Conflict)));
        let (again, took_over) = owned(state.path(), "k", &request("go"));
        assert!(took_over);
        // Refused before anything was sent, a takeover leaves the record it found.
        drop(again);
        let (_, took_over) = owned(state.path(), "k", &request("go"));
        assert!(took_over);
    }

    /// A takeover's earlier run may have sent the request, so a run that then sends nothing does
    /// not free the key.
    #[test]
    fn a_taken_over_record_outlives_a_run_that_sends_nothing() {
        let state = tempfile::tempdir().expect("a state directory");
        let (claimed, _) = owned(state.path(), "k", &request("go"));
        claimed.dispatched();
        drop(claimed);

        let (again, took_over) = owned(state.path(), "k", &request("go"));
        assert!(took_over);
        again.dispatched();
        again.unsent();
        drop(again);
        let (_, took_over) = owned(state.path(), "k", &request("go"));
        assert!(took_over);
    }

    /// A run refused before sending would otherwise bind the key to the command that was wrong.
    #[test]
    fn a_claim_dropped_before_anything_is_sent_leaves_the_key_unused() {
        let state = tempfile::tempdir().expect("a state directory");
        let (claimed, _) = owned(state.path(), "k", &request("go"));
        drop(claimed);
        assert_eq!(records(state.path()), [GUARD]);
        let (_, took_over) = owned(state.path(), "k", &request("stop"));
        assert!(!took_over);
    }

    /// A damaged record read as no record would send the request again.
    #[test]
    fn a_record_that_cannot_be_read_is_an_error_and_not_an_unused_key() {
        let state = tempfile::tempdir().expect("a state directory");
        let (claimed, _) = owned(state.path(), "k", &request("go"));
        claimed.dispatched();
        std::fs::write(&claimed.record, "{").expect("damage");
        drop(claimed);
        let error = claim(state.path(), "k", &request("go"), None, || panic!("free"))
            .expect_err("not an unused key");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    /// After an upgrade or a downgrade, a record misread or ignored would send the request again.
    #[test]
    fn a_record_of_another_version_is_an_error_and_not_an_unused_key() {
        let state = tempfile::tempdir().expect("a state directory");
        let (claimed, _) = owned(state.path(), "k", &request("go"));
        claimed.dispatched();
        let another = Record {
            version: VERSION + 1,
            request: request("go").0,
            outcome: Some(outcome()),
        };
        std::fs::write(
            &claimed.record,
            serde_json::to_vec(&another).expect("a record"),
        )
        .expect("written");
        drop(claimed);
        let error = claim(state.path(), "k", &request("go"), None, || panic!("free"))
            .expect_err("not read as this version");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    /// Two commands differing only in such bytes would share one answer.
    #[cfg(unix)]
    #[test]
    fn bytes_that_are_not_utf8_are_not_merged_with_their_lossy_reading() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let raw = OsStr::from_bytes(b"x-\xff");
        let lossy = OsStr::new("x-\u{FFFD}");
        let asked = |directory: &OsStr, argument: &OsStr| {
            Request::new(Path::new(directory), &[argument.to_os_string()])
        };
        let plain = OsStr::new("a");
        assert_ne!(asked(raw, plain), asked(lossy, plain));
        assert_ne!(asked(plain, raw), asked(plain, lossy));
    }

    /// The retention period would otherwise hold only when a sweep had happened to run.
    #[test]
    fn a_record_past_the_retention_period_leaves_the_key_unused() {
        let state = tempfile::tempdir().expect("a state directory");
        let (claimed, _) = owned(state.path(), "k", &request("go"));
        claimed.complete(&outcome()).expect("kept");
        drop(claimed);

        let kept = claim(
            state.path(),
            "k",
            &request("go"),
            Some(SystemTime::UNIX_EPOCH),
            || panic!("ended"),
        );
        assert!(matches!(kept, Ok(Claimed::Replay(_))));
        let later = SystemTime::now() + Duration::from_secs(60);
        let past = claim(state.path(), "k", &request("stop"), Some(later), || {
            panic!("ended")
        });
        assert!(matches!(
            past,
            Ok(Claimed::Owner {
                took_over: false,
                ..
            })
        ));
    }

    /// A run can outlast the period, and its record is as old as its claim.
    #[test]
    fn a_record_a_run_holds_is_not_expired_at_any_age() {
        let state = tempfile::tempdir().expect("a state directory");
        let (claimed, _) = owned(state.path(), "k", &request("go"));
        claimed.dispatched();

        let later = SystemTime::now() + Duration::from_secs(60);
        let other = claim(state.path(), "k", &request("stop"), Some(later), || {
            panic!("no wait")
        });
        assert!(matches!(other, Ok(Claimed::Conflict)));
        assert!(claimed.record.exists());
    }

    /// A record holds a reply, which another account on the machine must not read.
    #[cfg(unix)]
    #[test]
    fn the_record_is_readable_by_this_user_alone() {
        use std::os::unix::fs::PermissionsExt;
        let state = tempfile::tempdir().expect("a state directory");
        let (claimed, _) = owned(state.path(), "k", &request("go"));
        claimed.complete(&outcome()).expect("kept");
        for path in [&claimed.record, &claimed.lock] {
            let mode = std::fs::metadata(path).expect("there").permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{}", path.display());
        }
    }

    /// Removing a held record would let a duplicate send the request while the first still runs.
    #[test]
    fn a_sweep_removes_ended_records_past_the_cutoff_and_leaves_held_ones() {
        let state = tempfile::tempdir().expect("a state directory");
        let (ended, _) = owned(state.path(), "ended", &request("go"));
        ended.complete(&outcome()).expect("kept");
        drop(ended);
        let (running, _) = owned(state.path(), "running", &request("go"));
        running.dispatched();
        // What a run that died writing leaves, and a lock whose record is gone.
        let left = ["left.tmp", "orphan.lock"].map(|name| state.path().join(DIRECTORY).join(name));
        for path in &left {
            File::create(path).expect("a leftover");
        }

        assert_eq!(
            remove_unwritten_since(state.path(), SystemTime::UNIX_EPOCH),
            0
        );
        let later = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(remove_unwritten_since(state.path(), later), 1);
        assert!(running.record.exists() && running.lock.exists());
        assert!(!left.iter().any(|path| path.exists()));
        // The guard, and the record and lock of the run still going.
        assert_eq!(records(state.path()).len(), 3);
        let (_, took_over) = owned(state.path(), "ended", &request("stop"));
        assert!(!took_over);
    }
}
