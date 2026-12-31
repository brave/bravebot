//! The entries of a `spawn_agent` call that wait for an earlier entry of the same call
//! (DELEGATE-74).
//!
//! Every fact held here is the driver's own: the positions the call named, the numbers the kernel
//! gave the delegates, and whether each dependency finished, taken from its end event. A report is
//! held with its label and carried to the delegate that waits for it, and is never read.

use bravebot_core::delegate::DelegateId;
use bravebot_core::value::Labelled;
use serde_json::Value;

use crate::report::CallId;
use std::cell::RefCell;
use std::rc::Rc;

/// One call's state, held by the turn and by the batch of each delegate of the call. Never saved.
pub(crate) type Shared = Rc<RefCell<Call>>;

/// One call with entries that wait.
#[derive(Debug)]
pub(crate) struct Call {
    /// The planner's own arguments, read again when a waiting entry starts, so its kind, model,
    /// budget and checkout come from the call and from nothing a delegate reported.
    arguments: Value,
    /// The id dispatch gave that call, so a delegate started later is shown under it.
    spawned_by: Option<CallId>,
    wake_after: usize,
    /// The delegate started for each entry, in the order of `each`.
    ids: Vec<Option<DelegateId>>,
    waiting: Vec<Waiting>,
    /// The delegates whose finishing released another entry, which `wake_after` does not count.
    released: Vec<DelegateId>,
    /// How many entries were taken out without starting.
    dropped: usize,
}

/// An entry not yet started: its position, the position it waits for, and that entry's report
/// once it has finished.
#[derive(Debug)]
struct Waiting {
    at: usize,
    after: usize,
    report: Option<Labelled<String>>,
}

/// A waiting entry whose dependency has finished.
pub(crate) struct Ready {
    pub(crate) at: usize,
    pub(crate) arguments: Value,
    pub(crate) spawned_by: Option<CallId>,
    /// The delegate it waited for, and what that delegate reported.
    pub(crate) from: DelegateId,
    pub(crate) report: Labelled<String>,
    /// How many entries of its call have not started, this one included.
    pub(crate) unstarted: usize,
}

impl Call {
    /// `started` is the delegate of each entry that started at once, by position, and `waiting`
    /// the `(entry, dependency)` positions of the rest in order, each dependency earlier than its
    /// entry and either started or waiting itself.
    pub(crate) fn new(
        arguments: Value,
        spawned_by: Option<CallId>,
        wake_after: usize,
        entries: usize,
        started: &[(usize, DelegateId)],
        waiting: &[(usize, usize)],
    ) -> Self {
        let mut ids = vec![None; entries];
        for (at, id) in started {
            if let Some(slot) = ids.get_mut(*at) {
                *slot = Some(*id);
            }
        }
        Self {
            arguments,
            spawned_by,
            wake_after,
            ids,
            waiting: waiting
                .iter()
                .map(|&(at, after)| Waiting {
                    at,
                    after,
                    report: None,
                })
                .collect(),
            released: Vec::new(),
            dropped: 0,
        }
    }

    pub(crate) fn wake_after(&self) -> usize {
        self.wake_after
    }

    /// The delegates of the call's batch: those started and those waiting.
    pub(crate) fn size(&self) -> usize {
        self.ids.iter().flatten().count() + self.waiting.len()
    }

    /// How many entries have not started.
    pub(crate) fn unstarted(&self) -> usize {
        self.waiting.len()
    }

    /// How many entries were taken out without starting. Each is in [`Self::size`] and never ends.
    pub(crate) fn dropped(&self) -> usize {
        self.dropped
    }

    /// How many delegates ended by releasing another entry.
    pub(crate) fn released(&self) -> usize {
        self.released.len()
    }

    /// Whether the end of the delegate `id` released another entry.
    pub(crate) fn released_by(&self, id: DelegateId) -> bool {
        self.released.contains(&id)
    }

    fn position_of(&self, id: DelegateId) -> Option<usize> {
        self.ids.iter().position(|held| *held == Some(id))
    }

    /// Whether an entry still waits for the delegate `id` to end.
    pub(crate) fn has_dependents(&self, id: DelegateId) -> bool {
        self.position_of(id).is_some_and(|at| {
            self.waiting
                .iter()
                .any(|waiting| waiting.after == at && waiting.report.is_none())
        })
    }

    /// Take out the entry at `at` and every entry that waits for it, directly or through another,
    /// and return the positions of the latter.
    fn take_out(&mut self, at: usize) -> Vec<usize> {
        let mut gone = vec![at];
        // A dependency is earlier than its entry and `waiting` is in position order, so one pass
        // reaches every entry that waits through another.
        for waiting in &self.waiting {
            if gone.contains(&waiting.after) {
                gone.push(waiting.at);
            }
        }
        let before = self.waiting.len();
        self.waiting.retain(|waiting| !gone.contains(&waiting.at));
        self.dropped += before - self.waiting.len();
        gone.split_off(1)
    }

    /// The delegate `id` ended. `finished` is its report where the driver's record says it
    /// finished: not stopped, not out of rounds or tokens, not short of its goal and not failed
    /// (DELEGATE-37). Only then do the entries waiting for it become ready. Otherwise they are
    /// taken out, and the sentences saying so are returned.
    pub(crate) fn ended(
        &mut self,
        id: DelegateId,
        finished: Option<&Labelled<String>>,
    ) -> Vec<String> {
        let Some(after) = self.position_of(id) else {
            return Vec::new();
        };
        let dependents: Vec<usize> = self
            .waiting
            .iter()
            .filter(|waiting| waiting.after == after)
            .map(|waiting| waiting.at)
            .collect();
        if dependents.is_empty() {
            return Vec::new();
        }
        match finished {
            Some(report) => {
                for waiting in self.waiting.iter_mut().filter(|w| w.after == after) {
                    waiting.report = Some(report.clone());
                }
                self.released.push(id);
                Vec::new()
            }
            None => dependents
                .into_iter()
                .map(|at| {
                    self.refused(
                        at,
                        &format!(
                            "it waits for entry {}, the delegate {id}, which did not finish.",
                            after + 1
                        ),
                    )
                })
                .collect(),
        }
    }

    /// The first waiting entry whose dependency has finished.
    pub(crate) fn next_ready(&self) -> Option<Ready> {
        self.waiting.iter().find_map(|waiting| {
            Some(Ready {
                at: waiting.at,
                arguments: self.arguments.clone(),
                spawned_by: self.spawned_by,
                from: self.ids.get(waiting.after).copied().flatten()?,
                report: waiting.report.clone()?,
                unstarted: self.waiting.len(),
            })
        })
    }

    /// The entry at `at` started as the delegate `id`.
    pub(crate) fn started(&mut self, at: usize, id: DelegateId) {
        self.waiting.retain(|waiting| waiting.at != at);
        if let Some(slot) = self.ids.get_mut(at) {
            *slot = Some(id);
        }
    }

    /// The entry at `at` will not start, for the reason `why`, which the driver wrote. Returns
    /// what the planner is told, which names the entries that waited for it too.
    pub(crate) fn refused(&mut self, at: usize, why: &str) -> String {
        let also = self.take_out(at);
        let mut said = format!(
            "Entry {} of 'each' of your spawn_agent call was not started: {why}",
            at + 1
        );
        for later in also {
            said.push_str(&format!(
                " Entry {}, which waits for it, was not started either.",
                later + 1
            ));
        }
        said
    }

    /// Whether some entry's dependency has finished and the entry has not started.
    pub(crate) fn has_ready(&self) -> bool {
        self.waiting.iter().any(|waiting| waiting.report.is_some())
    }

    /// Every entry still waiting will not start, for the reason `why`.
    pub(crate) fn drop_waiting(&mut self, why: &str) -> Vec<String> {
        let mut said = Vec::new();
        while let Some(at) = self.waiting.first().map(|waiting| waiting.at) {
            said.push(self.refused(at, why));
        }
        said
    }
}
