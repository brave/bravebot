//! What a session decides as it opens, about the `allow` rules a checkout proposed and the
//! directories a settings file named, before anything is put to anybody.
//!
//! Every front asks these questions its own way: the terminal draws a box and waits, the window
//! sends an event and takes a reply later. What is asked, what holds without asking and what a yes
//! records are the same everywhere, so they are decided here and a front only puts the question.
//!
//! Each decision comes in two halves, so nothing here waits on an answer: one says what needs
//! asking ([`rules_to_grant`], [`named_directories`] with [`named_to_open`]), and the other applies
//! the answer once it comes ([`RuleQuestion::answer`]).

use crate::granted::{Proposed, Store};
use crate::{PermissionMode, Workspace, WorkspaceError, shared_skills};
use std::path::{Path, PathBuf};

/// Where a session's opening trust map came from, which is what it says about the questions after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whence {
    /// The person answered the startup question just now, or answered yes to it in an earlier
    /// session here and the yes was kept (TRUST-23). Either way they are here, and are asked about
    /// whatever else the tree proposes: what the yes kept was that question and no other.
    Asked,
    /// The record of the session being picked up, so the answer is that session's user's own.
    Resumed,
    /// Nobody was asked, because the mode in force answers this question too.
    Unasked,
}

impl Whence {
    /// How a session that moved to another directory under `mode` stands there: asked, since the
    /// person who named it is here, unless the mode answers. Never resumed, since no record holds
    /// an answer for a directory the session was not in.
    pub fn after_a_move(mode: PermissionMode) -> Self {
        if mode_answers(mode) {
            Self::Unasked
        } else {
            Self::Asked
        }
    }
}

/// Whether `mode` answers the opening questions itself, so none is put to anybody.
///
/// Only bypassing does: it approves every write and every run, so stopping at a question about a
/// workspace would be the one thing it did not answer. Auto and accepting runs still ask here.
pub fn mode_answers(mode: PermissionMode) -> bool {
    match mode {
        PermissionMode::Bypass => true,
        PermissionMode::Ask
        | PermissionMode::AcceptEdits
        | PermissionMode::Plan
        | PermissionMode::Auto
        | PermissionMode::AcceptRuns => false,
    }
}

/// The `allow` rules a checkout's settings files proposed, in the order the files wrote them.
///
/// A rule in one of those layers grants rather than narrows, so it is dropped where it is read
/// ([PERM-14]) and arrives here as a request instead. Only entries that are rules: one that is not
/// decides nothing whoever grants it, so PERM-15 reports it under PERM-11 rather than offering it.
///
/// [PERM-14]: ../../../docs/specs/permissions.md
pub fn proposed_rules(settings: &bravebot_config::Settings) -> Vec<Proposed> {
    crate::permissions::proposed(settings, crate::home::profile().as_deref())
}

/// What becomes of the `allow` rules a checkout proposed.
#[derive(Debug, PartialEq, Eq)]
pub enum Granting {
    /// In force with nothing put to anybody, because something else answered.
    Granting(Vec<Proposed>),
    /// The rules already granted for this workspace, and the rest put to the person as one question.
    Asking {
        already: Vec<Proposed>,
        asking: Vec<Proposed>,
    },
}

/// What becomes of `proposed` for a session that opened this way, given the rules the record
/// already holds.
///
/// - **Asked.** The person answers, bar the rules their own record already holds for this
///   workspace, which they answered before and are not asked about twice ([PERM-13]'s reasoning).
/// - **Unasked.** The mode answers the whole list for the session it is in force for, and nothing
///   is written to the record: a grant on disk would outlive the flag that made it.
/// - **Resumed.** Nothing is put to it, and what holds is what the record already says ([PERM-10]).
///   A rule the checkout has added since is not one anybody granted.
///
/// [PERM-10]: ../../../docs/specs/permissions.md
/// [PERM-13]: ../../../docs/specs/permissions.md
pub fn granting(whence: Whence, proposed: &[Proposed], already: &[Proposed]) -> Granting {
    match whence {
        Whence::Resumed => Granting::Granting(already.to_vec()),
        Whence::Unasked => Granting::Granting(proposed.to_vec()),
        Whence::Asked => Granting::Asking {
            already: already.to_vec(),
            asking: proposed
                .iter()
                .filter(|rule| !already.contains(rule))
                .cloned()
                .collect(),
        },
    }
}

/// The question about a checkout's proposed rules, settled as far as it can be without an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleQuestion {
    /// The proposed rules this workspace's record already holds, which a front names as granted
    /// before. Empty where the record was not read.
    pub held: Vec<Proposed>,
    /// The rules in force whatever the answer.
    pub granted: Vec<Proposed>,
    /// The rules put to the person as one question, empty where there is nothing to ask.
    pub asking: Vec<Proposed>,
}

impl RuleQuestion {
    /// Whether anything is put to the person.
    pub fn needs_asking(&self) -> bool {
        !self.asking.is_empty()
    }

    /// The rules in force once the person answered `yes` or no, recording a yes in `store`, and
    /// whether the yes was written down.
    ///
    /// A no leaves only what held without asking. A yes is written through [`Store::grant`], which
    /// adds nothing in an incognito session ([`crate::granted::may_be_added_to`]), so there the
    /// rules hold for this session alone.
    pub fn answer(self, yes: bool, store: Option<&Store>, session: &str) -> Answered {
        let mut granted = self.granted;
        if !yes || self.asking.is_empty() {
            return Answered {
                granted,
                kept: None,
            };
        }
        let kept = store
            .filter(|_| crate::granted::may_be_added_to())
            .map(|store| store.grant(&self.asking.iter().collect::<Vec<_>>(), session));
        granted.extend(self.asking);
        Answered { granted, kept }
    }
}

/// The answer to a [`RuleQuestion`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answered {
    /// The rules in force.
    pub granted: Vec<Proposed>,
    /// Whether a yes was written to the record: `Some(true)` where it was, `Some(false)` where
    /// writing it failed, so the yes holds for this session only, and `None` where nothing was to be
    /// written: a no, nothing asked, no record, or a session that may not add to it.
    pub kept: Option<bool>,
}

/// What needs asking about `proposed` for a session that opened this way, reading `store`.
///
/// Nothing proposed is nothing to ask and no record to read (PERM-12). No store, or one that cannot
/// be read, is a record that says nothing, and a record that says nothing is a session that asks.
/// The record is not read where the mode answers, since it cannot change the answer.
pub fn rules_to_grant(
    whence: Whence,
    store: Option<&Store>,
    proposed: &[Proposed],
) -> RuleQuestion {
    if proposed.is_empty() {
        return RuleQuestion {
            held: Vec::new(),
            granted: Vec::new(),
            asking: Vec::new(),
        };
    }
    let held: Vec<Proposed> = match (whence, store) {
        (Whence::Unasked, _) | (_, None) => Vec::new(),
        (_, Some(store)) => store.granted(proposed).into_iter().cloned().collect(),
    };
    let (granted, asking) = match granting(whence, proposed, &held) {
        Granting::Granting(granted) => (granted, Vec::new()),
        Granting::Asking { already, asking } => (already, asking),
    };
    RuleQuestion {
        held,
        granted,
        asking,
    }
}

/// The proposed rules that are not in force, which a front says were dropped.
///
/// Matched on the file as well as the text, since two layers may write one rule and only one of
/// them be granted.
pub fn not_granted<'a>(proposed: &'a [Proposed], granted: &[Proposed]) -> Vec<&'a Proposed> {
    proposed
        .iter()
        .filter(|rule| !granted.contains(rule))
        .collect()
}

/// What becomes of the directories a settings file named.
#[derive(Debug, PartialEq, Eq)]
pub enum Named {
    /// Opened with nothing put to anybody.
    Opening(Vec<String>),
    /// Put to the person, one question per directory.
    Asking(Vec<String>),
}

/// The other agents' skill directories to put to the person, each as its name in
/// `sharedSkillDirectories`, for a session that opened this way (INSTR-18).
///
/// Only a session whose person answers for where it is ([`Whence::Asked`]) asks. A resumed one asks
/// nothing, and neither does one whose mode answers: bypassing answers for what the workspace
/// proposes, and these directories are in the person's home, so it answers nothing for them. A
/// directory is put where it exists, the settings do not hold the key and no answer is kept. Where a
/// link makes the two one directory, it is put once, under the first name.
///
/// Decided from those alone. Nothing inside a directory is read before the answer.
pub fn shared_skills_to_ask(whence: Whence, workspace: &Workspace) -> Vec<&'static str> {
    // Safe mode reads no skill, so there is nothing for an answer to permit (CLI-22).
    if bravebot_core::safe::engaged() {
        return Vec::new();
    }
    let (Whence::Asked, Some(profile)) = (whence, workspace.profile_directory()) else {
        return Vec::new();
    };
    let mut asked: Vec<(&str, PathBuf)> = Vec::new();
    for root in shared_skills::ROOTS {
        if workspace.shared_skills().decision(profile, root) != shared_skills::Decision::Unanswered
        {
            continue;
        }
        let Some(directory) = shared_skills::directory_of(profile, root) else {
            continue;
        };
        if directory.is_dir()
            && !asked
                .iter()
                .any(|(_, earlier)| crate::skills::same_directory(earlier, &directory))
        {
            asked.push((root, directory));
        }
    }
    asked.into_iter().map(|(root, _)| root).collect()
}

/// Where an answer about a shared skill directory would be written, for the question to say, or
/// `None` where nothing would be: no state directory, or a session that may not add to it
/// (INCOG-5).
pub fn shared_skills_record(state: Option<&Path>) -> Option<PathBuf> {
    state
        .filter(|_| crate::granted::may_be_added_to())
        .map(|state| state.join(shared_skills::FILE))
}

/// Apply the person's `yes` or no about the directory `root` names, and keep it in `state`. It is
/// kept under the other name too, where a link makes that the same directory and it has no answer.
///
/// The answer holds in `workspace` whether or not it is written, and one that was not written ends
/// with the session ([`Workspace::end_session`]). Returns whether it was written: `Some(false)`
/// where writing failed, and `None` where nothing was to be written, which is a session with no
/// state directory or one that may not add to it (INCOG-5), or a name that is not one of the
/// directories asked about.
pub fn answer_shared_skills(
    workspace: &mut Workspace,
    root: &str,
    yes: bool,
    state: Option<&Path>,
) -> Option<bool> {
    let profile = workspace.profile_directory()?;
    let directory = shared_skills::directory_of(profile, root)?;
    let linked: Vec<PathBuf> = shared_skills::ROOTS
        .into_iter()
        .filter(|other| {
            *other != root
                && workspace.shared_skills().decision(profile, other)
                    == shared_skills::Decision::Unanswered
        })
        .filter_map(|other| shared_skills::directory_of(profile, other))
        .filter(|other| crate::skills::same_directory(other, &directory))
        .collect();
    let state = state.filter(|_| crate::granted::may_be_added_to());
    let mut all_kept = true;
    for directory in std::iter::once(directory).chain(linked) {
        let written = state.is_some_and(|state| shared_skills::keep(state, &directory, yes));
        all_kept &= written;
        workspace.hold_shared_skills_answer(directory, yes, written);
    }
    state.map(|_| all_kept)
}

/// What becomes of the directories a settings file named, for a session that opened this way.
///
/// Whoever answered for the working directory answers for these. A resumed session opens none:
/// the directories it has open are the ones its own record reopened, so a name in a file edited
/// since is not a grant that session's user made. Nothing is resolved for it either.
pub fn named_directories(whence: Whence, named: &[String]) -> Named {
    match whence {
        Whence::Asked => Named::Asking(named.to_vec()),
        Whence::Unasked => Named::Opening(named.to_vec()),
        Whence::Resumed => Named::Opening(Vec::new()),
    }
}

/// [`crate::workspace::named_directory`], with a leading `~` expanded against `home` first
/// (TRUST-9). Where no home is known, the name is read as typed, under the working directory. A
/// home that is not text is refused rather than spelled lossily, which would name its lookalike
/// (PATH-002).
pub fn named_directory(
    root: &Path,
    typed: &str,
    home: Option<&Path>,
) -> Result<String, WorkspaceError> {
    let expanded = match crate::workspace::expand_home(typed, home) {
        Ok(Some(path)) => match path.to_str() {
            Some(text) => text.to_string(),
            None => {
                return Err(WorkspaceError::Invalid {
                    path: typed.to_string(),
                    reason: "expands to a path that is not text",
                });
            }
        },
        Ok(None) | Err(_) => typed.to_string(),
    };
    crate::workspace::named_directory(root, &expanded)
}

/// The directories the names in a settings file would open, resolved before anything is asked.
#[derive(Debug, Default)]
pub struct NamedToOpen {
    /// What each name opens, in the order named, a path two layers both named listed once.
    pub paths: Vec<String>,
    /// Each name that cannot be opened at all, with why, which is said rather than asked about.
    pub refused: Vec<(String, WorkspaceError)>,
}

/// Resolve `named` against `workspace`, so what a person is shown is what they would be granting:
/// a name is canonicalized when it is opened, so `shared` pointing elsewhere shows where it points.
/// What it resolves to is the name a yes opens, so one that is not text is refused here, before it
/// is asked about, rather than asked about as the lookalike a lossy spelling names (PATH-002).
/// A name that is a network path is refused first, from its text, so that resolving it does not
/// reach the host it names before the person has been asked (TRUST-18, PERM-13). The refusal is
/// reported like any other name that cannot be opened.
pub fn named_to_open(workspace: &Workspace, named: &[String], home: Option<&Path>) -> NamedToOpen {
    let mut resolved = NamedToOpen::default();
    for directory in named {
        match crate::workspace::refuse_network_path_from_settings(directory)
            .and_then(|()| named_directory(workspace.root(), directory, home))
            .and_then(|candidate| workspace.resolve_directory(&candidate))
        {
            Ok(path) => {
                let Some(text) = path.to_str() else {
                    resolved.refused.push((
                        directory.clone(),
                        WorkspaceError::Invalid {
                            path: directory.clone(),
                            reason: "leads to a directory whose name is not text",
                        },
                    ));
                    continue;
                };
                if !resolved.paths.iter().any(|listed| listed == text) {
                    resolved.paths.push(text.to_string());
                }
            }
            Err(problem) => resolved.refused.push((directory.clone(), problem)),
        }
    }
    resolved
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A state directory of this test's own, removed with it.
    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = crate::testutil::scratch_dir(name);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("a scratch state directory");
            Self { path }
        }

        fn store(&self) -> Store {
            Store::new(&self.path, Path::new("/work"))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn proposed(rules: &[&str]) -> Vec<Proposed> {
        rules
            .iter()
            .map(|rule| Proposed::new(Path::new("/work/.bravebot/settings.json"), rule))
            .collect()
    }

    /// PERM-15: the person asked about the working directory is asked about the rules too.
    #[test]
    fn a_person_asked_about_the_workspace_is_asked_about_the_rules_a_checkout_proposed() {
        let rules = proposed(&["Bash(bash scripts/check.sh)", "Edit(src/**)"]);

        assert_eq!(
            granting(Whence::Asked, &rules, &[]),
            Granting::Asking {
                already: Vec::new(),
                asking: rules,
            }
        );
    }

    /// PERM-15: and not twice about a rule the record already holds.
    #[test]
    fn a_rule_granted_in_an_earlier_session_is_in_force_rather_than_asked_about_again() {
        let rules = proposed(&["Bash(bash scripts/check.sh)", "Edit(src/**)"]);
        let already = proposed(&["Bash(bash scripts/check.sh)"]);

        assert_eq!(
            granting(Whence::Asked, &rules, &already),
            Granting::Asking {
                already,
                asking: proposed(&["Edit(src/**)"]),
            }
        );
    }

    /// PERM-15: a grant is for the file that proposed it, so the same text in another layer is
    /// still asked about.
    #[test]
    fn one_rule_text_in_two_files_is_granted_for_the_file_it_was_granted_in() {
        let project = Proposed::new(
            Path::new("/work/.bravebot/settings.json"),
            "Bash(bash scripts/check.sh)",
        );
        let local = Proposed::new(
            Path::new("/work/.bravebot/settings.local.json"),
            "Bash(bash scripts/check.sh)",
        );
        let proposed = vec![project.clone(), local.clone()];

        assert_eq!(
            granting(Whence::Asked, &proposed, std::slice::from_ref(&project)),
            Granting::Asking {
                already: vec![project],
                asking: vec![local.clone()],
            }
        );
        assert_eq!(not_granted(&proposed, &proposed[..1]), [&local]);
    }

    /// PERM-15: the mode that answers every question answers this one too.
    #[test]
    fn bypassing_grants_the_rules_a_checkout_proposed_without_asking() {
        let rules = proposed(&["Bash(bash scripts/check.sh)"]);

        assert_eq!(
            granting(Whence::Unasked, &rules, &[]),
            Granting::Granting(rules)
        );
    }

    /// PERM-15: a resume holds only what the record already said.
    #[test]
    fn a_resume_grants_only_the_rules_the_record_already_held() {
        let rules = proposed(&["Bash(bash scripts/check.sh)", "Edit(src/**)"]);
        let already = proposed(&["Bash(bash scripts/check.sh)"]);

        assert_eq!(
            granting(Whence::Resumed, &rules, &already),
            Granting::Granting(already)
        );
    }

    /// PERM-12: nothing proposed is nothing to ask and nothing in force.
    #[test]
    fn nothing_proposed_asks_nothing() {
        let scratch = Scratch::new("opening-nothing-proposed");
        for whence in [Whence::Asked, Whence::Resumed, Whence::Unasked] {
            let question = rules_to_grant(whence, Some(&scratch.store()), &[]);
            assert!(!question.needs_asking());
            let answered = question.answer(true, Some(&scratch.store()), "s");
            assert!(answered.granted.is_empty());
            assert_eq!(answered.kept, None, "nothing asked was kept");
        }
        assert!(!scratch.store().path().exists(), "a record was written");
    }

    /// PERM-15: an ungranted rule is asked about, and a yes grants it and records it, so the next
    /// session in the workspace holds it without asking.
    #[test]
    fn an_ungranted_rule_is_asked_about_and_a_yes_is_recorded() {
        let scratch = Scratch::new("opening-ungranted");
        let rules = proposed(&["Bash(bash scripts/check.sh)"]);

        let question = rules_to_grant(Whence::Asked, Some(&scratch.store()), &rules);
        assert!(question.held.is_empty());
        assert_eq!(question.asking, rules);
        assert_eq!(
            question.answer(true, Some(&scratch.store()), "first"),
            Answered {
                granted: rules.clone(),
                kept: Some(true),
            }
        );

        let again = rules_to_grant(Whence::Asked, Some(&scratch.store()), &rules);
        assert!(
            !again.needs_asking(),
            "a granted rule was asked about again"
        );
        assert_eq!(again.held, rules);
        assert_eq!(again.granted, rules);
    }

    /// PERM-15: a no grants nothing it asked about and records nothing.
    #[test]
    fn a_no_grants_nothing_and_records_nothing() {
        let scratch = Scratch::new("opening-declined");
        let rules = proposed(&["Bash(bash scripts/check.sh)"]);

        let question = rules_to_grant(Whence::Asked, Some(&scratch.store()), &rules);
        let answered = question.answer(false, Some(&scratch.store()), "s");
        assert!(answered.granted.is_empty());
        assert_eq!(answered.kept, None, "a no was reported as kept or not kept");
        assert!(scratch.store().granted(&rules).is_empty());
    }

    /// PERM-15: a rule edited since it was granted is asked about again, and the rest still hold.
    #[test]
    fn an_edited_rule_is_asked_about_again() {
        let scratch = Scratch::new("opening-edited");
        let kept = proposed(&["Edit(src/**)"]);
        let before = proposed(&["Bash(bash scripts/check.sh)"]);
        assert!(
            scratch
                .store()
                .grant(&kept.iter().chain(&before).collect::<Vec<_>>(), "earlier")
        );

        let now = proposed(&["Edit(src/**)", "Bash(bash scripts/deploy.sh)"]);
        let question = rules_to_grant(Whence::Asked, Some(&scratch.store()), &now);
        assert_eq!(question.granted, kept);
        assert_eq!(question.asking, proposed(&["Bash(bash scripts/deploy.sh)"]));
    }

    /// MODE-4: bypassing grants every rule, asks nothing and writes nothing.
    #[test]
    fn bypassing_asks_nothing_and_writes_nothing() {
        let scratch = Scratch::new("opening-bypass");
        let rules = proposed(&["Bash(bash scripts/check.sh)"]);
        let whence = Whence::after_a_move(PermissionMode::Bypass);
        assert_eq!(whence, Whence::Unasked);

        let question = rules_to_grant(whence, Some(&scratch.store()), &rules);
        assert!(!question.needs_asking());
        assert_eq!(
            question.answer(true, Some(&scratch.store()), "s"),
            Answered {
                granted: rules.clone(),
                kept: None,
            }
        );
        assert!(scratch.store().granted(&rules).is_empty());
        assert_eq!(
            named_directories(whence, &["notes".to_string()]),
            Named::Opening(vec!["notes".to_string()])
        );
    }

    /// Auto answers approvals but not the opening questions, which are still put to the person.
    #[test]
    fn auto_still_asks() {
        for mode in [
            PermissionMode::Auto,
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
        ] {
            assert!(!mode_answers(mode));
            assert_eq!(Whence::after_a_move(mode), Whence::Asked);
        }
        let rules = proposed(&["Edit(src/**)"]);
        assert_eq!(
            rules_to_grant(Whence::after_a_move(PermissionMode::Auto), None, &rules).asking,
            rules
        );
    }

    /// No record is a record that says nothing, so the session asks, and a yes still holds.
    #[test]
    fn no_record_asks_and_a_yes_holds_for_the_session() {
        let rules = proposed(&["Edit(src/**)"]);
        let question = rules_to_grant(Whence::Asked, None, &rules);
        assert_eq!(question.asking, rules);
        assert_eq!(
            question.answer(true, None, "s"),
            Answered {
                granted: rules,
                kept: None,
            }
        );
    }

    /// PERM-15: a yes whose line cannot be written still grants the rules for this session, and
    /// says it was not kept, so a front can say the next session will ask again.
    #[test]
    fn a_yes_that_cannot_be_written_holds_for_the_session_and_says_so() {
        let scratch = Scratch::new("opening-unwritable");
        // A file where the record's directory would be, which no write can get past.
        std::fs::write(scratch.path.join("granted"), "").expect("a blocking file");
        let rules = proposed(&["Edit(src/**)"]);

        let question = rules_to_grant(Whence::Asked, Some(&scratch.store()), &rules);
        assert_eq!(
            question.answer(true, Some(&scratch.store()), "s"),
            Answered {
                granted: rules.clone(),
                kept: Some(false),
            }
        );
        assert!(
            rules_to_grant(Whence::Asked, Some(&scratch.store()), &rules).needs_asking(),
            "a yes that was not written was in force in the next session"
        );
    }

    /// Each directory a file named is asked about where the person was asked about the workspace.
    #[test]
    fn a_person_asked_about_the_workspace_is_asked_about_each_named_directory() {
        let named = vec!["/home/me/notes".to_string(), "/home/me/.ssh".to_string()];
        assert_eq!(
            named_directories(Whence::Asked, &named),
            Named::Asking(named)
        );
    }

    /// A resume opens no directory a file named.
    #[test]
    fn a_resume_opens_no_directory_a_file_named() {
        assert_eq!(
            named_directories(Whence::Resumed, &["/home/me/notes".to_string()]),
            Named::Opening(Vec::new())
        );
    }

    /// Names are resolved to what they open, listed once, and a name that opens nothing is refused.
    #[test]
    fn named_directories_are_resolved_before_they_are_asked_about() {
        let root = crate::testutil::scratch_dir("opening-named-to-open");
        let _ = std::fs::remove_dir_all(&root);
        let project = root.join("project");
        std::fs::create_dir_all(root.join("shared")).expect("scratch");
        std::fs::create_dir_all(&project).expect("scratch");
        let workspace = Workspace::new(&project).expect("workspace");

        let named = [
            "../shared".to_string(),
            root.join("shared").display().to_string(),
            "../missing".to_string(),
        ];
        let resolved = named_to_open(&workspace, &named, None);
        let canonical = root.join("shared").canonicalize().expect("canonical");
        assert_eq!(resolved.paths, [canonical.display().to_string()]);
        assert_eq!(resolved.refused.len(), 1);
        assert_eq!(resolved.refused[0].0, "../missing");

        std::fs::remove_dir_all(&root).ok();
    }

    /// PERM-13, TRUST-18: a network path a settings file names is reported and not asked about, and
    /// nothing is resolved for it, so on Windows no call reaches the host it names before the
    /// person is asked. The resolver here counts its calls, so a name that was resolved and then
    /// refused, which is what a refusal after resolution does, is told from one refused first. This
    /// machine's own share is refused too, since a checkout supplied the name.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_network_path_a_settings_file_names_is_reported_without_being_resolved() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static RESOLVED: AtomicUsize = AtomicUsize::new(0);
        fn counting(name: &str) -> Result<std::path::PathBuf, WorkspaceError> {
            RESOLVED.fetch_add(1, Ordering::SeqCst);
            Ok(std::path::PathBuf::from(name))
        }

        let root = crate::testutil::scratch_dir("opening-named-network");
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).expect("scratch");
        let workspace = Workspace::new(&root)
            .expect("workspace")
            .with_door_host(false, counting);

        let network = [
            r"\\host\share\x".to_string(),
            "//host/share/x".to_string(),
            r"\\?\UNC\host\share\x".to_string(),
            r"\\localhost\C$\work".to_string(),
            r"\\.\pipe\x".to_string(),
        ];
        let resolved = named_to_open(&workspace, &network, None);
        assert_eq!(resolved.paths, Vec::<String>::new());
        let said: Vec<&str> = resolved
            .refused
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(said, network.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(
            resolved
                .refused
                .iter()
                .all(|(_, problem)| matches!(problem, WorkspaceError::NetworkPath { .. })),
            "{:?}",
            resolved.refused
        );
        assert_eq!(
            RESOLVED.load(Ordering::SeqCst),
            0,
            "a network path was handed to the resolver"
        );

        // An ordinary name reaches the resolver, so the count above is the refusal's and not a
        // resolver that is never called. The name is a sibling of the workspace, so it is absolute
        // on every host; a name without a drive would be joined to the workspace's drive on
        // Windows.
        let sibling = root.with_file_name("opening-named-network-other");
        let sibling_name = sibling.display().to_string();
        let ordinary = named_to_open(&workspace, std::slice::from_ref(&sibling_name), None);
        assert_eq!(ordinary.paths, [sibling_name]);
        assert_eq!(RESOLVED.load(Ordering::SeqCst), 1);

        std::fs::remove_dir_all(&root).ok();
    }

    /// PATH-002: a name that leads to a directory whose name is not text is refused before it is
    /// asked about, and a lookalike spelled with U+FFFD beside it is never what is asked about.
    /// Linux only, because the name has to exist on disk.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_leading_to_a_directory_that_is_not_text_is_refused_not_asked_about() {
        use std::os::unix::ffi::OsStrExt;

        let root = crate::testutil::scratch_dir("opening-named-not-text");
        let _ = std::fs::remove_dir_all(&root);
        let project = root.join("project");
        std::fs::create_dir_all(&project).expect("scratch");
        std::fs::create_dir(root.join(std::ffi::OsStr::from_bytes(b"shared-\xff"))).unwrap();
        std::fs::create_dir(root.join("shared-\u{fffd}")).unwrap();
        std::os::unix::fs::symlink(
            root.join(std::ffi::OsStr::from_bytes(b"shared-\xff")),
            root.join("shared"),
        )
        .unwrap();
        let workspace = Workspace::new(&project).expect("workspace");

        let resolved = named_to_open(&workspace, &["../shared".to_string()], None);
        assert_eq!(resolved.paths, Vec::<String>::new());
        assert_eq!(resolved.refused.len(), 1);
        assert_eq!(resolved.refused[0].0, "../shared");

        let home = root.join(std::ffi::OsStr::from_bytes(b"home-\xff"));
        assert!(matches!(
            named_directory(&project, "~/notes", Some(home.as_path())),
            Err(WorkspaceError::Invalid { .. })
        ));

        std::fs::remove_dir_all(&root).ok();
    }
}
