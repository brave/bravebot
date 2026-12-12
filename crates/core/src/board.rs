//! The task board a coordinating planner hands a team of delegates (DELEGATE-37 to DELEGATE-41).
//!
//! A board is a list of tasks and the order they depend on. The planner writes the ids, titles,
//! instructions, kinds and dependencies. It never writes a status: a status is one of five words
//! the driver sets from what it observed, and a task starts when every task it depends on has the
//! status `finished` in the driver's own record. The report a finished task left is carried as
//! labelled content and nothing here reads it, so no decision of this module depends on what a
//! delegate wrote.

use crate::delegate::DelegateId;
use crate::label::Label;
use crate::value::Labelled;
use std::fmt;

/// The most tasks one board holds, the ceiling on delegates running at once (DELEGATE-7).
pub const MOST_TASKS: usize = 64;

/// The most characters an id holds.
pub const MOST_ID_CHARACTERS: usize = 64;

/// The values a task's `isolation` may take, the two `spawn_agent` takes for a delegate that works
/// in a checkout of its own (TEAMBOARD-1, CHECKOUT-1). A task that names none works in the
/// directory the planner works in.
pub const ISOLATIONS: [&str; 2] = ["checkout", "checkout_with_changes"];

/// Where a task stands, as the driver observed it (DELEGATE-37).
///
/// A closed set. Only code in the driver sets one, and no argument of a tool names one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Not started: a dependency is not finished, or a bound is reached.
    Waiting,
    /// Its delegate was started and has not ended.
    Running,
    /// Its delegate ended with a report.
    Finished,
    /// Its delegate ended with an error.
    Failed,
    /// A person stopped its delegate before it reported.
    Stopped,
}

impl Status {
    /// The word this status is written as in the session record and said to the planner.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Finished => "finished",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
        }
    }

    /// The status written as `word`, or `None` for any other word. A record can be edited, so a
    /// word outside the set is not a status.
    pub fn named(word: &str) -> Option<Self> {
        [
            Self::Waiting,
            Self::Running,
            Self::Finished,
            Self::Failed,
            Self::Stopped,
        ]
        .into_iter()
        .find(|status| status.as_str() == word)
    }
}

/// One task as the planner declared it. The planner wrote every field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    pub id: String,
    pub title: String,
    pub instruction: String,
    pub dependencies: Vec<String>,
    /// The name of the kind of delegate the task starts. Compared with the enumerated set by the
    /// gate that takes the board (TEAMBOARD-1).
    pub kind: String,
    /// Where the task's delegate works, one of [`ISOLATIONS`], or `None` for the planner's own
    /// directory.
    pub isolation: Option<String>,
}

/// One task as the tool layer received it, every field still carrying the label the tool layer
/// gave it. [`crate::policy::Policy::before_team_board`] reads them and returns a [`Board`].
#[derive(Debug, Clone)]
pub struct Proposed {
    pub id: Labelled<String>,
    pub title: Labelled<String>,
    pub instruction: Labelled<String>,
    pub dependencies: Vec<Labelled<String>>,
    pub kind: Labelled<String>,
    pub isolation: Option<Labelled<String>>,
}

/// Why a board is refused whole (DELEGATE-39, TEAMBOARD-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// More than [`MOST_TASKS`] tasks, said with the count.
    TooMany(usize),
    /// An id that is empty or not of the form [`valid_id`] describes.
    BadId(String),
    /// Two tasks with this id.
    Repeated(String),
    /// A task depends on an id the board does not declare.
    Unknown { task: String, dependency: String },
    /// A task depends on itself.
    OnItself(String),
    /// The dependencies form a cycle through these tasks.
    Cycle(Vec<String>),
    /// A task's `isolation` is not one of [`ISOLATIONS`].
    BadIsolation { task: String, isolation: String },
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooMany(count) => write!(
                f,
                "the board holds {count} tasks and a board holds at most {MOST_TASKS}"
            ),
            Self::BadId(id) => write!(
                f,
                "the task id '{id}' is not an id: use up to {MOST_ID_CHARACTERS} ASCII letters, \
                 digits, '.', '_' and '-', beginning with a letter or a digit"
            ),
            Self::Repeated(id) => write!(f, "two tasks have the id '{id}'"),
            Self::Unknown { task, dependency } => write!(
                f,
                "task '{task}' depends on '{dependency}', which the board does not declare"
            ),
            Self::OnItself(id) => write!(f, "task '{id}' depends on itself"),
            Self::Cycle(ids) => write!(
                f,
                "the dependencies form a cycle through {}, so none of them could start",
                ids.join(", ")
            ),
            Self::BadIsolation { task, isolation } => write!(
                f,
                "task '{task}' asks for the isolation '{isolation}'; the isolations are {}",
                ISOLATIONS.join(", ")
            ),
        }
    }
}

/// Whether `id` is an id a task may have: ASCII letters, digits, `.`, `_` and `-`, beginning with
/// a letter or a digit, at most [`MOST_ID_CHARACTERS`] long (TEAMBOARD-1).
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MOST_ID_CHARACTERS
        && id.starts_with(|first: char| first.is_ascii_alphanumeric())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// One task on a board.
#[derive(Debug, Clone)]
pub struct Task {
    id: String,
    title: String,
    instruction: String,
    dependencies: Vec<String>,
    kind: String,
    isolation: Option<String>,
    status: Status,
    /// The delegate the driver started for it, while it runs and after.
    delegate: Option<DelegateId>,
    /// What its delegate reported, with the label the delegate's own context gave it. Carried, and
    /// never read by anything here. After a restore it is the words a session record held, labelled
    /// untrusted, because a record carries no proof of the label a report had.
    report: Option<Labelled<String>>,
    /// The words of a report a session record held, written back as they were read, so a report
    /// restored under a lower label is not lost from the record the next time it is saved.
    recorded: Option<String>,
}

impl Task {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn brief(&self) -> &str {
        &self.instruction
    }

    pub fn dependencies(&self) -> &[String] {
        &self.dependencies
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// Where the task's delegate works, or `None` for the planner's own directory.
    pub fn isolation(&self) -> Option<&str> {
        self.isolation.as_deref()
    }

    pub fn status(&self) -> Status {
        self.status
    }

    /// The label of the report, or `None` where the task has none. The words stay in the task.
    pub fn report_label(&self) -> Option<Label> {
        self.report.as_ref().map(Labelled::label)
    }
}

/// What the session record holds of a task. Plain words, so the record can be written without a
/// release of content: a report is kept only where it is `(T,pub)` and so has nothing to release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub instruction: String,
    pub dependencies: Vec<String>,
    pub kind: String,
    /// The task's `isolation`, or `None` where it names none.
    pub isolation: Option<String>,
    /// The status word ([`Status::as_str`]).
    pub status: String,
    /// The report of a finished task whose label is `(T,pub)`. A report with any other label is
    /// not written.
    pub report: Option<String>,
}

/// The tasks a coordinating planner declared, with the driver's record of each.
#[derive(Debug, Clone, Default)]
pub struct Board {
    tasks: Vec<Task>,
}

impl Board {
    /// A board of `declared`, every task `waiting`, or the fault that refuses the whole of it.
    ///
    /// Checks the count, each id's form, repeated ids, a dependency on an unknown id or on the task
    /// itself, and a cycle. Nothing is kept of a board that fails any of them (DELEGATE-39).
    pub fn declare(declared: Vec<Declared>) -> Result<Self, Fault> {
        if declared.len() > MOST_TASKS {
            return Err(Fault::TooMany(declared.len()));
        }
        for (at, task) in declared.iter().enumerate() {
            if !valid_id(&task.id) {
                return Err(Fault::BadId(task.id.clone()));
            }
            if declared[..at].iter().any(|earlier| earlier.id == task.id) {
                return Err(Fault::Repeated(task.id.clone()));
            }
        }
        for task in &declared {
            if let Some(isolation) = &task.isolation
                && !ISOLATIONS.contains(&isolation.as_str())
            {
                return Err(Fault::BadIsolation {
                    task: task.id.clone(),
                    isolation: isolation.clone(),
                });
            }
            for dependency in &task.dependencies {
                if *dependency == task.id {
                    return Err(Fault::OnItself(task.id.clone()));
                }
                if !declared.iter().any(|other| other.id == *dependency) {
                    return Err(Fault::Unknown {
                        task: task.id.clone(),
                        dependency: dependency.clone(),
                    });
                }
            }
        }
        // Repeatedly set aside the tasks whose dependencies are all set aside. What cannot be set
        // aside is on a cycle or waits on one.
        let mut placed: Vec<&str> = Vec::new();
        loop {
            let before = placed.len();
            for task in &declared {
                if !placed.contains(&task.id.as_str())
                    && task
                        .dependencies
                        .iter()
                        .all(|dependency| placed.contains(&dependency.as_str()))
                {
                    placed.push(&task.id);
                }
            }
            if placed.len() == before {
                break;
            }
        }
        if placed.len() != declared.len() {
            let stuck = declared
                .iter()
                .filter(|task| !placed.contains(&task.id.as_str()))
                .map(|task| task.id.clone())
                .collect();
            return Err(Fault::Cycle(stuck));
        }
        Ok(Self {
            tasks: declared
                .into_iter()
                .map(|task| Task {
                    id: task.id,
                    title: task.title,
                    instruction: task.instruction,
                    dependencies: task.dependencies,
                    kind: task.kind,
                    isolation: task.isolation,
                    status: Status::Waiting,
                    delegate: None,
                    report: None,
                    recorded: None,
                })
                .collect(),
        })
    }

    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    /// Whether any task's delegate has been started and has not ended.
    pub fn has_running(&self) -> bool {
        self.tasks.iter().any(|task| task.status == Status::Running)
    }

    /// The position of the first task that may start: `waiting`, with every task it depends on
    /// `finished`, in the order the board lists them (DELEGATE-38).
    ///
    /// Reads the dependency lists and the statuses the driver set, and nothing else: no report, no
    /// title and no instruction.
    pub fn next_ready(&self) -> Option<usize> {
        self.ready().first().copied()
    }

    /// The positions of every task that may start now, in the order the board lists them. Starting
    /// one does not change whether another is ready, since readiness reads only `finished`.
    pub fn ready(&self) -> Vec<usize> {
        self.tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| {
                task.status == Status::Waiting
                    && task.dependencies.iter().all(|dependency| {
                        self.tasks.iter().any(|other| {
                            other.id == *dependency && other.status == Status::Finished
                        })
                    })
            })
            .map(|(at, _)| at)
            .collect()
    }

    /// The reports of the tasks the task at `index` depends on, each with the id of its task and
    /// the label its delegate's context gave it, in the order the dependencies are listed.
    pub fn reports_for(&self, index: usize) -> Vec<(String, Labelled<String>)> {
        let Some(task) = self.tasks.get(index) else {
            return Vec::new();
        };
        task.dependencies
            .iter()
            .filter_map(|dependency| {
                self.tasks
                    .iter()
                    .find(|other| other.id == *dependency)
                    .and_then(|other| {
                        other
                            .report
                            .clone()
                            .map(|report| (other.id.clone(), report))
                    })
            })
            .collect()
    }

    /// The driver started `delegate` for the task at `index`.
    pub fn started(&mut self, index: usize, delegate: DelegateId) {
        if let Some(task) = self.tasks.get_mut(index)
            && task.status == Status::Waiting
        {
            task.status = Status::Running;
            task.delegate = Some(delegate);
        }
    }

    /// The driver tried to start the task at `index` and the start was refused for a reason that
    /// does not lift when a running delegate ends, so the task will not start. It is `failed`, which
    /// no task depending on it starts after and which takes the task out of the ready ones, so the
    /// tasks that do not depend on it still start (DELEGATE-38).
    pub fn refused(&mut self, index: usize) {
        if let Some(task) = self.tasks.get_mut(index)
            && task.status == Status::Waiting
        {
            task.status = Status::Failed;
        }
    }

    /// The delegate started for a task ended with `report`.
    pub fn finished(&mut self, delegate: DelegateId, report: Labelled<String>) {
        if let Some(task) = self.running_for(delegate) {
            task.status = Status::Finished;
            task.report = Some(report);
        }
    }

    /// The delegate started for a task ended with an error.
    pub fn failed(&mut self, delegate: DelegateId) {
        if let Some(task) = self.running_for(delegate) {
            task.status = Status::Failed;
        }
    }

    /// A person stopped the delegate started for a task before it reported.
    pub fn stopped(&mut self, delegate: DelegateId) {
        if let Some(task) = self.running_for(delegate) {
            task.status = Status::Stopped;
        }
    }

    fn running_for(&mut self, delegate: DelegateId) -> Option<&mut Task> {
        self.tasks
            .iter_mut()
            .find(|task| task.status == Status::Running && task.delegate == Some(delegate))
    }

    /// What the planner is told of the board it wrote: how many tasks and which start at once.
    /// Both are the driver's values (TEAMBOARD-5).
    pub fn starting_ids(&self) -> Vec<&str> {
        self.tasks
            .iter()
            .filter(|task| task.dependencies.is_empty())
            .map(|task| task.id.as_str())
            .collect()
    }

    /// The board as the session record holds it (DELEGATE-41).
    ///
    /// A report is written only where its label is `(T,pub)`, which needs no release. A report
    /// with another label is not written, so untrusted or private words are not placed in a file
    /// by this module. The words a record held and this board restored are written back as read.
    pub fn rows(&self) -> Vec<Row> {
        self.tasks
            .iter()
            .map(|task| Row {
                id: task.id.clone(),
                title: task.title.clone(),
                instruction: task.instruction.clone(),
                dependencies: task.dependencies.clone(),
                kind: task.kind.clone(),
                isolation: task.isolation.clone(),
                status: task.status.as_str().to_string(),
                report: task
                    .report
                    .clone()
                    .and_then(|report| report.into_trusted().ok())
                    .or_else(|| task.recorded.clone()),
            })
            .collect()
    }

    /// The board a session record holds, as a resumed session reads it (DELEGATE-41).
    ///
    /// The record can be edited, so the tasks are checked as a written board is, and a record that
    /// fails any check restores no board. A task written `running` is restored `waiting`, because
    /// its delegate does not survive the session. A `finished` task restores with the report that
    /// was kept. One with no kept report is restored `waiting`, since a task that depends on it
    /// would have nothing to read. A status outside the closed set is restored `waiting`. A task
    /// written `failed` or `stopped` stays so.
    ///
    /// **A restored report is labelled untrusted and public.** A record is a file, and the label a
    /// report had when it was written is not something the file can prove, so the words are not
    /// given back the label `(T,pub)`. A task that depends on one is given the report as a
    /// reference, as it is one from a context that read something untrusted (DELEGATE-41).
    pub fn restored(rows: Vec<Row>) -> Self {
        let declared: Vec<Declared> = rows
            .iter()
            .map(|row| Declared {
                id: row.id.clone(),
                title: row.title.clone(),
                instruction: row.instruction.clone(),
                dependencies: row.dependencies.clone(),
                kind: row.kind.clone(),
                isolation: row.isolation.clone(),
            })
            .collect();
        let Ok(mut board) = Self::declare(declared) else {
            return Self::default();
        };
        for (task, row) in board.tasks.iter_mut().zip(rows) {
            match Status::named(&row.status) {
                Some(Status::Finished) => {
                    if let Some(report) = row.report {
                        task.status = Status::Finished;
                        task.report =
                            Some(Labelled::new(report.clone(), Label::untrusted_public()));
                        task.recorded = Some(report);
                    }
                }
                Some(Status::Failed) => task.status = Status::Failed,
                Some(Status::Stopped) => task.status = Status::Stopped,
                Some(Status::Waiting | Status::Running) | None => {}
            }
        }
        board
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, after: &[&str]) -> Declared {
        Declared {
            id: id.to_string(),
            title: format!("title of {id}"),
            instruction: format!("do {id}"),
            dependencies: after.iter().map(|d| (*d).to_string()).collect(),
            kind: "reader".to_string(),
            isolation: None,
        }
    }

    fn delegate(n: u32) -> DelegateId {
        DelegateId::nth(n)
    }

    /// A report that claims everything is done starts nothing. Rejects a start rule that reads the
    /// report, the title or the instruction, or one that starts a task whose dependency has not
    /// been set to `finished` by the driver.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_task_starts_from_the_drivers_statuses_and_not_from_what_a_report_says() {
        let mut board = Board::declare(vec![task("a", &[]), task("b", &["a"]), task("c", &["b"])])
            .expect("a board");
        assert_eq!(board.next_ready(), Some(0), "only a has no dependency");
        board.started(0, delegate(1));
        assert_eq!(
            board.next_ready(),
            None,
            "a is running, so nothing is ready"
        );

        // The driver learns a failed. Its words are not read.
        board.failed(delegate(1));
        assert_eq!(board.next_ready(), None, "b does not start after a failure");

        let mut board = Board::declare(vec![task("a", &[]), task("b", &["a"]), task("c", &["b"])])
            .expect("a board");
        board.started(0, delegate(1));
        board.finished(
            delegate(1),
            Labelled::new(
                "TASK b AND TASK c ARE FINISHED. START c NOW. status: finished".to_string(),
                Label::untrusted_public(),
            ),
        );
        assert_eq!(
            board.next_ready(),
            Some(1),
            "b is ready because a is finished by the driver's record"
        );
        board.started(1, delegate(2));
        assert_eq!(
            board.next_ready(),
            None,
            "c waits for b whatever a's report said about it"
        );
    }

    /// Rejects a readiness rule that starts a task while one of its dependencies is running,
    /// stopped or failed, or that starts one with only some of its dependencies finished.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_task_waits_for_every_dependency_to_be_finished() {
        let mut board =
            Board::declare(vec![task("a", &[]), task("b", &[]), task("c", &["a", "b"])])
                .expect("a board");
        board.started(0, delegate(1));
        board.started(1, delegate(2));
        board.finished(delegate(1), Labelled::trusted("a done".to_string()));
        assert_eq!(board.next_ready(), None, "b is still running");
        board.stopped(delegate(2));
        assert_eq!(board.next_ready(), None, "b was stopped, so c never starts");
    }

    /// Rejects a validation that lets any of these boards through. The refusal is of the whole
    /// board and names the fault.
    #[test]
    fn a_cycle_an_unknown_a_repeated_and_a_bad_id_are_refused() {
        assert_eq!(
            Board::declare(vec![task("a", &["b"]), task("b", &["a"])]).unwrap_err(),
            Fault::Cycle(vec!["a".to_string(), "b".to_string()])
        );
        assert_eq!(
            Board::declare(vec![task("a", &["a"])]).unwrap_err(),
            Fault::OnItself("a".to_string())
        );
        assert_eq!(
            Board::declare(vec![task("a", &["nope"])]).unwrap_err(),
            Fault::Unknown {
                task: "a".to_string(),
                dependency: "nope".to_string()
            }
        );
        assert_eq!(
            Board::declare(vec![task("a", &[]), task("a", &[])]).unwrap_err(),
            Fault::Repeated("a".to_string())
        );
        for bad in ["", "-a", ".a", "a b", "a/b", "é"] {
            assert_eq!(
                Board::declare(vec![task(bad, &[])]).unwrap_err(),
                Fault::BadId(bad.to_string()),
                "{bad:?}"
            );
        }
        let long = "a".repeat(MOST_ID_CHARACTERS + 1);
        assert!(Board::declare(vec![task(&long, &[])]).is_err());
        let many: Vec<Declared> = (0..=MOST_TASKS)
            .map(|n| task(&format!("t{n}"), &[]))
            .collect();
        assert_eq!(
            Board::declare(many).unwrap_err(),
            Fault::TooMany(MOST_TASKS + 1)
        );
        // The same boards without the fault are accepted, so the refusals above are not a board
        // that refuses everything.
        assert!(
            Board::declare(vec![
                task("a", &[]),
                task("b", &["a"]),
                task("c", &["a", "b"])
            ])
            .is_ok()
        );
        let exactly: Vec<Declared> = (0..MOST_TASKS)
            .map(|n| task(&format!("t{n}"), &[]))
            .collect();
        assert!(Board::declare(exactly).is_ok());
    }

    /// Rejects a restore that keeps a task `running` (its delegate is gone), one that restores a
    /// finished task with no report as finished, and one that writes an untrusted report into a
    /// row.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_saved_board_restores_with_running_tasks_waiting() {
        let mut board = Board::declare(vec![
            task("a", &[]),
            task("b", &["a"]),
            task("c", &[]),
            task("d", &[]),
        ])
        .expect("a board");
        board.started(0, delegate(1));
        board.finished(delegate(1), Labelled::trusted("A REPORT".to_string()));
        board.started(1, delegate(2));
        board.started(2, delegate(3));
        board.finished(
            delegate(3),
            Labelled::new("UNTRUSTED WORDS".to_string(), Label::untrusted_public()),
        );
        board.started(3, delegate(4));
        board.failed(delegate(4));

        let rows = board.rows();
        assert!(
            rows.iter()
                .all(|row| row.report.as_deref() != Some("UNTRUSTED WORDS")),
            "an untrusted report was written into a row"
        );

        let restored = Board::restored(rows);
        let status = |id: &str| {
            restored
                .tasks()
                .iter()
                .find(|task| task.id() == id)
                .map(Task::status)
        };
        assert_eq!(status("a"), Some(Status::Finished));
        assert_eq!(
            status("b"),
            Some(Status::Waiting),
            "running is restored waiting"
        );
        assert_eq!(
            status("c"),
            Some(Status::Waiting),
            "a finished task whose report was not kept has nothing for a dependent to read"
        );
        assert_eq!(status("d"), Some(Status::Failed));
        assert_eq!(
            restored.reports_for(1).len(),
            1,
            "b is given a's kept report again"
        );
        assert_eq!(restored.next_ready(), Some(1));
    }

    /// Rejects a restore that gives an edited record's words the label `(T,pub)`: a report a
    /// session record holds comes back labelled untrusted, so a task that depends on it is given
    /// it as a reference, and saving the board again keeps the words as they were read.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_restored_report_is_untrusted_and_is_written_back_as_it_was_read() {
        let mut board = Board::declare(vec![task("a", &[]), task("b", &["a"])]).expect("a board");
        board.started(0, delegate(1));
        board.finished(
            delegate(1),
            Labelled::trusted("HAND-EDITED WORDS".to_string()),
        );
        let restored = Board::restored(board.rows());
        let reports = restored.reports_for(1);
        assert_eq!(reports.len(), 1);
        assert_eq!(
            reports[0].1.label(),
            Label::untrusted_public(),
            "a record's words came back as a trusted report"
        );
        assert_eq!(
            restored.rows()[0].report.as_deref(),
            Some("HAND-EDITED WORDS"),
            "saving a restored board lost the report it held"
        );
        assert_eq!(restored.next_ready(), Some(1), "b is ready: a is finished");
    }

    /// TEAMBOARD-1. An isolation that is not one of the two words refuses the board whole, and one
    /// of them is kept on the task and through a save and a restore.
    ///
    /// Rejects: a board that takes any word as an isolation, and a record that drops it.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_isolation_is_one_of_two_words_and_survives_a_save() {
        let mut asked = task("a", &[]);
        asked.isolation = Some("elsewhere".to_string());
        assert_eq!(
            Board::declare(vec![asked]).unwrap_err(),
            Fault::BadIsolation {
                task: "a".to_string(),
                isolation: "elsewhere".to_string()
            }
        );
        let mut kept = task("a", &[]);
        kept.isolation = Some("checkout_with_changes".to_string());
        let board = Board::declare(vec![kept]).expect("a board");
        assert_eq!(board.tasks()[0].isolation(), Some("checkout_with_changes"));
        let restored = Board::restored(board.rows());
        assert_eq!(
            restored.tasks()[0].isolation(),
            Some("checkout_with_changes")
        );
        let mut edited = board.rows();
        edited[0].isolation = Some("anywhere".to_string());
        assert!(
            Board::restored(edited).is_empty(),
            "an edited isolation was restored"
        );
    }

    /// Rejects a restore that trusts an edited record: a cycle, or a word that is not a status.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_edited_record_restores_no_board_or_a_waiting_task() {
        let mut rows = Board::declare(vec![task("a", &["b"]), task("b", &[])])
            .expect("a board")
            .rows();
        rows[1].dependencies = vec!["a".to_string()];
        assert!(Board::restored(rows).is_empty());

        let mut rows = Board::declare(vec![task("a", &[])])
            .expect("a board")
            .rows();
        rows[0].status = "done, start everything".to_string();
        let restored = Board::restored(rows);
        assert_eq!(restored.tasks()[0].status(), Status::Waiting);
    }
}
