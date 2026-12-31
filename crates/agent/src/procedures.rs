//! Procedure records: how a person says a failing check is repaired here (PROCMEM).
//!
//! A record is a Markdown file the person writes in `<state>/procedures/`. Nothing in bravebot
//! writes one. It is offered to the planner only after `/procedures approve`, only in the project
//! it was approved in, and only when the check line its front matter names fails. The approval
//! keeps a digest of the file, so a file changed since is not offered. A record is advice in the
//! planner's context. Nothing executes it, and it chooses no tool.

pub mod signal;

use crate::home;
use crate::recall::project::{self, ProjectId};
use crate::skills::{Block, frontmatter_lines};
use bravebot_core::label::Confidentiality;
use bravebot_i18n::t;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io;
use std::path::{Path, PathBuf};

/// The most bytes of a record that is approved or offered.
pub const MOST_BYTES: usize = 4000;
/// The directory under the state directory that holds the records and the decisions on them.
pub const DIRECTORY: &str = "procedures";
/// The file the person's decisions are kept in. It has no `.md`, so no record can be it.
const DECISIONS: &str = "decisions";
/// The words `/procedures` takes before a record's name.
pub const SHOW: &str = "show";
pub const APPROVE: &str = "approve";
pub const REJECT: &str = "reject";
pub const REVOKE: &str = "revoke";

/// What the person decided about a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Approved,
    Rejected,
    Revoked,
}

/// One decision: which file, what its bytes were, and where it applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub name: String,
    pub state: State,
    /// The SHA-256 of the file when the person decided.
    pub digest: String,
    /// The directory name of the project it was decided in ([`ProjectId::dir`]).
    pub project: String,
    /// The check line the record named when the person decided.
    pub check: String,
}

/// A record as its file states it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub check: String,
    pub confidentiality: Confidentiality,
    pub body: String,
}

/// The record for a check that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Offer {
        name: String,
        record: Record,
    },
    /// An approved record whose file is gone or no longer has the bytes that were approved.
    Changed {
        name: String,
    },
}

/// Why nothing was decided.
#[derive(Debug)]
pub enum Refused {
    /// No file by this name, or a name that is not one.
    Missing,
    /// The file is not UTF-8, has no `check:` line or no body, or is longer than [`MOST_BYTES`].
    NotARecord,
    /// Another record is approved for the same check in this project.
    Taken(String),
    /// Nothing to revoke.
    NotApproved,
    Io(io::Error),
}

/// Whether `name` can be a record's file name. Letters, digits, `-` and `_` only, so it names no
/// other directory.
pub fn is_a_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn digest_of(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Read a record. `None` without a `check:` line or a body, or past [`MOST_BYTES`].
pub fn parse(text: &str) -> Option<Record> {
    if text.len() > MOST_BYTES {
        return None;
    }
    let mut check = None;
    let mut confidentiality = Confidentiality::Private;
    let Block::Lines(block) = frontmatter_lines(text) else {
        return None;
    };
    // The opening marker, the block and the closing marker.
    let after = block.len() + 2;
    for line in block {
        match line.split_once(':') {
            Some(("check", value)) => check = Some(value.trim().to_string()),
            Some(("label", value)) if value.trim() == "public" => {
                confidentiality = Confidentiality::Public;
            }
            _ => {}
        }
    }
    let body: Vec<&str> = text.lines().skip(after).collect();
    let body = body.join("\n").trim().to_string();
    let check = check.filter(|check| !check.is_empty())?;
    (!body.is_empty()).then_some(Record {
        check,
        confidentiality,
        body,
    })
}

/// The records and decisions under one state directory, for one project.
pub struct Store {
    directory: PathBuf,
    project: ProjectId,
}

impl Store {
    pub fn new(state: &Path, project: ProjectId) -> Self {
        Store {
            directory: state.join(DIRECTORY),
            project,
        }
    }

    /// The store of the session working in `working_directory`, which is `trusted` or not.
    pub fn of(state: &Path, working_directory: &Path, trusted: bool) -> Self {
        Store::new(state, project::settled(state, working_directory, trusted))
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.directory.join(format!("{name}.md"))
    }

    /// The file's text, where `name` is a name and the file is a regular file no longer than a
    /// record.
    pub fn text(&self, name: &str) -> Option<String> {
        self.read(name).ok()
    }

    /// [`Store::text`], telling a name with no file from a file that cannot be a record.
    fn read(&self, name: &str) -> Result<String, Refused> {
        if !is_a_name(name) {
            return Err(Refused::Missing);
        }
        let path = self.path(name);
        let found = std::fs::symlink_metadata(&path).map_err(|_| Refused::Missing)?;
        if !found.is_file() {
            return Err(Refused::Missing);
        }
        if found.len() > MOST_BYTES as u64 {
            return Err(Refused::NotARecord);
        }
        std::fs::read_to_string(path).map_err(|error| match error.kind() {
            io::ErrorKind::InvalidData => Refused::NotARecord,
            _ => Refused::Missing,
        })
    }

    /// The names of the files that could be records, sorted.
    pub fn names(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.directory) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(|entry| {
                let file = entry.ok()?.file_name();
                let name = file.to_str()?.strip_suffix(".md")?;
                is_a_name(name).then(|| name.to_string())
            })
            .collect();
        names.sort();
        names
    }

    /// Every decision, whichever project it was made in. A line that does not parse is left out,
    /// which offers nothing for it.
    pub fn decisions(&self) -> Vec<Decision> {
        std::fs::read_to_string(self.directory.join(DECISIONS))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// The decision on `name` in this project.
    pub fn decision(&self, name: &str) -> Option<Decision> {
        self.decisions()
            .into_iter()
            .find(|d| d.project == self.project.dir && d.name == name)
    }

    /// The record approved for `check` in this project. The decision is found by project and check
    /// line alone, and the file is parsed only where its bytes are the approved ones.
    pub fn found(&self, check: &str) -> Option<Found> {
        let approved = self.decisions().into_iter().find(|d| {
            d.state == State::Approved && d.project == self.project.dir && d.check == check
        })?;
        let name = approved.name;
        let record = self
            .text(&name)
            .filter(|text| digest_of(text) == approved.digest)
            .and_then(|text| parse(&text));
        Some(match record {
            Some(record) => Found::Offer { name, record },
            None => Found::Changed { name },
        })
    }

    /// Whether the file `decision` names still has the bytes it had when decided.
    pub fn is_unchanged(&self, decision: &Decision) -> bool {
        self.text(&decision.name)
            .is_some_and(|text| digest_of(&text) == decision.digest)
    }

    /// Approve the record `name` for this project, as its file is now.
    pub fn approve(&self, name: &str) -> Result<Record, Refused> {
        let text = self.read(name)?;
        let record = parse(&text).ok_or(Refused::NotARecord)?;
        if let Some(other) = self.decisions().into_iter().find(|d| {
            d.state == State::Approved
                && d.project == self.project.dir
                && d.check == record.check
                && d.name != name
        }) {
            return Err(Refused::Taken(other.name));
        }
        self.keep(&Decision {
            name: name.to_string(),
            state: State::Approved,
            digest: digest_of(&text),
            project: self.project.dir.clone(),
            check: record.check.clone(),
        })?;
        Ok(record)
    }

    /// Record that the person turned down the record `name`. An approved one is revoked, which
    /// does not need its file.
    pub fn reject(&self, name: &str) -> Result<(), Refused> {
        if self
            .decision(name)
            .is_some_and(|d| d.state == State::Approved)
        {
            return self.revoke(name);
        }
        let text = self.read(name)?;
        let check = parse(&text).map(|record| record.check).unwrap_or_default();
        self.keep(&Decision {
            name: name.to_string(),
            state: State::Rejected,
            digest: digest_of(&text),
            project: self.project.dir.clone(),
            check,
        })
    }

    /// Withdraw an approval. It does not need the file, so a removed one can still be revoked.
    pub fn revoke(&self, name: &str) -> Result<(), Refused> {
        let approved = self
            .decision(name)
            .filter(|d| d.state == State::Approved)
            .ok_or(Refused::NotApproved)?;
        self.keep(&Decision {
            state: State::Revoked,
            ..approved
        })
    }

    /// Put `decision` in place of the one on the same name in the same project. Every other line is
    /// written back as it was read, and a file that cannot be read is not written over.
    fn keep(&self, decision: &Decision) -> Result<(), Refused> {
        if home::writable().is_none() {
            return Err(Refused::Io(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "nothing is written under the state directory",
            )));
        }
        let held = match std::fs::read_to_string(self.directory.join(DECISIONS)) {
            Ok(held) => held,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(Refused::Io(error)),
        };
        let mut text: String = held
            .lines()
            .filter(|line| {
                !serde_json::from_str::<Decision>(line)
                    .is_ok_and(|d| d.project == decision.project && d.name == decision.name)
            })
            .map(|line| format!("{line}\n"))
            .collect();
        text.push_str(&serde_json::to_string(decision).map_err(|e| Refused::Io(e.into()))?);
        text.push('\n');
        home::create_directory(&self.directory)
            .and_then(|()| home::replace(&self.directory.join(DECISIONS), text))
            .map_err(Refused::Io)
    }
}

/// What `/procedures` with `argument` does, as the lines to show the person. Every answer is for
/// the person's screen and none reaches the planner.
///
/// `store` is `None` where there is no state directory. A session that writes nothing there, an
/// incognito one, lists and shows, and decides nothing.
pub fn command(store: Option<&Store>, writable: bool, argument: &str) -> Vec<String> {
    let Some(store) = store else {
        return vec![t!(procedures_no_home).to_string()];
    };
    let words: Vec<&str> = argument.split_whitespace().collect();
    match words.as_slice() {
        [] => listing(store),
        [SHOW, name] => match store.read(name) {
            Ok(text) => vec![store.path(name).display().to_string(), text],
            Err(why) => vec![refusal(name, why)],
        },
        [verb @ (APPROVE | REJECT | REVOKE), name] => {
            if !writable {
                return vec![t!(procedures_incognito).to_string()];
            }
            match *verb {
                APPROVE => match store.approve(name) {
                    // The text that was approved, so the person sees what a later session gets.
                    Ok(record) => vec![
                        t!(
                            procedures_approved,
                            name = *name,
                            check = record.check.as_str()
                        )
                        .to_string(),
                        record.body,
                    ],
                    Err(why) => vec![refusal(name, why)],
                },
                REJECT => vec![match store.reject(name) {
                    Ok(()) => t!(procedures_rejected, name = *name).to_string(),
                    Err(why) => refusal(name, why),
                }],
                _ => vec![match store.revoke(name) {
                    Ok(()) => t!(procedures_revoked, name = *name).to_string(),
                    Err(why) => refusal(name, why),
                }],
            }
        }
        _ => vec![t!(procedures_takes).to_string()],
    }
}

fn refusal(name: &str, why: Refused) -> String {
    match why {
        Refused::Missing => t!(procedures_missing, name = name).to_string(),
        Refused::NotARecord => {
            t!(procedures_not_a_record, name = name, most = MOST_BYTES).to_string()
        }
        Refused::Taken(other) => {
            t!(procedures_taken, name = name, other = other.as_str()).to_string()
        }
        Refused::NotApproved => t!(procedures_not_approved, name = name).to_string(),
        Refused::Io(error) => t!(
            procedures_failed,
            name = name,
            problem = error.to_string().as_str()
        )
        .to_string(),
    }
}

/// Each record file, with what was decided about it in this project.
fn listing(store: &Store) -> Vec<String> {
    let mut names = store.names();
    // An approval whose file is gone is still listed, so it can be found and revoked.
    for decision in store.decisions() {
        if decision.project == store.project.dir
            && decision.state == State::Approved
            && !names.contains(&decision.name)
        {
            names.push(decision.name);
        }
    }
    names.sort();
    if names.is_empty() {
        let directory = store.directory.display().to_string();
        return vec![t!(procedures_none, directory = directory.as_str()).to_string()];
    }
    names
        .iter()
        .map(|name| {
            let decision = store.decision(name);
            let state = match decision {
                Some(d) if d.state == State::Approved && store.is_unchanged(&d) => {
                    t!(procedures_state_approved)
                }
                Some(d) if d.state == State::Approved => t!(procedures_state_changed),
                Some(d) if d.state == State::Rejected => t!(procedures_state_rejected),
                Some(_) => t!(procedures_state_revoked),
                None => t!(procedures_state_unapproved),
            };
            format!("{name}: {state}")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![expect(clippy::expect_used, reason = "a test fails by panicking")]

    use super::*;

    fn state(name: &str) -> PathBuf {
        let state =
            std::env::temp_dir().join(format!("bravebot-procedures-{name}-{}", std::process::id()));
        if state.exists() {
            std::fs::remove_dir_all(&state).expect("clear");
        }
        std::fs::create_dir_all(state.join(DIRECTORY)).expect("state");
        state
    }

    fn store(state: &Path, project: &str) -> Store {
        Store::new(state, ProjectId::named(project))
    }

    fn write(store: &Store, name: &str, text: &str) {
        std::fs::write(store.path(name), text).expect("record");
    }

    const RECORD: &str = "---\ncheck: make test\n---\nRegenerate the schema first.\n";

    fn offered(store: &Store) -> Option<String> {
        match store.found("make test") {
            Some(Found::Offer { name, .. }) => Some(name),
            _ => None,
        }
    }

    /// PROCMEM-2. A record is private unless it says it is public, so one that leaves the label
    /// out is never treated as something that may be shown or sent freely.
    #[test]
    fn a_record_states_a_check_and_a_body_and_is_private_unless_it_says() {
        let record = parse(RECORD).expect("record");
        assert_eq!(record.check, "make test");
        assert_eq!(record.body, "Regenerate the schema first.");
        assert_eq!(record.confidentiality, Confidentiality::Private);
        let public = parse("---\ncheck: a\nlabel: public\n---\nb\n").expect("public");
        assert_eq!(public.confidentiality, Confidentiality::Public);
        for not_one in [
            "",
            "check: make test\nbody",
            "---\n---\nbody",
            "---\ncheck: \n---\nbody",
            "---\ncheck: a\n---\n",
            "---\ncheck: a\nbody",
        ] {
            assert_eq!(parse(not_one), None, "{not_one:?}");
        }
        let long = format!("---\ncheck: a\n---\n{}", "x".repeat(MOST_BYTES));
        assert_eq!(parse(&long), None);
    }

    /// PROCMEM-4. A record is offered only after approval, only for its own check, and only in
    /// the project it was approved in.
    #[test]
    fn only_an_approved_record_is_found_and_only_where_it_was_approved() {
        let state = state("approval");
        let here = store(&state, "here");
        write(&here, "schema", RECORD);
        assert_eq!(here.found("make test"), None);
        here.approve("schema").expect("approve");
        assert_eq!(offered(&here).as_deref(), Some("schema"));
        assert_eq!(here.found("make tests"), None);
        assert_eq!(store(&state, "elsewhere").found("make test"), None);
        std::fs::remove_dir_all(&state).expect("clean");
    }

    /// PROCMEM-4. A file changed or removed since the approval is reported and not offered.
    #[test]
    fn a_record_changed_since_its_approval_is_not_offered() {
        let state = state("tamper");
        let here = store(&state, "here");
        write(&here, "schema", RECORD);
        here.approve("schema").expect("approve");
        let changed = Some(Found::Changed {
            name: "schema".to_string(),
        });
        write(&here, "schema", &RECORD.replace("first", "First"));
        assert_eq!(here.found("make test"), changed);
        assert_eq!(
            listing(&here),
            [format!("schema: {}", t!(procedures_state_changed))]
        );
        std::fs::remove_file(here.path("schema")).expect("remove");
        assert_eq!(here.found("make test"), changed);
        write(&here, "schema", RECORD);
        assert_eq!(offered(&here).as_deref(), Some("schema"));
        std::fs::remove_dir_all(&state).expect("clean");
    }

    /// PROCMEM-5. Revoking and rejecting each leave the record unoffered, and two records cannot
    /// be approved for one check.
    #[test]
    fn a_revoked_or_rejected_record_is_not_offered_and_one_check_has_one_record() {
        let state = state("revoke");
        let here = store(&state, "here");
        write(&here, "schema", RECORD);
        write(&here, "other", RECORD);
        assert!(matches!(here.revoke("schema"), Err(Refused::NotApproved)));
        here.approve("schema").expect("approve");
        assert!(matches!(
            here.approve("other"),
            Err(Refused::Taken(name)) if name == "schema"
        ));
        here.revoke("schema").expect("revoke");
        assert_eq!(here.found("make test"), None);
        here.approve("other").expect("approve the other");
        here.reject("other").expect("reject an approved one");
        assert_eq!(here.found("make test"), None);
        here.reject("schema").expect("reject");
        assert_eq!(
            here.decision("schema").map(|d| d.state),
            Some(State::Rejected)
        );
        assert_eq!(here.found("make test"), None);
        std::fs::remove_dir_all(&state).expect("clean");
    }

    /// PROCMEM-2, PROCMEM-5. A file that is there and is not a record is refused as one, so the
    /// person is told what a record needs and not that the file is missing.
    #[test]
    fn a_file_that_is_not_a_record_is_refused_as_one() {
        let state = state("not-a-record");
        let here = store(&state, "here");
        let long = format!("---\ncheck: make test\n---\n{}", "x".repeat(MOST_BYTES));
        write(&here, "malformed", "Regenerate the schema first.\n");
        write(&here, "long", &long);
        std::fs::write(here.path("binary"), b"\xff\n").expect("record");
        for name in ["malformed", "long", "binary"] {
            assert!(
                matches!(here.approve(name), Err(Refused::NotARecord)),
                "{name}"
            );
        }
        for name in ["long", "binary"] {
            assert!(
                matches!(here.reject(name), Err(Refused::NotARecord)),
                "{name}"
            );
            assert_eq!(
                command(Some(&here), true, &format!("show {name}")),
                [refusal(name, Refused::NotARecord)]
            );
        }
        assert!(matches!(here.approve("absent"), Err(Refused::Missing)));
        assert!(here.decisions().is_empty());

        write(&here, "grown", RECORD);
        here.approve("grown").expect("approve");
        write(&here, "grown", &long);
        here.reject("grown")
            .expect("reject an approved one that grew");
        assert_eq!(
            here.decision("grown").map(|d| d.state),
            Some(State::Revoked)
        );
        std::fs::remove_dir_all(&state).expect("clean");
    }

    /// PROCMEM-5. A line this version cannot parse may be a decision another version made, and a
    /// file that cannot be read may hold every approval, so neither is lost to a later decision.
    #[test]
    fn a_decision_keeps_the_lines_it_cannot_read() {
        let state = state("unread");
        let here = store(&state, "here");
        write(&here, "schema", RECORD);
        let decisions = state.join(DIRECTORY).join(DECISIONS);
        std::fs::write(&decisions, "{\"state\":\"later\"}\n").expect("decisions");
        here.approve("schema").expect("approve");
        here.revoke("schema").expect("revoke");
        let kept = std::fs::read_to_string(&decisions).expect("kept");
        assert_eq!(kept.lines().next(), Some("{\"state\":\"later\"}"));
        assert_eq!(kept.lines().count(), 2, "{kept}");

        std::fs::write(&decisions, b"\xff\n").expect("not text");
        assert!(matches!(here.approve("schema"), Err(Refused::Io(_))));
        assert_eq!(std::fs::read(&decisions).expect("kept"), b"\xff\n");
        std::fs::remove_dir_all(&state).expect("clean");
    }

    /// PROCMEM-2. A name is one file of the directory, and a link is not a record.
    #[test]
    fn a_name_cannot_leave_the_directory() {
        let state = state("names");
        let here = store(&state, "here");
        std::fs::write(state.join("outside.md"), RECORD).expect("outside");
        for name in ["../outside", "a/b", "", "a.md", ".."] {
            assert!(
                matches!(here.approve(name), Err(Refused::Missing)),
                "{name}"
            );
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(state.join("outside.md"), here.path("linked"))
                .expect("link");
            assert!(matches!(here.approve("linked"), Err(Refused::Missing)));
        }
        std::fs::remove_dir_all(&state).expect("clean");
    }

    /// PROCMEM-5. A session that writes nothing lists and shows, and decides nothing.
    #[test]
    fn a_session_that_writes_nothing_decides_nothing() {
        let state = state("incognito");
        let here = store(&state, "here");
        write(&here, "schema", RECORD);
        for verb in ["approve", "reject", "revoke"] {
            assert_eq!(
                command(Some(&here), false, &format!("{verb} schema")),
                [t!(procedures_incognito).to_string()]
            );
        }
        assert!(here.decisions().is_empty());
        assert_eq!(command(Some(&here), false, "show schema")[1], RECORD);
        assert_eq!(
            command(Some(&here), true, "approve"),
            [t!(procedures_takes).to_string()]
        );
        std::fs::remove_dir_all(&state).expect("clean");
    }
}
