//! The context window a service last reported for a model, kept for the session that opens on
//! that model next.
//!
//! A model chosen in an earlier session is read back off disk, and the window that came with it
//! is reported by the model listing and nowhere else (BACKEND-7, BACKEND-14): until the listing
//! answers, the budget sits at the default, and a turn sent before it does waits for it. This
//! keeps the last window a listing reported for a model in `model-windows.json` in the state
//! directory, so a start on a slow service compacts against that figure immediately rather than
//! the default, while the listing is asked again in the background.
//!
//! `docs/specs/backends.md` (BACKEND-64) decides what is kept and for how long, mirroring the
//! period BACKEND-63 already keeps a Bedrock refusal for. This module is the record alone: how it
//! is spelled on disk and which entries are believed. The caller (`bravebot_tui`) decides when to
//! read and write it, since it is the caller that knows the window a settings file stated
//! outranks everything here (BACKEND-14) and the window a fresh listing just reported.
//!
//! # What is kept
//!
//! A model name, the window last reported for it, and the time it was reported. Nothing else a
//! service sent.
//!
//! # Believed for a period
//!
//! An entry is believed while it is less than [`KEPT_FOR`] from now in either direction, so a
//! window that is thirty days stale is dropped for the default rather than trusted indefinitely,
//! and a stamp far in the future, from a clock set wrong or a file edited by hand, is not believed
//! for longer than a stamp in the past would be.
//!
//! # Everything degrades to the default
//!
//! No state directory, a file that is missing, too large, not a regular file or not this shape,
//! and a write that fails each mean no entry, and a model with no entry opens on the default
//! budget, as it did before this existed. Nothing here fails a session or a turn.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FILE: &str = "model-windows.json";

/// How long a kept window is believed, in either direction from the time it was reported.
///
/// Mirrors [`crate::bedrock_refusals::KEPT_FOR`]: the same reasoning applies, a window that has
/// not been confirmed in a month is more likely to be stale than one confirmed yesterday, and the
/// cost of being wrong is the same shape, a figure used past the point it describes anything.
pub const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The most models the file names. Past it the oldest are dropped, so the file stays small
/// however many models a person has pointed this at.
const MOST_MODELS: usize = 64;

/// The largest file read. A larger one is read as holding nothing, so a file that grew without
/// bound costs a lookup and no memory.
const LARGEST_FILE: u64 = 64 * 1024;

/// The file as it is spelled on disk.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Record {
    /// The window last reported for each model, with the seconds since the epoch at which it was
    /// reported.
    #[serde(default)]
    windows: BTreeMap<String, Entry>,
}

/// One model's kept window: the figure a listing reported, and when.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
struct Entry {
    /// The window a listing reported, in tokens. Nothing else the listing said.
    window: u64,
    /// Seconds since the epoch at which it was reported.
    found: u64,
}

/// The record in one state directory.
pub struct Store {
    file: PathBuf,
}

impl Store {
    pub fn new(home: &Path) -> Self {
        Self {
            file: home.join(FILE),
        }
    }

    /// The window kept for `model`, where it was reported within [`KEPT_FOR`] of `now`.
    ///
    /// `None` where nothing was kept, where the entry has expired, or where the file cannot be
    /// read as this record: in each case the caller falls back to the default budget, as it did
    /// before this existed.
    pub fn window(&self, model: &str, now: SystemTime) -> Option<u64> {
        self.read()
            .windows
            .get(model)
            .filter(|entry| believed(entry.found, now))
            .map(|entry| entry.window)
    }

    /// Keep that `model`'s window was reported as `window` at `now`, replacing what was kept for
    /// it before.
    ///
    /// Writes nothing in an incognito session, which adds nothing to the state directory
    /// (INCOG-5). A window that is not a whole number above zero states nothing (BACKEND-14) and
    /// is not kept. Entries no longer believed are dropped with this write, and so are the oldest
    /// past [`MOST_MODELS`].
    pub fn keep(&self, model: &str, window: u64, now: SystemTime) -> std::io::Result<()> {
        if window == 0 {
            return Ok(());
        }
        if bravebot_core::incognito::engaged() {
            return Ok(());
        }
        let mut record = self.read();
        record.windows.retain(|_, entry| believed(entry.found, now));
        record.windows.insert(
            model.to_string(),
            Entry {
                window,
                found: seconds_since_the_epoch(now),
            },
        );
        while record.windows.len() > MOST_MODELS {
            let Some(oldest) = record
                .windows
                .iter()
                .min_by_key(|(name, entry)| (entry.found, (*name).clone()))
                .map(|(name, _)| name.clone())
            else {
                break;
            };
            record.windows.remove(&oldest);
        }
        if let Some(directory) = self.file.parent() {
            crate::home::create_directory(directory)?;
        }
        crate::home::replace(&self.file, serde_json::to_vec(&record)?)
    }

    /// What the file holds, or nothing where it cannot be read as this record.
    ///
    /// Opened without waiting for a pipe at the path, and read no further than [`LARGEST_FILE`].
    fn read(&self) -> Record {
        let Ok(file) = crate::recall::store::open_regular(&self.file) else {
            return Record::default();
        };
        let mut text = String::new();
        match file.take(LARGEST_FILE + 1).read_to_string(&mut text) {
            Ok(read) if read as u64 <= LARGEST_FILE => {
                serde_json::from_str(&text).unwrap_or_default()
            }
            _ => Record::default(),
        }
    }
}

fn seconds_since_the_epoch(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default()
}

/// Whether a window reported at `found` seconds since the epoch is believed at `now`.
fn believed(found: u64, now: SystemTime) -> bool {
    seconds_since_the_epoch(now).abs_diff(found) < KEPT_FOR.as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = "held/m";

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// A scratch state directory that is emptied when the test starts.
    fn scratch(name: &str) -> PathBuf {
        let directory =
            crate::testutil::scratch_dir(&format!("model-windows-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&directory).ok();
        directory
    }

    /// BACKEND-64: a window kept by one session is read by the next, for the model it was kept
    /// about and for no other.
    ///
    /// The fault this rejects: an entry read for every model once any is kept, or a window kept
    /// and never read back, which spends the default budget every session regardless.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_window_kept_by_one_session_is_read_by_the_next_for_that_model_only() {
        let home = scratch("read-back");
        assert_eq!(Store::new(&home).window(MODEL, at(1_000)), None);

        Store::new(&home)
            .keep(MODEL, 131_072, at(1_000))
            .expect("kept");

        let later = Store::new(&home);
        assert_eq!(later.window(MODEL, at(2_000)), Some(131_072));
        assert_eq!(later.window("another/model", at(2_000)), None);
        assert_eq!(later.window("", at(2_000)), None);
    }

    /// BACKEND-64: a window is believed for thirty days after it was reported, so one that is
    /// stale by a month gives way to the default, and not a second longer.
    ///
    /// The faults this rejects: no expiry, which uses a window forever, and a bound off by one,
    /// which keeps a window a period old.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_window_is_believed_for_thirty_days_and_not_after() {
        let home = scratch("period");
        let found = 5_000_000;
        Store::new(&home)
            .keep(MODEL, 131_072, at(found))
            .expect("kept");
        let period = KEPT_FOR.as_secs();
        assert_eq!(period, 30 * 24 * 60 * 60);

        let store = Store::new(&home);
        assert_eq!(store.window(MODEL, at(found + period - 1)), Some(131_072));
        assert_eq!(store.window(MODEL, at(found + period)), None);
        assert_eq!(store.window(MODEL, at(found + 10 * period)), None);
    }

    /// BACKEND-64: a stamp in the future is believed for the period and no longer, so a clock set
    /// back for a day does not lose the window and a stamp far ahead, from a wrong clock or a
    /// file edited by hand, does not pin it for good.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_stamp_in_the_future_is_believed_for_the_period_and_no_longer() {
        let home = scratch("future");
        std::fs::create_dir_all(&home).expect("directory");
        let now = 5_000_000;
        let period = KEPT_FOR.as_secs();
        let file = home.join(FILE);

        for (stamp, honoured) in [
            (now + 86_400, true),
            (now + period - 1, true),
            (now + period, false),
            (u64::MAX, false),
        ] {
            std::fs::write(
                &file,
                format!(r#"{{"windows":{{"{MODEL}":{{"window":131072,"found":{stamp}}}}}}}"#),
            )
            .expect("written");
            assert_eq!(
                Store::new(&home).window(MODEL, at(now)),
                honoured.then_some(131_072),
                "stamp {stamp}"
            );
        }
    }

    /// BACKEND-64: a window of zero is not kept, since it states nothing (BACKEND-14).
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_window_of_zero_is_not_kept() {
        let home = scratch("zero");
        Store::new(&home).keep(MODEL, 0, at(1_000)).expect("kept");
        assert_eq!(Store::new(&home).window(MODEL, at(1_000)), None);
        assert!(
            !home.join(FILE).exists(),
            "a file was written for nothing kept"
        );
    }

    /// BACKEND-64: a file that cannot be read as this record holds nothing, and the next finding
    /// replaces it. A session is never failed by the file.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_file_that_is_not_this_record_holds_nothing_and_is_replaced_by_the_next_finding() {
        let home = scratch("unreadable");
        std::fs::create_dir_all(&home).expect("directory");
        let file = home.join(FILE);
        let too_large = format!(
            r#"{{"windows":{{"{MODEL}":{{"window":131072,"found":1000}}}},"padding":"{}"}}"#,
            "x".repeat(usize::try_from(LARGEST_FILE).unwrap_or(usize::MAX))
        );

        for (what, text) in [
            ("not json", "not json at all".to_string()),
            ("a list", "[]".to_string()),
            (
                "the window as text",
                format!(r#"{{"windows":{{"{MODEL}":{{"window":"big","found":1000}}}}}}"#),
            ),
            ("past the largest file read", too_large),
            ("empty", String::new()),
        ] {
            std::fs::write(&file, text).expect("written");
            let store = Store::new(&home);
            assert_eq!(store.window(MODEL, at(1_500)), None, "{what} was believed");
            store
                .keep(MODEL, 131_072, at(1_500))
                .unwrap_or_else(|error| panic!("{what} could not be replaced: {error}"));
            assert_eq!(
                Store::new(&home).window(MODEL, at(1_500)),
                Some(131_072),
                "{what} was not replaced by the finding"
            );
        }

        std::fs::remove_file(&file).expect("removed");
        std::fs::create_dir(&file).expect("a directory where the file goes");
        assert_eq!(
            Store::new(&home).window(MODEL, at(1_500)),
            None,
            "a directory was read as the record"
        );
    }

    /// BACKEND-64: the file names at most sixty-four models, dropping the oldest, and a write
    /// drops the entries no longer believed.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_file_keeps_the_newest_sixty_four_models_and_none_that_expired() {
        let home = scratch("bounded");
        let store = Store::new(&home);
        let start = 10_000_000;
        store
            .keep("long-expired", 1, at(start - 2 * KEPT_FOR.as_secs()))
            .expect("kept");
        // Stamped two periods before the writes below, so the first of them finds it expired.
        for n in 0..70u64 {
            store
                .keep(&format!("model-{n:02}"), 1_000 + n, at(start + n))
                .expect("kept");
        }

        let read = |model: &str| store.window(model, at(start + 70));
        assert_eq!(read("long-expired"), None, "an entry that expired stayed");
        for dropped in 0..6 {
            assert_eq!(
                read(&format!("model-{dropped:02}")),
                None,
                "{dropped} stayed"
            );
        }
        for kept in 6..70 {
            assert!(
                read(&format!("model-{kept:02}")).is_some(),
                "{kept} was dropped"
            );
        }
    }

    /// BACKEND-64: the file holds only the three documented fields, a model name as the key, the
    /// window, and the time it was found. Nothing else a service sent.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_file_holds_only_the_documented_fields() {
        let home = scratch("shape");
        Store::new(&home)
            .keep(MODEL, 131_072, at(1_000))
            .expect("kept");
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(home.join(FILE)).expect("the file"))
                .expect("json");
        assert_eq!(
            written,
            serde_json::json!({"windows": {MODEL: {"window": 131_072, "found": 1_000}}}),
            "the file held more than a model name, a window and a time"
        );
    }
}
