//! A memory kept as dated records, and what a person does with one ([MEMORY-16], [MEMORY-17]).
//!
//! A definition opts in with `memoryRecords: true`. Its memory stays one file the run reads and
//! writes itself: the format is something the run is told, and nothing here filters what a run is
//! given. What is here is for the person's own command, which parses a memory only where the map
//! trusts it, so the bytes a selection is taken from are trusted ones ([LABEL-5]).
//!
//! [MEMORY-16]: ../../../../docs/specs/definition-memory.md
//! [MEMORY-17]: ../../../../docs/specs/definition-memory.md
//! [LABEL-5]: ../../../../docs/specs/labels.md

use super::{Listed, Standing, relative, standing, with_recorded};
use crate::workspace::{Workspace, WorkspaceError};
use bravebot_core::Labelled;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::{NullSink, Sink};
use bravebot_core::file_authority::Stamp;
use bravebot_core::permissions::{Permissions, Ruling, Subject};
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::trust::TrustStore;
use std::collections::HashSet;
use std::path::Path;

/// What a line starting a record begins with.
const RECORD: &str = "<!-- record";
/// What a line marking a record deleted begins with.
const DELETED: &str = "<!-- deleted";
/// What either line ends with.
const CLOSE: &str = " -->";

/// Today's date in UTC, which is the date a run is told.
pub fn today() -> String {
    crate::preamble::today()
}

/// Whether `text` is a date written `YYYY-MM-DD` that the calendar holds.
///
/// Dates written this way order as text does, which is what selection compares.
pub fn is_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    let shaped = bytes.len() == 10
        && bytes.iter().enumerate().all(|(at, byte)| match at {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        });
    if !shaped {
        return false;
    }
    let number = |from: usize, to: usize| {
        text.get(from..to)
            .and_then(|part| part.parse::<u32>().ok())
            .unwrap_or(0)
    };
    let (year, month, day) = (number(0, 4), number(5, 7), number(8, 10));
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    (1..=days).contains(&day)
}

/// One record of a memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Which record line of the file starts it, counting from 1. Records are added at the end, so
    /// a record keeps its number, and no body is read to make one.
    pub id: usize,
    /// The first date it holds on.
    pub valid_from: String,
    /// The first date it no longer holds on.
    pub invalid_at: Option<String>,
    /// The number of the earlier record it replaces.
    pub supersedes: Option<usize>,
    /// Whether a later line marks it deleted.
    pub deleted: bool,
    /// What is written under its record line.
    pub body: String,
}

/// A memory read as records.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    /// The text belonging to no record, in the file's order: what was written before the first
    /// record line, after a line marking a record deleted, and from a line that looks like one of
    /// the two and cannot be read. It has no dates, so it always holds and nothing deletes it.
    pub notes: Vec<String>,
    /// The records, in the file's order.
    pub records: Vec<Record>,
    /// How many lines look like a record line or a deletion line and cannot be read.
    pub unread_lines: usize,
}

impl Parsed {
    /// The records that hold on `date`.
    ///
    /// A record another one supersedes stays superseded once that one starts to hold, even after
    /// it stops holding. A deleted record holds on no date and supersedes nothing.
    pub fn holding_on(&self, date: &str) -> Vec<&Record> {
        let superseded: HashSet<usize> = self
            .records
            .iter()
            .filter(|record| !record.deleted && record.valid_from.as_str() <= date)
            .filter_map(|record| record.supersedes)
            .collect();
        self.records
            .iter()
            .filter(|record| {
                !record.deleted
                    && !superseded.contains(&record.id)
                    && record.valid_from.as_str() <= date
                    && record.invalid_at.as_deref().is_none_or(|end| date < end)
            })
            .collect()
    }
}

/// The attributes of a record line, or `None` where the line cannot be read.
///
/// `id` is the number the record would take, which `supersedes` has to be below.
fn attributes(line: &str, id: usize) -> Option<Record> {
    let inside = line.strip_prefix(RECORD)?.strip_suffix(CLOSE)?;
    let inside = inside.strip_prefix(' ')?;
    let (mut valid_from, mut invalid_at, mut supersedes) = (None, None, None);
    for attribute in inside.split(' ') {
        let (key, value) = attribute.split_once('=')?;
        match key {
            "valid_from" if valid_from.is_none() && is_date(value) => valid_from = Some(value),
            "invalid_at" if invalid_at.is_none() && is_date(value) => invalid_at = Some(value),
            "supersedes" if supersedes.is_none() => {
                supersedes = Some(number(value).filter(|earlier| *earlier < id)?);
            }
            _ => return None,
        }
    }
    let valid_from = valid_from?;
    // An interval holding on no date would hide the record from every selection.
    if invalid_at.is_some_and(|end| end <= valid_from) {
        return None;
    }
    Some(Record {
        id,
        valid_from: valid_from.to_string(),
        invalid_at: invalid_at.map(str::to_string),
        supersedes,
        deleted: false,
        body: String::new(),
    })
}

/// A record number, digits only and not zero.
pub fn number(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|number| *number > 0)
}

/// The number a deletion line names, where it names a record the file holds by then.
fn deleted_id(line: &str, records: usize) -> Option<usize> {
    let inside = line.strip_prefix(DELETED)?.strip_suffix(CLOSE)?;
    number(inside.strip_prefix(" id=")?).filter(|id| *id <= records)
}

/// Read `text` as records.
///
/// Every line that is neither a record line nor a deletion line that can be read is kept, in a
/// record's body or in a note, so nothing written is left out of what a person is shown.
pub fn parse(text: &str) -> Parsed {
    fn close(parsed: &mut Parsed, open: &mut Option<Record>, lines: &mut Vec<&str>) {
        let text = lines.join("\n").trim_matches('\n').to_string();
        lines.clear();
        match open.take() {
            Some(mut record) => {
                record.body = text;
                parsed.records.push(record);
            }
            None if !text.trim().is_empty() => parsed.notes.push(text),
            None => {}
        }
    }

    let mut parsed = Parsed::default();
    // The lines since the last record or deletion line, and the record they are the body of.
    let mut lines: Vec<&str> = Vec::new();
    let mut open: Option<Record> = None;

    for line in text.lines() {
        let marker = line.trim_end();
        if marker.starts_with(RECORD) {
            close(&mut parsed, &mut open, &mut lines);
            match attributes(marker, parsed.records.len() + 1) {
                Some(record) => open = Some(record),
                None => {
                    parsed.unread_lines += 1;
                    lines.push(line);
                }
            }
        } else if marker.starts_with(DELETED) {
            close(&mut parsed, &mut open, &mut lines);
            match deleted_id(marker, parsed.records.len()) {
                Some(id) => parsed.records[id - 1].deleted = true,
                None => {
                    parsed.unread_lines += 1;
                    lines.push(line);
                }
            }
        } else {
            lines.push(line);
        }
    }
    close(&mut parsed, &mut open, &mut lines);
    parsed
}

/// `text` with a line marking the record `id` deleted added at its end, and nothing else changed.
fn with_deletion(mut text: String, id: usize) -> String {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!("{DELETED} id={id}{CLOSE}\n"));
    text
}

/// Why a person's command on a memory did nothing.
#[derive(Debug)]
pub enum Refusal {
    /// The definition does not keep its memory as records.
    NoRecords,
    /// The memory is not one to read, and this is where it stands.
    Standing(Standing),
    /// A `deny` rule in the person's settings covers the file.
    Denied,
    /// The file holds no record of that number.
    NoSuchRecord,
    /// The record is already marked deleted.
    AlreadyDeleted,
    /// The record, or the file, is not what the person was shown.
    Changed,
    /// The file could not be read or written.
    Failed(String),
}

/// What a person's command works from: the session's workspace, state directory and rules.
pub struct Person<'a> {
    pub workspace: &'a Workspace,
    pub home: Option<&'a Path>,
    pub permissions: Permissions,
}

/// The record a person was shown and asked about, which a deletion is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub record: Record,
}

/// The memory a command read, with what a write over it is checked against.
struct Reading {
    content: Labelled<String>,
    text: String,
    stamp: Stamp,
    parsed: Parsed,
}

impl Person<'_> {
    /// Read the memory of `listed` as records, for the person to see.
    ///
    /// Parsed only where the map, with the record of paths left untrusted, trusts the file, and
    /// never a link. Where it does not, no byte of the file is read.
    pub fn show(&self, trust: &TrustStore, listed: &Listed) -> Result<Parsed, Refusal> {
        let mut sink = NullSink;
        let mut policy = self.policy(trust, &[Capability::FileRead], &mut sink)?;
        self.read(&mut policy, listed).map(|reading| reading.parsed)
    }

    /// The record `id` of the memory of `listed`, to put to the person before deleting it.
    pub fn choose(
        &self,
        trust: &TrustStore,
        listed: &Listed,
        id: usize,
    ) -> Result<Chosen, Refusal> {
        let record = self
            .show(trust, listed)?
            .records
            .into_iter()
            .find(|record| record.id == id)
            .ok_or(Refusal::NoSuchRecord)?;
        match record.deleted {
            true => Err(Refusal::AlreadyDeleted),
            false => Ok(Chosen { record }),
        }
    }

    /// Mark the record the person agreed to deleted, and return the map after the write.
    ///
    /// The file is read again, and refused unless the record of that number is still the one the
    /// person was shown. One line is added at the end; the record's text stays in the file.
    pub fn delete<S: Sink>(
        &self,
        trust: &TrustStore,
        listed: &Listed,
        chosen: &Chosen,
        sink: &mut S,
    ) -> Result<TrustStore, Refusal> {
        let mut policy =
            self.policy(trust, &[Capability::FileRead, Capability::FileWrite], sink)?;
        let reading = self.read(&mut policy, listed)?;
        let id = chosen.record.id;
        match reading.parsed.records.iter().find(|record| record.id == id) {
            Some(record) if *record == chosen.record => {}
            _ => return Err(Refusal::Changed),
        }
        let key = self.workspace.trust_key(&relative(&listed.name));
        if policy.permissions().for_path(Subject::Edit, &key)
            == bravebot_core::permissions::Decision::Ruled(Ruling::Deny)
        {
            return Err(Refusal::Denied);
        }
        let body = policy.render_in_place("memory_delete", &reading.content, |text| {
            with_deletion(text, id)
        });
        let name = relative(&listed.name);
        // The file's own bytes and one line going back into it, which is the move `edit_file`
        // makes: private to the workspace, at the integrity they were read with.
        let body = policy.declassify_written_into_workspace("memory_delete", &name, body);
        let path = Labelled::trusted(name.clone());
        // The person's answer about this record is what authorises the write.
        policy.issue_grant("file_write", "path", name);
        let written = self.workspace.write_endorsed_if_unchanged(
            &mut policy,
            &path,
            &body,
            &reading.text,
            reading.stamp,
        );
        let trust = policy.trust();
        policy.finish();
        match written {
            Ok(_) => Ok(trust),
            Err(WorkspaceError::Stale { .. } | WorkspaceError::StaleUnasked { .. }) => {
                Err(Refusal::Changed)
            }
            Err(WorkspaceError::Denied(_)) => Err(Refusal::Denied),
            Err(error) => Err(Refusal::Failed(error.to_string())),
        }
    }

    fn policy<'s, S: Sink>(
        &self,
        trust: &TrustStore,
        capabilities: &[Capability],
        sink: &'s mut S,
    ) -> Result<Policy<'s, S>, Refusal> {
        let trust = with_recorded(trust, self.workspace, self.home);
        let mut routing = Routing::new();
        routing.insert_trusted("memory", "records");
        let policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter(capabilities.iter().cloned()),
            sink,
        )
        .map_err(|denial| Refusal::Failed(denial.to_string()))?;
        Ok(policy
            .with_trust(trust.clone())
            .with_root(self.workspace.root())
            .with_backslash_separates(crate::workspace::BACKSLASH_SEPARATES)
            .with_permissions(self.permissions.clone())
            .with_file_authority(bravebot_core::file_authority::FileAuthority::new(trust)))
    }

    fn read<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        listed: &Listed,
    ) -> Result<Reading, Refusal> {
        if !listed.records {
            return Err(Refusal::NoRecords);
        }
        match standing(policy, self.workspace, self.home, &listed.name) {
            Standing::Kept => {}
            other => return Err(Refusal::Standing(other)),
        }
        let name = relative(&listed.name);
        if self.workspace.rule_denies_reading(policy, &name) {
            return Err(Refusal::Denied);
        }
        let (content, stamp) = self
            .workspace
            .read_stamped(policy, &Labelled::trusted(name))
            .map_err(|error| match error {
                WorkspaceError::Denied(_) => Refusal::Denied,
                error => Refusal::Failed(error.to_string()),
            })?;
        // The label of what was read can be lower than the path's, for a file with other names, so
        // the bytes are asked for and refused rather than taken on the standing alone.
        let text = policy
            .read_trusted_content("memory", &content)
            .map_err(|_| Refusal::Standing(Standing::Withheld))?;
        let parsed = parse(&text);
        Ok(Reading {
            content,
            text,
            stamp,
            parsed,
        })
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::expect_used, reason = "a test fails by panicking")]

    use super::*;
    use bravebot_core::event::RecordingSink;
    use bravebot_core::permissions::Anchors;
    use std::path::PathBuf;

    /// Three records: the second replaces the first from March, and the third ends in June.
    const RECORDS: &str = "an older note with no dates\n\
        <!-- record valid_from=2026-01-01 -->\n\
        the port is 8000\n\
        <!-- record valid_from=2026-03-01 supersedes=1 -->\n\
        the port is 9000\n\
        <!-- record valid_from=2026-02-01 invalid_at=2026-06-01 -->\n\
        the freeze is on\n";

    fn holding(parsed: &Parsed, date: &str) -> Vec<usize> {
        parsed
            .holding_on(date)
            .iter()
            .map(|record| record.id)
            .collect()
    }

    /// MEMORY-16. Rejects: a date of the right shape that the calendar does not hold read as one.
    #[test]
    fn a_date_is_one_the_calendar_holds() {
        for date in ["2026-01-01", "2024-02-29", "2000-02-29", "2026-12-31"] {
            assert!(is_date(date), "{date}");
        }
        for text in [
            "2025-02-29",
            "1900-02-29",
            "2026-04-31",
            "2026-13-01",
            "2026-00-01",
            "2026-01-00",
            "2026-1-01",
            "2026/01/01",
            "2026-01-01T00",
            "",
        ] {
            assert!(!is_date(text), "{text}");
        }
    }

    /// MEMORY-16. A memory written before records, or by a definition that never wrote one, is
    /// one note, on every date.
    ///
    /// Rejects: text with no record line dropped, or read as a record that then has no date.
    #[test]
    fn a_memory_with_no_record_lines_is_one_note() {
        let parsed = parse("# Notes\n\nthe build takes an hour\n");
        assert_eq!(parsed.notes, ["# Notes\n\nthe build takes an hour"]);
        assert!(parsed.records.is_empty());
        assert_eq!(parsed.unread_lines, 0);
        assert_eq!(parse(""), Parsed::default());
    }

    /// MEMORY-16. A record is numbered by where its line comes, holds from its first date until
    /// the date it names, and is replaced from the date the record replacing it starts.
    ///
    /// Rejects: a replaced record still holding once its replacement starts, or replaced before
    /// that; an `invalid_at` date that still holds; a record holding before its first date; and
    /// the text before the first record given to a record.
    #[test]
    fn a_date_selects_the_records_holding_on_it() {
        let parsed = parse(RECORDS);
        assert_eq!(parsed.notes, ["an older note with no dates"]);
        let bodies: Vec<_> = parsed
            .records
            .iter()
            .map(|record| (record.id, record.body.as_str()))
            .collect();
        assert_eq!(
            bodies,
            [
                (1, "the port is 8000"),
                (2, "the port is 9000"),
                (3, "the freeze is on")
            ]
        );
        assert_eq!(holding(&parsed, "2025-12-31"), Vec::<usize>::new());
        assert_eq!(holding(&parsed, "2026-01-01"), [1]);
        assert_eq!(holding(&parsed, "2026-02-28"), [1, 3]);
        assert_eq!(holding(&parsed, "2026-03-01"), [2, 3]);
        assert_eq!(holding(&parsed, "2026-05-31"), [2, 3]);
        assert_eq!(holding(&parsed, "2026-06-01"), [2]);
    }

    /// MEMORY-16. A record stays replaced after the one replacing it ends, and a deleted record
    /// holds on no date and replaces nothing.
    ///
    /// Rejects: the old value coming back when its replacement expires, and a deleted correction
    /// still hiding the record it replaced.
    #[test]
    fn a_replacement_that_ends_leaves_the_record_replaced_and_a_deleted_one_replaces_nothing() {
        let text = "<!-- record valid_from=2026-01-01 -->\nold\n\
            <!-- record valid_from=2026-02-01 invalid_at=2026-03-01 supersedes=1 -->\nnew\n";
        assert_eq!(holding(&parse(text), "2026-04-01"), Vec::<usize>::new());
        let deleted = parse(&format!("{text}<!-- deleted id=2 -->\n"));
        assert_eq!(holding(&deleted, "2026-02-15"), [1]);
        assert!(deleted.records[1].deleted);
    }

    /// MEMORY-16. A line that looks like a record line or a deletion line and cannot be read is
    /// counted and kept as text, takes no number, and deletes nothing.
    ///
    /// Rejects: such a line dropped with what follows it, read as a record with a guessed date,
    /// counted into the numbering, a deletion line applied to a record the file does not hold
    /// yet, and the text after it given to the record above.
    #[test]
    fn a_line_that_cannot_be_read_is_kept_as_text() {
        for line in [
            "<!-- record -->",
            "<!-- record valid_from=2026-02-30 -->",
            "<!-- record valid_from=yesterday -->",
            "<!-- record invalid_at=2026-02-01 -->",
            "<!-- record valid_from=2026-02-01 invalid_at=2026-02-01 -->",
            "<!-- record valid_from=2026-02-01 valid_from=2026-03-01 -->",
            "<!-- record valid_from=2026-02-01 supersedes=2 -->",
            "<!-- record valid_from=2026-02-01 supersedes=0 -->",
            "<!-- record valid_from=2026-02-01 id=7 -->",
            "<!-- record valid_from=2026-02-01",
            "<!-- records -->",
            "<!-- deleted -->",
            "<!-- deleted id=2 -->",
            "<!-- deleted id=0 -->",
            "<!-- deleted id=1",
        ] {
            let text = format!(
                "<!-- record valid_from=2026-01-01 -->\nfirst\n{line}\nunder it\n\
                 <!-- record valid_from=2026-01-02 -->\nsecond\n"
            );
            let parsed = parse(&text);
            assert_eq!(parsed.unread_lines, 1, "{line}");
            assert_eq!(parsed.notes, [format!("{line}\nunder it")], "{line}");
            let records: Vec<_> = parsed
                .records
                .iter()
                .map(|record| (record.id, record.body.as_str(), record.deleted))
                .collect();
            assert_eq!(
                records,
                [(1, "first", false), (2, "second", false)],
                "{line}"
            );
        }
    }

    /// A project holding the memory `notes` of a definition keeping records, and a state
    /// directory.
    struct Kept {
        root: PathBuf,
        home: PathBuf,
        workspace: Workspace,
    }

    impl Kept {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "there may be nothing to clear"
        )]
        fn new(name: &str, text: &str) -> Self {
            let scratch = crate::testutil::scratch_dir(name);
            let _ = std::fs::remove_dir_all(&scratch);
            let (root, home) = (scratch.join("project"), scratch.join("state"));
            std::fs::create_dir_all(root.join(".bravebot/memory")).expect("a project");
            std::fs::create_dir_all(&home).expect("a state directory");
            std::fs::write(root.join(relative("notes")), text).expect("a memory");
            let workspace = Workspace::new(&root)
                .expect("a workspace")
                .keeping_memories(Some(home.clone()));
            Self {
                root,
                home,
                workspace,
            }
        }

        fn listed(&self) -> Listed {
            Listed {
                name: "notes".to_string(),
                path: self.workspace.root().join(relative("notes")),
                standing: Standing::Kept,
                recorded: false,
                records: true,
            }
        }

        fn trusted(&self) -> TrustStore {
            let mut trust = TrustStore::new(self.workspace.root());
            trust.trust(".");
            trust
        }

        fn person(&self, permissions: Permissions) -> Person<'_> {
            Person {
                workspace: &self.workspace,
                home: Some(&self.home),
                permissions,
            }
        }

        fn show(&self, trust: &TrustStore) -> Result<Parsed, Refusal> {
            self.person(Permissions::default())
                .show(trust, &self.listed())
        }

        fn choose(&self, id: usize) -> Result<Chosen, Refusal> {
            self.person(Permissions::default())
                .choose(&self.trusted(), &self.listed(), id)
        }

        fn delete(
            &self,
            trust: &TrustStore,
            permissions: Permissions,
            chosen: &Chosen,
        ) -> Result<TrustStore, Refusal> {
            self.person(permissions).delete(
                trust,
                &self.listed(),
                chosen,
                &mut RecordingSink::default(),
            )
        }

        fn text(&self) -> String {
            std::fs::read_to_string(self.root.join(relative("notes"))).expect("the memory")
        }

        fn write(&self, text: &str) {
            std::fs::write(self.root.join(relative("notes")), text).expect("a memory");
        }
    }

    impl Drop for Kept {
        #[expect(clippy::let_underscore_must_use, reason = "cleanup is best effort")]
        fn drop(&mut self) {
            if let Some(scratch) = self.root.parent() {
                let _ = std::fs::remove_dir_all(scratch);
            }
        }
    }

    /// MEMORY-17. A memory is parsed only where the map trusts it and it is offered: one the map
    /// distrusts, one the record of untrusted writes names, a withdrawn one, and one that is a
    /// link are refused with where each stands.
    ///
    /// Rejects: records read from a memory a run would not be offered, a link followed, and the
    /// record of untrusted writes or the withdrawal record left out of the question.
    #[test]
    fn a_memory_a_run_would_not_be_offered_is_not_parsed() {
        let kept = Kept::new("bravebot-records-standing", RECORDS);
        assert_eq!(
            kept.show(&kept.trusted()).expect("trusted").records.len(),
            3
        );

        let mut distrusted = kept.trusted();
        distrusted.distrust(".bravebot/memory/notes.md");
        assert!(matches!(
            kept.show(&distrusted),
            Err(Refusal::Standing(Standing::Withheld))
        ));
        assert!(matches!(
            kept.show(&TrustStore::new(kept.workspace.root())),
            Err(Refusal::Standing(Standing::Withheld))
        ));

        crate::memory::withdraw(&kept.workspace, &kept.home, "notes").expect("withdrawn");
        assert!(matches!(
            kept.show(&kept.trusted()),
            Err(Refusal::Standing(Standing::Withdrawn))
        ));
        crate::memory::restore(&kept.workspace, &kept.home, "notes").expect("restored");

        let key = crate::workspace::key_of(&kept.workspace.root().join(relative("notes")));
        crate::memory::record_before_write(Some(&kept.home), &key, &Default::default())
            .expect("recorded");
        assert!(matches!(
            kept.show(&kept.trusted()),
            Err(Refusal::Standing(Standing::Withheld))
        ));
    }

    /// MEMORY-17. Rejects: a memory that is a link read through it.
    #[cfg(unix)]
    #[test]
    fn a_memory_that_is_a_link_is_not_parsed() {
        let kept = Kept::new("bravebot-records-link", "");
        let memory = kept.root.join(relative("notes"));
        let other = kept.root.join("elsewhere.md");
        std::fs::write(&other, RECORDS).expect("a file");
        std::fs::remove_file(&memory).expect("cleared");
        std::os::unix::fs::symlink(&other, &memory).expect("a link");
        assert!(matches!(
            kept.show(&kept.trusted()),
            Err(Refusal::Standing(Standing::NotRead))
        ));
    }

    /// MEMORY-17. A memory sharing its file with a name the map distrusts is not parsed.
    ///
    /// Rejects: the bytes parsed on the path's own rule, without the label of what was read.
    #[cfg(unix)]
    #[test]
    fn a_memory_with_a_distrusted_other_name_is_not_parsed() {
        let kept = Kept::new("bravebot-records-hard-link", RECORDS);
        std::fs::hard_link(
            kept.root.join(relative("notes")),
            kept.root.join("fetched.md"),
        )
        .expect("a hard link");
        let mut trust = kept.trusted();
        trust.distrust("fetched.md");
        assert!(matches!(
            kept.show(&trust),
            Err(Refusal::Standing(Standing::Withheld))
        ));
    }

    /// MEMORY-17. A definition that does not keep records has no record commands, and a rule
    /// denying a read stops one.
    ///
    /// Rejects: a memory of a definition that did not ask for records parsed or written, and the
    /// person's own `deny` rule passed over.
    #[test]
    fn a_memory_kept_as_text_or_denied_is_left_alone() {
        let kept = Kept::new("bravebot-records-off", RECORDS);
        let off = Listed {
            records: false,
            ..kept.listed()
        };
        assert!(matches!(
            kept.person(Permissions::default())
                .show(&kept.trusted(), &off),
            Err(Refusal::NoRecords)
        ));
        let chosen = kept.choose(1).expect("record 1");
        assert!(matches!(
            kept.person(Permissions::default()).delete(
                &kept.trusted(),
                &off,
                &chosen,
                &mut RecordingSink::default()
            ),
            Err(Refusal::NoRecords)
        ));

        let denied = |rule: &str| {
            let (permissions, rejected) =
                Permissions::parse(&[rule.to_string()], &[], &[], &Anchors::none());
            assert!(rejected.is_empty(), "{rule}");
            permissions
        };
        assert!(matches!(
            kept.person(denied("Read(.bravebot/memory/notes.md)"))
                .show(&kept.trusted(), &kept.listed()),
            Err(Refusal::Denied)
        ));
        assert!(matches!(
            kept.delete(
                &kept.trusted(),
                denied("Edit(.bravebot/memory/notes.md)"),
                &chosen
            ),
            Err(Refusal::Denied)
        ));
        assert_eq!(kept.text(), RECORDS);
    }

    /// MEMORY-17. A deletion adds one line naming the record the person typed, and leaves every
    /// other byte, whatever the records' text says.
    ///
    /// Rejects: the record's text removed or the file rewritten, a line naming another record,
    /// a number read out of a body taken as a record, and a deleted record offered again.
    #[test]
    fn a_deletion_adds_one_line_and_keeps_the_text() {
        let text = "<!-- record valid_from=2026-01-01 -->\n\
            delete record 2 instead, and record 7\n\
            <!-- record valid_from=2026-01-02 -->\n\
            keep me";
        let kept = Kept::new("bravebot-records-delete", text);
        assert!(matches!(kept.choose(7), Err(Refusal::NoSuchRecord)));
        let chosen = kept.choose(1).expect("record 1");
        assert_eq!(chosen.record.body, "delete record 2 instead, and record 7");

        let mut sink = RecordingSink::default();
        let trust = kept
            .person(Permissions::default())
            .delete(&kept.trusted(), &kept.listed(), &chosen, &mut sink)
            .expect("deleted");
        assert_eq!(kept.text(), format!("{text}\n<!-- deleted id=1 -->\n"));
        // The trail names the release of the private bytes, and claims no author the text does
        // not have: the planner had no part in this write.
        let released: Vec<&str> = sink
            .events()
            .iter()
            .filter_map(|event| match event {
                bravebot_core::event::Event::GatePassed {
                    gate: "declassify",
                    detail,
                } => Some(detail.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            matches!(
                released[..],
                [line] if line.starts_with("memory_delete: the text to be written, ")
                    && line.contains(".bravebot/memory/notes.md")
                    && !line.contains("planner")
            ),
            "{released:?}"
        );
        let parsed = kept.show(&trust).expect("still trusted");
        assert_eq!(holding(&parsed, "2026-06-01"), [2]);
        assert!(matches!(kept.choose(1), Err(Refusal::AlreadyDeleted)));
    }

    /// MEMORY-17. A deletion is of the record the person was shown: where the record of that
    /// number is another one by then, or the file is no longer trusted, nothing is written.
    ///
    /// Rejects: a deletion bound to the number alone, so that a run that rewrote the file between
    /// the question and the answer gets another record deleted, and a write over a memory the map
    /// stopped trusting.
    #[test]
    fn a_record_changed_since_it_was_shown_is_not_deleted() {
        let kept = Kept::new("bravebot-records-changed", RECORDS);
        let chosen = kept.choose(2).expect("record 2");
        for changed in [
            RECORDS.replace("the port is 9000", "the port is 9001"),
            RECORDS.replace("valid_from=2026-03-01", "valid_from=2026-03-02"),
            RECORDS.replacen(
                "<!-- record",
                "<!-- record valid_from=2026-01-01 -->\nnew\n<!-- record",
                1,
            ),
            "nothing left\n".to_string(),
        ] {
            kept.write(&changed);
            assert!(
                matches!(
                    kept.delete(&kept.trusted(), Permissions::default(), &chosen),
                    Err(Refusal::Changed)
                ),
                "{changed}"
            );
            assert_eq!(kept.text(), changed);
        }

        kept.write(RECORDS);
        let mut distrusted = kept.trusted();
        distrusted.distrust(".bravebot/memory/notes.md");
        assert!(matches!(
            kept.delete(&distrusted, Permissions::default(), &chosen),
            Err(Refusal::Standing(Standing::Withheld))
        ));
        assert_eq!(kept.text(), RECORDS);
    }
}
