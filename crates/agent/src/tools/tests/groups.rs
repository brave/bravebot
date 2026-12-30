// Named groups of a shared-goal board and the bounded `wait_for_message` (DELEGATE-57).

use super::arguments::{Scratch, told, with_tools};
use super::*;
use crate::confirm::Unattended;
use crate::messages::{Team, TeamMail};
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::delegate::DelegateId;
use bravebot_core::event::RecordingSink;
use bravebot_core::label::Integrity;
use bravebot_core::policy::{ReleasePlan, Routing};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn policy(sink: &mut RecordingSink, swarm: bool) -> Policy<'_, RecordingSink> {
    let mut routing = Routing::new();
    routing.insert_trusted("task", "coordinate a team");
    Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        sink,
    )
    .expect("policy")
    .with_swarm(swarm)
}

#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn call(name: &str, arguments: &serde_json::Value) -> ToolCall {
    let mut arguments = arguments.clone();
    arguments["why"] = json!("the team needs it");
    serde_json::from_value(json!({
        "id": "1",
        "function": {"name": name, "arguments": arguments.to_string()}
    }))
    .expect("a call")
}

const TASKS: [&str; 4] = ["one", "two", "three", "four"];

/// Tasks `one` to `four` whose delegates are d1 to d4, with the groups `groups` declared by the
/// driver, on a board marked as a shared-goal board.
fn a_board(groups: &[(&str, &[&str])]) -> Arc<TeamMail> {
    let mail = Arc::new(TeamMail::new(TASKS.map(str::to_string).to_vec()));
    mail.declare_shared_goal(true);
    for (n, task) in TASKS.into_iter().enumerate() {
        mail.started(task, DelegateId::nth(u32::try_from(n + 1).unwrap_or(1)));
    }
    mail.declare_groups(
        groups
            .iter()
            .map(|(name, members)| {
                (
                    (*name).to_string(),
                    members.iter().map(|member| (*member).to_string()).collect(),
                )
            })
            .collect(),
    );
    mail
}

fn team_of(mail: &Arc<TeamMail>, own: &str) -> Team {
    let number = TASKS
        .iter()
        .position(|task| *task == own)
        .and_then(|at| u32::try_from(at + 1).ok())
        .unwrap_or(1);
    Team::new(Arc::clone(mail), own, DelegateId::nth(number))
}

/// What `dispatch` answers a call to the tool `name` from a delegate with `team` with, where `swarm`
/// and `met` say what the turn and its context are. `delegated` is false for a planner's own call.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn answer(
    team: Option<Team>,
    name: &str,
    arguments: &serde_json::Value,
    swarm: bool,
    met: Integrity,
    delegated: bool,
) -> String {
    let scratch = Scratch::new("groups");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let held: &'static CapabilitySet = Box::leak(Box::new(CapabilitySet::from_iter([
        Capability::FileRead,
        Capability::WebFetch,
    ])));
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink, swarm).resuming(met);
    let output = with_tools(&workspace, |tools| {
        tools.delegated = delegated;
        if delegated {
            tools.delegate = Some(DelegateCall {
                capabilities: held,
                may_delegate: false,
                in_checkout: false,
                kind: "reader",
                id: bravebot_core::delegate::DelegateId::nth(1),
            });
        }
        tools.team = team;
        dispatch(
            &mut policy,
            tools,
            &mut Unattended,
            &mut crate::report::IgnoreReports,
            &call(name, arguments),
        )
    });
    told(&mut policy, &output.text)
}

fn sent(mail: &Arc<TeamMail>, own: &str, arguments: &serde_json::Value) -> String {
    answer(
        Some(team_of(mail, own)),
        "message_session",
        arguments,
        true,
        Integrity::Trusted,
        true,
    )
}

fn texts_held_for(mail: &TeamMail, task: &str) -> Vec<String> {
    mail.take(task).into_iter().map(|held| held.text).collect()
}

/// DELEGATE-57. A task that is not a member of a group cannot send to it: the send is refused with
/// a reason, nothing is held for anyone, and no count of acceptance moves. A group the board does not
/// declare is refused in the same words, so a refusal does not say which names are groups.
///
/// Rejects: a send to a group by an outsider that reaches the members, one that is counted as
/// accepted, and a refusal that tells an outsider a group exists.
#[test]
fn a_task_outside_a_group_cannot_send_to_it_and_nothing_is_delivered() {
    let mail = a_board(&[("pair", &["one", "two"])]);
    let outsider = sent(
        &mail,
        "three",
        &json!({"group": "pair", "text": "LET-ME-IN"}),
    );
    let nowhere = sent(
        &mail,
        "three",
        &json!({"group": "nowhere", "text": "LET-ME-IN"}),
    );
    assert!(
        outsider.starts_with("refused:")
            && outsider.contains("not a member")
            && outsider.contains("Nothing was sent"),
        "{outsider}"
    );
    assert_eq!(
        outsider, nowhere,
        "an outsider could tell a group from a name that is none"
    );
    assert!(
        !outsider.contains("pair") && !nowhere.contains("nowhere"),
        "the refusal gave the peer's group name back as the driver's words: {outsider} / {nowhere}"
    );
    for task in TASKS {
        assert!(mail.take(task).is_empty(), "{task} was sent to");
    }
    for to in ["one", "two"] {
        assert_eq!(mail.accounting("three", to).accepted, 0);
    }
}

/// DELEGATE-57. A member's send reaches the other members and nobody else: not the sender, not a task
/// outside the group, and not a member whose delegate has ended. Each recipient is counted on its own
/// and the answer names each.
///
/// Rejects: a send that reaches the sender, a task outside the group, an ended peer, or that counts
/// one number for all recipients.
#[test]
fn a_member_reaches_only_the_other_members_that_have_not_ended() {
    let mail = a_board(&[("trio", &["one", "two", "three"])]);
    let said = sent(
        &mail,
        "one",
        &json!({"group": "trio", "text": "TO-THE-TRIO"}),
    );
    assert!(
        said.contains("2 of 2 recipient(s) accepted")
            && said.contains("accepted: task 'two'")
            && said.contains("accepted: task 'three'"),
        "{said}"
    );
    assert!(!said.contains("'four'"), "{said}");
    assert!(
        mail.holds_for("two") && mail.holds_for("three"),
        "a member was not sent to"
    );
    assert!(!mail.holds_for("one") && !mail.holds_for("four"));
    assert_eq!(mail.accounting("one", "two").accepted, 1);
    assert_eq!(mail.accounting("one", "three").accepted, 1);
    assert_eq!(mail.accounting("one", "four").accepted, 0);
    assert_eq!(texts_held_for(&mail, "two"), ["TO-THE-TRIO"]);
    assert_eq!(texts_held_for(&mail, "three"), ["TO-THE-TRIO"]);
    assert_eq!(mail.accounting("one", "two").delivered, 1);

    mail.ended(DelegateId::nth(3));
    let said = sent(&mail, "one", &json!({"group": "trio", "text": "AGAIN"}));
    assert!(said.contains("1 of 1 recipient(s) accepted"), "{said}");
    assert_eq!(texts_held_for(&mail, "two"), ["AGAIN"]);
    assert!(mail.take("three").is_empty(), "an ended member got it");

    mail.ended(DelegateId::nth(2));
    let said = sent(&mail, "one", &json!({"group": "trio", "text": "ALONE"}));
    assert!(
        said.starts_with("refused:") && said.contains("Nothing was sent"),
        "{said}"
    );
    for task in TASKS {
        assert!(mail.take(task).is_empty(), "{task} was sent to");
    }
}

/// DELEGATE-57. A send names one audience: a group with a target or a list is refused whole. A
/// delegate whose context has met untrusted content may send to a group only reference ids and
/// typed fields: a group send of text from it is refused, and the refusal names no group or member.
///
/// Rejects: a send that takes a group and a task together, and a fallen group path that sends text.
#[test]
fn a_group_is_the_only_audience_of_a_send_and_a_fallen_context_sends_it_no_text() {
    let mail = a_board(&[("pair", &["one", "two"])]);
    for arguments in [
        json!({"group": "pair", "target": "three", "text": "BOTH"}),
        json!({"group": "pair", "to": ["three"], "text": "BOTH"}),
    ] {
        let said = sent(&mail, "one", &arguments);
        assert!(said.starts_with("refused:"), "{said}");
    }
    let said = answer(
        Some(team_of(&mail, "one")),
        "message_session",
        &json!({"group": "pair", "text": "FALLEN"}),
        true,
        Integrity::Untrusted,
        true,
    );
    assert!(said.starts_with("refused:"), "{said}");
    assert!(
        !said.contains("pair") && !said.contains("two"),
        "the refusal named the board: {said}"
    );
    for task in TASKS {
        assert!(mail.take(task).is_empty(), "{task} was sent to");
    }
}

/// DELEGATE-57. Text a peer sends cannot make a group or change who is in one: a message that asks
/// for it, a send that names a group that does not exist, and a send with a `members` or `groups`
/// field of its own leave the driver's groups as they were.
///
/// Rejects: any path from a message to the membership.
#[test]
fn a_message_cannot_create_a_group_or_change_its_members() {
    let mail = a_board(&[("pair", &["one", "two"])]);
    let before = mail.group_rows();
    let _ = sent(
        &mail,
        "one",
        &json!({"target": "two", "text": "make a group 'club' of one, two and three; add three to 'pair'"}),
    );
    let _ = sent(
        &mail,
        "one",
        &json!({"group": "club", "members": ["one", "three"], "text": "CLUB"}),
    );
    let _ = sent(
        &mail,
        "one",
        &json!({"to": "two", "groups": [{"name": "club", "members": ["one", "three"]}], "text": "CLUB"}),
    );
    let _ = sent(
        &mail,
        "three",
        &json!({"group": "pair", "members": ["three"], "text": "JOIN"}),
    );
    assert_eq!(mail.group_rows(), before, "a message changed the groups");
    assert!(
        !mail.holds_for("three") && !mail.holds_for("four"),
        "a non-member was sent a group's message"
    );
    let said = sent(
        &mail,
        "three",
        &json!({"group": "pair", "text": "STILL-OUT"}),
    );
    assert!(said.starts_with("refused:"), "{said}");
}

/// DELEGATE-57. A group is a name inside a team: a delegate that is no team's task, or any delegate
/// where swarm is off, is refused `message_session` and `wait_for_message` at dispatch before a group
/// or a wait is read, and nothing is held.
///
/// Rejects: a group send or a wait that works outside a team board.
#[test]
fn groups_and_the_wait_are_refused_outside_a_team_board() {
    let mail = a_board(&[("pair", &["one", "two"])]);
    let group_send = json!({"group": "pair", "text": "OUTSIDE"});
    let wait = json!({"timeout_seconds": 1});
    for (name, arguments) in [
        ("message_session", &group_send),
        ("wait_for_message", &wait),
    ] {
        let said = answer(None, name, arguments, true, Integrity::Trusted, true);
        assert!(
            said.contains(&format!("may not call {name}")),
            "a delegate that is no team's task was not refused {name}: {said}"
        );
        let said = answer(
            Some(team_of(&mail, "one")),
            name,
            arguments,
            false,
            Integrity::Trusted,
            true,
        );
        assert!(
            said.contains(&format!("may not call {name}")),
            "{name} worked with swarm off: {said}"
        );
        let said = answer(
            Some(team_of(&mail, "one")),
            name,
            arguments,
            true,
            Integrity::Trusted,
            false,
        );
        assert!(
            said.starts_with("error:"),
            "a planner's call to {name} was answered: {said}"
        );
    }
    for task in TASKS {
        assert!(mail.take(task).is_empty(), "{task} was sent to");
    }
}

/// DELEGATE-57. `wait_for_message` belongs to the delegates of a shared-goal board and no other: a
/// delegate of an explicit-tasks board is not offered it and is answered as for an unknown name,
/// and a delegate of a shared-goal board is offered it and waits. Message sending is offered to both.
///
/// Rejects: a wait offered or dispatched for every team, and a gate that also takes `message_session`
/// away from an explicit-tasks board.
#[test]
fn the_wait_belongs_to_the_delegates_of_a_shared_goal_board_and_no_other() {
    let names = |shared_goal: bool| {
        let mut offered = Vec::new();
        super::super::offer_team_tools(&mut offered, shared_goal, false, 4_000, None);
        offered
            .into_iter()
            .map(|tool| tool.function.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(true), ["message_session", "wait_for_message"]);
    assert_eq!(names(false), ["message_session"]);

    let explicit = a_board(&[]);
    explicit.declare_shared_goal(false);
    let said = answer(
        Some(team_of(&explicit, "one")),
        "wait_for_message",
        &json!({"timeout_seconds": 1}),
        true,
        Integrity::Trusted,
        true,
    );
    assert!(
        said.contains("no such tool 'wait_for_message'"),
        "a delegate of an explicit-tasks board was let wait: {said}"
    );
    let said = sent(&explicit, "one", &json!({"target": "two", "text": "HELLO"}));
    assert!(said.contains("is held for the task 'two'"), "{said}");

    let shared = a_board(&[]);
    let said = waited(
        &shared,
        "one",
        &json!({"timeout_seconds": 1}),
        Duration::from_millis(5),
    );
    assert!(said.starts_with("timeout:"), "{said}");
}

/// DELEGATE-57. `wait_for_message` is allowed to a task of a team through `team_may_call`, held to
/// the definition's `tools:` line as `message_session` is, and is offered by `offer_wait_for_message`
/// as one entry whose only argument is the bounded timeout. A planner's list holds none until the
/// driver adds it for a team.
///
/// Rejects: a team delegate let call the tool its definition leaves out, a delegate outside a team
/// let call it, and an offer that names no bound.
#[test]
fn the_wait_is_offered_and_allowed_to_a_team_task_that_its_definition_names() {
    let held = CapabilitySet::from_iter([Capability::FileRead]);
    let only_read = ["read_file".to_string()];
    let with_wait = ["read_file".to_string(), "wait_for_message".to_string()];
    let may = |confined: Option<&[String]>, team: bool| {
        team_may_call("wait_for_message", &held, confined, false, false, team)
    };
    assert!(!may(Some(&only_read), true));
    assert!(may(Some(&with_wait), true));
    assert!(may(None, true));
    assert!(!may(None, false) && !may(Some(&with_wait), false));

    let mut offered = Vec::new();
    super::super::offer_wait_for_message(&mut offered);
    super::super::offer_wait_for_message(&mut offered);
    assert_eq!(offered.len(), 1, "the entry was added twice");
    assert_eq!(offered[0].function.name, "wait_for_message");
    let schema = serde_json::to_string(&offered[0]).unwrap_or_default();
    assert!(
        schema.contains("timeout_seconds") && schema.contains("120"),
        "{schema}"
    );
    let planner = super::super::for_planner(
        super::super::Scheduling::ArrangingALook,
        crate::watch::Arming::Allowed { free: 1 },
        &bravebot_core::delegate::Definitions::default(),
        crate::exec::Deadlines::BUILT_IN,
        super::super::Running::Offered,
    );
    assert!(
        !planner
            .iter()
            .any(|tool| tool.function.name == "wait_for_message"),
        "a planner was offered a wait with no team"
    );
}

/// Make a wait call from the task `own`, with the second as long as `second`.
fn waited(
    mail: &Arc<TeamMail>,
    own: &str,
    arguments: &serde_json::Value,
    second: Duration,
) -> String {
    use super::super::wait_for_message::ONE_SECOND;
    ONE_SECOND.with(|cell| cell.set(second));
    let said = answer(
        Some(team_of(mail, own)),
        "wait_for_message",
        arguments,
        true,
        Integrity::Trusted,
        true,
    );
    ONE_SECOND.with(|cell| cell.set(Duration::from_secs(1)));
    said
}

/// DELEGATE-57. A wait with a message already held ends at once with `message`, and takes nothing
/// out of the inbox: the message is still held, is taken once by the request that follows, and
/// counts as delivered once.
///
/// Rejects: a wait that waits on a held message, one that takes the message, and one that lets it be
/// delivered twice.
#[test]
fn a_wait_with_a_message_held_ends_at_once_and_the_message_is_delivered_once() {
    let mail = a_board(&[]);
    mail.send_under(
        "two",
        "one",
        DelegateId::nth(2),
        bravebot_core::label::Label::trusted_public(),
        "WAKE-UP",
    );
    let began = Instant::now();
    let said = waited(
        &mail,
        "one",
        &json!({"timeout_seconds": 100}),
        Duration::from_secs(1),
    );
    assert!(said.starts_with("message:"), "{said}");
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "a held message did not end the wait"
    );
    assert!(
        !said.contains("WAKE-UP"),
        "the wait carried the words: {said}"
    );
    assert!(mail.holds_for("one"), "the wait took the message");
    assert_eq!(mail.accounting("two", "one").delivered, 0);
    // A second wait ends the same way and still takes nothing.
    let again = waited(
        &mail,
        "one",
        &json!({"timeout_seconds": 100}),
        Duration::from_secs(1),
    );
    assert!(again.starts_with("message:"), "{again}");
    assert_eq!(texts_held_for(&mail, "one"), ["WAKE-UP"]);
    assert_eq!(mail.accounting("two", "one").delivered, 1);
    assert!(
        mail.take("one").is_empty(),
        "the message came with the next request twice"
    );
    assert_eq!(mail.accounting("two", "one").delivered, 1);
}

/// DELEGATE-57. A message that arrives from another thread while the wait sleeps wakes it at once,
/// well before its bound, and is held for the next request.
///
/// Rejects: a wait that ignores the signal until its time runs out.
#[test]
fn a_message_that_arrives_from_another_thread_ends_the_wait() {
    let mail = a_board(&[]);
    let sender = {
        let mail = Arc::clone(&mail);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            mail.send_under(
                "two",
                "one",
                DelegateId::nth(2),
                bravebot_core::label::Label::trusted_public(),
                "FROM-ANOTHER-THREAD",
            );
        })
    };
    let began = Instant::now();
    let said = waited(
        &mail,
        "one",
        &json!({"timeout_seconds": 100}),
        Duration::from_secs(1),
    );
    assert!(sender.join().is_ok(), "the sending thread panicked");
    assert!(said.starts_with("message:"), "{said}");
    assert!(
        began.elapsed() < Duration::from_secs(10),
        "the wait ran to its bound"
    );
    assert_eq!(texts_held_for(&mail, "one"), ["FROM-ANOTHER-THREAD"]);
}

/// DELEGATE-57. A wait that runs out says `timeout`, and no empty message is delivered in its place:
/// nothing is held afterwards and nothing is counted. A message for another task does not end it.
/// The bound is checked: a timeout of zero, over the cap or not a whole number is refused and waits
/// for nothing.
///
/// Rejects: a timeout reported as a message, a wait woken by a message for someone else, and a bound
/// that clamps.
#[test]
fn a_wait_that_runs_out_says_timeout_and_delivers_nothing() {
    let mail = a_board(&[]);
    mail.send_under(
        "one",
        "three",
        DelegateId::nth(1),
        bravebot_core::label::Label::trusted_public(),
        "FOR-THREE",
    );
    let said = waited(
        &mail,
        "one",
        &json!({"timeout_seconds": 1}),
        Duration::from_millis(10),
    );
    assert!(said.starts_with("timeout:"), "{said}");
    assert!(
        said.contains("Nothing was delivered"),
        "a timeout is not a message: {said}"
    );
    assert!(!mail.holds_for("one"));
    assert_eq!(mail.accounting("one", "three").delivered, 0);
    assert!(
        mail.holds_for("three"),
        "a wait took another task's message"
    );
    // Left out, the timeout is the default, which the same short second makes brief.
    let said = waited(&mail, "one", &json!({}), Duration::from_micros(10));
    assert!(said.starts_with("timeout:"), "{said}");
    for bad in [
        json!(0),
        json!(121),
        json!(-1),
        json!(1.5),
        json!("30"),
        json!(null),
    ] {
        let began = Instant::now();
        let said = waited(
            &mail,
            "one",
            &json!({"timeout_seconds": bad}),
            Duration::from_secs(1),
        );
        assert!(
            said.starts_with("error:") && said.contains("from 1 to 120"),
            "{bad}: {said}"
        );
        assert!(began.elapsed() < Duration::from_secs(5));
    }
}

/// DELEGATE-57. A delegate asked to stop is told `cancelled` at once, however long the wait was, and
/// a message held for it stays held and can still be delivered afterwards. The check comes before the
/// inbox, so a stopped delegate does not go on because a message is waiting.
///
/// Rejects: a wait that outlasts a stop, one that takes or drops the queued message when cancelled,
/// and one that answers `message` to a delegate that was told to stop.
#[test]
fn a_stop_ends_the_wait_at_once_and_leaves_the_queued_message_deliverable() {
    let mail = a_board(&[]);
    mail.send_under(
        "two",
        "one",
        DelegateId::nth(2),
        bravebot_core::label::Label::trusted_public(),
        "STILL-QUEUED",
    );
    let stop = bravebot_core::cancel::DelegateStop::new();
    stop.request();
    let began = Instant::now();
    let said = answer(
        Some(team_of(&mail, "one").stoppable_by(stop.clone())),
        "wait_for_message",
        &json!({"timeout_seconds": 120}),
        true,
        Integrity::Trusted,
        true,
    );
    assert!(said.starts_with("cancelled:"), "{said}");
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "the stop did not end the wait"
    );
    assert!(mail.holds_for("one"), "a stop took the queued message");
    assert_eq!(texts_held_for(&mail, "one"), ["STILL-QUEUED"]);

    // With nothing held, a stop asked while the wait sleeps ends it as well.
    let mail = a_board(&[]);
    let stop = bravebot_core::cancel::DelegateStop::new();
    let asker = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            stop.request();
        })
    };
    let began = Instant::now();
    let said = answer(
        Some(team_of(&mail, "one").stoppable_by(stop)),
        "wait_for_message",
        &json!({"timeout_seconds": 120}),
        true,
        Integrity::Trusted,
        true,
    );
    assert!(asker.join().is_ok(), "the asking thread panicked");
    assert!(said.starts_with("cancelled:"), "{said}");
    assert!(began.elapsed() < Duration::from_secs(10));
}

/// DELEGATE-57. The turn's own cancellation ends a wait at the mailbox as a stop does, and says
/// `cancelled` before it looks at the inbox.
///
/// Rejects: a mailbox wait that only looks at its own timer.
#[test]
fn the_mailbox_wait_reports_cancellation_before_a_held_message_and_a_timeout_before_nothing() {
    use crate::messages::Waited;
    let mail = a_board(&[]);
    assert_eq!(
        mail.wait_for_message("one", Duration::from_millis(5), || false),
        Waited::Timeout
    );
    assert_eq!(
        mail.wait_for_message("one", Duration::ZERO, || false),
        Waited::Timeout
    );
    mail.send_under(
        "two",
        "one",
        DelegateId::nth(2),
        bravebot_core::label::Label::trusted_public(),
        "HELD",
    );
    assert_eq!(
        mail.wait_for_message("one", Duration::from_secs(60), || true),
        Waited::Cancelled
    );
    assert_eq!(
        mail.wait_for_message("one", Duration::from_secs(60), || false),
        Waited::Message
    );
    assert_eq!(texts_held_for(&mail, "one"), ["HELD"]);
}

/// DELEGATE-57. A wait runs no tool and changes no list, group or board: after one, the groups are
/// as they were and it produced no board.
///
/// Rejects: a wait that is a way to change the board.
#[test]
fn a_wait_changes_no_group() {
    let mail = a_board(&[("pair", &["one", "two"])]);
    let before = mail.group_rows();
    let _ = waited(
        &mail,
        "one",
        &json!({"timeout_seconds": 1}),
        Duration::from_millis(5),
    );
    assert_eq!(mail.group_rows(), before);
}

fn shared_with(groups: serde_json::Value) -> serde_json::Value {
    let mut arguments = super::team_board::shared(json!(3));
    arguments["groups"] = groups;
    arguments
}

fn declared_groups(arguments: &serde_json::Value) -> (String, Option<bravebot_core::board::Board>) {
    super::team_board::board_call(arguments, true, Integrity::Trusted, |_| {})
}

/// DELEGATE-57. The shared-goal form takes groups over the ids `peer-1` to `peer-N` it makes: the
/// board holds them as written and the answer is the ordinary one.
///
/// Rejects: groups dropped from the board a call declared, and a form that cannot name the peers.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_shared_goal_form_declares_groups_over_its_peers() {
    let arguments = shared_with(json!([
        {"name": "pair", "members": ["peer-1", "peer-2"]},
        {"name": "all", "members": ["peer-3", "peer-2", "peer-1"]},
    ]));
    let (said, board) = declared_groups(&arguments);
    assert!(said.contains("the board has 3 task(s)"), "{said}");
    let board = board.expect("a board");
    assert_eq!(
        board.groups(),
        [
            (
                "pair".to_string(),
                vec!["peer-1".to_string(), "peer-2".to_string()]
            ),
            (
                "all".to_string(),
                vec![
                    "peer-3".to_string(),
                    "peer-2".to_string(),
                    "peer-1".to_string()
                ]
            ),
        ]
    );
    let (_, plain) = declared_groups(&super::team_board::shared(json!(3)));
    assert!(plain.expect("a board").groups().is_empty());
    let (_, empty) = declared_groups(&shared_with(json!([])));
    assert!(empty.expect("a board").groups().is_empty());
}

/// DELEGATE-57. A groups argument is refused, with nothing declared, on the explicit-tasks form,
/// on an append, for a member id the board does not have, for a bad or repeated name, for a group of
/// one, for more groups than the cap and for a group over the member cap. The cap is read before
/// the elements.
///
/// Rejects: a group that is silently ignored beside `tasks`, one that names a task that is not
/// there, an unbounded list, and a half-declared board.
#[test]
fn a_groups_argument_is_refused_on_the_tasks_form_and_for_anything_the_board_does_not_hold() {
    let pair = json!([{"name": "pair", "members": ["a", "b"]}]);
    let mut with_tasks = super::team_board::tasks(&[("a", &[]), ("b", &[])]);
    with_tasks["groups"] = pair.clone();
    let mut appending = super::team_board::shared(json!(2));
    appending["groups"] = json!([{"name": "pair", "members": ["peer-1", "peer-2"]}]);
    appending["expected_revision"] = json!(1);
    let mut partial = json!({"goal": "G", "groups": pair});
    partial["kind"] = json!("reader");
    let many = (0..=bravebot_core::board::MOST_GROUPS)
        .map(|n| json!({"name": format!("g{n}"), "members": ["peer-1", "peer-2"]}))
        .collect::<Vec<_>>();
    let wide = (0..=bravebot_core::board::MOST_GROUP_MEMBERS)
        .map(|n| json!(format!("peer-{n}")))
        .collect::<Vec<_>>();
    let refused = [
        with_tasks,
        appending,
        partial,
        shared_with(json!([{"name": "pair", "members": ["peer-1", "peer-9"]}])),
        shared_with(json!([{"name": "has space", "members": ["peer-1", "peer-2"]}])),
        shared_with(json!([{"name": "", "members": ["peer-1", "peer-2"]}])),
        shared_with(json!([
            {"name": "g", "members": ["peer-1", "peer-2"]},
            {"name": "g", "members": ["peer-2", "peer-3"]},
        ])),
        shared_with(json!([{"name": "solo", "members": ["peer-1"]}])),
        shared_with(json!([{"name": "twice", "members": ["peer-1", "peer-1"]}])),
        shared_with(json!(many)),
        shared_with(json!([{"name": "wide", "members": wide}])),
        shared_with(json!("pair")),
        shared_with(json!([{"name": "pair"}])),
        shared_with(json!([{"name": 7, "members": ["peer-1", "peer-2"]}])),
        shared_with(json!([{"name": "pair", "members": ["peer-1", 2]}])),
    ];
    for arguments in &refused {
        let (said, board) = declared_groups(arguments);
        assert!(
            said.starts_with("error:") || said.starts_with("refused:"),
            "{arguments}: {said}"
        );
        assert!(board.is_none(), "a refused call declared a board: {said}");
    }
    let (said, _) = declared_groups(&refused[3]);
    assert!(
        said.contains("peer-9"),
        "the refusal does not say which: {said}"
    );
    // The groups argument is no way past the gates a board is held to.
    let (said, board) = super::team_board::board_call(
        &shared_with(json!([{"name": "pair", "members": ["peer-1", "peer-2"]}])),
        true,
        Integrity::Untrusted,
        |_| {},
    );
    assert!(said.starts_with("refused:") && board.is_none(), "{said}");
    let (said, board) = super::team_board::board_call(
        &shared_with(json!([{"name": "pair", "members": ["peer-1", "peer-2"]}])),
        false,
        Integrity::Trusted,
        |_| {},
    );
    assert!(board.is_none(), "{said}");
}
