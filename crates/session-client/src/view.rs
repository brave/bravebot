// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the client holds of one session's view, and how an update or a snapshot changes it.
//!
//! The view is a copy of what the bridge sent. Busy state, approval state and row content are
//! never derived here. A view that has ended is the last state received and is not recovered; a
//! view that is resyncing is the last state received before a missed update, until a snapshot
//! replaces it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bravebot_view_wire::{Row, Status};
use serde::Serialize;

use crate::error::ClientError;
use crate::wire::{Pending, Update};

/// Why a view ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    Detached,
    SequenceGap,
    ProtocolError,
    ConnectionLost,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ViewEnd {
    pub reason: EndReason,
    pub detail: String,
}

/// One session's view. Replaced, never changed in place, so a held value stays consistent.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewState {
    pub sequence: u64,
    pub turn: u64,
    /// What a cancel names to stop the turn on screen.
    pub target: u64,
    pub status: Status,
    pub pending: Option<Pending>,
    /// In the order each row first appeared.
    pub rows: Vec<Arc<Row>>,
    /// How many rows before the first in `rows` are not held.
    pub omitted: u64,
    /// The host client that acted last, by the name the person gave it.
    pub actor: Option<String>,
    /// Whether an update was missed and a snapshot has been asked for.
    pub resyncing: bool,
    pub ended: Option<ViewEnd>,
    /// What went past this connection's ceiling, in the host's words, where the host stopped the
    /// connection for this session. The host sends the session's view again when the person
    /// approves it, which replaces the view and so ends the stop.
    pub stopped: Option<Vec<String>>,
}

fn protocol(message: String) -> ClientError {
    ClientError::Protocol(message)
}

fn detached(view: ViewState, status: Status) -> Arc<ViewState> {
    let view = Arc::new(view);
    if status == Status::Detached {
        end(&view, EndReason::Detached, "the session was closed")
    } else {
        view
    }
}

fn repeats_an_id(rows: &[Row]) -> bool {
    let mut seen = HashSet::new();
    !rows.iter().all(|row| seen.insert(row.id))
}

/// Keep at most `retained` rows, the most recent, and count the rest as omitted.
fn bound(mut rows: Vec<Arc<Row>>, omitted: u64, retained: Option<u64>) -> (Vec<Arc<Row>>, u64) {
    let keep = retained
        .and_then(|limit| usize::try_from(limit).ok())
        .unwrap_or(usize::MAX);
    let over = rows.len().saturating_sub(keep);
    if over == 0 {
        return (rows, omitted);
    }
    rows.drain(..over);
    (rows, omitted.saturating_add(over as u64))
}

/// The state a `session.view.initial` event starts from. Sequence 0 is the only valid start.
pub fn start(initial: Update) -> Result<Arc<ViewState>, ClientError> {
    if initial.sequence != 0 {
        return Err(protocol(format!(
            "the initial view has sequence {}, not 0",
            initial.sequence
        )));
    }
    if repeats_an_id(&initial.rows) {
        return Err(protocol("the initial view repeats a row id".to_owned()));
    }
    let status = initial.status;
    let view = ViewState {
        sequence: 0,
        turn: initial.turn,
        target: initial.target,
        status,
        pending: initial.pending,
        rows: initial.rows.into_iter().map(Arc::new).collect(),
        omitted: 0,
        actor: initial.actor,
        resyncing: false,
        ended: None,
        stopped: None,
    };
    Ok(detached(view, status))
}

/// Apply the next update: replace each listed row at its position, or append a new one, and
/// replace every status field. A sequence that is not the next one ends the view. Row ids count
/// from 1, so a row whose id is within `omitted` is one the view does not hold and is left out.
/// The view follows the update's `omitted`, so it holds what a snapshot at the same sequence
/// would, and keeps at most `retained` rows. A view that is resyncing ignores updates, since the
/// snapshot it waits for includes them. A view that does not change is returned as it was.
pub fn apply(view: &Arc<ViewState>, update: Update, retained: Option<u64>) -> Arc<ViewState> {
    if view.ended.is_some() || view.resyncing {
        return view.clone();
    }
    if Some(update.sequence) != view.sequence.checked_add(1) {
        let detail = format!(
            "expected sequence {}, received {}",
            view.sequence + 1,
            update.sequence
        );
        return end(view, EndReason::SequenceGap, detail);
    }
    let omitted = view.omitted.max(update.omitted.unwrap_or(0));
    let mut rows: Vec<Arc<Row>> = view
        .rows
        .iter()
        .filter(|row| row.id > omitted)
        .cloned()
        .collect();
    let mut positions: HashMap<u64, usize> = rows
        .iter()
        .enumerate()
        .map(|(at, row)| (row.id, at))
        .collect();
    for row in update.rows {
        if row.id <= omitted {
            continue;
        }
        match positions.get(&row.id) {
            Some(at) => rows[*at] = Arc::new(row),
            None => {
                positions.insert(row.id, rows.len());
                rows.push(Arc::new(row));
            }
        }
    }
    let (rows, omitted) = bound(rows, omitted, retained);
    let status = update.status;
    let next = ViewState {
        sequence: update.sequence,
        turn: update.turn,
        target: update.target,
        status,
        pending: update.pending,
        rows,
        omitted,
        actor: update.actor,
        resyncing: false,
        ended: None,
        // The host sends nothing of a session this connection is stopped for, and its snapshot
        // when the person approves is what ends the stop, so an update never does.
        stopped: view.stopped.clone(),
    };
    detached(next, status)
}

/// Hold the view as it is, ignoring updates, until a snapshot replaces it.
pub fn await_snapshot(view: &Arc<ViewState>) -> Arc<ViewState> {
    if view.ended.is_some() || view.resyncing {
        return view.clone();
    }
    Arc::new(ViewState {
        resyncing: true,
        ..(**view).clone()
    })
}

/// Replace the whole view with a snapshot. Updates after it continue from its sequence. A
/// snapshot older than the view is refused, since it would undo state already shown.
pub fn apply_snapshot(
    view: &Arc<ViewState>,
    snapshot: Update,
) -> Result<Arc<ViewState>, ClientError> {
    if view.ended.is_some() {
        return Ok(view.clone());
    }
    if snapshot.sequence < view.sequence {
        return Err(protocol(format!(
            "a snapshot at sequence {} arrived after sequence {}",
            snapshot.sequence, view.sequence
        )));
    }
    from_snapshot(snapshot)
}

/// The state a joined session starts from: the snapshot the host sends before its answer.
pub fn from_snapshot(snapshot: Update) -> Result<Arc<ViewState>, ClientError> {
    if repeats_an_id(&snapshot.rows) {
        return Err(protocol("a snapshot repeats a row id".to_owned()));
    }
    let status = snapshot.status;
    let view = ViewState {
        sequence: snapshot.sequence,
        turn: snapshot.turn,
        target: snapshot.target,
        status,
        pending: snapshot.pending,
        rows: snapshot.rows.into_iter().map(Arc::new).collect(),
        omitted: snapshot.omitted.unwrap_or(0),
        actor: snapshot.actor,
        resyncing: false,
        ended: None,
        stopped: None,
    };
    Ok(detached(view, status))
}

/// The view as it was, with the connection stopped for the session: what went past its ceiling is
/// kept until the host sends the view again, which replaces it.
pub fn stop(view: &Arc<ViewState>, widened: Vec<String>) -> Arc<ViewState> {
    Arc::new(ViewState {
        stopped: Some(widened),
        ..(**view).clone()
    })
}

/// End the view at its current state. A view that has ended keeps its first reason.
pub fn end(view: &Arc<ViewState>, reason: EndReason, detail: impl Into<String>) -> Arc<ViewState> {
    if view.ended.is_some() {
        return view.clone();
    }
    Arc::new(ViewState {
        ended: Some(ViewEnd {
            reason,
            detail: detail.into(),
        }),
        ..(**view).clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_view_wire::RowKind;
    use serde_json::json;

    fn row(id: u64, text: &str) -> Row {
        Row {
            id,
            turn: 1,
            kind: RowKind::Narration,
            event: None,
            data: json!(text),
            resolved: false,
        }
    }

    fn update(sequence: u64, rows: Vec<Row>, omitted: Option<u64>) -> Update {
        Update {
            sequence,
            turn: 1,
            target: 1,
            status: Status::Running,
            pending: None,
            rows,
            omitted,
            actor: None,
        }
    }

    fn texts(view: &ViewState) -> Vec<String> {
        view.rows
            .iter()
            .map(|row| row.data.as_str().unwrap_or_default().to_owned())
            .collect()
    }

    #[test]
    fn a_row_is_replaced_at_its_position_and_a_new_one_is_appended() {
        let view = start(update(0, vec![row(1, "a"), row(2, "b")], None)).unwrap();
        let view = apply(&view, update(1, vec![row(1, "A"), row(3, "c")], None), None);
        assert_eq!(texts(&view), ["A", "b", "c"]);
    }

    #[test]
    fn an_update_leaves_a_stop_and_only_a_snapshot_ends_it() {
        let view = start(update(0, vec![row(1, "a")], None)).unwrap();
        let stopped = stop(&view, vec!["the trusted paths".to_owned()]);
        let after = apply(&stopped, update(1, vec![row(2, "b")], None), None);
        assert_eq!(after.stopped, stopped.stopped, "an update ended the stop");
        let snapshot = apply_snapshot(&after, update(1, vec![row(2, "b")], Some(0))).unwrap();
        assert_eq!(snapshot.stopped, None);
    }

    #[test]
    fn a_sequence_that_is_not_the_next_ends_the_view_at_its_last_state() {
        let view = start(update(0, vec![row(1, "a")], None)).unwrap();
        let ended = apply(&view, update(2, vec![row(2, "b")], None), None);
        assert_eq!(
            ended.ended.as_ref().map(|end| end.reason),
            Some(EndReason::SequenceGap)
        );
        assert_eq!(texts(&ended), ["a"]);
        let after = apply(&ended, update(3, vec![row(3, "c")], None), None);
        assert!(Arc::ptr_eq(&after, &ended), "an ended view changed");
    }

    #[test]
    fn the_rows_are_bounded_to_the_most_recent_and_the_rest_counted_as_omitted() {
        let mut view = start(update(0, vec![], None)).unwrap();
        for id in 1..=5 {
            view = apply(
                &view,
                update(id, vec![row(id, &id.to_string())], None),
                Some(3),
            );
        }
        assert_eq!(texts(&view), ["3", "4", "5"]);
        assert_eq!(view.omitted, 2);
        let changed = apply(&view, update(6, vec![row(1, "back")], None), Some(3));
        assert_eq!(
            texts(&changed),
            ["3", "4", "5"],
            "a change to an omitted row brought it back"
        );
    }

    #[test]
    fn the_omitted_count_an_update_carries_is_followed_and_a_lower_one_brings_nothing_back() {
        let view = start(update(0, vec![row(1, "a"), row(2, "b"), row(3, "c")], None)).unwrap();
        let view = apply(&view, update(1, vec![], Some(2)), None);
        assert_eq!((texts(&view), view.omitted), (vec!["c".to_owned()], 2));
        let view = apply(&view, update(2, vec![row(2, "B")], Some(0)), None);
        assert_eq!((texts(&view), view.omitted), (vec!["c".to_owned()], 2));
    }

    #[test]
    fn a_resyncing_view_ignores_updates_and_a_snapshot_replaces_it() {
        let view = start(update(0, vec![row(1, "a")], None)).unwrap();
        let held = await_snapshot(&view);
        assert!(held.resyncing);
        assert!(Arc::ptr_eq(
            &apply(&held, update(1, vec![row(2, "b")], None), None),
            &held
        ));
        let snapshot = update(4, vec![row(3, "c"), row(4, "d")], Some(2));
        let replaced = apply_snapshot(&held, snapshot).unwrap();
        assert_eq!(
            (replaced.sequence, replaced.omitted, replaced.resyncing),
            (4, 2, false)
        );
        assert_eq!(texts(&replaced), ["c", "d"]);
    }

    #[test]
    fn a_snapshot_older_than_the_view_is_refused() {
        let view = start(update(0, vec![], None)).unwrap();
        let view = apply(&view, update(1, vec![], None), None);
        assert!(apply_snapshot(&view, update(0, vec![], Some(0))).is_err());
    }

    #[test]
    fn a_detached_status_ends_the_view_and_a_start_that_is_not_sequence_0_is_refused() {
        let mut detached = update(0, vec![], None);
        detached.status = Status::Detached;
        assert_eq!(
            start(detached)
                .unwrap()
                .ended
                .as_ref()
                .map(|end| end.reason),
            Some(EndReason::Detached)
        );
        assert!(start(update(1, vec![], None)).is_err());
        assert!(start(update(0, vec![row(1, "a"), row(1, "b")], None)).is_err());
    }
}
