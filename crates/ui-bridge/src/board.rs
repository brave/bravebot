// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The projection of a board that the desktop can inspect (DELEGATE-53).
//!
//! A worker owns the conversation mutex for its entire turn. Keep the safe view and
//! the driver's control handle together under their own short-lived lock. No request
//! here waits for a worker to return from a model call or answer a question.

use bravebot_core::board::{Snapshot, Target, Wait};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub(crate) struct Live(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    sequence: u64,
    running: bool,
    board: Option<View>,
}

struct View {
    id: String,
    snapshot: Snapshot,
    swarm: bool,
    limit: u32,
}

impl State {
    fn current(&self) -> Value {
        let Some(view) = &self.board else {
            return Value::Null;
        };
        let target = view.snapshot.target.get();
        let retry: Vec<_> = view
            .snapshot
            .retries()
            .map(|item| item.id().to_owned())
            .collect();
        let groups = view.snapshot.groups.each_ref().map(|group| {
            let tasks: Vec<_> = group.tasks.iter().map(|task| {
                let waiting = match &task.waiting {
                    None => Value::Null,
                    Some(Wait::Slot) => json!("slot"),
                    Some(Wait::Dependencies { unfinished, blocked_by }) => {
                        json!({"unfinished": unfinished, "blockedBy": blocked_by})
                    }
                };
                json!({
                    "id": task.id, "delegate": task.delegate.map(|id| id.to_string()),
                    "elapsedMillis": task.elapsed.as_millis(), "waiting": waiting,
                    "dependencies": task.dependencies,
                    "previous": task.previous.iter().map(|status| status.as_str()).collect::<Vec<_>>(),
                    "retryEligible": view.swarm && retry.contains(&task.id),
                    "requiresAcceptance": task.requires_acceptance,
                    "timingAvailable": task.delegate.is_some(),
                })
            }).collect();
            json!({"status": group.status.as_str(), "count": group.count(), "tasks": tasks})
        });
        json!({
            "boardId": view.id, "sequence": self.sequence, "target": target, "limit": view.limit,
            "swarm": view.swarm, "controls": view.swarm, "groups": groups,
        })
    }

    fn target(&self, id: &str, sequence: u64) -> Option<Target> {
        let view = self.board.as_ref()?;
        (view.swarm && view.id == id && self.sequence == sequence)
            .then(|| view.snapshot.target.clone())
    }
}

impl Live {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn current(&self) -> Value {
        self.lock().current()
    }

    pub(crate) fn observe(&self, snapshot: Snapshot, swarm: bool, limit: u32) -> Value {
        self.update(snapshot, swarm, limit, |_| Value::Null)
    }

    /// Even a clear is ordered, so a delayed read cannot resurrect the old view.
    pub(crate) fn event(&self, snapshot: Snapshot, swarm: bool, limit: u32) -> Value {
        self.update(
            snapshot,
            swarm,
            limit,
            |sequence| json!({"groups": [], "sequence": sequence}),
        )
    }

    /// An append keeps the same target. A replacement or a restored conversation has a
    /// fresh one, even if the graph and all visible task IDs happen to be identical.
    fn update(
        &self,
        snapshot: Snapshot,
        swarm: bool,
        limit: u32,
        empty: impl FnOnce(u64) -> Value,
    ) -> Value {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let mut state = self.lock();
        state.sequence += 1;
        if snapshot.groups.iter().all(|group| group.tasks.is_empty()) {
            state.board = None;
            return empty(state.sequence);
        }
        let id = match &state.board {
            Some(view) if view.snapshot.target.same_board(&snapshot.target) => view.id.clone(),
            _ => format!("board-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed)),
        };
        state.board = Some(View {
            id,
            snapshot,
            swarm,
            limit,
        });
        state.current()
    }

    pub(crate) fn target(&self, id: &str, sequence: u64) -> Option<Target> {
        self.lock().target(id, sequence)
    }

    /// Keep turn ownership and target changes under one lock. A live edit cannot
    /// slip past the turn's final snapshot and become an unsaved idle change.
    pub(crate) fn set_running(&self, running: bool) {
        self.lock().running = running;
    }

    pub(crate) fn set_target(
        &self,
        id: &str,
        sequence: u64,
        count: usize,
        running: bool,
    ) -> Option<Value> {
        if count > bravebot_core::board::MOST_TASKS {
            return None;
        }
        let mut state = self.lock();
        if state.running != running {
            return None;
        }
        state.target(id, sequence)?.set(count);
        state.sequence += 1;
        Some(state.current())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_core::board::{Board, Declared};

    fn task(id: &str) -> Declared {
        Declared {
            id: id.into(),
            title: "secret title".into(),
            instruction: "secret words".into(),
            dependencies: Vec::new(),
            kind: "reader".into(),
            isolation: None,
        }
    }

    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn views_are_ordered_and_only_the_current_target_may_change() {
        let live = Live::default();
        assert!(live.current().is_null());
        let board = Board::declare(vec![task("a")]).expect("board");
        let first = live.observe(board.snapshot(), true, 4);
        let id = first["boardId"].as_str().expect("identity");
        assert_eq!(first["sequence"], 1);
        assert!(!first.to_string().contains("secret"));
        let other = Live::default();
        other.observe(
            Board::declare(vec![task("a")]).expect("board").snapshot(),
            true,
            4,
        );
        assert!(other.target(id, 1).is_none());
        let appended = board.appended(1, vec![task("b")]).expect("append");
        let second = live.observe(appended.snapshot(), true, 4);
        assert_eq!(second["boardId"], id);
        assert_eq!(second["sequence"], 2);
        assert!(live.set_target(id, 1, 0, false).is_none());
        assert!(live.set_target(id, 2, 65, false).is_none());
        assert_eq!(board.target(), 64);
        let held = live.set_target(id, 2, 0, false).expect("hold");
        assert_eq!(held["target"], 0);
        assert_eq!(held["sequence"], 3);
        assert_eq!(appended.target(), 0);
        let disabled = live.observe(appended.snapshot(), false, 4);
        assert_eq!(disabled["controls"], false);
        assert!(live.set_target(id, 4, 1, false).is_none());
        let replacement = Board::declare(vec![task("a")]).expect("replacement");
        assert_ne!(live.observe(replacement.snapshot(), true, 4)["boardId"], id);
        assert!(live.set_target(id, 5, 1, false).is_none());
        assert!(live.observe(Board::default().snapshot(), true, 4).is_null());
        assert!(live.current().is_null());
    }
}
