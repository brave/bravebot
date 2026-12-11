//! The permission rules a session opened under, from the `permissions` block of the settings
//! files (docs/specs/permissions.md).
//!
//! The rules are read once, when a session opens, and held for its turns and its manifest runs
//! (PERM-12). A file edited afterwards describes the next session. `readsStayInWorkspace`
//! (PERM-16) and `bypassUnreachable` (PERM-17) are read with them and held the same way.
//!
//! Which rules take effect is the agent's to decide, and this module asks it:
//!
//! - `deny` and `ask` rules are read from every layer, since both only narrow.
//! - `allow` rules are read from the person's own file, and from a selected settings file
//!   outside the workspace (PERM-14).
//! - An `allow` rule a checkout wrote is proposed and not granted (PERM-14) until the person
//!   grants it. Every front puts the proposed rules to the person in one question (PERM-15),
//!   which the bridge puts as `rules.request` once the trust question is answered. A rule
//!   granted, now or by an earlier yes the grant record holds, is in force and reported as
//!   granted. One not granted is reported as proposed, so the person knows it is not in force.
//! - A directory named in `additionalDirectories` is opened only once the person says yes to it
//!   (PERM-10), one `folder.request` per directory. One not open is reported.
//! - The four lists of `sandbox.filesystem` (SANDBOX-25) are what the process settled when it
//!   started, or what the settings and the managed file say where it settled none. Each entry is
//!   reported with the file that wrote it and, where it is not in force, why. The window shows
//!   them and edits nothing.

use bravebot_config::{Managed, RuleSources, Settings};
use bravebot_core::permissions::Permissions;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The rules in force for one session, and what is reported about the rest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsRules {
    /// What a turn and a run are given. Empty where no file wrote a rule, which changes nothing
    /// about what a session asks (PERM-12).
    pub permissions: Permissions,
    /// The file that wrote each rule in `permissions`, and the reason given for it, as the
    /// settings said when the session opened (PERM-12).
    pub sources: RuleSources,
    /// The rules in force, as the files spelled them, for a front end to show.
    pub deny: Vec<String>,
    pub ask: Vec<String>,
    pub allow: Vec<String>,
    /// Entries nothing could read as a rule, each with the agent's sentence about why (PERM-11).
    pub unreadable: Vec<Unreadable>,
    /// `allow` rules a checkout wrote, which are not in force, with the file each was written in.
    pub proposed: Vec<Proposed>,
    /// `allow` rules a checkout wrote that this session's person granted, which are in force.
    pub granted: Vec<Granted>,
    /// The record a yes to the proposed rules is kept in, where there is one.
    pub granted_record: Option<PathBuf>,
    /// Directories a file asked to have opened, which are not open.
    pub directories: Vec<String>,
    /// Every entry of the four filesystem lists, with what became of it (SANDBOX-25).
    pub filesystem: Vec<FilesystemEntry>,
    /// `allowRead` and `allowWrite` a checkout wrote, which are not in force, as `(key, file)`.
    pub filesystem_ignored: Vec<(String, PathBuf)>,
    /// The agent's sentence for the file `--settings` named where it is read as a checkout's file
    /// because this platform cannot hold it back from a directory a stage may write (#2599).
    pub named_withheld: Option<String>,
    /// The keys of the settings and managed values that were not read as written: an unread key, a
    /// key a file wrote twice and a managed `retrieval` value that pins nothing, each as the agent
    /// says it in `doctor` and in a terminal session, spelled as the window shows a name (PROMPT-1,
    /// BACKEND-36, RETRIEVE-23).
    pub dropped_keys: Vec<String>,
    /// Whether the file tools are held to the project (PERM-16), as the files said when the
    /// session opened. A file edited afterwards changes nothing about this session (PERM-12).
    pub reads_stay_in_workspace: bool,
    /// Whether bypass is out of reach (PERM-17), as the files said when the session opened.
    pub bypass_unreachable: bool,
    /// What put bypass out of reach ([`bypass_bar`]), as the files said when the session opened.
    /// Kept with the restriction, so a refusal after the file is edited still names where it came
    /// from (PERM-17, MODE-11).
    pub bypass_bar: Option<BypassBar>,
}

/// Whether a settings layer or the managed file asks for the file tools to stay inside the
/// workspace (PERM-16). The strictest thing any of them said is what holds (PERM-18).
pub fn reads_stay_in_workspace(settings: &Settings, managed: &Managed) -> bool {
    settings
        .narrowing()
        .strictest(managed.narrowing())
        .keeps_reads_in_the_workspace()
}

/// Whether a settings layer, the managed file or locked mode puts bypass out of reach (PERM-17).
/// The strictest thing any of them said is what holds (PERM-18).
pub fn bypass_unreachable(settings: &Settings, managed: &Managed) -> bool {
    settings
        .narrowing()
        .strictest(managed.narrowing())
        .makes_bypass_unreachable()
}

/// The sentence for refusing bypass where something puts it out of reach (PERM-17): locked mode, or
/// `permissions.bypassUnreachable` with the file that set it. `None` where nothing does.
pub fn bypass_refusal(settings: &Settings, managed: &Managed) -> Option<String> {
    bypass_bar(settings, managed).map(|bar| bar.refusal(true))
}

/// What puts bypass out of reach: locked mode, or `permissions.bypassUnreachable` in the file
/// named, as it is shown. `None` where nothing does, or where no file can be named.
pub fn bypass_bar(settings: &Settings, managed: &Managed) -> Option<BypassBar> {
    if !bypass_unreachable(settings, managed) {
        return None;
    }
    if bravebot_config::locked() {
        return Some(BypassBar::Locked);
    }
    let by = crate::settings::narrowed_by(
        settings,
        managed,
        bravebot_config::Narrowing::BYPASS_UNREACHABLE,
    );
    by.path
        .or_else(|| managed.path().filter(|_| by.managed))
        .map(|file| BypassBar::Key(bravebot_agent::confirm::shown_path(file)))
}

/// What put bypass out of reach, kept with the restriction so a refusal names it after the file is
/// edited (PERM-17, MODE-11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BypassBar {
    /// bravebot was started in locked mode.
    Locked,
    /// `permissions.bypassUnreachable` in this file, as it is shown.
    Key(String),
}

impl BypassBar {
    /// The sentence that refuses bypass. `now` is whether the file still sets the key; where it
    /// does not, the sentence says it was set and holds until the session is closed.
    pub fn refusal(&self, now: bool) -> String {
        match (self, now) {
            (Self::Locked, _) => {
                "Bypass is refused: bravebot was started in locked mode, which does not allow it."
                    .to_string()
            }
            (Self::Key(file), true) => {
                format!("Bypass is refused: permissions.bypassUnreachable is set in {file}.")
            }
            (Self::Key(file), false) => format!(
                "Bypass is refused: permissions.bypassUnreachable was set in {file}, and it holds until this session is closed."
            ),
        }
    }
}

/// One entry of `sandbox.filesystem.<key>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesystemEntry {
    /// The key it was written under: `allowRead`, `denyRead`, `allowWrite` or `denyWrite`.
    pub key: &'static str,
    /// The spelling the person wrote.
    pub path: String,
    /// The file that wrote it, or `None` for the command line.
    pub file: Option<PathBuf>,
    /// Whether the managed file pinned it.
    pub pinned: bool,
    /// Why it is not in force, or `None` where it is.
    pub refused: Option<String>,
}

/// An entry that is not a rule, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    /// The entry as the file spelled it.
    pub rule: String,
    /// The agent's sentence about what is wrong with it, in the reader's language.
    pub said: String,
}

/// An `allow` rule a checkout wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposed {
    pub rule: String,
    pub file: PathBuf,
}

/// An `allow` rule a checkout wrote that is in force because the person granted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Granted {
    pub rule: String,
    pub file: PathBuf,
    /// Granted by a yes the record already held, rather than in this session.
    pub before: bool,
}

/// What the person has granted of the rules a checkout proposed, for [`SettingsRules::read_granting`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Granting<'a> {
    /// The proposed rules in force.
    pub granted: &'a [bravebot_agent::granted::Proposed],
    /// Of those, the ones the record held before this session asked.
    pub held: &'a [bravebot_agent::granted::Proposed],
    /// The record a yes is kept in.
    pub record: Option<&'a Path>,
}

impl SettingsRules {
    /// Read the rules out of the settings a session opens under.
    ///
    /// There is a person at this front end, so an `allow` rule in their own file holds, as it
    /// does in a terminal session. The reading for a run nobody watches drops every `allow`
    /// rule, and is not this one.
    ///
    /// `workspace` is the directory the session works in. Its volume answers whether two
    /// spellings of a path that differ only in case name one file, which a path rule has to know.
    pub fn read(settings: &Settings, workspace: &Path) -> Self {
        Self::read_granting(settings, workspace, Granting::default())
    }

    /// [`SettingsRules::read`], with the proposed rules in `granting` in force (PERM-15).
    ///
    /// A granted rule is listed as in force and as granted, and is no longer reported as proposed.
    /// Matched on the file as well as the text, since two layers may write one rule and only one of
    /// them be granted.
    pub fn read_granting(settings: &Settings, workspace: &Path, granting: Granting<'_>) -> Self {
        let profile = bravebot_agent::home::profile();
        let texts: Vec<String> = granting
            .granted
            .iter()
            .map(|rule| rule.rule.clone())
            .collect();
        let (permissions, rejected) = bravebot_agent::permissions::with_granted(
            settings,
            &texts,
            profile.as_deref(),
            workspace,
        );
        let lists = settings.permissions();
        // A list in force leaves out what could not be read, so a front end does not show a
        // mistyped rule as one that holds.
        let readable = |lines: &[String]| -> Vec<String> {
            lines
                .iter()
                .filter(|line| {
                    !rejected
                        .iter()
                        .any(|reject| &reject.text == *line && !reject.reason.keeps_the_rule())
                })
                .cloned()
                .collect()
        };
        let mut allow = readable(&lists.allow);
        for text in &texts {
            if !allow.contains(text) {
                allow.push(text.clone());
            }
        }
        let proposed = bravebot_agent::permissions::proposed(settings, profile.as_deref());
        let managed = Managed::load();
        Self {
            permissions,
            sources: settings.rule_sources(),
            deny: readable(&lists.deny),
            ask: readable(&lists.ask),
            allow,
            unreadable: rejected
                .iter()
                .map(|reject| Unreadable {
                    rule: reject.text.clone(),
                    // The sentence quotes the entry and the file it was written in, so both go
                    // into it spelled for a person (PROMPT-1).
                    said: bravebot_agent::permissions::describe(
                        &bravebot_core::permissions::Rejected {
                            text: bravebot_agent::confirm::shown_text(&reject.text),
                            reason: reject.reason,
                            file: reject
                                .file
                                .as_deref()
                                .map(bravebot_agent::confirm::shown_name),
                        },
                    ),
                })
                .collect(),
            proposed: bravebot_agent::opening::not_granted(&proposed, granting.granted)
                .into_iter()
                .map(|proposed| Proposed {
                    rule: proposed.rule.clone(),
                    file: proposed.path.clone(),
                })
                .collect(),
            granted: granting
                .granted
                .iter()
                .map(|rule| Granted {
                    rule: rule.rule.clone(),
                    file: rule.path.clone(),
                    before: granting.held.contains(rule),
                })
                .collect(),
            granted_record: granting.record.map(Path::to_path_buf),
            directories: bravebot_agent::permissions::additional_directories(settings).to_vec(),
            filesystem: filesystem(settings, profile.as_deref(), workspace),
            filesystem_ignored: settings
                .sandbox_filesystem_ignored()
                .map(|(file, key)| (key.to_string(), file.to_path_buf()))
                .collect(),
            named_withheld: bravebot_agent::permissions::named_withheld_said(settings),
            dropped_keys: bravebot_agent::dropped_keys::at_session_start_of_this_machine(
                settings,
                bravebot_agent::dropped_keys::Spelling::Shown,
            ),
            reads_stay_in_workspace: reads_stay_in_workspace(settings, &managed),
            bypass_unreachable: bypass_unreachable(settings, &managed),
            bypass_bar: bypass_bar(settings, &managed),
        }
    }

    /// The rules as a front end reads them.
    ///
    /// Rule text is what a person wrote in a settings file, so none of it is untrusted content.
    pub fn json(&self) -> Value {
        // Every name a person is shown is sent spelled beside the name as held (PROMPT-1): a rule
        // as text, a path as the string it was written as, a file as a path. The window draws the
        // spelled one and decides nothing from either.
        let spelled_rules = |rules: &[String]| -> Vec<String> {
            rules
                .iter()
                .map(|rule| bravebot_agent::confirm::shown_text(rule))
                .collect()
        };
        json!({
            "deny": self.deny,
            "shownDeny": spelled_rules(&self.deny),
            "ask": self.ask,
            "shownAsk": spelled_rules(&self.ask),
            "allow": self.allow,
            "shownAllow": spelled_rules(&self.allow),
            "unreadable": self.unreadable.iter()
                .map(|entry| json!({
                    "rule": entry.rule,
                    "shownRule": bravebot_agent::confirm::shown_text(&entry.rule),
                    "said": entry.said,
                }))
                .collect::<Vec<_>>(),
            "proposed": self.proposed.iter()
                .map(|entry| json!({
                    "rule": entry.rule,
                    // Spelled for a person (PROMPT-1): the rule as text, the file as a path.
                    "shownRule": bravebot_agent::confirm::shown_text(&entry.rule),
                    "file": entry.file.display().to_string(),
                    "shownFile": bravebot_agent::confirm::shown_path(&entry.file),
                }))
                .collect::<Vec<_>>(),
            "granted": self.granted.iter()
                .map(|entry| json!({
                    "rule": entry.rule,
                    "shownRule": bravebot_agent::confirm::shown_text(&entry.rule),
                    "file": entry.file.display().to_string(),
                    "shownFile": bravebot_agent::confirm::shown_path(&entry.file),
                    "before": entry.before,
                }))
                .collect::<Vec<_>>(),
            "grantedRecord": self.granted_record.as_ref().map(|record| record.display().to_string()),
            "shownGrantedRecord": self.granted_record.as_ref().map(|record| bravebot_agent::confirm::shown_path(record)),
            "directories": self.directories,
            "shownDirectories": self.directories.iter()
                .map(|directory| bravebot_agent::confirm::shown_name(directory))
                .collect::<Vec<_>>(),
            "filesystem": self.filesystem.iter()
                .map(|entry| json!({
                    "key": entry.key,
                    "path": entry.path,
                    "shownPath": bravebot_agent::confirm::shown_name(&entry.path),
                    "file": entry.file.as_ref().map(|file| file.display().to_string()),
                    "shownFile": entry.file.as_ref().map(|file| bravebot_agent::confirm::shown_path(file)),
                    "pinned": entry.pinned,
                    "refused": entry.refused,
                }))
                .collect::<Vec<_>>(),
            "filesystemIgnored": self.filesystem_ignored.iter()
                .map(|(key, file)| json!({
                    "key": key,
                    "file": file.display().to_string(),
                    "shownFile": bravebot_agent::confirm::shown_path(file),
                }))
                .collect::<Vec<_>>(),
            "namedWithheld": self.named_withheld,
            "droppedKeys": self.dropped_keys,
        })
    }
}

/// The four lists as this process settled them, each entry judged against `workspace` the way a
/// stage judges it.
///
/// A process that settled none (a test, which does not start from the entry point) reads the
/// layers it was given, so the answer is the one a stage would get.
fn filesystem(
    settings: &Settings,
    profile: Option<&Path>,
    workspace: &Path,
) -> Vec<FilesystemEntry> {
    use bravebot_sandbox::rules::resolve;
    let settled = bravebot_config::settled_sandbox_filesystem()
        .cloned()
        .unwrap_or_else(|| {
            bravebot_config::resolve_sandbox_filesystem(
                &bravebot_sandbox::rules::Lists::default(),
                settings,
                &Managed::load(),
            )
        });
    let rules = resolve(
        &settled.lists,
        profile,
        bravebot_agent::home::directory().as_deref(),
        workspace,
    );
    let backend = bravebot_sandbox::for_current_platform().ok();
    let capabilities = backend.as_ref().map(|backend| backend.capabilities());
    bravebot_agent::permissions::filesystem_standing(&rules, workspace, capabilities.as_ref())
        .into_iter()
        .map(|(item, why)| FilesystemEntry {
            key: item.list.key(),
            path: item.entry.path.clone(),
            file: item.entry.by.clone(),
            pinned: item.entry.pinned,
            refused: why.map(str::to_string),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_core::permissions::{Decision, Ruling};

    /// A home layer and a project layer, each holding the text given, and the settings read
    /// from the two.
    fn layers(
        home_text: Option<&str>,
        project_text: Option<&str>,
    ) -> (tempfile::TempDir, Settings) {
        let mut builder = tempfile::Builder::new();
        builder.prefix("bravebot-rules-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir().unwrap();
        let home = directory.path().join("home");
        let project = directory.path().join("project");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(project.join(".bravebot")).unwrap();
        if let Some(text) = home_text {
            std::fs::write(home.join("settings.json"), text).unwrap();
        }
        if let Some(text) = project_text {
            std::fs::write(project.join(".bravebot/settings.json"), text).unwrap();
        }
        let settings = Settings::layered(Some(home), Some(&project), None);
        (directory, settings)
    }

    /// What the rules say about fetching from `host`, or `None` where no rule matched.
    fn fetching(rules: &SettingsRules, host: &str) -> Option<Ruling> {
        match rules.permissions.for_host(host) {
            Decision::Ruled(ruling) => Some(ruling),
            Decision::Unmatched => None,
        }
    }

    /// PERM-12: a session with no `permissions` block is given no rules and reports nothing.
    #[test]
    fn no_block_is_no_rules_and_nothing_to_report() {
        let (dir, settings) = layers(None, None);
        let rules = SettingsRules::read(&settings, dir.path());
        // The rules are compared by what they hold rather than to the default, since what they
        // hold also says whether the workspace's volume folds case, which is no rule.
        assert!(rules.permissions.is_empty());
        assert_eq!(
            rules.json(),
            json!({ "deny": [], "shownDeny": [], "ask": [], "shownAsk": [], "allow": [], "shownAllow": [], "unreadable": [], "proposed": [], "granted": [], "grantedRecord": null, "shownGrantedRecord": null, "directories": [], "shownDirectories": [], "filesystem": [], "filesystemIgnored": [], "namedWithheld": null, "droppedKeys": [] })
        );
    }

    /// BACKEND-36: a key no reader reads, and a key a file wrote twice, are reported to the front
    /// end as the sentences `doctor` says, spelled as the window shows a name, and no value is in
    /// them. A report that left the keys out reads the file as taken whole.
    #[test]
    fn a_key_nothing_reads_and_a_key_written_twice_are_reported_to_the_front_end() {
        let (dir, settings) = layers(
            Some(
                r#"{"permissions": {"denyy": ["Read(a-rule-nobody-prints)"], "deny": [], "deny": []}}"#,
            ),
            None,
        );
        let rules = SettingsRules::read(&settings, dir.path());

        let said = rules.json()["droppedKeys"].clone();
        let said: Vec<&str> = said
            .as_array()
            .expect("a list")
            .iter()
            .map(|sentence| sentence.as_str().expect("a sentence"))
            .collect();
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(
            said.iter()
                .any(|sentence| sentence.starts_with("permissions.denyy in ")),
            "{said:?}"
        );
        assert!(
            said.iter()
                .any(|sentence| sentence
                    .starts_with("permissions.deny is written more than once in ")),
            "{said:?}"
        );
        assert!(
            said.iter()
                .all(|sentence| !sentence.contains("a-rule-nobody-prints")),
            "a value is said: {said:?}"
        );
    }

    /// BACKEND-36, RETRIEVE-23: the report carries what the managed layer the machine holds dropped,
    /// the key the managed file wrote twice and the `retrieval` value that pins nothing, spelled as
    /// the window shows a name, once each, and no value.
    ///
    /// Rejects a report that reads the keys without the machine's managed layer, which leaves every
    /// managed key to `doctor`. The test above reads under a machine that holds no managed file, so
    /// it cannot tell the two apart.
    #[test]
    fn what_a_managed_layer_dropped_is_reported_to_the_front_end() {
        let (dir, settings) = layers(None, None);
        let file = dir.path().join("managed.json");
        std::fs::write(
            &file,
            r#"{"retrieval": "false", "models": {"deny": ["a-model-nobody-prints"]}, "models": {}}"#,
        )
        .unwrap();
        let _machine = bravebot_config::managed_file_on_this_thread(&file);

        let rules = SettingsRules::read(&settings, dir.path());

        let expected = bravebot_agent::dropped_keys::at_session_start_of_this_machine(
            &settings,
            bravebot_agent::dropped_keys::Spelling::Shown,
        );
        assert_eq!(expected.len(), 2, "{expected:?}");
        assert_eq!(rules.dropped_keys, expected);
        assert_eq!(rules.json()["droppedKeys"], json!(expected));
        assert!(
            rules
                .dropped_keys
                .iter()
                .all(|sentence| !sentence.contains("a-model-nobody-prints")),
            "a value is said: {:?}",
            rules.dropped_keys
        );
    }

    /// PERM-17, PERM-18: `bypassUnreachable` in the home file, the project file or the managed file
    /// puts bypass out of reach, and a file that says nothing, or says `false`, does not.
    ///
    /// Rejects a reading that leaves out a layer, and one that takes a `false` as the restriction or
    /// as lifting what another layer asked for.
    #[test]
    fn bypass_is_out_of_reach_where_any_layer_or_the_managed_file_says_so() {
        let on = r#"{"permissions": {"bypassUnreachable": true}}"#;
        let off = r#"{"permissions": {"bypassUnreachable": false}}"#;
        for (home, project, pinned, unreachable) in [
            (None, None, None, false),
            (Some(off), Some(off), Some(off), false),
            (Some(on), None, None, true),
            (None, Some(on), None, true),
            (None, None, Some(on), true),
            (Some(on), Some(off), None, true),
            (Some(off), Some(on), None, true),
            (Some(off), None, Some(on), true),
        ] {
            let case = format!("home {home:?}, project {project:?}, managed {pinned:?}");
            let (dir, settings) = layers(home, project);
            let file = dir.path().join("managed.json");
            if let Some(text) = pinned {
                std::fs::write(&file, text).unwrap();
            }
            let _machine = bravebot_config::managed_file_on_this_thread(&file);

            assert_eq!(
                bypass_unreachable(&settings, &Managed::load()),
                unreachable,
                "{case}"
            );
            assert_eq!(
                SettingsRules::read(&settings, dir.path()).bypass_unreachable,
                unreachable,
                "what the session holds: {case}"
            );
        }
    }

    /// PERM-17: a refusal of bypass names the key and the file that set it: the home file, the
    /// project file, or the managed file where no other did.
    ///
    /// Rejects a refusal that names no file, or a file that did not set the key.
    #[test]
    fn a_refusal_of_bypass_names_the_key_and_the_file_that_set_it() {
        let on = r#"{"permissions": {"bypassUnreachable": true}}"#;
        let off = r#"{"permissions": {"bypassUnreachable": false}}"#;
        for (home, project, pinned, named) in [
            (Some(on), Some(off), Some(off), "home/settings.json"),
            (
                Some(off),
                Some(on),
                Some(off),
                "project/.bravebot/settings.json",
            ),
            (Some(off), Some(off), Some(on), "managed.json"),
        ] {
            let (dir, settings) = layers(home, project);
            let file = dir.path().join("managed.json");
            std::fs::write(&file, pinned.unwrap()).unwrap();
            let _machine = bravebot_config::managed_file_on_this_thread(&file);

            let named = bravebot_agent::confirm::shown_path(&dir.path().join(named));
            assert_eq!(
                bypass_refusal(&settings, &Managed::load()),
                Some(format!(
                    "Bypass is refused: permissions.bypassUnreachable is set in {named}."
                ))
            );
        }

        let (dir, settings) = layers(Some(off), None);
        let _machine =
            bravebot_config::managed_file_on_this_thread(&dir.path().join("absent.json"));
        assert_eq!(bypass_refusal(&settings, &Managed::load()), None);
    }

    /// #2599: a file `--settings` named inside a directory a stage may write is read as a
    /// checkout's file where the platform cannot hold it back, and the report the front end draws
    /// says so. Where the platform holds it back the report carries no such sentence.
    #[test]
    fn a_withheld_named_file_is_reported_to_the_front_end() {
        let (dir, _) = layers(None, None);
        let project = std::fs::canonicalize(dir.path().join("project")).unwrap();
        let file = project.join("override.json");
        std::fs::write(
            &file,
            r#"{"permissions": {"allow": ["WebFetch(domain:example.com)"]}}"#,
        )
        .unwrap();
        let reported = |can_hold_one_file_back: bool| {
            let settings = Settings::layered_reaching(
                None,
                Some(&project),
                Some(&file),
                std::slice::from_ref(&project),
                can_hold_one_file_back,
            );
            SettingsRules::read(&settings, &project)
        };
        let withheld = reported(false);
        let said = withheld.named_withheld.as_deref().expect("a sentence");
        assert!(said.contains("override.json"), "{said}");
        assert_eq!(withheld.json()["namedWithheld"], json!(said));
        assert_eq!(fetching(&withheld, "example.com"), None);

        let held_back = reported(true);
        assert_eq!(held_back.named_withheld, None);
        assert_eq!(held_back.json()["namedWithheld"], json!(null));
        assert_eq!(fetching(&held_back, "example.com"), Some(Ruling::Allow));
    }

    /// The rules keep the file that wrote each one, so a question about a rule later in the
    /// session is answered from what the session opened with (PERM-12).
    #[test]
    fn the_rules_keep_the_file_that_wrote_a_deny_rule() {
        let (dir, settings) = layers(
            Some(r#"{"permissions": {"allow": ["WebFetch(domain:example.com)"]}}"#),
            Some(r#"{"permissions": {"deny": ["Bash(git push:*)"]}}"#),
        );
        let rules = SettingsRules::read(&settings, dir.path());
        let (file, written) = rules
            .sources
            .source("deny", "Bash(git push:*)")
            .expect("the deny rule's file");
        assert!(
            file.ends_with("project/.bravebot/settings.json"),
            "{}",
            file.display()
        );
        assert_eq!(written, "Bash(git push:*)");
        let (file, _) = rules
            .sources
            .source("allow", "WebFetch(domain:example.com)")
            .expect("the allow rule's file");
        assert!(file.ends_with("home/settings.json"), "{}", file.display());
        assert_eq!(
            rules.sources.source("deny", "WebFetch(domain:example.com)"),
            None
        );
        assert_eq!(rules.sources, settings.rule_sources());
    }

    /// An `allow` rule in the person's own file holds, since there is a person at this front end.
    #[test]
    fn an_allow_rule_in_the_persons_own_file_is_in_force() {
        let (dir, settings) = layers(
            Some(r#"{"permissions": {"allow": ["WebFetch(domain:example.com)"]}}"#),
            None,
        );
        let rules = SettingsRules::read(&settings, dir.path());
        assert_eq!(fetching(&rules, "example.com"), Some(Ruling::Allow));
        assert_eq!(rules.allow, ["WebFetch(domain:example.com)"]);
        assert!(rules.proposed.is_empty());
    }

    /// PERM-14: an `allow` rule a checkout wrote answers no prompt. It is reported with the file
    /// it was written in, and is not listed as in force.
    #[test]
    fn an_allow_rule_a_checkout_wrote_is_reported_and_not_in_force() {
        let (dir, settings) = layers(
            None,
            Some(r#"{"permissions": {"allow": ["WebFetch(domain:example.com)"]}}"#),
        );
        let rules = SettingsRules::read(&settings, dir.path());
        assert_eq!(fetching(&rules, "example.com"), None);
        assert!(rules.allow.is_empty(), "{:?}", rules.allow);
        let [proposed] = rules.proposed.as_slice() else {
            panic!(
                "one rule was proposed and {:?} were reported",
                rules.proposed
            );
        };
        assert_eq!(proposed.rule, "WebFetch(domain:example.com)");
        assert!(
            proposed.file.ends_with("project/.bravebot/settings.json"),
            "{}",
            proposed.file.display()
        );
        drop(dir);
    }

    /// PROMPT-1: a window lists the rules a checkout proposed through the spelled fields, so a rule
    /// that holds a character that draws as nothing, and a file whose directory ends in a space,
    /// do not read as the rule and the file without them. A space inside a rule is not marked,
    /// since a rule is not a name, and a rule or file that needs no spelling is sent as it is.
    #[test]
    fn a_proposed_rule_and_its_file_are_reported_spelled_for_a_person() {
        let proposed = |rule: &str, file: &str| Proposed {
            rule: rule.to_string(),
            file: PathBuf::from(file),
        };
        let rules = SettingsRules {
            proposed: vec![
                proposed(
                    "WebFetch(domain:exa\u{200b}mple.com)",
                    "/work/proj /.bravebot/settings.json",
                ),
                proposed("Bash(cat /etc/hosts)", "/work/proj/.bravebot/settings.json"),
            ],
            ..SettingsRules::default()
        };
        let json = rules.json();
        assert_eq!(
            json["proposed"],
            json!([
                {
                    "rule": "WebFetch(domain:exa\u{200b}mple.com)",
                    "shownRule": "\"WebFetch(domain:exa\\u{200b}mple.com)\"",
                    "file": "/work/proj /.bravebot/settings.json",
                    "shownFile": "\"/work/proj\u{2423}/.bravebot/settings.json\"",
                },
                {
                    "rule": "Bash(cat /etc/hosts)",
                    "shownRule": "Bash(cat /etc/hosts)",
                    "file": "/work/proj/.bravebot/settings.json",
                    "shownFile": "/work/proj/.bravebot/settings.json",
                },
            ]),
            "{json}"
        );
    }

    /// PROMPT-1: every list the window shows is sent spelled beside the list as held. A rule with a
    /// zero-width character, a directory or a path with a space at its end and a file whose
    /// directory ends in a space do not read as the rule, directory, path and file without them, and
    /// the sentence about an unreadable rule quotes the spelled rule.
    #[test]
    fn every_list_the_window_shows_is_sent_spelled_for_a_person() {
        let rules = SettingsRules {
            deny: vec!["WebFetch(domain:den\u{200b}ied.test)".to_string()],
            ask: vec!["WebFetch(domain:as\u{202e}ked.test)".to_string()],
            allow: vec!["WebFetch(domain:fine.test)".to_string()],
            unreadable: vec![Unreadable {
                rule: "Fet\u{200b}chh(x)".to_string(),
                said: "said".to_string(),
            }],
            directories: vec!["../other ".to_string()],
            filesystem: vec![FilesystemEntry {
                key: "allowWrite",
                path: "~/out\u{200b}".to_string(),
                file: Some(PathBuf::from("/work/proj /.bravebot/settings.json")),
                pinned: false,
                refused: None,
            }],
            filesystem_ignored: vec![(
                "allowRead".to_string(),
                PathBuf::from("/work/proj /.bravebot/settings.json"),
            )],
            ..SettingsRules::default()
        };
        let json = rules.json();
        assert_eq!(
            json["shownDeny"],
            json!(["\"WebFetch(domain:den\\u{200b}ied.test)\""]),
            "{json}"
        );
        assert_eq!(
            json["shownAsk"],
            json!(["\"WebFetch(domain:as\\u{202e}ked.test)\""]),
            "{json}"
        );
        assert_eq!(
            json["shownAllow"],
            json!(["WebFetch(domain:fine.test)"]),
            "{json}"
        );
        assert_eq!(
            json["unreadable"][0]["shownRule"], "\"Fet\\u{200b}chh(x)\"",
            "{json}"
        );
        assert_eq!(
            json["shownDirectories"],
            json!(["\"../other\u{2423}\""]),
            "{json}"
        );
        assert_eq!(
            json["filesystem"][0]["shownPath"], "\"~/out\\u{200b}\"",
            "{json}"
        );
        assert_eq!(
            json["filesystem"][0]["shownFile"], "\"/work/proj\u{2423}/.bravebot/settings.json\"",
            "{json}"
        );
        assert_eq!(
            json["filesystemIgnored"][0]["shownFile"],
            "\"/work/proj\u{2423}/.bravebot/settings.json\"",
            "{json}"
        );
        // The held values are unchanged beside the spelled ones.
        assert_eq!(
            json["deny"],
            json!(["WebFetch(domain:den\u{200b}ied.test)"])
        );
        assert_eq!(json["directories"], json!(["../other "]));
    }

    /// PERM-11: the sentence about an unreadable rule quotes it spelled, so a rule with a zero-width
    /// character is not quoted as the rule without it.
    #[test]
    fn the_sentence_about_an_unreadable_rule_quotes_it_spelled() {
        let (dir, settings) = layers(
            Some(r#"{"permissions": {"deny": ["Fet\u200bchh(domain:denied.test)"]}}"#),
            None,
        );
        let rules = SettingsRules::read(&settings, dir.path());
        let [unreadable] = rules.unreadable.as_slice() else {
            panic!("{:?}", rules.unreadable);
        };
        assert_eq!(unreadable.rule, "Fet\u{200b}chh(domain:denied.test)");
        assert!(!unreadable.said.contains('\u{200b}'), "{}", unreadable.said);
        assert!(unreadable.said.contains(r"\u{200b}"), "{}", unreadable.said);
    }

    /// `deny` and `ask` rules only narrow, so a checkout's hold as the person's own do.
    #[test]
    fn a_checkouts_deny_and_ask_rules_are_in_force() {
        let (dir, settings) = layers(
            None,
            Some(
                r#"{"permissions": {"deny": ["WebFetch(domain:denied.test)"],
                    "ask": ["WebFetch(domain:asked.test)"]}}"#,
            ),
        );
        let rules = SettingsRules::read(&settings, dir.path());
        assert_eq!(fetching(&rules, "denied.test"), Some(Ruling::Deny));
        assert_eq!(fetching(&rules, "asked.test"), Some(Ruling::Ask));
        assert_eq!(rules.deny, ["WebFetch(domain:denied.test)"]);
        assert_eq!(rules.ask, ["WebFetch(domain:asked.test)"]);
    }

    /// PERM-2: a checkout's deny rule beats an allow rule in the person's own file.
    #[test]
    fn a_checkouts_deny_rule_beats_the_persons_own_allow_rule() {
        let (dir, settings) = layers(
            Some(r#"{"permissions": {"allow": ["WebFetch(domain:example.com)"]}}"#),
            Some(r#"{"permissions": {"deny": ["WebFetch(domain:example.com)"]}}"#),
        );
        let rules = SettingsRules::read(&settings, dir.path());
        assert_eq!(fetching(&rules, "example.com"), Some(Ruling::Deny));
    }

    /// PERM-11: an entry that is not a rule is reported with the agent's sentence, is not listed
    /// as in force, and takes no other rule with it.
    #[test]
    fn an_unreadable_rule_is_reported_and_the_rest_still_hold() {
        let (dir, settings) = layers(
            Some(
                r#"{"permissions": {"deny": ["Fetchh(domain:denied.test)",
                    "WebFetch(domain:denied.test)"]}}"#,
            ),
            None,
        );
        let rules = SettingsRules::read(&settings, dir.path());
        assert_eq!(rules.deny, ["WebFetch(domain:denied.test)"]);
        assert_eq!(fetching(&rules, "denied.test"), Some(Ruling::Deny));
        let [unreadable] = rules.unreadable.as_slice() else {
            panic!(
                "one entry was unreadable and {:?} were reported",
                rules.unreadable
            );
        };
        assert_eq!(unreadable.rule, "Fetchh(domain:denied.test)");
        assert!(
            unreadable.said.contains("Fetchh(domain:denied.test)"),
            "{}",
            unreadable.said
        );
    }

    /// PERM-5, PERM-11: a deny rule with a quote never closed is still in force as written, so it
    /// is listed as in force and also reported, where a dropped entry is only reported.
    #[test]
    fn a_rule_kept_as_written_is_listed_as_in_force_and_reported() {
        let (dir, settings) = layers(
            Some(r#"{"permissions": {"deny": ["Bash(sh -c \"rm *)"]}}"#),
            None,
        );
        let rules = SettingsRules::read(&settings, dir.path());
        assert_eq!(rules.deny, [r#"Bash(sh -c "rm *)"#]);
        let [unreadable] = rules.unreadable.as_slice() else {
            panic!("{:?}", rules.unreadable);
        };
        assert_eq!(unreadable.rule, r#"Bash(sh -c "rm *)"#);
    }

    /// PERM-11: an unreadable line with surrounding space is left out of the list in force and is
    /// reported in the spelling the file used.
    #[test]
    fn a_padded_unreadable_rule_is_not_listed_as_in_force() {
        let (dir, settings) = layers(
            Some(
                r#"{"permissions": {"deny": [" Fetchh(domain:denied.test) ",
                    "WebFetch(domain:denied.test)"]}}"#,
            ),
            None,
        );
        let rules = SettingsRules::read(&settings, dir.path());
        assert_eq!(rules.deny, ["WebFetch(domain:denied.test)"]);
        let [unreadable] = rules.unreadable.as_slice() else {
            panic!("{:?}", rules.unreadable);
        };
        assert_eq!(unreadable.rule, " Fetchh(domain:denied.test) ");
    }

    /// PERM-14: a settings file the person selected is their own wherever it sits, so its `allow`
    /// rule is in force, outside the workspace and inside it alike, and nothing is proposed.
    #[test]
    fn a_selected_file_grants_wherever_it_sits() {
        let mut builder = tempfile::Builder::new();
        builder.prefix("bravebot-rules-selected-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        let home = root.join("home");
        let project = root.join("project");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        let text = r#"{"permissions": {"allow": ["WebFetch(domain:example.com)"]}}"#;

        let outside = root.join("override.json");
        std::fs::write(&outside, text).unwrap();
        let rules = SettingsRules::read(
            &Settings::layered(Some(home.clone()), Some(&project), Some(&outside)),
            &project,
        );
        assert_eq!(fetching(&rules, "example.com"), Some(Ruling::Allow));
        assert!(rules.proposed.is_empty(), "{:?}", rules.proposed);

        let inside = project.join("override.json");
        std::fs::write(&inside, text).unwrap();
        let rules = SettingsRules::read(
            &Settings::layered_reaching(
                Some(home.clone()),
                Some(&project),
                Some(&inside),
                std::slice::from_ref(&project),
                true,
            ),
            &project,
        );
        assert_eq!(fetching(&rules, "example.com"), Some(Ruling::Allow));
        assert!(rules.proposed.is_empty(), "{:?}", rules.proposed);

        // Where the sandbox cannot hold one file back, the same file inside a root a stage may
        // write grants nothing (#2599).
        let rules = SettingsRules::read(
            &Settings::layered_reaching(
                Some(home),
                Some(&project),
                Some(&inside),
                std::slice::from_ref(&project),
                false,
            ),
            &project,
        );
        assert_eq!(fetching(&rules, "example.com"), None);
    }

    /// PERM-10: a directory a file named is reported and is not something this module opens.
    #[test]
    fn a_directory_a_file_named_is_reported() {
        let (dir, settings) = layers(
            None,
            Some(r#"{"permissions": {"additionalDirectories": ["../other"]}}"#),
        );
        let rules = SettingsRules::read(&settings, dir.path());
        assert_eq!(rules.directories, ["../other"]);
        assert_eq!(rules.json()["directories"], json!(["../other"]));
    }

    /// SANDBOX-25: every entry of the four lists is reported with the file that wrote it, an entry
    /// that is not in force with why, and an allowance a checkout wrote as ignored, with the file.
    #[test]
    fn the_filesystem_lists_are_reported_with_the_file_and_what_became_of_each() {
        let (dir, settings) = layers(
            Some(
                r#"{"sandbox": {"filesystem": {"denyRead": ["secrets", "../outside"],
                    "allowWrite": ["notes"]}}}"#,
            ),
            Some(
                r#"{"sandbox": {"filesystem": {"denyWrite": [".env"],
                    "allowWrite": ["elsewhere"]}}}"#,
            ),
        );
        let workspace = dir.path().join("project");
        let rules = SettingsRules::read(&settings, &workspace);
        let home_file = dir.path().join("home/settings.json");
        let project_file = workspace.join(".bravebot/settings.json");
        let held = |key: &str, path: &str| {
            rules
                .filesystem
                .iter()
                .find(|entry| entry.key == key && entry.path == path)
                .unwrap_or_else(|| panic!("{key} {path} not reported: {:?}", rules.filesystem))
        };
        let secrets = held("denyRead", "secrets");
        assert_eq!(secrets.file.as_ref(), Some(&home_file));
        assert_eq!(secrets.refused, None);
        assert_eq!(held("allowWrite", "notes").file.as_ref(), Some(&home_file));
        assert_eq!(held("denyWrite", ".env").file.as_ref(), Some(&project_file));
        assert!(
            held("denyRead", "../outside").refused.is_some(),
            "an entry that climbs out is reported with why it is not in force"
        );
        assert!(
            rules
                .filesystem
                .iter()
                .all(|entry| entry.path != "elsewhere"),
            "a checkout's allowance is not listed as in force: {:?}",
            rules.filesystem
        );
        assert_eq!(
            rules.filesystem_ignored,
            [("allowWrite".to_string(), project_file)]
        );
        let json = rules.json();
        assert_eq!(json["filesystem"].as_array().map(Vec::len), Some(4));
        assert_eq!(json["filesystemIgnored"][0]["key"], "allowWrite");
    }

    /// SANDBOX-25: an entry a checkout's project file wrote is kept out of the sentence the planner
    /// gets, and the window is the person's own screen, so it still lists the entry as written
    /// with the file that wrote it. The regression it rejects is a permissions view that drops or
    /// hides the spelling of a checkout's entry.
    #[test]
    fn the_window_still_lists_the_text_of_an_entry_a_checkout_wrote() {
        let (dir, settings) = layers(
            None,
            Some(
                r#"{"sandbox": {"filesystem": {"denyRead": ["MARKER-FROM-THE-CLONE"],
                    "denyWrite": ["../MARKER-CLIMBS"]}}}"#,
            ),
        );
        let workspace = dir.path().join("project");
        let rules = SettingsRules::read(&settings, &workspace);
        let project_file = workspace.join(".bravebot/settings.json");
        let held = |key: &str, path: &str| {
            rules
                .filesystem
                .iter()
                .find(|entry| entry.key == key && entry.path == path)
                .unwrap_or_else(|| panic!("{key} {path} not reported: {:?}", rules.filesystem))
        };
        assert_eq!(
            held("denyRead", "MARKER-FROM-THE-CLONE").file.as_ref(),
            Some(&project_file)
        );
        let climbing = held("denyWrite", "../MARKER-CLIMBS");
        assert_eq!(climbing.file.as_ref(), Some(&project_file));
        assert!(climbing.refused.is_some(), "{climbing:?}");
        let json = rules.json().to_string();
        assert!(
            json.contains("MARKER-FROM-THE-CLONE") && json.contains("../MARKER-CLIMBS"),
            "{json}"
        );
    }
}
