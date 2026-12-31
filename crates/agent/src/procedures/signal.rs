//! Which checks failed, and whether a file changed before they passed (PROCMEM-3).
//!
//! It holds command lines the planner wrote and booleans read from exit statuses and from the
//! driver's own record of changes. No output of a program reaches it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// One finished foreground run: where, the line, and whether it exited zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    pub directory: PathBuf,
    pub line: String,
    pub passed: bool,
}

/// What one run means for its check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// It failed, and was not already failing.
    NewlyFailed,
    /// It had failed, a file changed, and it passed.
    Repaired,
    Nothing,
}

/// The checks that are failing in a session, kept in memory only.
#[derive(Debug, Default)]
pub struct Checks {
    /// Each failing check, and whether a file has changed since it last failed.
    failing: BTreeMap<(PathBuf, String), bool>,
    /// The checks a repair has been reported for.
    reported: BTreeSet<(PathBuf, String)>,
}

impl Checks {
    /// A call other than the run of a check changed a file.
    pub fn changed(&mut self) {
        for changed in self.failing.values_mut() {
            *changed = true;
        }
    }

    /// A check finished. `changed_a_file` is what the run itself changed, which counts for every
    /// other failing check and not for its own.
    pub fn ran(&mut self, ran: &Ran, changed_a_file: bool) -> Seen {
        let key = (ran.directory.clone(), ran.line.clone());
        let was = self.failing.remove(&key);
        if changed_a_file {
            self.changed();
        }
        if !ran.passed {
            self.failing.insert(key, false);
            return match was {
                Some(_) => Seen::Nothing,
                None => Seen::NewlyFailed,
            };
        }
        match was {
            Some(true) if self.reported.insert(key) => Seen::Repaired,
            _ => Seen::Nothing,
        }
    }

    /// Whether `line` in `directory` is failing.
    pub fn is_failing(&self, directory: &Path, line: &str) -> bool {
        self.failing
            .contains_key(&(directory.to_path_buf(), line.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str, passed: bool) -> Ran {
        Ran {
            directory: PathBuf::from("/w"),
            line: line.to_string(),
            passed,
        }
    }

    /// PROCMEM-3. Failed, then a change, then the same line passed.
    #[test]
    fn a_repair_is_a_failure_a_change_and_a_pass() {
        let mut checks = Checks::default();
        assert_eq!(checks.ran(&run("t", false), false), Seen::NewlyFailed);
        checks.changed();
        assert_eq!(checks.ran(&run("t", false), false), Seen::Nothing);
        checks.changed();
        assert_eq!(checks.ran(&run("t", true), false), Seen::Repaired);
        assert!(!checks.is_failing(Path::new("/w"), "t"));
    }

    /// PROCMEM-3. No change, a change before the last failure, the run's own change, another
    /// line or another directory: none is a repair.
    #[test]
    fn nothing_else_is_a_repair() {
        let mut checks = Checks::default();
        checks.ran(&run("t", false), false);
        assert_eq!(checks.ran(&run("t", true), false), Seen::Nothing);

        checks.ran(&run("t", false), false);
        checks.changed();
        checks.ran(&run("t", false), false);
        assert_eq!(checks.ran(&run("t", true), false), Seen::Nothing);

        checks.ran(&run("t", false), false);
        assert_eq!(checks.ran(&run("t", true), true), Seen::Nothing);

        checks.ran(&run("t", false), false);
        checks.changed();
        assert_eq!(checks.ran(&run("u", true), false), Seen::Nothing);
        let elsewhere = Ran {
            directory: PathBuf::from("/x"),
            ..run("t", true)
        };
        assert_eq!(checks.ran(&elsewhere, false), Seen::Nothing);
    }

    /// PROCMEM-3, PATH-003. Two directories that differ only in bytes a lossy rendering would
    /// merge are two checks.
    #[cfg(unix)]
    #[test]
    fn a_directory_that_is_not_utf8_is_not_its_lossy_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let raw = PathBuf::from(OsStr::from_bytes(b"/w-\xff"));
        let alike = PathBuf::from("/w-\u{FFFD}");
        let at = |directory: &PathBuf, passed| Ran {
            directory: directory.clone(),
            ..run("t", passed)
        };
        let mut checks = Checks::default();
        assert_eq!(checks.ran(&at(&raw, false), false), Seen::NewlyFailed);
        checks.changed();
        assert_eq!(checks.ran(&at(&alike, true), false), Seen::Nothing);
        assert!(checks.is_failing(&raw, "t"));
        assert!(!checks.is_failing(&alike, "t"));
        assert_eq!(checks.ran(&at(&raw, true), false), Seen::Repaired);
    }

    /// PROCMEM-3. A run that changes a file repairs other checks, and a check is reported once.
    #[test]
    fn another_runs_change_counts_and_a_repair_is_reported_once() {
        let mut checks = Checks::default();
        checks.ran(&run("t", false), false);
        checks.ran(&run("fix", true), true);
        assert_eq!(checks.ran(&run("t", true), false), Seen::Repaired);
        checks.ran(&run("t", false), false);
        checks.changed();
        assert_eq!(checks.ran(&run("t", true), false), Seen::Nothing);
    }
}
