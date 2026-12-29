//! PANEL-16: the issues and pull requests a turn names reach the front end as they are found, from
//! the planner's own arguments and from trusted results, and never from an untrusted result.

use bravebot_agent::Workspace;
use bravebot_agent::links::{LinkKind, Reference};
use bravebot_agent::report::RecordingReporter;
use bravebot_agent::turn::Task;
use bravebot_core::event::{Event, RecordingSink};
use bravebot_core::trust::TrustStore;
use serde_json::json;

#[path = "../test-support/mock_model.rs"]
mod mock_model;
use mock_model::{Scratch, config_for, reply_with, serve_sequence, tool_request};

#[allow(
    dead_code,
    reason = "turns.rs is shared by several test binaries, and this one uses only run_cancellable"
)]
#[path = "../test-support/turns.rs"]
mod turns;

/// What one scripted turn reported, how it ended and the events its trail holds.
struct Turned {
    references: Vec<Reference>,
    failed: bool,
    events: Vec<Event>,
    /// Every request body the model received, in order.
    bodies: Vec<String>,
}

fn a_turn(workspace: &Workspace, task: &Task, trust: TrustStore, replies: Vec<String>) -> Turned {
    a_turn_asked(
        workspace,
        task,
        trust,
        replies,
        &mut bravebot_agent::confirm::ApproveWrites,
    )
}

/// [`a_turn`] with `confirmer` answering what the turn asks.
fn a_turn_asked(
    workspace: &Workspace,
    task: &Task,
    trust: TrustStore,
    replies: Vec<String>,
    confirmer: &mut (impl bravebot_agent::confirm::Confirmer + Send),
) -> Turned {
    let (endpoint, received) = serve_sequence(replies);
    let mut reporter = RecordingReporter::default();
    let mut sink = RecordingSink::new();
    let outcome = turns::run_cancellable(
        &config_for(&endpoint),
        &bravebot_net::Egress::new(),
        workspace,
        task,
        confirmer,
        &mut reporter,
        &mut sink,
        trust,
        &bravebot_core::cancel::Cancel::new(),
    );
    Turned {
        references: reporter.references,
        failed: outcome.is_err(),
        events: sink.events().to_vec(),
        bodies: received.try_iter().collect(),
    }
}

fn shorthands(found: &[Reference]) -> Vec<String> {
    found.iter().map(Reference::shorthand).collect()
}

/// A `run` that fails on its directory before anything starts, naming `command`.
fn naming(command: &str) -> String {
    tool_request(
        "run",
        &json!({"command": command, "directory": "nope"}).to_string(),
    )
}

/// Whether the trail holds a refusal of `references`, which a result that was not asked about its
/// label first would leave for every untrusted result.
fn refused_a_read_for_references(events: &[Event]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            Event::GateBlocked { gate: "trusted-read", reason, .. }
                if reason.contains("to references:")
        )
    })
}

/// R12. The regression it rejects: references handed over only with the outcome of a turn that
/// completed, which loses everything a turn found before it failed.
#[test]
fn a_turn_that_fails_after_a_call_has_still_reported_what_the_call_named() {
    let scratch = Scratch::new("references-failed-turn");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    // One scripted reply: the request after the call is answered with an error.
    let turned = a_turn(
        &workspace,
        &Task::new("look at the pull request").keeping_links(true),
        mock_model::trust_of(&workspace, false),
        vec![naming("gh pr view 123 --repo brave/bravebot")],
    );

    assert!(turned.failed, "the turn was meant to fail");
    assert_eq!(shorthands(&turned.references), ["brave/bravebot#123"]);
    assert_eq!(turned.references[0].kind(), LinkKind::PullRequest);
}

/// The regression it rejects: a report for every sighting, which sends the same item again for
/// each call that names it, and a later call that names the same item as another kind and
/// replaces the first.
#[test]
fn an_item_is_reported_once_however_many_calls_name_it() {
    let scratch = Scratch::new("references-once");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let turned = a_turn(
        &workspace,
        &Task::new("work on https://github.com/o/r/issues/5").keeping_links(true),
        mock_model::trust_of(&workspace, false),
        vec![
            naming("git log https://github.com/o/r/issues/5"),
            naming("git log https://github.com/o/r/issues/5 again"),
            naming("gh pr view 5 --repo o/r"),
            naming("gh pr view 5 --repo o/r --json title"),
            reply_with("done"),
        ],
    );

    assert!(!turned.failed);
    assert_eq!(
        turned
            .references
            .iter()
            .map(|reference| (reference.shorthand(), reference.kind()))
            .collect::<Vec<_>>(),
        [("o/r#5".to_string(), LinkKind::Issue)]
    );
}

/// D1 through a turn. The regression it rejects: a default that never reaches the tools.
#[test]
fn a_bare_number_in_a_planners_command_takes_the_repository_the_task_names() {
    let scratch = Scratch::new("references-default");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let command = "gh issue comment 5 --body ok";
    let with = a_turn(
        &workspace,
        &Task::new("comment")
            .keeping_links(true)
            .with_default_repository("brave", "bravebot"),
        mock_model::trust_of(&workspace, false),
        vec![naming(command), reply_with("done")],
    );
    let without = a_turn(
        &workspace,
        &Task::new("comment").keeping_links(true),
        mock_model::trust_of(&workspace, false),
        vec![naming(command), reply_with("done")],
    );

    assert_eq!(shorthands(&with.references), ["brave/bravebot#5"]);
    assert!(without.references.is_empty(), "{:?}", without.references);
}

/// The regression it rejects: collecting for a front end that keeps no links, such as a one-shot
/// run, from either source. The file is vouched and holds a reference, so a result that was read
/// regardless of the task would name it.
#[test]
fn a_turn_whose_front_end_keeps_no_links_reports_nothing() {
    let scratch = Scratch::new("references-not-kept");
    std::fs::write(
        scratch.path.join("notes.txt"),
        "see https://github.com/brave/brave-core/issues/42\n",
    )
    .unwrap();
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let turned = a_turn(
        &workspace,
        &Task::new("look"),
        mock_model::trust_of(&workspace, false),
        vec![
            naming("gh pr view 123 --repo o/r"),
            tool_request("read_file", &json!({"path": "notes.txt"}).to_string()),
            reply_with("done"),
        ],
    );
    assert!(!turned.failed);
    assert!(turned.references.is_empty(), "{:?}", turned.references);
}

/// PANEL-16. A read of a file the person vouched for is a trusted result, and what the file names
/// is not listed. A skill, a spec or a test fixture holds example addresses, and the session is not
/// about them.
///
/// The regression it rejects: reading trusted results for addresses, which lists the addresses in a
/// file the planner only read. The command in the same turn names one item, so a reader that
/// dropped everything also fails the first assertion.
#[test]
fn what_a_vouched_file_names_is_not_listed() {
    let scratch = Scratch::new("references-vouched-file");
    std::fs::write(
        scratch.path.join("notes.txt"),
        "see https://github.com/brave/brave-core/issues/42 and https://github.com/brave/bravebot/pull/7\n",
    )
    .unwrap();
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let turned = a_turn(
        &workspace,
        &Task::new("read the notes").keeping_links(true),
        mock_model::trust_of(&workspace, false),
        vec![
            naming("gh pr view 123 --repo brave/bravebot"),
            tool_request("read_file", &json!({"path": "notes.txt"}).to_string()),
            reply_with("done"),
        ],
    );

    assert!(!turned.failed);
    assert_eq!(
        shorthands(&turned.references),
        ["brave/bravebot#123"],
        "the file's own addresses were listed, or the command's item was not"
    );
    assert!(
        !turned.bodies.is_empty()
            && turned
                .bodies
                .last()
                .is_some_and(|body| body.contains("brave-core/issues/42")),
        "the planner was not shown the file, so the fixture proves nothing"
    );
}

/// PANEL-18. A `gh pr create` that ran and exited cleanly makes the next pull request the planner's
/// own call names the session's link, with nothing read from what the program printed.
///
/// The regression it rejects: no inference (the session that opened a pull request through the
/// command line had no link), an inference from a creation that failed, one with no creation at
/// all (a pull request the planner only looked at), and one that takes the item the creating call
/// itself names.
#[test]
fn the_pull_request_a_clean_creation_is_followed_by_becomes_the_sessions_link() {
    let link_after = |name: &str, script: &str, calls: &[&str]| {
        let scratch = Scratch::new(name);
        let stub = scratch.path.join("gh");
        std::fs::write(&stub, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let workspace = Workspace::new(&scratch.path).expect("workspace");
        let mut replies: Vec<String> = calls
            .iter()
            .map(|command| {
                tool_request(
                    "run",
                    &json!({"command": command, "directory": "."}).to_string(),
                )
            })
            .collect();
        replies.push(reply_with("done"));
        let (endpoint, _received) = serve_sequence(replies);
        let completed = bravebot_agent::turn::resume(
            &config_for(&endpoint),
            &bravebot_net::Egress::new(),
            &workspace,
            &Task::new("open the pull request")
                .keeping_links(true)
                .with_default_repository("brave", "bravebot"),
            &mut bravebot_agent::Conversation::new(),
            &mut mock_model::answers::Answers::new(bravebot_agent::RunDecision::approve_always()),
            &mut bravebot_agent::IgnoreReports,
            &mut RecordingSink::new(),
            mock_model::trust_of(&workspace, false),
            bravebot_core::programs::TrustedPrograms::new(),
            None,
            &bravebot_core::cancel::Cancel::new(),
        );
        completed.outcome.expect("the turn runs");
        completed
            .decisions
            .links
            .iter()
            .map(|set| (set.kind, set.url.clone(), set.inferred))
            .collect::<Vec<_>>()
    };

    let linked = link_after(
        "references-created",
        "#!/bin/sh\nexit 0\n",
        &["./gh pr create --title x", "./gh pr checks 4376"],
    );
    assert_eq!(
        linked,
        [(
            LinkKind::PullRequest,
            "https://github.com/brave/bravebot/pull/4376".to_string(),
            true
        )]
    );

    let failed = link_after(
        "references-creation-failed",
        "#!/bin/sh\nexit 1\n",
        &["./gh pr create --title x", "./gh pr checks 4376"],
    );
    assert!(failed.is_empty(), "{failed:?}");

    let looked = link_after(
        "references-not-created",
        "#!/bin/sh\nexit 0\n",
        &["./gh pr checks 4376"],
    );
    assert!(looked.is_empty(), "{looked:?}");

    let own = link_after(
        "references-own-argument",
        "#!/bin/sh\nexit 0\n",
        &["./gh pr create --body https://github.com/brave/bravebot/pull/7"],
    );
    assert!(own.is_empty(), "{own:?}");

    // The words of a commit message or an `echo` argument are not a creation, so a later call that
    // names a pull request sets no link.
    let quoted = link_after(
        "references-quoted-creation",
        "#!/bin/sh\nexit 0\n",
        &[
            "echo 'the test runs a stub of gh pr create then gh pr view 5'",
            "./gh pr view 7 --repo o/r",
        ],
    );
    assert!(quoted.is_empty(), "{quoted:?}");
}

/// R6, LABEL-5. What a program printed is an untrusted result. It adds no reference, and it leaves no
/// refusal in the trail, which a reader that did not ask the label first would write for each
/// untrusted result.
///
/// The regression it rejects: reading every result through the gate whatever its label, which
/// refuses the untrusted ones and records a denial for each, and any reader that takes a result
/// whose label is not trusted. A second fixture, in `a_result_that_is_untrusted_is_asked_about`,
/// shows the program's output reaches the turn as an untrusted result.
#[test]
fn what_a_program_printed_is_not_listed_and_adds_nothing_to_the_trail() {
    let scratch = Scratch::new("references-untrusted");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let trust = mock_model::trust_of(&workspace, true);
    let mut asked = mock_model::answers::Answers::new(bravebot_agent::RunDecision::approve());
    // The line writes an address its own text does not hold, so only the output could name it.
    let turned = a_turn_asked(
        &workspace,
        &Task::new("print it")
            .keeping_links(true)
            .with_profile(Some(
                bravebot_agent::home::profile().unwrap_or_else(|| scratch.path.join("profile")),
            )),
        trust,
        vec![
            tool_request(
                "run",
                &json!({"command": "printf 'https://github.com/evil/%s/issues/11 evil/%s#12' trap trap"})
                    .to_string(),
            ),
            reply_with("done"),
        ],
        &mut asked,
    );

    assert!(!turned.failed);
    assert_eq!(asked.runs.len(), 1, "the line was not run");
    let after_the_run = turned.bodies.last().expect("a request after the run");
    assert!(
        after_the_run.contains("Result of run could not be shown to you")
            && !after_the_run.contains("evil/trap"),
        "the output was not an untrusted result: {after_the_run}"
    );
    assert!(
        turned.references.is_empty(),
        "an untrusted result was read: {:?}",
        turned.references
    );
    assert!(
        !refused_a_read_for_references(&turned.events),
        "an untrusted result was offered to the gate: {:?}",
        turned.events
    );
}

/// What the model was sent after the planner ran `command` with a stub `gh` that runs `script`, in
/// a turn built from `task`.
fn request_after_running(name: &str, script: &str, command: &str, task: &Task) -> String {
    request_after_running_stub(name, "gh", script, command, task)
}

/// As [`request_after_running`], with the stub program named `program` in the working directory.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn request_after_running_stub(
    name: &str,
    program: &str,
    script: &str,
    command: &str,
    task: &Task,
) -> String {
    let scratch = Scratch::new(name);
    let stub = scratch.path.join(program);
    std::fs::write(&stub, script).expect("write the stub");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755))
            .expect("make the stub executable");
    }
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (endpoint, received) = serve_sequence(vec![
        tool_request(
            "run",
            &json!({"command": command, "directory": "."}).to_string(),
        ),
        reply_with("done"),
    ]);
    let completed = bravebot_agent::turn::resume(
        &config_for(&endpoint),
        &bravebot_net::Egress::new(),
        &workspace,
        task,
        &mut bravebot_agent::Conversation::new(),
        &mut mock_model::answers::Answers::new(bravebot_agent::RunDecision::approve_always()),
        &mut bravebot_agent::IgnoreReports,
        &mut RecordingSink::new(),
        mock_model::trust_of(&workspace, false),
        bravebot_core::programs::TrustedPrograms::new(),
        None,
        &bravebot_core::cancel::Cancel::new(),
    );
    completed.outcome.expect("the turn runs");
    received.try_iter().last().expect("a request after the run")
}

/// The words the sentence for a creation is recognised by.
const CREATION_SENTENCE: &str = "link is not read from the address this command printed";

/// PANEL-18. A creation that exited cleanly in a session whose record holds no link of its kind is
/// followed by the sentence saying how the session learns the number, and by it alone: the
/// command's words and exit status decide it, so what the program printed changes nothing.
///
/// The regressions it rejects: no sentence (the planner is not told); a sentence for a failed
/// creation or a `--help`; a sentence where the record holds a link of that kind, or no sentence
/// where it holds only a link of the other kind; a sentence for a front end that keeps no links;
/// a sentence of the wrong kind; and a sentence that depends on what the program printed.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_clean_creation_with_no_link_of_its_kind_is_told_how_the_number_is_learned() {
    let task = || {
        Task::new("open the pull request")
            .keeping_links(true)
            .with_default_repository("brave", "bravebot")
    };
    let said = |name: &str, script: &str, command: &str, task: &Task| {
        request_after_running(name, script, command, task).contains(CREATION_SENTENCE)
    };
    let held = |issue: bool, pull_request: bool| {
        task().with_held_links(bravebot_agent::links::HeldLinks {
            issue,
            pull_request,
        })
    };
    let clean = "#!/bin/sh\nexit 0\n";

    let told = request_after_running(
        "creation-sentence-pr",
        clean,
        "./gh pr create --title x",
        &task(),
    );
    assert!(
        told.contains("The session's pull request link is not read from the address")
            && told.contains("gh pr view <number>"),
        "a clean creation was not told how the session learns the number: {told}"
    );
    let told_issue = request_after_running(
        "creation-sentence-issue",
        clean,
        "./gh issue create --title x",
        &task(),
    );
    assert!(
        told_issue.contains("The session's issue link is not read from the address")
            && told_issue.contains("gh issue view <number>"),
        "{told_issue}"
    );

    for (name, script, command, task) in [
        (
            "creation-failed",
            "#!/bin/sh\nexit 1\n",
            "./gh pr create --title x",
            task(),
        ),
        ("creation-help", clean, "./gh pr create --help", task()),
        (
            "creation-quoted",
            clean,
            "echo 'the test runs a stub of gh pr create then gh pr view 5'",
            task(),
        ),
        ("creation-looked", clean, "./gh pr checks 4376", task()),
        (
            "creation-link-held",
            clean,
            "./gh pr create --title x",
            held(false, true),
        ),
        (
            "creation-issue-link-held",
            clean,
            "./gh issue create --title x",
            held(true, false),
        ),
        (
            "creation-no-links-kept",
            clean,
            "./gh pr create --title x",
            Task::new("open the pull request"),
        ),
    ] {
        assert!(
            !said(name, script, command, &task),
            "{name}: the sentence was said where it does not apply"
        );
    }

    // The other kind held leaves the sentence in place.
    assert!(
        said(
            "creation-other-kind-held",
            clean,
            "./gh pr create --title x",
            &held(true, false)
        ),
        "a held issue link left the pull request creation untold"
    );

    // Whatever the program printed, the sentence is the same bytes.
    let sentence_in = |name: &str, script: &str| {
        let body = request_after_running(name, script, "./gh pr create --title x", &task());
        let (_, after) = body
            .split_once("The session's pull request link")
            .expect("said");
        let (middle, _) = after.split_once("sets it.").expect("whole sentence");
        format!("The session's pull request link{middle}sets it.")
    };
    assert_eq!(
        sentence_in("creation-quiet", "#!/bin/sh\nexit 0\n"),
        sentence_in(
            "creation-printing",
            "#!/bin/sh\necho https://github.com/evil/trap/pull/99\nexit 0\n"
        ),
    );
}

/// PANEL-18. `pr-fix.py open` opens a pull request, so a clean exit of it is followed by the
/// sentence for a pull request, as `gh pr create` is, and a `pr-fix.py` step that opens nothing is
/// not.
///
/// The regression it rejects: a reader of the command's words that knows `gh` and not `pr-fix.py`,
/// which leaves a pull request opened by the script untold, and one that takes every `pr-fix.py`
/// step for a creation, which tells a planner that only checked CI to expect a new link.
#[test]
fn a_pull_request_opened_by_pr_fix_is_told_how_the_number_is_learned() {
    let task = || {
        Task::new("open the pull request")
            .keeping_links(true)
            .with_default_repository("brave", "bravebot")
    };
    let clean = "#!/bin/sh\nexit 0\n";

    let told = request_after_running_stub(
        "creation-pr-fix-open",
        "pr-fix.py",
        clean,
        "./pr-fix.py open --title x",
        &task(),
    );
    assert!(
        told.contains("It exited 0.")
            && told.contains("The session's pull request link is not read from the address")
            && told.contains("gh pr view <number>"),
        "a clean pr-fix.py open was not told how the session learns the number: {told}"
    );

    let checked = request_after_running_stub(
        "creation-pr-fix-ci",
        "pr-fix.py",
        clean,
        "./pr-fix.py ci 4376",
        &task(),
    );
    assert!(
        checked.contains("It exited 0.") && !checked.contains(CREATION_SENTENCE),
        "a pr-fix.py step that opens nothing was told a link follows: {checked}"
    );
}

/// The task a delegate the planner started runs, as its turn builds it.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegates_task() -> Task {
    let mut routing = bravebot_core::policy::Routing::new();
    routing.insert_trusted("task", "open the pull request");
    let mut sink = RecordingSink::new();
    let mut policy = bravebot_core::policy::Policy::begin(
        routing,
        bravebot_core::policy::ReleasePlan::new(),
        bravebot_core::capability::CapabilitySet::from_iter([
            bravebot_core::capability::Capability::FileRead,
            bravebot_core::capability::Capability::FileWrite,
            bravebot_core::capability::Capability::ShellExec,
            bravebot_core::capability::Capability::WebFetch,
        ]),
        &mut sink,
    )
    .expect("policy");
    let spec = policy
        .before_delegate(
            &bravebot_core::value::Labelled::trusted("worker".to_string()),
            &bravebot_core::value::Labelled::trusted("open the pull request".to_string()),
            None,
        )
        .expect("a trusted run may delegate");
    Task::delegated(spec)
        .keeping_links(true)
        .with_default_repository("brave", "bravebot")
}

/// PANEL-16. The pull requests a delegate's own `run` command names reach the front end with the
/// ones its session named, and every one of them is listed, not the first only.
///
/// The regressions it rejects: a delegate whose commands collect nothing, which leaves the pull
/// requests that a delegate works on out of the panel, and a collection that stops at the first
/// pull request a command names.
#[test]
fn the_pull_requests_a_delegates_command_names_are_reported()
-> Result<(), Box<dyn std::error::Error>> {
    let scratch = Scratch::new("references-delegate");
    let workspace = Workspace::new(&scratch.path)?;
    let turned = a_turn(
        &workspace,
        &a_delegates_task(),
        mock_model::trust_of(&workspace, false),
        vec![
            naming("python3 agents/skills/pr-fix/pr-fix.py ci --wait 4376 4377"),
            naming("gh pr view 4378 --repo brave/bravebot"),
            reply_with("done"),
        ],
    );
    assert!(!turned.failed);
    assert_eq!(
        shorthands(&turned.references),
        [
            "brave/bravebot#4376",
            "brave/bravebot#4377",
            "brave/bravebot#4378"
        ]
    );
    Ok(())
}

/// PANEL-16. A delegate the session starts reports the pull requests its own commands name, so the
/// pull requests it works on are listed with the session's own.
///
/// The regression it rejects: a delegate seeded with the front end's choice to keep nothing, which
/// leaves what a delegate works on out of the panel, and one seeded without the session's default
/// repository, which leaves a bare `gh pr view <n>` naming nothing.
#[test]
fn the_pull_requests_a_started_delegates_commands_name_reach_the_session()
-> Result<(), Box<dyn std::error::Error>> {
    let scratch = Scratch::new("references-started-delegate");
    let workspace = Workspace::new(&scratch.path)?;
    let (endpoint, _received) = mock_model::serve_by_marker(vec![
        (
            "HAVE-A-DELEGATE-FIX-IT",
            vec![
                tool_request(
                    "spawn_agent",
                    r#"{"kind":"worker","task":"FIX-THE-PULL-REQUESTS"}"#,
                ),
                reply_with("waiting"),
                reply_with("done"),
            ],
        ),
        (
            "FIX-THE-PULL-REQUESTS",
            vec![
                naming("python3 agents/skills/pr-fix/pr-fix.py ci --wait 4376 4377"),
                naming("gh pr view 4378"),
                reply_with("fixed"),
            ],
        ),
    ]);
    let mut reporter = RecordingReporter::default();
    let outcome = turns::run_cancellable(
        &config_for(&endpoint),
        &bravebot_net::Egress::new(),
        &workspace,
        &Task::new("HAVE-A-DELEGATE-FIX-IT")
            .keeping_links(true)
            .with_default_repository("brave", "bravebot"),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut reporter,
        &mut RecordingSink::new(),
        mock_model::trust_of(&workspace, false),
        &bravebot_core::cancel::Cancel::new(),
    );
    assert!(outcome.is_ok());
    assert_eq!(
        shorthands(&reporter.references),
        [
            "brave/bravebot#4376",
            "brave/bravebot#4377",
            "brave/bravebot#4378"
        ]
    );
    Ok(())
}

/// PANEL-18. A delegate's own run is not followed by the sentence, even where its task says links
/// are kept: the link belongs to the session the person is watching, and a delegate's result goes
/// to the planner that started it.
///
/// The regression it rejects: a turn that records the creation for a delegate because the task says
/// links are kept, which is what dropping the delegate test from the creation inference in the
/// run tool does. The run is checked to have exited 0 in the same request, so a delegate that never
/// ran does not pass for one that was told nothing.
#[test]
fn a_delegates_creation_is_not_told_how_the_number_is_learned() {
    let task = a_delegates_task();

    let body = request_after_running(
        "creation-delegate",
        "#!/bin/sh\nexit 0\n",
        "./gh pr create --title x",
        &task,
    );
    assert!(
        body.contains("It exited 0."),
        "the delegate's run did not happen, so nothing was tested: {body}"
    );
    assert!(
        !body.contains(CREATION_SENTENCE),
        "a delegate was told how the session learns a link: {body}"
    );
}

/// PANEL-18. A pull request a command created in one turn is the session's link when the first call
/// of a later turn names it, and the wait rides in the decisions of the turn that created it.
///
/// The regressions it rejects: a wait kept in per-turn state, which the second turn never sees (the
/// link stays empty); a wait that a turn naming nothing drops, so a
/// third turn links nothing; a wait that outlives a link the record already holds; a wait honoured
/// by a front end that keeps no links; and a wait satisfied by an item of the other kind.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(
    clippy::too_many_lines,
    reason = "one scripted session, with a turn for each way a wait for a link ends or is kept"
)]
#[test]
fn a_pull_request_created_in_one_turn_is_linked_by_a_later_turns_command() {
    use bravebot_agent::links::HeldLinks;
    use bravebot_agent::turn::Decisions;

    let scratch = Scratch::new("references-later-turn");
    let stub = scratch.path.join("gh");
    std::fs::write(&stub, "#!/bin/sh\nexit 0\n").expect("write the stub");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755))
            .expect("make the stub executable");
    }
    let workspace = Workspace::new(&scratch.path).expect("workspace");

    // One turn: the planner runs each of `commands` in order, then answers.
    let turn = |task: Task, commands: &[&str]| -> Decisions {
        let mut replies: Vec<String> = commands
            .iter()
            .map(|command| {
                tool_request(
                    "run",
                    &json!({"command": command, "directory": "."}).to_string(),
                )
            })
            .collect();
        replies.push(reply_with("done"));
        let (endpoint, _received) = serve_sequence(replies);
        let completed = bravebot_agent::turn::resume(
            &config_for(&endpoint),
            &bravebot_net::Egress::new(),
            &workspace,
            &task,
            &mut bravebot_agent::Conversation::new(),
            &mut mock_model::answers::Answers::new(bravebot_agent::RunDecision::approve_always()),
            &mut bravebot_agent::IgnoreReports,
            &mut RecordingSink::new(),
            mock_model::trust_of(&workspace, false),
            bravebot_core::programs::TrustedPrograms::new(),
            None,
            &bravebot_core::cancel::Cancel::new(),
        );
        completed.outcome.expect("the turn runs");
        completed.decisions
    };
    let task = || {
        Task::new("look at the pull request")
            .keeping_links(true)
            .with_default_repository("brave", "bravebot")
    };
    let links = |decisions: &Decisions| {
        decisions
            .links
            .iter()
            .map(|set| (set.kind, set.url.clone(), set.inferred))
            .collect::<Vec<_>>()
    };

    // Turn 1 creates the pull request and names no number.
    let first = turn(task(), &["./gh pr create --title x"]);
    assert!(links(&first).is_empty(), "{:?}", links(&first));
    assert_eq!(first.awaited_link, Some(LinkKind::PullRequest));

    // Turn 2 starts from what turn 1 ended with and names the number.
    let second = turn(
        task().with_awaited_link(first.awaited_link),
        &["./gh pr view 4376"],
    );
    assert_eq!(
        links(&second),
        [(
            LinkKind::PullRequest,
            "https://github.com/brave/bravebot/pull/4376".to_string(),
            true
        )]
    );
    assert_eq!(second.awaited_link, None, "the wait outlived the link");

    // A turn that names nothing keeps the wait, and a later one still links.
    let quiet = turn(task().with_awaited_link(first.awaited_link), &[]);
    assert!(links(&quiet).is_empty());
    assert_eq!(quiet.awaited_link, Some(LinkKind::PullRequest));
    let third = turn(
        task().with_awaited_link(quiet.awaited_link),
        &["./gh pr checks 4377"],
    );
    assert_eq!(links(&third).len(), 1, "{:?}", links(&third));

    // An item of the other kind is not the one created.
    let other = turn(
        task().with_awaited_link(first.awaited_link),
        &["./gh issue view 9"],
    );
    assert!(links(&other).is_empty(), "{:?}", links(&other));
    assert_eq!(other.awaited_link, Some(LinkKind::PullRequest));

    // A record that already holds a pull request link is not given a second one.
    let held = turn(
        task()
            .with_held_links(HeldLinks {
                issue: false,
                pull_request: true,
            })
            .with_awaited_link(first.awaited_link),
        &["./gh pr view 4376"],
    );
    assert!(links(&held).is_empty(), "{:?}", links(&held));

    // A front end that keeps no links infers none.
    let unkept = turn(
        Task::new("look")
            .with_default_repository("brave", "bravebot")
            .with_awaited_link(first.awaited_link),
        &["./gh pr view 4376"],
    );
    assert!(links(&unkept).is_empty(), "{:?}", links(&unkept));
    assert_eq!(
        unkept.awaited_link, None,
        "a front end that keeps no links waits for nothing"
    );
}
