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
use bravebot_core::label::Integrity;
use bravebot_core::message::{
    Answered, CarriedReferences, EVERYONE, MOST_PER_TARGET_PER_TURN, MOST_TEAM_RECIPIENTS, Sent,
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
    // A `refs` that is not a list of strings is refused for every form of send before anything else
    // is read, so a wrong type is never taken for no references (DELEGATE-45).
    if let Some(problem) = refs_problem(arguments) {
        return Produced::problem(problem);
    }
    // A call that gives a `to` list is a send to several tasks or to the board (DELEGATE-56). A call
    // that gives only `target` is the single-task send of DELEGATE-42.
    let fallen = policy.context_integrity() != Integrity::Trusted;
    let shape = Shape { arguments, fallen };
    if shape.gives("group") {
        return team_message_to_group(policy, tools, reporter, arguments);
    }
    if shape.gives("to") {
        if fallen {
            return fallen_send_to_many(policy, tools, reporter, arguments);
        }
        return team_message_to_many(policy, tools, reporter, arguments);
    }
    // `text` is optional: a context that has met untrusted content sends only `refs` and `fields`
    // (DELEGATE-43). Which keys the call holds is its shape, read before anything is labelled.
    let Some(target) = shape.string("target") else {
        return Produced::problem(
            "error: 'target' is required and must be a string: the id of the task",
        );
    };
    let text = shape.string("text");
    if text.is_none() && !holds_references(arguments) && !shape.gives("fields") {
        return Produced::problem(
            "error: a message needs 'text', 'refs' or 'fields'; this one held none of them",
        );
    }
    let Some(team) = tools.team.as_ref() else {
        return Produced::problem("error: no such tool 'message_session'");
    };
    let declared = team.mail.declared_through(team.known);
    let fields = match typed_fields_named(policy, team, arguments) {
        Ok(fields) => fields,
        Err(refusal) => return Produced::problem(refusal),
    };
    let message = match policy.before_team_message(
        &target,
        text.as_ref(),
        references_named(arguments),
        fields.as_ref(),
        bravebot_mcp::shape::read_under,
        &team.own,
        &declared,
    ) {
        Ok(message) => message,
        Err(denial) => return Produced::problem(format!("refused: {denial}")),
    };
    let copies = match policy.accept_reference_for_message(message.references(), tools.slots) {
        Ok(copies) => copies,
        Err(denial) => return Produced::problem(format!("refused: {denial}")),
    };
    let asked_for = message.target();
    let delivery = deliver_to_task(policy, team, &message, copies, reporter);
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

/// The shape of a call as the sender's context lets it be read, before anything is labelled.
///
/// From a context that has met nothing untrusted, a string of blanks is the same as a key left out
/// ([`names`]). From one that has met untrusted content, the bytes of a string the planner wrote
/// are never read here: a key is given where it holds a value that is not `null`, and a string is
/// taken as it is, so a blank name reaches the gate and is refused there as any undeclared name is
/// (DELEGATE-43).
struct Shape<'a> {
    arguments: &'a Value,
    fallen: bool,
}

impl Shape<'_> {
    /// Whether the call gives `key`.
    fn gives(&self, key: &str) -> bool {
        if self.fallen {
            given(self.arguments, key)
        } else {
            names(self.arguments, key)
        }
    }

    /// The string the call gives `key`, labelled untrusted, or `None` where it gives none.
    fn string(&self, key: &str) -> Option<Labelled<String>> {
        if self.fallen {
            given_string(self.arguments, key)
        } else {
            named_argument(self.arguments, key)
        }
    }
}

/// Whether the call holds `key` with a value that is not `null`. Reads the JSON type alone.
fn given(arguments: &Value, key: &str) -> bool {
    arguments.get(key).is_some_and(|value| !value.is_null())
}

/// The string the call holds at `key`, labelled untrusted and unread, or `None` where it holds no
/// string. Reads the JSON type alone.
fn given_string(arguments: &Value, key: &str) -> Option<Labelled<String>> {
    let raw = arguments.get(key)?.as_str()?.to_string();
    Some(untrusted_argument(raw))
}

/// The refusal for a `refs` that is given and is not a list of strings, or `None` where `refs` is
/// absent, `null` or such a list. Reads the JSON type of the field and of each entry, never an id,
/// as `spawn_processor` does for `reads`.
fn refs_problem(arguments: &Value) -> Option<&'static str> {
    let refs = arguments.get("refs").filter(|refs| !refs.is_null())?;
    let Some(entries) = refs.as_array() else {
        return Some("error: 'refs' must be a list of reference ids, strings; nothing was sent");
    };
    if entries.iter().any(|entry| !entry.is_string()) {
        return Some(
            "error: every entry of 'refs' must be a string reference id; nothing was sent",
        );
    }
    None
}

/// Whether the call's `refs` holds at least one id, the entries [`references_named`] carries. An
/// absent `refs`, an empty list and a list of no strings hold none, so a message of nothing else is
/// refused as empty. Reads the JSON type and the count of the planner's own argument, never an id.
fn holds_references(arguments: &Value) -> bool {
    arguments
        .get("refs")
        .and_then(Value::as_array)
        .is_some_and(|entries| entries.iter().any(Value::is_string))
}

/// The typed fields a call put in its `fields`, under the shape the board declared, or `None` where
/// it gave none (DELEGATE-43, TEAMBOARD-12). Where the board declared a shape, the grant that lets
/// one send's fields be read by it is minted here from the driver's own record of the board, and
/// the value is carried as the planner argument it is, unread. A call that gives `fields` to a
/// board that declared none is refused in the same fixed sentence as one whose fields do not fit.
fn typed_fields_named<S: Sink>(
    policy: &mut Policy<'_, S>,
    team: &crate::messages::Team,
    arguments: &Value,
) -> Result<Option<bravebot_core::message::TypedFields>, String> {
    let Some(value) = arguments.get("fields").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let Some((shape, outcomes)) = team.mail.fields() else {
        return Err(format!(
            "refused: {}",
            bravebot_core::policy::TYPED_FIELDS_REFUSED
        ));
    };
    policy.endorse_board_fields(&team.own);
    Ok(Some(bravebot_core::message::TypedFields::new(
        shape,
        outcomes,
        untrusted_argument(value.to_string()),
    )))
}

/// The reference ids a call names in its `refs` field, each labelled as the planner argument it is,
/// in the order written (DELEGATE-45).
///
/// Read from the field alone and never from `text`: a text that is written like a reference name is
/// carried as the words it is, and no id is found in it. Whether `refs` was given and which members
/// are strings is the shape of the call, decided before anything is labelled, as for `reads`; a call
/// whose `refs` is not a list of strings is refused by [`refs_problem`] before it gets here, and an
/// absent field is a message with none. Nothing here reads an id: each is handed unread to the gate
/// that accepts a reference for a message.
pub(super) fn references_named(arguments: &Value) -> CarriedReferences {
    let ids = arguments
        .get("refs")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(Value::as_str)
                .map(|id| untrusted_argument(id.to_string()))
                .collect()
        })
        .unwrap_or_default();
    CarriedReferences::new(ids)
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
    copies: bravebot_core::message::CarriedCopies,
    reporter: &mut R,
) -> TeamDelivery {
    let carried = copies.len();
    let delivery = team.mail.send(&team.own, team.id, message, copies);
    policy.record_team_message(&bravebot_core::message::TeamSent {
        from: team.id,
        to: delivery.receiver(),
        label: message.label(),
        length: message.text().chars().count(),
        references: carried,
        fields: message.fields().and_then(|_| team.mail.fields_counted()),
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

/// A send to a list or a group from a delegate whose context has met untrusted content
/// (DELEGATE-43): no text, only reference ids and the board's
/// typed fields, and each recipient accepted only as one of the other tasks the board declares,
/// through [`Policy::a_declared_recipient`] inside [`Policy::before_team_message`].
///
/// `*` is not a task id the board can declare (TEAMBOARD-1), so a broadcast is refused for each
/// place it holds as any undeclared name is: the sender cannot reach a task it does not name, and
/// nothing here compares its words with `*`. The refusal of a name says which place in the list it
/// held and never repeats it.
fn fallen_send_to_many<S: Sink, R: Reporter>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    reporter: &mut R,
    arguments: &Value,
) -> Produced {
    let Some(asked) = recipients_named(arguments, true) else {
        return Produced::problem(
            "error: 'to' must be a list of task ids, and 'target' a task id, each a string",
        );
    };
    if asked.len() > MOST_TEAM_RECIPIENTS {
        return Produced::problem(format!(
            "refused: the call names {} recipients and one send names at most \
             {MOST_TEAM_RECIPIENTS}. Nothing was sent.",
            asked.len()
        ));
    }
    let recipients: Vec<_> = asked.into_iter().map(untrusted_argument).collect();
    fallen_send_to_each(policy, tools, reporter, arguments, &recipients)
}

/// A send to a group from a delegate whose context has met untrusted content (DELEGATE-43,
/// DELEGATE-57). The group name is accepted only as one of the groups the board declares, through
/// [`Policy::a_declared_group`]; what is then read is the board's entry, so a name no group has and
/// a group the sender is not a member of get the same refusal, which names no group.
fn fallen_send_to_group<S: Sink, R: Reporter>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    reporter: &mut R,
    arguments: &Value,
) -> Produced {
    if given(arguments, "target") || given(arguments, "to") {
        return Produced::problem(
            "refused: a send names a group or tasks, not both. Nothing was sent.",
        );
    }
    let Some(group) = given_string(arguments, "group") else {
        return Produced::problem("error: 'group' must be the name of a group, a string");
    };
    let Some(team) = tools.team.as_ref() else {
        return Produced::problem("error: no such tool 'message_session'");
    };
    let not_a_member =
        "refused: you are not a member of a group of that name on this board. Nothing was sent.";
    let groups: Vec<String> = team
        .mail
        .group_rows()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let Some(group) = policy.a_declared_group(&group, &groups) else {
        return Produced::problem(not_a_member);
    };
    let members = match team.mail.group_reach(&group, &team.own, team.known) {
        GroupReach::NoSuchGroup | GroupReach::NotMember => {
            return Produced::problem(not_a_member);
        }
        GroupReach::Members(members) if members.is_empty() => {
            return Produced::problem(format!(
                "refused: no other member of the group '{group}' is left to reach, since each has \
                 ended or you are its only member. Nothing was sent."
            ));
        }
        GroupReach::Members(members) => members,
    };
    let recipients: Vec<_> = members.into_iter().map(untrusted_argument).collect();
    fallen_send_to_each(policy, tools, reporter, arguments, &recipients)
}

/// The body [`fallen_send_to_many`] and [`fallen_send_to_group`] share: each recipient through the
/// gate on its own with the call's ids and fields, the ids resolved once for the whole send, and
/// each delivery through [`deliver_to_task`], so the per-pair, unread and board bounds count a send
/// of ids or fields exactly as they count text (DELEGATE-46).
fn fallen_send_to_each<S: Sink, R: Reporter>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    reporter: &mut R,
    arguments: &Value,
    recipients: &[Labelled<String>],
) -> Produced {
    let Some(team) = tools.team.as_ref() else {
        return Produced::problem("error: no such tool 'message_session'");
    };
    let declared = team.mail.declared_through(team.known);
    let text = given_string(arguments, "text");
    if text.is_some() {
        // A call with text is refused with the gate's own sentence and trail record, before any
        // recipient is read.
        let denial = policy.refuse_team_text_from_an_untrusted_context();
        return Produced::problem(format!("refused: {denial}"));
    }
    if !holds_references(arguments) && !given(arguments, "fields") {
        // A call with neither text, refs nor fields asks no gate, since none would decide it.
        return Produced::problem(
            "error: a message needs 'refs' or 'fields'; this one held neither",
        );
    }
    let copies =
        match policy.accept_reference_for_message(&references_named(arguments), tools.slots) {
            Ok(copies) => copies,
            Err(denial) => return Produced::problem(format!("refused: {denial}")),
        };
    let mut lines = Vec::new();
    let mut reached: Vec<String> = Vec::new();
    let mut accepted = 0_usize;
    let total = recipients.len();
    for (index, name) in recipients.iter().enumerate() {
        let fields = match typed_fields_named(policy, team, arguments) {
            Ok(fields) => fields,
            Err(refusal) => return Produced::problem(refusal),
        };
        let message = match policy.before_team_message(
            name,
            None,
            references_named(arguments),
            fields.as_ref(),
            bravebot_mcp::shape::read_under,
            &team.own,
            &declared,
        ) {
            Ok(message) => message,
            Err(denial) => {
                lines.push(format!("refused: recipient {}: {denial}", index + 1));
                continue;
            }
        };
        // The board's own word for the task: a name given twice reaches its task once.
        let task = message.target().to_string();
        if reached.contains(&task) {
            lines.push(format!(
                "refused: recipient {}: task '{task}' is already a recipient of this send",
                index + 1
            ));
            continue;
        }
        reached.push(task.clone());
        match deliver_to_task(policy, team, &message, copies.clone(), reporter) {
            TeamDelivery::Queued(_) => {
                accepted += 1;
                lines.push(format!("accepted: task '{task}'"));
            }
            refused => lines.push(format!(
                "refused: task '{task}': {}",
                refusal_for(refused, &task, team.mail.bounds()).trim_start_matches("refused: ")
            )),
        }
    }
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
        bravebot_i18n::t!(
            team_message_sent_to_many,
            accepted = accepted,
            total = total
        )
        .to_string(),
    )
}

/// The recipients a call names with `target` and `to`, in the order written, or `None` where one is
/// not a string. A `to` that is a single string is a list of one. Nothing is checked against the
/// board here; every name goes through the gate on its own.
///
/// From a context that has met nothing untrusted, a blank name is refused here. From one that has
/// (`fallen`), only the JSON type is read, so a blank name reaches
/// [`Policy::a_declared_recipient`] and is refused there as any undeclared name is (DELEGATE-43).
fn recipients_named(arguments: &Value, fallen: bool) -> Option<Vec<String>> {
    let named = |name: &str| fallen || !name.trim().is_empty();
    let mut asked = Vec::new();
    if (Shape { arguments, fallen }).gives("target") {
        asked.push(arguments.get("target")?.as_str()?.to_string());
    }
    match arguments.get("to")? {
        Value::String(one) if named(one) => asked.push(one.clone()),
        Value::Array(many) => {
            for entry in many {
                let name = entry.as_str().filter(|name| named(name))?;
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
    let text = named_argument(arguments, "text");
    if text.is_none() && !holds_references(arguments) && !names(arguments, "fields") {
        return Produced::problem(
            "error: a message needs 'text', 'refs' or 'fields'; this one held none of them",
        );
    }
    let Some(asked) = recipients_named(arguments, false) else {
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
    if let Err(denial) = policy.before_team_message(
        &probe,
        text.as_ref(),
        CarriedReferences::none(),
        None,
        bravebot_mcp::shape::read_under,
        &team.own,
        &[EVERYONE.to_string()],
    ) {
        return Produced::problem(format!("refused: {denial}"));
    }
    // The ids are resolved once for the whole send, against the sender's own quarantine, so every
    // recipient is handed the same copies and a slot changed between deliveries changes none.
    let copies =
        match policy.accept_reference_for_message(&references_named(arguments), tools.slots) {
            Ok(copies) => copies,
            Err(denial) => return Produced::problem(format!("refused: {denial}")),
        };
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
    send_to_each(
        policy,
        team,
        reporter,
        text.as_ref(),
        arguments,
        (&references_named(arguments), &copies),
        &recipients,
        &declared,
    )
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
    if policy.context_integrity() != Integrity::Trusted {
        return fallen_send_to_group(policy, tools, reporter, arguments);
    }
    let text = named_argument(arguments, "text");
    if text.is_none() && !holds_references(arguments) && !names(arguments, "fields") {
        return Produced::problem(
            "error: a message needs 'text', 'refs' or 'fields'; this one held none of them",
        );
    }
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
    if let Err(denial) = policy.before_team_message(
        &probe,
        text.as_ref(),
        CarriedReferences::none(),
        None,
        bravebot_mcp::shape::read_under,
        &team.own,
        &[EVERYONE.to_string()],
    ) {
        return Produced::problem(format!("refused: {denial}"));
    }
    let copies =
        match policy.accept_reference_for_message(&references_named(arguments), tools.slots) {
            Ok(copies) => copies,
            Err(denial) => return Produced::problem(format!("refused: {denial}")),
        };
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
    send_to_each(
        policy,
        team,
        reporter,
        text.as_ref(),
        arguments,
        (&references_named(arguments), &copies),
        &recipients,
        &declared,
    )
}

/// Put `text` to each of `recipients` through the gate on its own and answer with what became of
/// each: the one body DELEGATE-56 and DELEGATE-57 sends share.
///
/// The board's allowance and traffic window are decided for each recipient by
/// [`deliver_to_task`], never once for the whole send: a send to the board counts one for every
/// recipient the board accepts, refuses the recipients past the allowance the way a send to one
/// task is refused, and cannot get around the allowance by naming many tasks (DELEGATE-54).
/// `text` is optional and `arguments` gives the call's `fields`, so a clean sender's send to many
/// holds what its send to one may (DELEGATE-43): the fields are read under a grant minted for each
/// recipient from the driver's record of the board.
#[expect(
    clippy::too_many_arguments,
    reason = "each input is a part of one send"
)]
fn send_to_each<S: Sink, R: Reporter>(
    policy: &mut Policy<'_, S>,
    team: &crate::messages::Team,
    reporter: &mut R,
    text: Option<&Labelled<String>>,
    arguments: &Value,
    (references, copies): (&CarriedReferences, &bravebot_core::message::CarriedCopies),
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
        let fields = match typed_fields_named(policy, team, arguments) {
            Ok(fields) => fields,
            Err(refusal) => return Produced::problem(refusal),
        };
        let message = match policy.before_team_message(
            &target,
            text,
            references.clone(),
            fields.as_ref(),
            bravebot_mcp::shape::read_under,
            &team.own,
            declared,
        ) {
            Ok(message) => message,
            Err(denial) => {
                lines.push(format!("refused: task '{name}': {denial}"));
                continue;
            }
        };
        match deliver_to_task(policy, team, &message, copies.clone(), reporter) {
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
