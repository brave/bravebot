//! CMDLINE-8 through a turn: an audited program that inherits a variable its entry names is put to
//! the person, and what it printed is not shown to the planner as text.
//!
//! # Why each scenario runs in a child
//!
//! The policy reads the variables a stage inherits from this process's environment, so the
//! environment is the input under test. Changing it with `set_var` while the mock model's listener
//! threads run is not safe, and the environment a runner exports would decide the control. Each
//! scenario therefore runs in a child of this test binary, started with the environment it needs
//! and with `GREP_OPTIONS` removed or set before the child starts, and the parent checks the
//! child's verdict.
#![cfg(unix)]
#![allow(clippy::disallowed_methods, reason = "the test starts its own binary")]

use bravebot_agent::RunDecision;
use bravebot_agent::turn::ROUNDS_BEFORE_WRITING;

#[path = "../test-support/mock_model.rs"]
mod mock_model;
use mock_model::{
    Scratch, a_scripted_turn, a_turn_with_result_of, reply_with, tool_request, trust_of,
};

const SCENARIO: &str = "BRAVEBOT_TEST_AUDITED_ENVIRONMENT";
const LINE: &str = "grep -rl planted .";
/// What the case sets `GREP_OPTIONS` to. The policy reads only that the variable is set, so the
/// value is one every grep that reads the variable accepts and that leaves the line's answer as it
/// was: `-S` is not a GNU option, and a GNU grep from 2.21 to 3.5 reads the variable and exits 2.
const GREP_OPTIONS: &str = "-i";

/// Whether a turn that asks for `line` once and then lists files for longer than
/// [`ROUNDS_BEFORE_WRITING`] rounds is told that nothing is written yet (TURN-3).
fn told_nothing_is_written(work: &std::path::Path, line: &str) -> bool {
    let mut replies = vec![tool_request(
        "run",
        &serde_json::json!({ "command": line }).to_string(),
    )];
    replies.extend(
        (0..ROUNDS_BEFORE_WRITING + 1).map(|_| tool_request("list_files", r#"{"directory":"."}"#)),
    );
    replies.push(reply_with("done"));
    a_scripted_turn(work, replies, RunDecision::reject(), |w| trust_of(w, false))
        .bodies
        .iter()
        .any(|body| body.contains("nothing written yet"))
}

/// Every `ref:N` a request body names in a `[ref:N]` marker, in order.
fn references_in(body: &str) -> Vec<String> {
    body.split("[ref:")
        .skip(1)
        .filter_map(|after| {
            let (number, _) = after.split_once(']')?;
            (!number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
                .then(|| format!("ref:{number}"))
        })
        .collect()
}

/// What the program printed, read on the test side from the one quarantined slot the run result
/// `said` names, which has to hold what a program printed.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn printed_behind(said: &str, turned: &mut mock_model::Turned) -> String {
    let mut sink = bravebot_core::event::RecordingSink::new();
    let mut policy = bravebot_core::policy::Policy::begin(
        {
            let mut routing = bravebot_core::policy::Routing::new();
            routing.insert_trusted("task", "read what the line printed");
            routing
        },
        bravebot_core::policy::ReleasePlan::new(),
        bravebot_core::capability::CapabilitySet::none(),
        &mut sink,
    )
    .expect("policy");
    let named = references_in(said);
    assert_eq!(
        named.len(),
        1,
        "the run's result did not name exactly one reference: {said}"
    );
    let slot = bravebot_core::slot::SlotId::new(named[0].clone());
    let quarantine = turned.conversation.quarantine();
    assert!(
        quarantine.is_from_command(&slot),
        "{slot:?}, which the result names, does not hold what a program printed"
    );
    quarantine
        .take_for_reading(&slot)
        .expect("the slot the result names holds text")
        .declassify(&policy.authorise_content_release("test", "output"))
}

/// A workspace holding a file the line finds, in a directory of this process's own so that two
/// runs of the test at once never share or remove each other's files.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn workspace(name: &str) -> (Scratch, std::path::PathBuf) {
    let scratch = Scratch::new(&format!("{name}-{}", std::process::id()));
    let work = scratch.path.join("work");
    std::fs::create_dir_all(&work).expect("work");
    std::fs::write(work.join("notes.txt"), "planted\n").expect("notes");
    (scratch, work)
}

/// The control, run in a child started without `GREP_OPTIONS`, or with it withheld from every stage
/// by the settings: the line is proven, runs unasked, the planner reads what it printed, and the
/// turn is told that nothing is written yet.
fn the_line_is_proven(scenario: &str) {
    let (_scratch, work) = workspace(&format!("agent-audited-line-environment-{scenario}"));
    let (asked, result) =
        a_turn_with_result_of(&work, LINE, RunDecision::reject(), |w| trust_of(w, false));
    assert!(
        asked.is_empty(),
        "{scenario}: a line whose grep inherits no variable its entry names was asked about"
    );
    assert!(
        result.contains("notes.txt"),
        "{scenario}: the planner was not shown what the line printed: {result}"
    );
    assert!(
        told_nothing_is_written(&work, LINE),
        "{scenario}: a turn that only read through a proven line was not told to write"
    );
}

/// RUN-12 through an ordinary turn, in the child whose settings withhold
/// `BRAVEBOT_UNRELATED_SETTING`, which it is started with: an approved [`REPORT`] line says whether
/// its stage was started with that name and with `HOME`, in the foreground and as a background
/// job, and the test reads that from the slot the planner was given a reference to. The name is
/// absent and `HOME`, which nothing withholds, is there. Rejects a turn that starts its stages, on
/// either road, with the process's own environment, which the read proof's output alone would not
/// show, since grep prints the same whether or not it is given the name.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_withheld_name_does_not_reach_a_run() {
    assert_eq!(
        std::env::var("BRAVEBOT_UNRELATED_SETTING").as_deref(),
        Ok("1"),
        "the child was not started with the name, so its absence below says nothing"
    );
    let (_scratch, work) = workspace("agent-audited-line-environment-forwarded");
    let mut turned = a_scripted_turn(
        &work,
        vec![
            tool_request("run", &serde_json::json!({ "command": REPORT }).to_string()),
            reply_with("done"),
        ],
        RunDecision::approve(),
        |w| trust_of(w, false),
    );
    let said = turned.bodies.get(1).cloned().expect("the run's result");
    reported_without_the_withheld_name("the foreground", &said, &mut turned);

    // The background road starts its job with the list `run_line` hands it, apart from the two
    // roads above, and its output comes back through `job_output`, quarantined as theirs is.
    let (_scratch, work) = workspace("agent-audited-line-environment-forwarded-job");
    let mut turned = a_scripted_turn(
        &work,
        vec![
            tool_request(
                "run",
                &serde_json::json!({ "command": REPORT, "background": true }).to_string(),
            ),
            tool_request(
                "job_output",
                &serde_json::json!({ "job": "job:1", "wait_seconds": 30, "until_exit": true })
                    .to_string(),
            ),
            reply_with("done"),
        ],
        RunDecision::approve(),
        |w| trust_of(w, false),
    );
    let said = turned.bodies.get(2).cloned().expect("the job's output");
    reported_without_the_withheld_name("a background job", &said, &mut turned);
}

/// What [`REPORT`] printed on `road`, read from the slot the result `said` names: `HOME` reached
/// the stage and `BRAVEBOT_UNRELATED_SETTING` did not. The report carries no value, so a failure
/// shows nothing of the environment the child inherited from the runner.
fn reported_without_the_withheld_name(road: &str, said: &str, turned: &mut mock_model::Turned) {
    let printed = printed_behind(said, turned);
    assert!(
        printed.contains("HOME=present"),
        "{road}: no HOME reached the stage, so the stage was started with no environment to look \
         in: {printed:?}"
    );
    assert!(
        printed.contains("BRAVEBOT_UNRELATED_SETTING=absent"),
        "{road}: a name the settings withhold reached a stage of an ordinary run: {printed:?}"
    );
}

/// A `run` line that says, for `HOME` and for `BRAVEBOT_UNRELATED_SETTING`, whether its stage was
/// started with it, and prints no value: `HOME=present` or `HOME=absent`, and the same for the other.
const REPORT: &str = concat!(
    "sh -c '",
    r#"if [ "${HOME+set}" = set ]; then echo HOME=present; else echo HOME=absent; fi; "#,
    r#"if [ "${BRAVEBOT_UNRELATED_SETTING+set}" = set ]; "#,
    r#"then echo BRAVEBOT_UNRELATED_SETTING=present; "#,
    r#"else echo BRAVEBOT_UNRELATED_SETTING=absent; fi"#,
    "'",
);

/// The case, run in a child started with `GREP_OPTIONS` set: the line is asked about, refused it
/// shows the planner nothing, approved its output reaches the planner as a reference, and the turn
/// counts it as a write tried.
fn the_line_is_not_proven() {
    let (_scratch, work) = workspace("agent-audited-line-environment-case");
    let refused = a_scripted_turn(
        &work,
        vec![
            tool_request("run", &serde_json::json!({ "command": LINE }).to_string()),
            reply_with("done"),
        ],
        RunDecision::reject(),
        |w| trust_of(w, false),
    );
    let result = refused.bodies.get(1).cloned().unwrap_or_default();
    assert_eq!(
        refused.asked.len(),
        1,
        "a line whose grep inherits GREP_OPTIONS ran unasked"
    );
    assert_eq!(
        refused.work.commands, 0,
        "a line the person refused ran anyway"
    );
    assert!(
        !result.contains("notes.txt"),
        "a refused line's output reached the planner: {result}"
    );

    // Approved, the line runs, and what it printed reaches the planner as a reference to a
    // quarantined slot rather than as text: the proof that would have labelled it from `.` is gone.
    // The test reads the slot itself, so a line that failed and left only a diagnostic behind a
    // reference is not taken for one that found the file.
    let mut turned = a_scripted_turn(
        &work,
        vec![
            tool_request("run", &serde_json::json!({ "command": LINE }).to_string()),
            reply_with("done"),
        ],
        RunDecision::approve(),
        |w| trust_of(w, false),
    );
    let approved = turned.bodies.get(1).cloned().unwrap_or_default();
    assert_eq!(
        turned.asked.len(),
        1,
        "the approved line was not asked about"
    );
    assert_eq!(turned.work.commands, 1, "the approved line did not run");
    assert!(
        !turned.work.last_command_failed,
        "the approved line failed, so its reference holds no answer to test"
    );
    // The run result names the slot it hands the planner, and that slot, not merely some slot in
    // the store, has to hold what grep printed.
    let held = printed_behind(&approved, &mut turned);
    assert!(
        held.contains("notes.txt"),
        "the slot the result names does not hold what grep found: {held:?}"
    );
    assert!(
        approved.contains("[ref:"),
        "an approved line whose grep inherits GREP_OPTIONS was not quarantined: {approved}"
    );
    assert!(
        !approved.contains("notes.txt"),
        "an approved line whose grep inherits GREP_OPTIONS showed the planner its output: {approved}"
    );
    assert!(
        !told_nothing_is_written(&work, LINE),
        "a turn that tried a line whose grep inherits GREP_OPTIONS was told nothing is written"
    );
}

/// How long a scenario's child may run before it is stopped and the scenario fails. A scenario runs
/// three or four turns against a local mock, which take well under a second each.
const CHILD_DEADLINE: std::time::Duration = std::time::Duration::from_secs(120);

/// This process's `PATH` with its relative entries left out, so a name resolves to the same file
/// whichever directory it is looked up from.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn absolute_path() -> std::ffi::OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::env::split_paths(&path).filter(|entry| entry.is_absolute()))
        .expect("entries split from PATH join again")
}

/// The first `grep` on `path`, which with absolute entries alone is the same file from any
/// directory. Each entry's `grep` is asked of [`bravebot_agent::programs::find`] by its full path,
/// which takes the same test a lookup on `PATH` takes, so `PATH` is never changed here.
fn find_grep_on(path: &std::ffi::OsStr) -> Option<bravebot_agent::programs::Found> {
    let anywhere = std::env::temp_dir();
    std::env::split_paths(path).find_map(|directory| {
        bravebot_agent::programs::find(directory.join("grep").to_str()?, &anywhere)
    })
}

/// The settings a child's state directory holds: none, or a `run.scrubEnv` that withholds
/// `GREP_OPTIONS` from every stage.
#[derive(Clone, Copy)]
enum Settings {
    Empty,
    WithholdingGrepOptions,
}

/// Runs the child-only test `test` in a child with `GREP_OPTIONS` as `grep_options` says and
/// `settings` in its state directory, and fails with the child's report unless it passed within
/// [`CHILD_DEADLINE`] and said it ran `scenario`. A child still running at the deadline is killed
/// and reaped, and the failure names the scenario.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn in_a_child(
    path: &std::ffi::OsStr,
    test: &str,
    scenario: &str,
    grep_options: Option<&str>,
    settings: Settings,
) {
    // The child writes to files rather than pipes, so it never blocks on a full pipe the parent
    // is not reading, and reading the report after it ends cannot wait on anything.
    let scratch = Scratch::new(&format!(
        "agent-audited-line-environment-{scenario}-report-{}",
        std::process::id()
    ));
    let stdout = scratch.path.join("stdout");
    let stderr = scratch.path.join("stderr");
    // A state directory of the test's own, so a `run.scrubEnv` in the person's settings cannot
    // withhold `GREP_OPTIONS` from the stage and make the case look like the control. It holds
    // only the settings the scenario names.
    let state = scratch.path.join("state");
    std::fs::create_dir_all(&state).expect("state directory");
    if let Settings::WithholdingGrepOptions = settings {
        std::fs::write(
            state.join("settings.json"),
            r#"{"run":{"scrubEnv":["GREP_OPTIONS", "BRAVEBOT_UNRELATED_SETTING"]}}"#,
        )
        .expect("settings");
    }
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let mut command = std::process::Command::new(std::env::current_exe().expect("test binary"));
    command
        .args([
            "--exact",
            test,
            "--ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .env(SCENARIO, scenario)
        .env("BRAVEBOT_HOME", &state)
        .env("PATH", path)
        // Filtering on, as it is by default, so a runner that turned it off does not decide
        // whether the settings withhold a name.
        .env_remove(bravebot_config::env_var::SUBPROCESS_ENV_SCRUB)
        .env("BRAVEBOT_UNRELATED_SETTING", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::fs::File::create(&stdout).expect("stdout file"))
        .stderr(std::fs::File::create(&stderr).expect("stderr file"));
    match grep_options {
        Some(value) => command.env("GREP_OPTIONS", value),
        None => command.env_remove("GREP_OPTIONS"),
    };
    let mut child = command.spawn().expect("child starts");
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("child is waited on") {
            break Some(status);
        }
        if started.elapsed() >= CHILD_DEADLINE {
            // A child that ended between the poll and the kill is reaped by the wait either way.
            child.kill().ok();
            child.wait().ok();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let report = format!(
        "{}{}",
        std::fs::read_to_string(&stdout).unwrap_or_default(),
        std::fs::read_to_string(&stderr).unwrap_or_default()
    );
    assert!(
        status.is_some(),
        "{scenario}: the child ran past {CHILD_DEADLINE:?} and was stopped: {report}"
    );
    assert!(
        status.is_some_and(|status| status.success()),
        "{scenario}: {report}"
    );
    assert!(
        report.contains("1 passed"),
        "{scenario}: the child did not run the test: {report}"
    );
    assert!(
        report.contains(&ran(scenario)),
        "{scenario}: the child passed without running the scenario: {report}"
    );
}

/// The line a child prints once its scenario's assertions have all held.
fn ran(scenario: &str) -> String {
    format!("audited-environment scenario {scenario} ran")
}

/// Whether this process is the child started to run `scenario` with `grep_options`, as
/// [`in_a_child`] starts it. The scenario tests are ignored, so only a run that asks for them
/// starts them, and one whose marker or `GREP_OPTIONS` is not the one the driver sets returns
/// without asserting anything, which the driver test below does not take as the scenario passing.
fn is_the_child_for(scenario: &str, grep_options: Option<&str>) -> bool {
    std::env::var(SCENARIO).as_deref() == Ok(scenario)
        && std::env::var_os("GREP_OPTIONS").as_deref() == grep_options.map(std::ffi::OsStr::new)
}

#[test]
#[ignore = "run as a child process by the test that prepares its environment"]
fn child_where_no_listed_variable_is_inherited() {
    if !is_the_child_for("proven", None) {
        return;
    }
    the_line_is_proven("proven");
    println!("{}", ran("proven"));
}

/// The control again, in a child started with `GREP_OPTIONS` set and its settings withholding it
/// from every stage. A run whose settings do not withhold it is not that child. See the driver.
#[test]
#[ignore = "run as a child process by the test that prepares its environment"]
fn child_where_the_settings_withhold_grep_options() {
    // The driver starts this child with `BRAVEBOT_UNRELATED_SETTING` and with settings that
    // withhold it and `GREP_OPTIONS`. A run that is not given all of that is not this child.
    let withheld = bravebot_config::scrub::withheld();
    if !is_the_child_for("withheld", Some(GREP_OPTIONS))
        || std::env::var("BRAVEBOT_UNRELATED_SETTING").as_deref() != Ok("1")
        || !["GREP_OPTIONS", "BRAVEBOT_UNRELATED_SETTING"]
            .iter()
            .all(|name| withheld.iter().any(|held| held == name))
    {
        return;
    }
    the_line_is_proven("withheld");
    a_withheld_name_does_not_reach_a_run();
    println!("{}", ran("withheld"));
}

#[test]
#[ignore = "run as a child process by the test that prepares its environment"]
fn child_where_grep_inherits_grep_options() {
    if !is_the_child_for("unproven", Some(GREP_OPTIONS)) {
        return;
    }
    the_line_is_not_proven();
    println!("{}", ran("unproven"));
}

/// `grep -rl planted .` over a workspace vouched for whole runs unasked and its answer reaches the
/// planner. With `GREP_OPTIONS` in the environment the same line is asked about, because BSD grep
/// puts the variable in front of its arguments and the audit is of the arguments alone: under
/// `GREP_OPTIONS=-S` the walk follows a link out of the tree the line names. A variable no entry
/// names is the control that keeps the proof. Approved, the line's output reaches the planner as a
/// reference to a quarantined slot and not as text. Rejects a proof read off the line without the
/// environment the program is started with, and a run that drops the proof from the prompt but
/// still labels the output trusted.
///
/// TURN-3 asks the same proof whether a `run` line is a write tried, so the line that reads only
/// leaves the turn told that nothing is written yet, and the same line under `GREP_OPTIONS` counts
/// as a write tried, declined or not, and the turn is not told. Rejects a classification that
/// reads the line without the environment, which would tell a turn that tried a line nothing
/// proves leaves every file alone.
///
/// A stage is started without what `run.scrubEnv` lists, so `GREP_OPTIONS` set in this process and
/// withheld by the settings does not reach grep, and the line is proven as the control is. Rejects
/// a policy told the names of this process's environment without the withheld ones taken out.
///
/// This test always starts every child and checks that each printed that its scenario ran, so no
/// variable it inherits can make it pass without them.
#[test]
fn an_audited_line_inheriting_a_variable_its_entry_names_is_asked_about() {
    // The audit is of the program a name resolves to, and a `grep` that is a link to a file of
    // another name, such as a multicall `busybox`, is never proven whatever it inherits. The test
    // is of the environment, so it needs a `grep` that resolves to a file called `grep`. A
    // relative entry of `PATH` is read under the directory a line runs in, which is a different
    // workspace in each child, so the children are given `PATH`'s absolute entries alone and the
    // `grep` here is looked up in exactly those.
    let path = absolute_path();
    let Some(found) = find_grep_on(&path) else {
        eprintln!("skipped: no grep on PATH");
        return;
    };
    if found.resolved.file_name() != Some(std::ffi::OsStr::new("grep")) {
        eprintln!(
            "skipped: grep on PATH resolves to {}, which the audited table does not prove",
            found.resolved.display()
        );
        return;
    }
    in_a_child(
        &path,
        "child_where_no_listed_variable_is_inherited",
        "proven",
        None,
        Settings::Empty,
    );
    in_a_child(
        &path,
        "child_where_grep_inherits_grep_options",
        "unproven",
        Some(GREP_OPTIONS),
        Settings::Empty,
    );
    in_a_child(
        &path,
        "child_where_the_settings_withhold_grep_options",
        "withheld",
        Some(GREP_OPTIONS),
        Settings::WithholdingGrepOptions,
    );
}
