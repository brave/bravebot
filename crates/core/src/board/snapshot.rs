//! The shared read-only board view (DELEGATE-53).

use super::{Board, DelegateId, Duration, Instant, Status, Task};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub groups: [Group; 5],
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

impl Board {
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
        Snapshot { groups }
    }
}
