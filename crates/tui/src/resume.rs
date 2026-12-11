//! Picking up a session again.
//!
//! The list to choose from is the Sessions screen (SCREEN-1): `--resume` and `--from-pr` open it over
//! a new session, `/resume` opens it over the one being run, and leaving it by Escape stays in the
//! session. What is here is what a session named outright is checked against before it is carried
//! on, and what is said when it cannot be.

use bravebot_i18n::t;
use bravebot_session::sessions;
use std::path::Path;

/// Why a manifest run cannot be picked up.
///
/// A session is turns over one conversation and a manifest run has none: the planner is never
/// shown a result, so there is nothing for a later turn to continue. The record is written all
/// the same, because what a run produced is worth reading whether or not it can be resumed.
pub fn manifest_note() -> &'static str {
    t!(resume_manifest_run)
}

/// Why `/resume` carried on from no record.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The id is not shaped like a session's name, or names no record of this directory.
    NoSuchSession,
    /// The id is the session being run.
    AlreadyHere,
    /// The record is a manifest run, which has no conversation to continue.
    Manifest,
    /// A running background session holds the record, so a second writer would fork it (BG-9).
    Held,
    /// Another process holds the record, which one process writes at a time (SESSION-38).
    HeldByAnother,
    /// The record runs in a session worktree, which must be resumed from the command line
    /// (WORKTREE-7).
    Worktree { id: String, worktree: String },
}

impl Refusal {
    /// What to say in the transcript. The id typed is never part of it, since it may hold an escape.
    pub fn note(&self) -> String {
        match self {
            Self::NoSuchSession => t!(session_resume_no_such).to_string(),
            Self::AlreadyHere => t!(session_resume_already_here).to_string(),
            Self::Manifest => manifest_note().to_string(),
            Self::Held => t!(session_resume_held_by_background).to_string(),
            Self::HeldByAnother => t!(session_resume_held_by_another_process).to_string(),
            Self::Worktree { id, worktree } => t!(
                session_resume_worktree,
                id = id.as_str(),
                worktree = worktree.as_str()
            ),
        }
    }
}

/// The record `/resume <id>` names, read as `--resume <id>` reads it.
///
/// The id is checked for the shape of a session's name before it reaches a path.
pub fn named(project: &Path, current: &str, typed: &str) -> Result<Box<sessions::Record>, Refusal> {
    if typed == current {
        return Err(Refusal::AlreadyHere);
    }
    sessions::is_a_session_name(typed)
        .then(|| sessions::load(project, typed))
        .flatten()
        .map(Box::new)
        .ok_or(Refusal::NoSuchSession)
        .and_then(|record| continuable(project, record))
}

/// Like [`named`], for the startup picker (`--resume` / `--from-pr`), which is allowed to return
/// to a record that names a worktree (WORKTREE-7).
pub fn named_for_picker(
    project: &Path,
    current: &str,
    typed: &str,
) -> Result<Box<sessions::Record>, Refusal> {
    if typed == current {
        return Err(Refusal::AlreadyHere);
    }
    sessions::is_a_session_name(typed)
        .then(|| sessions::load(project, typed))
        .flatten()
        .map(Box::new)
        .ok_or(Refusal::NoSuchSession)
        .and_then(|record| {
            continuable_with(
                record,
                bravebot_session::jobs::is_running,
                |id| sessions::is_open_elsewhere(project, id),
                true,
            )
        })
}

/// The record, if it is one that can be carried on from: neither a manifest run nor one a running
/// background session or another process holds. The picker refuses the first on Enter; the others
/// are checked here because a record is picked up in this process and not another.
pub fn continuable(
    project: &Path,
    record: Box<sessions::Record>,
) -> Result<Box<sessions::Record>, Refusal> {
    continuable_unless(record, bravebot_session::jobs::is_running, |id| {
        sessions::is_open_elsewhere(project, id)
    })
}

/// [`continuable`], with the questions of whether a running background session holds an id and
/// whether another process does put by the caller, so that the refusals can be reached without
/// either.
pub fn continuable_unless(
    record: Box<sessions::Record>,
    held: impl Fn(&str) -> bool,
    open: impl Fn(&str) -> bool,
) -> Result<Box<sessions::Record>, Refusal> {
    continuable_with(record, held, open, false)
}

fn continuable_with(
    record: Box<sessions::Record>,
    held: impl Fn(&str) -> bool,
    open: impl Fn(&str) -> bool,
    allow_worktree: bool,
) -> Result<Box<sessions::Record>, Refusal> {
    if record.manifest.is_some() {
        return Err(Refusal::Manifest);
    }
    if held(&record.id) {
        return Err(Refusal::Held);
    }
    if !allow_worktree && let Some(worktree) = record.worktree.as_deref() {
        return Err(Refusal::Worktree {
            id: record.id,
            worktree: worktree.to_string(),
        });
    }
    if open(&record.id) {
        return Err(Refusal::HeldByAnother);
    }
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[expect(clippy::expect_used, reason = "tests fail by panicking")]
    fn worktree_record() -> Box<sessions::Record> {
        let record: sessions::Record = serde_json::from_value(serde_json::json!({
            "id": "2026-01-01-wt",
            "directory": "/work",
            "title": "wt session",
            "started": 1,
            "updated": 2,
            "worktree": "w1",
            "conversation": {
                "messages": [],
                "context": "trusted",
                "references": 0,
                "archive": [],
                "measured": 0,
                "asked_to_write": false,
                "plan_mode_told": false,
                "holds": "public",
                "retrieval_cut": 0,
                "left_out": 0,
                "pinned": []
            }
        }))
        .expect("record");
        Box::new(record)
    }

    #[test]
    #[expect(clippy::expect_used, reason = "tests fail by panicking")]
    fn resume_refuses_worktree_record_for_slash_resume_but_allows_picker() {
        let refused = continuable_unless(worktree_record(), |_| false, |_| false)
            .expect_err("/resume must refuse worktree record");
        assert_eq!(
            refused,
            Refusal::Worktree {
                id: "2026-01-01-wt".to_string(),
                worktree: "w1".to_string(),
            }
        );
        assert!(refused.note().contains("bravebot --resume 2026-01-01-wt"));

        let allowed = continuable_with(worktree_record(), |_| false, |_| false, true)
            .expect("startup picker must allow worktree record");
        assert_eq!(allowed.worktree.as_deref(), Some("w1"));
    }
}
