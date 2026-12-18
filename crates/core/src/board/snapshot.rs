//! The shared read-only board view (DELEGATE-53).

use super::{Board, DelegateId, Duration, Instant, MOST_ATTEMPTS, Status, Task, has_budget};
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[derive(Debug, Clone)]
pub struct Snapshot {
    identity: std::sync::Arc<()>,
    pub target: super::Target,
    pub groups: [Group; 5],
}

// The handle is not part of what the view displays.
impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        self.groups == other.groups && self.target.get() == other.target.get()
    }
}
impl Eq for Snapshot {}

/// A selection in one snapshot, never serialized or read from a tool call.
#[derive(Debug, Clone)]
pub struct Retry {
    identity: std::sync::Arc<()>,
    retry_epoch: std::sync::Arc<()>,
    id: String,
    status: Status,
    previous: usize,
}

impl Retry {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn status(&self) -> Status {
        self.status
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub status: Status,
    pub tasks: Vec<TaskView>,
}

impl Group {
    pub fn count(&self) -> usize {
        self.tasks.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskView {
    pub id: String,
    /// Direct edges survive the completion of a prerequisite.
    pub dependencies: Vec<String>,
    /// Protected work stays held even when all dependencies have finished.
    pub requires_acceptance: bool,
    pub(super) eligible: bool,
    /// Ended attempts in order. The group gives the current attempt's status.
    pub previous: Vec<Status>,
    pub delegate: Option<DelegateId>,
    pub elapsed: Duration,
    pub waiting: Option<Wait>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wait {
    Slot,
    Dependencies {
        unfinished: Vec<String>,
        /// Direct edges on paths to failed or stopped tasks. The graph is bounded even
        /// when the number of paths through it is exponential.
        blocked_by: Vec<String>,
    },
}

impl Snapshot {
    /// Only an explicit choice can resume stopped work. While the board's target is zero
    /// (new starts on hold) nothing is offered, so no selection is made that cannot start.
    pub fn retries(&self) -> impl Iterator<Item = Retry> + '_ {
        let (held, retry_epoch) = {
            let state = self.target.state();
            (state.count == 0, state.retry_epoch.clone())
        };
        self.groups
            .iter()
            .filter(move |g| !held && matches!(g.status, Status::Failed | Status::Stopped))
            .flat_map(move |g| {
                let retry_epoch = retry_epoch.clone();
                g.tasks
                    .iter()
                    .filter(|task| task.eligible)
                    .map(move |task| Retry {
                        identity: self.identity.clone(),
                        retry_epoch: retry_epoch.clone(),
                        id: task.id.clone(),
                        status: g.status,
                        previous: task.previous.len(),
                    })
            })
    }

    /// Each waiting descendant once in board order, even when several paths reach it.
    pub fn affected(&self, retry: &Retry) -> Vec<&str> {
        let waiting = &self.groups[0].tasks;
        let mut seen = std::collections::BTreeSet::from([retry.id()]);
        loop {
            let before = seen.len();
            for task in waiting {
                if let Some(Wait::Dependencies { blocked_by, .. }) = &task.waiting
                    && blocked_by.iter().any(|id| seen.contains(id.as_str()))
                {
                    seen.insert(&task.id);
                }
            }
            if seen.len() == before {
                break;
            }
        }
        waiting
            .iter()
            .map(|task| task.id.as_str())
            .filter(|id| seen.contains(id))
            .collect()
    }

    /// Visit paths from `id` to failed or stopped roots in dependency order. Return false
    /// from `visit` to stop, for example once the visible page is full.
    pub fn blocked_paths(&self, id: &str, mut visit: impl FnMut(&[&str], Status) -> bool) {
        self.walk(id, &mut Vec::new(), &mut visit);
    }

    fn walk<'a>(
        &'a self,
        id: &str,
        path: &mut Vec<&'a str>,
        visit: &mut impl FnMut(&[&str], Status) -> bool,
    ) -> bool {
        for group in &self.groups {
            if let Some(task) = group.tasks.iter().find(|task| task.id == id) {
                path.push(&task.id);
                let more = match &task.waiting {
                    Some(Wait::Dependencies { blocked_by, .. }) => {
                        blocked_by.iter().all(|next| self.walk(next, path, visit))
                    }
                    _ if matches!(group.status, Status::Failed | Status::Stopped) => {
                        visit(path, group.status)
                    }
                    _ => true,
                };
                path.pop();
                return more;
            }
        }
        true
    }
}

/// Live facts for the task named by the selection (DELEGATE-53).
#[cfg_attr(verus_keep_ghost, verus_verify)]
struct RetryCandidate {
    status: Status,
    previous: usize,
    rounds: Option<usize>,
    tokens: Option<u64>,
    dependencies_finished: bool,
}

impl RetryCandidate {
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures r == ((self.status == Status::Failed || self.status == Status::Stopped)
            && self.previous + 2 <= MOST_ATTEMPTS
            && self.rounds != Some(0) && self.tokens != Some(0)
            && self.dependencies_finished),
    ))]
    fn eligible(&self) -> bool {
        matches!(self.status, Status::Failed | Status::Stopped)
            && self.previous < MOST_ATTEMPTS - 1
            && has_budget(self.rounds, self.tokens)
            && self.dependencies_finished
    }

    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures r == (target > 0 && same_epoch && same_board
            && selected == self.status && previous == self.previous
            && (selected == Status::Failed || selected == Status::Stopped)
            && previous + 2 <= MOST_ATTEMPTS
            && self.rounds != Some(0) && self.tokens != Some(0)
            && self.dependencies_finished),
    ))]
    fn accepts(
        &self,
        target: usize,
        same_epoch: bool,
        same_board: bool,
        selected: Status,
        previous: usize,
    ) -> bool {
        target != 0
            && same_epoch
            && same_board
            && self.status == selected
            && self.previous == previous
            && self.eligible()
    }
}

impl Board {
    fn candidate(&self, task: &Task) -> RetryCandidate {
        RetryCandidate {
            status: task.status,
            previous: task.previous.len(),
            rounds: task.remaining_rounds,
            tokens: task.remaining_tokens,
            dependencies_finished: self.dependencies_finished(task),
        }
    }

    /// Validate against the live board, not the fields of the displayed snapshot. A hold
    /// (target zero) permanently expires earlier selections.
    pub fn retry_index(&self, retry: &Retry) -> Option<usize> {
        self.current_retry(retry, &self.target.state())
    }

    fn current_retry(&self, retry: &Retry, state: &super::TargetState) -> Option<usize> {
        let at = self.tasks.iter().position(|task| task.id == retry.id)?;
        self.candidate(&self.tasks[at])
            .accepts(
                state.count,
                std::sync::Arc::ptr_eq(&state.retry_epoch, &retry.retry_epoch),
                std::sync::Arc::ptr_eq(&self.identity, &retry.identity),
                retry.status,
                retry.previous,
            )
            .then_some(at)
    }

    /// Reopen only the attempt the person saw. The ordinary scheduler checks all prerequisites
    /// and runs the normal delegate gates before assigning a fresh delegate.
    pub fn retry(&mut self, retry: &Retry) -> bool {
        // A hold cannot intervene between validation and reopening the task.
        let state = self.target.state();
        let Some(at) = self.current_retry(retry, &state) else {
            return false;
        };
        self.identity = Default::default();
        let task = &mut self.tasks[at];
        task.previous.push(task.status);
        task.status = Status::Waiting;
        task.delegate = None;
        task.took = Duration::ZERO;
        true
    }

    /// Mark every waiting task reachable from a failure or stop, in any declaration order.
    fn blocked(&self) -> Vec<&str> {
        let mut blocked: Vec<_> = self
            .tasks
            .iter()
            .filter(|task| matches!(task.status, Status::Failed | Status::Stopped))
            .map(Task::id)
            .collect();
        loop {
            let before = blocked.len();
            for task in &self.tasks {
                if task.status == Status::Waiting
                    && !blocked.contains(&task.id())
                    && task
                        .dependencies
                        .iter()
                        .any(|id| blocked.contains(&id.as_str()))
                {
                    blocked.push(task.id());
                }
            }
            if before == blocked.len() {
                return blocked;
            }
        }
    }

    fn dependencies_wait(&self, task: &Task, blocked: &[&str]) -> Wait {
        let mut unfinished = Vec::new();
        let mut blocked_by = Vec::new();
        for id in &task.dependencies {
            if !unfinished.contains(id)
                && self
                    .tasks
                    .iter()
                    .any(|other| other.id == *id && other.status != Status::Finished)
            {
                unfinished.push(id.clone());
                if blocked.contains(&id.as_str()) {
                    blocked_by.push(id.clone());
                }
            }
        }
        Wait::Dependencies {
            unfinished,
            blocked_by,
        }
    }

    /// Read no report, title, instruction or message. Sample the clock once for all runs.
    pub fn snapshot(&self) -> Snapshot {
        let now = Instant::now();
        let ready = self.ready();
        let blocked = self.blocked();
        let groups = [
            Status::Waiting,
            Status::Running,
            Status::Finished,
            Status::Failed,
            Status::Stopped,
        ]
        .map(|status| {
            let tasks = self
                .tasks
                .iter()
                .enumerate()
                .filter(|(_, task)| task.status == status)
                .map(|(at, task)| {
                    let waiting = if status != Status::Waiting {
                        None
                    } else if ready.contains(&at) {
                        Some(Wait::Slot)
                    } else {
                        Some(self.dependencies_wait(task, &blocked))
                    };
                    TaskView {
                        id: task.id.clone(),
                        dependencies: task.dependencies.clone(),
                        requires_acceptance: status == Status::Waiting && self.held_back(&task.id),
                        previous: task.previous.clone(),
                        eligible: self.candidate(task).eligible(),
                        delegate: task.delegate,
                        elapsed: task
                            .started_at
                            .map_or(task.took, |start| now.saturating_duration_since(start)),
                        waiting,
                    }
                })
                .collect();
            Group { status, tasks }
        });
        Snapshot {
            identity: self.identity.clone(),
            target: self.target.clone(),
            groups,
        }
    }
}
