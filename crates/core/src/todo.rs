//! The planner's task list.
//!
//! A turn of any length is opaque from outside: the user sees a spinner and has no idea whether
//! the model is on the first of five steps or the last. A list the model maintains as it works
//! answers that, and answers it in the model's own terms rather than the driver's guess.
//!
//! The list is model output, so it carries the integrity of the context the model was working
//! from. That makes it content, never routing: nothing here decides anything. It lands nowhere,
//! has no destination to endorse, and is read by exactly two things, the planner that wrote it
//! and the human watching. Both are gated already, by [`crate::policy::Policy::present`] and
//! [`crate::policy::Policy::render_in_place`] respectively.
//!
//! Rendering lives here rather than in the interface because shaping the list means looking at
//! the statuses in it, and the driver may not hold untrusted bytes to look at them. The kernel
//! can, inside a render closure, because choosing a glyph decides nothing an attacker could
//! steer: every status renders as *something*, and no item is dropped or reordered on the
//! strength of its text.

use std::fmt;

/// How far along one task is.
///
/// A closed set rather than free text, so an unrecognised status cannot mean "not done" in the
/// interface and "done" in the model's head. Anything the model writes that is not one of these
/// parses as [`Status::Pending`]: an item nobody can classify is work outstanding, which is the
/// reading that cannot quietly hide something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Not started.
    Pending,
    /// Being worked on now.
    Active,
    /// Open, and the next step is not the planner's: it waits on a person, a build or another
    /// outside event. Still outstanding, so it is not struck through.
    Waiting,
    /// Finished.
    Done,
    /// Dropped without being finished.
    Cancelled,
}

impl Status {
    /// Read a status the model supplied.
    ///
    /// Deliberately total: there is no error case, because a rejected status would be a decision
    /// made from content. Unknown text is outstanding work.
    pub fn parse(text: &str) -> Self {
        match text.trim() {
            "in_progress" | "active" => Self::Active,
            "waiting" => Self::Waiting,
            "completed" | "done" => Self::Done,
            "cancelled" | "canceled" => Self::Cancelled,
            _ => Self::Pending,
        }
    }

    /// The values the model is told to use.
    pub const NAMES: [&'static str; 5] = [
        "pending",
        "in_progress",
        "waiting",
        "completed",
        "cancelled",
    ];
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pending => write!(f, "pending"),
            Self::Active => write!(f, "in_progress"),
            Self::Waiting => write!(f, "waiting"),
            Self::Done => write!(f, "completed"),
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

/// One task on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub content: String,
    pub status: Status,
    /// Optional 1-based number of the delegate this task links to. Carried for display and UI
    /// navigation only; nothing in the driver branches on it.
    pub delegate: Option<u32>,
}

impl Item {
    pub fn new(content: impl Into<String>, status: Status) -> Self {
        Self {
            content: content.into(),
            status,
            delegate: None,
        }
    }

    pub fn with_delegate(mut self, delegate: Option<u32>) -> Self {
        self.delegate = delegate;
        self
    }
}

/// The whole list, as the model last wrote it.
///
/// Replaced wholesale on every update, never mutated item by item. Amending one entry would mean
/// the driver finding it first, and the identifier it searched by would be model-authored text:
/// a comparison on untrusted content, which is the one thing the driver may not do. Whole-list
/// replacement compares nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct List {
    pub items: Vec<Item>,
}

impl List {
    pub fn new(items: Vec<Item>) -> Self {
        Self { items }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// How many tasks are finished.
    pub fn done(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.status == Status::Done)
            .count()
    }

    /// How many tasks were dropped without being finished.
    ///
    /// Separate from [`List::done`], because work abandoned is not work completed.
    pub fn cancelled(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.status == Status::Cancelled)
            .count()
    }

    /// How many tasks are open and wait on something outside the planner's hands.
    ///
    /// Counted apart from [`List::done`] and [`List::cancelled`], and a subset of [`List::open`]:
    /// a waiting task is still outstanding.
    pub fn waiting(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.status == Status::Waiting)
            .count()
    }

    /// How many tasks are neither finished nor dropped: the rows [`Row::struck`] leaves unstruck.
    ///
    /// Said as what is not struck, so a status added later counts as outstanding, as an
    /// unrecognised one does.
    pub fn open(&self) -> usize {
        self.items
            .iter()
            .filter(|i| !matches!(i.status, Status::Done | Status::Cancelled))
            .count()
    }
}

/// One line of the list, shaped for a screen.
///
/// Carries the styling decision as data rather than as a formatted string, so the interface can
/// draw a strikethrough or a colour without parsing anything back out of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The task as the person reads it: the model's words, with the names the interface was
    /// allowed to put in the place of references.
    pub content: String,
    /// The task as the model wrote it, with every reference as the model knew it.
    ///
    /// What leaves the screen, such as a file an export writes, carries this and not
    /// [`Row::content`], because the names in `content` were released for a screen and for nothing
    /// else. Set where the row is made, so no one has to find the names again afterwards.
    pub as_the_planner_had_it: String,
    /// What the interface should draw in the margin.
    pub marker: &'static str,
    pub status: Status,
    /// Optional 1-based delegate number linked from this task, carried for display navigation.
    pub delegate: Option<u32>,
}

impl Row {
    /// Whether this line should read as struck through.
    ///
    /// Struck means no longer outstanding, which covers a task that was finished and a task that
    /// was dropped. Striking a dropped task is what keeps the unstruck lines the work still to
    /// come; the marker is what says which of the two it was.
    pub fn struck(&self) -> bool {
        matches!(self.status, Status::Done | Status::Cancelled)
    }
}

/// Marker for a finished task.
const DONE_MARKER: &str = "✓";
/// Marker for anything still outstanding, started or not.
const PENDING_MARKER: &str = "■";
/// Marker for a task dropped without being finished.
const CANCELLED_MARKER: &str = "✗";
/// Marker for a task that is open and waits on something outside the planner's hands.
const WAITING_MARKER: &str = "◇";

/// Shape a list into rows for display.
///
/// Meant to be called inside [`crate::policy::Policy::render_in_place`], which is what lets the
/// content be looked at at all. Every item produces exactly one row: nothing is filtered,
/// reordered, or truncated, so the statuses in the list cannot change what the user is shown the
/// existence of, only how it looks.
pub fn rows(list: &List) -> Vec<Row> {
    list.items
        .iter()
        .map(|item| Row {
            content: item.content.clone(),
            as_the_planner_had_it: item.content.clone(),
            marker: match item.status {
                Status::Done => DONE_MARKER,
                Status::Cancelled => CANCELLED_MARKER,
                Status::Waiting => WAITING_MARKER,
                Status::Pending | Status::Active => PENDING_MARKER,
            },
            status: item.status,
            delegate: item.delegate,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The statuses the model is told about are the ones that parse, or the instruction would be
    /// describing a vocabulary the code does not read.
    #[test]
    fn every_advertised_status_parses_to_itself() {
        for name in Status::NAMES {
            assert_eq!(
                Status::parse(name).to_string(),
                name,
                "'{name}' is advertised but does not round-trip"
            );
        }
    }

    /// An unrecognised status must count as outstanding. Treating it as done would let a typo,
    /// or a model that invented a word, silently mark work finished.
    #[test]
    fn an_unknown_status_is_outstanding_work() {
        for text in ["", "abandoned", "COMPLETED", "nearly", "✓"] {
            assert_eq!(
                Status::parse(text),
                Status::Pending,
                "'{text}' was not treated as outstanding"
            );
        }
    }

    #[test]
    fn familiar_spellings_are_accepted() {
        assert_eq!(Status::parse("done"), Status::Done);
        assert_eq!(Status::parse("active"), Status::Active);
        assert_eq!(Status::parse("canceled"), Status::Cancelled);
        // Whitespace is the model's formatting, not a different status.
        assert_eq!(Status::parse("  completed "), Status::Done);
    }

    fn list() -> List {
        List::new(vec![
            Item::new("Escape cancels an in-flight request", Status::Done),
            Item::new("Add prompt history", Status::Active),
            Item::new("Persist it across sessions", Status::Pending),
        ])
    }

    /// Nothing is filtered or reordered, so no status can hide an item from the user.
    #[test]
    fn every_item_produces_exactly_one_row_in_order() {
        let list = list();
        let rows = rows(&list);
        assert_eq!(rows.len(), list.len());
        for (row, item) in rows.iter().zip(&list.items) {
            assert_eq!(row.content, item.content);
        }
    }

    #[test]
    fn a_finished_task_is_marked_and_struck() {
        let rows = rows(&list());
        assert_eq!(rows[0].marker, DONE_MARKER);
        assert!(rows[0].struck());
    }

    /// Started and unstarted both read as outstanding: the distinction is carried by the
    /// indicator's word, not by a third glyph nobody would decode.
    #[test]
    fn outstanding_tasks_are_not_struck_whether_started_or_not() {
        let rows = rows(&list());
        for row in &rows[1..] {
            assert_eq!(row.marker, PENDING_MARKER);
            assert!(!row.struck());
        }
    }

    #[test]
    fn an_empty_list_renders_no_rows() {
        assert!(rows(&List::default()).is_empty());
    }

    #[test]
    fn progress_is_counted() {
        assert_eq!(list().done(), 1);
        assert_eq!(list().len(), 3);
    }

    /// TURN-12. Open is what a row left unstruck: started and unstarted both, and a status nobody
    /// recognised, since that reads as outstanding (TODO-2). Finished and dropped are not.
    #[test]
    fn a_task_is_open_unless_it_is_finished_or_dropped() {
        let list = List::new(vec![
            Item::new("finished", Status::Done),
            Item::new("dropped", Status::Cancelled),
            Item::new("started", Status::Active),
            Item::new("not started", Status::Pending),
            Item::new("unrecognised", Status::parse("nearly")),
        ]);
        assert_eq!(list.open(), 3);
        assert_eq!(List::default().open(), 0);
    }

    /// TURN-12. Waiting is counted apart from finished and dropped, and is a subset of open: a
    /// count that folded it into either would tell the planner the list was settled or would hide
    /// that the open tasks are waiting.
    #[test]
    fn a_waiting_task_is_counted_apart_from_done_and_cancelled() {
        let list = List::new(vec![
            Item::new("finished", Status::Done),
            Item::new("dropped", Status::Cancelled),
            Item::new("waits on a person", Status::Waiting),
            Item::new("waits on a build", Status::Waiting),
            Item::new("started", Status::Active),
        ]);
        assert_eq!(list.waiting(), 2);
        assert_eq!(list.open(), 3);
        assert_eq!(list.done(), 1);
        assert_eq!(list.cancelled(), 1);
        assert_eq!(List::default().waiting(), 0);
    }

    /// A waiting task is outstanding work whose next step is not the planner's, so it stays open
    /// and unstruck, and it parses from its own name rather than falling to pending.
    #[test]
    fn a_waiting_task_is_open_and_not_struck() {
        assert_eq!(Status::parse("waiting"), Status::Waiting);
        assert_ne!(Status::parse("waiting"), Status::Pending);
        assert!(Status::NAMES.contains(&"waiting"));
        assert_eq!(Status::Waiting.to_string(), "waiting");
        let list = List::new(vec![
            Item::new("rerun CI", Status::Waiting),
            Item::new("finished", Status::Done),
        ]);
        assert_eq!(list.open(), 1);
        let rows = rows(&list);
        assert_eq!(rows[0].marker, WAITING_MARKER);
        assert!(!rows[0].struck());
        assert_eq!(list.done(), 1);
        assert_eq!(list.cancelled(), 0);
    }

    /// The waiting mark is its own glyph, so it is not read as running, finished or dropped.
    #[test]
    fn the_waiting_marker_differs_from_every_other_marker() {
        for other in [PENDING_MARKER, DONE_MARKER, CANCELLED_MARKER] {
            assert_ne!(WAITING_MARKER, other);
        }
    }

    fn with_a_cancelled_task() -> List {
        List::new(vec![
            Item::new("Escape cancels an in-flight request", Status::Done),
            Item::new("Add prompt history", Status::Cancelled),
            Item::new("Persist it across sessions", Status::Pending),
        ])
    }

    /// TODO-3. A dropped task is no longer outstanding, so it is struck; its marker is its own,
    /// because the finished tick would read as work that happened.
    #[test]
    fn a_cancelled_task_is_struck_through_with_its_own_marker() {
        let rows = rows(&with_a_cancelled_task());
        assert!(rows[1].struck());
        assert_eq!(rows[1].marker, CANCELLED_MARKER);
        assert_ne!(rows[1].marker, DONE_MARKER);
    }

    /// TODO-3. Counting a dropped task as finished would overstate what the turn achieved.
    #[test]
    fn a_cancelled_task_is_not_counted_as_done() {
        let list = with_a_cancelled_task();
        assert_eq!(list.done(), 1);
        assert_eq!(list.cancelled(), 1);
        assert_eq!(list.len(), 3);
    }
}
