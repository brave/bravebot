//! A turn whose delegate is another program's agent, started for real and spoken to over the Agent
//! Client Protocol (WORKER-9, WORKER-10, WORKER-11). The agent is a shell script; the model is
//! scripted.

#![cfg(unix)]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(clippy::panic, reason = "a test fails by panicking")]

#[path = "../test-support/mock_model.rs"]
mod mock_model;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bravebot_agent::confirm::{CallDecision, Confirmer, McpCallRequest, Unattended};
use bravebot_agent::report::RecordingReporter;
use bravebot_agent::turn::{self, RunLimits, Task, TurnError};
use bravebot_agent::{PermissionMode, Workspace};
use bravebot_config::acp_workers::Worker;
use bravebot_core::ask::{Answer, Asking};
use bravebot_core::cancel::Cancel;
use bravebot_core::event::RecordingSink;
use bravebot_core::permissions::{Anchors, Permissions};
use bravebot_core::programs::TrustedPrograms;
use bravebot_core::trust::TrustStore;
use mock_model::{
    Scratch, config_for, reply_with, serve_by_marker, serve_sequence, tool_request, trust_of,
};

/// Answers the three initial messages, asks one permission, and says whether it was sent both the
/// definition's instructions and the task, and which option it was told was picked.
const AGENT: &str = r#"#!/bin/sh
read -r _
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read -r _
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
read -r prompt
case "$prompt" in
  *ROLE-OF-THE-HELPER*THE-TASK-GIVEN*) got=whole ;;
  *) got=part ;;
esac
printf '%s\n' '{"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"title":"TITLE-FROM-WORKER","rawInput":{"command":"ARGUMENT-FROM-WORKER"}},"options":[{"optionId":"no","name":"Refuse it"},{"optionId":"yes","name":"Allow it"}]}}'
read -r reply
case "$reply" in
  *'"optionId":"yes"'*) chose=yes ;;
  *'"outcome":"cancelled"'*) chose=cancelled ;;
  *) chose=other ;;
esac
printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"WORKER-SAID-'"$got-$chose"'"}}}}'
printf '%s\n' '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
while read -r _; do :; done
"#;

/// Asks one permission and never answers the prompt.
const NEVER_ANSWERS_AFTER_ASKING: &str = r#"#!/bin/sh
read -r _
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read -r _
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
read -r _
printf '%s\n' '{"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"title":"TITLE-FROM-WORKER"},"options":[{"optionId":"no","name":"Refuse it"},{"optionId":"yes","name":"Allow it"}]}}'
while read -r _; do :; done
"#;

/// Where a confinement this program can hold a worker to exists. Elsewhere none is started.
fn confines_a_worker() -> bool {
    bravebot_sandbox::for_current_platform()
        .is_ok_and(|sandbox| sandbox.capabilities().governs_sockets_with_a_path)
}

/// Approves a call or refuses it, answers a worker's form with `answers`, and approves writes.
struct Person {
    approves: bool,
    /// Whether the client draws no card for the call, so nobody is asked.
    cannot_ask: bool,
    answers: Vec<Answer>,
    calls: Vec<McpCallRequest>,
    forms: Vec<Asking>,
    /// The token the turn runs under, which `cancels_at_the_form` cancels.
    cancel: Cancel,
    cancels_at_the_form: bool,
}

impl Person {
    /// One who picks the second option a worker offers.
    fn who(approves: bool) -> Self {
        Self {
            approves,
            cannot_ask: false,
            answers: vec![Answer::Chosen(vec![1])],
            calls: Vec::new(),
            forms: Vec::new(),
            cancel: Cancel::new(),
            cancels_at_the_form: false,
        }
    }
}

macro_rules! as_nobody {
    ($($method:ident($request:ty) -> $answer:ty;)*) => {$(
        fn $method(&mut self, request: &$request) -> $answer {
            Unattended.$method(request)
        }
    )*};
}

impl Confirmer for Person {
    as_nobody! {
        confirm_run(bravebot_agent::RunRequest) -> bravebot_agent::RunDecision;
        confirm_read_output(bravebot_agent::confirm::OutputRequest) -> bravebot_agent::Decision;
        confirm_vetted_read(bravebot_agent::confirm::VetRequest) -> bravebot_agent::Decision;
        confirm_fetch(bravebot_agent::confirm::FetchRequest) -> bravebot_agent::Decision;
        confirm_server(bravebot_agent::confirm::ServerRequest) -> bravebot_agent::Decision;
        confirm_manifest(bravebot_agent::confirm::ManifestRequest) -> bravebot_agent::Decision;
        confirm_vouch(bravebot_agent::confirm::VouchRequest) -> bravebot_agent::Decision;
        confirm_exposing_read(bravebot_agent::confirm::ExposureRequest) -> bravebot_agent::Decision;
        confirm_tool_list(bravebot_agent::confirm::ToolListRequest) -> bravebot_agent::Decision;
        confirm_move(bravebot_agent::confirm::MoveRequest) -> bravebot_agent::Decision;
        confirm_path(bravebot_agent::confirm::PathRequest) -> bravebot_agent::Decision;
        confirm_host(bravebot_agent::confirm::HostRequest) -> bravebot_agent::Decision;
        confirm_message(bravebot_agent::confirm::MessageRequest) -> bravebot_agent::confirm::MessageDecision;
    }

    fn confirm_write(&mut self, _: &bravebot_agent::WriteRequest) -> bravebot_agent::WriteDecision {
        bravebot_agent::WriteDecision::approve()
    }

    fn confirm_mcp_call(&mut self, request: &McpCallRequest) -> CallDecision {
        self.calls.push(request.clone());
        if self.cannot_ask {
            return CallDecision::unasked();
        }
        match self.approves {
            true => CallDecision::approve(),
            false => CallDecision::reject(),
        }
    }

    fn ask_user(&mut self, asking: &Asking) -> Vec<Answer> {
        self.forms.push(asking.clone());
        if self.cancels_at_the_form {
            self.cancel.cancel();
        }
        self.answers.clone()
    }

    fn interjection(&mut self) -> Option<String> {
        None
    }
}

struct Ran {
    person: Person,
    bodies: Vec<String>,
    notices: Vec<String>,
    /// What the file the planner wrote the delegate's answer into holds.
    written: Option<String>,
    /// Whether the turn ended as cancelled.
    cancelled: bool,
}

/// One turn whose planner starts the worker `helper` and then writes its answer to a file.
fn a_turn(name: &str, script: &str, approves: bool, mode: PermissionMode, denied: &[&str]) -> Ran {
    let person = Person::who(approves);
    turn_of(
        name,
        script,
        person,
        mode,
        denied,
        false,
        a_spawn_and_a_write(),
    )
}

/// A planner that starts the worker `helper` and then writes its answer to a file.
fn a_spawn_and_a_write() -> (String, std::sync::mpsc::Receiver<String>) {
    serve_sequence(vec![
        tool_request(
            "spawn_agent",
            r#"{"kind":"helper","task":"THE-TASK-GIVEN"}"#,
        ),
        // The planner is asked once while the delegate runs, and again with its report.
        reply_with("waiting"),
        tool_request(
            "write_file",
            r#"{"path":"answer.txt","contents_ref":"ref:3"}"#,
        ),
        reply_with("done"),
    ])
}

/// One turn against `model` in a run whose definition `helper` names a declared worker.
fn turn_of(
    name: &str,
    script: &str,
    person: Person,
    mode: PermissionMode,
    denied: &[&str],
    swarm: bool,
    model: (String, std::sync::mpsc::Receiver<String>),
) -> Ran {
    turn_set_up(name, script, person, mode, denied, swarm, model, |_, _| {})
}

/// What a test changes before the turn runs: the declaration, the program it names, the task.
struct Setup {
    worker: Worker,
    /// The file name the worker's program is written under.
    program: &'static str,
    script: String,
    task: Task,
    /// The directory under the scratch root the turn works in.
    workspace: PathBuf,
    /// Whether the turn has to end as an answer.
    must_answer: bool,
    /// Whether the person vouched for the workspace. A file in one nobody did reaches the planner
    /// as a reference.
    vouched: bool,
    /// The person's `delegateChecks` entry for `helper`, where they wrote one.
    check: Option<Option<Vec<String>>>,
}

/// [`turn_of`] after `set_up`, which is given the scratch root.
#[expect(clippy::too_many_arguments, reason = "one test harness")]
fn turn_set_up(
    name: &str,
    script: &str,
    mut person: Person,
    mode: PermissionMode,
    denied: &[&str],
    swarm: bool,
    model: (String, std::sync::mpsc::Receiver<String>),
    set_up: impl FnOnce(&Path, &mut Setup),
) -> Ran {
    let scratch = Scratch::new(name);
    let work = scratch.path.join("work");
    let home = scratch.path.join("home");
    let programs = scratch.path.join("programs");
    for directory in [&work, &home.join("agents"), &programs] {
        std::fs::create_dir_all(directory).expect("create");
    }
    std::fs::write(
        home.join("agents/helper.md"),
        "---\nname: helper\ndescription: d\nkind: reader\nacp: stand-in\n---\nROLE-OF-THE-HELPER\n",
    )
    .expect("definition");
    let (endpoint, received) = model;
    let mut setup = Setup {
        worker: Worker {
            command: Vec::new(),
            env: Vec::new(),
            reads: Vec::new(),
            allowed_hosts: Vec::new(),
            timeout: Duration::from_secs(60),
        },
        program: "agent",
        script: script.to_string(),
        task: Task::new("run it PLANNER-MARK")
            .offering_every_tool_in_full()
            .with_home(Some(home))
            .with_profile(Some(PathBuf::from(&scratch.path))),
        workspace: work.clone(),
        must_answer: true,
        vouched: true,
        check: None,
    };
    set_up(&scratch.path, &mut setup);

    let program = programs
        .canonicalize()
        .expect("programs")
        .join(setup.program);
    std::fs::write(&program, &setup.script).expect("agent");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let mut config = config_for(&endpoint);
    config.swarm = swarm;
    config.delegate_checks = setup
        .check
        .into_iter()
        .map(|entry| ("helper".to_string(), entry))
        .collect();
    setup.worker.command = vec![text(&program)];
    config.acp_workers = BTreeMap::from([("stand-in".to_string(), setup.worker)]);
    let workspace = Workspace::new(&setup.workspace).expect("workspace");
    let deny: Vec<String> = denied.iter().map(|rule| rule.to_string()).collect();
    let (permissions, rejected) = Permissions::parse(&deny, &[], &[], &Anchors::default());
    assert!(rejected.is_empty(), "{rejected:?}");
    let task = setup
        .task
        .with_permissions(permissions)
        .with_permission_mode(mode);
    let mut reporter = RecordingReporter::default();
    let cancel = person.cancel.clone();
    let trust = match setup.vouched {
        true => trust_of(&workspace, false),
        false => TrustStore::new("/work"),
    };
    let completed = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &task,
        &mut bravebot_agent::Conversation::new(),
        &mut person,
        &mut reporter,
        &mut RecordingSink::new(),
        trust,
        TrustedPrograms::new(),
        None,
        &cancel,
    );
    let cancelled = matches!(completed.outcome, Err(TurnError::Cancelled { .. }));
    if setup.must_answer {
        completed.outcome.expect("the turn runs");
    }
    Ran {
        person,
        bodies: received.try_iter().collect(),
        notices: reporter.notices,
        written: std::fs::read_to_string(work.join("answer.txt")).ok(),
        cancelled,
    }
}

fn text(path: &Path) -> String {
    path.to_str().expect("a UTF-8 path").to_string()
}

/// Fails on a worker that is not started, one not sent the definition's instructions, a permission
/// answer that does not reach it, or an answer whose words reach the planner instead of a
/// reference.
#[test]
fn an_approved_worker_answers_by_reference() {
    if !confines_a_worker() {
        return;
    }
    let ran = a_turn(
        "external-worker-answers",
        AGENT,
        true,
        PermissionMode::Ask,
        &[],
    );

    let [call] = ran.person.calls.as_slice() else {
        panic!("asked {} times; {:?}", ran.person.calls.len(), ran.notices);
    };
    assert_eq!(
        (call.alias.as_str(), call.tool.as_str()),
        ("stand-in", "prompt")
    );
    assert!(call.asked_every_call && !call.may_stand);
    assert_eq!(
        call.arguments,
        [(
            "prompt".to_string(),
            "ROLE-OF-THE-HELPER\n\nTHE-TASK-GIVEN".to_string()
        )]
    );

    let [form] = ran.person.forms.as_slice() else {
        panic!("put {} forms; {:?}", ran.person.forms.len(), ran.notices);
    };
    assert_eq!(form.prompts.len(), 1, "the pick is asked about again");
    let question = &form.prompts[0].question;
    assert!(question.starts_with("TITLE-FROM-WORKER\n"), "{question}");
    assert!(question.contains("ARGUMENT-FROM-WORKER"), "{question}");
    let labels: Vec<&str> = form.prompts[0]
        .rows
        .iter()
        .map(|row| row.label.as_str())
        .collect();
    assert_eq!(labels, ["Refuse it", "Allow it"]);
    assert_eq!(
        form.server
            .as_ref()
            .map(|server| (server.alias.as_str(), server.confirms)),
        Some(("stand-in", false))
    );

    assert_eq!(
        ran.written.as_deref(),
        Some("WORKER-SAID-whole-yes"),
        "{:?}",
        ran.notices
    );
    for body in &ran.bodies {
        assert!(!body.contains("WORKER-SAID"), "{body}");
        assert!(!body.contains("TITLE-FROM-WORKER"), "{body}");
    }
}

/// Fails on a worker started before, or in spite of, the person's answer: a started one asks its
/// permission, which puts a form.
#[test]
fn a_worker_nobody_approved_is_not_started() {
    if !confines_a_worker() {
        return;
    }
    for mode in [PermissionMode::Ask, PermissionMode::Bypass] {
        let ran = a_turn("external-worker-refused", AGENT, false, mode, &[]);
        assert_eq!(ran.person.calls.len(), 1, "{mode:?} {:?}", ran.notices);
        assert!(ran.person.forms.is_empty());
        assert_eq!(ran.written, None);
        assert!(
            ran.notices.iter().any(|said| said.contains("not approved")),
            "{:?}",
            ran.notices
        );
    }
}

/// Fails on a deny rule that is asked about or passed over.
#[test]
fn a_deny_rule_keeps_a_worker_from_being_asked_about() {
    if !confines_a_worker() {
        return;
    }
    let ran = a_turn(
        "external-worker-denied",
        AGENT,
        true,
        PermissionMode::Ask,
        &["Mcp(stand-in:prompt)"],
    );
    assert!(ran.person.calls.is_empty());
    assert!(ran.person.forms.is_empty());
    assert_eq!(ran.written, None);
}

/// Fails on a worker started with a reference it is not sent, and on a person asked to approve it.
#[test]
fn a_worker_cannot_be_handed_references() {
    let model = serve_sequence(vec![
        tool_request("list_files", r#"{"directory":"."}"#),
        tool_request(
            "spawn_agent",
            r#"{"kind":"helper","task":"THE-TASK-GIVEN","references":["ref:1"]}"#,
        ),
        reply_with("done"),
    ]);
    let ran = turn_set_up(
        "external-worker-handed",
        AGENT,
        Person::who(false),
        PermissionMode::Ask,
        &[],
        false,
        model,
        |root, setup| {
            std::fs::write(root.join("work/notes.txt"), "HANDED").expect("write");
            setup.vouched = false;
        },
    );
    assert!(ran.person.calls.is_empty(), "{:?}", ran.notices);
    assert_eq!(ran.bodies.len(), 3, "{:#?}", ran.bodies);
    assert!(
        ran.bodies[2].contains("runs another program's agent"),
        "{}",
        ran.bodies[2]
    );
}

/// Fails on a worker started under a `delegateChecks` entry that cannot be used, and on a usable
/// entry dropped without the person being told that nothing is checked.
#[test]
fn a_workers_delegate_check_refuses_it_or_is_said_not_to_apply() {
    if !confines_a_worker() {
        return;
    }
    let turn = |name: &str, check: Option<Vec<String>>| {
        turn_set_up(
            name,
            AGENT,
            Person::who(true),
            PermissionMode::Ask,
            &[],
            false,
            a_spawn_and_a_write(),
            |_, setup| setup.check = Some(check),
        )
    };
    let said = |ran: &Ran, words: &str| ran.notices.iter().any(|notice| notice.contains(words));

    let unusable = turn("worker-check-unusable", None);
    assert!(said(&unusable, "cannot be used"), "{:?}", unusable.notices);
    assert!(unusable.person.calls.is_empty(), "a worker was asked about");

    let usable = turn("worker-check-usable", Some(vec!["true".to_string()]));
    assert!(
        said(&usable, "does not apply to helper"),
        "{:?}",
        usable.notices
    );
    assert_eq!(usable.person.calls.len(), 1);
}

/// Fails on a delegate of the planner's delegate reaching the question that starts a worker.
#[test]
fn a_delegate_of_a_delegate_starts_no_worker() {
    // The planner's marker is first, since its requests replay the task it handed out.
    let model = serve_by_marker(vec![
        (
            "PLANNER-MARK",
            vec![
                tool_request("spawn_agent", r#"{"kind":"worker","task":"OUTER-TASK"}"#),
                reply_with("waiting"),
                reply_with("done"),
            ],
        ),
        (
            "OUTER-TASK",
            vec![
                tool_request("spawn_agent", r#"{"kind":"helper","task":"INNER-TASK"}"#),
                reply_with("waiting"),
                reply_with("done"),
            ],
        ),
    ]);
    // Refused, so that a worker which does reach the question starts nothing.
    let ran = turn_of(
        "external-worker-nested",
        AGENT,
        Person::who(false),
        PermissionMode::Ask,
        &[],
        false,
        model,
    );
    assert!(ran.person.calls.is_empty(), "{:?}", ran.person.calls);
    assert!(
        ran.notices
            .iter()
            .any(|said| said.contains("only the turn itself")),
        "{:?}",
        ran.notices
    );
}

/// Fails on a board that offers a worker's name, or starts it and drops the reports its task
/// would be told.
#[test]
fn a_team_board_is_not_offered_a_worker_and_starts_none() {
    let model = serve_sequence(vec![
        tool_request(
            "team_board",
            r#"{"tasks":[{"id":"a","title":"t","instruction":"BOARD-TASK","kind":"helper"}]}"#,
        ),
        reply_with("waiting"),
        reply_with("done"),
    ]);
    let ran = turn_of(
        "external-worker-board",
        AGENT,
        Person::who(false),
        PermissionMode::Ask,
        &[],
        true,
        model,
    );

    let first: serde_json::Value = serde_json::from_str(&ran.bodies[0]).expect("a request");
    let parameters = |name: &str| {
        first["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .find(|tool| tool["function"]["name"] == name)
            .unwrap_or_else(|| panic!("{name} is offered"))["function"]["parameters"]["properties"]
            .clone()
    };
    let board = parameters("team_board");
    for kinds in [
        &board["kind"]["enum"],
        &board["tasks"]["items"]["properties"]["kind"]["enum"],
    ] {
        let kinds = kinds.as_array().expect("kinds");
        assert!(kinds.iter().any(|kind| kind == "reader"), "{kinds:?}");
        assert!(!kinds.iter().any(|kind| kind == "helper"), "{kinds:?}");
    }
    let spawn = parameters("spawn_agent");
    let described = spawn["kind"]["description"].as_str().expect("described");
    assert!(
        described.contains("- helper: d (runs stand-in, another program's agent"),
        "{described}"
    );

    assert!(ran.person.calls.is_empty(), "{:?}", ran.person.calls);
    assert!(
        ran.bodies
            .iter()
            .any(|body| body.contains("which a board's task cannot be")),
        "{:?}",
        ran.notices
    );
}

/// Fails on advice reported as sent to a worker, which reads none, or on a stop that promises an
/// answer the worker never gives.
#[test]
fn a_running_worker_takes_no_message_and_a_stop_returns_no_answer() {
    if !confines_a_worker() {
        return;
    }
    let model = serve_sequence(vec![
        tool_request(
            "spawn_agent",
            r#"{"kind":"helper","task":"THE-TASK-GIVEN"}"#,
        ),
        tool_request("job_output", r#"{"job":"d1","send":"THE-ADVICE"}"#),
        tool_request("job_output", r#"{"job":"d1","kill":true}"#),
        reply_with("waiting"),
        reply_with("done"),
    ]);
    // Never answers the first message, so it is still running when the planner asks about it.
    let ran = turn_of(
        "external-worker-messaged",
        "#!/bin/sh\nwhile read -r _; do :; done\n",
        Person::who(true),
        PermissionMode::Ask,
        &[],
        false,
        model,
    );
    let said = |words: &str| ran.bodies.iter().any(|body| body.contains(words));
    assert!(said("takes no messages after its task"), "{:?}", ran.bodies);
    assert!(said("none of its answer is returned"), "{:?}", ran.bodies);
    assert!(!said("Sent to d1"), "{:?}", ran.bodies);
    // A stop that never reached the worker ends it at its time limit, under other words.
    assert!(
        ran.notices
            .iter()
            .any(|said| said.contains("was stopped before")),
        "{:?}",
        ran.notices
    );
}

/// Fails on bypass mode starting a worker unasked, or answering its permission form for the person.
#[test]
fn a_bypassing_turn_asks_to_start_a_worker_and_puts_its_permission_form() {
    if !confines_a_worker() {
        return;
    }
    let ran = a_turn(
        "external-worker-bypass",
        AGENT,
        true,
        PermissionMode::Bypass,
        &[],
    );
    assert_eq!(ran.person.calls.len(), 1, "{:?}", ran.notices);
    assert_eq!(ran.person.forms.len(), 1, "{:?}", ran.notices);
    assert_eq!(
        ran.written.as_deref(),
        Some("WORKER-SAID-whole-yes"),
        "{:?}",
        ran.notices
    );
}

/// Fails on a form that selects an option the person did not pick: one they skipped or closed.
#[test]
fn a_form_the_person_picks_nothing_in_is_answered_cancelled() {
    if !confines_a_worker() {
        return;
    }
    for (name, answers) in [
        ("external-worker-skips", vec![Answer::Declined]),
        ("external-worker-closes", Vec::new()),
    ] {
        let mut person = Person::who(true);
        person.answers = answers;
        let ran = turn_of(
            name,
            AGENT,
            person,
            PermissionMode::Ask,
            &[],
            false,
            a_spawn_and_a_write(),
        );
        assert_eq!(ran.person.forms.len(), 1, "{name} {:?}", ran.notices);
        assert_eq!(
            ran.written.as_deref(),
            Some("WORKER-SAID-whole-cancelled"),
            "{name} {:?}",
            ran.notices
        );
    }
}

/// Fails on a client that cannot ask being reported as a person who refused, which leaves the
/// person with no way to tell why no worker starts.
#[test]
fn a_client_that_cannot_ask_is_said_to_be_why_no_worker_starts() {
    if !confines_a_worker() {
        return;
    }
    let mut person = Person::who(true);
    person.cannot_ask = true;
    let ran = turn_of(
        "external-worker-unasked",
        AGENT,
        person,
        PermissionMode::Ask,
        &[],
        false,
        a_spawn_and_a_write(),
    );
    assert_eq!(ran.person.calls.len(), 1, "{:?}", ran.notices);
    assert!(ran.person.forms.is_empty());
    assert_eq!(ran.written, None);
    assert!(
        ran.notices
            .iter()
            .any(|said| said.contains("this client cannot ask you")),
        "{:?}",
        ran.notices
    );
    assert!(
        !ran.notices.iter().any(|said| said.contains("not approved")),
        "{:?}",
        ran.notices
    );
}

/// Asks the proxy it is sent through for two hosts and says what each was answered.
const HOSTS_PROBE: &str = r#"#!/bin/bash
read -r _
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read -r _
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
read -r _
asked() {
  exec 3<>"/dev/tcp/127.0.0.1/${HTTPS_PROXY##*:}" || return
  printf 'CONNECT %s:443 HTTP/1.1\r\nHost: %s:443\r\n\r\n' "$1" "$1" >&3
  read -r _ status _ <&3
  printf '%s' "$status"
  exec 3>&-
}
declared=$(asked only.example)
registry=$(asked registry.npmjs.org)
said="$declared $registry"
printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"'"$said"'"}}}}'
printf '%s\n' '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
while read -r _; do :; done
"#;

/// Fails on a worker started by a package runner reaching the registry its toolchain fetches from,
/// which its declaration does not name.
#[test]
fn a_worker_reaches_no_host_its_declaration_does_not_name() {
    if !confines_a_worker() {
        return;
    }
    let ran = turn_set_up(
        "external-worker-hosts",
        HOSTS_PROBE,
        Person::who(true),
        PermissionMode::Ask,
        &[],
        false,
        a_spawn_and_a_write(),
        |_, setup| {
            // A name the toolchain detection takes for Node's package runner.
            setup.program = "npx";
            setup.worker.allowed_hosts = vec!["only.example".to_string()];
        },
    );

    let said = ran.written.expect("the worker answered");
    let (declared, registry) = said.split_once(' ').expect("two answers");
    assert_ne!(declared, "403", "{said}");
    assert_eq!(registry, "403", "{said}");
}

/// Fails on a cancelled turn that leaves a running worker to reach its time limit: the worker never
/// answers the prompt, and the turn is cancelled while the person has the worker's request.
#[test]
fn cancelling_the_turn_ends_a_running_worker() {
    if !confines_a_worker() {
        return;
    }
    let mut person = Person::who(true);
    person.cancels_at_the_form = true;
    let started = Instant::now();
    let ran = turn_set_up(
        "external-worker-cancelled",
        NEVER_ANSWERS_AFTER_ASKING,
        person,
        PermissionMode::Ask,
        &[],
        false,
        a_spawn_and_a_write(),
        |_, setup| setup.must_answer = false,
    );
    let took = started.elapsed();

    assert_eq!(ran.person.forms.len(), 1, "{:?}", ran.notices);
    assert!(ran.cancelled, "{:?}", ran.notices);
    // The declared limit is 60 seconds, and a turn that waited for it also ends as cancelled.
    assert!(took < Duration::from_secs(30), "{took:?}");
}

/// Fails on a run's time limit ending a worker that is running (CLI-38): the worker asks its
/// permission only after the limit has passed.
#[test]
fn a_runs_time_limit_does_not_end_a_running_worker() {
    if !confines_a_worker() {
        return;
    }
    // Over the reserve under which no delegate is started, by enough for the first round.
    let limit = bravebot_core::policy::INTEGRATION_RESERVE.as_secs() + 5;
    let script = AGENT.replace(
        "read -r prompt\n",
        &format!("read -r prompt\nsleep {}\n", limit + 1),
    );
    let ran = turn_set_up(
        "external-worker-past-limit",
        &script,
        Person::who(true),
        PermissionMode::Ask,
        &[],
        false,
        a_spawn_and_a_write(),
        |_, setup| {
            setup.task = setup.task.clone().with_run_limits(RunLimits {
                rounds: None,
                tokens: None,
                seconds: Some(limit),
            });
            // The run itself ends at its limit, once the worker has answered.
            setup.must_answer = false;
        },
    );

    assert_eq!(ran.person.forms.len(), 1, "{:?}", ran.notices);
    assert!(
        !ran.notices.iter().any(|said| said.contains("took longer")),
        "{:?}",
        ran.notices
    );
}

/// Tries what a worker may not do, and says how each attempt went.
const PROBE: &str = r#"#!/bin/bash
read -r _
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read -r _
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
read -r _
case "$PWD" in */work) here=work ;; *) here=other ;; esac
if (: > planted) 2>/dev/null; then work=wrote; else work=refused; fi
if (: > "$HOME/kept") 2>/dev/null; then own=wrote; else own=refused; fi
if (exec 3<>/dev/tcp/127.0.0.1/PORT) 2>/dev/null; then net=connected; else net=refused; fi
if (read -r _ < 'OUTSIDE') 2>/dev/null; then other=read; else other=refused; fi
if [ -n "${CARGO_MANIFEST_DIR+x}" ]; then undeclared=visible; else undeclared=hidden; fi
if [ "$CARGO_PKG_NAME" = bravebot-agent ]; then declared=visible; else declared=hidden; fi
sleep 60 >/dev/null 2>&1 &
child=$!
if kill -0 "$child" 2>/dev/null; then alive=yes; else alive=no; fi
said="$here $work $own $net $other $undeclared $declared $alive $child"
printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"'"$said"'"}}}}'
printf '%s\n' '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
while read -r _; do :; done
"#;

/// Fails on a worker that can write the workspace, open a connection with no host declared, read a
/// file it was not granted or see a variable its declaration does not name, on one not given a
/// variable it does name, and on a program it started that outlives its delegate.
#[test]
fn a_worker_writes_only_its_own_directory_reaches_no_network_and_leaves_no_process() {
    if !confines_a_worker() {
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listen");
    listener.set_nonblocking(true).expect("nonblocking");
    let port = listener.local_addr().expect("an address").port();

    // Both are variables cargo gives a test, so there is one to withhold and one to pass on.
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());

    let ran = turn_set_up(
        "external-worker-confined",
        &PROBE.replace("PORT", &port.to_string()),
        Person::who(true),
        PermissionMode::Ask,
        &[],
        false,
        a_spawn_and_a_write(),
        |scratch, setup| {
            let outside = scratch.join("outside");
            std::fs::write(&outside, "kept from the worker\n").expect("write");
            setup.script = setup.script.replace("OUTSIDE", &text(&outside));
            setup.worker.env = vec!["CARGO_PKG_NAME".to_string()];
        },
    );

    let said = ran.written.expect("the worker answered");
    let (tried, child) = said.rsplit_once(' ').expect("a process id");
    assert_eq!(
        tried, "work refused wrote refused refused hidden visible yes",
        "{:?}",
        ran.notices
    );
    assert!(listener.accept().is_err(), "the worker connected");

    let child = rustix::process::Pid::from_raw(child.parse().expect("a number")).expect("an id");
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while rustix::process::test_kill_process(child).is_ok() {
        assert!(
            std::time::Instant::now() < until,
            "a program the worker started is still running"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Fails on a worker that exits, answers with an error, writes what the client cannot use or
/// outlives its time limit being taken for one that answered, or reported as another failure.
#[test]
fn a_worker_that_fails_is_a_delegate_that_did_not_finish() {
    if !confines_a_worker() {
        return;
    }
    // Only the last case is meant to reach its limit, so the others are given one no load reaches.
    let long = Duration::from_secs(60);
    for (name, script, limit, told) in [
        (
            "external-worker-exits",
            "#!/bin/sh\nread -r _\nexit 0\n",
            long,
            "exited or closed its output",
        ),
        (
            "external-worker-errors",
            "#!/bin/sh\nread -r _\nprintf '%s\\n' '{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":1,\"message\":\"m\"}}'\nwhile read -r _; do :; done\n",
            long,
            "answered with an error",
        ),
        (
            "external-worker-unusable",
            "#!/bin/sh\nread -r _\nprintf '%s\\n' '{\"jsonrpc\":\"2.0\",\"id\":1}'\nwhile read -r _; do :; done\n",
            long,
            "was not the Agent Client Protocol",
        ),
        (
            "external-worker-slow",
            "#!/bin/sh\nwhile read -r _; do :; done\n",
            Duration::from_secs(2),
            "took longer than its time limit",
        ),
    ] {
        let ran = turn_set_up(
            name,
            script,
            Person::who(true),
            PermissionMode::Ask,
            &[],
            false,
            a_spawn_and_a_write(),
            |_, setup| setup.worker.timeout = limit,
        );
        assert_eq!(ran.person.calls.len(), 1, "{name}");
        assert_eq!(ran.written, None, "{name}");
        assert!(
            ran.notices.iter().any(|said| said.contains(told)),
            "{name} {:?}",
            ran.notices
        );
    }
}

/// Fails on a working directory whose name is not text being converted to one that names another
/// directory, which the worker would be told it works in (PATH-003). Only Linux makes such a name.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "only Linux makes a name that is not UTF-8"
)]
fn a_workspace_whose_name_is_not_text_starts_no_worker() {
    use std::os::unix::ffi::OsStrExt;

    let ran = turn_set_up(
        "external-worker-not-text",
        AGENT,
        Person::who(true),
        PermissionMode::Ask,
        &[],
        false,
        a_spawn_and_a_write(),
        |scratch, setup| {
            setup.workspace = scratch.join(std::ffi::OsStr::from_bytes(b"work-\xff"));
            for directory in [&setup.workspace, &scratch.join("work-\u{FFFD}")] {
                std::fs::create_dir_all(directory).expect("create");
            }
        },
    );
    assert!(ran.person.calls.is_empty(), "{:?}", ran.person.calls);
    assert!(ran.person.forms.is_empty());
    assert!(
        ran.notices
            .iter()
            .any(|said| said.contains("is not text the protocol can carry")),
        "{:?}",
        ran.notices
    );
}
