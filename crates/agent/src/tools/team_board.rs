//! `team_board`: the planner declares the tasks of a team of delegates and the order they depend on
//! (DELEGATE-37, DELEGATE-39, TEAMBOARD-1 to TEAMBOARD-5).
//!
//! What is routing here is each task's `kind`, which the gate compares with the enumerated set.
//! The call starts nothing: the board it returns is kept by the turn, and the driver starts a task
//! when its dependencies are finished by the driver's own record.
//!
//! A board is written in one of two forms (TEAMBOARD-8): explicit `tasks`, or a shared `goal` with a
//! `peer_count` and one `kind`, which the driver expands into that many ordinary tasks with no
//! dependency before the gate sees them.

use super::{Produced, Tools};
use bravebot_core::board::{MOST_TASKS, Proposed, ProposedAcceptance};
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
    let proposed = match proposed_in(arguments) {
        Ok(proposed) => proposed,
        Err(refusal) => return Produced::problem(refusal),
    };
    let open_work = match open_work_in(arguments) {
        Ok(open_work) => open_work,
        Err(refusal) => return Produced::problem(refusal),
    };
    let groups = match groups_in(arguments) {
        Ok(groups) => groups,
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
    let shared_goal = ["goal", "peer_count", "kind"]
        .into_iter()
        .any(|key| !matches!(arguments.get(key), None | Some(Value::Null)));
    // A replacement continues the count of the board it replaces, so an append written against the
    // old board names a revision that no longer exists (TEAMBOARD-6). The shared-goal mark is the
    // form the call used, which `proposed_in` has already held apart from `tasks` (DELEGATE-57).
    let board = board
        .at_revision(tools.board.as_ref().map_or(0, |held| held.revision()) + 1)
        .with_open_work(open_work)
        .with_shared_goal(shared_goal);
    // The groups are checked against the ids the board declared, and a call whose groups fail any
    // check declares no board (DELEGATE-57).
    let board = match board.with_groups(groups) {
        Ok(board) => board,
        Err(fault) => return Produced::problem(format!("refused: {fault}")),
    };
    // The typed fields a message may hold are read after the gate has accepted the board, so only a
    // context that has met nothing untrusted declares them (TEAMBOARD-12). A declaration the
    // shape grammar cannot read refuses the board, as a bad group does.
    let board = match fields_in(arguments) {
        Ok(fields) => board.with_message_fields(fields),
        Err(refusal) => return Produced::problem(refusal),
    };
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
        return Produced::problem("error: no board is held to append to");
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

/// The canonical text of the typed fields a `team_board` call declares for its messages, in the
/// shape grammar of SERVERS-33 (TEAMBOARD-12), or `None` where it declares none. A value the
/// grammar cannot read is refused with the call, naming the field where one field is at fault.
fn fields_in(arguments: &Value) -> Result<Option<String>, String> {
    match arguments.get("fields") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => bravebot_config::shape::Shape::parse(value)
            .map(|shape| Some(shape.to_value().to_string()))
            .map_err(|_| {
                let named = unreadable_field(value)
                    .map(|name| format!(". The grammar cannot read the field {name}"))
                    .unwrap_or_default();
                format!(
                    "refused: 'fields' must name at most the fields a result shape may, each an \
                     enum of listed values, a number or integer in a range, a boolean, an id of \
                     bounded length and fixed alphabet, or a short list of integers, enums or \
                     ids{named}"
                )
            }),
    }
}

/// The first field of a `fields` object, in name order, that the shape grammar cannot read on its
/// own, quoted and cut to 40 characters, so a refused board names it (TEAMBOARD-12). `None` where
/// the fault is the whole object: not an object, empty, or holding too many fields. Only a board
/// call the gate has accepted, from a context that has met nothing untrusted, reaches this.
fn unreadable_field(value: &Value) -> Option<String> {
    value.as_object()?.iter().find_map(|(name, spec)| {
        let mut alone = serde_json::Map::new();
        alone.insert(name.clone(), spec.clone());
        bravebot_config::shape::Shape::parse(&Value::Object(alone))
            .is_err()
            .then(|| format!("{:?}", name.chars().take(40).collect::<String>()))
    })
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

/// The inputs of the shared-goal form, which are mutually exclusive with `tasks` (TEAMBOARD-8).
const SHARED_INPUTS: [&str; 3] = ["goal", "peer_count", "kind"];

/// The communication groups a call declares (DELEGATE-57): a list of `{name, members}`. Only the
/// shared-goal form takes them, so a call that names them beside `tasks` or an append is refused
/// rather than ignored. The form of each name and the members are checked against the board by
/// [`bravebot_core::board::Board::with_groups`], and a list longer than the cap is refused before
/// any element is read.
fn groups_in(arguments: &Value) -> Result<Vec<bravebot_core::board::CommunicationGroup>, String> {
    let listed = match arguments.get("groups") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(listed)) => listed,
        Some(_) => {
            return Err("error: 'groups' must be a list of {name, members} objects".to_string());
        }
    };
    let shared = SHARED_INPUTS
        .into_iter()
        .all(|key| !matches!(arguments.get(key), None | Some(Value::Null)));
    if !shared || !matches!(arguments.get("tasks"), None | Some(Value::Null)) {
        return Err(
            "error: 'groups' belongs to the shared-goal form: give 'goal', 'peer_count' and \
             'kind' with it, and not with 'tasks'"
                .to_string(),
        );
    }
    if listed.len() > bravebot_core::board::MOST_GROUPS {
        return Err(format!(
            "refused: {}",
            bravebot_core::board::Fault::TooManyGroups(listed.len())
        ));
    }
    listed
        .iter()
        .map(|group| {
            let name = group.get("name").and_then(Value::as_str);
            let members = group.get("members").and_then(Value::as_array);
            let (Some(name), Some(members)) = (name, members) else {
                return Err(
                    "error: every group needs 'name', a string, and 'members', a list \
                            of task ids"
                        .to_string(),
                );
            };
            if members.len() > bravebot_core::board::MOST_GROUP_MEMBERS {
                return Err(format!(
                    "refused: {}",
                    bravebot_core::board::Fault::GroupSize {
                        group: name.to_string(),
                        members: members.len(),
                    }
                ));
            }
            let members = members
                .iter()
                .map(|member| {
                    member
                        .as_str()
                        .map(str::to_string)
                        .ok_or_else(|| "error: 'members' must be a list of task ids".to_string())
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok((name.to_string(), members))
        })
        .collect()
}

/// Whether the call opts the peers into an open-work list (TEAMBOARD-9). Only the shared-goal form
/// takes the flag, so one that names it beside `tasks` or an append is refused rather than ignored.
fn open_work_in(arguments: &Value) -> Result<bool, String> {
    let flag = match arguments.get("open_work") {
        None => return Ok(false),
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err("error: 'open_work' must be true or false".to_string()),
    };
    let shared = SHARED_INPUTS
        .into_iter()
        .all(|key| !matches!(arguments.get(key), None | Some(Value::Null)));
    if !shared || !matches!(arguments.get("tasks"), None | Some(Value::Null)) {
        return Err(
            "error: 'open_work' belongs to the shared-goal form: give 'goal', 'peer_count' and \
             'kind' with it, and not with 'tasks'"
                .to_string(),
        );
    }
    Ok(flag)
}

/// The tasks a `team_board` call declares: the explicit list, or the peers a shared goal expands
/// into. A shared goal is one initial board, so it cannot append or name a checkpoint.
fn proposed_in(arguments: &Value) -> Result<Vec<Proposed>, String> {
    let given = |key: &str| !matches!(arguments.get(key), None | Some(Value::Null));
    let shared: Vec<&str> = SHARED_INPUTS.into_iter().filter(|key| given(key)).collect();
    if shared.is_empty() {
        return tasks_in(arguments);
    }
    let named = shared.join(", ");
    if given("tasks") {
        return Err(format!(
            "error: 'tasks' cannot be given with {named}; give either the explicit 'tasks' or a \
             shared 'goal' with 'peer_count' and 'kind', not both"
        ));
    }
    for key in ["expected_revision", "acceptance"] {
        if given(key) {
            return Err(format!(
                "error: '{key}' cannot be given with a shared goal ({named}), which only launches \
                 a new board; write explicit 'tasks' to append or to name a checkpoint"
            ));
        }
    }
    peers_in(arguments)
}

/// The peers of a shared goal: `peer_count` tasks named `peer-1` to `peer-N`, each of the one
/// `kind`, none depending on another, each told the same goal and roster and its own id.
///
/// The count is bounded before any task is built, so a large number builds nothing. No role, leader
/// or dependency is assigned: what each peer takes is for the peers to settle with each other through
/// `message_session` (DELEGATE-42). A lone peer is told to do it all. A peer whose kind is not given
/// `message_session` by its definition's `tools:` line is told to take the part its position in the
/// roster names, since the driver does not widen what a kind may call.
fn peers_in(arguments: &Value) -> Result<Vec<Proposed>, String> {
    let goal = match arguments.get("goal") {
        None | Some(Value::Null) => {
            return Err("error: 'goal' is required with 'peer_count' and 'kind'".to_string());
        }
        Some(Value::String(goal)) if !goal.trim().is_empty() => goal,
        Some(_) => return Err("error: 'goal' must be a non-empty string".to_string()),
    };
    let count = match arguments.get("peer_count") {
        None | Some(Value::Null) => {
            return Err("error: 'peer_count' is required with 'goal' and 'kind'".to_string());
        }
        Some(value) => value
            .as_u64()
            .and_then(|count| usize::try_from(count).ok())
            .filter(|count| (1..=MOST_TASKS).contains(count))
            .ok_or_else(|| {
                format!("error: 'peer_count' must be a whole number from 1 to {MOST_TASKS}")
            })?,
    };
    let kind = match arguments.get("kind") {
        None | Some(Value::Null) => {
            return Err("error: 'kind' is required with 'goal' and 'peer_count'".to_string());
        }
        Some(Value::String(kind)) => kind,
        Some(_) => return Err("error: 'kind' must be a string".to_string()),
    };
    let ids: Vec<String> = (1..=count).map(|n| format!("peer-{n}")).collect();
    let roster = ids.join(", ");
    let how = if count == 1 {
        "You are the only peer and nobody else works on this goal, so do all of it and do not \
         message anyone. When it is done, report what you did and found."
            .to_string()
    } else {
        format!(
            "Nobody leads and nobody has assigned you a part. If message_session is among your \
             tools, use it, with a peer's id as the target, to tell the other peers what you \
             intend to take and to learn what they have taken. Settle the division of work with \
             them directly, choose your own share, and do not duplicate work another peer has \
             taken. Keep your messages few and short. If message_session is not among your tools, \
             you cannot coordinate: take the part of the goal that comes from dividing it into \
             {count} equal parts in the order of the ids, the one at your own position in the \
             roster, and say in your report what you took. When your share is done, report what \
             you did and found."
        )
    };
    // The peers are read by `tasks_in` as a written list is, so they are labelled and checked as one.
    let written: Vec<Value> = ids
        .iter()
        .map(|id| {
            serde_json::json!({
                "id": id,
                "title": format!("Peer {id} of {count}"),
                "instruction": format!(
                    "You are {id}, one of {count} equal peers working on one shared goal.\n\n\
                     Goal: {goal}\n\n\
                     The peers, each with this same goal: {roster}.\n\n{how}"
                ),
                "kind": kind,
            })
        })
        .collect();
    tasks_in(&serde_json::json!({ "tasks": written }))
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
            let pool = match task.get("pool") {
                None | Some(Value::Null) => None,
                Some(Value::String(pool)) => Some(labelled(pool)),
                Some(_) => return Err("error: 'pool' must be a string".to_string()),
            };
            Ok(Proposed {
                id: labelled(id),
                title: labelled(title),
                instruction: labelled(instruction),
                dependencies,
                kind: labelled(kind),
                isolation,
                pool,
            })
        })
        .collect()
}
