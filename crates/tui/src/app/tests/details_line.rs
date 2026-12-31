//! ADDRESS-15: the `/agent <name> details` line is answered in the transcript, starts no turn, and
//! leaves every other `/agent` line to the address it was.

use super::*;
use crate::app::agent_details::{details_request, show};
use bravebot_session::sessions::{Front, Handle};

/// A session record nothing has been written to, so no tool is held as loaded on it.
fn a_record() -> Handle {
    Handle::begin(a_workspace().root(), Front::Terminal, bravebot_stamp::BUILD)
}

/// The line as the loop gives it to `show`, with the session's definitions as `a_resolved_set` has them.
fn shown(session: &mut Session, argument: &str) -> Option<Action> {
    show(
        session,
        &a_config_needing_no_sign_in(),
        &a_workspace(),
        &a_resolved_set(None),
        &a_record(),
        &Default::default(),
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

/// Rejects: a `show` that builds its task without the session's settings: links not kept, so
/// `set_link` is missing; the permission mode not read, so a planning session's run is not offered
/// `propose_plan`; quarantine not read, so a quarantine-off session is said to be offered
/// `vet_content`, `read_output` and `spawn_processor`.
#[test]
fn the_details_line_follows_the_sessions_links_plan_mode_and_quarantine() {
    let direct_of = |said: &str| {
        said.lines()
            .find(|line| line.starts_with("addressed by you, it is offered: "))
            .map(ToString::to_string)
            .unwrap_or_default()
    };
    let mut asking = Session::new("none");
    assert_eq!(
        shown(&mut asking, "rule-reviewer details"),
        Some(Action::Redraw)
    );
    let asking = direct_of(&said_in_the_transcript(&asking).join("\n"));
    assert!(asking.contains("set_link"), "links are not kept: {asking}");
    assert!(
        !asking.contains("propose_plan"),
        "control: a session that is not planning is offered propose_plan: {asking}"
    );
    assert!(
        asking.contains("vet_content"),
        "control: a session with quarantine on is not offered vet_content: {asking}"
    );

    let mut planning = Session::new("none");
    assert_eq!(
        dispatch_command(&mut planning, commanded("/plan")),
        Action::Redraw
    );
    planning.adopt_quarantine_off(true);
    assert_eq!(
        shown(&mut planning, "rule-reviewer details"),
        Some(Action::Redraw)
    );
    let planning = direct_of(&said_in_the_transcript(&planning).join("\n"));
    assert!(planning.contains("set_link"), "{planning}");
    assert!(
        planning.contains("propose_plan"),
        "a planning session's run is not said to be offered propose_plan: {planning}"
    );
    for tool in ["vet_content", "read_output", "spawn_processor"] {
        assert!(
            !planning.contains(tool),
            "a quarantine-off session is said to be offered {tool}: {planning}"
        );
    }
}

/// Rejects: `write_limited` dropped or hardcoded false, or the `-limited` lines swapped: a worker
/// with a `writes:` line is said to write only the files it covers when a planner starts it, and its
/// addressed run, which no `writes:` line limits, is not. Also rejects the sentence saying nothing
/// of programs for a delegate that holds `run`.
#[test]
fn the_details_line_says_a_delegate_writes_only_what_its_writes_lines_cover() {
    let said = said_for(
        bravebot_core::delegate::Definition::from_file(
            "scribe",
            "Writes docs.",
            bravebot_core::delegate::Kind::Worker,
            None,
            "SCRIBE",
            "~/.bravebot/agents",
        )
        .with_writes(vec!["docs/**".to_string()]),
        "scribe",
    );
    let limited = "it writes in your working directory, only the files its writes lines cover, a \
                   limit that does not cover what programs write";
    let lines: Vec<&str> = said.lines().collect();
    let after = |heading: &str| {
        lines
            .iter()
            .position(|line| line.starts_with(heading))
            .and_then(|at| lines.get(at + 1))
            .copied()
            .unwrap_or_default()
    };

    assert_eq!(
        after("addressed by you, it is offered: "),
        "it writes in your working directory",
        "{said}"
    );
    assert_eq!(
        after("started by a planner, it is offered: "),
        limited,
        "{said}"
    );

    let isolated = said_for(
        bravebot_core::delegate::Definition::from_file(
            "drafter",
            "Drafts docs.",
            bravebot_core::delegate::Kind::Worker,
            None,
            "DRAFTER",
            "~/.bravebot/agents",
        )
        .with_checkout()
        .with_writes(vec!["docs/**".to_string()]),
        "drafter",
    );
    assert!(
        isolated.lines().any(|line| line
            == "it writes in a checkout of its own, only the files its writes lines cover, a \
                limit that does not cover what programs write"),
        "{isolated}"
    );
}

/// Rejects: programs named for every limited delegate, and a `validate:` command, which the driver
/// runs for a delegate that holds no `run`, left out of what the limit does not cover.
#[test]
fn the_details_line_names_programs_only_where_one_can_run_for_the_delegate() {
    let editor = || {
        bravebot_core::delegate::Definition::from_file(
            "editor",
            "Edits docs.",
            bravebot_core::delegate::Kind::Worker,
            Some(vec!["read_file".to_string(), "write_file".to_string()]),
            "EDITOR",
            "~/.bravebot/agents",
        )
        .with_writes(vec!["docs/**".to_string()])
    };
    let limited = "only the files its writes lines cover";
    let programs = "a limit that does not cover what programs write";

    let said = said_for(editor(), "editor");
    assert!(
        said.lines().any(|line| line.ends_with(limited)),
        "the limit is not said: {said}"
    );
    assert!(
        !said.contains(programs),
        "programs are named for a delegate that runs none: {said}"
    );

    #[expect(
        clippy::expect_used,
        reason = "a literal line this short is a validation"
    )]
    let validation =
        bravebot_core::delegate::Validation::new("make test", 1).expect("one command line");
    let validated = said_for(
        editor().with_checkout().with_validation(validation),
        "editor",
    );
    assert!(
        validated.lines().any(|line| line.ends_with(programs)),
        "the validation command is not covered by the sentence: {validated}"
    );
}

/// Rejects: the reason for a server that asks about every call rendered as another reason's
/// sentence, which a test of the `Why` value does not see.
#[test]
fn the_details_line_says_why_a_delegate_is_not_offered_a_server_that_asks_every_call() {
    let mut definitions = bravebot_core::delegate::Definitions::default();
    definitions.insert(bravebot_core::delegate::Definition::from_file(
        "fixer",
        "Fixes.",
        bravebot_core::delegate::Kind::Worker,
        None,
        "FIX",
        "~/.bravebot/agents",
    ));
    let mut session = crate::mcp_command::tests::holding_a_server_asking_every_call();
    session.transcript.clear();

    assert_eq!(
        show(
            &mut session,
            &a_config_needing_no_sign_in(),
            &a_workspace(),
            &definitions,
            &a_record(),
            &Default::default(),
            "fixer details",
        ),
        Some(Action::Redraw)
    );

    let said = said_in_the_transcript(&session).join("\n");
    assert!(
        said.lines().any(|line| line.starts_with("mcp__weather__")
            && line.ends_with(
                "is offered when you address it and not to a delegate: its server is declared to \
                 ask you about every call, and a delegate cannot ask you"
            )),
        "{said}"
    );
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
            &a_record(),
            &Default::default(),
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

/// The transcript lines of `/agent <name> details` for the one definition `definition`.
fn said_for(definition: bravebot_core::delegate::Definition, name: &str) -> String {
    let mut definitions = bravebot_core::delegate::Definitions::default();
    definitions.insert(definition);
    let mut session = Session::new("none");
    assert_eq!(
        show(
            &mut session,
            &a_config_needing_no_sign_in(),
            &a_workspace(),
            &definitions,
            &a_record(),
            &Default::default(),
            &format!("{name} details"),
        ),
        Some(Action::Redraw)
    );
    said_in_the_transcript(&session).join("\n")
}

/// A reader named `name` with the uses `by_person` and `by_planner` allow.
fn a_reader_for(
    name: &str,
    by_person: bool,
    by_planner: bool,
) -> bravebot_core::delegate::Definition {
    bravebot_core::delegate::Definition::from_file(
        name,
        "A reader.",
        bravebot_core::delegate::Kind::Reader,
        None,
        "BODY",
        "~/.bravebot/agents",
    )
    .startable_by(by_person, by_planner)
}

/// Rejects: a definition kept for a person that is shown a delegated run, or one that says nothing
/// about why there is none.
#[test]
fn a_definition_no_planner_starts_says_so_and_shows_no_delegated_run() {
    let said = said_for(a_reader_for("personal", true, false), "personal");

    assert!(said.contains("addressed by you"), "{said}");
    assert!(
        said.contains("a planner does not start it"),
        "the line that says no planner starts it is missing: {said}"
    );
    assert!(
        !said.contains("started by a planner"),
        "a delegated run is shown for a definition no planner starts: {said}"
    );
}

/// Rejects: a definition kept for a planner that a person is shown tools for, as if they could
/// address it, instead of the answer for a name nobody may address.
#[test]
fn a_definition_kept_for_a_planner_has_no_details_for_a_person() {
    let said = said_for(a_reader_for("plannered", false, true), "plannered");

    assert!(
        said.contains("there is no definition called plannered"),
        "{said}"
    );
    assert!(
        !said.contains("offered:") && !said.contains("read_file"),
        "tools were listed for a definition a person may not address: {said}"
    );
}

/// Rejects: difference lines left out of the details line, a difference said for the wrong run,
/// and a reason that is not the one the kernel gave.
#[test]
fn the_details_line_says_why_a_tool_is_not_offered_to_a_delegate() {
    let said = said_for(
        bravebot_core::delegate::Definition::from_file(
            "migrator",
            "Migrates.",
            bravebot_core::delegate::Kind::Worker,
            Some(vec![
                "ask_user".to_string(),
                "read_file".to_string(),
                "write_file".to_string(),
            ]),
            "MIGRATE",
            "~/.bravebot/agents",
        )
        .with_checkout(),
        "migrator",
    );

    assert!(
        said.contains(
            "ask_user is offered when you address it and not to a delegate: \
             it acts on your session, so no delegate is given it"
        ),
        "{said}"
    );
}

/// Rejects: `lsp` for a delegate given a checkout falling through to the generic reason instead of
/// the checkout, and `propose_plan` in a planning session given anything but the session reason.
#[test]
fn the_details_line_gives_the_checkout_and_the_session_as_reasons() {
    let said = said_for(
        bravebot_core::delegate::Definition::from_file(
            "migrator",
            "Migrates.",
            bravebot_core::delegate::Kind::Worker,
            None,
            "MIGRATE",
            "~/.bravebot/agents",
        )
        .with_checkout(),
        "migrator",
    );
    assert!(
        said.contains(
            "lsp is offered when you address it and not to a delegate: \
             a delegate given a checkout of its own does not call a language server"
        ),
        "{said}"
    );

    let mut planning = Session::new("none");
    assert_eq!(
        dispatch_command(&mut planning, commanded("/plan")),
        Action::Redraw
    );
    assert_eq!(
        shown(&mut planning, "rule-reviewer details"),
        Some(Action::Redraw)
    );
    let said = said_in_the_transcript(&planning).join("\n");
    assert!(
        said.contains(
            "propose_plan is offered when you address it and not to a delegate: \
             it acts on your session, so no delegate is given it"
        ),
        "{said}"
    );
}

/// Rejects: a tool only the delegate is offered left out of the difference lines, or said for the
/// direct run.
#[test]
fn the_details_line_names_a_tool_only_the_delegate_is_offered() {
    let said = said_for(
        bravebot_core::delegate::Definition::from_file(
            "asker",
            "Asks.",
            bravebot_core::delegate::Kind::Reader,
            Some(vec!["read_file".to_string(), "need_input".to_string()]),
            "ASK",
            "~/.bravebot/agents",
        ),
        "asker",
    );

    assert!(
        said.lines()
            .any(|line| line == "need_input is offered to a delegate and not when you address it"),
        "{said}"
    );
}

/// Rejects: `load_tool`, which the person's run is offered and this delegate has nothing to load
/// with, given the catch-all reason or the held-back one.
#[test]
fn the_details_line_says_a_delegate_has_nothing_to_load_with_the_loader() {
    let mut session = Session::new("none");

    assert_eq!(
        shown(&mut session, "rule-reviewer details"),
        Some(Action::Redraw)
    );

    let said = said_in_the_transcript(&session).join("\n");
    assert!(
        said.contains(
            "load_tool is offered when you address it and not to a delegate: \
             a delegate of it has nothing it can load with it"
        ),
        "{said}"
    );
}

/// Rejects: a built-in the planner holds back given the catch-all reason, which only repeats that
/// a delegate lacks it.
#[test]
fn the_details_line_says_a_delegate_cannot_load_what_the_session_holds_back() {
    let mut session = Session::new("none");

    assert_eq!(
        shown(&mut session, "rule-reviewer details"),
        Some(Action::Redraw)
    );

    let said = said_in_the_transcript(&session).join("\n");
    assert!(
        said.contains(
            "repo_map is offered when you address it and not to a delegate: \
             your session has not loaded it, and a delegate is sent your session's tool list \
             and cannot load it itself"
        ),
        "{said}"
    );
}

/// Rejects: a `show` that leaves the record's loaded tools off the task, so a built-in the planner
/// loaded is left off the delegated list and said not to be loaded.
#[test]
fn the_details_line_lists_a_tool_the_session_has_loaded_for_the_delegate() {
    let mut stored = a_record();
    stored.set_loaded_tools(vec!["repo_map".to_string()]);
    let mut session = Session::new("none");

    assert_eq!(
        show(
            &mut session,
            &a_config_needing_no_sign_in(),
            &a_workspace(),
            &a_resolved_set(None),
            &stored,
            &Default::default(),
            "rule-reviewer details",
        ),
        Some(Action::Redraw)
    );

    let said = said_in_the_transcript(&session).join("\n");
    let delegated = said
        .lines()
        .find(|line| line.starts_with("started by a planner, it is offered: "))
        .unwrap_or_default();
    assert!(delegated.contains("repo_map"), "{said}");
    assert!(!said.contains("repo_map is offered"), "{said}");
}

/// Rejects: a `show` that leaves the session's permissions off the task, so the class a definition
/// names reads as undeclared and every tool of the session's servers is left out.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_details_line_holds_a_definition_to_the_class_the_session_declares() {
    let mut definitions = bravebot_core::delegate::Definitions::default();
    definitions.insert(
        bravebot_core::delegate::Definition::from_file(
            "fixer",
            "Fixes.",
            bravebot_core::delegate::Kind::Worker,
            None,
            "FIX",
            "~/.bravebot/agents",
        )
        .with_mcp_class("reading"),
    );
    let class =
        bravebot_core::mcp_class::McpClass::read("reading", &["weather:lookup".to_string()], &[])
            .expect("the class reads");
    let permissions = bravebot_core::permissions::Permissions::new().with_mcp_classes(vec![class]);
    let mut session = crate::mcp_command::tests::holding_a_list_answered(true);
    session.transcript.clear();

    assert_eq!(
        show(
            &mut session,
            &a_config_needing_no_sign_in(),
            &a_workspace(),
            &definitions,
            &a_record(),
            &permissions,
            "fixer details",
        ),
        Some(Action::Redraw)
    );

    let said = said_in_the_transcript(&session).join("\n");
    assert_eq!(said.matches("mcp__weather__lookup").count(), 2, "{said}");
}

/// Rejects: a `show` that leaves the session's servers off the task, so a server nobody has been
/// asked about is not named, and a details line that drops the unsettled-server line.
#[test]
fn the_details_line_names_a_session_server_nobody_was_asked_about() {
    let mut definitions = bravebot_core::delegate::Definitions::default();
    definitions.insert(bravebot_core::delegate::Definition::from_file(
        "fixer",
        "Fixes.",
        bravebot_core::delegate::Kind::Worker,
        None,
        "FIX",
        "~/.bravebot/agents",
    ));
    let mut session = crate::mcp_command::tests::holding(&["weather"]);
    session.transcript.clear();

    assert_eq!(
        show(
            &mut session,
            &a_config_needing_no_sign_in(),
            &a_workspace(),
            &definitions,
            &a_record(),
            &Default::default(),
            "fixer details",
        ),
        Some(Action::Redraw)
    );

    let said = said_in_the_transcript(&session).join("\n");
    assert!(
        said.contains(
            "the tools of weather are not listed, since nobody has been asked about that server's tools yet"
        ),
        "{said}"
    );
}

/// Rejects: a `show` that leaves the session's standing definition off the task, so a delegate the
/// session's reader would start is said to be offered `write_file`; and `write_file`, which the
/// reader removes and nothing holds back, explained as a tool the session has not loaded.
#[test]
fn the_details_line_carves_the_delegate_from_the_sessions_standing_definition() {
    let mut definitions = a_resolved_set(None);
    definitions.insert(bravebot_core::delegate::Definition::from_file(
        "builder",
        "Builds.",
        bravebot_core::delegate::Kind::Worker,
        None,
        "BUILD",
        "~/.bravebot/agents",
    ));
    let delegated_of = |session: &mut Session| {
        assert_eq!(
            show(
                session,
                &a_config_needing_no_sign_in(),
                &a_workspace(),
                &definitions,
                &a_record(),
                &Default::default(),
                "builder details",
            ),
            Some(Action::Redraw)
        );
        said_in_the_transcript(session)
            .join("\n")
            .lines()
            .find(|line| line.starts_with("started by a planner, it is offered: "))
            .map(ToString::to_string)
            .unwrap_or_default()
    };

    let control = delegated_of(&mut Session::new("none"));
    assert!(
        control.contains("write_file"),
        "control: a worker's delegate is not offered write_file: {control}"
    );
    let mut standing_session = Session::new("none");
    standing_session.work_under(standing());
    let under = delegated_of(&mut standing_session);
    assert!(
        !under.contains("write_file"),
        "a delegate carved from a reader's turn is said to be offered write_file: {under}"
    );
    let said = said_in_the_transcript(&standing_session).join("\n");
    assert!(
        said.contains(
            "write_file is offered when you address it and not to a delegate: \
             a delegate's tool list leaves it out"
        ),
        "{said}"
    );
}

/// Rejects: an answer-shape definition shown as a delegate that holds tools and writes, and one
/// whose reason is not the answer shape.
#[test]
fn the_details_line_says_a_definition_with_an_answer_shape_is_given_no_tools() {
    let said = said_for(
        a_reader_for("verdict", true, true)
            .with_answer(r#"{"verdict": {"type": "enum", "values": ["pass", "fail"]}}"#),
        "verdict",
    );

    assert!(
        said.contains("started by a planner, it is offered: no tools"),
        "{said}"
    );
    assert!(said.contains("it writes nowhere"), "{said}");
    assert!(
        said.contains(
            "its definition declares an answer shape, so a delegate of it is asked once and is given no tools"
        ),
        "{said}"
    );
}
