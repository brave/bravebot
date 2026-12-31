use super::*;

/// DELEGATE-33. The sentence is built from the capabilities a delegate was started without.
/// It is absent where there are none, names each one in the driver's words, and says "Each"
/// for a fan-out. Rejects a sentence added to every start message, one that names what the
/// definition asked for instead of what was removed, and one that is the same for one
/// delegate and many.
#[test]
fn the_start_message_names_what_a_delegate_was_started_without() {
    use bravebot_core::capability::Capability;

    assert_eq!(started_without_sentence(&[], 1), None);
    assert_eq!(
        started_without_sentence(&[Capability::FileWrite], 1).as_deref(),
        Some(
            "It was started without writing files, because the run that started it does \
             not hold it."
        )
    );
    let many = started_without_sentence(&[Capability::FileWrite, Capability::ShellExec], 3)
        .expect("two were taken away");
    assert!(many.starts_with("Each was started without writing files, running programs"));
    assert!(many.ends_with("does not hold them."));
}

/// Every kind above the bottom of the tree is offered the way to delegate, with the kinds this
/// session resolved that its own capabilities reach, and none at the bottom is. This is the
/// offer; the kernel refusing a call from the bottom anyway is `policy::tests`' half.
#[test]
fn a_delegate_is_offered_a_way_to_delegate_only_above_the_bottom_of_the_tree() {
    use bravebot_core::delegate::{Definition, Definitions, Kind};

    let mut delegates = Definitions::default();
    delegates.insert(Definition::from_file(
        "rule-reviewer",
        "Checks a diff against the rule.",
        Kind::Reader,
        None,
        "",
        ".bravebot/agents/rule-reviewer.md",
    ));
    for name in Kind::NAMES {
        let kind = Kind::from_name(name).expect("enumerated");
        let above = for_delegate(
            &kind.capabilities(),
            None,
            Some(&delegates),
            Deadlines::BUILT_IN,
        );
        let spawn = above
            .iter()
            .find(|t| t.function.name == "spawn_agent")
            .unwrap_or_else(|| panic!("a {name} above the bottom was offered no way to delegate"));
        let reached = match kind {
            Kind::Reader => json!(["reader", "rule-reviewer"]),
            Kind::Checker => json!(["reader", "checker", "rule-reviewer"]),
            Kind::Worker => json!(["reader", "checker", "worker", "rule-reviewer"]),
        };
        assert_eq!(
            spawn.function.parameters["properties"]["kind"]["enum"], reached,
            "a {name} was offered kinds other than the ones this session resolved that it reaches"
        );

        let bottom: Vec<String> =
            for_delegate(&kind.capabilities(), None, None, Deadlines::BUILT_IN)
                .iter()
                .map(|t| t.function.name.clone())
                .collect();
        assert!(
            !bottom.iter().any(|t| t == "spawn_agent"),
            "a {name} at the bottom of the tree was offered a way to delegate"
        );
    }
}

/// Delegates read this description as well as the turn does, and a model told how many
/// delegates it has left spends them. The depth and the ceiling are the kernel's to keep, so
/// the description says they exist and not what they are.
#[test]
fn the_way_to_delegate_is_described_without_the_numbers_that_bound_it() {
    let offered = available(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = offered
        .iter()
        .find(|t| t.function.name == "spawn_agent")
        .expect("the turn is offered a way to delegate");
    let description = &spawn.function.description;
    assert!(
        !description.chars().any(|c| c.is_ascii_digit()),
        "the description told the model how many it may start: {description}"
    );
}

/// The prompt this tool draws belongs to the person who set the sub-task going, about content
/// they never asked to see, in the middle of work they are not reading. No kind is offered it,
/// whatever it holds: the capability a delegate has for reading files would otherwise hand it
/// over through the catch-all.
#[test]
fn a_delegate_is_never_offered_a_way_to_promote_a_slot() {
    for name in bravebot_core::delegate::Kind::NAMES {
        let kind = bravebot_core::delegate::Kind::from_name(name).expect("enumerated");
        let offered: Vec<String> = for_delegate(
            &kind.capabilities(),
            None,
            Some(&bravebot_core::delegate::Definitions::default()),
            Deadlines::BUILT_IN,
        )
        .iter()
        .map(|t| t.function.name.clone())
        .collect();
        assert!(
            !offered.iter().any(|t| t == "vet_content"),
            "a {name} was offered a way to put quarantined bytes into its own context"
        );
    }
}

/// A tool a run's gates would refuse on every call is a tool the model has to be told to
/// ignore, so the set follows the capabilities rather than being listed per kind.
#[test]
fn a_delegate_is_offered_only_the_tools_its_capabilities_reach() {
    use bravebot_core::delegate::Kind;

    let names = |kind: Kind| -> Vec<String> {
        for_delegate(&kind.capabilities(), None, None, Deadlines::BUILT_IN)
            .iter()
            .map(|t| t.function.name.clone())
            .collect()
    };

    let reader = names(Kind::Reader);
    assert!(reader.contains(&"read_file".to_string()));
    assert!(reader.contains(&"spawn_processor".to_string()));
    assert!(!reader.contains(&"run".to_string()));
    assert!(!reader.contains(&"read_output".to_string()));
    assert!(!reader.contains(&"write_file".to_string()));
    assert!(!reader.contains(&"edit_file".to_string()));

    let checker = names(Kind::Checker);
    assert!(checker.contains(&"run".to_string()));
    assert!(checker.contains(&"read_output".to_string()));
    assert!(!checker.contains(&"write_file".to_string()));
    assert!(!checker.contains(&"edit_file".to_string()));

    let worker = names(Kind::Worker);
    assert!(worker.contains(&"write_file".to_string()));
    assert!(worker.contains(&"edit_file".to_string()));
    assert!(worker.contains(&"run".to_string()));
}

/// Neither tool has an audience from inside a delegate. The question would put a task the
/// person never set to them, and the list would replace the one they are watching with the
/// steps of a sub-task they did not ask about.
#[test]
fn a_delegate_is_offered_no_task_list_and_no_way_to_ask() {
    for name in bravebot_core::delegate::Kind::NAMES {
        let kind = bravebot_core::delegate::Kind::from_name(name).expect("enumerated");
        let offered: Vec<String> = for_delegate(
            &kind.capabilities(),
            None,
            Some(&bravebot_core::delegate::Definitions::default()),
            Deadlines::BUILT_IN,
        )
        .iter()
        .map(|t| t.function.name.clone())
        .collect();
        assert!(
            !offered.iter().any(|t| t == "ask_user"),
            "a {name} was offered a question to put to somebody"
        );
        assert!(
            !offered.iter().any(|t| t == "todo_write"),
            "a {name} was offered the task list a person is watching"
        );
        assert!(
            !offered.iter().any(|t| t == "schedule_next"),
            "a {name} was offered a way to pace a loop it is not a tick of"
        );
        assert!(
            !offered.iter().any(|t| t == "request_path"),
            "a {name} was offered reach to a path nobody set up for it"
        );
    }
}

/// A kind holds the network capability so the driver can make its model call, and that is
/// the whole of what it buys: a delegate pointing a request at a host of its own would be
/// egress nobody approved for this sub-task, and the person asked about the host would be
/// arbitrating a task they never set. The one tool whose capability is held and whose name is
/// still withheld, so it is worth a test of its own.
#[test]
fn no_kind_is_offered_a_tool_that_reaches_the_network() {
    for name in bravebot_core::delegate::Kind::NAMES {
        let kind = bravebot_core::delegate::Kind::from_name(name).expect("enumerated");
        let capabilities = kind.capabilities();
        assert!(
            capabilities.contains(&bravebot_core::capability::Capability::WebFetch),
            "a {name} could not have made its own requests"
        );
        let offered: Vec<String> = for_delegate(
            &capabilities,
            None,
            Some(&bravebot_core::delegate::Definitions::default()),
            Deadlines::BUILT_IN,
        )
        .iter()
        .map(|t| t.function.name.clone())
        .collect();
        for reaching in ["fetch_url", "download_url", "web_search"] {
            assert!(
                !offered.iter().any(|t| t == reaching),
                "a {name} was offered {reaching}, a way to reach a host of its own"
            );
        }
    }
}

/// A definition confines a delegate to the tools it named, and only ever downwards: a name
/// it did not write is a tool the delegate does not get, and a name its kind does not reach
/// was dropped before this ever saw it.
#[test]
fn a_definition_confines_a_delegate_to_the_tools_it_named() {
    use bravebot_core::delegate::Kind;

    let named = ["read_file".to_string()];
    let offered: Vec<String> = for_delegate(
        &Kind::Worker.capabilities(),
        Some(&named),
        None,
        Deadlines::BUILT_IN,
    )
    .iter()
    .map(|t| t.function.name.clone())
    .collect();

    assert_eq!(offered, ["read_file"]);

    let all: Vec<String> = for_delegate(
        &Kind::Worker.capabilities(),
        None,
        None,
        Deadlines::BUILT_IN,
    )
    .iter()
    .map(|t| t.function.name.clone())
    .collect();
    assert!(
        all.len() > offered.len(),
        "confining a worker to one tool offered it no fewer than naming none did"
    );
}

/// Every kind that reads files is offered `read_git`, and only the two that may run a program
/// are offered `run`, so a reader reads a description that cannot send it there: it would spend
/// a round on a name that is not on its list and then have a refusal to explain to whoever asked
/// about the history.
#[test]
fn read_git_names_run_only_where_the_delegate_holds_one() {
    use bravebot_core::delegate::Kind;

    let described = |kind: Kind| {
        let offered = for_delegate(&kind.capabilities(), None, None, Deadlines::BUILT_IN);
        let runs = offered.iter().any(|tool| tool.function.name == "run");
        let said = offered
            .into_iter()
            .find(|tool| tool.function.name == "read_git")
            .expect("a kind that reads files is offered read_git")
            .function
            .description;
        (runs, said)
    };

    let (runs, reader) = described(Kind::Reader);
    assert!(!runs, "a reader was offered a way to run a program");
    assert!(
        !reader.contains("run"),
        "a reader's read_git named a tool it is not offered: {reader}"
    );
    assert!(
        reader.contains("elsewhere no tool on your list reads that history"),
        "a reader was not told what it cannot read: {reader}"
    );

    let (runs, checker) = described(Kind::Checker);
    assert!(runs, "a checker was not offered a way to run a program");
    assert!(
        checker.contains("elsewhere use run"),
        "a checker was not sent to the tool it holds: {checker}"
    );
    assert!(
        checker.contains("For --follow, blame or anything else use run."),
        "a checker was not sent to the tool it holds: {checker}"
    );
}

/// GIT-9. A status that ran out of time is told what can narrow it, which is a path and the
/// `search.maxSeconds` setting, and `git status` through run where the turn holds one. It is
/// not told about a range or a count, which a status does not take, and a log still is.
#[test]
fn a_status_out_of_time_names_what_narrows_a_status_and_a_log_keeps_its_advice() {
    use crate::git::Query;

    let with_run = read_git_time_note(Query::Status, None, true);
    assert!(with_run.contains("this status is partial"), "{with_run}");
    assert!(with_run.contains("search.maxSeconds"), "{with_run}");
    assert!(with_run.contains("use run with git status"), "{with_run}");
    assert!(!with_run.contains("range"), "{with_run}");
    assert!(!with_run.contains("count"), "{with_run}");

    let without_run = read_git_time_note(Query::Status, None, false);
    assert!(without_run.contains("search.maxSeconds"), "{without_run}");
    assert!(!without_run.contains("run"), "{without_run}");

    let log = read_git_time_note(Query::Log, None, true);
    assert!(
        log.contains("narrow it with a path, a range or a smaller count"),
        "{log}"
    );
    assert!(!log.contains("search.maxSeconds"), "{log}");
}

/// GIT-9. The sentence on an answer that stopped short names only arguments its question takes:
/// a cut show of a file names the offset that prints the next of its lines, and a show of a
/// commit or a directory is told nothing about a range or a count, which a show does not take,
/// whether it stopped at the cap or at the deadline. A show of a file cut only by a line past
/// 2,000 characters says the line was shortened and names `run` only where the turn holds it,
/// since `offset` and `limit` cannot print the rest of one line; one that also stopped with lines
/// left says both.
#[test]
fn a_stopped_answer_names_only_the_arguments_its_question_takes() {
    use crate::git::{Answer, Query, Showed};

    let file = Answer {
        cut: true,
        next_line: Some(2001),
        showed: Some(Showed::File),
        ..Answer::default()
    };
    let said = read_git_stopped_note(Query::Show, &file, true);
    assert!(said.contains("ask again with offset 2001"), "{said}");
    assert!(!said.contains("shortened"), "{said}");

    let long_line = Answer {
        cut: true,
        shortened: true,
        showed: Some(Showed::File),
        ..Answer::default()
    };
    let with_run = read_git_stopped_note(Query::Show, &long_line, true);
    assert!(
        with_run.contains("a line longer than 2,000 characters was shortened")
            && with_run.contains("run with git show prints it whole"),
        "{with_run}"
    );
    assert!(!with_run.contains("offset"), "{with_run}");
    let without_run = read_git_stopped_note(Query::Show, &long_line, false);
    assert!(
        without_run.contains("a line longer than 2,000 characters was shortened"),
        "{without_run}"
    );
    assert!(!without_run.contains("run"), "{without_run}");
    assert!(!without_run.contains("offset"), "{without_run}");

    let both = read_git_stopped_note(
        Query::Show,
        &Answer {
            next_line: Some(7),
            ..long_line.clone()
        },
        true,
    );
    assert!(
        both.contains("ask again with offset 7")
            && both.contains("a line longer than 2,000 characters was shortened"),
        "{both}"
    );

    for showed in [Showed::File, Showed::Tree, Showed::Commit] {
        let capped = Answer {
            cut: true,
            showed: Some(showed),
            ..Answer::default()
        };
        let late = Answer {
            timed_out: true,
            showed: Some(showed),
            ..Answer::default()
        };
        for said in [
            read_git_stopped_note(Query::Show, &capped, true),
            read_git_stopped_note(Query::Show, &late, true),
        ] {
            assert!(!said.is_empty(), "{showed:?}");
            assert!(!said.contains("range"), "{showed:?}: {said}");
            assert!(!said.contains("count"), "{showed:?}: {said}");
        }
    }
    let file_late = read_git_stopped_note(
        Query::Show,
        &Answer {
            timed_out: true,
            showed: Some(Showed::File),
            ..Answer::default()
        },
        true,
    );
    assert!(file_late.contains("offset and limit"), "{file_late}");
    let commit_capped = read_git_stopped_note(
        Query::Show,
        &Answer {
            cut: true,
            showed: Some(Showed::Commit),
            ..Answer::default()
        },
        true,
    );
    assert!(
        commit_capped.contains("narrow it with a path"),
        "{commit_capped}"
    );

    for (query, refused) in [
        (Query::Diff, "count"),
        (Query::Tags, "path"),
        (Query::Search, "range"),
    ] {
        let capped = Answer {
            cut: true,
            ..Answer::default()
        };
        let said = read_git_stopped_note(query, &capped, true);
        assert!(!said.contains(refused), "{query:?}: {said}");
    }
    assert!(read_git_stopped_note(Query::Show, &Answer::default(), true).is_empty());
}

/// GIT-8. read_git declines a `.git` that is a file, and the description says so in a turn
/// offered `run` and in one that is not, so a planner working in a linked worktree does not
/// learn it from a refused call.
#[test]
fn read_git_says_a_dot_git_that_is_a_file_is_declined() {
    use bravebot_core::delegate::Kind;

    for kind in [Kind::Reader, Kind::Checker] {
        let said = for_delegate(&kind.capabilities(), None, None, Deadlines::BUILT_IN)
            .into_iter()
            .find(|tool| tool.function.name == "read_git")
            .expect("a kind that reads files is offered read_git")
            .function
            .description;
        assert!(
            said.contains("the .git file of a linked worktree or a submodule is declined")
                && said.contains("except at the root of your checkout"),
            "the description did not say a .git file is declined: {said}"
        );
    }
}

/// The description and the refusal are read in one context, so they have to agree. A turn told
/// in the description that nothing on its list reads the history, and then told by the refusal
/// to read it with git, has been given both answers at once.
#[test]
fn a_declined_repository_names_run_only_where_the_turn_holds_one() {
    let failed = crate::workspace::WorkspaceError::Git {
        path: "project".to_string(),
        declined: crate::git::Declined::Untrusted,
    };

    let offered = git_failure(failed.describe("project"), &failed, Running::Offered);
    assert!(
        offered.contains("Use run to read it with git instead."),
        "a turn holding run was not told to use it: {offered}"
    );

    let withheld = git_failure(failed.describe("project"), &failed, Running::Withheld);
    assert!(
        withheld.contains("read_git does not open it"),
        "the refusal stopped saying what happened: {withheld}"
    );
    assert!(
        !withheld.contains("run"),
        "a turn holding no run was told to use it: {withheld}"
    );
}

/// The names a planner may write are the names the kernel will accept, and the reason to pick
/// one is the definition's own sentence. A schema listing the three compiled-in kinds in a
/// session that resolved a fourth would leave the only name worth writing unwritable.
#[test]
fn the_kinds_the_planner_is_offered_are_the_ones_this_session_resolved() {
    use bravebot_core::delegate::{Definition, Definitions, Kind};

    let mut delegates = Definitions::default();
    delegates.insert(Definition::from_file(
        "rule-reviewer",
        "Checks a diff against the rule. Use before asking for a review.",
        Kind::Reader,
        None,
        "",
        ".bravebot/agents/rule-reviewer.md",
    ));

    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &delegates,
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let kind = &spawn.function.parameters["properties"]["kind"];

    assert_eq!(
        kind["enum"],
        json!(["reader", "checker", "worker", "rule-reviewer"])
    );
    let described = kind["description"].as_str().expect("a description");
    assert!(
        described.contains(
            "\n- rule-reviewer: Checks a diff against the rule. Use before asking for a \
             review."
        ),
        "the planner was given no reason to pick the definition: {described}"
    );
}

/// ADDRESS-14. A definition kept for a person is in neither the enumeration `spawn_agent` takes
/// nor the descriptions beside it, for a planner or for a delegate that may delegate.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_definition_kept_for_a_person_is_not_offered_to_a_planner() {
    use bravebot_core::delegate::{Definition, Definitions, Kind};

    let mut delegates = Definitions::default();
    for (name, by_person, by_planner) in [
        ("both-ways", true, true),
        ("person-only", true, false),
        ("planner-only", false, true),
    ] {
        delegates.insert(
            Definition::from_file(name, "does a part", Kind::Reader, None, "", name)
                .startable_by(by_person, by_planner),
        );
    }
    let expected = json!(["reader", "checker", "worker", "both-ways", "planner-only"]);

    let planner = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &delegates,
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let delegate = for_delegate(
        &Kind::Worker.capabilities(),
        None,
        Some(&delegates),
        Deadlines::BUILT_IN,
    );
    for (who, tools) in [("planner", planner), ("delegate", delegate)] {
        let spawn = tools
            .iter()
            .find(|tool| tool.function.name == "spawn_agent")
            .expect("offered a way to delegate");
        let kind = &spawn.function.parameters["properties"]["kind"];
        assert_eq!(kind["enum"], expected, "{who}");
        assert!(
            !kind["description"]
                .as_str()
                .expect("a description")
                .contains("person-only"),
            "{who} was told of a definition kept for a person"
        );
    }
}

/// AGENT-6. A list of names is handed on as one, and anything else is refused with what the
/// field takes, so a malformed list never reaches the kernel as "keep every server".
#[test]
fn a_server_list_that_is_not_a_list_of_names_is_refused() {
    assert!(matches!(servers_kept(&json!({"task": "t"})), Ok(None)));
    assert!(matches!(
        servers_kept(&json!({"mcp_servers": null})),
        Ok(None)
    ));
    let kept = servers_kept(&json!({"mcp_servers": ["docs", "weather"]}))
        .expect("a list of names")
        .expect("named");
    assert_eq!(
        kept.label(),
        bravebot_core::label::Label::untrusted_public(),
        "labelled other than as a planner's argument"
    );

    for malformed in [json!("docs"), json!(["docs", 3]), json!({"docs": true})] {
        let refused = servers_kept(&json!({ "mcp_servers": malformed }))
            .err()
            .unwrap_or_else(|| panic!("{malformed} was taken for a list of names"));
        assert!(refused.contains("must be an array"), "{refused}");
    }
}

/// DELEGATE-78, AGENT-3. A call with a waiting entry says when the planner is asked again from
/// its count and all its delegates, the waiting ones included, and that an end which only starts
/// an entry does not count.
///
/// Rejects: a sentence that is the same whatever the count, one that counts only the delegates
/// started with the call, and one that drops the line from the user.
#[test]
fn a_call_with_a_waiting_entry_says_when_the_planner_is_asked_again_from_its_count() {
    let caveat = "An end that only starts a waiting entry does not count towards that and does \
                  not ask you.";
    for (wake_after, when) in [
        (
            1,
            "the turn asks you again when the first report is in, while the others keep working, \
             and again as each of the rest reports.",
        ),
        (
            2,
            "the turn asks you again when 2 of them have reported, while the others keep \
             working, and again as each of the rest reports.",
        ),
        (
            3,
            "the turn asks you again when all 3 have reported, and not before unless a line from \
             the user arrives or another call's delegates wake it.",
        ),
    ] {
        let ran = fan_out(&json!({
            "kind": "reader", "task": "t", "wake_after": wake_after,
            "each": [{"task": "a"}, {"task": "b", "after": 1}, {"task": "c"}]
        }));
        assert!(!ran.failed, "{}", ran.told);
        assert!(
            ran.told.contains(&format!("{when} {caveat}")),
            "{wake_after}: {}",
            ran.told
        );
    }
}

/// DELEGATE-17 and AGENT-3. The result of a call says when the planner is asked again from the
/// call's own count, so a planner that asked to be woken after all of a batch is not told it
/// will be asked as each report arrives.
#[test]
fn the_start_message_says_when_the_planner_is_asked_again_from_the_calls_count() {
    let first = "the turn asks you again when the first report is in, while the others keep \
                 working, and again as each of the rest reports.";
    assert_eq!(when_asked_again(3, 1, true), first);
    assert_eq!(
        when_asked_again(3, 2, true),
        "the turn asks you again when 2 of them have reported, while the others keep \
         working, and again as each of the rest reports."
    );
    let all = "the turn asks you again when all 3 have reported, and not before unless a line \
               from the user arrives or another call's delegates wake it.";
    assert_eq!(when_asked_again(3, 3, true), all);
    assert_eq!(when_asked_again(3, 40, true), all);
    // A delegate's own call: no typed line ends its wait, so none is said to.
    assert_eq!(
        when_asked_again(3, 3, false),
        "the turn asks you again when all 3 have reported, and not before unless another \
         call's delegates wake it."
    );
    assert_eq!(when_asked_again(3, 1, false), first);
    for wake_after in [1, 5] {
        for typed_lines_wake in [true, false] {
            assert_eq!(
                when_asked_again(1, wake_after, typed_lines_wake),
                "the turn asks you again when the report is in."
            );
        }
    }
}

/// DELEGATE-25 and AGENT-3. The planner is told, in the description of `spawn_agent` and in the
/// result of a call that started delegates, that it cannot stop one and that a person can stop just
/// that one with `x` in its view. A planner not told the route has no way to know it exists, and
/// the only stop it can name is ending the session, which ends every delegate (#5409).
///
/// The sentence is the driver's own and the same for every delegate, so it carries no content.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_planner_is_told_it_and_a_person_can_stop_one_delegate() {
    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &bravebot_core::delegate::Definitions::default(),
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let described = &tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate")
        .function
        .description;
    for said in [
        "You can stop a delegate with job_output and kill",
        "a person can stop just one with x in its view",
        "do not suggest ending the session",
    ] {
        assert!(
            described.contains(said),
            "the description did not say {said:?}: {described}"
        );
    }
    assert!(
        !described.contains("Ctrl-C"),
        "the description named a key that ends the whole turn: {described}"
    );
    assert_eq!(
        described
            .matches("You can stop a delegate with job_output and kill")
            .count(),
        1,
        "the sentence was said more than once: {described}"
    );
}

/// DELEGATE-17 and AGENT-3. The planner is offered `wake_after` as a whole number of at least
/// one, with a description saying what it does and when to use it. A field the turn reads and
/// the schema leaves out is one no planner writes.
#[test]
fn the_planner_is_offered_a_count_of_delegates_to_wake_after() {
    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &bravebot_core::delegate::Definitions::default(),
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let wake_after = &spawn.function.parameters["properties"]["wake_after"];
    assert_eq!(wake_after["type"], json!("integer"));
    assert_eq!(wake_after["minimum"], json!(1));
    let described = wake_after["description"].as_str().expect("a description");
    for said in [
        "Delegates that must end before you are asked again",
        "default 1",
        "A typed line or another call's count also wakes you.",
    ] {
        assert!(described.contains(said), "{said:?} is not in {described}");
    }
    let required = spawn.function.parameters["required"]
        .as_array()
        .expect("a list");
    assert!(
        !required.contains(&json!("wake_after")),
        "wake_after is required"
    );

    // A delegate that may delegate: a typed line never ends its wait, so its description
    // says only what does.
    for name in bravebot_core::delegate::Kind::NAMES {
        let kind = bravebot_core::delegate::Kind::from_name(name).expect("enumerated");
        let held = for_delegate(
            &kind.capabilities(),
            None,
            Some(&bravebot_core::delegate::Definitions::default()),
            Deadlines::BUILT_IN,
        );
        let spawn = held
            .iter()
            .find(|tool| tool.function.name == "spawn_agent")
            .unwrap_or_else(|| panic!("a {name} above the bottom is offered spawn_agent"));
        let described = spawn.function.parameters["properties"]["wake_after"]["description"]
            .as_str()
            .expect("a description");
        assert!(
            described.contains("Delegates that must end before you are asked again")
                && described.ends_with(" Another call's count still wakes you."),
            "{name}: {described}"
        );
        assert!(!described.contains("typed line"), "{name}: {described}");
    }
}

/// DELEGATE-17 and AGENT-3. `wake_after` left out is 1, a whole number above zero is kept as
/// written, and 0, a negative or fractional number or anything but a number is refused with a
/// sentence naming the field, so a malformed count never reaches the turn as the default.
#[test]
fn a_wake_after_that_is_not_a_count_of_delegates_is_refused() {
    assert_eq!(wake_after_asked(&json!({"task": "t"})), Ok(1));
    assert_eq!(wake_after_asked(&json!({"wake_after": null})), Ok(1));
    assert_eq!(wake_after_asked(&json!({"wake_after": 1})), Ok(1));
    assert_eq!(wake_after_asked(&json!({"wake_after": 7})), Ok(7));
    for malformed in [json!(0), json!(-2), json!(1.5), json!("3"), json!([2])] {
        let refused = wake_after_asked(&json!({ "wake_after": malformed }))
            .expect_err(&format!("{malformed} was taken for a count"));
        assert!(refused.contains("'wake_after'"), "{refused}");
    }
}

/// AGENT-7. The `budget` description says a figure buys a few dozen requests and not that many
/// thousand tokens of reading, because every request counts the whole conversation, and that a
/// delegate pays for the delegates it starts from its own budget. Rejects: a description that gives
/// the format and not what a figure buys, which a planner reads as tokens of reading, and one that
/// leaves a delegate to hand out all it has.
#[test]
fn the_budget_description_says_a_figure_buys_requests_and_not_tokens_of_reading() {
    let described = available(
        Scheduling::ArrangingALook,
        Arming::Unavailable,
        Deadlines::BUILT_IN,
        Running::Offered,
    )
    .into_iter()
    .find(|t| t.function.name == "spawn_agent")
    .expect("spawn_agent is offered")
    .function
    .parameters["properties"]["budget"]["description"]
        .to_string();
    assert!(
        described.contains("Each request counts the whole conversation")
            && described.contains("2m is about thirty requests, not 2m tokens of reading")
            && described.contains("pays for them from its own budget")
            && described.contains("only part of what it has left"),
        "{described}"
    );
}

/// DELEGATE-29. A figure is a count of tokens above zero, as a number or in `/limit`'s words,
/// and anything else is refused with what the field takes, so a malformed figure never reaches
/// the kernel as "no budget".
#[test]
fn a_budget_that_is_not_a_count_of_tokens_is_refused() {
    assert!(matches!(budget_asked(&json!({"task": "t"})), Ok(None)));
    assert!(matches!(budget_asked(&json!({"budget": null})), Ok(None)));
    for (written, tokens) in [
        (json!(40_000), 40_000),
        (json!("500k"), 500_000),
        (json!("2m"), 2_000_000),
        (json!("750000"), 750_000),
    ] {
        assert_eq!(
            budget_figure(&json!({ "budget": written }), "budget"),
            Ok(Some(tokens)),
            "{written}"
        );
    }
    let labelled = budget_asked(&json!({"budget": "2m"}))
        .expect("a count")
        .expect("named");
    assert_eq!(
        labelled.label(),
        bravebot_core::label::Label::untrusted_public(),
        "labelled other than as a planner's argument"
    );

    for malformed in [
        json!(0),
        json!(-5),
        json!(1.5),
        json!("0"),
        json!("lots"),
        json!("3 credits"),
        json!([5]),
        json!(true),
    ] {
        let refused = budget_asked(&json!({ "budget": malformed }))
            .err()
            .unwrap_or_else(|| panic!("{malformed} was taken for a budget"));
        assert!(refused.contains("must be a count of tokens"), "{refused}");
    }
}

/// DELEGATE-69. The call's `total_budget` takes the figures `budget` does, and anything else is
/// refused naming `total_budget` rather than `budget`, so a malformed cap never reaches the
/// kernel as "no cap". Rejects: a parser that ignores the field, one that reads `budget`'s value
/// in its place, and a refusal that names the wrong field.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_total_budget_that_is_not_a_count_of_tokens_is_refused() {
    assert!(matches!(
        total_budget_asked(&json!({"task": "t"})),
        Ok(None)
    ));
    assert!(matches!(
        total_budget_asked(&json!({"total_budget": null})),
        Ok(None)
    ));
    assert!(
        matches!(total_budget_asked(&json!({"budget": "2m"})), Ok(None)),
        "a per-delegate budget was read as the call's cap"
    );
    for (written, tokens) in [
        (json!(40_000), 40_000),
        (json!("500k"), 500_000),
        (json!("2m"), 2_000_000),
    ] {
        let labelled = total_budget_asked(&json!({ "total_budget": written }))
            .expect("a count")
            .expect("named");
        assert_eq!(
            budget_figure(&json!({ "total_budget": written }), "total_budget"),
            Ok(Some(tokens)),
            "{written}"
        );
        assert_eq!(
            labelled.label(),
            bravebot_core::label::Label::untrusted_public(),
            "labelled other than as a planner's argument"
        );
    }
    for malformed in [
        json!(0),
        json!(-5),
        json!(1.5),
        json!("0"),
        json!("lots"),
        json!("3 credits"),
        json!([5]),
        json!(true),
    ] {
        let refused = total_budget_asked(&json!({ "total_budget": malformed }))
            .err()
            .unwrap_or_else(|| panic!("{malformed} was taken for a total budget"));
        assert!(
            refused.contains("'total_budget' must be a count of tokens"),
            "{refused}"
        );
    }
}

/// DELEGATE-69. The planner reads a `total_budget` property that says it is for the whole call,
/// divided equally, and that each delegate's own budget still applies. Rejects: a schema without
/// the property, which no planner writes, and one that does not say the cap only lowers.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_planner_is_offered_a_total_budget_for_a_call() {
    let described = available(
        Scheduling::ArrangingALook,
        Arming::Unavailable,
        Deadlines::BUILT_IN,
        Running::Offered,
    )
    .into_iter()
    .find(|t| t.function.name == "spawn_agent")
    .expect("spawn_agent is offered")
    .function
    .parameters["properties"]["total_budget"]["description"]
        .to_string();
    assert!(
        described.contains("Most tokens for the call")
            && described.contains("split equally among delegates")
            && described.contains("own budget still applies"),
        "{described}"
    );
}

/// AGENT-9. The planner is offered `model` and `effort`, neither required, each as one string or
/// a list of strings, and `effort`'s string form lists the five levels the driver sends. A list's
/// elements are checked by the driver, which refuses a word naming no level. Rejects: a schema
/// without the fields, which no planner writes, a schema offering only the string form, so that no
/// planner writes a list, an effort list written out by hand that drifts from `Effort::ALL`, and a
/// list form that takes any word unchecked.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn the_planner_is_offered_a_model_and_an_effort_for_its_delegates() {
    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &bravebot_core::delegate::Definitions::default(),
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let properties = &spawn.function.parameters["properties"];
    let levels = json!(
        bravebot_aichat::protocol::Effort::ALL
            .iter()
            .map(|level| level.as_str())
            .chain(["inherit"])
            .collect::<Vec<_>>()
    );
    assert_eq!(properties["model"]["anyOf"][0]["type"], json!("string"));
    assert_eq!(properties["model"]["anyOf"][1]["type"], json!("array"));
    assert_eq!(
        properties["model"]["anyOf"][1]["items"]["type"],
        json!("string")
    );
    assert_eq!(properties["effort"]["anyOf"][0]["type"], json!("string"));
    assert_eq!(properties["effort"]["anyOf"][0]["enum"], levels);
    assert_eq!(properties["effort"]["anyOf"][1]["type"], json!("array"));
    assert_eq!(
        properties["effort"]["anyOf"][1]["items"]["type"],
        json!("string")
    );
    // The list form names the levels once, on the string form; the driver checks each element
    // (`an_effort_that_names_no_level_is_refused_before_anything_starts`).
    let refused = effort_asked(&json!({"effort": ["low", "turbo"]}), 2)
        .err()
        .unwrap_or_else(|| panic!("a list naming no level was taken"));
    assert!(
        refused.contains("low, medium, high, xhigh, max"),
        "{refused}"
    );
    for field in ["model", "effort"] {
        let described = properties[field]["description"]
            .as_str()
            .unwrap_or_else(|| panic!("{field} has no description"));
        assert!(
            described.contains("every delegate of the call")
                && described.contains("a list as long as each"),
            "{described}"
        );
    }
    let required = spawn.function.parameters["required"]
        .as_array()
        .expect("a list");
    assert!(!required.contains(&json!("model")) && !required.contains(&json!("effort")));
}

/// AGENT-10. `temperature` is offered as a number or a list, optional, and the driver takes a
/// number, a list as long as `each`, or a figure written as text, and refuses one outside 0 to 2,
/// a word, or a list of the wrong length. Rejects: a parser that passes on a figure no service
/// takes, or a schema that makes the field required.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_temperature_is_offered_as_a_number_and_checked_before_anything_starts() {
    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &bravebot_core::delegate::Definitions::default(),
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let property = &spawn.function.parameters["properties"]["temperature"];
    assert_eq!(property["anyOf"][0]["type"], json!("number"));
    assert_eq!(property["anyOf"][1]["type"], json!("array"));
    let required = spawn.function.parameters["required"]
        .as_array()
        .expect("a list");
    assert!(!required.contains(&json!("temperature")));

    assert!(matches!(temperature_asked(&json!({}), 2), Ok(None)));
    for taken in [json!(1.3), json!([0, "2"])] {
        let figures = temperature_asked(&json!({ "temperature": taken }), 2)
            .expect("a figure from 0 to 2")
            .expect("named");
        assert_eq!(
            figures.iter().map(Option::is_some).collect::<Vec<_>>(),
            [true, true],
            "{taken}"
        );
    }
    for refused in [json!(2.5), json!(-0.1), json!("hot"), json!([1.0])] {
        let said = temperature_asked(&json!({ "temperature": refused }), 2)
            .err()
            .unwrap_or_else(|| panic!("{refused} was taken for a temperature"));
        assert!(said.contains("a number from 0 to 2"), "{said}");
    }
}

/// AGENT-9. A call's `model` or `effort` string is one value per delegate, labelled as the
/// planner's argument, and anything but a non-empty string is refused with a sentence naming the
/// field. Rejects: a parser that hands the kernel a value labelled trusted, one that gives only
/// the first delegate of a fan-out the value, and one that reads a malformed field as left out.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_model_or_effort_that_is_not_a_name_is_refused() {
    assert!(matches!(model_asked(&json!({"task": "t"}), 2), Ok(None)));
    assert!(matches!(
        effort_asked(&json!({"effort": null}), 2),
        Ok(None)
    ));

    let models = model_asked(&json!({"model": "opus"}), 3)
        .expect("a name")
        .expect("named");
    assert_eq!(models.len(), 3, "a value for each delegate of the call");
    for model in &models {
        assert_eq!(
            model.as_ref().map(|model| model.label()),
            Some(bravebot_core::label::Label::untrusted_public()),
            "labelled other than as a planner's argument"
        );
    }

    for malformed in [
        json!(""),
        json!(" "),
        json!(5),
        json!(true),
        json!({"a": 1}),
    ] {
        let refused = model_asked(&json!({ "model": malformed }), 1)
            .err()
            .unwrap_or_else(|| panic!("{malformed} was taken for a model"));
        assert!(refused.starts_with("error: 'model'"), "{refused}");
        let refused = effort_asked(&json!({ "effort": malformed }), 1)
            .err()
            .unwrap_or_else(|| panic!("{malformed} was taken for a level"));
        assert!(
            refused.starts_with("error: 'effort' must be one of low, medium, high"),
            "{refused}"
        );
    }
}

/// AGENT-9. A call's effort word that names none of the five levels, as the string or
/// as one element of a list, is refused before any delegate starts, and the refusal names the
/// levels. A level in another case is taken. Rejects: a parser that labels any non-empty word and
/// leaves it to resolution, which would start the delegate at the turn's level without saying so.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn an_effort_that_names_no_level_is_refused_before_anything_starts() {
    for unknown in [json!("extreme"), json!(["low", "turbo"])] {
        let refused = effort_asked(&json!({ "effort": unknown }), 2)
            .err()
            .unwrap_or_else(|| panic!("{unknown} was taken for a level"));
        assert!(
            refused.contains("low, medium, high, xhigh, max"),
            "the refusal does not name the levels: {refused}"
        );
        let started = delegates_ran_on(&json!({
            "kind": "migrator", "task": "t", "each": ["a", "b"], "effort": unknown
        }));
        assert!(started.is_empty(), "{unknown} started {started:?}");
    }
    let taken = effort_asked(&json!({"effort": [" High", "inherit"]}), 2)
        .expect("a level and inherit")
        .expect("named");
    assert_eq!(
        taken.iter().map(Option::is_some).collect::<Vec<_>>(),
        [true, false]
    );
    // The level's own word reaches the spec, and so the start record, however the planner spelled
    // it, so the start and end records name it alike (DELEGATE-13, TRACE-8). Rejects: labelling the
    // planner's spelling, which the start record would show as `effort  High`.
    assert_eq!(
        delegates_ran_on(&json!({
            "kind": "migrator", "task": "t", "each": ["a", "b"], "effort": [" High", " HIGH\n"]
        })),
        ran(&[(Some("haiku"), Some("high")), (Some("haiku"), Some("high"))]),
        "a level spelled otherwise reaches the spec as the level's word"
    );
}

/// ACP-23. Every delegate one `spawn_agent` call starts is reported with the id dispatch gave that
/// call and with the capability kind its definition resolved to, for two calls of different kinds.
/// Rejects: a `Delegation` that carries no spawning call, one that carries the call of a different
/// spawn, one that carries the definition's name as the kind, and one that holds a fixed kind.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn every_delegate_a_call_starts_is_reported_with_that_call_and_its_capability_kind() {
    use super::arguments::{Scratch, with_tools};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::delegate::Kind;
    use bravebot_core::policy::{ReleasePlan, Routing};

    let scratch = Scratch::new("delegate-parent-call");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "fan a task out");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        &mut sink,
    )
    .expect("policy");
    policy.install_model_names(tier_words());
    let mut reporter = crate::report::RecordingReporter::default();
    let first = crate::report::CallId::next();
    let second = crate::report::CallId::next();
    for (call, task, kind) in [(first, "x", "reader"), (second, "y", "checker")] {
        with_tools(&workspace, |tools| {
            spawn_agent(
                &mut policy,
                tools,
                &mut reporter,
                &json!({ "kind": kind, "task": task, "each": ["a", "b"] }),
                Some(call),
            )
        });
    }
    let seen: Vec<_> = reporter
        .delegated
        .iter()
        .map(|delegation| (delegation.spawned_by, delegation.holds))
        .collect();
    assert_eq!(
        seen,
        vec![
            (Some(first), Kind::Reader),
            (Some(first), Kind::Reader),
            (Some(second), Kind::Checker),
            (Some(second), Kind::Checker),
        ]
    );
}

/// ACP-23. A delegate a board's task starts has no spawning call, so it is reported with none.
/// Rejects: `start_task` minting a call id of its own for the delegate.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegate_a_board_task_starts_is_reported_with_no_spawning_call() {
    use super::arguments::{Scratch, with_tools};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::policy::{ReleasePlan, Routing};

    let scratch = Scratch::new("delegate-board-no-parent");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "fan a task out");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        &mut sink,
    )
    .expect("policy");
    policy.install_model_names(tier_words());
    let mut reporter = crate::report::RecordingReporter::default();
    let started = with_tools(&workspace, |tools| {
        start_task(&mut policy, tools, &mut reporter, "reader", None, "x", &[])
    });
    assert!(matches!(started, TaskStart::Started(..)));
    assert_eq!(reporter.delegated.len(), 1);
    assert_eq!(reporter.delegated[0].spawned_by, None);
}

/// AGENT-9. One call's `model` and `effort` reach every delegate it fans out over, in
/// the spec each delegate is seeded with. Rejects: `spawn_agent` ignoring the fields, and passing
/// them to the first delegate of the call only.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn every_delegate_of_a_call_runs_on_the_model_and_effort_it_named() {
    use super::arguments::{Scratch, with_tools};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::policy::{ReleasePlan, Routing};

    let scratch = Scratch::new("delegate-model-and-effort");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "fan a task out");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        &mut sink,
    )
    .expect("policy");
    policy.install_model_names(tier_words());
    let produced = with_tools(&workspace, |tools| {
        spawn_agent(
            &mut policy,
            tools,
            &mut crate::report::IgnoreReports,
            &json!({
                "kind": "reader",
                "task": "x",
                "each": ["a", "b"],
                "model": "opus",
                "effort": "xhigh"
            }),
            None,
        )
    });
    let ran: Vec<(Option<String>, Option<String>)> = produced
        .delegate
        .iter()
        .map(|(_, seeded)| {
            (
                seeded.spec.model().map(str::to_string),
                seeded.spec.effort().map(str::to_string),
            )
        })
        .collect();
    assert_eq!(
        ran,
        vec![
            (Some("opus".to_string()), Some("xhigh".to_string())),
            (Some("opus".to_string()), Some("xhigh".to_string())),
        ]
    );
}

/// AGENT-9. A call whose `model` and `effort` are lists as long as `each`
/// starts each delegate on its own entry's model and level, in the order of `each`. Rejects: a
/// parser that gives every delegate the first element, one that reverses or drops the order, and
/// one that refuses a list.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn one_call_runs_each_delegate_on_its_own_model_and_effort() {
    use super::arguments::{Scratch, with_tools};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::policy::{ReleasePlan, Routing};

    let scratch = Scratch::new("delegate-model-and-effort-each");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "fan a task out");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        &mut sink,
    )
    .expect("policy");
    policy.install_model_names(tier_words());
    let produced = with_tools(&workspace, |tools| {
        spawn_agent(
            &mut policy,
            tools,
            &mut crate::report::IgnoreReports,
            &json!({
                "kind": "reader",
                "task": "x",
                "each": ["a", "b", "c"],
                "model": ["opus", "sonnet", "haiku"],
                "effort": ["low", "high", "max"]
            }),
            None,
        )
    });
    let ran: Vec<(Option<String>, Option<String>)> = produced
        .delegate
        .iter()
        .map(|(_, seeded)| {
            (
                seeded.spec.model().map(str::to_string),
                seeded.spec.effort().map(str::to_string),
            )
        })
        .collect();
    assert_eq!(
        ran,
        vec![
            (Some("opus".to_string()), Some("low".to_string())),
            (Some("sonnet".to_string()), Some("high".to_string())),
            (Some("haiku".to_string()), Some("max".to_string())),
        ]
    );
}

/// AGENT-10. A call whose `temperature` is a list as long as `each` starts each delegate at its own
/// entry's figure, in the order of `each`. Rejects: a parser that gives every delegate the first
/// figure, or one that reverses or drops the order.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn one_call_runs_each_delegate_at_its_own_temperature() {
    use super::arguments::{Scratch, with_tools};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::policy::{ReleasePlan, Routing};

    let scratch = Scratch::new("delegate-temperature-each");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "fan a task out");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        &mut sink,
    )
    .expect("policy");
    let produced = with_tools(&workspace, |tools| {
        spawn_agent(
            &mut policy,
            tools,
            &mut crate::report::IgnoreReports,
            &json!({
                "kind": "reader",
                "task": "x",
                "each": ["a", "b"],
                "temperature": [0.2, 1.3]
            }),
            None,
        )
    });
    let ran: Vec<Option<f64>> = produced
        .delegate
        .iter()
        .map(|(_, seeded)| seeded.spec.temperature())
        .collect();
    assert_eq!(ran, vec![Some(0.2), Some(1.3)]);
}

/// What each delegate of one `spawn_agent` call runs on, from a fresh policy holding a `migrator`
/// definition that names `haiku` at `low`.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn delegates_ran_on(arguments: &Value) -> Vec<(Option<String>, Option<String>)> {
    use super::arguments::{Scratch, with_tools};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::delegate::{Definition, Definitions, Kind};
    use bravebot_core::policy::{ReleasePlan, Routing};

    let scratch = Scratch::new("delegate-model-over-definition");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "fan a task out");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        &mut sink,
    )
    .expect("policy");
    let mut definitions = Definitions::default();
    definitions.insert(
        Definition::from_file(
            "migrator",
            "a staged refactor",
            Kind::Reader,
            None,
            "",
            ".bravebot/agents/migrator.md",
        )
        .with_model("haiku")
        .with_effort("low"),
    );
    policy.install_delegates(definitions);
    // What the turn installs from the person's settings (AGENT-9).
    policy.install_model_names(tier_words());
    let produced = with_tools(&workspace, |tools| {
        spawn_agent(
            &mut policy,
            tools,
            &mut crate::report::IgnoreReports,
            arguments,
            None,
        )
    });
    produced
        .delegate
        .iter()
        .map(|(_, seeded)| {
            (
                seeded.spec.model().map(str::to_string),
                seeded.spec.effort().map(str::to_string),
            )
        })
        .collect()
}

fn tier_words() -> Vec<String> {
    ["opus", "sonnet", "haiku"].map(str::to_string).to_vec()
}

fn ran(pairs: &[(Option<&str>, Option<&str>)]) -> Vec<(Option<String>, Option<String>)> {
    pairs
        .iter()
        .map(|(model, effort)| (model.map(str::to_string), effort.map(str::to_string)))
        .collect()
}

/// AGENT-9, DELEGATE-22, DELEGATE-27. A call's model and effort replace a
/// definition's, and a call naming none, or naming `inherit` as the string or as one element of a
/// list, leaves that delegate on its definition's value, or the turn's where the definition names
/// none. Rejects: a definition's value winning over the call's, `inherit` sent as a model or a
/// level, `inherit` clearing a definition's value, and one element's `inherit` spilling onto the
/// next element's value.
#[test]
fn a_calls_model_and_effort_replace_a_definitions_and_inherit_keeps_it() {
    assert_eq!(
        delegates_ran_on(&json!({
            "kind": "migrator", "task": "x", "each": ["a", "b"],
            "model": "opus", "effort": "xhigh"
        })),
        ran(&[(Some("opus"), Some("xhigh")), (Some("opus"), Some("xhigh"))]),
        "the call's values replace the definition's"
    );
    assert_eq!(
        delegates_ran_on(&json!({"kind": "migrator", "task": "x"})),
        ran(&[(Some("haiku"), Some("low"))]),
        "a call naming none leaves the definition's"
    );
    assert_eq!(
        delegates_ran_on(&json!({
            "kind": "migrator", "task": "x", "model": "inherit", "effort": " Inherit "
        })),
        ran(&[(Some("haiku"), Some("low"))]),
        "inherit as the string leaves the definition's"
    );
    assert_eq!(
        delegates_ran_on(&json!({
            "kind": "migrator", "task": "x", "each": ["a", "b", "c"],
            "model": ["opus", "inherit", "sonnet"],
            "effort": ["inherit", "high", "INHERIT"]
        })),
        ran(&[
            (Some("opus"), Some("low")),
            (Some("haiku"), Some("high")),
            (Some("sonnet"), Some("low")),
        ]),
        "inherit as an element leaves that delegate alone"
    );
    assert_eq!(
        delegates_ran_on(&json!({
            "kind": "reader", "task": "x", "each": ["a", "b"],
            "model": "inherit", "effort": ["inherit", "max"]
        })),
        ran(&[(None, None), (None, Some("max"))]),
        "with no definition, inherit leaves the turn's"
    );
}

/// AGENT-9. A list of models or levels is one labelled value per delegate, and a list
/// whose length is not the number of delegates, or one holding anything but a non-empty string,
/// is refused with a sentence naming the field and the count it needs. Rejects: a parser that
/// pads a short list or cuts a long one, one that skips a bad element, and one that labels an
/// element other than as the planner's argument.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_list_of_models_or_efforts_must_name_one_for_each_delegate() {
    let models = model_asked(&json!({"model": ["opus", "sonnet"]}), 2)
        .expect("a list")
        .expect("named");
    assert_eq!(
        models
            .iter()
            .map(|model| model.as_ref().map(|model| model.label()))
            .collect::<Vec<_>>(),
        vec![Some(bravebot_core::label::Label::untrusted_public()); 2],
        "labelled other than as a planner's argument"
    );

    for wrong in [
        json!([]),
        json!(["opus"]),
        json!(["opus", "sonnet", "haiku"]),
    ] {
        let refused = model_asked(&json!({ "model": wrong }), 2)
            .err()
            .unwrap_or_else(|| panic!("{wrong} was taken for two models"));
        assert!(
            refused.starts_with("error: 'model'") && refused.contains("a list of 2 names"),
            "{refused}"
        );
        let refused = effort_asked(&json!({ "effort": wrong }), 2)
            .err()
            .unwrap_or_else(|| panic!("{wrong} was taken for two levels"));
        assert!(
            refused.starts_with("error: 'effort'") && refused.contains("a list of 2 of them"),
            "{refused}"
        );
    }

    for bad in [
        json!(""),
        json!(" "),
        json!(5),
        json!(null),
        json!(["opus"]),
    ] {
        let refused = model_asked(&json!({ "model": ["opus", bad] }), 2)
            .err()
            .unwrap_or_else(|| panic!("{bad} was taken for a model"));
        assert!(refused.starts_with("error: 'model'"), "{refused}");
        let refused = effort_asked(&json!({ "effort": ["low", bad] }), 2)
            .err()
            .unwrap_or_else(|| panic!("{bad} was taken for a level"));
        assert!(refused.starts_with("error: 'effort'"), "{refused}");
    }
}

/// AGENT-9. One call whose list of models names one a call may not name after one it may, or
/// whose list of levels names a word that is no level after one that is, starts no delegate and
/// is answered with the refusal. Rejects: a gate that starts the delegates before the bad element
/// and refuses only the rest.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_list_with_one_name_a_call_may_not_give_starts_no_delegate() {
    use super::arguments::{Scratch, with_tools};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::policy::{ReleasePlan, Routing};

    for (arguments, refusal) in [
        (
            json!({"kind": "reader", "task": "x", "each": ["a", "b"], "model": ["opus", "gpt-9"]}),
            "refused: there is no model called 'gpt-9' that a call may name; the names are opus",
        ),
        (
            json!({"kind": "reader", "task": "x", "each": ["a", "b"], "effort": ["high", "bogus"]}),
            "error: 'effort' must be one of",
        ),
    ] {
        let scratch = Scratch::new("delegate-mixed-list");
        let workspace = Workspace::new(&scratch.path).expect("workspace");
        let mut routing = Routing::new();
        routing.insert_trusted("task", "fan a task out");
        let mut sink = RecordingSink::new();
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead]),
            &mut sink,
        )
        .expect("policy");
        policy.install_model_names(tier_words());
        let mut reporter = crate::report::RecordingReporter::default();
        let produced = with_tools(&workspace, |tools| {
            spawn_agent(&mut policy, tools, &mut reporter, &arguments, None)
        });
        let proof = policy.authorise_display_release("test inspects the tool result");
        let told = produced.text.clone().declassify(&proof);
        assert!(produced.failed, "{arguments}: {told}");
        assert!(told.starts_with(refusal), "{arguments}: {told}");
        assert_eq!(
            produced.delegate.len(),
            0,
            "{arguments}: a delegate started"
        );
        assert!(reporter.delegated.is_empty(), "{arguments}: one was shown");
    }
}

/// DELEGATE-7: the planner is told which definitions cannot delegate, since a task that fans work
/// out to sub-delegates is not one such a delegate can do and the planner would otherwise write
/// it one. A definition that names its tools without `spawn_agent`, or an empty `spawns:` list,
/// takes delegating away; one that names `spawn_agent`, names no tools, or names some delegates
/// it may start keeps it.
///
/// Rejects: no sentence for a definition that cannot delegate, the sentence on every line, and the
/// sentence on a definition that names `spawn_agent`, names no tools, or names some delegates.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_definition_that_cannot_delegate_is_offered_as_one() {
    use bravebot_core::delegate::{Definition, Definitions, Kind};

    let tools = |names: &[&str]| Some(names.iter().map(|name| name.to_string()).collect());
    let mut delegates = Definitions::default();
    delegates.insert(Definition::from_file(
        "no-spawn",
        "Reads.",
        Kind::Worker,
        tools(&["read_file", "run"]),
        "",
        "a.md",
    ));
    delegates.insert(
        Definition::from_file("no-delegates", "Works.", Kind::Worker, None, "", "a.md")
            .with_spawns(Vec::new()),
    );
    delegates.insert(Definition::from_file(
        "with-spawn",
        "Coordinates.",
        Kind::Worker,
        tools(&["read_file", "spawn_agent"]),
        "",
        "a.md",
    ));
    delegates.insert(Definition::from_file(
        "unnamed-tools",
        "Does it.",
        Kind::Worker,
        None,
        "",
        "a.md",
    ));
    delegates.insert(
        Definition::from_file("some-delegates", "Splits.", Kind::Worker, None, "", "a.md")
            .with_spawns(vec!["reader".to_string()]),
    );

    let planner_tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &delegates,
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = planner_tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let described = spawn.function.parameters["properties"]["kind"]["description"]
        .as_str()
        .expect("a description");
    let line = |name: &str| {
        described
            .lines()
            .find(|line| line.starts_with(&format!("- {name}: ")))
            .unwrap_or_else(|| panic!("{name} was not offered: {described}"))
    };
    let sentence = " Its delegates cannot start delegates of their own.";
    for name in ["no-spawn", "no-delegates"] {
        assert!(
            line(name).ends_with(&format!("with its tool calls){sentence}")),
            "{name}: {}",
            line(name)
        );
    }
    for name in ["with-spawn", "unnamed-tools", "some-delegates", "reader"] {
        assert!(
            !line(name).contains("cannot start delegates"),
            "{name}: {}",
            line(name)
        );
    }
}

/// What one `spawn_agent` call did against a fresh policy holding a goal-carrying `auditor` and an
/// answer-shaped `shaper`: the goal each started delegate carries, the text the planner was told,
/// whether the call failed, and how many delegates the call started.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn goals_of(arguments: &Value) -> (Vec<Option<String>>, String, bool) {
    use super::arguments::{Scratch, with_tools};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::delegate::{Definition, Definitions, Kind};
    use bravebot_core::policy::{ReleasePlan, Routing};

    let scratch = Scratch::new("delegate-goal");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "fan a task out");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        &mut sink,
    )
    .expect("policy");
    let mut definitions = Definitions::default();
    definitions.insert(
        Definition::from_file(
            "auditor",
            "checks the work",
            Kind::Reader,
            None,
            "",
            ".bravebot/agents/auditor.md",
        )
        .with_goal("every test passes"),
    );
    definitions.insert(
        Definition::from_file(
            "shaper",
            "answers in a shape",
            Kind::Reader,
            None,
            "",
            ".bravebot/agents/shaper.md",
        )
        .with_answer("{ok: boolean}"),
    );
    policy.install_delegates(definitions);
    let produced = with_tools(&workspace, |tools| {
        spawn_agent(
            &mut policy,
            tools,
            &mut crate::report::IgnoreReports,
            arguments,
            None,
        )
    });
    let proof = policy.authorise_display_release("test inspects the tool result");
    let told = produced.text.clone().declassify(&proof);
    let goals = produced
        .delegate
        .iter()
        .map(|(_, seeded)| seeded.spec.goal().map(str::to_string))
        .collect();
    (goals, told, produced.failed)
}

/// WORKER-9. Another program's agent is sent its definition's instructions and the task alone, so
/// a call whose entry for one waits for an earlier report starts no delegate. The `references`
/// half is `external_worker::a_worker_cannot_be_handed_references`.
///
/// Rejects: starting the worker and dropping the report, starting the entries before it, and
/// refusing a worker that waits for none.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_call_that_would_hand_a_worker_more_than_its_task_starts_none() {
    use super::arguments::{Scratch, with_tools};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::delegate::{Definition, Definitions, Kind};
    use bravebot_core::policy::{ReleasePlan, Routing};

    let scratch = Scratch::new("delegate-worker-waiting");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let spawn = |arguments: Value| {
        let mut routing = Routing::new();
        routing.insert_trusted("task", "fan a task out");
        let mut sink = RecordingSink::new();
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead]),
            &mut sink,
        )
        .expect("policy");
        let mut definitions = Definitions::default();
        definitions.insert(
            Definition::from_file("helper", "an outside agent", Kind::Reader, None, "", "home")
                .with_worker("stand-in"),
        );
        policy.install_delegates(definitions);
        let produced = with_tools(&workspace, |tools| {
            spawn_agent(
                &mut policy,
                tools,
                &mut crate::report::IgnoreReports,
                &arguments,
                None,
            )
        });
        let proof = policy.authorise_display_release("test inspects the tool result");
        let told = produced.text.clone().declassify(&proof);
        let started = produced.delegate.len();
        (started, told, produced.failed)
    };
    let (started, told, failed) = spawn(json!({
        "kind": "reader", "task": "x",
        "each": [{"task": "a"}, {"kind": "helper", "task": "b", "after": 1}]
    }));
    assert!(failed && started == 0, "{told}");
    assert!(
        told.contains("helper runs another program's agent") && told.contains("entry 2 of 'each'"),
        "{told}"
    );
    let (started, told, failed) = spawn(json!({"kind": "helper", "task": "x"}));
    assert!(!failed && started == 1, "{told}");
}

/// DELEGATE-70. The `goal` a call names is the one every delegate of the call carries, `each`
/// included, in place of the definition's; a call naming none leaves the definition's, and a
/// definition with none leaves none. Rejects: a handler that drops the field, one that gives it to
/// the first delegate of a fan-out only, one where the definition's goal wins, and one that
/// clears the definition's goal when the call names none.
#[test]
fn a_calls_goal_reaches_every_delegate_in_place_of_the_definitions() {
    assert_eq!(
        goals_of(&json!({"kind": "auditor", "task": "x"})).0,
        [Some("every test passes".to_string())],
        "a call naming none leaves the definition's"
    );
    assert_eq!(
        goals_of(&json!({"kind": "auditor", "task": "x", "goal": "  no warnings "})).0,
        [Some("no warnings".to_string())],
        "the call's goal replaces the definition's, trimmed"
    );
    assert_eq!(
        goals_of(&json!({
            "kind": "auditor", "task": "x", "each": ["a", "b", "c"], "goal": "it builds"
        }))
        .0,
        vec![Some("it builds".to_string()); 3],
        "one goal for every delegate of a fan-out"
    );
    assert_eq!(
        goals_of(&json!({"kind": "reader", "task": "x", "goal": null})).0,
        [None],
        "null names none"
    );
    assert_eq!(
        goals_of(&json!({"kind": "reader", "task": "x"})).0,
        [None],
        "a delegate with no goal anywhere has none"
    );
}

/// DELEGATE-70. A goal that is not a non-empty string of at most the cap is refused with the form
/// that is accepted, and no delegate starts. Rejects: a parser that reads an empty or padded-blank
/// goal as none, one that stringifies a number or list, one that cuts a long goal to the cap, and
/// one that starts the delegate before it has read the field.
#[test]
fn a_goal_that_is_not_a_condition_is_refused_and_starts_nothing() {
    let long = "x".repeat(bravebot_core::delegate::MOST_GOAL_CHARS + 1);
    for malformed in [
        json!(""),
        json!("   "),
        json!(5),
        json!(true),
        json!(["a"]),
        json!({"a": 1}),
        json!(long),
    ] {
        let (goals, told, failed) =
            goals_of(&json!({"kind": "auditor", "task": "x", "goal": malformed}));
        assert!(failed, "{malformed}: {told}");
        assert!(
            told.starts_with("error: 'goal' must be a condition")
                && told.contains(&bravebot_core::delegate::MOST_GOAL_CHARS.to_string()),
            "{told}"
        );
        assert!(goals.is_empty(), "{malformed}: a delegate started");
    }
    let exact = "x".repeat(bravebot_core::delegate::MOST_GOAL_CHARS);
    assert_eq!(
        goals_of(&json!({"kind": "auditor", "task": "x", "goal": exact}))
            .0
            .len(),
        1,
        "a goal at the cap was refused"
    );
}

/// DELEGATE-66, DELEGATE-70. A goal named for a definition that gives its answer a shape is
/// refused in words that name the accepted form, and the same call without the goal starts.
/// Rejects: a handler that carries the goal onto a one-request delegate, one that refuses the
/// definition whatever the call says, and one that hands the gate the call as an entry of `each`,
/// which names an entry the call did not write.
#[test]
fn a_goal_for_an_answer_shaped_definition_is_refused_in_the_call() {
    let (goals, told, failed) =
        goals_of(&json!({"kind": "shaper", "task": "x", "goal": "it is right"}));
    assert!(failed && goals.is_empty(), "{told}");
    assert!(
        told.contains("shaper") && told.contains("leave goal out"),
        "{told}"
    );
    assert!(
        !told.contains("each"),
        "the call wrote no each, so the refusal names no entry: {told}"
    );
    let (goals, told, failed) = goals_of(&json!({"kind": "shaper", "task": "x"}));
    assert!(!failed && goals == [None], "{told}");
}

/// DELEGATE-70, DELEGATE-30. A goal for a delegate the parent may not start changes nothing: the
/// refusal is the one the same call has without the goal, and no delegate starts. Rejects: a
/// handler that lets a goal select a name the parent's list left out, and one whose refusal
/// differs once a goal is named.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_goal_for_a_kind_the_parent_may_not_start_is_refused_like_the_same_call_without_one() {
    use super::arguments::{Scratch, with_tools};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::delegate::{Definition, Definitions, Kind};
    use bravebot_core::policy::{ReleasePlan, Routing};

    let mut all = Definitions::default();
    all.insert(
        Definition::from_file(
            "lister",
            "starts the others",
            Kind::Worker,
            None,
            "",
            ".bravebot/agents/lister.md",
        )
        .with_spawns(vec!["reader".to_string()]),
    );
    let told_for = |arguments: Value| {
        let scratch = Scratch::new("delegate-goal-spawns");
        let workspace = Workspace::new(&scratch.path).expect("workspace");
        let mut routing = Routing::new();
        routing.insert_trusted("task", "fan a task out");
        let mut sink = RecordingSink::new();
        let mut turn = Policy::begin(
            routing.clone(),
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut sink,
        )
        .expect("policy");
        turn.install_delegates(all.clone());
        let spec = turn
            .before_delegate(
                &bravebot_core::value::Labelled::new(
                    "lister".to_string(),
                    bravebot_core::label::Label::untrusted_public(),
                ),
                &bravebot_core::value::Labelled::new(
                    "list".to_string(),
                    bravebot_core::label::Label::untrusted_public(),
                ),
                None,
            )
            .expect("a lister may be started");
        let mut child_sink = RecordingSink::new();
        let mut child = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            &mut child_sink,
        )
        .expect("policy")
        .within(&spec);
        child.install_delegates(all.clone());
        let produced = with_tools(&workspace, |tools| {
            spawn_agent(
                &mut child,
                tools,
                &mut crate::report::IgnoreReports,
                &arguments,
                None,
            )
        });
        let proof = child.authorise_display_release("test inspects the tool result");
        (
            produced.text.clone().declassify(&proof),
            produced.failed,
            produced.delegate.len(),
            child.delegates_started().count(),
        )
    };
    let without = told_for(json!({"kind": "worker", "task": "x"}));
    let with = told_for(json!({"kind": "worker", "task": "x", "goal": "it is done"}));
    assert!(without.1, "the list was not enforced: {}", without.0);
    assert_eq!(with, without, "a goal changed the refusal or what started");
    assert_eq!((with.2, with.3), (0, 0));
    let allowed = told_for(json!({"kind": "reader", "task": "x", "goal": "it is done"}));
    assert!(!allowed.1 && allowed.2 == 1, "{}", allowed.0);
}

/// DELEGATE-70. The planner is offered `goal` as an optional string, and no tool a delegate
/// holds can write one: the schemas of every other tool carry no `goal` field that sets a
/// delegate's own. Rejects: a schema without the field, one that requires it, and a second tool
/// (a board write, a message) that takes a `goal` for the caller's own run.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn only_spawn_agent_offers_a_goal_and_it_is_optional() {
    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &bravebot_core::delegate::Definitions::default(),
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    assert_eq!(
        spawn.function.parameters["properties"]["goal"]["type"],
        json!("string")
    );
    let required = spawn.function.parameters["required"].to_string();
    assert!(!required.contains("goal"), "goal is required: {required}");
    // The one other tool that names a goal is the shared-goal launch of a team board, which sets
    // what its peers share and not the condition any run is judged against.
    for tool in tools
        .iter()
        .filter(|tool| tool.function.name != "spawn_agent")
    {
        let named = tool.function.parameters["properties"].get("goal").is_some();
        assert!(
            !named || tool.function.name == "team_board",
            "{} takes a goal",
            tool.function.name
        );
    }
}

/// DELEGATE-70, AGENT-12 (R23, R24, R29-R33 description half). The description of `goal` warns the
/// planner of what the judge sees and of what burns the rounds: only the delegate's own transcript
/// (commands run, writes made, its text), a judgement each time the delegate would answer, at most
/// five sent-back rounds, the judge's tokens counted against the budget, and that a condition the
/// transcript cannot show will not be met. Rejects: a bare "a condition" description that leaves
/// the planner to write "the code is clean", and one that omits that the judge's spend counts.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_goal_description_warns_what_the_judge_can_see_and_what_it_costs() {
    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &bravebot_core::delegate::Definitions::default(),
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let said = spawn.function.parameters["properties"]["goal"]["description"]
        .as_str()
        .expect("the goal has a description");
    for part in [
        "each time the delegate would answer",
        "at most 5 times",
        "only the delegate's own transcript",
        "the commands it ran",
        "the writes it made",
        "will not be met",
        "tokens count against the budget",
    ] {
        assert!(
            said.to_lowercase().contains(&part.to_lowercase()),
            "the goal description lacks {part:?}: {said}"
        );
    }
}

/// CHECKOUT-2: the planner is told which definitions work in a checkout, since their report is
/// about the last commit and not the tree it may have just edited. A reader is given none.
#[test]
fn a_definition_asking_for_a_checkout_is_offered_as_working_in_one() {
    use bravebot_core::delegate::{Definition, Definitions, Kind};

    let mut delegates = Definitions::default();
    for (name, kind) in [("migrator", Kind::Worker), ("reviewer", Kind::Reader)] {
        delegates.insert(
            Definition::from_file(name, "Does it.", kind, None, "", "a.md").with_checkout(),
        );
    }
    delegates.insert(Definition::from_file(
        "tester",
        "Does it.",
        Kind::Checker,
        None,
        "",
        "a.md",
    ));

    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &delegates,
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let described = spawn.function.parameters["properties"]["kind"]["description"]
        .as_str()
        .expect("a description");
    let line = |name: &str| {
        described
            .lines()
            .find(|line| line.starts_with(&format!("- {name}: ")))
            .unwrap_or_else(|| panic!("{name} was not offered: {described}"))
    };
    assert_eq!(
        line("migrator"),
        "- migrator: Does it. (limit: 120 rounds; a round is one reply with its tool calls) \
         Its delegates work in a checkout of the last commit, which holds no change not yet \
         committed unless the call sets isolation to \"checkout_with_changes\"."
    );
    assert_eq!(
        line("reviewer"),
        "- reviewer: Does it. (limit: 60 rounds; a round is one reply with its tool calls)"
    );
    assert_eq!(
        line("tester"),
        "- tester: Does it. (limit: 80 rounds; a round is one reply with its tool calls)"
    );
}

/// DELEGATE-6: the planner sizes a task to the rounds its kind allows, so each kind's line in
/// `kind` names that kind's own figure from `Kind::rounds`, and what a round is.
///
/// Rejects: a line with no figure, one kind's figure on another's line, and a hard-coded figure
/// that drifts from the kind.
#[test]
fn each_kind_the_planner_may_pick_names_the_rounds_it_allows() {
    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &bravebot_core::delegate::Definitions::default(),
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let described = spawn.function.parameters["properties"]["kind"]["description"]
        .as_str()
        .expect("a description");
    for name in bravebot_core::delegate::Kind::NAMES {
        let kind = bravebot_core::delegate::Kind::from_name(name).expect("enumerated");
        let line = described
            .lines()
            .find(|line| line.starts_with(&format!("- {name}: ")))
            .unwrap_or_else(|| panic!("no line for {name}: {described}"));
        assert!(
            line.contains(&format!(
                "(limit: {} rounds; a round is one reply with its tool calls)",
                kind.rounds()
            )),
            "{name}: {line}"
        );
    }
}

/// AGENT-8: a definition naming an external worker runs no rounds here, so its line names the
/// worker's alias and no round limit.
///
/// Rejects: the kind's round limit on a worker's line.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_definition_naming_a_worker_is_listed_with_no_round_limit() {
    use bravebot_core::delegate::{Definition, Definitions, Kind};

    let mut delegates = Definitions::default();
    delegates.insert(
        Definition::from_file(
            "helper",
            "An outside agent.",
            Kind::Reader,
            None,
            "",
            "home",
        )
        .with_worker("stand-in"),
    );
    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &delegates,
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let described = spawn.function.parameters["properties"]["kind"]["description"]
        .as_str()
        .expect("a description");
    let line = described
        .lines()
        .find(|line| line.starts_with("- helper: "))
        .expect("a line for the definition");
    assert!(line.contains("stand-in"), "{line}");
    assert!(!line.contains("limit:"), "{line}");
}

/// AGENT-5: an `each` that names no delegate is refused with a sentence saying it was empty. An
/// empty array is not read as a missing `each`, which would be one delegate on the shared task,
/// and is not accepted as naming zero delegates, which would start nothing and answer nothing.
///
/// Rejects: `tasks_in` returning `Ok` for an empty `each`, either the empty list or the shared
/// task alone, and a refusal that does not say the list was empty.
#[test]
fn an_empty_each_is_refused_with_a_sentence_saying_it_was_empty() {
    let refusal = tasks_in(&json!({"task": "t", "each": []}))
        .map(|tasks| tasks.len())
        .expect_err("an empty each named no delegate and was accepted");
    assert!(
        refusal.contains("'each' was empty"),
        "the planner is not told the list was empty: {refusal}"
    );
    assert_eq!(
        tasks_in(&json!({"task": "t"})).map(|tasks| tasks.len()),
        Ok(1),
        "a call with no each at all is the one task, which the empty list must not be read as"
    );
}

/// AGENT-5: each delegate of a fan-out is told the shared `task` followed by its own entry, so
/// the instruction says what to do before it says what differs. A delegate told its entry
/// first reads the part that differs ahead of the part that says what to do with it.
///
/// Rejects: `format!("{entry}\n\n{task}")` in `tasks_in`, and a composition that drops either
/// half or reuses one entry for every delegate.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn each_delegate_is_told_the_shared_task_followed_by_its_own_entry() {
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::policy::{ReleasePlan, Routing};

    let tasks = tasks_in(&json!({"task": "SHARED", "each": ["FIRST", "SECOND"]}))
        .expect("two entries are accepted");
    let mut sink = RecordingSink::new();
    let mut routing = Routing::new();
    routing.insert_trusted("task", "compose a fan-out");
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        &mut sink,
    )
    .expect("policy");
    let proof = policy.authorise_display_release("what a delegate was asked to do");
    let told: Vec<String> = tasks
        .into_iter()
        .map(|entry| entry.task.declassify(&proof))
        .collect();
    assert_eq!(
        told,
        ["SHARED\n\nFIRST", "SHARED\n\nSECOND"],
        "a delegate was not told the shared task and then its own entry"
    );
}

/// AGENT-5: a planner told the most one call starts splits a fan-out into calls of that size,
/// where one told nothing sends a call that is refused and then sends the shared task again.
/// The figure in the text of `each` is the one `tasks_in` refuses past, and the text says a
/// further call starts more.
///
/// Rejects: a description with no limit, one that gives the limit and not what to do past it,
/// and a figure written into the text that differs from the one the refusal enforces.
#[test]
fn the_each_field_says_one_call_starts_at_most_the_fan_out_limit() {
    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &bravebot_core::delegate::Definitions::default(),
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let described = spawn.function.parameters["properties"]["each"]["description"]
        .as_str()
        .expect("a description");

    let named: usize = described
        .split(|c: char| !c.is_ascii_digit())
        .find(|word| !word.is_empty())
        .unwrap_or_else(|| panic!("no limit in the text of each: {described}"))
        .parse()
        .expect("a count");
    assert!(
        described.contains(&format!("at most {named} delegates")),
        "the limit is not stated as the most one call starts: {described}"
    );
    assert!(
        described.contains("further call"),
        "the text does not say a further call starts more: {described}"
    );

    let entries = |count: usize| json!({"task": "t", "each": vec!["e"; count]});
    assert_eq!(
        tasks_in(&entries(named)).map(|tasks| tasks.len()),
        Ok(named),
        "the text names a count the call does not accept"
    );
    assert!(
        tasks_in(&entries(named + 1)).is_err(),
        "the text names a count below what the call accepts"
    );
    assert_eq!(named, MAX_FANOUT);

    let tool_text = &spawn.function.description;
    assert!(
        !tool_text.chars().any(|c| c.is_ascii_digit()),
        "the limit belongs in the text of each, not the tool's description: {tool_text}"
    );
}

/// CHECKOUT-1, CHECKOUT-23: the planner is offered two values for `isolation`, and told that the
/// second also carries the working directory's changes and what for.
#[test]
fn the_isolation_field_offers_a_checkout_with_the_working_directorys_changes() {
    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &bravebot_core::delegate::Definitions::default(),
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let isolation = &spawn.function.parameters["properties"]["isolation"];
    assert_eq!(
        isolation["enum"],
        serde_json::json!(["checkout", "checkout_with_changes"])
    );
    let described = isolation["description"].as_str().expect("a description");
    assert!(
        described.contains("A new checkout of the last commit per delegate")
            && described.contains("with your changes copied in for checkout_with_changes"),
        "{described}"
    );
}

/// CHECKOUT-7: the planner reads this before it fans out, and a fetch in each checkout moves
/// the refs of the working directory and races the others. A planner without `run` cannot
/// fetch itself, so it is told to leave the fetch to one delegate. Either one writes the task
/// each delegate gets, so either one is told not to ask for a stash, whose single ref a pop in
/// any checkout takes from.
#[test]
fn the_isolation_field_says_checkouts_share_refs_and_who_fetches_once() {
    let described = |running: Running| -> String {
        let tools = for_planner(
            Scheduling::ArrangingALook,
            crate::watch::Arming::Unavailable,
            &bravebot_core::delegate::Definitions::default(),
            Deadlines::BUILT_IN,
            running,
        );
        let spawn = tools
            .iter()
            .find(|tool| tool.function.name == "spawn_agent")
            .expect("a planner is offered a way to delegate");
        spawn.function.parameters["properties"]["isolation"]["description"]
            .as_str()
            .expect("a description")
            .to_string()
    };
    let shared = "Checkouts share refs, tags and the stash with your working directory and \
                  each other";
    let stash = "do not have a delegate in one use git stash.";

    let running = described(Running::Offered);
    assert!(
        running.contains(stash),
        "a planner with run is not told the checkouts share a stash: {running}"
    );
    assert!(
        running.contains(shared)
            && running.contains("run a fetch they need once yourself before starting them"),
        "a planner with run is not told the checkouts share refs and to fetch first: {running}"
    );
    let withheld = described(Running::Withheld);
    assert!(
        withheld.contains(stash),
        "a planner without run is not told the checkouts share a stash: {withheld}"
    );
    assert!(
        withheld.contains(shared)
            && withheld.contains("have one of them run a fetch they need, not each")
            && !withheld.contains("yourself"),
        "a planner without run is not told the checkouts share refs, or is told to fetch \
         itself: {withheld}"
    );
}

/// SCHED-6: a delegate is offered no `schedule_next`, so the descriptions it receives must not
/// send it there. `read_file` carries a paragraph about the later look that differs by turn,
/// and a delegate's list built with the one for a turn that arranges it would name the tool. `run`
/// sends a watch request to the skill `watching` (RUN-18), which names no such tool.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegates_descriptions_do_not_name_schedule_next() {
    use bravebot_core::capability::{Capability, CapabilitySet};
    let offered = for_delegate(
        &CapabilitySet::from_iter([Capability::FileRead, Capability::ShellExec]),
        None,
        None,
        Deadlines::BUILT_IN,
    );
    for name in ["read_file", "run"] {
        let tool = offered
            .iter()
            .find(|t| t.function.name == name)
            .unwrap_or_else(|| panic!("{name} is offered to this delegate"));
        assert!(
            !tool.function.description.contains("schedule_next"),
            "a delegate was told to call schedule_next in {name}: {}",
            tool.function.description
        );
    }
    let read = offered
        .iter()
        .find(|t| t.function.name == "read_file")
        .expect("read_file is offered to this delegate");
    assert!(
        read.function
            .description
            .to_lowercase()
            .contains("nothing asks about this line again"),
        "read_file does not say no later look is coming: {}",
        read.function.description
    );
}

/// DELEGATE-35. The names a delegate is told it cannot call are found from [`delegate_may_call`]
/// over the planner's list, and the names dispatch refuses are found by calling each one. For a
/// reader, a checker and a worker, with and without the way to delegate and in a checkout, the two
/// sets are equal, so the brief and the refusal cannot drift. Rejects a second copy of the rule
/// in either place.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_names_a_delegate_is_told_it_cannot_call_are_the_names_dispatch_refuses() {
    use super::arguments::{Scratch, told, with_tools};
    use bravebot_core::capability::CapabilitySet;
    use bravebot_core::delegate::Kind;
    use bravebot_core::event::RecordingSink;
    use bravebot_core::policy::{ReleasePlan, Routing};

    let planner = for_planner(
        Scheduling::ArrangingALook,
        Arming::Allowed { free: 1 },
        &bravebot_core::delegate::Definitions::default(),
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let names: Vec<String> = planner
        .iter()
        .map(|tool| tool.function.name.clone())
        .collect();
    assert!(
        names.len() > 20,
        "the planner's list is too short to say anything: {names:?}"
    );
    let scratch = Scratch::new("delegate-refusal-agrees");
    let workspace = Workspace::new(&scratch.path).expect("workspace");

    for kind in ["reader", "checker", "worker"] {
        let held: &'static CapabilitySet = Box::leak(Box::new(
            Kind::from_name(kind).expect("a kind").capabilities(),
        ));
        for (may_delegate, in_checkout) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let cannot_call: std::collections::BTreeSet<&str> = names
                .iter()
                .map(String::as_str)
                .filter(|name| !delegate_may_call(name, held, None, may_delegate, in_checkout))
                .collect();
            let mut refused = std::collections::BTreeSet::new();
            for name in &names {
                let call: ToolCall = serde_json::from_value(serde_json::json!({
                    "id": "a",
                    "function": { "name": name, "arguments": "{}" }
                }))
                .expect("a call");
                let mut routing = Routing::new();
                routing.insert_trusted("task", "look");
                let mut sink = RecordingSink::new();
                let mut policy =
                    Policy::begin(routing, ReleasePlan::new(), held.clone(), &mut sink)
                        .expect("policy");
                let output = with_tools(&workspace, |tools| {
                    tools.delegated = true;
                    tools.delegate = Some(DelegateCall {
                        capabilities: held,
                        may_delegate,
                        in_checkout,
                        kind,
                        id: bravebot_core::delegate::DelegateId::nth(1),
                    });
                    dispatch(
                        &mut policy,
                        tools,
                        &mut crate::confirm::ApproveWrites,
                        &mut crate::report::IgnoreReports,
                        &call,
                    )
                });
                let said = told(&mut policy, &output.text);
                let writing_refused = matches!(name.as_str(), "write_file" | "edit_file")
                    && said.contains("this kind of delegate writes nothing");
                if said.contains(&format!("the {kind} delegate may not call {name};"))
                    || writing_refused
                {
                    refused.insert(name.as_str());
                }
            }
            assert_eq!(
                cannot_call, refused,
                "{kind}, may_delegate {may_delegate}, in a checkout {in_checkout}: the brief and dispatch disagree"
            );
        }
    }
}

/// DELEGATE-69, AGENT-11. A run that holds a budget of its own is told nothing of what its
/// delegates may spend between them, whether their bounds add up or one has none, because its own
/// budget bounds them. The same fan-out from a run with no budget is told both. Rejects: a
/// sentence given to a run holding a budget, and one withheld from a run holding none.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_run_holding_a_budget_is_not_told_what_its_delegates_may_spend_between_them() {
    let bounded = [Some(2_000_000), Some(2_000_000)];
    let one_unbounded = [Some(2_000_000), None];
    assert_eq!(budget_sentence(None, 2, true, &[], &bounded, true), None);
    assert_eq!(
        budget_sentence(None, 2, true, &[], &one_unbounded, true),
        None
    );
    let said = budget_sentence(None, 2, true, &[], &bounded, false)
        .expect("no budget of its own is told the sum");
    assert!(said.contains("may spend at most 4000000 tokens"), "{said}");
    let said = budget_sentence(None, 2, true, &[], &one_unbounded, false)
        .expect("no budget of its own is told it is unbounded");
    assert!(said.contains("is not bounded"), "{said}");
}

/// One delegate a fan-out started, as the spec it was seeded with says.
#[derive(Debug, PartialEq)]
struct Started {
    definition: String,
    task: String,
    model: Option<String>,
    effort: Option<String>,
    budget: Option<u64>,
}

/// What one `spawn_agent` call did, from a fresh policy that may delegate to a `migrator`
/// definition budgeted at a million tokens.
struct FannedOut {
    failed: bool,
    told: String,
    started: Vec<Started>,
    shown: usize,
    /// The checkouts the call made and the ones it removed, as the trail records them
    /// (CHECKOUT-19), each the path after "made " or "removed ".
    made: Vec<String>,
    removed: Vec<String>,
}

fn fan_out(arguments: &Value) -> FannedOut {
    fan_out_in(arguments, false)
}

fn fan_out_in(arguments: &Value, repository: bool) -> FannedOut {
    fan_out_bounded(arguments, repository, None)
}

/// [`fan_out`], in a git repository with one commit when `repository` is set, and with a `builder`
/// definition beside `migrator` that asks for a checkout of its own (CHECKOUT-2), which a call
/// outside a repository cannot be given. `bound` is the turn's `max_running_delegates`
/// (DELEGATE-7), where one is set.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(
    clippy::too_many_lines,
    reason = "one fixture builds the repository, the policy, the definitions and the trail it reads back"
)]
fn fan_out_bounded(arguments: &Value, repository: bool, bound: Option<u32>) -> FannedOut {
    use super::arguments::{Scratch, with_tools};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::delegate::{Definition, Definitions, Kind};
    use bravebot_core::policy::{ReleasePlan, Routing};

    let scratch = Scratch::new("delegate-each-entries");
    if repository {
        std::fs::write(scratch.path.join("a.txt"), "a\n").expect("a file to commit");
        for line in [
            &["init", "-q", "-b", "main"][..],
            &["add", "a.txt"],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                "one",
            ],
        ] {
            let status = std::process::Command::new("git")
                .args(line)
                .current_dir(&scratch.path)
                .status()
                .expect("git runs");
            assert!(status.success(), "git {line:?}");
        }
    }
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "fan a task out");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead, Capability::ShellExec]),
        &mut sink,
    )
    .expect("policy")
    .with_delegate_bound(bound);
    let mut definitions = Definitions::default();
    definitions.insert(
        Definition::from_file(
            "migrator",
            "a staged refactor",
            Kind::Reader,
            None,
            "",
            ".bravebot/agents/migrator.md",
        )
        .with_budget(1_000_000),
    );
    if repository {
        // A checkout is made only of a repository whose .git this session trusts (CHECKOUT-4).
        let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
        trust.trust(".");
        policy = policy.with_trust(trust);
    }
    definitions.insert(
        Definition::from_file(
            "builder",
            "builds in a checkout",
            Kind::Checker,
            None,
            "",
            ".bravebot/agents/builder.md",
        )
        .with_checkout(),
    );
    policy.install_delegates(definitions);
    policy.install_model_names(tier_words());
    let mut reporter = crate::report::RecordingReporter::default();
    let produced = with_tools(&workspace, |tools| {
        spawn_agent(&mut policy, tools, &mut reporter, arguments, None)
    });
    let proof = policy.authorise_display_release("test inspects the tool result");
    let told = produced.text.clone().declassify(&proof);
    drop(policy);
    let checkouts = |did: &str| -> Vec<String> {
        sink.events()
            .iter()
            .filter_map(|event| match event {
                bravebot_core::event::Event::GatePassed {
                    gate: "checkout",
                    detail,
                } => detail.strip_prefix(did).map(str::to_string),
                _ => None,
            })
            .collect()
    };
    FannedOut {
        failed: produced.failed,
        told,
        started: produced
            .delegate
            .iter()
            .map(|(_, seeded)| Started {
                definition: seeded.spec.definition().to_string(),
                task: seeded.spec.task().to_string(),
                model: seeded.spec.model().map(str::to_string),
                effort: seeded.spec.effort().map(str::to_string),
                budget: seeded.spec.budget(),
            })
            .collect(),
        shown: reporter.delegated.len(),
        made: checkouts("made "),
        removed: checkouts("removed "),
    }
}

/// The call was refused with this sentence at its start and no delegate was started or shown.
fn assert_refused_starting_none(arguments: &Value, refusal: &str) {
    let ran = fan_out(arguments);
    assert!(ran.failed, "{arguments}: {}", ran.told);
    assert!(
        ran.told.starts_with(refusal),
        "{arguments}: wanted {refusal:?}, was told {:?}",
        ran.told
    );
    assert!(
        ran.started.is_empty(),
        "{arguments}: a delegate was started: {:?}",
        ran.started
    );
    assert_eq!(ran.shown, 0, "{arguments}: a delegate was shown");
}

/// AGENT-5. An entry of `each` that is an object names its own `kind` and `task`, so one call starts
/// delegates of different kinds on different tasks, each told the shared task and then its own.
/// Rejects: an implementation that reads only the string form of an entry, one that starts every
/// delegate as the call's kind whatever its entry names, and one that gives every delegate the
/// first entry's task.
#[test]
fn each_entry_object_starts_delegates_of_different_kinds() {
    let ran = fan_out(&json!({
        "kind": "reader",
        "task": "SHARED",
        "each": [
            {"kind": "reader", "task": "look at the code"},
            {"kind": "checker", "task": "run the tests"}
        ]
    }));
    assert!(!ran.failed, "{}", ran.told);
    assert_eq!(
        ran.started
            .iter()
            .map(|started| (started.definition.as_str(), started.task.as_str()))
            .collect::<Vec<_>>(),
        [
            ("reader", "SHARED\n\nlook at the code"),
            ("checker", "SHARED\n\nrun the tests"),
        ]
    );
    assert_eq!(ran.shown, 2, "both delegates were put on the screen");
}

/// AGENT-5. A field an entry leaves out is the call's: an entry naming only a kind runs on the
/// call's model, effort and budget, and an entry naming nothing but a task runs as the call's
/// kind. Rejects: an implementation that gives an object entry no model, effort or budget of the
/// call's, and one that takes an omitted `kind` for no kind.
#[test]
fn each_entry_omitted_fields_take_the_calls_values() {
    let ran = fan_out(&json!({
        "kind": "checker",
        "task": "SHARED",
        "each": [{"task": "one"}, {"kind": "reader"}],
        "model": "opus",
        "effort": "high",
        "budget": "500k"
    }));
    assert!(!ran.failed, "{}", ran.told);
    let call = (
        Some("opus".to_string()),
        Some("high".to_string()),
        Some(500_000),
    );
    assert_eq!(
        ran.started
            .iter()
            .map(|started| (
                started.model.clone(),
                started.effort.clone(),
                started.budget
            ))
            .collect::<Vec<_>>(),
        [call.clone(), call]
    );
    assert_eq!(
        ran.started
            .iter()
            .map(|started| (started.definition.as_str(), started.task.as_str()))
            .collect::<Vec<_>>(),
        [("checker", "SHARED\n\none"), ("reader", "SHARED")],
        "an entry naming no task is told the shared task alone, and one naming no kind is the call's"
    );
}

/// AGENT-5. An entry that is a string is added to the shared task, as the `task` of an object
/// entry is, so an object whose only field is the same text is told the same thing. Rejects: an
/// implementation that does not add a string entry to the task, or that tells it instead of the
/// shared task, and one that gives a string entry another kind than the call's.
#[test]
fn each_entry_string_is_added_to_the_task() {
    let ran = fan_out(&json!({
        "kind": "reader", "task": "SHARED", "each": ["first", {"task": "second"}, "third"]
    }));
    assert!(!ran.failed, "{}", ran.told);
    assert_eq!(
        ran.started
            .iter()
            .map(|started| (started.definition.as_str(), started.task.as_str()))
            .collect::<Vec<_>>(),
        [
            ("reader", "SHARED\n\nfirst"),
            ("reader", "SHARED\n\nsecond"),
            ("reader", "SHARED\n\nthird"),
        ]
    );
}

/// AGENT-5. An entry naming a key an entry may not set is refused with the key and the entry's
/// position, 1-based, and no delegate starts, though an entry before it is well formed. Rejects:
/// an implementation that ignores a key it does not know, one that refuses only after starting
/// the entries before it, and a refusal that does not say which entry or which key.
#[test]
fn each_entry_with_unknown_key_is_refused_naming_it_and_starts_none() {
    assert_refused_starting_none(
        &json!({
            "kind": "reader", "task": "t",
            "each": [{"task": "a"}, {"task": "b", "colour": "red"}]
        }),
        "error: entry 2 of 'each' names 'colour', which an entry may not set; \
         an entry may set task, kind, model, effort, budget, after",
    );
    assert_refused_starting_none(
        &json!({"kind": "reader", "task": "t", "each": [{"kind": "reader", "colour": 1}, "b"]}),
        "error: entry 1 of 'each' names 'colour'",
    );
}

/// DELEGATE-78, AGENT-5. `after` names an earlier entry of the same list by its place, so a name
/// that is the entry itself, a later one, 0, outside the list or no whole number refuses the
/// whole call naming the entry, and nothing starts. No cycle can then be written.
///
/// Rejects: accepting any entry of the list, which lets two wait for each other, and one that
/// starts the earlier entries before refusing the later one.
#[test]
fn an_entry_after_anything_but_an_earlier_entry_is_refused_and_starts_none() {
    for named in [
        json!(2),
        json!(3),
        json!(0),
        json!(9),
        json!(-1),
        json!(1.5),
        json!("1"),
        json!([1]),
    ] {
        assert_refused_starting_none(
            &json!({
                "kind": "reader", "task": "t",
                "each": ["a", {"task": "b", "after": named}, "c"]
            }),
            "error: entry 2 of 'each' must give 'after' as the position in 'each', counting \
             from 1, of an earlier entry",
        );
    }
    assert_refused_starting_none(
        &json!({"kind": "reader", "task": "t", "each": [{"after": 1}, "b"]}),
        "error: entry 1 of 'each' must give 'after'",
    );
}

/// DELEGATE-78, DELEGATE-7. A waiting entry may follow a refused one, so the refused entries are
/// named by number, and an entry waiting on a refused one is counted with them.
///
/// Rejects: "the last one" beside an entry that starts later, and telling the planner an entry
/// will start when the one it waits for never did.
#[test]
fn entries_refused_beside_waiting_ones_are_named_by_number() {
    let ran = fan_out_bounded(
        &json!({
            "kind": "reader", "task": "t",
            "each": [{"task": "a"}, {"task": "b"}, {"task": "c", "after": 1}]
        }),
        false,
        Some(1),
    );
    assert_eq!(ran.started.len(), 1, "{}", ran.told);
    assert!(
        ran.told
            .contains("Entry 2 of 'each' was not started, refused:"),
        "{}",
        ran.told
    );
    assert!(!ran.told.contains("The last one"), "{}", ran.told);
    assert!(ran.told.contains("Entry 3 has not started"), "{}", ran.told);

    let ran = fan_out_bounded(
        &json!({
            "kind": "reader", "task": "t",
            "each": [{"task": "a"}, {"task": "b"}, {"task": "c", "after": 2}]
        }),
        false,
        Some(1),
    );
    assert_eq!(ran.started.len(), 1, "{}", ran.told);
    assert!(
        ran.told.contains("The other 2 were not started"),
        "{}",
        ran.told
    );
    assert!(!ran.told.contains("has not started"), "{}", ran.told);
}

/// DELEGATE-78, DELEGATE-79, DELEGATE-66. A definition with an answer shape holds no references
/// and is given no earlier report, so a call that would give it either starts no delegate.
///
/// Rejects: starting it and dropping what it was handed, and refusing the definition where it is
/// given neither.
#[test]
fn an_answer_shaped_definition_that_waits_for_an_entry_is_refused_and_starts_none() {
    let (goals, told, failed) = goals_of(&json!({
        "kind": "reader", "task": "x",
        "each": [{"task": "a"}, {"kind": "shaper", "task": "b", "after": 1}]
    }));
    assert!(failed && goals.is_empty(), "{told}");
    assert!(
        told.contains("shaper") && told.contains("entry 2 of 'each'"),
        "{told}"
    );
    let (goals, told, failed) = goals_of(&json!({
        "kind": "reader", "task": "x",
        "each": [{"task": "a"}, {"kind": "shaper", "task": "b"}]
    }));
    assert!(!failed && goals.len() == 2, "{told}");
}

/// DELEGATE-78, AGENT-11. A call with a waiting entry still says what its delegates may spend: the
/// sum for those started now, and which of them the total lowered.
///
/// Rejects: saying nothing of either because one entry has not been gated.
#[test]
fn a_call_with_a_waiting_entry_is_told_the_budgets_of_the_entries_started_now() {
    let ran = fan_out(&json!({
        "kind": "migrator", "task": "t",
        "each": [{"task": "a"}, {"task": "b", "after": 1}]
    }));
    assert!(
        ran.told
            .contains("the delegates started now may spend at most 1000000 tokens"),
        "{}",
        ran.told
    );
    let ran = fan_out(&json!({
        "kind": "migrator", "task": "t", "total_budget": "100k",
        "each": [{"task": "a"}, {"task": "b", "after": 1}]
    }));
    assert!(
        ran.told.contains("it lowered the bound of entry 1."),
        "{}",
        ran.told
    );
}

/// DELEGATE-78, AGENT-11. A waiting entry is not started by the call, holds no checkout yet, and
/// its share of `total_budget` was set aside when the call was made.
///
/// Rejects: starting it at once, making its checkout with the others, so it would not hold what
/// was written while it waited, and dividing the total over the started entries alone.
#[test]
fn a_waiting_entry_is_not_started_or_checked_out_and_keeps_its_share() {
    let ran = fan_out_in(
        &json!({
            "kind": "checker", "task": "t", "isolation": "checkout", "total_budget": "100k",
            "each": [{"task": "a"}, {"task": "b", "after": 1}]
        }),
        true,
    );
    assert!(!ran.failed, "{}", ran.told);
    let budgets: Vec<Option<u64>> = ran.started.iter().map(|one| one.budget).collect();
    assert_eq!(budgets, [Some(50_000)], "{}", ran.told);
    assert_eq!(ran.made.len(), 1, "{:?}", ran.made);
    assert!(ran.removed.is_empty(), "{:?}", ran.removed);
    assert!(
        ran.told
            .contains("Entry 2 has not started: the driver starts it when entry 1, delegate d1,"),
        "{}",
        ran.told
    );
}

/// AGENT-5. An entry naming a kind that is not offered is refused naming the entry, the kind and
/// the kinds there are, and none starts, though the entry before it names a good kind. Rejects: an
/// implementation that checks an entry's kind only when it reaches that entry's delegate, which
/// starts the first and refuses the rest, and one that falls back to the call's kind.
#[test]
fn each_entry_with_unknown_kind_is_refused_naming_it_and_starts_none() {
    assert_refused_starting_none(
        &json!({
            "kind": "reader", "task": "t",
            "each": [{"task": "a", "kind": "checker"}, {"task": "b", "kind": "nonesuch"}]
        }),
        "refused: entry 2 of 'each' names no kind of delegate called 'nonesuch'; the kinds are",
    );
    assert_refused_starting_none(
        &json!({"kind": "reader", "task": "t", "each": [{"task": "a"}, {"kind": 7}]}),
        "error: entry 2 of 'each' must give 'kind' as the name of a kind",
    );
}

/// DELEGATE-3, AGENT-5. A plain `spawn_agent` call, with no `each`, naming a kind that is not
/// offered is refused with the line that a definition written during the turn is offered from the
/// next one, though the call's kind is compared before the delegate asked about. Rejects: a
/// pre-check of the call's kind whose refusal drops that line.
#[test]
fn a_plain_call_naming_an_unknown_kind_is_told_a_new_definition_is_offered_next_turn() {
    let ran = fan_out(&json!({"kind": "nonesuch", "task": "t"}));
    assert!(ran.failed, "{}", ran.told);
    assert!(
        ran.told.contains(bravebot_core::policy::NEXT_TURN),
        "{}",
        ran.told
    );
    assert!(ran.started.is_empty(), "{:?}", ran.started);
}

/// AGENT-5. The kind of the call is what an entry without a kind of its own starts as, so a call
/// whose kind is not offered is refused before any delegate starts when an entry inherits it,
/// though the first entry names a good kind of its own. Rejects: a gate that is given only the
/// kind of the entry it gates, which starts the first delegate and refuses the second.
#[test]
fn a_call_kind_that_is_not_offered_and_is_inherited_by_an_entry_starts_none() {
    assert_refused_starting_none(
        &json!({"kind": "nonesuch", "task": "t", "each": [{"kind": "reader"}, "b"]}),
        "refused: there is no kind of delegate called 'nonesuch'; the kinds are",
    );
    assert_refused_starting_none(
        &json!({"kind": "nonesuch", "task": "t", "each": [{"kind": "reader"}, {"task": "b"}]}),
        "refused: there is no kind of delegate called 'nonesuch'; the kinds are",
    );
    // Every entry names a kind, so nothing inherits the call's, and both delegates start.
    let ran = fan_out(&json!({
        "kind": "nonesuch", "task": "t",
        "each": [{"kind": "reader"}, {"kind": "checker"}]
    }));
    assert!(!ran.failed, "{}", ran.told);
    assert_eq!(ran.started.len(), 2);
}

/// AGENT-5, AGENT-9. An entry naming a model outside the set a call may name is refused naming the
/// entry and the model, and none starts, though the entry before it names a good one. Rejects: an
/// implementation that checks an entry's model only when it reaches that entry's delegate, and one
/// that lets an entry name any model the call could not.
#[test]
fn each_entry_with_model_outside_the_set_is_refused_and_starts_none() {
    assert_refused_starting_none(
        &json!({
            "kind": "reader", "task": "t",
            "each": [{"task": "a", "model": "opus"}, {"task": "b", "model": "gpt-9"}]
        }),
        "refused: entry 2 of 'each' names no model that a call may name, 'gpt-9'; the names are",
    );
}

/// AGENT-5, DELEGATE-29. An entry's budget replaces the call's for that delegate and can only lower
/// the definition's figure, as a call's can. Rejects: an entry's figure that raises a definition's,
/// an entry that ignores its own figure for the call's, and one that lets the call's figure win
/// over the entry's.
#[test]
fn each_entry_budget_above_the_definition_only_lowers() {
    let ran = fan_out(&json!({
        "kind": "migrator", "task": "t", "budget": "400k",
        "each": [
            {"budget": "9m"},
            {"budget": "250k"},
            {"task": "no figure of its own"},
            {"kind": "reader", "budget": 300000}
        ]
    }));
    assert!(!ran.failed, "{}", ran.told);
    assert_eq!(
        ran.started
            .iter()
            .map(|started| started.budget)
            .collect::<Vec<_>>(),
        [Some(1_000_000), Some(250_000), Some(400_000), Some(300_000)],
        "above the definition's figure it is the definition's, below it the entry's, none the \
         call's, and a kind with no figure takes the entry's"
    );
}

/// DELEGATE-69. A call with no `each` whose `total_budget` lowers its delegate's bound is told so
/// without an entry. Rejects: a sentence that numbers the one delegate as an entry of an `each`
/// the call did not write, and one that says no bound was lowered.
#[test]
fn a_lowered_bound_of_a_call_without_each_names_no_entry() {
    let ran = fan_out(&json!({"kind": "migrator", "task": "t", "total_budget": "100k"}));
    assert!(!ran.failed, "{}", ran.told);
    assert!(
        ran.told.contains("It lowered the delegate's bound.") && !ran.told.contains("'each'"),
        "{}",
        ran.told
    );
}

/// AGENT-5, DELEGATE-29. An entry whose budget is not a count of tokens is refused naming the entry
/// and the field, and none starts, though the entry before it is well formed. Rejects: an
/// implementation that reads a bad figure as no budget, one that refuses it at its own delegate
/// after starting the first, and one that takes the entry's figure from the call's text.
#[test]
fn each_entry_with_bad_budget_is_refused_and_starts_none() {
    for malformed in [json!(0), json!("lots"), json!(true), json!(1.5)] {
        assert_refused_starting_none(
            &json!({
                "kind": "reader", "task": "t",
                "each": [{"task": "a", "budget": "100k"}, {"task": "b", "budget": malformed}]
            }),
            "error: entry 2 of 'each' has a bad 'budget': ",
        );
    }
}

/// AGENT-5, AGENT-9. An entry's model replaces the call's at that position only, and `inherit`
/// leaves the definition's, so the delegates before and after it keep the call's. Rejects: an
/// implementation that ignores an entry's model, one that applies it to every delegate or to the
/// wrong position, and one that sends `inherit` as a model.
#[test]
fn each_entry_model_replaces_the_calls_model_at_its_position() {
    assert_eq!(
        delegates_ran_on(&json!({
            "kind": "migrator", "task": "x", "model": "opus",
            "each": [{"task": "a"}, {"model": "sonnet"}, "c", {"model": "inherit"}]
        })),
        ran(&[
            (Some("opus"), Some("low")),
            (Some("sonnet"), Some("low")),
            (Some("opus"), Some("low")),
            (Some("haiku"), Some("low")),
        ])
    );
    let ran_on = fan_out(&json!({
        "kind": "reader", "task": "x", "each": [{"model": "haiku"}, "b"]
    }));
    assert_eq!(
        ran_on
            .started
            .iter()
            .map(|started| started.model.as_deref())
            .collect::<Vec<_>>(),
        [Some("haiku"), None],
        "a call naming no model leaves an entry that names none on the turn's"
    );
}

/// AGENT-5, AGENT-9. An entry's effort replaces the call's at that position only, and an effort
/// naming no level is refused with the entry's position and starts none. Rejects: an
/// implementation that ignores an entry's effort, one that applies it to the wrong position, and
/// one that takes an unknown level for the definition's.
#[test]
fn each_entry_effort_replaces_the_calls_effort_at_its_position() {
    assert_eq!(
        delegates_ran_on(&json!({
            "kind": "migrator", "task": "x", "effort": "xhigh",
            "each": [{"task": "a"}, {"effort": "max"}, "c", {"effort": "inherit"}]
        })),
        ran(&[
            (Some("haiku"), Some("xhigh")),
            (Some("haiku"), Some("max")),
            (Some("haiku"), Some("xhigh")),
            (Some("haiku"), Some("low")),
        ])
    );
    assert_refused_starting_none(
        &json!({
            "kind": "reader", "task": "t",
            "each": [{"effort": "high"}, {"effort": "bogus"}]
        }),
        "error: entry 2 of 'each' must give 'effort' as one of",
    );
}

/// AGENT-5. An entry cannot set a `goal` or a `stop`, which belong to the call as a whole; one that
/// does is refused with its position and none starts. Rejects: an implementation that reads them
/// from an entry, and one that drops them silently so the planner thinks they took effect.
#[test]
fn each_entry_goal_and_stop_are_refused() {
    for key in ["goal", "stop"] {
        assert_refused_starting_none(
            &json!({
                "kind": "reader", "task": "t",
                "each": [{"task": "a"}, {"task": "b", key: "until it is done"}]
            }),
            &format!("error: entry 2 of 'each' names '{key}', which an entry may not set"),
        );
    }
}

/// AGENT-5, AGENT-6, CHECKOUT-1. An entry cannot name the tools or servers its delegate keeps or
/// ask for a checkout, so it cannot widen what the call settled; one that does is refused with its
/// position and none starts. Rejects: an implementation that lets an entry name `tools`,
/// `mcp_servers`, `servers`, `isolation` or `checkout`, and one that drops the key silently.
#[test]
fn each_entry_cannot_name_tools_servers_or_checkout() {
    for key in ["tools", "mcp_servers", "servers", "isolation", "checkout"] {
        assert_refused_starting_none(
            &json!({
                "kind": "reader", "task": "t",
                "each": [{"task": "a"}, {"task": "b", key: ["x"]}]
            }),
            &format!("error: entry 2 of 'each' names '{key}', which an entry may not set"),
        );
    }
}

/// AGENT-5. One call starts at most the fan-out limit, whatever the form of the entries: eight
/// object entries start eight delegates and nine are refused, starting none. Rejects: a limit that
/// counts only string entries, one that is lifted for objects, and one that starts the first eight
/// of nine.
#[test]
fn each_still_holds_at_most_the_fan_out_limit_with_objects() {
    let objects = |count: usize| -> Value {
        let entries: Vec<Value> = (0..count)
            .map(|at| {
                let kind = ["reader", "checker"][at % 2];
                json!({"task": format!("entry {at}"), "kind": kind})
            })
            .collect();
        json!({"kind": "reader", "task": "t", "each": entries})
    };
    assert_refused_starting_none(
        &objects(MAX_FANOUT + 1),
        "error: 'each' named 9 delegates and at most 8 may be started by one call",
    );
    let eight = fan_out(&objects(MAX_FANOUT));
    assert!(!eight.failed, "{}", eight.told);
    assert_eq!(eight.started.len(), MAX_FANOUT, "{}", eight.told);
}

/// AGENT-5. The text that tells the planner what started names each kind when the entries differ,
/// in the order they started, and names that one kind when they agree. Rejects: a text that
/// names only the call's kind though entries started others, one that repeats a kind once per
/// delegate, and one that changes when the entries agree.
#[test]
fn the_result_names_each_kind_when_entries_differ() {
    let differing = fan_out(&json!({
        "kind": "reader", "task": "t",
        "each": [{"kind": "checker"}, {"kind": "reader"}, {"kind": "checker"}]
    }));
    assert!(!differing.failed, "{}", differing.told);
    assert!(
        differing
            .told
            .starts_with("3 checker and reader delegates have started: "),
        "{}",
        differing.told
    );

    let same = fan_out(&json!({
        "kind": "reader", "task": "t", "each": [{"kind": "reader"}, "b"]
    }));
    assert!(
        same.told.starts_with("2 reader delegates have started: "),
        "{}",
        same.told
    );
    let one = fan_out(&json!({"kind": "reader", "task": "t"}));
    assert!(one.told.starts_with("the reader delegate "), "{}", one.told);
}

/// AGENT-5. Three or more kinds read as a comma list with `and` before the last, as two read
/// `a and b`. Rejects: the kinds joined by `and` throughout, and a list that drops the comma or
/// the `and`.
#[test]
fn the_result_lists_three_kinds_with_commas() {
    let three = fan_out(&json!({
        "kind": "reader", "task": "t",
        "each": [{"kind": "checker"}, {"kind": "reader"}, {"kind": "migrator"}]
    }));
    assert!(!three.failed, "{}", three.told);
    assert!(
        three
            .told
            .starts_with("3 checker, reader and migrator delegates have started: "),
        "{}",
        three.told
    );
}

/// DELEGATE-33 and AGENT-5. A call whose entries name a reader and a worker, from a run that cannot
/// write, tells the planner that the worker was started without writing files and does not say the
/// reader was, since the reader never asked for it. Rejects: the intersection across delegates,
/// which leaves out what only the worker lacked, and a sentence worded for every delegate ("Each
/// was started without ...") that is false for the reader.
#[test]
fn a_reader_and_a_worker_from_a_run_that_cannot_write_say_only_the_worker_lacked_writing() {
    let ran = fan_out(&json!({
        "kind": "reader", "task": "t",
        "each": [{"kind": "reader"}, {"kind": "worker"}]
    }));
    assert!(!ran.failed, "{}", ran.told);
    assert!(
        ran.told
            .contains("The worker delegate was started without writing files"),
        "the worker was not said to lack writing: {}",
        ran.told
    );
    let reader = ran
        .told
        .split(". ")
        .find(|said| said.starts_with("The reader delegate was started without"))
        .map_or("", |said| said);
    assert!(
        !reader.contains("writing files"),
        "the reader was said to lack writing: {}",
        ran.told
    );
    assert!(
        !ran.told.contains("Each was started without"),
        "one sentence was worded for every delegate: {}",
        ran.told
    );
}

/// DELEGATE-33. Kinds that lacked the same capabilities are said once for the call, and
/// kinds that lacked different ones are named one sentence each, in the order they started, with a
/// kind that lacked nothing left out. Rejects: a sentence per kind where the sets agree, a kind
/// that lacked nothing named, and a count of delegates taken from the wrong kind.
#[test]
fn the_start_message_names_each_kind_only_where_what_they_lacked_differs() {
    use bravebot_core::capability::Capability;

    let lacked = |definition: &str, delegates, without: &[Capability]| StartedWithout {
        definition: definition.to_string(),
        delegates,
        without: without.to_vec(),
    };

    assert_eq!(started_without_sentences(&[]), None);
    assert_eq!(
        started_without_sentences(&[lacked("reader", 2, &[]), lacked("checker", 1, &[])]),
        None
    );
    assert_eq!(
        started_without_sentences(&[
            lacked("worker", 1, &[Capability::FileWrite]),
            lacked("migrator", 1, &[Capability::FileWrite]),
        ])
        .as_deref(),
        Some(
            "Each was started without writing files, because the run that started it does \
             not hold it."
        ),
        "the same set for two kinds is said once for the call"
    );
    assert_eq!(
        started_without_sentences(&[lacked("worker", 1, &[Capability::FileWrite])]).as_deref(),
        Some(
            "It was started without writing files, because the run that started it does \
             not hold it."
        ),
        "one kind is said with the sentence for a single delegate"
    );
    assert_eq!(
        started_without_sentences(&[
            lacked("reader", 1, &[]),
            lacked("worker", 2, &[Capability::FileWrite]),
            lacked(
                "checker",
                1,
                &[Capability::FileWrite, Capability::ShellExec]
            ),
        ])
        .as_deref(),
        Some(
            "The worker delegates were started without writing files, because the run that \
             started them does not hold it. The checker delegate was started without writing \
             files, running programs, because the run that started it does not hold them."
        )
    );
}

/// AGENT-5, CHECKOUT-1. Every entry is read, the checkout rule included, before the first delegate
/// starts: a reader named by entry 2 under `isolation` is refused naming the entry, and the checker
/// of entry 1 is neither started nor shown. Rejects: an implementation that starts the entries
/// before the refused one and then reports the rest as not started.
#[test]
fn a_reader_entry_refused_for_isolation_starts_no_delegate() {
    for isolation in ["checkout", "checkout_with_changes"] {
        assert_refused_starting_none(
            &json!({
                "kind": "checker", "task": "t", "isolation": isolation,
                "each": [{"kind": "checker"}, {"kind": "reader"}]
            }),
            "refused: a reader writes nothing, so a checkout separates it from nobody",
        );
    }
    let told = fan_out(&json!({
        "kind": "checker", "task": "t", "isolation": "checkout",
        "each": [{"kind": "checker"}, {"kind": "reader"}]
    }))
    .told;
    assert!(told.ends_with("this is entry 2 of 'each'"), "{told}");
}

/// AGENT-5, CHECKOUT-1. An entry that takes the call's kind, as a string does, is refused for the
/// checkout rule naming its position, as an entry that names its own kind is, and no delegate
/// starts. Rejects: a refusal that names the entry only where the entry names a kind.
#[test]
fn an_entry_taking_the_calls_kind_refused_for_isolation_is_named() {
    for each in [
        json!([{"kind": "checker"}, "b"]),
        json!([{"kind": "checker"}, {"task": "b"}]),
    ] {
        let arguments =
            json!({"kind": "reader", "task": "t", "isolation": "checkout", "each": each});
        let ran = fan_out(&arguments);
        assert!(ran.failed, "{arguments}: {}", ran.told);
        assert!(
            ran.told.starts_with("refused: a reader writes nothing"),
            "{arguments}: {}",
            ran.told
        );
        assert!(
            ran.told.ends_with("this is entry 2 of 'each'"),
            "{arguments}: {}",
            ran.told
        );
        assert!(ran.started.is_empty(), "{arguments}: {:?}", ran.started);
        assert_eq!(ran.shown, 0, "{arguments}: a delegate was shown");
    }
}

/// AGENT-5. An entry that is neither a string nor an object is refused with its position, and none
/// starts, though the entry before it is well formed. Rejects: an implementation that reads a
/// number, a boolean, `null` or an array as an entry with no fields and starts a delegate for it.
#[test]
fn each_entry_of_another_type_is_refused_naming_it_and_starts_none() {
    for entry in [json!(7), json!(true), json!(null), json!(["a"]), json!(1.5)] {
        assert_refused_starting_none(
            &json!({"kind": "reader", "task": "t", "each": ["a", entry]}),
            "error: entry 2 of 'each' must be a string saying what that one delegate is \
             additionally told, or an object with",
        );
    }
}

/// AGENT-5. An entry whose `task` is not a string is refused with its position, and none starts,
/// though the entry before it is well formed. Rejects: an implementation that reads a `task` it
/// cannot take as no task and starts the delegate on the shared one.
#[test]
fn each_entry_with_a_task_that_is_not_text_is_refused_and_starts_none() {
    for task in [json!(7), json!(true), json!(["a"]), json!({"a": 1})] {
        assert_refused_starting_none(
            &json!({
                "kind": "reader", "task": "t",
                "each": [{"task": "a"}, {"task": task}]
            }),
            "error: entry 2 of 'each' must give 'task' as a string",
        );
    }
}

/// AGENT-5, AGENT-9. An entry whose `model` is not the name of a model (a number, an empty string,
/// a blank one, a list) is refused with its position, and none starts, though the entry before it
/// names a good one. Rejects: an implementation that reads such a value as no model and starts the
/// delegate on the call's.
#[test]
fn each_entry_with_a_model_that_is_not_a_name_is_refused_and_starts_none() {
    for model in [
        json!(7),
        json!(""),
        json!("  "),
        json!(["opus"]),
        json!(true),
    ] {
        assert_refused_starting_none(
            &json!({
                "kind": "reader", "task": "t",
                "each": [{"task": "a", "model": "opus"}, {"task": "b", "model": model}]
            }),
            "error: entry 2 of 'each' must give 'model' as the name of a model",
        );
    }
}

/// CHECKOUT-1, AGENT-5. A call whose entries name a definition that asks for a checkout beside a
/// reader, with no `isolation` of the call's, gives only the first a checkout. The result names
/// the delegate that works in one and the one that works in the working directory, and does not
/// say that each works in a checkout of its own. Rejects: a result that speaks of every delegate
/// of the call as isolated when only some are.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_call_where_only_some_delegates_have_a_checkout_names_which() {
    let ran = fan_out_in(
        &json!({
            "kind": "reader", "task": "t",
            "each": [{"kind": "builder"}, {"kind": "reader"}]
        }),
        true,
    );
    assert!(!ran.failed, "{}", ran.told);
    assert_eq!(ran.started.len(), 2, "{}", ran.told);
    let told = ran.told;
    assert!(!told.contains("Each works in a checkout"), "{told}");
    assert!(!told.contains("None keeps memory"), "{told}");
    let builder = told
        .find("the builder delegate ")
        .expect("the builder is named");
    let in_one = told
        .find(" works in a checkout of commit ")
        .expect("its checkout");
    let reader = told
        .get(in_one..)
        .and_then(|rest| rest.find("the reader delegate "))
        .map(|at| at + in_one)
        .expect("the reader is named after it");
    let working = told
        .find(" works in your working directory")
        .expect("where it works");
    assert!(
        in_one > builder && reader > in_one && working > reader,
        "the builder is the one in a checkout and the reader the one in the working directory: {told}"
    );
}

/// CHECKOUT-1, AGENT-5. Where several delegates have a checkout beside one that works in the
/// working directory, the result says the several "work" in a checkout and "are" not the working
/// directory, and the one "works" in the working directory. Rejects: a result that uses the
/// singular for the checkout delegates because one of the others is single.
#[test]
fn a_call_where_several_delegates_have_a_checkout_says_so_in_the_plural() {
    let ran = fan_out_in(
        &json!({
            "kind": "reader", "task": "t",
            "each": [{"kind": "builder"}, {"kind": "builder"}, {"kind": "reader"}]
        }),
        true,
    );
    assert!(!ran.failed, "{}", ran.told);
    assert_eq!(ran.started.len(), 3, "{}", ran.told);
    let told = ran.told;
    assert!(told.contains(" work in a checkout of commit "), "{told}");
    assert!(told.contains(" are not your working directory"), "{told}");
    assert!(told.contains(" works in your working directory"), "{told}");
    assert!(!told.contains(" works in a checkout of commit "), "{told}");
}

/// CHECKOUT-2, CHECKOUT-4, AGENT-5. A reader beside a definition that asks for a checkout, in a
/// directory that is not a repository, starts neither: the checkout the second entry needs is made
/// before the first delegate starts, so its refusal leaves the reader unstarted and unshown.
/// Rejects: an implementation that starts the entries before the one whose checkout cannot be made.
#[test]
fn a_checkout_that_cannot_be_made_for_a_later_entry_starts_no_delegate() {
    let arguments = json!({
        "kind": "reader", "task": "t",
        "each": [{"kind": "reader"}, {"kind": "builder"}]
    });
    let ran = fan_out_in(&arguments, false);
    assert!(ran.failed, "{}", ran.told);
    assert!(
        ran.told
            .contains("The builder definition asks for a checkout of its own."),
        "{}",
        ran.told
    );
    assert!(
        ran.told.contains("This is entry 2 of 'each'."),
        "{}",
        ran.told
    );
    assert!(
        ran.started.is_empty(),
        "a delegate was started: {:?}",
        ran.started
    );
    assert_eq!(ran.shown, 0, "a delegate was shown");
}

/// AGENT-5. An entry cannot set a `temperature`, which belongs to the call; one that does is
/// refused with its position and none starts. Rejects: an implementation that reads it from an
/// entry, and one that drops it silently.
#[test]
fn each_entry_temperature_is_refused() {
    assert_refused_starting_none(
        &json!({
            "kind": "reader", "task": "t",
            "each": [{"task": "a"}, {"task": "b", "temperature": 0.5}]
        }),
        "error: entry 2 of 'each' names 'temperature', which an entry may not set",
    );
}

/// AGENT-5, AGENT-9. The `effort` an entry may name is the same enum the call's takes, so the
/// planner is not told any string will do. Rejects: an entry schema with a plain string.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn each_entry_effort_schema_matches_the_calls() {
    let tools = for_planner(
        Scheduling::ArrangingALook,
        crate::watch::Arming::Unavailable,
        &bravebot_core::delegate::Definitions::default(),
        Deadlines::BUILT_IN,
        Running::Offered,
    );
    let spawn = tools
        .iter()
        .find(|tool| tool.function.name == "spawn_agent")
        .expect("a planner is offered a way to delegate");
    let properties = &spawn.function.parameters["properties"];
    let entry = &properties["each"]["items"]["anyOf"][1]["properties"];
    assert_eq!(
        entry["effort"]["enum"],
        properties["effort"]["anyOf"][0]["enum"]
    );
    assert_eq!(entry["effort"]["type"], "string");
    assert_eq!(entry["budget"]["type"], properties["budget"]["type"]);
}

/// AGENT-5. The kinds an entry may name in the schema are the kinds this turn offers, as the call's
/// own `kind` is, and an entry may be text or an object setting only the fields an entry may set.
/// Rejects: an entry enum written out by hand that drifts from the offered kinds, an entry schema
/// that offers a field the parser refuses, and one that offers no object form.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn each_entry_kind_enum_follows_the_offered_kinds() {
    use bravebot_core::delegate::{Definition, Definitions, Kind};

    let mut delegates = Definitions::default();
    delegates.insert(Definition::from_file(
        "rule-reviewer",
        "Checks a diff against the rule.",
        Kind::Reader,
        None,
        "",
        ".bravebot/agents/rule-reviewer.md",
    ));
    for (with, kinds) in [
        (
            Definitions::default(),
            json!(["reader", "checker", "worker"]),
        ),
        (
            delegates,
            json!(["reader", "checker", "worker", "rule-reviewer"]),
        ),
    ] {
        let tools = for_planner(
            Scheduling::ArrangingALook,
            crate::watch::Arming::Unavailable,
            &with,
            Deadlines::BUILT_IN,
            Running::Offered,
        );
        let spawn = tools
            .iter()
            .find(|tool| tool.function.name == "spawn_agent")
            .expect("a planner is offered a way to delegate");
        let properties = &spawn.function.parameters["properties"];
        let entry = &properties["each"]["items"]["anyOf"][1];
        assert_eq!(properties["each"]["items"]["anyOf"][0]["type"], "string");
        assert_eq!(entry["type"], "object");
        assert_eq!(entry["additionalProperties"], json!(false));
        assert_eq!(entry["properties"]["kind"]["enum"], kinds);
        assert_eq!(
            entry["properties"]["kind"]["enum"], properties["kind"]["enum"],
            "an entry may name a kind the call may not, or the reverse"
        );
        let mut offered: Vec<&str> = entry["properties"]
            .as_object()
            .expect("fields")
            .keys()
            .map(String::as_str)
            .collect();
        offered.sort_unstable();
        let mut parsed = ENTRY_FIELDS.to_vec();
        parsed.sort_unstable();
        assert_eq!(
            offered, parsed,
            "the schema and the parser name other fields"
        );
    }
}

/// AGENT-5, CHECKOUT-15, DELEGATE-7. Every checkout needed by an entry that starts with an `each`
/// call is made before any delegate starts, so where the turn may run one delegate at a time the
/// second entry's checkout is
/// made, its delegate is refused at the ceiling, and its checkout is removed, while the first's
/// stays for the delegate working in it. Rejects: a call that keeps the checkout of a delegate that
/// did not start, which the trail shows as made and never removed.
#[test]
fn a_checkout_made_for_an_entry_whose_delegate_did_not_start_is_removed() {
    let ran = fan_out_bounded(
        &json!({"kind": "builder", "task": "t", "each": ["a", "b"]}),
        true,
        Some(1),
    );
    assert_eq!(ran.started.len(), 1, "{}", ran.told);
    assert_eq!(
        ran.made.len(),
        2,
        "both checkouts are made first: {}",
        ran.told
    );
    assert_eq!(
        ran.removed,
        vec![ran.made[1].clone()],
        "the second entry's checkout is removed and the first's kept: {}",
        ran.told
    );
}
