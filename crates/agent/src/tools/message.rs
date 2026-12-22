//! `message_session`: the planner of a background session puts text to another background session
//! (MSG-1 to MSG-5, MSG-10).
//!
//! What is routing here is the target's name, which the policy layer reads and a person approves
//! by name. The text is the planner's own words, carried to that session's process and read by
//! nothing on the way.

use super::{Produced, Tools, named_argument, names, untrusted_argument};
use crate::confirm::{Confirmer, MessageDecision, MessageRequest};
use crate::conversation::Composed;
use crate::messages::{Delivery, Found, GroupReach, TeamDelivery};
use crate::report::{Reporter, SentMessage};
use bravebot_core::event::Sink;
use bravebot_core::message::{
    Answered, EVERYONE, MOST_PER_TARGET_PER_TURN, MOST_TEAM_RECIPIENTS, Sent,
};
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use serde_json::Value;

/// Put the text a delegate of a team wrote to the task it named and say what became of it
/// (DELEGATE-42 to DELEGATE-46).
///
/// Every refusal is the driver's own words and names only what the delegate asked for. Nobody is
/// asked: swarm on and a declared board are the approval of the route (DELEGATE-48). The target is
/// compared with the ids the board declares after the gate has passed, so a delegate that has met
/// untrusted content learns nothing about the board (DELEGATE-43). The text is stored for the
/// receiver and read by nothing on the way (DELEGATE-45).
pub(super) fn team_message<S: Sink, R: Reporter>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    reporter: &mut R,
    arguments: &Value,
) -> Produced {
    // A call that gives a `to` list is a send to several tasks or to the board (DELEGATE-56). A call
    // that gives only `target` is the single-task send of DELEGATE-42.
    if names(arguments, "group") {
        return team_message_to_group(policy, tools, reporter, arguments);
    }
    if names(arguments, "to") {
        return team_message_to_many(policy, tools, reporter, arguments);
    }
    let (Some(target), Some(text)) = (
        named_argument(arguments, "target"),
        named_argument(arguments, "text"),
    ) else {
        return Produced::problem(
            "error: 'target' and 'text' are required and must be strings: the id of the task, \
             and what to tell it",
        );
    };
    let Some(team) = tools.team.as_ref() else {
        return Produced::problem("error: no such tool 'message_session'");
    };
    let declared = team.mail.declared_through(team.known);
    let message = match policy.before_team_message(&target, &text, &team.own, &declared) {
        Ok(message) => message,
        Err(denial) => return Produced::problem(format!("refused: {denial}")),
    };
    let asked_for = message.target();
    let delivery = deliver_to_task(policy, team, &message, reporter);
    match delivery {
        TeamDelivery::Queued(_) => Produced::new(
            Labelled::trusted(format!(
                "the message is held for the task '{asked_for}'. It is read at the start of that \
                 delegate's next request, and a message starts no task."
            )),
            String::new(),
            format!("message sent to task {asked_for}"),
        ),
        refused => Produced::problem(refusal_for(refused, asked_for, team.mail.bounds())),
    }
}

/// Put one gated message in the inbox of the task it names and record it, with the sender's
/// delegate number as the driver holds it and the label the gate gave (DELEGATE-43, DELEGATE-56).
///
/// What the person is told about the board's traffic is counts and task ids the driver holds, so
/// it is said to the person and never put in the sender's answer (DELEGATE-54, DELEGATE-55). Every
/// delivery of a send to several tasks, to the board or to a group goes through here on its own,
/// so the board's allowance and traffic window count each recipient exactly as they count a send
/// to one task.
fn deliver_to_task<S: Sink, R: Reporter>(
    policy: &mut Policy<'_, S>,
    team: &crate::messages::Team,
    message: &bravebot_core::message::SessionMessage,
    reporter: &mut R,
) -> TeamDelivery {
    let delivery = team.mail.send(&team.own, team.id, message);
    policy.record_team_message(&bravebot_core::message::TeamSent {
        from: team.id,
        to: delivery.receiver(),
        label: message.label(),
        length: message.text().chars().count(),
        outcome: delivery.word(),
    });
    for notice in team.mail.take_notices() {
        if let crate::messages::TeamNotice::TrafficHigh(warning) = &notice {
            policy.record_team_traffic(warning);
        }
        reporter.notice(notice.said());
    }
    delivery
}

/// The sentence a delivery that kept nothing is answered with. `Queued` is not one. `bounds` is the
/// figures in force for this turn, the most messages one task may put to one other and the most a
/// task holds unread, which a person may have raised or lowered (DELEGATE-46).
fn refusal_for(delivery: TeamDelivery, asked_for: &str, bounds: (usize, usize)) -> String {
    let (most, held) = bounds;
    match delivery {
        TeamDelivery::Queued(_) => format!("the message is held for the task '{asked_for}'."),
        TeamDelivery::Full => format!(
            "refused: the task '{asked_for}' already holds as many unread messages as it will \
             wait for ({held}), and kept none of this one. Say what is left in your report \
             instead."
        ),
        TeamDelivery::TooMany => format!(
            "refused: you have already sent {most} messages to the task \
             '{asked_for}', which is as many as a run may. Say what is left in your report \
             instead."
        ),
        TeamDelivery::Exhausted => {
            "refused: the board has accepted as many messages in all as the \
             person allowed, and kept none of this one. Messages already sent are still \
             delivered, and your task goes on. Say what is left in your report instead."
                .to_string()
        }
        TeamDelivery::Ended(_) => format!(
            "refused: the delegate of the task '{asked_for}' has ended, so it would not read the \
             message."
        ),
        TeamDelivery::Unknown => format!("refused: the board names no task '{asked_for}'."),
    }
}

/// The recipients a call names with `target` and `to`, in the order written, or `None` where one is
/// not a string. A `to` that is a single string is a list of one. Nothing is checked against the
/// board here; every name goes through the gate on its own.
fn recipients_named(arguments: &Value) -> Option<Vec<String>> {
    let mut asked = Vec::new();
    if names(arguments, "target") {
        asked.push(arguments.get("target")?.as_str()?.to_string());
    }
    match arguments.get("to")? {
        Value::String(one) if !one.trim().is_empty() => asked.push(one.clone()),
        Value::Array(many) => {
            for entry in many {
                let name = entry.as_str().filter(|name| !name.trim().is_empty())?;
                asked.push(name.to_string());
            }
        }
        _ => return None,
    }
    Some(asked)
}

/// Put the text to several tasks or to every task the sender may reach, and say for each what
/// became of it (DELEGATE-56).
///
/// Each name is put through [`Policy::before_team_message`] on its own, against the routes the
/// sender was started with, so a refusal of one stops none of the others and nothing is delivered
/// for a name the gate refused. [`EVERYONE`] stands for the tasks of the sender's routes other than
/// its own whose delegates have not ended: the board's own record, expanded only after the gate has
/// passed for the sender's context, so a delegate that has met untrusted content learns nothing of
/// the board. A list over [`MOST_TEAM_RECIPIENTS`] is refused whole before anything is read.
fn team_message_to_many<S: Sink, R: Reporter>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    reporter: &mut R,
    arguments: &Value,
) -> Produced {
    let Some(text) = named_argument(arguments, "text") else {
        return Produced::problem(
            "error: 'text' is required and must be a string: what to tell the tasks",
        );
    };
    let Some(asked) = recipients_named(arguments) else {
        return Produced::problem(
            "error: 'to' must be a list of task ids, and 'target' a task id, each a non-empty \
             string",
        );
    };
    if asked.len() > MOST_TEAM_RECIPIENTS {
        return Produced::problem(format!(
            "refused: the call names {} recipients and one send names at most \
             {MOST_TEAM_RECIPIENTS}. Nothing was sent. Name fewer, or send to \"{EVERYONE}\" for \
             every task you may reach.",
            asked.len()
        ));
    }
    let Some(team) = tools.team.as_ref() else {
        return Produced::problem("error: no such tool 'message_session'");
    };
    let declared = team.mail.declared_through(team.known);
    // The gate is asked once for the sender's context, the setting and the text before the board is
    // read, with a route made for the question that names no task of the board, so a refusal for
    // either says nothing of the board and a text that is too long is refused once, not for each name.
    let probe = untrusted_argument(EVERYONE.to_string());
    if let Err(denial) =
        policy.before_team_message(&probe, &text, &team.own, &[EVERYONE.to_string()])
    {
        return Produced::problem(format!("refused: {denial}"));
    }
    let mut recipients: Vec<String> = Vec::new();
    let mut add = |name: String| {
        if !recipients.contains(&name) {
            recipients.push(name);
        }
    };
    for name in asked {
        if name == EVERYONE {
            for peer in team.mail.reachable(&team.own, team.known) {
                add(peer);
            }
        } else {
            add(name);
        }
    }
    if recipients.is_empty() {
        return Produced::problem(
            "refused: no other task of the board is left to reach, since each has ended or the \
             board has no other. Nothing was sent.",
        );
    }
    send_to_each(policy, team, reporter, &text, &recipients, &declared)
}

/// Put the text to the members of the group the call names, and say for each what became of it
/// (DELEGATE-57).
///
/// The group is the board's own record: its name is looked up and the sender's membership read
/// after the gate has passed for the sender's context, so a delegate that has met untrusted
/// content learns nothing of the groups. A sender that is not a member, and a name no group has,
/// are refused in the same words and deliver nothing. The members reached are those within the
/// sender's routes whose delegates have not ended, never the sender, and each goes through the
/// gate on its own as in [`team_message_to_many`]. `group` may not be combined with `target` or
/// `to`, so one send names one audience.
fn team_message_to_group<S: Sink, R: Reporter>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    reporter: &mut R,
    arguments: &Value,
) -> Produced {
    let Some(text) = named_argument(arguments, "text") else {
        return Produced::problem(
            "error: 'text' is required and must be a string: what to tell the group",
        );
    };
    let Some(group) = arguments
        .get("group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|group| !group.is_empty())
    else {
        return Produced::problem("error: 'group' must be the name of a group, a string");
    };
    if names(arguments, "target") || names(arguments, "to") {
        return Produced::problem(
            "refused: a send names a group or tasks, not both. Nothing was sent.",
        );
    }
    let Some(team) = tools.team.as_ref() else {
        return Produced::problem("error: no such tool 'message_session'");
    };
    let declared = team.mail.declared_through(team.known);
    let probe = untrusted_argument(EVERYONE.to_string());
    if let Err(denial) =
        policy.before_team_message(&probe, &text, &team.own, &[EVERYONE.to_string()])
    {
        return Produced::problem(format!("refused: {denial}"));
    }
    let recipients = match team.mail.group_reach(group, &team.own, team.known) {
        GroupReach::NoSuchGroup | GroupReach::NotMember => {
            return Produced::problem(
                "refused: you are not a member of a group of that name on this board. Nothing \
                 was sent.",
            );
        }
        GroupReach::Members(members) if members.is_empty() => {
            return Produced::problem(format!(
                "refused: no other member of the group '{group}' is left to reach, since each has \
                 ended or you are its only member. Nothing was sent."
            ));
        }
        GroupReach::Members(members) => members,
    };
    send_to_each(policy, team, reporter, &text, &recipients, &declared)
}

/// Put `text` to each of `recipients` through the gate on its own and answer with what became of
/// each: the one body DELEGATE-56 and DELEGATE-57 sends share.
///
/// The board's allowance and traffic window are decided for each recipient by
/// [`deliver_to_task`], never once for the whole send: a send to the board counts one for every
/// recipient the board accepts, refuses the recipients past the allowance the way a send to one
/// task is refused, and cannot get around the allowance by naming many tasks (DELEGATE-54).
fn send_to_each<S: Sink, R: Reporter>(
    policy: &mut Policy<'_, S>,
    team: &crate::messages::Team,
    reporter: &mut R,
    text: &Labelled<String>,
    recipients: &[String],
    declared: &[String],
) -> Produced {
    let mut lines = Vec::new();
    let mut accepted = 0_usize;
    for (index, name) in recipients.iter().enumerate() {
        // A name the board does not declare is the peer's own word, so it is not repeated: the
        // line says which place in the list it held, and the gate is not asked, since its denial
        // for an unknown task names the task.
        if !declared.contains(name) {
            lines.push(format!(
                "refused: recipient {}: the board names no such task",
                index + 1
            ));
            continue;
        }
        let target = untrusted_argument(name.clone());
        let message = match policy.before_team_message(&target, text, &team.own, declared) {
            Ok(message) => message,
            Err(denial) => {
                lines.push(format!("refused: task '{name}': {denial}"));
                continue;
            }
        };
        match deliver_to_task(policy, team, &message, reporter) {
            TeamDelivery::Queued(_) => {
                accepted += 1;
                lines.push(format!("accepted: task '{name}'"));
            }
            refused => lines.push(format!(
                "refused: task '{name}': {}",
                refusal_for(refused, name, team.mail.bounds()).trim_start_matches("refused: ")
            )),
        }
    }
    let total = recipients.len();
    let body = format!(
        "{accepted} of {total} recipient(s) accepted and {} refused. Accepted means the driver \
         holds the message for that task: it is read at the start of that delegate's next \
         request, and a delegate that ends first never reads it. A message starts no task.\n{}",
        total - accepted,
        lines.join("\n")
    );
    if accepted == 0 {
        return Produced::problem(body);
    }
    Produced::new(
        Labelled::trusted(body),
        String::new(),
        format!("message sent to {accepted} of {total} task(s)"),
    )
}

/// Put the planner's text to the session it named and say what became of it.
///
/// Every refusal before the person is asked is the driver's own words and names only what the
/// planner asked for: a roster entry is something a person typed, and none of it is handed to the
/// planner (MSG-1). A call from a turn that was offered no way to send is answered as an unknown
/// name is.
pub(super) fn message_session<S: Sink, C: Confirmer, R: Reporter>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    confirmer: &mut C,
    reporter: &mut R,
    arguments: &Value,
) -> Produced {
    let (Some(target), Some(text)) = (
        named_argument(arguments, "target"),
        named_argument(arguments, "text"),
    ) else {
        return Produced::problem(
            "error: 'target' and 'text' are required and must be strings: the name of the \
             session, and what to tell it",
        );
    };
    let Some(messaging) = tools.messaging.as_mut() else {
        return Produced::problem("error: no such tool 'message_session'");
    };

    // Before the roster is read, so a context that has met untrusted content learns nothing about
    // which sessions exist (MSG-2).
    let message = match policy.before_message(&target, &text) {
        Ok(message) => message,
        Err(denial) => return Produced::problem(format!("refused: {denial}")),
    };
    let asked_for = message.target();

    let to = match messaging.courier.find(asked_for) {
        Found::Session(to) => to,
        Found::Missing => {
            return Produced::problem(format!(
                "refused: no session is named '{asked_for}'. Nothing was sent and nobody was asked."
            ));
        }
        Found::Ambiguous => {
            return Produced::problem(format!(
                "refused: more than one session is named '{asked_for}', so the name does not say \
                 which. Nothing was sent and nobody was asked."
            ));
        }
        Found::Itself => {
            return Produced::problem(format!(
                "refused: '{asked_for}' is this session. Nothing was sent and nobody was asked."
            ));
        }
        Found::NotLive => {
            return Produced::problem(format!(
                "refused: no process is running the session named '{asked_for}', and a message \
                 starts nothing. Nothing was sent and nobody was asked."
            ));
        }
    };

    if messaging.ledger.is_full_for(&to.id) {
        return Produced::problem(format!(
            "refused: this turn has already put {MOST_PER_TARGET_PER_TURN} messages to the session \
             named '{asked_for}', which is as many as a turn may. Nothing was sent and nobody was \
             asked. Say what is left in your answer instead."
        ));
    }
    // Counted before the person is asked, so a planner that keeps putting the same question to a
    // person who keeps declining is stopped by the bound a sender that keeps sending is.
    messaging.ledger.count(&to.id);

    let label = message.label();
    let length = message.text().chars().count();
    let answered = if messaging.ledger.is_covered(&to.id, label) {
        Answered::Covered
    } else {
        let request = MessageRequest {
            name: to.name.clone(),
            state: to.state.clone(),
            directory: to.directory.clone(),
            text: message.text().to_string(),
            label,
        };
        match confirmer.confirm_message(&request) {
            MessageDecision::Once => Answered::Once,
            MessageDecision::ForTheTurn => {
                messaging.ledger.cover(&to.id, label);
                Answered::ForTheTurn
            }
            MessageDecision::Decline => Answered::Declined,
        }
    };
    let own_id = messaging.courier.own_id().to_string();
    if answered == Answered::Declined {
        policy.record_message(&Sent {
            from: &own_id,
            to: &to.id,
            label,
            length,
            answered,
            outcome: "not sent",
        });
        // The planner is not told why: a refusal it could read a reason into is one it could argue
        // with (MSG-3).
        return Produced::problem("the message was not sent");
    }

    let delivery = messaging
        .courier
        .deliver(&to, &label.to_string(), message.text());
    policy.record_message(&Sent {
        from: &own_id,
        to: &to.id,
        label,
        length,
        answered,
        outcome: delivery.word(),
    });
    match delivery {
        Delivery::Queued => {
            reporter.message_sent(SentMessage {
                to: to.id.clone(),
                name: to.name.clone(),
                label: label.to_string(),
                text: message.text().to_string(),
            });
            let mut produced = Produced::new(
                Labelled::trusted(format!(
                    "the message is queued in the process of the session named '{asked_for}'. \
                     That does not say its planner has read it: it is read at the start of that \
                     planner's next request, and a message starts no turn."
                )),
                String::new(),
                format!("message sent to {}", crate::messages::shown_name(&to.name)),
            );
            produced.message_sent = Some(Composed::MessageSent {
                to: to.id.clone(),
                name: crate::messages::shown_name(&to.name),
                label: label.to_string(),
                text: message.text().to_string(),
            });
            produced
        }
        Delivery::Full => Produced::problem(format!(
            "refused: the session named '{asked_for}' already holds as many messages as it will \
             wait for, and kept none of this one. Say what is left in your answer instead."
        )),
        Delivery::TooLong => Produced::problem(format!(
            "refused: the session named '{asked_for}' refuses a message that long and kept none \
             of it. Say it in less."
        )),
        Delivery::Stopping => Produced::problem(format!(
            "refused: the process of the session named '{asked_for}' is ending, so it would not \
             read the message."
        )),
        Delivery::Unknown => Produced::problem(format!(
            "refused: the session named '{asked_for}' does not know this one, so it kept nothing."
        )),
        Delivery::Unreached => Produced::problem(format!(
            "error: the process of the session named '{asked_for}' did not answer, so it is not \
             known whether the message was queued. Do not send it again unless that session's \
             answer shows it did not arrive."
        )),
    }
}
