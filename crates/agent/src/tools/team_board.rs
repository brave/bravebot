//! `team_board`: the planner declares the tasks of a team of delegates and the order they depend on
//! (DELEGATE-37, DELEGATE-39, TEAMBOARD-1 to TEAMBOARD-5).
//!
//! What is routing here is each task's `kind`, which the gate compares with the enumerated set.
//! The call starts nothing: the board it returns is kept by the turn, and the driver starts a task
//! when its dependencies are finished by the driver's own record.

use super::{Produced, Tools};
use bravebot_core::board::{Proposed, ProposedAcceptance};
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use serde_json::Value;

/// Tag the request, including held calls. A client must never infer the operation
/// from a localized verb, the planner's reason or the wording of an error.
pub(super) fn operation(arguments: &Value) -> &'static str {
    match arguments.get("action") {
        Some(action) if action == "status" => "status",
        Some(_) => "invalid",
        None if arguments
            .get("expected_revision")
            .is_some_and(|value| !value.is_null()) =>
        {
            if arguments
                .get("tasks")
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty)
            {
                "emptyAppend"
            } else {
                "append"
            }
        }
        None => "write",
    }
}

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
    if let Some(action) = arguments.get("action") {
        if action != "status"
            || arguments.as_object().is_none_or(|fields| {
                fields
                    .keys()
                    .any(|key| !matches!(key.as_str(), "action" | super::WHY))
            })
        {
            return Produced::problem(
                "refused: to inspect the board send only action=status and why. To write or append tasks omit action.",
            );
        }
        return status(policy, tools.board.as_ref());
    }
    let proposed = match tasks_in(arguments) {
        Ok(proposed) => proposed,
        Err(refusal) => return Produced::problem(refusal),
    };
    let acceptance = match acceptance_in(arguments) {
        Ok(acceptance) => acceptance,
        Err(refusal) => return Produced::problem(refusal),
    };
    // An `expected_revision` makes the call an append to the board the turn holds, which is allowed
    // while tasks run and replaces nothing (TEAMBOARD-6). An append keeps the checkpoint the board
    // holds and cannot name another, so one that names a checkpoint is refused rather than ignored.
    match revision_in(arguments) {
        Ok(Some(expected)) => {
            if acceptance.is_some() {
                return Produced::problem(
                    "refused: an append keeps the acceptance the board holds and cannot name \
                     another; write the board again to change it",
                );
            }
            return append(policy, tools, expected, &proposed);
        }
        Ok(None) => {}
        Err(refusal) => return Produced::problem(refusal),
    }
    // A board written again replaces the one before it only where nothing of it is still running or
    // held (DELEGATE-39). Decided from the driver's own statuses.
    if tools.board_running {
        return Produced::problem(
            "refused: the current board has a task still running or pending work on hold",
        );
    }
    let board = match policy.before_team_board_with(&proposed, acceptance.as_ref()) {
        Ok(board) => board,
        Err(denial) => return Produced::problem(format!("refused: {denial}")),
    };
    let count = board.tasks().len();
    // A replacement continues the count of the board it replaces, so an append written against the
    // old board names a revision that no longer exists (TEAMBOARD-6).
    let board = board.at_revision(tools.board.as_ref().map_or(0, |held| held.revision()) + 1);
    let starting = board.starting_ids().join(", ");
    let starting = match starting.is_empty() {
        true => "none".to_string(),
        false => starting,
    };
    let held = match board.checkpoint() {
        Some(checkpoint) => format!(
            " Task(s) {} start only after you have finished '{}' and '{}' and a person has \
             accepted that pair; nothing a report says releases them.",
            checkpoint.protected().join(", "),
            checkpoint.producer(),
            checkpoint.reviewer()
        ),
        None => String::new(),
    };
    let mut produced = Produced::new(
        Labelled::trusted(format!(
            "the board has {count} task(s) at revision {}. The driver starts the tasks with no \
             dependency now: {starting}. A task starts when every task it depends on has finished, \
             within the bounds on delegates, and its report reaches you as each delegate ends.{held}",
            board.revision()
        )),
        "the board",
        format!("a board of {count} task(s)"),
    );
    produced.board = Some(board);
    produced
}

/// Return driver facts only. Never return a board to the scheduler on a read.
fn status<S: Sink>(
    policy: &mut Policy<'_, S>,
    board: Option<&bravebot_core::board::Board>,
) -> Produced {
    if let Err(denial) = policy.before_team_status() {
        return Produced::problem(format!("refused: {denial}"));
    }
    let Some(board) = board.filter(|board| !board.is_empty()) else {
        return Produced::new(
            Labelled::trusted("No team board exists. To create one, send tasks without action or expected_revision.".to_string()),
            "the board",
            "No team board yet",
        );
    };
    let tasks = board.tasks();
    let states = tasks
        .iter()
        .map(|task| format!("{}={}", task.id(), task.status().as_str()))
        .collect::<Vec<_>>()
        .join(", ");
    let count = tasks.len();
    let finished = tasks
        .iter()
        .filter(|task| task.status() == bravebot_core::board::Status::Finished)
        .count();
    let summary = format!("{finished} of {count} finished");
    Produced::new(
        Labelled::trusted(format!(
            "Board revision {}, target {}. {summary}. {states}. Delegate reports arrive automatically. Do not poll.",
            board.revision(),
            board.target()
        )),
        "the board",
        summary,
    )
}

/// Add the tasks a `team_board` call names to the board the turn holds, against the revision the
/// planner wrote it for (TEAMBOARD-6).
///
/// The gate decides whether the append is taken and returns the whole board, so a refusal leaves
/// the turn's board as it was and starts nothing. The answer names the revision and the ids the
/// driver will start, which are the driver's own values.
fn append<S: Sink>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    expected: u64,
    proposed: &[Proposed],
) -> Produced {
    let Some(held) = tools.board.take() else {
        return Produced::problem(
            "error: no board is held to append to. Create one with tasks and omit expected_revision.",
        );
    };
    let appended = match policy.before_team_append(&held, expected, proposed) {
        Ok(appended) => appended,
        Err(denial) => return Produced::problem(format!("refused: {denial}")),
    };
    let added = proposed.len();
    let ready: Vec<&str> = appended
        .ready()
        .into_iter()
        .filter(|&at| at >= held.tasks().len())
        .filter_map(|at| appended.tasks().get(at))
        .map(|task| task.id())
        .collect();
    let ready = match ready.is_empty() {
        true => "none".to_string(),
        false => ready.join(", "),
    };
    let mut produced = Produced::new(
        Labelled::trusted(format!(
            "{added} task(s) were added. The board has {} task(s) at revision {}. Tasks that \
             were already running, finished or waiting are unchanged. The driver starts the new \
             tasks that are ready now: {ready}. A new task starts when every task it depends on \
             has finished, within the bounds on delegates.",
            appended.tasks().len(),
            appended.revision()
        )),
        "the board",
        format!("{added} task(s) added to the board"),
    );
    produced.board = Some(appended);
    produced.appended = true;
    produced
}

/// The revision an append names, or `None` for a call that writes a board. A value that is not a
/// whole number is refused with the call.
fn revision_in(arguments: &Value) -> Result<Option<u64>, String> {
    match arguments.get("expected_revision") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or_else(|| {
            "error: 'expected_revision' must be a whole number, the revision of the board you are \
             adding to"
                .to_string()
        }),
    }
}

/// The checkpoint a `team_board` call names, each id labelled as the tool layer labels every
/// argument: untrusted and public. The gate reads them from the context and not by this label.
fn acceptance_in(arguments: &Value) -> Result<Option<ProposedAcceptance>, String> {
    let labelled = |text: &str| Labelled::new(text.to_string(), Label::untrusted_public());
    let asked = match arguments.get("acceptance") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(asked)) => asked,
        Some(_) => return Err("error: 'acceptance' must be an object".to_string()),
    };
    let id = |key: &str| {
        asked
            .get(key)
            .and_then(Value::as_str)
            .map(labelled)
            .ok_or_else(|| format!("error: 'acceptance' needs '{key}', a task id"))
    };
    let protected = match asked.get("protected") {
        Some(Value::Array(named)) => named
            .iter()
            .map(|name| {
                name.as_str().map(labelled).ok_or_else(|| {
                    "error: 'acceptance.protected' must be a list of task ids".to_string()
                })
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err("error: 'acceptance' needs 'protected', a list of task ids".to_string()),
    };
    Ok(Some(ProposedAcceptance {
        producer: id("producer")?,
        reviewer: id("reviewer")?,
        protected,
    }))
}

/// The tasks a `team_board` call declares, each field labelled as the tool layer labels every
/// argument: untrusted and public. The gate reads them from the context and not by this label.
fn tasks_in(arguments: &Value) -> Result<Vec<Proposed>, String> {
    let Some(tasks) = arguments.get("tasks").and_then(Value::as_array) else {
        return Err("error: 'tasks' is required and must be a list of tasks for writes. To inspect the board use action=status.".to_string());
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
