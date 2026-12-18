//! `work_items`: the peers of a shared-goal board that opted in propose, list, claim, release and
//! complete items of open work among themselves (TEAMBOARD-9).
//!
//! The list belongs to the driver and lives in the team's mail beside the inboxes, under the same
//! lock, so two peers that name one item are ordered and the second is told it lost. The owner of a
//! claim is always the calling delegate's own task id, taken from the driver's record of who it
//! started, and never from an argument. What is routing here is the item id and the action, which a
//! context that has met something untrusted may not decide. The words of a title and description
//! are a peer's: they are stored as untrusted with the confidentiality of the proposer's context,
//! read by nothing here but for their length, and handed back under the join of the labels of what
//! is shown.
//!
//! A call creates no delegate, adds no route and widens no tool: it changes the list and nothing
//! else.

use super::{Produced, Tools, named_argument};
use bravebot_core::event::Sink;
use bravebot_core::label::{Integrity, Label, taint_all};
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use bravebot_core::work::{Item, Refusal, WorkList};
use serde_json::Value;

/// Take the call of a delegate that is a task of a board with an open-work list and say what
/// became of it.
///
/// Every refusal is the driver's own words and names only ids the driver assigned, task ids the
/// board declares and numbers. A call from a delegate of a board with no list is answered as an
/// unknown name is, at the dispatch arm.
pub(super) fn work_items<S: Sink>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    arguments: &Value,
) -> Produced {
    let Some(team) = tools.team.as_ref() else {
        return Produced::problem("error: no such tool 'work_items'");
    };
    let own = team.own.clone();
    let mail = std::sync::Arc::clone(&team.mail);
    let Some(action) = arguments.get("action").and_then(Value::as_str) else {
        return Produced::problem(
            "error: 'action' is required: list, propose, claim, release or complete",
        );
    };
    let result = match action {
        "list" => mail.with_work(|list| listing(list)),
        "propose" => {
            let (Some(title), description) = (
                named_argument(arguments, "title"),
                named_argument(arguments, "description"),
            ) else {
                return Produced::problem("error: 'title' is required to propose an item");
            };
            let title = match policy.read_planner_argument("work_items", "title", &title) {
                Ok(title) => title,
                Err(denial) => return Produced::problem(format!("refused: {denial}")),
            };
            let description = match description {
                Some(description) => {
                    match policy.read_planner_argument("work_items", "description", &description) {
                        Ok(description) => description,
                        Err(denial) => return Produced::problem(format!("refused: {denial}")),
                    }
                }
                None => String::new(),
            };
            // The words are a peer's: kept as untrusted whatever the proposer's context is, with the
            // confidentiality of that context, as a restored item is (TEAMBOARD-9).
            let label = Label::new(Integrity::Untrusted, policy.context_label().confidentiality);
            mail.with_work(|list| match list.propose(&own, &title, &description, label) {
                Ok(item) => Produced::new(
                    Labelled::trusted(format!(
                        "{} is open. Proposing starts no task and assigns nothing: a peer claims it.",
                        item.id()
                    )),
                    "the open-work list",
                    format!("proposed {}", item.id()),
                ),
                Err(refusal) => Produced::problem(refused(&refusal)),
            })
        }
        "claim" | "release" | "complete" => {
            let Some(item) = named_argument(arguments, "item") else {
                return Produced::problem(format!("error: 'item' is required to {action}"));
            };
            let item = match policy.read_planner_argument("work_items", "item", &item) {
                Ok(item) => item,
                Err(denial) => return Produced::problem(format!("refused: {denial}")),
            };
            mail.with_work(|list| change(list, action, &item, &own))
        }
        _ => {
            return Produced::problem(
                "error: 'action' must be list, propose, claim, release or complete",
            );
        }
    };
    result.unwrap_or_else(|| Produced::problem("error: no such tool 'work_items'"))
}

/// Apply a claim, release or complete to the list for the task `own`.
fn change(list: &mut WorkList, action: &str, item: &str, own: &str) -> Produced {
    let done = match action {
        "claim" => list.claim(item, own),
        "release" => list.release(item, own),
        _ => list.complete(item, own),
    };
    match done {
        Ok(()) => Produced::new(
            Labelled::trusted(format!("{item}: {action} done.")),
            "the open-work list",
            format!("{action} {item}"),
        ),
        Err(refusal) => Produced::problem(refused(&refusal)),
    }
}

/// The items as the list shows them to a peer. The ids, statuses and task ids are the driver's. The
/// words are a peer's and carry the join of the labels they were stored under.
fn listing(list: &WorkList) -> Produced {
    let counts = list.counts();
    let mut text = format!(
        "{} open, {} claimed, {} done.",
        counts.open, counts.claimed, counts.done
    );
    for item in list.items() {
        text.push('\n');
        text.push_str(&line(item));
    }
    let label = taint_all(list.items().iter().map(Item::label));
    Produced::new(
        Labelled::new(text, label),
        "the open-work list",
        format!("listed {} item(s)", list.items().len()),
    )
}

fn line(item: &Item) -> String {
    let held = match item.owner() {
        Some(owner) => format!(", held by {owner}"),
        None => String::new(),
    };
    let described = match item.description() {
        "" => String::new(),
        description => format!(": {description}"),
    };
    format!(
        "{} [{}{held}] proposed by {}: {}{described}",
        item.id(),
        item.status().as_str(),
        item.proposer(),
        item.title()
    )
}

/// The driver's words for a call that changed nothing.
fn refused(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Full => format!(
            "refused: the list already holds {} items, which is as many as it will. Nothing was \
             added.",
            bravebot_core::work::MOST_ITEMS
        ),
        Refusal::NoTitle => "refused: an item needs a title. Nothing was added.".to_string(),
        Refusal::TitleTooLong(length) => format!(
            "refused: the title is {length} characters and a title holds at most {}. Nothing was \
             added.",
            bravebot_core::work::MOST_TITLE_CHARACTERS
        ),
        Refusal::DescriptionTooLong(length) => format!(
            "refused: the description is {length} characters and a description holds at most {}. \
             Nothing was added.",
            bravebot_core::work::MOST_DESCRIPTION_CHARACTERS
        ),
        Refusal::Unknown => "refused: the list holds no such item. Nothing changed.".to_string(),
        Refusal::Taken(owner) => format!(
            "refused: conflict, the item is already claimed by {owner}. Nothing changed; take \
             another item."
        ),
        Refusal::AlreadyDone => "refused: the item is done. Nothing changed.".to_string(),
        Refusal::NotOwner(owner) => format!(
            "refused: the item is held by {owner}, and only its holder may release or complete \
             it. Nothing changed."
        ),
        Refusal::NotClaimed => {
            "refused: the item is open, so there is no claim to release or complete. Nothing \
             changed."
                .to_string()
        }
    }
}
