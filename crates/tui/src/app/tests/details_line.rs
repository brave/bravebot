//! ADDRESS-15: the `/agent <name> details` line is answered in the transcript, starts no turn, and
//! leaves every other `/agent` line to the address it was.

use super::*;
use crate::app::agent_details::{details_request, show};

/// The line as the loop gives it to `show`, with the session's definitions as `a_resolved_set` has them.
fn shown(session: &mut Session, argument: &str) -> Option<Action> {
    show(
        session,
        &a_config_needing_no_sign_in(),
        &a_workspace(),
        &a_resolved_set(None),
        argument,
    )
}

/// Rejects: a request that reads `details` anywhere in the words, so a task that ends in the word
/// is taken for the question, and one that accepts a name with nothing after it.
#[test]
fn only_a_name_followed_by_the_word_details_is_a_request() {
    assert_eq!(
        details_request("rule-reviewer details"),
        Some("rule-reviewer")
    );
    assert_eq!(
        details_request("rule-reviewer   details  "),
        Some("rule-reviewer")
    );
    for line in [
        "rule-reviewer",
        "details",
        "rule-reviewer review the details",
        "rule-reviewer details of the diff",
        "rule-reviewer details!",
        "rule-reviewer Details",
        "",
    ] {
        assert_eq!(details_request(line), None, "{line:?}");
    }
}

/// Rejects: details sent to the model as a turn, a line that shows nothing, and one that leaves a
/// pending address behind.
#[test]
fn the_details_line_is_answered_in_the_transcript_and_starts_no_turn() {
    let mut session = Session::new("none");

    assert_eq!(
        shown(&mut session, "rule-reviewer details"),
        Some(Action::Redraw)
    );

    let said = said_in_the_transcript(&session).join("\n");
    assert!(
        said.contains("rule-reviewer"),
        "the name is not said: {said}"
    );
    assert!(said.contains("read_file"), "the tools are not said: {said}");
    assert!(
        session.take_addressing().is_none(),
        "the details line started a turn"
    );
}

/// Rejects: a details request for a name outside the set that is silently dropped or that lists
/// tools, and a name that is a prefix of a definition's matching it.
#[test]
fn details_of_a_name_that_matches_nothing_say_so_and_list_the_names() {
    let mut session = Session::new("none");

    assert_eq!(shown(&mut session, "rule details"), Some(Action::Redraw));

    let said = said_in_the_transcript(&session).join("\n");
    assert!(
        said.contains("rule") && said.contains("rule-reviewer"),
        "the miss is not said with the names that exist: {said}"
    );
    assert!(
        !said.contains("read_file"),
        "tools were listed for a name that matches nothing: {said}"
    );
}

/// Rejects: the details check taking a line that asks for work, which must still be an address
/// that starts the turn.
#[test]
fn a_line_that_is_not_a_details_request_falls_through_to_the_address() {
    let mut session = Session::new("none");

    assert_eq!(shown(&mut session, "rule-reviewer review the diff"), None);
    assert!(
        said_in_the_transcript(&session).is_empty(),
        "a line that is not a details request was answered"
    );
    assert!(matches!(
        addressing(&mut session, "rule-reviewer review the diff", None),
        Action::Submit(_)
    ));
}

/// Rejects: the write-location arms swapped, or a details line that leaves out where each run
/// writes: a checkout worker writes in the working directory when addressed and in its own checkout
/// when a planner starts it.
#[test]
fn the_details_line_says_where_each_run_writes() {
    let mut definitions = bravebot_core::delegate::Definitions::default();
    definitions.insert(
        bravebot_core::delegate::Definition::from_file(
            "migrator",
            "Migrates.",
            bravebot_core::delegate::Kind::Worker,
            None,
            "MIGRATE",
            "~/.bravebot/agents",
        )
        .with_checkout(),
    );
    let mut session = Session::new("none");

    assert_eq!(
        show(
            &mut session,
            &a_config_needing_no_sign_in(),
            &a_workspace(),
            &definitions,
            "migrator details",
        ),
        Some(Action::Redraw)
    );

    let said = said_in_the_transcript(&session).join("\n");
    assert!(
        said.contains("addressed by you") && said.contains("it writes in your working directory"),
        "{said}"
    );
    assert!(
        said.contains("started by a planner")
            && said.contains("it writes in a checkout of its own"),
        "{said}"
    );
}
