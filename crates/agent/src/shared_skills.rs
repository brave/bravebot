//! Whether to read the other agents' skill directories in the person's home, and where the answer
//! is kept (INSTR-18).
//!
//! `sharedSkillDirectories` is the advance answer (INSTR-17). Where the person's settings do not
//! hold that key, a front end with a person at it asks once about each directory that exists, and
//! the answer, yes or no, is one line in [`FILE`] in the state directory.
//!
//! What is asked about is decided from two fixed paths, the settings key and the kept answer. Nothing
//! inside a directory is read before a yes.
//!
//! # Everything degrades to not reading
//!
//! No state directory, a file that cannot be read, a line this build does not understand: each means
//! the record says nothing about that directory, so it is not read, and a session with a person at
//! it asks.

use crate::granted::WrittenPath;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The file in the state directory the answers are kept in.
///
/// The file tools refuse it (RECALL-8's list, [`crate::Workspace`]), and no program a stage starts
/// reaches the state directory, so a line is written by this program from a key a person pressed, or
/// by the person.
pub const FILE: &str = "shared-skills.jsonl";

/// The other agents' skill directories in the person's home, least specific first (INSTR-17).
///
/// Spelled as the person writes them in `sharedSkillDirectories`, so a name is matched against this
/// fixed set and a directory outside it cannot be reached through the key.
pub const ROOTS: [&str; 2] = ["~/.agents/skills", "~/.claude/skills"];

/// The directory `root` is under `profile`, the home directory. `None` for a name that is not one
/// of [`ROOTS`].
pub(crate) fn directory_of(profile: &Path, root: &str) -> Option<PathBuf> {
    ROOTS
        .contains(&root)
        .then(|| root.strip_prefix("~/"))
        .flatten()
        .map(|rest| profile.join(rest))
}

/// Why a directory is read or is not, which is what the trail says (INSTR-18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    /// `sharedSkillDirectories` names it.
    Named,
    /// `sharedSkillDirectories` is set and does not name it, or no front end gave an answer.
    NotNamed,
    /// The person answered yes at the question.
    Allowed,
    /// The person answered no at the question.
    Declined,
    /// The setting is absent and nobody has answered.
    Unanswered,
}

impl Decision {
    pub(crate) fn reads(self) -> bool {
        matches!(self, Self::Named | Self::Allowed)
    }

    /// The words for the trail. Fixed, so nothing a file holds is in them.
    pub(crate) fn said(self) -> &'static str {
        match self {
            Self::Named => "read: named in sharedSkillDirectories",
            Self::NotNamed => "not read: not named in sharedSkillDirectories",
            Self::Allowed => "read: the person allowed it at the question",
            Self::Declined => "not read: the person declined it at the question",
            Self::Unanswered => "not read: nobody has answered the question",
        }
    }
}

/// What a workspace holds about the two directories: the setting, or else the answers.
#[derive(Debug, Clone, Default)]
pub(crate) struct Choices {
    /// The names `sharedSkillDirectories` gave, as written.
    named: Vec<String>,
    /// Whether the person's settings were read and do not hold the key, so that the answers count
    /// and a directory with none is one to ask about.
    unset: bool,
    /// Yes or no for a directory, by its absolute path: what the record held when the workspace was
    /// built, and what was written to it since.
    kept: BTreeMap<PathBuf, bool>,
    /// What was answered in this session and not written, which ends with the session.
    unwritten: BTreeMap<PathBuf, bool>,
}

impl Choices {
    /// `setting` is `sharedSkillDirectories` from the person's own layers, `None` where none of them
    /// holds it. `state` is the state directory the answers are kept in, read only where the key is
    /// absent: the key, even as an empty list, is the whole answer.
    pub(crate) fn new(setting: Option<&[String]>, state: Option<&Path>) -> Self {
        match setting {
            Some(named) => Self {
                named: named.to_vec(),
                unset: false,
                kept: BTreeMap::new(),
                unwritten: BTreeMap::new(),
            },
            None => Self {
                named: Vec::new(),
                unset: true,
                kept: state.map(kept).unwrap_or_default(),
                unwritten: BTreeMap::new(),
            },
        }
    }

    pub(crate) fn decision(&self, profile: &Path, root: &str) -> Decision {
        if !self.unset {
            let named = self
                .named
                .iter()
                .any(|named| named.trim().trim_end_matches('/') == root);
            return match named {
                true => Decision::Named,
                false => Decision::NotNamed,
            };
        }
        let answer = directory_of(profile, root).and_then(|directory| {
            self.unwritten
                .get(&directory)
                .or_else(|| self.kept.get(&directory))
        });
        match answer {
            Some(true) => Decision::Allowed,
            Some(false) => Decision::Declined,
            None => Decision::Unanswered,
        }
    }

    /// Hold `yes` about `directory`, `written` saying whether the record holds it too.
    pub(crate) fn answer(&mut self, directory: PathBuf, yes: bool, written: bool) {
        if !self.unset {
            return;
        }
        if written {
            self.unwritten.remove(&directory);
            self.kept.insert(directory, yes);
        } else {
            self.unwritten.insert(directory, yes);
        }
    }

    /// Drop what was answered and not written, which holds for one session (INCOG-5).
    pub(crate) fn end_session(&mut self) {
        self.unwritten.clear();
    }

    /// Take over what `other` was told, written or not. What was not written is replaced, since
    /// `other` may have ended a session since this one was cloned from it.
    pub(crate) fn take_answers_from(&mut self, other: &Self) {
        if self.unset {
            self.kept.extend(other.kept.clone());
            self.unwritten.clone_from(&other.unwritten);
        }
    }
}

/// One answer as it is spelled on disk.
///
/// A field this build does not know refuses the whole line, so that an answer a later build narrowed
/// is not read here as covering more than it does.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    /// The directory, as an absolute path, so an answer about one home says nothing about another
    /// sharing its state directory.
    directory: WrittenPath,
    read: bool,
}

/// Every answer the record in `state` holds. A later line about a directory replaces an earlier one.
fn kept(state: &Path) -> BTreeMap<PathBuf, bool> {
    let Ok(contents) = std::fs::read_to_string(state.join(FILE)) else {
        return BTreeMap::new();
    };
    contents
        .lines()
        .filter_map(|line| serde_json::from_str::<Written>(line).ok())
        .filter_map(|line| Some((line.directory.to_path()?, line.read)))
        .collect()
}

/// Add `yes` about `directory` to the record in `state`, and say whether it was written.
///
/// Appended, never rewritten, so two sessions cannot lose each other's answers. Writes nothing in a
/// session that may not add to the state directory (INCOG-5), where the answer lasts as long as the
/// session.
pub(crate) fn keep(state: &Path, directory: &Path, yes: bool) -> bool {
    if !crate::granted::may_be_added_to() {
        return false;
    }
    let Ok(mut line) = serde_json::to_string(&Written {
        directory: WrittenPath::of(directory),
        read: yes,
    }) else {
        return false;
    };
    line.push('\n');
    if crate::home::create_directory(state).is_err() {
        return false;
    }
    let Ok(mut file) = crate::home::append_to_file(&state.join(FILE)) else {
        return false;
    };
    file.write_all(line.as_bytes()).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state directory of this test's own, removed with it.
    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        #[expect(
            clippy::expect_used,
            clippy::let_underscore_must_use,
            reason = "a test fails by panicking and ignores cleanup"
        )]
        fn new(name: &str) -> Self {
            let path = crate::testutil::scratch_dir(name);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("a scratch state directory");
            Self { path }
        }
    }

    impl Drop for Scratch {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a test fails by panicking and ignores cleanup"
        )]
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn profile() -> PathBuf {
        PathBuf::from("/people/a")
    }

    /// INSTR-18: a yes and a no are both kept, a later session reads each, and nothing is said about
    /// a directory nobody answered for. Rejects a record that keeps only a yes, so a no is asked
    /// again, and one that answers both directories from one line.
    #[expect(
        clippy::expect_used,
        reason = "a test fails by panicking and ignores cleanup"
    )]
    #[test]
    fn a_yes_and_a_no_are_each_read_back_for_their_own_directory() {
        let state = Scratch::new("shared-skills-kept");
        let profile = profile();
        let agents = directory_of(&profile, "~/.agents/skills").expect("a root");
        let claude = directory_of(&profile, "~/.claude/skills").expect("a root");

        assert!(keep(&state.path, &agents, false));
        let one = Choices::new(None, Some(&state.path));
        assert_eq!(
            one.decision(&profile, "~/.agents/skills"),
            Decision::Declined
        );
        assert_eq!(
            one.decision(&profile, "~/.claude/skills"),
            Decision::Unanswered
        );

        assert!(keep(&state.path, &claude, true));
        let both = Choices::new(None, Some(&state.path));
        assert_eq!(
            both.decision(&profile, "~/.agents/skills"),
            Decision::Declined
        );
        assert_eq!(
            both.decision(&profile, "~/.claude/skills"),
            Decision::Allowed
        );
        assert_eq!(
            both.decision(Path::new("/people/b"), "~/.claude/skills"),
            Decision::Unanswered,
            "an answer about one home answered for another"
        );
    }

    /// INSTR-18: the setting is the whole answer, even empty, and a kept yes does not add to it.
    /// Rejects merging the record into the setting.
    #[expect(
        clippy::expect_used,
        reason = "a test fails by panicking and ignores cleanup"
    )]
    #[test]
    fn a_setting_outranks_a_kept_yes() {
        let state = Scratch::new("shared-skills-setting");
        let profile = profile();
        let claude = directory_of(&profile, "~/.claude/skills").expect("a root");
        assert!(keep(&state.path, &claude, true));

        for setting in [Vec::new(), vec!["~/.agents/skills".to_string()]] {
            let choices = Choices::new(Some(&setting), Some(&state.path));
            assert_eq!(
                choices.decision(&profile, "~/.claude/skills"),
                Decision::NotNamed,
                "{setting:?}"
            );
        }
    }

    /// INSTR-18: a directory is read only where the setting names it, or the setting is absent and
    /// the person's answer is yes. Rejects an answer that adds to a setting, and a setting that
    /// names one directory reading the other.
    #[expect(
        clippy::expect_used,
        reason = "a test fails by panicking and ignores cleanup"
    )]
    #[test]
    fn a_directory_is_read_only_where_the_setting_names_it_or_without_one_the_answer_is_yes() {
        const ROOT: &str = "~/.claude/skills";
        let profile = profile();
        let directory = directory_of(&profile, ROOT).expect("a root");
        let settings = [
            (None, false),
            (Some(vec![]), false),
            (Some(vec![ROOT.to_string()]), true),
            (Some(vec!["~/.agents/skills".to_string()]), false),
        ];
        let answers = [
            None,
            Some((true, true)),
            Some((true, false)),
            Some((false, true)),
            Some((false, false)),
        ];
        for (setting, names_it) in &settings {
            for answer in answers {
                let mut choices = Choices::new(setting.as_deref(), None);
                if let Some((yes, written)) = answer {
                    choices.answer(directory.clone(), yes, written);
                }
                let said_yes = matches!(answer, Some((true, _)));
                assert_eq!(
                    choices.decision(&profile, ROOT).reads(),
                    *names_it || (setting.is_none() && said_yes),
                    "setting {setting:?}, answer {answer:?}"
                );
            }
        }
    }

    /// INSTR-18: the record holds a home by its bytes, so a yes about one that is not UTF-8 says
    /// nothing about the one spelled the way it is shown. Rejects keeping a rendering of the path.
    #[cfg(unix)]
    #[expect(
        clippy::expect_used,
        reason = "a test fails by panicking and ignores cleanup"
    )]
    #[test]
    fn a_yes_for_a_home_that_is_not_utf8_leaves_its_lookalike_unanswered() {
        use std::os::unix::ffi::OsStrExt;
        const ROOT: &str = "~/.claude/skills";
        let home = PathBuf::from(std::ffi::OsStr::from_bytes(b"/people/a-\xff"));
        let lookalike = PathBuf::from("/people/a-\u{fffd}");
        let state = Scratch::new("shared-skills-not-utf8");
        assert!(keep(
            &state.path,
            &directory_of(&home, ROOT).expect("a root"),
            true
        ));

        let choices = Choices::new(None, Some(&state.path));
        assert_eq!(choices.decision(&home, ROOT), Decision::Allowed);
        assert_eq!(choices.decision(&lookalike, ROOT), Decision::Unanswered);
    }

    /// INSTR-18: a record that cannot be understood says nothing, so nothing is read. Rejects a
    /// reader that takes a missing or unknown field for a yes.
    #[expect(
        clippy::expect_used,
        reason = "a test fails by panicking and ignores cleanup"
    )]
    #[test]
    fn a_line_this_build_does_not_understand_allows_nothing() {
        let state = Scratch::new("shared-skills-unknown");
        let profile = profile();
        std::fs::write(
            state.path.join(FILE),
            "not json\n{\"directory\":\"/people/a/.claude/skills\"}\n{\"directory\":\"/people/a/.claude/skills\",\"read\":true,\"only\":\"x\"}\n",
        )
        .expect("write the record");

        assert_eq!(
            Choices::new(None, Some(&state.path)).decision(&profile, "~/.claude/skills"),
            Decision::Unanswered
        );
    }
}
