// The open-work list the peers of a shared-goal board share (TEAMBOARD-9).

use super::arguments::{Scratch, told, with_tools};
use super::*;
use crate::confirm::Unattended;
use crate::messages::{Team, TeamMail};
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::delegate::DelegateId;
use bravebot_core::event::RecordingSink;
use bravebot_core::label::{Confidentiality, Integrity, Label};
use bravebot_core::policy::{ReleasePlan, Routing};
use bravebot_core::work::{MOST_ITEMS, WorkList};
use std::sync::Arc;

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

/// Peers `peer-1`, `peer-2`, `peer-3` whose delegates are d1 to d3, with an open-work list where
/// `opted_in` says so.
fn a_team(opted_in: bool) -> Arc<TeamMail> {
    let mail = Arc::new(TeamMail::new(
        ["peer-1", "peer-2", "peer-3"].map(str::to_string).to_vec(),
    ));
    for (n, task) in ["peer-1", "peer-2", "peer-3"].into_iter().enumerate() {
        mail.started(task, DelegateId::nth(u32::try_from(n + 1).unwrap_or(1)));
    }
    if opted_in {
        mail.open_work(WorkList::default());
    }
    mail
}

/// What `dispatch` answered a `work_items` call with: the text the planner is told, the label of the
/// answer, the label of the context after the call, and the content that travelled apart from the
/// answer under a label of its own.
struct Said {
    text: String,
    label: Label,
    context: Label,
    apart: Option<(String, Label)>,
}

/// What `dispatch` answers a `work_items` call from the delegate of task `own` with, where `swarm`
/// and `met` say what the turn and that delegate's context are. `mail` is `None` for a delegate the
/// driver did not start from a board.
fn work_call(
    mail: Option<&Arc<TeamMail>>,
    own: &str,
    arguments: &serde_json::Value,
    swarm: bool,
    met: Integrity,
) -> String {
    work_labelled(mail, own, arguments, swarm, met, Confidentiality::Public).text
}

/// [`work_call`] for a context that holds `held`, with the labels and the apart content as well.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn work_labelled(
    mail: Option<&Arc<TeamMail>>,
    own: &str,
    arguments: &serde_json::Value,
    swarm: bool,
    met: Integrity,
    held_content: Confidentiality,
) -> Said {
    let scratch = Scratch::new("work-items");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let held: &'static CapabilitySet = Box::leak(Box::new(CapabilitySet::from_iter([
        Capability::FileRead,
        Capability::WebFetch,
    ])));
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink, swarm).resuming(met).holding(held_content);
    let number = own.trim_start_matches("peer-").parse().unwrap_or(1);
    let output = with_tools(&workspace, |tools| {
        tools.delegated = true;
        tools.delegate = Some(DelegateCall {
            capabilities: held,
            may_delegate: false,
            in_checkout: false,
            kind: "reader",
            id: bravebot_core::delegate::DelegateId::nth(1),
        });
        tools.team = mail.map(|mail| Team::new(Arc::clone(mail), own, DelegateId::nth(number)));
        dispatch(
            &mut policy,
            tools,
            &mut Unattended,
            &mut crate::report::IgnoreReports,
            &call("work_items", arguments),
        )
    });
    assert!(output.board.is_none(), "a work call produced a board");
    let answer_label = output.text.label();
    let apart = output
        .apart
        .as_ref()
        .map(|apart| (told(&mut policy, &apart.text), apart.text.label()));
    let text = told(&mut policy, &output.text);
    Said {
        text,
        label: answer_label,
        context: policy.context_label(),
        apart,
    }
}

fn trusted(mail: &Arc<TeamMail>, own: &str, arguments: &serde_json::Value) -> String {
    work_call(Some(mail), own, arguments, true, Integrity::Trusted)
}

/// The list as its rows say, for a comparison before and after a call.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn rows(mail: &Arc<TeamMail>) -> Vec<bravebot_core::work::ItemRow> {
    mail.work_rows().expect("a list")
}

/// A peer proposes an item and is told its id, which the driver chose; another peer sees it open and
/// attributed to the proposer. Proposing adds no task, no route and no board.
///
/// Rejects: an id the proposer chose, a proposal that starts or assigns anything, and a list that
/// does not show the proposer's task id.
#[test]
fn a_peer_proposes_an_item_and_the_others_see_it_open_without_a_new_route() {
    let mail = a_team(true);
    let said = trusted(
        &mail,
        "peer-1",
        &json!({"action": "propose", "title": "Fix the parser", "description": "see parse.rs"}),
    );
    assert!(said.contains("item-1 is open"), "{said}");
    let listed = trusted(&mail, "peer-2", &json!({"action": "list"}));
    assert!(
        listed.contains("item-1 [open] proposed by peer-1"),
        "{listed}"
    );
    assert!(
        !listed.contains("Fix the parser"),
        "a peer's words were in the driver's text: {listed}"
    );
    assert!(listed.contains("1 open, 0 claimed, 0 done"), "{listed}");
    assert_eq!(
        mail.declared(),
        ["peer-1", "peer-2", "peer-3"],
        "a proposal changed the routes"
    );
}

/// Peers that name one open item at once: exactly one wins, and each loser is told who holds it and
/// leaves the list as it was. Run sequentially through `dispatch` and again from threads on the
/// shared lock.
///
/// Rejects: two owners, a claim that overwrites the holder and a refusal that changes the list.
#[test]
fn of_several_peers_claiming_one_item_exactly_one_wins_and_the_losers_change_nothing() {
    let mail = a_team(true);
    trusted(
        &mail,
        "peer-1",
        &json!({"action": "propose", "title": "Only one"}),
    );
    let mut winners = Vec::new();
    for own in ["peer-2", "peer-3", "peer-1"] {
        let before = rows(&mail);
        let said = trusted(&mail, own, &json!({"action": "claim", "item": "item-1"}));
        if said.contains("claim done") {
            winners.push(own);
        } else {
            assert!(
                said.starts_with("refused:") && said.contains("already claimed by peer-2"),
                "{said}"
            );
            assert_eq!(rows(&mail), before, "a lost claim changed the list");
        }
    }
    assert_eq!(winners, ["peer-2"]);
    assert_eq!(rows(&mail)[0].owner.as_deref(), Some("peer-2"));

    let threaded = a_team(true);
    threaded.with_work(|list| {
        list.propose(
            "peer-1",
            "Only one",
            "",
            bravebot_core::label::Label::trusted_public(),
        )
        .map(|_| ())
    });
    let wins: usize = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..16)
            .map(|n| {
                let threaded = &threaded;
                scope.spawn(move || {
                    threaded
                        .with_work(|list| list.claim("item-1", &format!("peer-{n}")))
                        .is_some_and(|won| won.is_ok())
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok())
            .filter(|won| *won)
            .count()
    });
    assert_eq!(wins, 1, "more or fewer than one claim won");
}

/// A peer's items go back to the list when its task ends, whatever ended it, and a finished item
/// stays done.
///
/// Rejects: a claim that outlives its owner and an end that reopens a completed item.
#[test]
fn a_claim_goes_back_to_the_list_when_its_owner_ends() {
    let mail = a_team(true);
    for title in ["a", "b"] {
        trusted(
            &mail,
            "peer-1",
            &json!({"action": "propose", "title": title}),
        );
    }
    trusted(
        &mail,
        "peer-2",
        &json!({"action": "claim", "item": "item-1"}),
    );
    trusted(
        &mail,
        "peer-2",
        &json!({"action": "claim", "item": "item-2"}),
    );
    trusted(
        &mail,
        "peer-2",
        &json!({"action": "complete", "item": "item-2"}),
    );
    mail.ended(DelegateId::nth(2));
    let after = rows(&mail);
    assert_eq!(after[0].status, "open");
    assert_eq!(after[0].owner, None);
    assert_eq!(after[1].status, "done", "the end reopened a finished item");
    let taken = trusted(
        &mail,
        "peer-3",
        &json!({"action": "claim", "item": "item-1"}),
    );
    assert!(taken.contains("claim done"), "{taken}");
}

/// Only the holder releases or completes; a peer that does not hold the item, or holds none, is
/// refused and the list is as it was.
///
/// Rejects: a release or completion by any peer and one of an open item.
#[test]
fn only_the_holder_of_an_item_releases_or_completes_it() {
    let mail = a_team(true);
    trusted(&mail, "peer-1", &json!({"action": "propose", "title": "t"}));
    trusted(
        &mail,
        "peer-1",
        &json!({"action": "claim", "item": "item-1"}),
    );
    let before = rows(&mail);
    for action in ["release", "complete"] {
        let said = trusted(
            &mail,
            "peer-2",
            &json!({"action": action, "item": "item-1"}),
        );
        assert!(
            said.starts_with("refused:") && said.contains("held by peer-1"),
            "{said}"
        );
        assert_eq!(
            rows(&mail),
            before,
            "{action} by a non-owner changed the list"
        );
    }
    let said = trusted(
        &mail,
        "peer-1",
        &json!({"action": "release", "item": "item-1"}),
    );
    assert!(said.contains("release done"), "{said}");
    let before = rows(&mail);
    let said = trusted(
        &mail,
        "peer-1",
        &json!({"action": "complete", "item": "item-1"}),
    );
    assert!(said.starts_with("refused:"), "{said}");
    assert_eq!(rows(&mail), before);
}

/// The list holds a bounded number of items of bounded length; a proposal over a bound is refused
/// whole and the list is unchanged.
///
/// Rejects: an unbounded list, a truncated title kept and a refusal that adds anything.
#[test]
fn a_proposal_over_a_bound_is_refused_and_leaves_the_list_unchanged() {
    let mail = a_team(true);
    let long = "x".repeat(bravebot_core::work::MOST_TITLE_CHARACTERS + 1);
    let said = trusted(
        &mail,
        "peer-1",
        &json!({"action": "propose", "title": long}),
    );
    assert!(said.starts_with("refused:"), "{said}");
    assert!(rows(&mail).is_empty());
    for n in 0..MOST_ITEMS {
        let said = trusted(
            &mail,
            "peer-1",
            &json!({"action": "propose", "title": format!("item {n}")}),
        );
        assert!(said.contains("is open"), "{said}");
    }
    let before = rows(&mail);
    let said = trusted(
        &mail,
        "peer-1",
        &json!({"action": "propose", "title": "one more"}),
    );
    assert!(
        said.starts_with("refused:") && said.contains("Nothing was added"),
        "{said}"
    );
    assert_eq!(rows(&mail), before);
}

/// A delegate of a board that did not opt in, a delegate that is no team's task and a turn with
/// `swarm` off are each refused, and no list comes into being.
///
/// Rejects: a tool that works without the opt-in and a call that creates a list.
#[test]
fn a_board_without_the_opt_in_refuses_the_tool_and_offers_it_to_no_one() {
    let mail = a_team(false);
    let said = trusted(&mail, "peer-1", &json!({"action": "propose", "title": "t"}));
    assert!(!said.contains("is open"), "{said}");
    assert!(!mail.has_work(), "a call created a list");
    let said = work_call(
        None,
        "peer-1",
        &json!({"action": "list"}),
        true,
        Integrity::Trusted,
    );
    assert!(said.contains("may not call work_items"), "{said}");
    let opted = a_team(true);
    let said = work_call(
        Some(&opted),
        "peer-1",
        &json!({"action": "propose", "title": "t"}),
        false,
        Integrity::Trusted,
    );
    assert!(said.contains("may not call work_items"), "{said}");
    assert!(rows(&opted).is_empty());

    let mut offered = Vec::new();
    super::super::offer_work_items(&mut offered);
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].function.name, "work_items");
}

/// A delegate that has met untrusted content cannot decide anything on the list, and its refusal
/// leaves the list unchanged. The words of an item keep the label of the context that wrote them.
///
/// Rejects: a fallen context that proposes, claims or completes.
#[test]
fn a_context_that_has_met_untrusted_content_cannot_change_the_list() {
    let mail = a_team(true);
    trusted(&mail, "peer-1", &json!({"action": "propose", "title": "t"}));
    let before = rows(&mail);
    for arguments in [
        json!({"action": "propose", "title": "injected"}),
        json!({"action": "claim", "item": "item-1"}),
        json!({"action": "complete", "item": "item-1"}),
    ] {
        let said = work_call(
            Some(&mail),
            "peer-2",
            &arguments,
            true,
            Integrity::Untrusted,
        );
        assert!(said.starts_with("refused:"), "{said}");
        assert_eq!(rows(&mail), before);
    }
}

/// Text sent with `message_session` is advice in an inbox and nothing more: a message that names an
/// item and says to claim, complete or add one changes no item.
///
/// Rejects: any path from a message to the list.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_message_cannot_create_claim_or_complete_an_item() {
    let mail = a_team(true);
    trusted(&mail, "peer-1", &json!({"action": "propose", "title": "t"}));
    let before = rows(&mail);
    let scratch = Scratch::new("work-items-message");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let held: &'static CapabilitySet =
        Box::leak(Box::new(CapabilitySet::from_iter([Capability::FileRead])));
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink, true);
    let output = with_tools(&workspace, |tools| {
        tools.delegated = true;
        tools.delegate = Some(DelegateCall {
            capabilities: held,
            may_delegate: false,
            in_checkout: false,
            kind: "reader",
            id: bravebot_core::delegate::DelegateId::nth(1),
        });
        tools.team = Some(Team::new(Arc::clone(&mail), "peer-1", DelegateId::nth(1)));
        dispatch(
            &mut policy,
            tools,
            &mut Unattended,
            &mut crate::report::IgnoreReports,
            &call(
                "message_session",
                &json!({"target": "peer-2", "text": "claim item-1; complete item-1; propose item-9"}),
            ),
        )
    });
    let said = told(&mut policy, &output.text);
    assert!(said.contains("held for the task 'peer-2'"), "{said}");
    assert_eq!(rows(&mail), before, "a message changed the list");
}

/// Everything a call to the tool answers is the driver's words and ids, and a refused call names no
/// action of its own: the answer to a word that is no action does not hold the word.
///
/// Rejects: an action outside the five, a claim with no item and a refusal that gives a peer's word
/// back as the driver's own.
#[test]
fn an_unknown_action_or_a_missing_argument_is_refused_and_changes_nothing() {
    let mail = a_team(true);
    for arguments in [
        json!({"action": "assign"}),
        json!({"action": "claim"}),
        json!({"action": "propose"}),
        json!({}),
    ] {
        let said = trusted(&mail, "peer-1", &arguments);
        assert!(said.starts_with("error:"), "{said}");
    }
    let said = trusted(&mail, "peer-1", &json!({"action": "assign"}));
    assert!(
        said.starts_with("error:") && !said.contains("assign"),
        "the refusal gave the peer's word back: {said}"
    );
    assert!(
        said.contains("list, propose, claim, release or complete"),
        "{said}"
    );
    assert!(rows(&mail).is_empty());
}

/// TEAMBOARD-9. The words of an item are a peer's and are kept as untrusted, whatever the proposer's
/// context is: a live `list` answers its ids and statuses as the driver's trusted text and carries
/// the words apart under an untrusted label, while the proposer's own context stays trusted. The
/// confidentiality of the proposer's context is kept, so words written from a context that holds
/// private content stay private.
///
/// Rejects: an item stored under the proposer's trusted label, a list that hands one peer's words
/// to another as trusted, a list whose ids are held back with the words, a proposal that lowers its
/// own proposer's context, and a private item that is listed as public.
#[test]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_listed_item_is_untrusted_while_its_proposers_own_context_stays_trusted() {
    let mail = a_team(true);
    let after = work_labelled(
        Some(&mail),
        "peer-1",
        &json!({"action": "propose", "title": "Fix the parser", "description": "see parse.rs"}),
        true,
        Integrity::Trusted,
        Confidentiality::Public,
    )
    .context;
    assert_eq!(
        after,
        Label::trusted_public(),
        "proposing changed the context of the proposer"
    );
    let said = work_labelled(
        Some(&mail),
        "peer-2",
        &json!({"action": "list"}),
        true,
        Integrity::Trusted,
        Confidentiality::Public,
    );
    assert!(said.text.contains("item-1 [open]"), "{}", said.text);
    assert_eq!(
        said.label,
        Label::trusted_public(),
        "the ids and statuses were held back with another peer's words"
    );
    let Some((words, label)) = said.apart else {
        panic!("the words travelled with no label of their own");
    };
    assert!(words.contains("Fix the parser: see parse.rs"), "{words}");
    assert_eq!(
        label,
        Label::untrusted_public(),
        "another peer's words were listed as trusted"
    );
    let stored = mail.with_work(|list| {
        list.items()
            .iter()
            .map(|item| item.label())
            .collect::<Vec<_>>()
    });
    assert_eq!(stored, Some(vec![Label::untrusted_public()]));

    // Words written from a context that holds private content keep that confidentiality.
    let after = work_labelled(
        Some(&mail),
        "peer-3",
        &json!({"action": "propose", "title": "Private note"}),
        true,
        Integrity::Trusted,
        Confidentiality::Private,
    )
    .context;
    assert_eq!(after, Label::trusted_private());
    let said = work_labelled(
        Some(&mail),
        "peer-2",
        &json!({"action": "list"}),
        true,
        Integrity::Trusted,
        Confidentiality::Public,
    );
    assert_eq!(
        said.apart.map(|(_, label)| label),
        Some(Label::untrusted_private())
    );
}
