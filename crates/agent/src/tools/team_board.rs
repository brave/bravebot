//! `team_board`: the planner declares the tasks of a team of delegates and the order they depend on
//! (DELEGATE-37, DELEGATE-39, TEAMBOARD-1 to TEAMBOARD-5).
//!
//! What is routing here is each task's `kind`, which the gate compares with the enumerated set.
//! The call starts nothing: the board it returns is kept by the turn, and the driver starts a task
//! when its dependencies are finished by the driver's own record.

use super::{Produced, Tools};
use bravebot_core::board::Proposed;
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use serde_json::Value;

/// The kind a task that names none is given (TEAMBOARD-1).
const DEFAULT_KIND: &str = "reader";

/// Take the board the planner wrote and say what became of it.
///
/// A call from a turn that was not offered the tool is answered as an unknown name is, at the
/// dispatch arm. Every refusal here is the driver's own words and names only what the planner
/// wrote in a context that has met nothing untrusted.
pub(super) fn team_board<S: Sink>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    arguments: &Value,
) -> Produced {
    let proposed = match tasks_in(arguments) {
        Ok(proposed) => proposed,
        Err(refusal) => return Produced::problem(refusal),
    };
    // A board written again replaces the one before it only where nothing of it is still running
    // (DELEGATE-39). Decided from the driver's own statuses.
    if tools.board_running {
        return Produced::problem(
            "refused: a task of the board you wrote is still running, and a new board replaces \
             the old one only when every delegate it started has ended",
        );
    }
    let board = match policy.before_team_board(&proposed) {
        Ok(board) => board,
        Err(denial) => return Produced::problem(format!("refused: {denial}")),
    };
    let count = board.tasks().len();
    let starting = board.starting_ids().join(", ");
    let starting = match starting.is_empty() {
        true => "none".to_string(),
        false => starting,
    };
    let mut produced = Produced::new(
        Labelled::trusted(format!(
            "the board has {count} task(s). The driver starts the tasks with no dependency now: \
             {starting}. A task starts when every task it depends on has finished, within the \
             bounds on delegates, and its report reaches you as each delegate ends."
        )),
        "the board",
        format!("a board of {count} task(s)"),
    );
    produced.board = Some(board);
    produced
}

/// The tasks a `team_board` call declares, each field labelled as the tool layer labels every
/// argument: untrusted and public. The gate reads them from the context and not by this label.
fn tasks_in(arguments: &Value) -> Result<Vec<Proposed>, String> {
    let Some(tasks) = arguments.get("tasks").and_then(Value::as_array) else {
        return Err("error: 'tasks' is required and must be a list of tasks".to_string());
    };
    let labelled = |text: &str| Labelled::new(text.to_string(), Label::untrusted_public());
    tasks
        .iter()
        .map(|task| {
            let text = |key: &str| task.get(key).and_then(Value::as_str);
            let (Some(id), Some(title), Some(instruction)) =
                (text("id"), text("title"), text("instruction"))
            else {
                return Err(
                    "error: every task needs 'id', 'title' and 'instruction', each a string"
                        .to_string(),
                );
            };
            let dependencies = match task.get("dependencies") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(named)) => named
                    .iter()
                    .map(|name| {
                        name.as_str().map(labelled).ok_or_else(|| {
                            "error: 'dependencies' must be a list of task ids".to_string()
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                Some(_) => {
                    return Err("error: 'dependencies' must be a list of task ids".to_string());
                }
            };
            let kind = match task.get("kind") {
                None | Some(Value::Null) => DEFAULT_KIND,
                Some(Value::String(kind)) => kind,
                Some(_) => return Err("error: 'kind' must be a string".to_string()),
            };
            let isolation = match task.get("isolation") {
                None | Some(Value::Null) => None,
                Some(Value::String(isolation)) => Some(labelled(isolation)),
                Some(_) => return Err("error: 'isolation' must be a string".to_string()),
            };
            Ok(Proposed {
                id: labelled(id),
                title: labelled(title),
                instruction: labelled(instruction),
                dependencies,
                kind: labelled(kind),
                isolation,
            })
        })
        .collect()
}
