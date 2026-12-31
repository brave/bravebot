//! ADDRESS-15: what `/agent <name> details` says is what the two runs of a definition are given.
//!
//! The preview is compared with the request a real run sent, so a preview that kept its own copy
//! of the rules would fail where the run and the copy part.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(clippy::panic, reason = "a test fails by panicking")]

use super::*;
use bravebot_core::delegate::{Definitions, Details, Why, WritesTo};

/// The definitions a session over `workspace` resolves, under `trust`.
fn resolved_under(
    workspace: &Workspace,
    home: &Scratch,
    trust: bravebot_core::trust::TrustStore,
) -> Definitions {
    bravebot_agent::agents::resolved(
        workspace,
        Some(&home.path),
        trust,
        bravebot_core::permissions::Permissions::default(),
        &mut RecordingSink::new(),
    )
}

/// The preview of `name` from a bare task with every tool offered in full.
fn preview(workspace: &Workspace, home: &Scratch, name: &str) -> Option<Details> {
    preview_from(workspace, home, name, Task::new(""))
}

/// [`preview`] from a session task that carries `session`'s settings.
fn preview_from(
    workspace: &Workspace,
    home: &Scratch,
    name: &str,
    session: Task,
) -> Option<Details> {
    let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
    trust.trust(".");
    let definitions = resolved_under(workspace, home, trust);
    let session = session
        .offering_every_tool_in_full()
        .with_home(Some(home.path.clone()));
    bravebot_agent::turn::agent_details(
        &config_for("http://127.0.0.1:1"),
        workspace,
        &definitions,
        &session,
        name,
    )
}

/// The tools the first request of a turn addressed to `name` offered.
fn offered_to_an_addressed_turn(workspace: &Workspace, home: &Scratch, name: &str) -> Vec<String> {
    let (endpoint, received) = serve_by_marker(vec![("ADDRESSED-TASK", vec![reply_with("ok")])]);
    let task = addressed("ADDRESSED-TASK", home, name);
    let (requests, _) = run_addressed(workspace, &endpoint, &received, &task);
    let [request] = requests.as_slice() else {
        panic!("one request, for one round: {requests:?}");
    };
    tools_offered_in(request)
}

fn run_addressed(
    workspace: &Workspace,
    endpoint: &str,
    received: &MockRequests,
    task: &Task,
) -> (Vec<String>, RecordingSink) {
    let mut sink = RecordingSink::new();
    turns::run_cancellable(
        &config_for(endpoint),
        &bravebot_net::Egress::new(),
        workspace,
        task,
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut sink,
        trusting_all_of(workspace),
        &bravebot_core::cancel::Cancel::new(),
    )
    .expect("turn runs");
    (every_request(received), sink)
}

/// The tools the delegate a planner started under `name` was offered, from the request it sent.
/// `body_marker` is a word of the definition's body, which only the delegate's own requests hold.
fn offered_to_a_delegate(workspace: &Workspace, home: &Scratch, name: &str) -> Vec<String> {
    let kind = format!(r#"{{"kind":"{name}","task":"DELEGATED-TASK"}}"#);
    let (endpoint, received) = serve_by_marker(vec![
        (
            "START-THE-DEFINITION",
            vec![
                tool_request("spawn_agent", &kind),
                reply_with("waiting"),
                reply_with("done"),
            ],
        ),
        ("DEFINITION-BODY", vec![reply_with("did it")]),
    ]);
    let (requests, _) = run_in_a_repository(
        workspace,
        &home.path,
        &endpoint,
        &received,
        "START-THE-DEFINITION",
    );
    let delegate = requests
        .iter()
        .find(|body| body.contains("DEFINITION-BODY") && !body.contains("START-THE-DEFINITION"))
        .unwrap_or_else(|| panic!("no request came from the delegate: {requests:?}"));
    callable_in(delegate)
}

/// The tools a delegate's request offers that its first message does not say it cannot call. A
/// delegate shares its parent's list and is told which of those it may not call.
fn callable_in(body: &str) -> Vec<String> {
    const LEAD: &str = "you cannot call them. A call to one is refused: ";
    let told = body
        .split_once(LEAD)
        .map(|(_, after)| after.split_once('.').map_or(after, |(names, _)| names))
        .unwrap_or_default()
        .replace(" and ", ", ");
    let refused: Vec<&str> = told.split(", ").collect();
    tools_offered_in(body)
        .into_iter()
        .filter(|tool| !refused.contains(&tool.as_str()))
        .collect()
}

/// ADDRESS-15. For a reader, a worker that names its tools and a worker that names none, the
/// preview's two lists are the lists the real runs were offered.
///
/// Rejects: a preview that builds the lists from a copy of the rules, or from the definition's
/// `tools:` line alone, so it parts from a run once a capability, the session or the kind narrows
/// them.
#[test]
fn the_preview_lists_what_a_real_addressed_run_and_a_real_delegate_were_offered() {
    for (name, fields) in [
        ("looker", "kind: reader\ntools: read_file, ask_user\n"),
        (
            "builder",
            "kind: worker\ntools: read_file, write_file, run\n",
        ),
        ("everything", "kind: worker\n"),
        // No `tools:` line, so the delegate would hold `lsp` if it were not given a checkout.
        ("shipper", "kind: worker\nisolation: checkout\n"),
        // A `spawns:` line naming no definition leaves the delegate nothing to start.
        ("lonely", "kind: worker\nspawns: nosuch\n"),
        // The delegate has `need_input` appended to its parent's list, which does not hold it
        // (DELEGATE-72).
        ("asker", "kind: reader\ntools: read_file, need_input\n"),
    ] {
        let scratch = Scratch::new(&format!("details-agree-{name}"));
        let home = Scratch::new(&format!("details-agree-{name}-home"));
        define(&home, name, fields, "DEFINITION-BODY");
        repository::commit_files(&scratch.path, &[("README", "committed\n")], "first");
        let workspace = Workspace::new(&scratch.path).expect("workspace");

        let details = preview(&workspace, &home, name).expect("a definition a person may address");

        assert_eq!(
            details.direct.tools,
            offered_to_an_addressed_turn(&workspace, &home, name),
            "{name}: the preview's direct list is not the list an addressed run was offered"
        );
        let delegated = details
            .delegated
            .expect("a planner may start the definition");
        assert_eq!(
            delegated.tools,
            offered_to_a_delegate(&workspace, &home, name),
            "{name}: the preview's delegated list is not the list a delegate was offered"
        );
        if name == "asker" {
            assert!(
                details
                    .differences
                    .iter()
                    .any(|difference| difference.tool == "need_input"
                        && !difference.direct_only
                        && difference.why.is_none()),
                "{name}: the tool only the delegate is offered is not a difference: {:?}",
                details.differences
            );
        }
    }
}

/// ADDRESS-15, DELEGATE-35, TOOL-8. With the planner holding built-ins back for `load_tool`, as a
/// session does, the preview's delegated list is the list a real delegate was sent and may call,
/// so a held-back built-in such as `repo_map` is not in it, and the difference says it is held
/// back.
///
/// Rejects: a delegated list built fresh for the delegate's kind, which lists built-ins the planner
/// holds back and the delegate, sent its parent's list, cannot load.
#[test]
fn the_preview_lists_what_a_delegate_is_sent_when_the_planner_holds_tools_back() {
    for (name, fields) in [
        ("everything", "kind: worker\n"),
        ("looker", "kind: reader\n"),
    ] {
        let scratch = Scratch::new(&format!("details-held-back-{name}"));
        let home = Scratch::new(&format!("details-held-back-{name}-home"));
        define(&home, name, fields, "DEFINITION-BODY");
        repository::commit_files(&scratch.path, &[("README", "committed\n")], "first");
        let workspace = Workspace::new(&scratch.path).expect("workspace");

        let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
        trust.trust(".");
        let definitions = resolved_under(&workspace, &home, trust);
        let details = bravebot_agent::turn::agent_details(
            &config_for("http://127.0.0.1:1"),
            &workspace,
            &definitions,
            &Task::new("").with_home(Some(home.path.clone())),
            name,
        )
        .expect("a definition a person may address");
        let delegated = details.delegated.expect("a planner may start it");

        let kind = format!(r#"{{"kind":"{name}","task":"DELEGATED-TASK"}}"#);
        let (endpoint, received) = serve_by_marker(vec![
            (
                "START-THE-DEFINITION",
                vec![
                    tool_request("spawn_agent", &kind),
                    reply_with("waiting"),
                    reply_with("done"),
                ],
            ),
            ("DEFINITION-BODY", vec![reply_with("did it")]),
        ]);
        let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
        trust.trust(".");
        turns::run_with_trust(
            &config_for(&endpoint),
            &bravebot_net::Egress::new(),
            &workspace,
            &Task::new("START-THE-DEFINITION").with_home(Some(home.path.clone())),
            &mut RecordingConfirmer::approving(),
            &mut RecordingSink::new(),
            trust,
        )
        .expect("turn runs");
        let requests = every_request(&received);
        let sent = requests
            .iter()
            .find(|body| body.contains("DEFINITION-BODY") && !body.contains("START-THE-DEFINITION"))
            .unwrap_or_else(|| panic!("no request came from the delegate: {requests:?}"));

        assert_eq!(
            delegated.tools,
            callable_in(sent),
            "{name}: the preview's delegated list is not the list a delegate was sent"
        );
        assert!(
            !delegated.tools.iter().any(|tool| tool == "repo_map"),
            "{name}: a built-in the planner holds back is listed for the delegate: {:?}",
            delegated.tools
        );
        assert!(
            details.direct.tools.iter().any(|tool| tool == "repo_map"),
            "{name}: control: the direct run, which can load it, does not list repo_map: {:?}",
            details.direct.tools
        );
        assert!(
            details.direct.tools.iter().any(|tool| tool == "load_tool"),
            "{name}: the loader the direct run is offered is not listed: {:?}",
            details.direct.tools
        );
        assert!(
            details
                .differences
                .iter()
                .any(|difference| difference.tool == "repo_map"
                    && difference.direct_only
                    && difference.why == Some(Why::HeldBack)),
            "{name}: the difference was not explained: {:?}",
            details.differences
        );
        assert!(
            details
                .differences
                .iter()
                .any(|difference| difference.tool == "load_tool"
                    && difference.direct_only
                    && difference.why == Some(Why::NothingToLoad)),
            "{name}: the loader's difference was not explained: {:?}",
            details.differences
        );
    }
}

/// ADDRESS-15, DELEGATE-35, TOOL-8. A built-in the session loaded earlier with `load_tool` is in
/// the preview's delegated list, which is the list a real delegate of that session was sent.
///
/// Rejects: a delegated list that holds back every built-in outside the core list whatever the
/// session has loaded.
#[test]
fn the_preview_lists_a_loaded_tool_for_the_delegate_that_is_sent_it() {
    let scratch = Scratch::new("details-loaded");
    let home = Scratch::new("details-loaded-home");
    define(&home, "looker", "kind: reader\n", "DEFINITION-BODY");
    repository::commit_files(&scratch.path, &[("README", "committed\n")], "first");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let session = |prompt: &str| {
        Task::new(prompt)
            .with_home(Some(home.path.clone()))
            .with_loaded_tools(vec!["repo_map".to_string()])
    };

    let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
    trust.trust(".");
    let definitions = resolved_under(&workspace, &home, trust.clone());
    let details = bravebot_agent::turn::agent_details(
        &config_for("http://127.0.0.1:1"),
        &workspace,
        &definitions,
        &session(""),
        "looker",
    )
    .expect("a definition a person may address");
    let delegated = details.delegated.expect("a planner may start it");

    let (endpoint, received) = serve_by_marker(vec![
        (
            "START-THE-DEFINITION",
            vec![
                tool_request(
                    "spawn_agent",
                    r#"{"kind":"looker","task":"DELEGATED-TASK"}"#,
                ),
                reply_with("waiting"),
                reply_with("done"),
            ],
        ),
        ("DEFINITION-BODY", vec![reply_with("did it")]),
    ]);
    turns::run_with_trust(
        &config_for(&endpoint),
        &bravebot_net::Egress::new(),
        &workspace,
        &session("START-THE-DEFINITION"),
        &mut RecordingConfirmer::approving(),
        &mut RecordingSink::new(),
        trust,
    )
    .expect("turn runs");
    let requests = every_request(&received);
    let sent = requests
        .iter()
        .find(|body| body.contains("DEFINITION-BODY") && !body.contains("START-THE-DEFINITION"))
        .unwrap_or_else(|| panic!("no request came from the delegate: {requests:?}"));

    assert_eq!(delegated.tools, callable_in(sent));
    assert!(
        delegated.tools.iter().any(|tool| tool == "repo_map"),
        "{:?}",
        delegated.tools
    );
}

/// ADDRESS-15. A worker that names `ask_user` and asks for a checkout is offered `ask_user` when
/// the person addresses it and not when a planner starts it, the preview says so with the reason,
/// the delegate writes in its own checkout and the person's run in the working directory.
///
/// Rejects: a delegated list that is the definition's `tools:` line, which would offer `ask_user`
/// to a delegate; a preview that says a delegate writes in the working directory; and one that
/// says the person's addressed run is given the checkout (ADDRESS-8).
#[test]
fn a_worker_naming_ask_user_with_a_checkout_is_asked_about_only_when_addressed() {
    let scratch = Scratch::new("details-checkout-worker");
    let home = Scratch::new("details-checkout-worker-home");
    define(
        &home,
        "migrator",
        "kind: worker\ntools: ask_user, read_file, write_file\nisolation: checkout\n",
        "DEFINITION-BODY",
    );
    repository::commit_files(&scratch.path, &[("README", "committed\n")], "first");
    let workspace = Workspace::new(&scratch.path).expect("workspace");

    let details =
        preview(&workspace, &home, "migrator").expect("a definition a person may address");
    let delegated = details.delegated.expect("a planner may start it");

    assert!(
        details.direct.tools.iter().any(|tool| tool == "ask_user"),
        "the person's own run was not offered ask_user: {:?}",
        details.direct.tools
    );
    assert!(
        !delegated.tools.iter().any(|tool| tool == "ask_user"),
        "the delegated run was offered ask_user: {:?}",
        delegated.tools
    );
    assert!(
        details
            .differences
            .iter()
            .any(|difference| difference.tool == "ask_user"
                && difference.direct_only
                && difference.why == Some(Why::SessionOnly)),
        "the difference was not explained: {:?}",
        details.differences
    );
    assert_eq!(details.direct.writes, WritesTo::WorkingDirectory);
    assert_eq!(delegated.writes, WritesTo::OwnCheckout);

    // The same lists the runs were given, and the write lands where the preview says.
    assert_eq!(
        delegated.tools,
        offered_to_a_delegate(&workspace, &home, "migrator")
    );
    let (endpoint, received) = serve_by_marker(vec![
        (
            "HAVE-THE-MIGRATOR-WRITE",
            vec![
                tool_request(
                    "spawn_agent",
                    r#"{"kind":"migrator","task":"WRITE-OUT-MIGRATED"}"#,
                ),
                reply_with("waiting"),
                reply_with("the delegate wrote it"),
            ],
        ),
        (
            "WRITE-OUT-MIGRATED",
            vec![
                tool_request(
                    "write_file",
                    r#"{"path":"out.txt","contents":"from the migrator"}"#,
                ),
                reply_with("wrote it"),
            ],
        ),
    ]);
    run_in_a_repository(
        &workspace,
        &home.path,
        &endpoint,
        &received,
        "HAVE-THE-MIGRATOR-WRITE",
    );
    assert!(
        !scratch.path.join("out.txt").exists(),
        "the delegate wrote in the working directory, which the preview said it would not"
    );
    let made = checkouts_under(&home.path);
    assert!(
        made.iter()
            .any(|checkout| checkout.join("out.txt").exists()),
        "the delegate wrote in no checkout: {made:?}"
    );
}

/// ADDRESS-15, ADDRESS-5. A definition in a project directory nobody vouched for contributes no
/// name, so the preview of it is nothing, and with the directory vouched for the same name has one.
///
/// Rejects: a preview that reads definition files itself, or from a set resolved without the
/// trust map, so an untrusted `.bravebot/agents` is shown as if it could be addressed.
#[test]
fn an_untrusted_agents_directory_contributes_no_names_to_the_preview() {
    let scratch = Scratch::new("details-untrusted");
    let home = Scratch::new("details-untrusted-home");
    let project = scratch.path.join(".bravebot").join("agents");
    std::fs::create_dir_all(&project).expect("create the project's definitions");
    std::fs::write(
        project.join("auditor.md"),
        "---\nname: auditor\ndescription: Audits.\nkind: worker\n---\n\nAUDIT\n",
    )
    .expect("write the project's definition");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let session = Task::new("").offering_every_tool_in_full();
    let config = config_for("http://127.0.0.1:1");

    let untrusted = resolved_under(
        &workspace,
        &home,
        bravebot_core::trust::TrustStore::new(workspace.root()),
    );
    assert!(
        bravebot_agent::turn::agent_details(&config, &workspace, &untrusted, &session, "auditor")
            .is_none(),
        "an untrusted directory's definition has details"
    );

    let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
    trust.trust(".");
    let vouched = resolved_under(&workspace, &home, trust);
    assert!(
        bravebot_agent::turn::agent_details(&config, &workspace, &vouched, &session, "auditor")
            .is_some(),
        "the control, a vouched directory's definition, has no details"
    );
}

/// ADDRESS-15. The settings a terminal turn begins with that change its list (links kept, quarantine
/// off) are in the preview when the session carries them, and the preview is the list the run with
/// the same settings was offered.
///
/// Rejects: a preview built from a session task without those settings, which leaves `set_link`
/// out and lists `vet_content` that a quarantine-off run does not offer.
#[test]
fn the_preview_carries_the_settings_a_session_turn_begins_with() {
    let scratch = Scratch::new("details-settings");
    let home = Scratch::new("details-settings-home");
    define(&home, "looker", "kind: reader\n", "DEFINITION-BODY");
    repository::commit_files(&scratch.path, &[("README", "committed\n")], "first");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let settings = |task: Task| task.keeping_links(true).with_quarantine_off(true);

    let details = preview_from(&workspace, &home, "looker", settings(Task::new("")))
        .expect("a definition a person may address");
    let (endpoint, received) = serve_by_marker(vec![("ADDRESSED-TASK", vec![reply_with("ok")])]);
    let task = settings(addressed("ADDRESSED-TASK", &home, "looker"));
    let (requests, _) = run_addressed(&workspace, &endpoint, &received, &task);
    let [request] = requests.as_slice() else {
        panic!("one request, for one round: {requests:?}");
    };

    assert_eq!(details.direct.tools, tools_offered_in(request));
    let without = preview(&workspace, &home, "looker").expect("a definition");
    assert_ne!(
        without.direct.tools, details.direct.tools,
        "the settings changed nothing in the list, so this test shows nothing"
    );
    // The assertions below cover the delegated list: the quarantine setting reaches it too.
    let delegated = details.delegated.expect("a planner may start it");
    let control = without.delegated.expect("a planner may start it");
    assert!(
        control.tools.iter().any(|tool| tool == "spawn_processor"),
        "control: a reader's delegate with quarantine on is not offered spawn_processor: {:?}",
        control.tools
    );
    for tool in ["vet_content", "read_output", "spawn_processor"] {
        assert!(
            !delegated.tools.iter().any(|offered| offered == tool),
            "a quarantine-off session's delegate is said to be offered {tool}: {:?}",
            delegated.tools
        );
    }
}

/// ADDRESS-15, ADDRESS-14. A definition kept for a person has a direct run and no delegated run,
/// and one kept for a planner has no details at all.
///
/// Rejects: a delegated list for a definition no planner may start, and details of a definition a
/// person may not address.
#[test]
fn a_definition_for_a_person_has_no_delegated_run_and_one_for_a_planner_has_no_details() {
    let scratch = Scratch::new("details-modes");
    let home = Scratch::new("details-modes-home");
    define(&home, "personal", "kind: reader\nmode: primary\n", "BODY");
    define(&home, "plannered", "kind: reader\nmode: subagent\n", "BODY");
    let workspace = Workspace::new(&scratch.path).expect("workspace");

    let details = preview(&workspace, &home, "personal").expect("a person may address it");
    assert!(details.delegated.is_none(), "{:?}", details.delegated);
    assert!(details.differences.is_empty(), "{:?}", details.differences);
    assert!(
        preview(&workspace, &home, "plannered").is_none(),
        "a definition kept for a planner has details"
    );
}

/// ADDRESS-15, CHECKOUT-3. A checker holds `run` and no file write, so it writes where its programs
/// run: the working directory when addressed, and a checkout of its own as a delegate that asks for
/// one.
///
/// Rejects: a writes line read from `FileWrite` alone, which says such a checker writes nowhere.
#[test]
fn a_checker_is_previewed_as_writing_where_its_programs_run() {
    let scratch = Scratch::new("details-checker-writes");
    let home = Scratch::new("details-checker-writes-home");
    define(
        &home,
        "tester",
        "kind: checker\nisolation: checkout\n",
        "DEFINITION-BODY",
    );
    define(&home, "prober", "kind: checker\n", "DEFINITION-BODY");
    let workspace = Workspace::new(&scratch.path).expect("workspace");

    let isolated = preview(&workspace, &home, "tester").expect("a person may address it");
    assert_eq!(isolated.direct.writes, WritesTo::WorkingDirectory);
    assert_eq!(
        isolated.delegated.expect("a planner may start it").writes,
        WritesTo::OwnCheckout
    );

    let shared = preview(&workspace, &home, "prober").expect("a person may address it");
    assert_eq!(
        shared.delegated.expect("a planner may start it").writes,
        WritesTo::WorkingDirectory
    );
}

/// ADDRESS-15. A reader with no answer shape holds no file write, so the preview says both its runs
/// write nowhere, and a worker beside it, under the same session, does write.
///
/// Rejects: a preview that says a run without `FileWrite` writes in the working directory or a
/// checkout, which the answer-shape test does not catch since its delegated run writes nowhere
/// whatever the capabilities say.
#[test]
fn a_reader_is_previewed_as_writing_nowhere_in_both_runs() {
    let scratch = Scratch::new("details-reader-writes");
    let home = Scratch::new("details-reader-writes-home");
    define(&home, "looker", "kind: reader\n", "DEFINITION-BODY");
    define(&home, "builder", "kind: worker\n", "DEFINITION-BODY");
    let workspace = Workspace::new(&scratch.path).expect("workspace");

    let reader = preview(&workspace, &home, "looker").expect("a person may address it");
    assert_eq!(reader.direct.writes, WritesTo::Nowhere);
    assert_eq!(
        reader.delegated.expect("a planner may start it").writes,
        WritesTo::Nowhere
    );

    let control = preview(&workspace, &home, "builder").expect("a person may address it");
    assert_eq!(control.direct.writes, WritesTo::WorkingDirectory);
    assert_eq!(
        control.delegated.expect("a planner may start it").writes,
        WritesTo::WorkingDirectory
    );
}

/// ADDRESS-15, DELEGATE-66. A definition with an `answer:` shape is asked once with no tools, and
/// the preview says its delegated run is given none, writes nowhere, and why.
///
/// Rejects: a delegated list that is the kind's tools for a delegate which is given none.
#[test]
fn a_definition_with_an_answer_shape_is_previewed_as_given_no_tools() {
    let scratch = Scratch::new("details-answer");
    let home = Scratch::new("details-answer-home");
    define(
        &home,
        "verdict",
        "kind: reader\nanswer: {\"verdict\": {\"type\": \"enum\", \"values\": [\"pass\", \"fail\"]}}\n",
        "SAY-PASS-OR-FAIL",
    );
    let workspace = Workspace::new(&scratch.path).expect("workspace");

    let details = preview(&workspace, &home, "verdict").expect("a person may address it");
    let delegated = details.delegated.expect("a planner may start it");

    assert!(delegated.tools.is_empty(), "{:?}", delegated.tools);
    assert_eq!(delegated.writes, WritesTo::Nowhere);
    assert!(
        details
            .differences
            .iter()
            .all(|difference| difference.direct_only && difference.why == Some(Why::AnswerShape)),
        "{:?}",
        details.differences
    );
    assert!(!details.differences.is_empty());
}

/// ADDRESS-15, DELEGATE-30. A session working under a definition starts only what its `spawns:`
/// line names, so a name the line leaves out is previewed with no delegated run.
///
/// Rejects: a delegated list for a delegate the kernel would refuse to start.
#[test]
fn a_name_the_standing_definition_may_not_spawn_is_previewed_with_no_delegated_run() {
    let scratch = Scratch::new("details-spawns");
    let home = Scratch::new("details-spawns-home");
    define(&home, "lead", "kind: worker\nspawns: reader\n", "LEAD");
    define(
        &home,
        "wide",
        "kind: worker\nspawns: reader, fixer\n",
        "WIDE",
    );
    define(&home, "fixer", "kind: worker\n", "FIX");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let under = |standing: &str| {
        let session = Task::new("").addressing(Some(standing.to_string()));
        preview_from(&workspace, &home, "fixer", session).expect("a person may address it")
    };

    assert!(
        under("wide").delegated.is_some(),
        "control: a `spawns:` line that names it leaves no delegated run"
    );
    let details = under("lead");
    assert!(details.delegated.is_none(), "{:?}", details.delegated);
}

/// ADDRESS-15, CTR-2. With condition records turned on, a turn addressed to a definition is still
/// offered no `remember_ctr`, so neither of the preview's lists holds it.
///
/// Rejects: a preview that offers the table from the setting alone, which lists `remember_ctr` for
/// the addressed run, or that leaves it on the list a delegate is sent and may call.
#[test]
fn the_preview_lists_no_condition_record_tool_for_either_run() {
    let scratch = Scratch::new("details-ctr");
    let home = Scratch::new("details-ctr-home");
    define(&home, "builder", "kind: worker\n", "DEFINITION-BODY");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
    trust.trust(".");
    let definitions = resolved_under(&workspace, &home, trust);
    let task = Task::new("")
        .offering_every_tool_in_full()
        .with_home(Some(home.path.clone()));
    let mut config = config_for("http://127.0.0.1:1");
    config.ctr_memory = true;

    let details =
        bravebot_agent::turn::agent_details(&config, &workspace, &definitions, &task, "builder")
            .expect("a person may address it");
    let delegated = details.delegated.expect("a planner may start it");
    for tools in [&details.direct.tools, &delegated.tools] {
        assert!(
            !tools.iter().any(|tool| tool == "remember_ctr"),
            "{tools:?}"
        );
    }
}

/// ADDRESS-15, CLI-45. A shape declared on the command line replaces the definition's own for the
/// delegates a turn starts, so the preview gives that delegate no tools either.
///
/// Rejects: a preview that reads only the shape in the definition's file.
#[test]
fn a_shape_declared_on_the_command_line_previews_a_delegate_with_no_tools() {
    let scratch = Scratch::new("details-declared");
    let home = Scratch::new("details-declared-home");
    define(&home, "verdict", "kind: reader\n", "SAY-PASS-OR-FAIL");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
    trust.trust(".");
    let definitions = resolved_under(&workspace, &home, trust);
    let task = Task::new("")
        .offering_every_tool_in_full()
        .with_home(Some(home.path.clone()));
    let delegated_tools = |config: &Config| {
        bravebot_agent::turn::agent_details(config, &workspace, &definitions, &task, "verdict")
            .expect("a person may address it")
            .delegated
            .expect("a planner may start it")
            .tools
    };

    let mut config = config_for("http://127.0.0.1:1");
    assert!(
        !delegated_tools(&config).is_empty(),
        "control: the reader is given no tools without a shape"
    );
    config.delegate_answers = vec![(
        "verdict".to_string(),
        r#"{"verdict":{"type":"enum","values":["pass","fail"]}}"#.to_string(),
    )];
    let given = delegated_tools(&config);
    assert!(given.is_empty(), "{given:?}");
}
