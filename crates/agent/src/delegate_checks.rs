//! The record of what the check of a delegate said (DELEGATE-81).
//!
//! It holds the driver's own values: the definition's name, the model the delegate ran on and
//! whether the check exited zero. No byte a check or a delegate wrote is in it, and nothing reads
//! it back.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use bravebot_core::incognito;

/// The directory under the user's own that holds one file of outcomes per working directory.
const DIRECTORY: &str = "delegate-outcomes";

/// The version a line states.
const VERSION: u64 = 1;

/// The file holding the outcomes recorded for the working directory at `root`.
///
/// Keyed by [`crate::home::exact_key_for`], so two roots whose readable names collide do not share
/// a file.
fn path(home: &Path, root: &Path) -> PathBuf {
    home.join(DIRECTORY)
        .join(format!("{}.jsonl", crate::home::exact_key_for(root)))
}

/// Add one outcome to the working directory's file, in one append. An [incognito] session adds
/// nothing.
///
/// [incognito]: bravebot_core::incognito
pub(crate) fn record(
    home: &Path,
    root: &Path,
    definition: &str,
    model: &str,
    passed: bool,
) -> std::io::Result<()> {
    if incognito::engaged() {
        return Ok(());
    }
    let path = path(home, root);
    if let Some(parent) = path.parent() {
        crate::home::create_directory(parent)?;
    }
    let mut line = serde_json::json!({
        "v": VERSION,
        "definition": definition,
        "model": model,
        "pass": passed,
    })
    .to_string();
    line.push('\n');
    crate::home::append_to_file(&path)?.write_all(line.as_bytes())
}

/// The check as a `run` line whose words are exactly `words`: every word quoted, so no character
/// of one is read as syntax, a pattern or a variable.
pub(crate) fn line(words: &[String]) -> String {
    words
        .iter()
        .map(|word| {
            word.split('\'')
                .map(|part| format!("'{part}'"))
                .collect::<Vec<_>>()
                .join("\"'\"")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(name: &str) -> PathBuf {
        let directory = crate::testutil::scratch_dir(name);
        #[expect(
            clippy::let_underscore_must_use,
            reason = "removing the scratch directory may find nothing to remove"
        )]
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    /// DELEGATE-81: one outcome is one line holding the version, the definition's name, the model
    /// and `pass`, and nothing else.
    ///
    /// Rejects: a line with a further field, such as the task, the report or what the check
    /// printed; the definition and the model written under each other's key; and an outcome
    /// written as more than one line.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn one_outcome_is_one_line_of_four_driver_values() {
        let home = fresh("checks-line");
        let root = Path::new("/work/project");
        record(&home, root, "fixer", "small", true).unwrap();
        let written = std::fs::read_to_string(path(&home, root)).unwrap();
        let line = written.strip_suffix('\n').expect("the line ends");
        assert!(!line.contains('\n'), "{written}");
        let line: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(
            line,
            serde_json::json!({"v": 1, "definition": "fixer", "model": "small", "pass": true})
        );
    }

    /// DELEGATE-81: two working directories have two files, including two whose readable names
    /// are the same.
    ///
    /// Rejects: a file named by `home::key_for`, under which `/a/b` and `/a-b` are one.
    #[test]
    fn roots_whose_readable_names_collide_have_separate_records() {
        let home = fresh("checks-roots");
        let nested = Path::new("/a/b");
        let dashed = Path::new("/a-b");
        assert_eq!(crate::home::key_for(nested), crate::home::key_for(dashed));
        record(&home, nested, "fixer", "small", true).unwrap();
        record(&home, dashed, "fixer", "large", false).unwrap();
        let written = std::fs::read_to_string(path(&home, nested)).unwrap();
        assert_eq!(written.lines().count(), 1);
        assert!(written.contains("small"), "{written}");
    }

    /// DELEGATE-81: a root whose name is not UTF-8 has its own file, apart from the one for its
    /// lossy rendering.
    ///
    /// Rejects: a key built from `to_string_lossy`, under which the two share a file.
    #[cfg(unix)]
    #[test]
    fn a_root_that_is_not_utf8_has_a_record_apart_from_its_lossy_lookalike() {
        use std::os::unix::ffi::OsStrExt as _;
        let home = Path::new("/state");
        let raw = Path::new(std::ffi::OsStr::from_bytes(b"/work/p-\xff"));
        let lookalike = Path::new("/work/p-\u{FFFD}");
        assert_eq!(raw.to_string_lossy(), lookalike.to_string_lossy());
        assert_ne!(path(home, raw), path(home, lookalike));
    }

    /// DELEGATE-81: outcomes recorded at once by many delegates are all kept whole.
    ///
    /// Rejects: a rewrite of the whole file, and a line written in more than one append.
    #[test]
    fn outcomes_recorded_at_once_are_all_kept() {
        let home = fresh("checks-concurrent");
        let root = Path::new("/work/project");
        let name = "m".repeat(400);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..50 {
                        record(&home, root, "fixer", &name, true).unwrap();
                    }
                });
            }
        });
        let written = std::fs::read_to_string(path(&home, root)).unwrap();
        assert_eq!(written.lines().count(), 400);
        for line in written.lines() {
            let line: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(line["model"].as_str(), Some(name.as_str()));
        }
    }

    /// STATE-1: the directory and the file are reachable by their owner only.
    ///
    /// Rejects: `std::fs::create_dir_all` and `std::fs::write`, which leave them at the umask.
    #[cfg(unix)]
    #[test]
    fn the_record_is_readable_by_its_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let home = fresh("checks-modes").join("state");
        let root = Path::new("/work/project");
        record(&home, root, "fixer", "small", true).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&home), 0o700);
        assert_eq!(mode(&home.join(DIRECTORY)), 0o700);
        assert_eq!(mode(&path(&home, root)), 0o600);
    }

    /// DELEGATE-81: the check runs the words the person wrote, so no character of one is read as
    /// shell syntax, a pattern or a variable.
    ///
    /// Rejects: words joined with spaces, and a quote inside a word left to end its quoting.
    #[test]
    fn a_check_is_written_as_a_line_of_quoted_words() {
        let words = ["test", "-f", "it's $HOME *", ""].map(str::to_string);
        assert_eq!(line(&words), r#"'test' '-f' 'it'"'"'s $HOME *' ''"#);
    }
}
