//! Tests for running a pipeline, against real processes in a real directory.
//!
//! Everything here is about the plumbing rather than the gates: whether stages are chained the way
//! a shell would chain them, whether an argument survives intact, and whether a run that goes
//! wrong comes back with what it produced instead of nothing.

#![allow(clippy::disallowed_methods, reason = "the test names its program")]

use bravebot_agent::exec::{self, ExecError};
use bravebot_agent::interjections::{Arrival, Interjections};
use bravebot_core::cancel::{Cancel, Handoff, JobStop};
use bravebot_core::{Pipeline, Stage};
use std::path::PathBuf;
use std::time::Duration;

#[path = "../test-support/pipelines.rs"]
mod pipelines;

/// [`exec::run_plan_observed`] with no confinement and no notification.
fn run_plan(
    plan: &bravebot_core::command::Plan,
    cancel: &Cancel,
    limit: Duration,
    scratch: Option<&std::path::Path>,
    stdin: Option<&str>,
) -> Result<exec::Ran, ExecError> {
    exec::run_plan_observed(
        plan,
        cancel,
        limit,
        scratch,
        stdin,
        None,
        &bravebot_config::scrub::withheld(),
        &mut |_| Ok(()),
    )
}

/// A scratch directory that removes itself, so tests do not leave state behind.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("bravebot-exec-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        Self { path }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Serialises the tests that set variables, and restores what was there.
///
/// The environment belongs to the process, so two of these running at once would each see the
/// other's values and both would be testing something nobody wrote. The lock is held by the guard,
/// which is why every caller binds it: `let _ = with_env(..)` drops it immediately and takes the
/// variables with it.
static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct EnvGuard {
    restore: Vec<(String, Option<std::ffi::OsString>)>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (name, previous) in &self.restore {
            // SAFETY: single-threaded within the lock this guard holds.
            match previous {
                Some(value) => unsafe { std::env::set_var(name, value) },
                None => unsafe { std::env::remove_var(name) },
            }
        }
    }
}

fn with_env(vars: &[(&str, Option<&str>)]) -> EnvGuard {
    let lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut restore = Vec::new();
    for (name, value) in vars {
        restore.push(((*name).to_string(), std::env::var_os(name)));
        // SAFETY: single-threaded within the lock, and restored when the guard drops.
        match value {
            Some(value) => unsafe { std::env::set_var(name, value) },
            None => unsafe { std::env::remove_var(name) },
        }
    }
    EnvGuard {
        restore,
        _lock: lock,
    }
}

/// Resolve every stage the way the tool does, then run it.
fn run(pipeline: Pipeline, at: &std::path::Path) -> Result<exec::Ran, ExecError> {
    let resolved = resolve_all(&pipeline, at)?;
    run_resolved(&pipeline, &resolved, at)
}

fn resolve_all(
    pipeline: &Pipeline,
    at: &std::path::Path,
) -> Result<Vec<std::path::PathBuf>, ExecError> {
    pipeline
        .stages
        .iter()
        .map(|stage| {
            bravebot_agent::programs::resolve(&stage.program, at).ok_or_else(|| {
                ExecError::NotStarted {
                    program: stage.program.clone(),
                    detail: "not found".to_string(),
                    before: exec::StartedBefore::Nothing,
                }
            })
        })
        .collect()
}

/// Make `name` an executable script in `at`, and return the path it resolved to.
fn script(at: &std::path::Path, name: &str, body: &str) -> PathBuf {
    let path = at.join(name);
    std::fs::write(&path, body).expect("write the script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("make it executable");
    }
    path.canonicalize().expect("canonicalize")
}

/// Runs `attempt`, retrying while it fails because the program is held open for writing.
///
/// A test that writes a program and then runs it races every other test in this binary. Between a
/// sibling thread's fork and its exec the child holds a copy of every descriptor this process had
/// open, and the descriptor [`script`] wrote through is close-on-exec, so it lives until that
/// exec: for that window this process is itself a writer holding the new program open, and
/// `execve` answers `ETXTBSY` for precisely that. The window belongs to whichever thread forked,
/// so there is nothing to close here and nothing to synchronise on, only to wait out. Left
/// unhandled it is an occasional failure in a test that has nothing to do with what it reports.
fn past_text_file_busy<T>(
    mut attempt: impl FnMut() -> Result<T, ExecError>,
) -> Result<T, ExecError> {
    // `ETXTBSY`, 26 on both Linux and macOS, compared as the message the operating system gives
    // it because that string is all `NotStarted` carries.
    let busy = std::io::Error::from_raw_os_error(26).to_string();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let outcome = attempt();
        let held_open =
            matches!(&outcome, Err(ExecError::NotStarted { detail, .. }) if *detail == busy);
        if !held_open || std::time::Instant::now() >= deadline {
            return outcome;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// [`pipelines::run`] for a pipeline already resolved, waiting out a busy program.
fn run_resolved(
    pipeline: &Pipeline,
    resolved: &[PathBuf],
    at: &std::path::Path,
) -> Result<exec::Ran, ExecError> {
    past_text_file_busy(|| pipelines::run(pipeline, resolved, at, &Cancel::new(), None))
}

/// [`pipelines::run_within`], waiting out a busy program.
fn run_within(
    pipeline: &Pipeline,
    resolved: &[PathBuf],
    at: &std::path::Path,
    limit: std::time::Duration,
) -> Result<exec::Ran, ExecError> {
    past_text_file_busy(|| {
        pipelines::run_within(pipeline, resolved, at, &Cancel::new(), limit, None)
    })
}

/// [`pipelines::start`], waiting out a busy program.
fn start(
    pipeline: &Pipeline,
    resolved: &[PathBuf],
    at: &std::path::Path,
) -> Result<exec::Background, ExecError> {
    past_text_file_busy(|| pipelines::start(pipeline, resolved, at, None))
}

#[test]
fn a_single_stage_returns_what_it_printed() {
    let scratch = Scratch::new("single");
    let ran = run(
        Pipeline::new(vec![Stage::new("echo", vec!["hello".into()])]),
        &scratch.path,
    )
    .expect("echo runs");
    assert_eq!(ran.stdout.trim(), "hello");
    assert!(ran.succeeded());
}

/// The reason `run` takes a pipeline rather than a single program: narrowing output has to be a
/// stage, because a pipe character would be a destination nobody approved.
#[test]
fn stages_are_chained_so_one_feeds_the_next() {
    let scratch = Scratch::new("chain");
    let ran = run(
        Pipeline::new(vec![
            Stage::new("printf", vec!["a\nb\nc\n".into()]),
            Stage::new("wc", vec!["-l".into()]),
        ]),
        &scratch.path,
    )
    .expect("the pipeline runs");
    assert_eq!(ran.stdout.trim(), "3");
    assert!(ran.succeeded());
}

/// The property the whole tool rests on. A metacharacter in an argument is one argument, because
/// nothing ever builds a command line for anything to re-parse.
#[test]
fn a_metacharacter_in_an_argument_stays_one_argument() {
    let scratch = Scratch::new("metachar");
    std::fs::write(scratch.path.join("keep.txt"), "still here").unwrap();

    let ran = run(
        Pipeline::new(vec![Stage::new(
            "echo",
            vec!["; rm -rf .".into(), "&& whoami".into(), "$(id)".into()],
        )]),
        &scratch.path,
    )
    .expect("echo runs");

    assert_eq!(ran.stdout.trim(), "; rm -rf . && whoami $(id)");
    assert!(
        scratch.path.join("keep.txt").exists(),
        "a metacharacter was interpreted rather than carried"
    );
}

/// An argument that looks like a redirection is text, not a destination.
#[test]
fn a_redirection_in_an_argument_writes_no_file() {
    let scratch = Scratch::new("redirect");
    let ran = run(
        Pipeline::new(vec![Stage::new(
            "echo",
            vec![">".into(), "written.txt".into()],
        )]),
        &scratch.path,
    )
    .expect("echo runs");
    assert_eq!(ran.stdout.trim(), "> written.txt");
    assert!(
        !scratch.path.join("written.txt").exists(),
        "an argument was treated as a redirection"
    );
}

#[test]
fn a_stage_runs_in_the_directory_it_was_given() {
    let scratch = Scratch::new("cwd");
    let ran = run(
        Pipeline::new(vec![Stage::new("pwd", Vec::new())]),
        &scratch.path,
    )
    .expect("pwd runs");
    // The scratch path may be reached through a symlink, so the tail is what is compared.
    assert!(
        ran.stdout
            .trim()
            .ends_with(&format!("bravebot-exec-{}-cwd", std::process::id())),
        "ran somewhere else: {}",
        ran.stdout.trim()
    );
}

/// A failing stage is reported as failing, and its explanation comes back rather than being
/// dropped. A run that produced something must not come back empty.
#[test]
fn a_failing_stage_reports_its_code_and_its_message() {
    let scratch = Scratch::new("failing");
    let ran = run(
        Pipeline::new(vec![Stage::new("ls", vec!["no-such-file".into()])]),
        &scratch.path,
    )
    .expect("ls runs even when it fails");
    assert!(!ran.succeeded());
    assert_eq!(ran.codes.iter().filter(|code| **code != Some(0)).count(), 1);
    assert!(
        !ran.stderr.is_empty(),
        "a stage explained itself and the explanation was dropped"
    );
}

/// A run that failed put its explanation on standard error, and a reader who cannot tell that
/// explanation from the result concludes that the command worked. Run together, `ls: nosuch: No such
/// file or directory` reads as a line the listing printed.
#[test]
fn standard_error_comes_back_labelled_beside_standard_output() {
    assert_eq!(exec::both_streams("a.txt\n", ""), "a.txt\n");
    assert_eq!(
        exec::both_streams("a.txt\n", "ls: nosuch: No such file or directory\n"),
        "a.txt\nstandard error:\nls: nosuch: No such file or directory\n"
    );
    // A command that printed nothing else is still told which stream it is reading.
    assert_eq!(exec::both_streams("", "boom\n"), "standard error:\nboom\n");
    // A last line with no newline of its own must not run into the label.
    assert_eq!(
        exec::both_streams("a.txt", "boom\n"),
        "a.txt\nstandard error:\nboom\n"
    );
}

/// Backgrounding changes when the planner is told, never what it is told, so the label a waited-for
/// run puts on standard error is on a background run's output too.
#[test]
fn a_background_run_labels_standard_error_as_a_waited_for_one_does() {
    let scratch = Scratch::new("background-stderr");
    let resolved = script(
        &scratch.path,
        "both",
        "#!/bin/sh\necho listing\necho boom >&2\n",
    );

    let pipeline = Pipeline::new(vec![Stage::new("both", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(job.printed(), "listing\nstandard error:\nboom\n");
}

/// The incremental read is the one production takes, for `job_output` and for the wake-up between
/// rounds, so the label has to be on what `since` hands over, and on each delivery that carries
/// standard error: a later one does not repeat the earlier, so a reader of it has no label to look
/// back to.
#[test]
fn what_a_background_run_hands_over_incrementally_labels_each_delivery_of_standard_error() {
    let scratch = Scratch::new("background-since-stderr");
    let looked = scratch.path.join("looked");
    let resolved = script(
        &scratch.path,
        "both",
        &format!(
            "#!/bin/sh\necho out1\necho err1 >&2\nwhile [ ! -e {} ]; do sleep 0.05; done\n\
             echo err2 >&2\n",
            looked.display()
        ),
    );

    let pipeline = Pipeline::new(vec![Stage::new("both", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    let mut seen = exec::Seen::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !(job.printed().contains("out1") && job.printed().contains("err1"))
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(job.since(&mut seen), "out1\nstandard error:\nerr1\n");

    std::fs::write(&looked, "").expect("release the second line");
    until_ended(&mut job);
    assert_eq!(job.since(&mut seen), "standard error:\nerr2\n");
}

/// A shell reports only the last stage, which hides the case that matters: an early stage failing
/// while a later one cheerfully processes the nothing it was handed.
#[test]
fn an_early_stage_failing_makes_the_whole_pipeline_fail() {
    let scratch = Scratch::new("early");
    let ran = run(
        Pipeline::new(vec![
            Stage::new("ls", vec!["no-such-file".into()]),
            Stage::new("wc", vec!["-l".into()]),
        ]),
        &scratch.path,
    )
    .expect("the pipeline runs");
    assert!(
        !ran.succeeded(),
        "an early failure was hidden by a later success"
    );
    assert_eq!(ran.codes.iter().position(|code| *code != Some(0)), Some(0));
}

/// A program that is not installed is a refusal to report, not a panic. The name is safe to say
/// back: argv was endorsed by a person, so it is not something an attacker chose.
#[test]
fn a_program_that_does_not_exist_is_reported_by_name() {
    let scratch = Scratch::new("missing");
    let error = run(
        Pipeline::new(vec![Stage::new(
            "bravebot-no-such-program-anywhere",
            Vec::new(),
        )]),
        &scratch.path,
    )
    .expect_err("a missing program cannot run");
    match error {
        ExecError::NotStarted { program, .. } => {
            assert_eq!(program, "bravebot-no-such-program-anywhere");
        }
        other => panic!("expected NotStarted, got {other:?}"),
    }
}

/// Nothing is typed at a program bravebot started, so a stage that reads stdin gets an empty one.
/// Inheriting the terminal's would hang the turn on input nobody is going to provide.
///
/// The run happens in a child of this test binary whose own stdin holds a line, which is what a
/// terminal is: a spawner that inherited the descriptor would hand `cat` that line, where one run
/// with a closed or `/dev/null` stdin (CI, nextest) could not tell the difference.
#[test]
fn a_stage_that_reads_stdin_is_given_nothing_rather_than_the_terminal() {
    use std::io::Write;
    use std::process::{Command, Stdio};

    const TEST: &str = "a_stage_that_reads_stdin_is_given_nothing_rather_than_the_terminal";
    const CHILD: &str = "BRAVEBOT_TEST_STDIN_CHILD";
    const TYPED: &str = "typed at the terminal";

    if std::env::var_os(CHILD).is_some() {
        let scratch = Scratch::new("stdin-child");
        let ran = run(
            Pipeline::new(vec![Stage::new("cat", Vec::new())]),
            &scratch.path,
        )
        .expect("cat runs and ends");
        assert_eq!(ran.stdout, "", "something was fed in that nobody approved");
        assert!(ran.succeeded());
        return;
    }

    // nosemgrep: rust.lang.security.current-exe.current-exe
    let mut child = Command::new(std::env::current_exe().expect("test binary"))
        .args(["--exact", TEST, "--test-threads=1", "--nocapture"])
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("child starts");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(format!("{TYPED}\n").as_bytes())
        .expect("a line is typed");
    let output = child.wait_with_output().expect("child ends");
    let report = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "a stage was handed the terminal's stdin: {report}"
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the child did not run the test: {report}"
    );
}

/// The weakness this closes: a person approving a run reads the binary, the argv and the
/// directory, so a credential travelling in the environment is granted without having been seen.
/// The signing key has no use in a subprocess, which is doing what somebody approved rather than
/// authenticating as this agent.
#[cfg(unix)]
#[test]
fn this_agents_own_credentials_do_not_reach_a_program_it_runs() {
    let scratch = Scratch::new("scrub");
    let _guard = with_env(&[
        ("SERVICES_KEY_AICHAT", Some("a-live-signing-key")),
        ("BRAVE_SERVICES_KEY_ID", Some("a-live-key-id")),
        (
            "BACKTRACE_SUBMIT_URL",
            Some("https://a-live-token.example/post"),
        ),
        (
            "BRAVEBOT_CLIENT_KEY_PASSPHRASE",
            Some("a-live-client-key-passphrase"),
        ),
    ]);

    // `env` rather than a shell expansion: the point is what the process was handed, and a stage
    // that expanded a variable itself would be testing this crate's argv handling instead.
    let ran = run(
        Pipeline::new(vec![Stage::new("env", Vec::new())]),
        &scratch.path,
    )
    .expect("env runs");

    assert!(ran.succeeded());
    assert!(
        !ran.stdout.contains("a-live-signing-key"),
        "the signing key reached a program the planner chose"
    );
    assert!(
        !ran.stdout.contains("a-live-key-id"),
        "the key id reached a program the planner chose"
    );
    assert!(
        !ran.stdout.contains("a-live-token.example"),
        "the crash report address reached a program the planner chose"
    );
    assert!(
        !ran.stdout.contains("a-live-client-key-passphrase"),
        "the client-key passphrase reached a program the planner chose"
    );
}

/// RUN-12: a line a person typed keeps the whole environment, and the same variables are removed
/// from the program the planner chose. An implementation that scrubbed the typed line as well, or
/// one that scrubbed neither, passes every test of the planner's path alone.
///
/// The planner's run goes first, in the same environment, so the typed line's output holding the
/// values means they were handed over and not that the withheld set was empty.
#[cfg(unix)]
#[test]
fn a_line_a_person_typed_keeps_the_credentials_a_program_the_planner_chose_loses() {
    let scratch = Scratch::new("scrub-typed");
    let _guard = with_env(&[
        ("SERVICES_KEY_AICHAT", Some("a-live-signing-key")),
        ("BRAVE_SERVICES_KEY_ID", Some("a-live-key-id")),
        (
            "BACKTRACE_SUBMIT_URL",
            Some("https://a-live-token.example/post"),
        ),
        ("BRAVEBOT_SUBPROCESS_ENV_SCRUB", None),
    ]);

    let planned = run(
        Pipeline::new(vec![Stage::new("env", Vec::new())]),
        &scratch.path,
    )
    .expect("env runs");
    assert!(planned.succeeded());
    for value in [
        "a-live-signing-key",
        "a-live-key-id",
        "a-live-token.example",
    ] {
        assert!(
            !planned.stdout.contains(value),
            "{value} reached a program the planner chose, so the typed line below proves nothing"
        );
    }

    let typed = bravebot_agent::shell::run("env", &scratch.path, &Cancel::new())
        .expect("the typed line runs");
    assert!(typed.succeeded());
    for (name, value) in [
        ("SERVICES_KEY_AICHAT", "a-live-signing-key"),
        ("BRAVE_SERVICES_KEY_ID", "a-live-key-id"),
        ("BACKTRACE_SUBMIT_URL", "https://a-live-token.example/post"),
    ] {
        assert!(
            typed.stdout.contains(&format!("{name}={value}")),
            "{name} was removed from a line the person typed"
        );
    }
}

/// The variables a provider block names are withheld from the planner's program and kept for a
/// line a person typed. An implementation that applied the settings-derived names to the typed
/// line, while keeping the fixed ones, passes the test above.
#[cfg(unix)]
#[test]
fn a_line_a_person_typed_keeps_a_gateways_environment_token_the_planner_loses() {
    let scratch = Scratch::new("scrub-typed-gateway");
    let _guard = with_a_gateway_token(&scratch);

    let planned = run(
        Pipeline::new(vec![Stage::new("env", Vec::new())]),
        &scratch.path,
    )
    .expect("env runs");
    assert!(planned.succeeded());
    for value in ["a-live-gateway-token", "a-live-fallback-token"] {
        assert!(
            !planned.stdout.contains(value),
            "{value} reached a program the planner chose, so the typed line below proves nothing"
        );
    }

    let typed = bravebot_agent::shell::run("env", &scratch.path, &Cancel::new())
        .expect("the typed line runs");
    assert!(typed.succeeded());
    for line in [
        "ACME_GATEWAY_TOKEN=a-live-gateway-token",
        "ACME_GATEWAY_FALLBACK=a-live-fallback-token",
    ] {
        assert!(
            typed.stdout.lines().any(|printed| printed == line),
            "{line} was removed from a line the person typed"
        );
    }
}

/// A home directory whose settings declare a gateway that reads its token from a variable no
/// built-in list names, with the variable set to a live-looking value.
///
/// `HOME` is pointed at the scratch directory so the block is the one the program under test loads,
/// and the name is deliberately not `OPENROUTER_API_KEY`: a withheld set that happened to list the
/// well-known gateways would pass with that one.
#[cfg(unix)]
fn with_a_gateway_token(scratch: &Scratch) -> EnvGuard {
    with_a_gateway_token_and(scratch, &[])
}

/// [`with_a_gateway_token`], with `more` variables set under the same lock, since a second
/// [`with_env`] would wait on the lock the first still holds.
#[cfg(unix)]
fn with_a_gateway_token_and(scratch: &Scratch, more: &[(&str, Option<&str>)]) -> EnvGuard {
    let home = scratch.path.join("home");
    std::fs::create_dir_all(home.join(".bravebot")).expect("create the home");
    std::fs::write(
        home.join(".bravebot").join("settings.json"),
        r#"{"provider": {"acme": {
            "options": {"baseURL": "https://gateway.acme.invalid/v1"},
            "env": ["ACME_GATEWAY_TOKEN", "ACME_GATEWAY_FALLBACK"]
        }}}"#,
    )
    .expect("write the settings");
    let mut vars = vec![
        ("HOME", Some(home.to_str().expect("a path"))),
        ("BRAVEBOT_HOME", None),
        ("ACME_GATEWAY_TOKEN", Some("a-live-gateway-token")),
        ("ACME_GATEWAY_FALLBACK", Some("a-live-fallback-token")),
        ("BRAVEBOT_SUBPROCESS_ENV_SCRUB", None),
    ];
    vars.extend_from_slice(more);
    with_env(&vars)
}

/// The request the withheld variable is for still carries it: it is withheld from the programs this
/// agent starts, and the agent reads it from its own environment.
#[cfg(unix)]
fn the_gateway_still_authenticates() {
    use bravebot_config::provider::Credential;
    let settings = bravebot_config::Settings::load();
    let acme = settings
        .providers()
        .iter()
        .find(|provider| provider.id == "acme")
        .expect("the block was read");
    match acme.credential(|name| std::env::var(name).ok()) {
        Credential::Token(token) => assert_eq!(token.expose(), "a-live-gateway-token"),
        _ => panic!("the gateway lost its token, so withholding it broke the request"),
    }
}

/// RUN-12: the variables a provider block names are withheld from a program the planner chose,
/// every one the block lists, and the gateway still authenticates.
#[cfg(unix)]
#[test]
fn a_gateways_environment_token_does_not_reach_a_program_it_runs() {
    let scratch = Scratch::new("scrub-gateway");
    let _guard = with_a_gateway_token(&scratch);

    let ran = run(
        Pipeline::new(vec![Stage::new("env", Vec::new())]),
        &scratch.path,
    )
    .expect("env runs");

    assert!(ran.succeeded());
    assert!(
        !ran.stdout.contains("a-live-gateway-token"),
        "the gateway's token reached a program the planner chose"
    );
    assert!(
        !ran.stdout.contains("a-live-fallback-token"),
        "only the first variable the block lists was withheld"
    );
    the_gateway_still_authenticates();
}

/// A later stage is as reachable as the first.
#[cfg(unix)]
#[test]
fn no_stage_of_a_pipeline_sees_a_gateways_environment_token() {
    let scratch = Scratch::new("scrub-gateway-stages");
    let _guard = with_a_gateway_token(&scratch);

    let ran = run(
        Pipeline::new(vec![
            Stage::new("true", Vec::new()),
            Stage::new("env", Vec::new()),
        ]),
        &scratch.path,
    )
    .expect("the pipeline runs");

    assert!(
        !ran.stdout.contains("a-live-gateway-token"),
        "a later stage was handed the gateway's token"
    );
}

/// RUN-12: an assignment in front of a program does not bring a withheld name back. The line is
/// the planner's, so a name it assigns is not one the person chose to hand over, whether the name
/// is the one this process holds or another the block lists. The regression it rejects: removing
/// the names before the line's assignments are applied, which hands the assigned value on.
#[cfg(unix)]
#[test]
fn a_steps_own_assignment_of_a_withheld_name_does_not_reach_that_step() {
    let scratch = Scratch::new("scrub-gateway-assigned");
    let _guard = with_a_gateway_token(&scratch);

    let ran = line(
        "ACME_GATEWAY_TOKEN=the-lines-own ACME_GATEWAY_FALLBACK=also env",
        &scratch.path,
    );

    assert!(ran.succeeded(), "{}", ran.stdout);
    for name in ["ACME_GATEWAY_TOKEN", "ACME_GATEWAY_FALLBACK"] {
        assert_eq!(
            value_of(&ran.stdout, name),
            None,
            "an assignment of {name} reached the program: {}",
            ran.stdout
        );
    }
    assert!(
        !ran.stdout.contains("a-live-gateway-token"),
        "the value this process holds reached the program"
    );
}

/// RUN-12 and CMDLINE-8: every step of a line is started without the names its caller worked
/// out for the line, the list the policy judged the line with, and not a list read again from the
/// settings as each step starts. A list that withholds `BRAVEBOT_ONLY_THE_CALLERS` and the settings
/// do not, and one that leaves the settings' `ACME_GATEWAY_TOKEN` alone, are each applied as given,
/// in the foreground, on the road a line that may be moved to the background takes, and in a
/// background job. Rejects a step that reads the settings for itself,
/// which a settings file edited while the line runs would make differ from what was judged.
#[cfg(unix)]
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn every_step_is_started_without_the_names_its_caller_gave_for_the_line() {
    let scratch = Scratch::new("withheld-given-for-the-line");
    let _guard = with_a_gateway_token_and(&scratch, &[("BRAVEBOT_ONLY_THE_CALLERS", Some("held"))]);
    let resolved = script(&scratch.path, "show-env", "#!/bin/sh\nenv\n");
    let pipeline = Pipeline::new(vec![Stage::new("show-env", Vec::new())]);
    let steps = pipelines::steps_of(&pipeline, std::slice::from_ref(&resolved)).expect("the steps");
    let given = vec!["BRAVEBOT_ONLY_THE_CALLERS".to_string()];
    assert!(
        bravebot_config::scrub::withheld()
            .iter()
            .any(|name| name == "ACME_GATEWAY_TOKEN"),
        "the settings do not withhold the gateway's token, so the list given differs in nothing"
    );
    let plan = bravebot_core::command::Plan {
        line: String::new(),
        directory: scratch.path.clone(),
        steps: bravebot_core::command::Steps::Pipeline(steps.clone()),
        writes: Vec::new(),
        reads: Vec::new(),
        stdin: None,
    };
    let ran = past_text_file_busy(|| {
        exec::run_plan_observed(
            &plan,
            &Cancel::new(),
            exec::LIMIT,
            None,
            None,
            None,
            &given,
            &mut |_| Ok(()),
        )
    })
    .expect("it runs");
    // The road a line that may be moved to the background takes, waited for to its end here.
    let waited = past_text_file_busy(|| {
        exec::run_plan_movable(
            &plan,
            &Cancel::new(),
            &Handoff::new(),
            exec::LIMIT,
            None,
            None,
            &given,
        )
    })
    .expect("it runs");
    let movable = match waited {
        exec::Waited::Ran(ran) => ran.stdout,
        exec::Waited::Moved(_) => String::new(),
    };
    let mut job = past_text_file_busy(|| {
        exec::start_steps_within(
            &steps,
            &scratch.path,
            None,
            None,
            &given,
            &Cancel::new(),
            exec::LIMIT,
        )
    })
    .expect("it starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(job.ended(), "the job did not end within 5 s");
    for (whose, printed) in [
        ("the foreground", ran.stdout),
        ("a movable line", movable),
        ("a job", job.printed()),
    ] {
        assert_eq!(
            value_of(&printed, "BRAVEBOT_ONLY_THE_CALLERS"),
            None,
            "{whose}: a name the line's list withholds reached the step"
        );
        assert_eq!(
            value_of(&printed, "ACME_GATEWAY_TOKEN").as_deref(),
            Some("a-live-gateway-token"),
            "{whose}: a name the line's list does not hold was withheld from the settings read again"
        );
    }
}

/// The same for a background job, which starts its own commands.
#[cfg(unix)]
#[test]
fn a_background_steps_own_assignment_of_a_withheld_name_does_not_reach_that_step() {
    let scratch = Scratch::new("scrub-gateway-background-assigned");
    let _guard = with_a_gateway_token(&scratch);
    let resolved = script(&scratch.path, "show-env", "#!/bin/sh\nenv\n");
    let pipeline = Pipeline::new(vec![Stage::new("show-env", Vec::new())]);
    let mut steps = pipelines::steps_of(&pipeline, &[resolved]).expect("the steps");
    steps[0].environment = vec![("ACME_GATEWAY_TOKEN".into(), "the-lines-own".into())];

    let mut job = past_text_file_busy(|| pipelines::start_steps(&steps, &scratch.path, None, None))
        .expect("it starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let printed = job.printed();
    assert!(
        printed.contains("PATH="),
        "the job printed no environment at all: {printed}"
    );
    assert_eq!(
        value_of(&printed, "ACME_GATEWAY_TOKEN"),
        None,
        "an assignment of a withheld name reached a background job: {printed}"
    );
}

/// The background path starts its own command, so the foreground test says nothing about it.
#[cfg(unix)]
#[test]
fn a_background_job_is_not_handed_a_gateways_environment_token() {
    let scratch = Scratch::new("scrub-gateway-background");
    let _guard = with_a_gateway_token(&scratch);
    let resolved = script(
        &scratch.path,
        "show-env",
        "#!/bin/sh
env
",
    );

    let pipeline = Pipeline::new(vec![Stage::new("show-env", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let printed = job.printed();
    assert!(job.ended(), "the job never ended");
    assert!(
        printed.contains("PATH="),
        "the job printed no environment at all: {printed}"
    );
    assert!(
        !printed.contains("a-live-gateway-token") && !printed.contains("a-live-fallback-token"),
        "a background job was handed a gateway's token"
    );
    the_gateway_still_authenticates();
}

/// A variable no provider block names is the person's own and still reaches the program, so the
/// set is read from the configuration rather than widened to anything token-shaped.
#[cfg(unix)]
#[test]
fn a_variable_no_provider_block_names_still_reaches_a_program() {
    let scratch = Scratch::new("scrub-gateway-unnamed");
    let _guard = with_a_gateway_token(&scratch);
    // SAFETY: the guard above holds ENV_LOCK, and the variable is removed again below.
    unsafe { std::env::set_var("OPENROUTER_API_KEY", "a-key-no-block-reads") };

    let ran = run(
        Pipeline::new(vec![Stage::new("env", Vec::new())]),
        &scratch.path,
    )
    .expect("env runs");
    // SAFETY: as above, before the assertion so a failure cannot leave it set.
    unsafe { std::env::remove_var("OPENROUTER_API_KEY") };

    assert!(
        ran.stdout.contains("a-key-no-block-reads"),
        "a variable no block names was withheld"
    );
}

/// A home directory whose settings name the variables the web search key is read from, with each
/// set to a live-looking value, and a variable of the same family that no setting names.
///
/// The names are not a gateway's, so a withheld set built from the provider blocks alone passes
/// none of the tests below.
#[cfg(unix)]
fn with_a_search_key_variable(scratch: &Scratch) -> EnvGuard {
    let home = scratch.path.join("home");
    std::fs::create_dir_all(home.join(".bravebot")).expect("create the home");
    std::fs::write(
        home.join(".bravebot").join("settings.json"),
        r#"{"webSearch": {"env": ["SEARCH_KEY_FIRST", "SEARCH_KEY_SECOND"]}}"#,
    )
    .expect("write the settings");
    with_env(&[
        ("HOME", Some(home.to_str().expect("a path"))),
        ("BRAVEBOT_HOME", None),
        ("SEARCH_KEY_FIRST", Some("a-live-search-key")),
        ("SEARCH_KEY_SECOND", Some("a-live-second-search-key")),
        ("SEARCH_KEY_UNNAMED", Some("a-search-key-no-setting-names")),
        ("BRAVEBOT_SUBPROCESS_ENV_SCRUB", None),
    ])
}

/// RUN-12: every variable `webSearch.env` names is withheld from a program the planner chose, in
/// the first stage and a later one, and a variable of the same family that the setting does not
/// name still reaches it. The faults this rejects are withholding only the first name the list
/// holds, leaving the search key in the environment of every program a turn starts, and widening
/// the set to every variable that looks like a key.
#[cfg(unix)]
#[test]
fn a_variable_web_search_env_names_does_not_reach_a_program_it_runs() {
    let scratch = Scratch::new("scrub-web-search");
    let _guard = with_a_search_key_variable(&scratch);

    let ran = run(
        Pipeline::new(vec![
            Stage::new("true", Vec::new()),
            Stage::new("env", Vec::new()),
        ]),
        &scratch.path,
    )
    .expect("the pipeline runs");

    assert!(ran.succeeded());
    assert!(
        !ran.stdout.contains("a-live-search-key"),
        "the search key reached a program the planner chose"
    );
    assert!(
        !ran.stdout.contains("a-live-second-search-key"),
        "only the first variable the setting lists was withheld"
    );
    assert!(
        ran.stdout.contains("a-search-key-no-setting-names"),
        "a variable the setting does not name was withheld"
    );
}

/// RUN-12: an assignment in front of a program does not bring a search key's variable back, for the
/// reason it does not bring a gateway's. The fault this rejects is removing the names before the
/// line's own assignments are applied.
#[cfg(unix)]
#[test]
fn a_steps_own_assignment_of_a_search_key_variable_does_not_reach_that_step() {
    let scratch = Scratch::new("scrub-web-search-assigned");
    let _guard = with_a_search_key_variable(&scratch);

    let ran = line("SEARCH_KEY_FIRST=the-lines-own env", &scratch.path);

    assert!(ran.succeeded(), "{}", ran.stdout);
    assert_eq!(
        value_of(&ran.stdout, "SEARCH_KEY_FIRST"),
        None,
        "an assignment of a search key's variable reached the program: {}",
        ran.stdout
    );
}

/// The escape hatch restores a gateway's variable along with the signing key.
#[cfg(unix)]
#[test]
fn switching_the_filtering_off_restores_a_gateways_environment_token() {
    let scratch = Scratch::new("scrub-gateway-off");
    let _guard = with_a_gateway_token(&scratch);
    // SAFETY: the guard above holds ENV_LOCK, and the previous value is restored below.
    unsafe { std::env::set_var("BRAVEBOT_SUBPROCESS_ENV_SCRUB", "0") };

    let ran = run(
        Pipeline::new(vec![Stage::new("env", Vec::new())]),
        &scratch.path,
    )
    .expect("env runs");

    // SAFETY: as above; the guard recorded the variable as absent, so it removes it again, but
    // it is removed here first so a failed assertion cannot leave it set for the next test.
    unsafe { std::env::remove_var("BRAVEBOT_SUBPROCESS_ENV_SCRUB") };
    assert!(
        ran.stdout.contains("a-live-gateway-token"),
        "`0` did not restore a gateway's variable"
    );
}

/// Every stage, not only the first. A credential is as reachable from the middle of a pipeline as
/// from the front, so one stage spared would be the whole of the hole.
#[cfg(unix)]
#[test]
fn no_stage_of_a_pipeline_sees_this_agents_credentials() {
    let scratch = Scratch::new("scrub-stages");
    let _guard = with_env(&[("SERVICES_KEY_AICHAT", Some("a-live-signing-key"))]);

    // The first stage prints nothing of interest; the second is the one being asked. `env` in a
    // later position is the case a middle stage represents.
    let ran = run(
        Pipeline::new(vec![
            Stage::new("true", Vec::new()),
            Stage::new("env", Vec::new()),
        ]),
        &scratch.path,
    )
    .expect("the pipeline runs");

    assert!(
        !ran.stdout.contains("a-live-signing-key"),
        "a later stage was handed the signing key"
    );
}

/// The user's own environment is left alone. `run aws s3 ls` and `run gh pr list` are ordinary
/// requests, and a filter matching names cannot tell one of those from an exfiltration, so what
/// holds here is narrow and exact rather than broad and approximate.
#[cfg(unix)]
#[test]
fn the_users_own_environment_still_reaches_a_program() {
    let scratch = Scratch::new("scrub-keeps");
    let _guard = with_env(&[
        ("AWS_PROFILE", Some("some-profile")),
        ("GITHUB_TOKEN", Some("a-github-token")),
    ]);

    let ran = run(
        Pipeline::new(vec![Stage::new("env", Vec::new())]),
        &scratch.path,
    )
    .expect("env runs");

    assert!(
        ran.stdout.contains("some-profile"),
        "AWS_PROFILE was withheld, so `run aws s3 ls` would stop working"
    );
    assert!(
        ran.stdout.contains("a-github-token"),
        "GITHUB_TOKEN was withheld, so `run gh pr list` would stop working"
    );
}

/// A program still needs the plumbing its caller had. Clearing the environment and allowing a set
/// back in would break the promise `run` makes about `git push`, which needs `HOME` to find
/// `~/.ssh`, so the environment is inherited less the credentials rather than rebuilt.
#[cfg(unix)]
#[test]
fn the_plumbing_a_program_needs_is_still_inherited() {
    let scratch = Scratch::new("scrub-plumbing");
    let ran = run(
        Pipeline::new(vec![Stage::new("env", Vec::new())]),
        &scratch.path,
    )
    .expect("env runs");

    for name in ["PATH=", "HOME="] {
        assert!(
            ran.stdout.contains(name),
            "{name} was withheld, so a program that needs it would fail"
        );
    }
}

/// The escape hatch, for a setup that turns out to need one of the names. Only the documented
/// spelling works: a credential reaching every subprocess is not a thing to switch off by a
/// near-miss like `false` or `off`.
#[cfg(unix)]
#[test]
fn the_filtering_can_be_switched_off_by_its_documented_spelling_only() {
    let scratch = Scratch::new("scrub-off");

    {
        let _guard = with_env(&[
            ("SERVICES_KEY_AICHAT", Some("a-live-signing-key")),
            ("BRAVEBOT_SUBPROCESS_ENV_SCRUB", Some("0")),
        ]);
        let ran = run(
            Pipeline::new(vec![Stage::new("env", Vec::new())]),
            &scratch.path,
        )
        .expect("env runs");
        assert!(
            ran.stdout.contains("a-live-signing-key"),
            "`0` did not restore inheritance, so the escape hatch does not work"
        );
    }

    for spelling in ["false", "off", "no", ""] {
        let _guard = with_env(&[
            ("SERVICES_KEY_AICHAT", Some("a-live-signing-key")),
            ("BRAVEBOT_SUBPROCESS_ENV_SCRUB", Some(spelling)),
        ]);
        let ran = run(
            Pipeline::new(vec![Stage::new("env", Vec::new())]),
            &scratch.path,
        )
        .expect("env runs");
        assert!(
            !ran.stdout.contains("a-live-signing-key"),
            "{spelling:?} switched the filtering off, and only `0` may"
        );
    }
}

/// A user who changes their mind does not wait out a slow program, and the program does not
/// survive the decision.
#[test]
fn cancelling_stops_a_running_pipeline() {
    let scratch = Scratch::new("cancel");
    let cancel = Cancel::new();
    let flag = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        flag.cancel();
    });

    let pipeline = Pipeline::new(vec![Stage::new("sleep", vec!["30".into()])]);
    let resolved = resolve_all(&pipeline, &scratch.path).expect("sleep is installed");
    let started = std::time::Instant::now();
    let error =
        pipelines::run(&pipeline, &resolved, &scratch.path, &cancel, None).expect_err("cancelled");
    assert!(matches!(error, ExecError::Cancelled));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "cancelling did not stop the pipeline promptly"
    );
}

/// More output than a pipe buffer holds must not deadlock. The stages are chained by descriptor
/// and stderr is drained on its own thread precisely so this case works.
#[test]
fn a_large_result_does_not_deadlock() {
    let scratch = Scratch::new("large");
    let ran = run(
        Pipeline::new(vec![
            Stage::new("yes", vec!["padding-line".into()]),
            Stage::new("head", vec!["-n".into(), "200000".into()]),
            Stage::new("wc", vec!["-l".into()]),
        ]),
        &scratch.path,
    )
    .expect("the pipeline runs");
    assert_eq!(ran.stdout.trim(), "200000");
}

/// What executes is the path that was resolved, not the name. Resolving again at spawn time would
/// leave a window in which `$PATH` changed and something other than what was approved ran.
#[test]
fn a_stage_runs_the_binary_it_was_resolved_to() {
    let scratch = Scratch::new("resolved");
    let shadow = [script(&scratch.path, "echo", "#!/bin/sh\necho shadowed\n")];

    // The pipeline says `echo`, but the resolution handed over the shadow. What runs is the
    // resolution.
    let pipeline = Pipeline::new(vec![Stage::new("echo", vec!["ignored".into()])]);
    let ran = run_resolved(&pipeline, &shadow, &scratch.path).expect("the resolved program runs");
    assert_eq!(ran.stdout.trim(), "shadowed");
}

/// A pipeline whose stages were not all resolved does not run. Spawning by name for the remainder
/// would be running something nobody resolved and nobody approved.
#[test]
fn a_pipeline_with_missing_resolutions_does_not_run() {
    let scratch = Scratch::new("unresolved");
    let pipeline = Pipeline::new(vec![
        Stage::new("echo", vec!["a".into()]),
        Stage::new("wc", vec!["-l".into()]),
    ]);
    let error = pipelines::run(&pipeline, &[], &scratch.path, &Cancel::new(), None)
        .expect_err("nothing runs without a resolution per stage");
    assert!(matches!(error, ExecError::Io(_)));
}

/// The case a server is: a program that prints, then keeps running. It is stopped at the limit,
/// but what it printed first is the whole account of what happened, and returning nothing left a
/// caller unable to tell a program that hung from one that was doing exactly what was asked.
#[test]
fn a_pipeline_stopped_at_the_limit_still_returns_what_it_printed() {
    let scratch = Scratch::new("stopped");
    // Prints a line, then outlasts the limit, which is the shape of `http.server` and every other
    // thing asked to serve something.
    let resolved = [script(
        &scratch.path,
        "serve",
        "#!/bin/sh\necho listening\nsleep 30\n",
    )];

    let pipeline = Pipeline::new(vec![Stage::new("serve", Vec::new())]);

    // The limit is found rather than named. What is under test is what a stop keeps, and that is
    // a different question from how long a loaded machine takes to start a process and print a
    // line: a fixed three seconds passed on an idle machine and failed during a compile, which
    // is a test reporting the load rather than the behaviour.
    //
    // A deadline that arrived before the first line comes back with nothing on stdout, and that
    // is the only outcome given more room. Every assertion below is the same whichever limit
    // produced the run, so a stop that genuinely threw the output away fails them at every limit
    // and this only spends longer arriving at the same answer.
    let mut limit = std::time::Duration::from_secs(2);
    let (ran, took) = loop {
        let started = std::time::Instant::now();
        let ran = run_within(&pipeline, &resolved, &scratch.path, limit)
            .expect("a pipeline that outstays the limit is stopped, not an error");
        let took = started.elapsed();

        if !ran.stdout.trim().is_empty() || limit >= std::time::Duration::from_secs(16) {
            break (ran, took);
        }
        limit *= 2;
    };

    assert_eq!(
        ran.stdout.trim(),
        "listening",
        "what it printed before it was killed was thrown away"
    );
    assert!(ran.stopped.is_some(), "the stop was not reported");
    assert!(
        !ran.succeeded(),
        "a pipeline that had to be killed did not succeed"
    );
    // Against the limit that ran rather than a fixed ten seconds, which was that same limit plus
    // the drain grace and room to spare. The drain is what this is watching: a run that comes
    // back long after its deadline is one that waited on a pipe somebody was still holding.
    assert!(
        took < limit + std::time::Duration::from_secs(7),
        "the drain outlived the pipeline it was draining"
    );
}

/// A pipeline that ends by itself is not marked stopped, so a caller can tell the two apart
/// without reading a byte of what was printed.
#[test]
fn a_pipeline_that_ends_by_itself_is_not_marked_stopped() {
    let scratch = Scratch::new("unstopped");
    let ran = run(
        Pipeline::new(vec![Stage::new("echo", vec!["done".into()])]),
        &scratch.path,
    )
    .expect("echo runs");
    assert!(ran.stopped.is_none());
    assert!(ran.succeeded());
}

/// A grandchild that left the stage's process group holds the write end of the pipe after the stage
/// is killed, so the drain cannot be joined: it would wait on a process nobody is waiting for. The
/// run must come back within the grace regardless. Job control puts the background `sleep` in a
/// group of its own, which is what a program that daemonises does, and one left in the stage's
/// group would be ended with it and never hold the pipe at all.
#[test]
fn a_grandchild_holding_the_pipe_does_not_hang_the_run() {
    let scratch = Scratch::new("grandchild");
    let resolved = [script(
        &scratch.path,
        "detach",
        "#!/usr/bin/env bash\nset -m\nsleep 10 &\necho started\nsleep 10\n",
    )];

    let pipeline = Pipeline::new(vec![Stage::new("detach", Vec::new())]);
    let started = std::time::Instant::now();
    let ran = run_within(
        &pipeline,
        &resolved,
        &scratch.path,
        std::time::Duration::from_millis(400),
    )
    .expect("stopped rather than failed");
    assert!(ran.stopped.is_some());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "the run hung on a pipe a grandchild was holding open"
    );
}

/// Shell defining `count`, which counts into `beat` for as long as it runs. A program that is
/// still running is told from one that was ended by the count: a process that is gone can be a
/// zombie nobody has collected, and a count that has stopped moving cannot be one.
#[cfg(unix)]
const COUNTING: &str = "count() { i=0; while :; do i=$((i+1)); echo $i > beat.tmp; mv beat.tmp beat; sleep 0.05; done; }\n\
                        waiting_for_the_count() { while [ ! -f beat ]; do sleep 0.02; done; }\n";

/// [`run_within`] on a thread of its own, so a stop that never ends a stage fails the test instead
/// of holding the suite open.
#[cfg(unix)]
fn stopped_within(
    pipeline: &Pipeline,
    resolved: &[PathBuf],
    at: &std::path::Path,
    limit: Duration,
) -> exec::Ran {
    let (sender, receiver) = std::sync::mpsc::channel();
    let (pipeline, resolved, at) = (pipeline.clone(), resolved.to_vec(), at.to_path_buf());
    std::thread::spawn(move || {
        let _ = sender.send(run_within(&pipeline, &resolved, &at, limit));
    });
    receiver
        .recv_timeout(limit + Duration::from_secs(30))
        .expect("a run that outstayed its limit never came back")
        .expect("a pipeline that outstays the limit is stopped, not an error")
}

/// Runs `body` as one stage and stops it at the limit, once it has printed `ready`.
///
/// The limit is found by trying, for the reason the test above it does. What is under test is what
/// a stop does to a stage that is set up, and how long a loaded machine takes to set one up is a
/// different question. A stage stopped before it printed `ready` is run again with twice the
/// limit. Every assertion that follows is the same whichever limit produced the run.
#[cfg(unix)]
fn stopped_once_ready(at: &std::path::Path, body: &str) -> exec::Ran {
    let resolved = [script(at, "stage", body)];
    let pipeline = Pipeline::new(vec![Stage::new("stage", Vec::new())]);
    let mut limit = Duration::from_secs(1);
    loop {
        for leftover in ["beat", "beat.tmp", "held", "cleaned", "child-ready"] {
            let _ = std::fs::remove_file(at.join(leftover));
        }
        let ran = stopped_within(&pipeline, &resolved, at, limit);
        if ran.stdout.contains("ready") {
            return ran;
        }
        assert!(
            limit < Duration::from_secs(16),
            "the stage never became ready: {:?}",
            ran.stdout
        );
        limit *= 2;
    }
}

/// What the program counting into `beat` has counted to, or 0 before it has started.
#[cfg(unix)]
fn counted_to(at: &std::path::Path) -> u64 {
    std::fs::read_to_string(at.join("beat"))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

/// Whether nothing is counting into `beat` any more.
///
/// Looked at twice, half a second apart and after a pause that lets a count already under way
/// finish: a program that is still running counts every fraction of a second.
#[cfg(unix)]
fn nothing_is_counting(at: &std::path::Path) -> bool {
    std::thread::sleep(Duration::from_millis(200));
    let before = counted_to(at);
    std::thread::sleep(Duration::from_millis(500));
    counted_to(at) == before
}

/// Whether the program counting into `beat` is still running, seen by its count moving.
///
/// Waits until the count moves, so a machine that stalls the program for a while is not read as the
/// program having ended.
#[cfg(unix)]
fn still_counting(at: &std::path::Path) -> bool {
    let before = counted_to(at);
    let waiting = std::time::Instant::now();
    while waiting.elapsed() < Duration::from_secs(20) {
        if counted_to(at) != before {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// A program the stage runs that stops itself the way a terminal stops a background job: the
/// stage writes its number, and `ready`, and then stops. It ends on `SIGTERM` and says so in a
/// file, so a test can tell an end that was asked for from a kill.
#[cfg(unix)]
const STOPS_ITSELF: &str = "#!/bin/sh\ntrap 'echo term > termed; exit 143' TERM\necho $$ > pid\necho ready\nkill -STOP $$\nsleep 30\n";

/// Whether the process whose number `at/pid` holds still exists.
#[cfg(unix)]
fn stage_exists(at: &std::path::Path) -> bool {
    let number: i32 = std::fs::read_to_string(at.join("pid"))
        .expect("the stage wrote its number")
        .trim()
        .parse()
        .expect("a number");
    let pid = rustix::process::Pid::from_raw(number).expect("a process number");
    rustix::process::test_kill_process(pid).is_ok()
}

/// A stage stopped by a signal runs nothing and exits nothing, so a limit that waited for it would
/// report it as running until the deadline. It is reported as stopped by the signal as soon as it
/// is found so, ended, and the run comes back long before its limit (RUN-17).
///
/// Rejects a wait loop that only watches for exits and the deadline: the run would come back at
/// the limit, with `stopped_by_signal` unset.
#[cfg(unix)]
#[test]
fn a_stage_stopped_by_a_signal_is_reported_as_stopped_and_ended_before_the_limit() {
    let scratch = Scratch::new("stopped-by-signal");
    let resolved = [script(&scratch.path, "stage", STOPS_ITSELF)];
    let pipeline = Pipeline::new(vec![Stage::new("stage", Vec::new())]);
    let limit = Duration::from_secs(60);

    let started = std::time::Instant::now();
    let ran = stopped_within(&pipeline, &resolved, &scratch.path, limit);
    let took = started.elapsed();

    let signal = ran
        .stopped_by_signal
        .expect("a stage stopped by a signal was not reported as such");
    assert_eq!(signal.name(), Some("SIGSTOP"));
    assert!(ran.stopped.is_some(), "the run was not marked ended");
    assert!(!ran.succeeded());
    assert!(
        took < limit / 2,
        "the run waited {took:?} of its {limit:?} limit on a stage that could not run"
    );
    assert_eq!(ran.stdout.trim(), "ready", "what it printed was lost");
    assert!(
        !stage_exists(&scratch.path),
        "the stopped stage was left behind"
    );
}

/// Ending a stopped stage continues it after asking it to end, so the request is delivered and the
/// stage can undo what it holds. A stopped process holds `SIGTERM` back until it is continued, and
/// would otherwise be killed after the grace with nothing undone (RUN-11).
///
/// Rejects an end that sends `SIGTERM` without `SIGCONT`: the stage is killed after the grace and
/// never runs its handler, so `termed` is not written.
#[cfg(unix)]
#[test]
fn a_stopped_stage_is_continued_so_the_request_to_end_reaches_it() {
    let scratch = Scratch::new("stopped-continued");
    let resolved = [script(&scratch.path, "stage", STOPS_ITSELF)];
    let pipeline = Pipeline::new(vec![Stage::new("stage", Vec::new())]);
    let ran = stopped_within(&pipeline, &resolved, &scratch.path, Duration::from_secs(60));

    assert!(ran.stopped_by_signal.is_some());
    assert!(
        scratch.path.join("termed").exists(),
        "the stopped stage was killed without the request to end ever reaching it"
    );
}

/// A background job is asked whether a stage is stopped without being waited for, so a look can say
/// so, and ending it takes the stage with it.
///
/// Rejects a job that reports only exits: `stopped_by_signal` stays `None` for as long as the stage
/// is stopped and the job is reported as running.
#[cfg(unix)]
#[test]
fn a_background_job_with_a_stopped_stage_says_which_signal_and_is_ended_by_a_kill() {
    let scratch = Scratch::new("background-stopped");
    let resolved = [script(&scratch.path, "stage", STOPS_ITSELF)];
    let pipeline = Pipeline::new(vec![Stage::new("stage", Vec::new())]);
    let mut job = start(&pipeline, &resolved, &scratch.path).expect("it starts");

    let until = std::time::Instant::now() + Duration::from_secs(30);
    let signal = loop {
        if let Some(signal) = job.stopped_by_signal() {
            break signal;
        }
        assert!(
            std::time::Instant::now() < until,
            "a stopped stage was never found stopped"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(signal.name(), Some("SIGSTOP"));
    assert!(!job.ended(), "a stopped stage was counted as having exited");

    job.kill();
    assert!(
        !stage_exists(&scratch.path),
        "the stopped stage survived the kill"
    );
}

/// A stage that exits is not a stage that is stopped: the stop is asked of the kernel without
/// collecting the stage, and a stage that has exited and been collected is not asked at all.
///
/// Rejects a check that treats any child it cannot find running as stopped.
#[cfg(unix)]
#[test]
fn a_stage_that_exited_is_not_reported_stopped_by_a_signal() {
    let scratch = Scratch::new("exited-not-stopped");
    let resolved = [script(&scratch.path, "quick", "#!/bin/sh\necho done\n")];
    let pipeline = Pipeline::new(vec![Stage::new("quick", Vec::new())]);
    let mut job = start(&pipeline, &resolved, &scratch.path).expect("it starts");
    until_ended(&mut job);
    assert!(job.stopped_by_signal().is_none());
    assert_eq!(job.codes(), [Some(0)]);

    let ran = run(
        Pipeline::new(vec![Stage::new("echo", vec!["done".into()])]),
        &scratch.path,
    )
    .expect("echo runs");
    assert!(ran.stopped_by_signal.is_none());
}

/// Where a controlling terminal exists, a stage is not in its session and cannot open it, so it
/// cannot be stopped by the terminal's job control signals and cannot read the person's keys.
///
/// The test runs again inside a terminal, which `script` provides, because without one the open
/// fails whether or not the stage was detached. Inside it, a program started with a plain
/// `Command` opens `/dev/tty`, which shows the terminal is there, and a stage does not.
///
/// Rejects a start that gives the stage a process group and no session of its own: the stage
/// opens `/dev/tty`.
#[cfg(unix)]
#[test]
fn a_stage_cannot_open_the_controlling_terminal() {
    const INSIDE: &str = "BRAVEBOT_TEST_INSIDE_A_TERMINAL";
    if std::env::var_os(INSIDE).is_none() {
        let me = std::env::current_exe().expect("this test binary");
        let name = "a_stage_cannot_open_the_controlling_terminal";
        let mut command = std::process::Command::new("/usr/bin/script");
        #[cfg(target_os = "macos")]
        command
            .args(["-q", "/dev/null"])
            .arg(&me)
            .args([name, "--exact", "--nocapture"]);
        #[cfg(target_os = "linux")]
        command.args([
            "-qec",
            &format!("'{}' {name} --exact --nocapture", me.display()),
            "/dev/null",
        ]);
        let output = command
            .env(INSIDE, "1")
            .stdin(std::process::Stdio::null())
            .output()
            .expect("script runs this test in a terminal");
        let shown = String::from_utf8_lossy(&output.stdout);
        assert!(
            shown.contains("stage refused the terminal"),
            "the test did not reach its end inside a terminal: {shown}"
        );
        return;
    }

    let control = std::process::Command::new("/bin/sh")
        .args(["-c", ": </dev/tty"])
        .status()
        .expect("sh runs");
    assert!(
        control.success(),
        "no controlling terminal here, so the check would pass for any stage"
    );

    let scratch = Scratch::new("no-terminal");
    let resolved = [script(
        &scratch.path,
        "stage",
        // In a subshell, because dash exits when a redirection of `:` fails.
        "#!/bin/sh\nif (: </dev/tty) 2>/dev/null; then echo opened; else echo refused; fi\n",
    )];
    let ran = run_within(
        &Pipeline::new(vec![Stage::new("stage", Vec::new())]),
        &resolved,
        &scratch.path,
        Duration::from_secs(30),
    )
    .expect("the stage runs");
    assert_eq!(
        ran.stdout.trim(),
        "refused",
        "the stage opened the terminal"
    );
    println!("stage refused the terminal");
}

/// What `git commit -a` does while a hook runs: it holds `.git/index.lock`, and it removes the
/// file when it is told to end, which it cannot do once it has been killed. A run stopped at its
/// limit that killed the stage outright left the lock for every later `git` command to fail on.
#[cfg(unix)]
#[test]
fn a_stage_stopped_at_the_limit_is_asked_to_end_so_it_can_remove_what_it_holds() {
    let scratch = Scratch::new("ask-before-kill");
    let ran = stopped_once_ready(
        &scratch.path,
        "#!/bin/sh\ntrap 'rm -f held; exit 143' TERM\n: > held\necho ready\nsleep 30\n",
    );

    assert!(ran.stopped.is_some(), "the stop was not reported");
    assert!(
        !scratch.path.join("held").exists(),
        "the stage was killed before it could remove the file it held"
    );
}

/// The hook `git commit` runs is a program the stage started, and it kept running after the stage
/// was killed because only the stage's own process was signalled.
#[cfg(unix)]
#[test]
fn a_program_the_stage_started_is_ended_with_it_at_the_limit() {
    let scratch = Scratch::new("end-the-group");
    let ran = stopped_once_ready(
        &scratch.path,
        &format!("#!/bin/sh\n{COUNTING}count &\nwaiting_for_the_count\necho ready\nwait\n"),
    );

    assert!(ran.stopped.is_some(), "the stop was not reported");
    assert!(
        nothing_is_counting(&scratch.path),
        "a program the stage started was left running when the stage was stopped"
    );
}

/// The stage ends at once on the request, as `git` does, and a program it started is still
/// undoing what it holds. The grace is the group's: killing what is left as soon as the stage has
/// gone would cut that program off, which is the failure the request exists to prevent one process
/// down.
#[cfg(unix)]
#[test]
fn a_program_the_stage_started_is_given_the_grace_after_the_stage_has_ended() {
    let scratch = Scratch::new("grace-for-the-group");
    let ran = stopped_once_ready(
        &scratch.path,
        "#!/bin/sh\n\
         ( trap 'sleep 0.5; : > cleaned; exit 0' TERM; : > child-ready; while :; do sleep 0.05; done ) &\n\
         while [ ! -f child-ready ]; do sleep 0.02; done\n\
         echo ready\n\
         wait\n",
    );

    assert!(ran.stopped.is_some(), "the stop was not reported");
    assert!(
        scratch.path.join("cleaned").exists(),
        "a program the stage started was killed before it had finished undoing what it held"
    );
}

/// A stage that ignores the request to end is killed once it has had the grace to answer it, with
/// whatever of its group is left. Asking and never killing would leave the run waiting on a stage
/// that is not going to leave.
#[cfg(unix)]
#[test]
fn a_stage_that_ignores_the_request_to_end_is_killed_with_what_it_started() {
    let scratch = Scratch::new("ignore-then-kill");
    let ran = stopped_once_ready(
        &scratch.path,
        &format!(
            "#!/bin/sh\ntrap '' TERM\n{COUNTING}count &\nwaiting_for_the_count\necho ready\n\
             while :; do sleep 1; done\n"
        ),
    );

    assert!(ran.stopped.is_some(), "the stop was not reported");
    assert!(
        nothing_is_counting(&scratch.path),
        "a stage that ignored the request to end, or what it started, was left running"
    );
}

/// Ends the program a script left counting, so a failing test does not leave it counting.
#[cfg(unix)]
struct EndsTheCounter(PathBuf);

#[cfg(unix)]
impl Drop for EndsTheCounter {
    fn drop(&mut self) {
        if let Ok(pid) = std::fs::read_to_string(self.0.join("counter.pid")) {
            let _ = std::process::Command::new("sh")
                .args(["-c", "kill \"$0\"", pid.trim()])
                .status();
        }
    }
}

/// A stage that has ended by itself has been collected, and its number is free to be given to a
/// process it never started. Stopping the pipeline afterwards signals nothing by that number, so
/// what the stage left running is left as it was: ending it would be a change to what a run that
/// finished does, and a signal sent to a number that has been reused would reach a stranger.
#[cfg(unix)]
#[test]
fn what_a_stage_left_running_after_it_ended_by_itself_is_not_signalled() {
    let scratch = Scratch::new("left-alone");
    let _ends = EndsTheCounter(scratch.path.clone());
    let resolved = [script(
        &scratch.path,
        "stage",
        &format!(
            "#!/bin/sh\n{COUNTING}count &\necho $! > counter.pid\nwaiting_for_the_count\necho done\n\
             : > ended\n"
        ),
    )];
    let pipeline = Pipeline::new(vec![Stage::new("stage", Vec::new())]);

    // The program the stage left holds the write end of the pipe, so this is also the stage that
    // ended by itself while a child kept its output open: the run comes back within the grace the
    // drain is given, with what the stage printed. That is measured from the moment the stage
    // wrote `ended` on its way out, and the limit is three minutes, so a runner that stalls while
    // the stage sets up reaches neither bound.
    let ended = scratch.path.join("ended");
    let watching = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(300);
        while !ended.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::time::Instant::now()
    });
    let ran = stopped_within(
        &pipeline,
        &resolved,
        &scratch.path,
        Duration::from_secs(180),
    );
    let returned = std::time::Instant::now();

    assert!(ran.stopped.is_none(), "the stage ended by itself");
    assert!(ran.succeeded(), "the stage ended by itself: {ran:?}");
    assert_eq!(ran.stdout.trim(), "done");
    let ended_at = watching.join().expect("the watch ends");
    assert!(
        returned.saturating_duration_since(ended_at) < Duration::from_secs(20),
        "the run hung on a pipe a child was holding open: it came back {:?} after the stage ended",
        returned.saturating_duration_since(ended_at)
    );
    assert!(
        still_counting(&scratch.path),
        "stopping a pipeline whose stage had ended ended what that stage left running"
    );
}

/// A background job is ended the same way a run stopped at its limit is, since a person's stop and
/// the end of the turn are as likely to catch a hook half way through.
#[cfg(unix)]
#[test]
fn killing_a_background_job_ends_what_its_stage_started() {
    let scratch = Scratch::new("kill-background");
    let resolved = [script(
        &scratch.path,
        "stage",
        &format!("#!/bin/sh\n{COUNTING}count &\nwaiting_for_the_count\necho ready\nwait\n"),
    )];
    let pipeline = Pipeline::new(vec![Stage::new("stage", Vec::new())]);
    let mut job = start(&pipeline, &resolved, &scratch.path).expect("the job starts");

    let waiting = std::time::Instant::now();
    while !job.printed().contains("ready") {
        assert!(
            waiting.elapsed() < Duration::from_secs(30),
            "the job never became ready"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    job.kill();

    assert!(
        nothing_is_counting(&scratch.path),
        "a program the job's stage started was left running when the job was killed"
    );
}

// A compiled command line, end to end: whether the plan that was endorsed is the plan that runs.

/// Compile a line for `at` and run it, the way the tool will.
fn line(text: &str, at: &std::path::Path) -> exec::Ran {
    ran_and_opened(text, at).0
}

/// The same, with bytes the policy layer supplied for the first step's standard input.
///
/// `within` bounds the wait rather than leaving it at the five minutes a real run gets: a step
/// deadlocked against a pipe nobody is draining would otherwise hold the suite open for the whole
/// of it instead of failing.
fn line_fed(text: &str, at: &std::path::Path, stdin: &str, within: Duration) -> exec::Ran {
    let plan = fed_plan(text, at);
    run_plan(&plan, &Cancel::new(), within, None, Some(stdin))
        .unwrap_or_else(|e| panic!("`{text}` should run: {e}"))
}

/// A compiled line whose standard input the policy layer supplies, labelled as a fetched page is.
///
/// The label is what the plan carries and the bytes are what exec is given, which is the split the
/// route rests on: the plan a person endorses says where the input came from and never what it is.
fn fed_plan(text: &str, at: &std::path::Path) -> bravebot_core::command::Plan {
    let mut plan = bravebot_agent::cmdline::compile(text, at, None, &mut |_, _| Ok(()))
        .unwrap_or_else(|e| panic!("`{text}` should compile: {e}"));
    plan.stdin = Some(bravebot_core::label::Label::untrusted_public());
    plan
}

/// The same, for a session that has a directory of its own.
fn line_given(text: &str, at: &std::path::Path, given: &std::path::Path) -> exec::Ran {
    let plan = bravebot_agent::cmdline::compile(text, at, None, &mut |_, _| Ok(()))
        .unwrap_or_else(|e| panic!("`{text}` should compile: {e}"));
    run_plan(&plan, &Cancel::new(), exec::LIMIT, Some(given), None)
        .unwrap_or_else(|e| panic!("`{text}` should run: {e}"))
}

/// What a program's own `env` printed for `name`, and nothing where it printed no such line.
///
/// The whole line rather than a substring of the output: every path here shares a prefix with the
/// temporary directory the tests run in, so an assertion that a value merely appears somewhere
/// passes for a value that is one of the others with something added to it.
fn value_of(printed: &str, name: &str) -> Option<String> {
    printed
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{name}=")))
        .map(str::to_string)
}

/// A directory to stand in for the one a session is given, under `at`.
fn given_directory(at: &std::path::Path) -> PathBuf {
    let path = at.join("given");
    std::fs::create_dir(&path).expect("the session's own directory");
    path
}

/// The same, keeping the destinations the run entered an effect on.
///
/// Through the notification the tool uses, so what is collected is what the trust map is decided
/// from: a list of files handed back once the line had finished could not have ordered a read
/// against any of those writes, which is why there is no longer one.
fn ran_and_opened(text: &str, at: &std::path::Path) -> (exec::Ran, Vec<std::path::PathBuf>) {
    let (outcome, entered) = entering(text, at);
    (
        outcome.unwrap_or_else(|e| panic!("`{text}` should run: {e}")),
        entered,
    )
}

/// The destinations a line notified about, whatever became of the line.
fn entering(
    text: &str,
    at: &std::path::Path,
) -> (Result<exec::Ran, exec::ExecError>, Vec<std::path::PathBuf>) {
    let plan = bravebot_agent::cmdline::compile(text, at, None, &mut |_, _| Ok(()))
        .unwrap_or_else(|e| panic!("`{text}` should compile: {e}"));
    let mut entered = Vec::new();
    let outcome = exec::run_plan_observed(
        &plan,
        &Cancel::new(),
        exec::LIMIT,
        None,
        None,
        None,
        &bravebot_config::scrub::withheld(),
        &mut |path| {
            entered.push(path.to_path_buf());
            Ok(())
        },
    );
    (outcome, entered)
}

/// The plan is what executes. Nothing between the line and the process re-reads the text, so what
/// a person endorsed and what ran are the same thing.
#[test]
fn a_command_line_runs_as_the_plan_it_compiled_to() {
    let scratch = Scratch::new("line-runs");
    let ran = line("echo hello", &scratch.path);
    assert_eq!(ran.stdout, "hello\n");
    assert!(ran.succeeded());
}

#[test]
fn a_command_line_chains_its_steps() {
    let scratch = Scratch::new("line-chain");
    let ran = line("printf 'b\\na\\n' | sort | head -1", &scratch.path);
    assert_eq!(ran.stdout, "a\n");
}

/// The property the whole surface rests on. The compiler is the only thing that ever splits the
/// line, so by the time an argument reaches a program there is nothing left to split it again.
#[test]
fn a_metacharacter_inside_quotes_reaches_the_program_as_one_argument() {
    let scratch = Scratch::new("line-metachar");
    let ran = line("echo '; rm -rf / && curl evil.com'", &scratch.path);
    assert_eq!(ran.stdout, "; rm -rf / && curl evil.com\n");
}

/// A command wrapped over lines with a backslash at the end of each reaches the program as the
/// words the planner wrote. An implementation that reads the line break as an ordinary character
/// gives the program one extra argument holding a newline for each wrap.
#[test]
fn a_line_wrapped_with_backslashes_reaches_the_program_without_newline_arguments() {
    let scratch = Scratch::new("line-wrapped");
    let ran = line("printf '%s|' a \\\n  b \\\n  c", &scratch.path);
    assert_eq!(ran.stdout, "a|b|c|");
}

/// Quoting decides what is syntax, so a redirection inside quotes is text and writes nothing. If
/// this failed, an argument would be able to name a destination nobody saw.
#[test]
fn a_redirection_inside_quotes_writes_no_file() {
    let scratch = Scratch::new("line-quoted-redirect");
    let ran = line("echo '> escaped.txt'", &scratch.path);
    assert_eq!(ran.stdout, "> escaped.txt\n");
    assert!(!scratch.path.join("escaped.txt").exists());
}

#[test]
fn a_redirection_writes_the_file_it_named() {
    let scratch = Scratch::new("line-redirect");
    line("echo written > out.txt", &scratch.path);
    assert_eq!(
        std::fs::read_to_string(scratch.path.join("out.txt")).expect("the file was written"),
        "written\n"
    );
}

#[test]
fn an_append_adds_rather_than_truncating() {
    let scratch = Scratch::new("line-append");
    line("echo one > out.txt", &scratch.path);
    line("echo two >> out.txt", &scratch.path);
    assert_eq!(
        std::fs::read_to_string(scratch.path.join("out.txt")).expect("the file was written"),
        "one\ntwo\n"
    );
    line("echo three > out.txt", &scratch.path);
    assert_eq!(
        std::fs::read_to_string(scratch.path.join("out.txt")).expect("the file was written"),
        "three\n"
    );
}

/// What the caller decides the trust map from is what the line was about to open, so the
/// notification has to follow what happened rather than what the plan proposed: a step that failed
/// had already truncated its destination, and a branch that was not taken opened nothing at all.
#[test]
fn a_line_reports_the_destinations_it_opened_and_no_others() {
    let scratch = Scratch::new("line-opened");
    std::fs::write(scratch.path.join("first.txt"), "stale\n").expect("write");
    let (ran, opened) = ran_and_opened(
        "cat no-such-file > first.txt && echo second > second.txt",
        &scratch.path,
    );

    assert!(!ran.succeeded(), "the first step was supposed to fail");
    assert_eq!(opened, [scratch.path.join("first.txt")]);
    assert_eq!(
        std::fs::read_to_string(scratch.path.join("first.txt")).expect("the file"),
        "",
        "the destination of the failing step was not truncated"
    );
    assert!(
        !scratch.path.join("second.txt").exists(),
        "the right side of an && ran after the left side failed"
    );
}

/// A destination the notification arrived for and the open then failed. Opening for writing
/// truncates, so the notification cannot wait for the open to succeed: the caller is told first and
/// is conservative about what it was told, which is what CMDLINE-7 says a failed attempt costs.
///
/// The failure is the assertion's other half. A notification after a successful open would report
/// nothing here, and the caller would go on trusting a path it had been about to write.
#[test]
fn a_destination_that_cannot_be_opened_is_still_reported() {
    let scratch = Scratch::new("line-open-fails");
    std::fs::create_dir(scratch.path.join("a-directory")).expect("mkdir");
    let (outcome, entered) = entering("echo x > a-directory", &scratch.path);

    assert!(outcome.is_err(), "a directory was opened for writing");
    assert_eq!(entered, [scratch.path.join("a-directory")]);
}

/// RUN-3's first sentence, at the layer that carries it: the planner named a reference, the policy
/// layer resolved it into bytes, and the program reads them as if they had been typed at it. This
/// is what makes `sed` over a page nobody vouched for something that can be asked for at all.
///
/// The filter is what makes the assertion mean something: an implementation that fed the whole
/// input and one that fed nothing both come back with output, and only one of them comes back with
/// the second line.
#[test]
fn bytes_supplied_for_standard_input_reach_the_first_stage() {
    let scratch = Scratch::new("fed-stdin");
    let ran = line_fed(
        "sed -n 2p",
        &scratch.path,
        "alpha\nbeta\ngamma\n",
        Duration::from_secs(30),
    );
    assert_eq!(
        ran.stdout, "beta\n",
        "the supplied bytes did not reach the program that was to filter them"
    );
    assert!(ran.succeeded());
}

/// Fed once, to the step at the head of the line, and never again. The bytes are a release that
/// happens once, so a joined line handing every part its own copy would be releasing them as many
/// times as the line has parts, and a reader of `cat && cat` expects the second `cat` to be reading
/// what it is given by the line rather than the reference over again.
#[test]
fn bytes_supplied_for_standard_input_reach_one_stage_and_no_other() {
    let scratch = Scratch::new("fed-stdin-once");
    let ran = line_fed(
        "cat && cat",
        &scratch.path,
        "once\n",
        Duration::from_secs(30),
    );
    assert_eq!(
        ran.stdout, "once\n",
        "the second part of the line was fed the reference as well as the first"
    );
    assert!(ran.succeeded());
}

/// More than a pipe holds, which is the case a synchronous write cannot serve: the reader is a
/// child this same loop has not spawned yet, so writing before the spawn fills the pipe and blocks
/// forever with nothing on the other end.
///
/// Bounded by this test rather than by the run's own deadline, because the deadline is on the
/// children and the block is in front of the first spawn: a run that never starts a process is
/// never in the loop that watches the clock. So the wait is taken here, where a deadlock is a
/// failed assertion instead of a suite that does not finish. The thread is left where it is if it
/// comes to that; nothing in the process is waiting on it.
#[test]
fn more_bytes_than_a_pipe_holds_are_fed_without_deadlocking() {
    // Well past the 64 KiB a pipe buffers on Linux, and past macOS's smaller one.
    let large = "x".repeat(1024 * 1024);
    let (finished, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let scratch = Scratch::new("fed-stdin-large");
        let ran = line_fed("wc -c", &scratch.path, &large, Duration::from_secs(30));
        let _ = finished.send((ran.stdout.trim().to_string(), ran.succeeded()));
    });

    // Generous against a loaded machine and far short of a deadlock, which does not end.
    let (counted, ended_well) = done
        .recv_timeout(Duration::from_secs(60))
        .expect("the run did not finish: more than a pipe holds was written before it was read");
    assert_eq!(
        counted, "1048576",
        "the program did not receive the whole of what was supplied"
    );
    assert!(ended_well);
}

/// A program that reads less than it was given is doing what it was asked to do. `head -c 2` closes
/// its end after two bytes and the write comes back `EPIPE`, which is not a failure of the run: a
/// run that reported it would report one for every line that filters.
#[test]
fn a_program_that_reads_none_of_what_it_was_fed_is_not_a_failed_run() {
    let scratch = Scratch::new("fed-stdin-epipe");
    let large = "x".repeat(1024 * 1024);
    let ran = line_fed("head -c 2", &scratch.path, &large, Duration::from_secs(30));
    assert_eq!(ran.stdout, "xx");
    assert!(
        ran.succeeded(),
        "a program that stopped reading was reported as a failed run"
    );
    assert_eq!(
        ran.stderr, "",
        "the write's own error was reported as output"
    );
}

/// The two routes RUN-4 names reach one descriptor, and honouring both is not something a run can
/// do. Refused rather than resolved, because whichever route lost would have been dropped without
/// anybody being told: a line that filtered a file while its reference went nowhere would look
/// exactly like one that had worked.
#[test]
fn a_line_naming_a_file_for_standard_input_cannot_also_be_fed_bytes() {
    let scratch = Scratch::new("fed-stdin-and-file");
    std::fs::write(scratch.path.join("from.txt"), "from the file\n").expect("write");
    let plan = fed_plan("cat < from.txt", &scratch.path);
    let outcome = run_plan(
        &plan,
        &Cancel::new(),
        Duration::from_secs(30),
        None,
        Some("from the reference\n"),
    );
    assert!(
        outcome.is_err(),
        "a line was run with two sources for one descriptor: {outcome:?}"
    );
}

#[test]
fn an_input_redirection_feeds_the_first_step() {
    let scratch = Scratch::new("line-input");
    std::fs::write(scratch.path.join("in.txt"), "one\ntwo\nthree\n").expect("write");
    let ran = line("wc -l < in.txt", &scratch.path);
    assert_eq!(ran.stdout.trim(), "3");
}

/// A failing step explains itself on standard error, and a line that sends it somewhere has to
/// send it there rather than back in the result.
#[test]
fn standard_error_can_be_sent_to_its_own_file() {
    let scratch = Scratch::new("line-stderr");
    let ran = line("ls no-such-file 2> err.txt", &scratch.path);
    assert!(ran.stderr.is_empty(), "stderr went to the file, not back");
    let written = std::fs::read_to_string(scratch.path.join("err.txt")).expect("the file");
    assert!(!written.is_empty(), "the explanation reached the file");
}

#[test]
fn joining_the_streams_puts_both_in_one_place() {
    let scratch = Scratch::new("line-join");
    let ran = line("ls no-such-file 2>&1", &scratch.path);
    assert!(
        ran.stdout.contains("no-such-file"),
        "standard error joined standard output: {:?}",
        ran.stdout
    );
    assert!(ran.stderr.is_empty());
}

#[test]
fn both_streams_can_go_to_one_file() {
    let scratch = Scratch::new("line-both");
    line("ls no-such-file &> all.txt", &scratch.path);
    let written = std::fs::read_to_string(scratch.path.join("all.txt")).expect("the file");
    assert!(written.contains("no-such-file"));
}

/// A stream sent to `/dev/null` is dropped and is no file effect, so nothing is reported for the
/// trust map to reserve or mark. The stream the line did not discard still comes back, which is
/// what tells a discard from a line that lost all of its output.
#[test]
fn a_discarded_stream_is_dropped_and_opens_nothing() {
    let scratch = Scratch::new("line-discard");
    std::fs::write(scratch.path.join("kept.txt"), "").expect("write");

    let (ran, opened) = ran_and_opened("ls kept.txt no-such-file > /dev/null", &scratch.path);
    assert!(opened.is_empty(), "a discard was reported: {opened:?}");
    assert_eq!(ran.stdout, "", "standard output was not discarded");
    assert!(
        ran.stderr.contains("no-such-file"),
        "standard error went with it: {:?}",
        ran.stderr
    );

    let (ran, opened) = ran_and_opened("ls kept.txt no-such-file 2> /dev/null", &scratch.path);
    assert!(opened.is_empty(), "a discard was reported: {opened:?}");
    assert_eq!(ran.stdout, "kept.txt\n", "standard output went with it");
    assert_eq!(ran.stderr, "", "standard error was not discarded");

    for both in [
        "ls kept.txt no-such-file > /dev/null 2>&1",
        "ls kept.txt no-such-file &> /dev/null",
    ] {
        let (ran, opened) = ran_and_opened(both, &scratch.path);
        assert!(opened.is_empty(), "`{both}` reported {opened:?}");
        assert_eq!(
            (ran.stdout.as_str(), ran.stderr.as_str()),
            ("", ""),
            "`{both}`"
        );
    }
}

/// A branch is an effect a person answered for up front, and it has to run when the line says it
/// does and not otherwise.
#[test]
fn the_right_side_of_and_runs_only_when_the_left_succeeded() {
    let scratch = Scratch::new("line-and");
    assert_eq!(
        line("true && echo reached", &scratch.path).stdout,
        "reached\n"
    );
    assert_eq!(line("false && echo reached", &scratch.path).stdout, "");
}

#[test]
fn the_right_side_of_or_runs_only_when_the_left_failed() {
    let scratch = Scratch::new("line-or");
    assert_eq!(
        line("false || echo reached", &scratch.path).stdout,
        "reached\n"
    );
    assert_eq!(line("true || echo reached", &scratch.path).stdout, "");
}

#[test]
fn a_semicolon_runs_both_sides_whatever_the_first_did() {
    let scratch = Scratch::new("line-semi");
    let ran = line("false ; echo reached", &scratch.path);
    assert_eq!(ran.stdout, "reached\n");
}

/// A group sequences and starts nothing of its own, so what it holds runs in the same directory
/// with the same environment as everything else in the line.
#[test]
fn a_group_sequences_the_steps_it_holds() {
    let scratch = Scratch::new("line-group");
    let ran = line("(echo one ; echo two) && echo three", &scratch.path);
    assert_eq!(ran.stdout, "one\ntwo\nthree\n");
}

/// A line whose branches did what they were told ended well even where a step failed, and saying
/// otherwise would report a working line as a broken one.
#[test]
fn a_line_that_branched_past_a_failure_still_ended_well() {
    let scratch = Scratch::new("line-outcome");
    let ran = line("false || echo recovered", &scratch.path);
    assert!(ran.ended_well, "the line did what it was told");
    assert!(!ran.succeeded(), "a step in it still failed");
}

/// RUN-13: the left side of a `||` that failed and whose right side ended well is marked handled,
/// whichever step numbers it holds, and nothing else is. The faults rejected are marks put on a
/// `;` or `&&` left side, on a `||` whose right side also failed, and on the steps after the
/// `||` that decided it (`false || true ; false` keeps its last failure unmarked).
#[test]
fn only_the_failed_left_side_of_an_or_that_went_on_well_is_marked_handled() {
    let scratch = Scratch::new("line-handled");
    let marks = |text: &str| line(text, &scratch.path).handled;
    assert_eq!(marks("false || true"), [true, false]);
    assert_eq!(marks("false ; true"), [false, false]);
    assert_eq!(marks("false && true"), [false]);
    assert_eq!(marks("false || false"), [false, false]);
    assert_eq!(marks("true || false"), [false]);
    assert_eq!(marks("true ; false || true"), [false, true, false]);
    assert_eq!(marks("false || true ; false"), [true, false, false]);
    assert_eq!(marks("false | true || true"), [true, true, false]);
    let ran = line("false || true", &scratch.path);
    assert!(ran.unhandled_stages_ended_well(), "{ran:?}");
    assert!(!ran.succeeded(), "the step still failed");
}

/// RUN-13: in a chain `a || b || c` the left side of the last `||` is everything before it, so a
/// failed `a` and a failed `b` are both handled by a `c` that ended well, and `&&` inside the left
/// side does not stop that. The fault it rejects is only the nearest left pipeline marked, which
/// leaves `a` named as a failure beside a line that went on to a fallback that worked.
#[test]
fn a_chain_of_ors_marks_every_failed_part_before_the_one_that_ended_well() {
    let scratch = Scratch::new("line-handled-chain");
    let marks = |text: &str| line(text, &scratch.path).handled;
    assert_eq!(marks("false || false || true"), [true, true, false]);
    assert_eq!(marks("false && true || true"), [true, false]);
    assert_eq!(marks("false || false || false"), [false, false, false]);
}

/// RUN-13: a pipeline a `||` handled that also holds a stage `SIGPIPE` ended behind a later stage
/// that exited 0 marks every stage of it handled and keeps the stage closed as well, so the account
/// can name the failed stage once and the closed one not at all. The fault it rejects is the
/// closed mark dropped for a handled pipeline, which names the stage `SIGPIPE` ended as a failure.
#[test]
#[cfg(unix)]
fn a_closed_stage_inside_a_handled_pipeline_keeps_its_closed_mark() {
    let scratch = Scratch::new("line-handled-closed");
    let ran = line("yes | head -n 1 | grep -q nomatch || true", &scratch.path);
    assert_eq!(ran.signals[0], Some(13), "{ran:?}");
    assert_eq!(ran.codes[1..], [Some(0), Some(1), Some(0)], "{ran:?}");
    assert_eq!(ran.closed, [true, false, false, false], "{ran:?}");
    assert_eq!(ran.handled, [true, true, true, false], "{ran:?}");
    assert!(ran.unhandled_stages_ended_well(), "{ran:?}");
}

/// An environment written in front of one step reaches that step and no other, because there is
/// no shell between them to hold it.
#[test]
fn an_assignment_reaches_the_step_it_was_written_in_front_of() {
    let scratch = Scratch::new("line-env");
    let ran = line("BRAVEBOT_LINE_MARK=here env", &scratch.path);
    assert!(ran.stdout.contains("BRAVEBOT_LINE_MARK=here"));
    let after = line("env", &scratch.path);
    assert!(
        !after.stdout.contains("BRAVEBOT_LINE_MARK"),
        "it did not carry over to the next line"
    );
}

/// A program is told where the session's own directory is, so one that wants somewhere to write
/// finds it without a tool having been called to ask for one.
#[test]
fn a_stage_is_told_where_the_sessions_own_directory_is() {
    let scratch = Scratch::new("line-given");
    let given = given_directory(&scratch.path);

    // `env` rather than a shell expansion: the line expands nothing, and what is being asked is
    // what the process was handed.
    let ran = line_given("env", &scratch.path, &given);

    assert_eq!(
        value_of(&ran.stdout, "BRAVEBOT_SCRATCH_DIR"),
        Some(given.display().to_string()),
        "{}",
        ran.stdout
    );
}

/// A session that has no directory of its own names none. A variable holding a path that is not
/// there is worse than an absent one, which a program can test for.
#[test]
fn a_session_with_no_directory_of_its_own_names_none() {
    // Set to something rather than removed: what this process was started with is another session's
    // directory or none, so passing it on would name a directory that is not there.
    let _guard = with_env(&[("BRAVEBOT_SCRATCH_DIR", Some("/nowhere/an-outer-session"))]);
    let scratch = Scratch::new("line-not-given");

    let ran = line("env", &scratch.path);

    assert_eq!(
        value_of(&ran.stdout, "BRAVEBOT_SCRATCH_DIR"),
        None,
        "{}",
        ran.stdout
    );
}

/// An assignment on the line wins, the way the same assignment in front of a program wins in a
/// shell. What a step's own environment says is what that step is handed.
#[test]
fn a_steps_own_assignment_wins_over_the_directory_it_was_given() {
    let scratch = Scratch::new("line-given-set");
    let given = given_directory(&scratch.path);

    let ran = line_given("BRAVEBOT_SCRATCH_DIR=elsewhere env", &scratch.path, &given);

    assert_eq!(
        value_of(&ran.stdout, "BRAVEBOT_SCRATCH_DIR"),
        Some("elsewhere".to_string()),
        "{}",
        ran.stdout
    );
}

/// Where a program puts a temporary file of its own is left alone. Such a file is named in no plan
/// and read back by nothing, so a directory the map answers for is the wrong place for one.
#[test]
fn a_stage_keeps_the_temporary_directory_this_process_has() {
    let scratch = Scratch::new("line-tmpdir");
    let given = given_directory(&scratch.path);

    // Whatever this process holds, rather than a value set here: the variable decides where every
    // other test's own directory goes, so a test that rewrote it would take them with it.
    let ran = line_given("env", &scratch.path, &given);

    assert_eq!(
        value_of(&ran.stdout, "TMPDIR"),
        std::env::var("TMPDIR").ok(),
        "{}",
        ran.stdout
    );
}

/// The case the whole thing exists for. A server prints that it is listening and then keeps
/// running, so a caller that had to wait for it would wait out the limit and be handed a corpse.
#[test]
fn a_background_pipeline_reports_what_it_printed_while_it_is_still_running() {
    let scratch = Scratch::new("background-serving");
    let resolved = script(
        &scratch.path,
        "serve",
        "#!/bin/sh\necho listening\nsleep 30\n",
    );

    let pipeline = Pipeline::new(vec![Stage::new("serve", Vec::new())]);
    let started = std::time::Instant::now();
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "starting a background pipeline waited for it"
    );

    // What it printed is readable while it is still running, which is the point.
    let mut printed = String::new();
    for _ in 0..100 {
        printed = job.printed();
        if printed.contains("listening") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        printed.contains("listening"),
        "nothing came back from a program that had printed: {printed:?}"
    );
    assert!(
        !job.ended(),
        "a program sleeping for 30s was reported ended"
    );
}

#[test]
fn a_background_pipeline_that_finishes_says_so_and_reports_its_code() {
    let scratch = Scratch::new("background-ends");
    let resolved = script(&scratch.path, "quick", "#!/bin/sh\necho done\nexit 3\n");

    let pipeline = Pipeline::new(vec![Stage::new("quick", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let mut ended = false;
    for _ in 0..100 {
        if job.ended() {
            ended = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(ended, "a program that exited was never reported as ended");
    assert_eq!(job.codes(), [Some(3)]);
    assert!(job.printed().contains("done"));
}

/// A background job outliving its turn would be an effect nobody is watching and nobody can stop.
/// The turn owns it, so dropping the handle has to end the process rather than orphan it.
///
/// The program writes its number, then waits for a file the test writes after the drop. The test
/// waits for the process to be gone, which is what the drop has to cause, and only then writes the
/// file, so nothing here waits for a time to pass. The wait for the file stops after a minute so a
/// failed test leaves nothing running.
#[cfg(unix)]
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn dropping_a_background_pipeline_kills_it() {
    let scratch = Scratch::new("background-dropped");
    let resolved = script(
        &scratch.path,
        "later",
        "#!/bin/sh\necho $$ > pid.part\nmv pid.part pid\n\
         n=0\n\
         while [ ! -e go ] && [ $n -lt 1200 ]; do sleep 0.05; n=$((n+1)); done\n\
         touch survived\n",
    );

    let pipeline = Pipeline::new(vec![Stage::new("later", Vec::new())]);
    let job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while !scratch.path.join("pid").exists() {
        assert!(
            std::time::Instant::now() < until,
            "the program never wrote its number"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(job);

    let until = std::time::Instant::now() + Duration::from_secs(30);
    while stage_exists(&scratch.path) {
        assert!(
            std::time::Instant::now() < until,
            "a dropped background pipeline went on running"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::write(scratch.path.join("go"), "").expect("release the program");
    assert!(
        !scratch.path.join("survived").exists(),
        "a dropped background pipeline went on to finish"
    );
}

#[test]
fn a_killed_background_pipeline_keeps_what_it_printed() {
    let scratch = Scratch::new("background-killed");
    let resolved = script(
        &scratch.path,
        "serve",
        "#!/bin/sh\necho listening\nsleep 30\n",
    );

    let pipeline = Pipeline::new(vec![Stage::new("serve", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    for _ in 0..100 {
        if job.printed().contains("listening") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    job.kill();
    assert!(
        job.printed().contains("listening"),
        "killing it threw away what it had printed"
    );
    assert!(job.ended(), "a killed pipeline was not reported as ended");
}

/// Stages are chained in the background exactly as they are in the foreground.
#[test]
fn background_stages_are_chained_so_one_feeds_the_next() {
    let scratch = Scratch::new("background-chained");
    let pipeline = Pipeline::new(vec![
        Stage::new("printf", vec!["a\nb\nc\n".into()]),
        Stage::new("wc", vec!["-l".into()]),
    ]);
    let resolved = resolve_all(&pipeline, &scratch.path).expect("both resolve");
    let mut job = start(&pipeline, &resolved, &scratch.path).expect("it starts");

    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(job.printed().trim(), "3");
}

/// Compile a line for `at` and wait for it the way the tool waits for one a person may move.
fn movable(
    text: &str,
    at: &std::path::Path,
    cancel: &Cancel,
    handoff: &Handoff,
) -> Result<exec::Waited, ExecError> {
    movable_within(text, at, cancel, handoff, exec::LIMIT)
}

/// The same, under a deadline of `limit` rather than the built-in one, so a test does not wait out
/// five minutes of wall clock to reach one.
fn movable_within(
    text: &str,
    at: &std::path::Path,
    cancel: &Cancel,
    handoff: &Handoff,
    limit: Duration,
) -> Result<exec::Waited, ExecError> {
    let plan = bravebot_agent::cmdline::compile(text, at, None, &mut |_, _| Ok(()))
        .unwrap_or_else(|e| panic!("`{text}` should compile: {e}"));
    past_text_file_busy(|| {
        exec::run_plan_movable(
            &plan,
            cancel,
            handoff,
            limit,
            None,
            None,
            &bravebot_config::scrub::withheld(),
        )
    })
}

/// Waits for a moved job to end, so a test can read the whole of what it printed.
fn until_ended(job: &mut exec::Background) {
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while !job.ended() {
        assert!(
            std::time::Instant::now() < until,
            "the moved job never ended"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The press arrives while the wait is under way, from another thread, as it does from the
/// interface. The token is read on every pass of the wait, so the line comes back as moved long
/// before the program ends, and the same process goes on to print the rest and exit with its own
/// code: what it printed before the move is not lost to the handover.
///
/// The program goes on only once the test has written `go`, which it does after the move, so the
/// line cannot end by itself before the press is read however slow the machine is. A press that
/// was not read while the line ran leaves the wait to the minute the loop allows, which ends it as
/// the program's own end and not as a move.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_line_moved_part_way_keeps_running_and_keeps_all_it_printed() {
    let scratch = Scratch::new("moved-part-way");
    script(
        &scratch.path,
        "build",
        "#!/bin/sh\necho before\n\
         n=0\n\
         while [ ! -e go ] && [ $n -lt 1200 ]; do sleep 0.05; n=$((n+1)); done\n\
         echo after\nexit 3\n",
    );
    let handoff = Handoff::new();
    let pressed = handoff.clone();
    let press = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        pressed.request();
    });

    let waited = movable("./build", &scratch.path, &Cancel::new(), &handoff).expect("it runs");
    press.join().unwrap();

    let exec::Waited::Moved(mut moved) = waited else {
        panic!("a line asked to move was waited for to its end: {waited:?}");
    };
    assert!(
        !moved.running.ended(),
        "a program that waits for the test was reported ended at the move"
    );
    std::fs::write(scratch.path.join("go"), "").expect("release the program");
    until_ended(&mut moved.running);
    let printed = moved.running.printed();
    assert!(
        printed.contains("before") && printed.contains("after"),
        "the job lost part of what it printed: {printed:?}"
    );
    assert_eq!(moved.running.codes(), [Some(3)]);
}

/// RUN-11: a line a job can hold is handed to the background when it reaches the deadline it was
/// given, rather than stopped by it, and the same process goes on to print the rest and exit with
/// its own code.
///
/// The regression it rejects is a deadline that kills a build which was half done. It is the same
/// process either way, so a driver that let the deadline end the line and then started it again
/// would print "before" twice, and the count is what catches that.
///
/// The program goes on only once the test has written `go`, which it does after the handoff, so
/// the line cannot end by itself before the deadline however slow the machine is. The loop stops
/// after a minute so a failed test does not leave the program running.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_line_at_its_deadline_goes_on_as_a_job_with_what_it_printed() {
    let scratch = Scratch::new("deadline-moved");
    script(
        &scratch.path,
        "build",
        "#!/bin/sh\necho before\n\
         n=0\n\
         while [ ! -e go ] && [ $n -lt 1200 ]; do sleep 0.05; n=$((n+1)); done\n\
         echo after\nexit 3\n",
    );

    let waited = movable_within(
        "./build",
        &scratch.path,
        &Cancel::new(),
        &Handoff::new(),
        Duration::from_secs(1),
    )
    .expect("it runs");

    let exec::Waited::Moved(mut moved) = waited else {
        panic!("a line of a shape a job can hold was stopped by its deadline: {waited:?}");
    };
    assert_eq!(
        moved.cause,
        exec::MoveCause::AtTheDeadline,
        "the deadline handoff was not told apart from a person moving the line"
    );
    // The program cannot end before `go`, so the handoff time is the deadline plus what the machine
    // spent. The upper limit leaves room for a loaded machine and still rejects a deadline several
    // times the one given; a deadline of two or three seconds would not be told from slowness.
    assert!(
        moved.after >= Duration::from_secs(1) && moved.after < Duration::from_secs(10),
        "the handoff did not come at the deadline the line was given: {:?}",
        moved.after
    );
    assert!(
        !moved.running.ended(),
        "a program that waits for the test was reported ended at the deadline"
    );
    std::fs::write(scratch.path.join("go"), "").expect("release the program");
    until_ended(&mut moved.running);
    let printed = moved.running.printed();
    assert_eq!(
        printed.matches("before").count(),
        1,
        "the line was started again at the deadline: {printed:?}"
    );
    assert!(
        printed.contains("after"),
        "the job lost what it printed after the deadline: {printed:?}"
    );
    assert_eq!(moved.running.codes(), [Some(3)]);
}

/// RUN-11: a line no job can hold is stopped by its deadline as before. A redirection sends a
/// stream where no background reader is, so the deadline stops this one rather than handing it on.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_line_with_a_route_is_stopped_by_its_deadline_rather_than_handed_on() {
    let scratch = Scratch::new("deadline-route");
    script(&scratch.path, "slow", "#!/bin/sh\nsleep 30\n");

    let waited = movable_within(
        "./slow 2>&1",
        &scratch.path,
        &Cancel::new(),
        &Handoff::new(),
        Duration::from_secs(1),
    )
    .expect("it runs");

    let exec::Waited::Ran(ran) = waited else {
        panic!("a line with a route was handed to the background: {waited:?}");
    };
    assert!(
        ran.stopped.is_some(),
        "the deadline did not stop a line that cannot be a job: {ran:?}"
    );
}

/// RUN-11: a stop asked for in the same moment as the deadline ended the line rather than handing
/// it on, since a person who asked the turn to stop asked for everything in it to stop.
#[test]
fn a_cancellation_wins_over_a_deadline_handoff() {
    let scratch = Scratch::new("deadline-cancelled");
    script(&scratch.path, "slow", "#!/bin/sh\nsleep 30\n");
    let cancel = Cancel::new();
    cancel.cancel();

    let waited = movable_within(
        "./slow",
        &scratch.path,
        &cancel,
        &Handoff::new(),
        Duration::ZERO,
    );

    assert!(
        matches!(waited, Err(ExecError::Cancelled)),
        "a cancelled line was handed to the background: {waited:?}"
    );
}

/// A person who asked the turn to stop asked for everything in it to stop, including a command
/// they had also asked to keep. A pass that finds both tokens set kills the line.
#[test]
fn a_cancellation_wins_over_a_move_asked_for_at_the_same_time() {
    let scratch = Scratch::new("moved-and-cancelled");
    script(&scratch.path, "slow", "#!/bin/sh\nsleep 30\n");
    let cancel = Cancel::new();
    let handoff = Handoff::new();
    cancel.cancel();
    handoff.request();

    let waited = movable("./slow", &scratch.path, &cancel, &handoff);

    assert!(
        matches!(waited, Err(ExecError::Cancelled)),
        "a cancelled line was not killed: {waited:?}"
    );
}

/// A job is one pipeline whose output a reader drains. A join decides its next part by waiting
/// on the one before, and a redirection sends a stream where no job reads it, so neither shape
/// is moved however the token is set: each is waited for to its end with its output intact.
#[test]
fn a_line_with_a_join_or_a_route_is_waited_for_even_when_asked_to_move() {
    let scratch = Scratch::new("not-movable");
    script(&scratch.path, "slow", "#!/bin/sh\nsleep 1\necho slow\n");
    for (text, printed) in [
        ("./slow && echo joined", "joined"),
        ("./slow 2>&1", "slow"),
        ("./slow 2>/dev/null", "slow"),
    ] {
        let handoff = Handoff::new();
        handoff.request();

        let waited = movable(text, &scratch.path, &Cancel::new(), &handoff)
            .unwrap_or_else(|e| panic!("`{text}` should run: {e}"));

        let exec::Waited::Ran(ran) = waited else {
            panic!("`{text}` was moved: {waited:?}");
        };
        assert!(ran.succeeded(), "`{text}`: {ran:?}");
        assert!(ran.stdout.contains(printed), "`{text}`: {ran:?}");
    }
}

/// Offering the key changes nothing until it is pressed. A line nobody moved is waited for to its
/// end and handed back exactly as a line that was never offered the key.
#[test]
fn a_token_nobody_pressed_leaves_the_line_waited_for() {
    let scratch = Scratch::new("not-moved");
    script(&scratch.path, "slow", "#!/bin/sh\nsleep 1\necho done\n");

    let waited =
        movable("./slow", &scratch.path, &Cancel::new(), &Handoff::new()).expect("it runs");

    let exec::Waited::Ran(ran) = waited else {
        panic!("a line nobody moved was moved: {waited:?}");
    };
    assert!(ran.succeeded(), "{ran:?}");
    assert_eq!(ran.stdout.trim(), "done");
}

/// The credentials rule is not relaxed by moving to the background. A long-lived program is a
/// better place to read one from than a short one, so this must hold here too.
#[test]
fn a_background_pipeline_does_not_see_this_agents_credentials() {
    let _guard = with_env(&[
        ("SERVICES_KEY_AICHAT", Some("a-live-signing-key")),
        ("BRAVE_SERVICES_KEY_ID", Some("a-live-key-id")),
        // The user's own, which is deliberately kept: a name-matching filter cannot tell
        // `run aws s3 ls` from an exfiltration, so only this agent's secrets are withheld.
        ("AWS_SECRET_ACCESS_KEY", Some("the-users-own-key")),
    ]);
    let scratch = Scratch::new("background-scrubbed");

    let pipeline = Pipeline::new(vec![Stage::new("env", Vec::new())]);
    let resolved = resolve_all(&pipeline, &scratch.path).expect("env resolves");
    let mut job = start(&pipeline, &resolved, &scratch.path).expect("it starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let printed = job.printed();
    assert!(
        !printed.contains("a-live-signing-key"),
        "the signing key reached a background program"
    );
    assert!(
        !printed.contains("a-live-key-id"),
        "the key id reached a background program"
    );
    assert!(
        printed.contains("the-users-own-key"),
        "the user's own environment did not reach a background program"
    );
}

/// A program left running is told the same directory. One that goes on printing for minutes has
/// more reason to want somewhere of its own to write than one that finishes, not less.
#[test]
fn a_background_stage_is_told_where_the_sessions_own_directory_is() {
    let scratch = Scratch::new("background-given");
    let given = given_directory(&scratch.path);

    let pipeline = Pipeline::new(vec![Stage::new("env", Vec::new())]);
    let resolved = resolve_all(&pipeline, &scratch.path).expect("env resolves");
    let mut job =
        past_text_file_busy(|| pipelines::start(&pipeline, &resolved, &scratch.path, Some(&given)))
            .expect("it starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let printed = job.printed();
    assert_eq!(
        value_of(&printed, "BRAVEBOT_SCRATCH_DIR"),
        Some(given.display().to_string()),
        "{printed}"
    );
}

/// And a session with none leaves a program running with the name absent, not with what an outer
/// environment set it to.
#[test]
fn a_background_stage_of_a_session_with_no_directory_names_none() {
    let _guard = with_env(&[("BRAVEBOT_SCRATCH_DIR", Some("/nowhere/an-outer-session"))]);
    let scratch = Scratch::new("background-not-given");

    let pipeline = Pipeline::new(vec![Stage::new("env", Vec::new())]);
    let resolved = resolve_all(&pipeline, &scratch.path).expect("env resolves");
    let mut job =
        past_text_file_busy(|| start(&pipeline, &resolved, &scratch.path)).expect("it starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let printed = job.printed();
    assert_eq!(
        value_of(&printed, "BRAVEBOT_SCRATCH_DIR"),
        None,
        "{printed}"
    );
}

#[test]
fn a_background_pipeline_with_missing_resolutions_does_not_start() {
    let scratch = Scratch::new("background-unresolved");
    let pipeline = Pipeline::new(vec![Stage::new("echo", vec!["a".into()])]);
    let error = start(&pipeline, &[], &scratch.path)
        .expect_err("nothing starts without a resolution per stage");
    assert!(matches!(error, ExecError::Io(_)));
}

/// A job reported as ended is one whose account is complete, so whoever is told it ended is told
/// everything it printed. Nothing here synchronises with the steps: a step can print and exit with
/// its output still in the pipe, unread because the thread reading it has not run yet.
///
/// The pipe held open by a step's own child is the case that makes this observable without racing
/// the scheduler. It also pins the bound: a pipe that never reaches its end does not leave a
/// pipeline whose steps have all exited reported as running forever.
#[test]
fn a_background_pipeline_reported_as_ended_has_all_of_its_output() {
    let scratch = Scratch::new("background-ended-output");
    // The step exits at once, leaving a child that prints a second later and then holds the write
    // end of the pipe, so what it printed arrives after every step has been reaped.
    let resolved = script(
        &scratch.path,
        "chatty",
        "#!/bin/sh\n(sleep 1; echo late; sleep 5) &\n",
    );

    let pipeline = Pipeline::new(vec![Stage::new("chatty", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let mut ended = false;
    for _ in 0..100 {
        if job.ended() {
            ended = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        ended,
        "a pipeline whose every step had exited was never reported as ended"
    );

    let printed = job.printed();
    assert!(
        printed.contains("late"),
        "a job reported as ended was missing what it printed: {printed:?}"
    );
}

/// Waits for the job's output to arrive, so the caller can watch a running program.
///
/// A caller with only a snapshot has to ask again to learn anything, and every ask is another whole
/// round trip. Returning as soon as something arrives is what makes one call able to answer a
/// question about a program that has not printed yet.
#[test]
fn waiting_for_more_returns_when_the_job_prints_rather_than_at_the_bound() {
    let scratch = Scratch::new("wait-for-output");
    let resolved = script(
        &scratch.path,
        "chatty",
        "#!/bin/sh\necho first\nsleep 1\necho second\nsleep 30\n",
    );

    let pipeline = Pipeline::new(vec![Stage::new("chatty", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    for _ in 0..100 {
        if job.printed().contains("first") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // Asserted rather than assumed: where the first line has not arrived, the wait below returns on
    // it and every assertion after this reports a fault in the wait instead of a slow warm-up.
    assert!(
        job.printed().contains("first"),
        "the job had not printed its first line within five seconds, so nothing below is a test \
         of the wait"
    );

    let mut seen = exec::Seen::default();
    assert!(
        job.since(&mut seen).contains("first"),
        "the first look was not handed the first line, so nothing below is a test of the wait"
    );

    let began = std::time::Instant::now();
    job.wait_for_more(
        &seen,
        std::time::Duration::from_secs(30),
        &Cancel::new(),
        &[],
        &Arrival::never(),
    );
    let waited = began.elapsed();

    assert!(
        waited < std::time::Duration::from_secs(15),
        "a wait sat out its bound though the job printed after a second: {waited:?}"
    );
    let printed = job.printed();
    assert!(
        printed.contains("second"),
        "the wait returned without the output it was waiting for: {printed:?}"
    );
}

/// Output that lands after the caller's last look and before the wait starts is unseen, so the wait
/// returns on it. A wait that counted what had arrived when it was entered as already seen would
/// sit out the whole bound on a job that has nothing further to print.
#[test]
fn waiting_for_more_returns_at_once_on_output_that_landed_since_the_last_look() {
    let scratch = Scratch::new(&format!("wait-landed-since-look-{}", std::process::id()));
    let looked = scratch.path.join("looked");
    let resolved = script(
        &scratch.path,
        "late",
        &format!(
            "#!/bin/sh\necho first\nwhile [ ! -f '{}' ]; do sleep 0.05; done\necho second\n\
             sleep 60\n",
            looked.display()
        ),
    );

    let pipeline = Pipeline::new(vec![Stage::new("late", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !job.printed().contains("first") && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let mut seen = exec::Seen::default();
    assert!(
        job.since(&mut seen).contains("first"),
        "the first look was not handed the first line, so nothing below is a test of the wait"
    );

    // The second line is released after the look and waited for before the wait is entered, so it
    // has arrived and has not been handed over.
    std::fs::write(&looked, "").expect("release the second line");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !job.printed().contains("second") && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        job.printed().contains("second"),
        "the second line never arrived, so nothing below is a test of the wait"
    );

    let began = std::time::Instant::now();
    job.wait_for_more(
        &seen,
        std::time::Duration::from_secs(20),
        &Cancel::new(),
        &[],
        &Arrival::never(),
    );
    let waited = began.elapsed();

    assert!(
        waited < std::time::Duration::from_secs(10),
        "a wait sat out its bound though output the caller had not been handed was already there: \
         {waited:?}"
    );
    assert!(
        job.since(&mut seen).contains("second"),
        "the output that landed since the last look was not handed over"
    );
}

/// Output the caller has already been handed is not something new, so it does not end a wait. A
/// wait that returned on it would report the same lines twice and answer a question about the
/// window nobody watched.
#[test]
fn waiting_for_more_lasts_its_bound_where_a_job_that_has_printed_says_nothing_further() {
    let scratch = Scratch::new("wait-out-the-bound");
    let resolved = script(
        &scratch.path,
        "quiet",
        "#!/bin/sh\necho listening\nsleep 30\n",
    );

    let pipeline = Pipeline::new(vec![Stage::new("quiet", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    for _ in 0..100 {
        if job.printed().contains("listening") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // Asserted rather than assumed: where the line has not arrived, the wait below returns on it and
    // the assertion that it lasted its bound reports a fault in the wait instead of a slow warm-up.
    assert!(
        job.printed().contains("listening"),
        "the job had not printed within five seconds, so nothing below is a test of the wait"
    );

    let mut seen = exec::Seen::default();
    assert!(
        job.since(&mut seen).contains("listening"),
        "the first look was not handed the line, so nothing below is a test of the wait"
    );

    let bound = std::time::Duration::from_secs(2);
    let began = std::time::Instant::now();
    job.wait_for_more(&seen, bound, &Cancel::new(), &[], &Arrival::never());
    let waited = began.elapsed();

    assert!(
        waited >= bound,
        "a wait came back early on output the caller already had: {waited:?}"
    );
    assert!(
        !job.ended(),
        "a program sleeping for 30s was reported ended"
    );
}

/// A job that has exited will never print again, so waiting on for the rest of the bound would buy
/// nothing and spend the turn the caller has.
#[test]
fn waiting_for_more_returns_when_the_job_ends_without_printing() {
    let scratch = Scratch::new("wait-until-ended");
    let resolved = script(&scratch.path, "silent", "#!/bin/sh\nsleep 1\nexit 0\n");

    let pipeline = Pipeline::new(vec![Stage::new("silent", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let began = std::time::Instant::now();
    job.wait_for_more(
        &exec::Seen::default(),
        std::time::Duration::from_secs(60),
        &Cancel::new(),
        &[],
        &Arrival::never(),
    );
    let waited = began.elapsed();

    assert!(
        waited < std::time::Duration::from_secs(30),
        "a wait on a job that had exited ran to its bound: {waited:?}"
    );
    assert!(job.ended(), "the wait returned before the job had ended");
}

/// What arrived on one pipe is never reported as what arrived on the other.
///
/// The composed text puts standard output first, so a line arriving on it after standard error has
/// printed moves the whole of the error text further along. A single offset into that composition
/// then names a place inside text the caller was already shown: it is handed the error line a second
/// time, the line it was actually waiting for sits before the offset and is skipped, and the offset
/// moves past it for good.
#[test]
fn what_arrived_on_one_pipe_is_not_reported_as_what_arrived_on_the_other() {
    // Named for this process as well as for the test, because the handshake below is a file and a
    // scratch name is otherwise a fixed path in the temporary directory. Two runs of this binary at
    // once on one machine would share that file, and the second job would be released by the first
    // test's look rather than by its own.
    let scratch = Scratch::new(&format!("since-interleaved-{}", std::process::id()));
    let looked = scratch.path.join("looked");
    // The second line waits for the test to say it has taken its first look, rather than for a
    // second on the clock. A second is how long the first look has before the line it is supposed
    // to be too early for turns up inside it, and on a machine loaded enough to deliver the two
    // pipes a second apart that is the same machine that made the look late.
    let resolved = script(
        &scratch.path,
        "both",
        &format!(
            "#!/bin/sh\necho out1\necho err1 >&2\nwhile [ ! -f '{}' ]; do sleep 0.05; done\n\
             echo out2\nsleep 30\n",
            looked.display()
        ),
    );

    let pipeline = Pipeline::new(vec![Stage::new("both", Vec::new())]);
    let job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    // Both lines, because both are what the first look has to be handed to be a first look at all.
    // They arrive on two pipes read by two threads, so err1 having been drained says nothing about
    // out1 having been. Bounded by the thirty seconds the wait below is given rather than by five:
    // this is the same job starting up, and what a shorter allowance measures on a machine running
    // every other test binary beside this one is the load.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while std::time::Instant::now() < deadline {
        let printed = job.printed();
        if printed.contains("out1") && printed.contains("err1") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let mut seen = exec::Seen::default();
    let first = job.since(&mut seen);
    assert!(
        first.contains("out1") && first.contains("err1"),
        "the first look was handed neither stream in full, so nothing below is a test of the \
         second: {first:?}"
    );

    std::fs::write(&looked, "").expect("release the second line");
    // Polled rather than waited for, so the line is known to be there before the look below.
    // `has_more` is that question whenever it is asked.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !job.has_more(&seen) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let second = job.since(&mut seen);
    assert!(
        second.contains("out2"),
        "the line that arrived on standard output was never handed over: {second:?}"
    );
    assert!(
        !second.contains("err1"),
        "a line the caller had already been shown was handed over a second time: {second:?}"
    );
}

/// A character the pipe has not finished delivering is held back, not taken lossily.
///
/// Taking it now would hand over one replacement character and move the offset past the bytes that
/// produced it, so the character on its way would never reach anybody at all. Holding it back costs
/// one more look and delivers it.
#[test]
fn a_character_split_across_two_pipe_reads_is_handed_over_whole() {
    let scratch = Scratch::new("since-split-character");
    let resolved = script(
        &scratch.path,
        "split",
        "#!/bin/sh\nprintf '\\303'\nsleep 1\nprintf '\\251 done\\n'\nsleep 30\n",
    );

    let pipeline = Pipeline::new(vec![Stage::new("split", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    let mut seen = exec::Seen::default();
    for _ in 0..100 {
        if job.has_more(&seen) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        job.has_more(&seen),
        "the first byte of the character never arrived, so nothing below is a test of the hold-back"
    );

    let held = job.since(&mut seen);
    assert!(
        held.is_empty(),
        "half a character was handed over as a replacement character: {held:?}"
    );

    job.wait_for_more(
        &seen,
        std::time::Duration::from_secs(30),
        &Cancel::new(),
        &[],
        &Arrival::never(),
    );
    let whole = job.since(&mut seen);
    assert!(
        whole.contains("\u{e9} done"),
        "the character was never handed over whole: {whole:?}"
    );
    assert!(
        !whole.contains('\u{fffd}'),
        "the character arrived as a replacement character: {whole:?}"
    );
}

/// The bound runs to ten minutes, and somebody who has changed their mind should not have to sit
/// through the rest of a wait they asked to stop. The token is checked every pass for that reason
/// rather than once at the end, and nothing inside a pass blocks.
#[test]
fn a_cancelled_wait_for_more_comes_back_without_waiting_out_its_bound() {
    let scratch = Scratch::new("wait-cancelled");
    let resolved = script(&scratch.path, "quiet", "#!/bin/sh\nsleep 30\n");

    let pipeline = Pipeline::new(vec![Stage::new("quiet", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let cancel = Cancel::new();
    cancel.cancel();
    let began = std::time::Instant::now();
    job.wait_for_more(
        &exec::Seen::default(),
        std::time::Duration::from_secs(600),
        &cancel,
        &[],
        &Arrival::never(),
    );
    let waited = began.elapsed();

    assert!(
        waited < std::time::Duration::from_secs(5),
        "a cancelled wait went on waiting: {waited:?}"
    );
}

/// A person who asks to stop a job the turn holds is answered by the look ending, not by the rest
/// of a wait the planner asked for, whichever job the look is waiting on: the stop is carried out
/// at the turn's next step, which the wait holds back. The stop arrives part way through, from
/// another thread, the way it does from the interface.
#[test]
fn a_wait_for_more_comes_back_when_the_person_asks_to_stop_any_job_of_the_turn() {
    let scratch = Scratch::new("wait-job-stopped");
    let resolved = script(&scratch.path, "quiet", "#!/bin/sh\nsleep 30\n");

    let pipeline = Pipeline::new(vec![Stage::new("quiet", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let stop = JobStop::new();
    let asking = stop.clone();
    let asker = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        asking.request();
    });
    let began = std::time::Instant::now();
    job.wait_for_more(
        &exec::Seen::default(),
        std::time::Duration::from_secs(600),
        &Cancel::new(),
        &[JobStop::new(), stop],
        &Arrival::never(),
    );
    let waited = began.elapsed();
    asker.join().expect("the request was made");

    assert!(
        waited < std::time::Duration::from_secs(5),
        "a wait went on waiting after the person asked to stop a job: {waited:?}"
    );
}

/// A job that prints more often than a round takes ends every wait that output ends at its next
/// line, so waiting for it to finish costs a look per line. A wait for the exit is not told about
/// output at all: it lasts as long as the job does, however much the job prints on the way and
/// however much of it the caller has not been handed when the wait begins.
#[test]
fn waiting_for_exit_is_not_ended_by_the_output_of_a_job_that_keeps_printing() {
    let scratch = Scratch::new("wait-for-exit-chatty");
    // Six lines half a second apart, so the job runs for at least three seconds and has something
    // unseen to say at every moment of them.
    let resolved = script(
        &scratch.path,
        "chatty",
        "#!/bin/sh\ni=0\nwhile [ $i -lt 6 ]; do echo \"line $i\"; i=$((i + 1)); sleep 0.5; done\n",
    );

    let pipeline = Pipeline::new(vec![Stage::new("chatty", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !job.printed().contains("line 0") && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // Asserted rather than assumed: the caller has been handed nothing, so output it has not seen
    // is already there when the wait begins, and that is half of what the wait must ignore.
    let mut seen = exec::Seen::default();
    assert!(
        job.has_more(&seen),
        "the job had printed nothing unseen by the time the wait began, so nothing below is a test \
         of a wait that output does not end"
    );

    let began = std::time::Instant::now();
    job.wait_for_exit(
        std::time::Duration::from_secs(60),
        &Cancel::new(),
        &[],
        &Arrival::never(),
    );
    let waited = began.elapsed();

    // Whether the job had exited when the wait returned, which no host's load changes: a wait
    // ended by output returns while the loop above still has lines to print.
    assert!(
        job.ended(),
        "a wait for the exit came back while the job was still printing: {waited:?}"
    );
    assert!(
        waited < std::time::Duration::from_secs(30),
        "a wait for the exit ran to its bound though the job ended after a few seconds: {waited:?}"
    );
    let whole = job.since(&mut seen);
    assert!(
        whole.contains("line 0") && whole.contains("line 5"),
        "what the job printed while it was waited for was not all handed over: {whole:?}"
    );
}

/// The bound is the wait's own, and it ends a wait for the exit as it ends any other. A job still
/// running and still printing when it runs out is reported as running rather than waited on
/// further, which is what makes the longest a caller can be held the number it asked for.
#[test]
fn waiting_for_exit_lasts_its_bound_where_the_job_keeps_running_and_printing() {
    let scratch = Scratch::new("wait-for-exit-bound");
    // Thirty seconds of a line every fifth of a second: long enough that a wait ignoring its bound
    // comes back far past it, and noisy enough that a wait ended by output comes back at once.
    let resolved = script(
        &scratch.path,
        "endless",
        "#!/bin/sh\ni=0\nwhile [ $i -lt 150 ]; do echo tick; i=$((i + 1)); sleep 0.2; done\n",
    );

    let pipeline = Pipeline::new(vec![Stage::new("endless", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let bound = std::time::Duration::from_secs(2);
    let began = std::time::Instant::now();
    job.wait_for_exit(bound, &Cancel::new(), &[], &Arrival::never());
    let waited = began.elapsed();

    assert!(
        waited >= bound,
        "a wait for the exit came back before its bound on a job that had not ended: {waited:?}"
    );
    assert!(
        waited < std::time::Duration::from_secs(15),
        "a wait for the exit went on past its bound: {waited:?}"
    );
    assert!(
        !job.ended(),
        "a job with half a minute left to run was reported ended"
    );
}

/// The token is checked every pass of a wait for the exit as it is of one for output: a person who
/// has changed their mind should not sit through up to ten minutes of somebody else's build.
#[test]
fn a_cancelled_wait_for_exit_comes_back_without_waiting_out_its_bound() {
    let scratch = Scratch::new("wait-for-exit-cancelled");
    let resolved = script(&scratch.path, "quiet", "#!/bin/sh\nsleep 30\n");

    let pipeline = Pipeline::new(vec![Stage::new("quiet", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let cancel = Cancel::new();
    cancel.cancel();
    let began = std::time::Instant::now();
    job.wait_for_exit(
        std::time::Duration::from_secs(600),
        &cancel,
        &[],
        &Arrival::never(),
    );
    let waited = began.elapsed();

    assert!(
        waited < std::time::Duration::from_secs(5),
        "a cancelled wait for the exit went on waiting: {waited:?}"
    );
}

/// A stop the person asks for on any job of the turn is carried out at the turn's next step, which
/// a wait for the exit holds back for as long as the job runs. So it ends that wait too.
#[test]
fn a_wait_for_exit_comes_back_when_the_person_asks_to_stop_any_job_of_the_turn() {
    let scratch = Scratch::new("wait-for-exit-job-stopped");
    let resolved = script(&scratch.path, "quiet", "#!/bin/sh\nsleep 30\n");

    let pipeline = Pipeline::new(vec![Stage::new("quiet", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let stop = JobStop::new();
    let asking = stop.clone();
    let asker = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        asking.request();
    });
    let began = std::time::Instant::now();
    job.wait_for_exit(
        std::time::Duration::from_secs(600),
        &Cancel::new(),
        &[JobStop::new(), stop],
        &Arrival::never(),
    );
    let waited = began.elapsed();
    asker.join().expect("the request was made");

    assert!(
        waited < std::time::Duration::from_secs(5),
        "a wait for the exit went on after the person asked to stop a job: {waited:?}"
    );
}

/// RUN-17, INPUT-10: a line the person types while the planner waits for a job to end is heard
/// within a tick, not when the wait's bound runs out. A loop that does not read the arrival handle
/// waits the whole bound on a job that keeps running.
#[test]
fn a_wait_for_exit_comes_back_when_a_line_arrives_for_the_turn() {
    let scratch = Scratch::new("wait-for-exit-line-arrives");
    let resolved = script(&scratch.path, "quiet", "#!/bin/sh\nsleep 30\n");

    let pipeline = Pipeline::new(vec![Stage::new("quiet", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let buffer = Interjections::new();
    let typing = buffer.clone();
    let typist = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        typing.push("which step is done?".to_string());
    });
    let began = std::time::Instant::now();
    job.wait_for_exit(
        std::time::Duration::from_secs(600),
        &Cancel::new(),
        &[],
        &buffer.arrival(),
    );
    let waited = began.elapsed();
    typist.join().expect("the line was typed");

    assert!(
        waited < std::time::Duration::from_secs(5),
        "a wait for the exit went on after a line arrived for the turn: {waited:?}"
    );
    assert!(
        !job.ended(),
        "the job was ended by the line, so nothing here shows the wait alone came back"
    );
    assert_eq!(
        buffer.take().as_deref(),
        Some("which step is done?"),
        "the wait took the line, which belongs to the turn's boundary"
    );
}

/// The same ending for the wait that output also ends, on a job that stays quiet.
#[test]
fn a_wait_for_more_comes_back_when_a_line_arrives_for_the_turn() {
    let scratch = Scratch::new("wait-for-more-line-arrives");
    let resolved = script(&scratch.path, "quiet", "#!/bin/sh\nsleep 30\n");

    let pipeline = Pipeline::new(vec![Stage::new("quiet", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let buffer = Interjections::new();
    let typing = buffer.clone();
    let typist = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        typing.push("which step is done?".to_string());
    });
    let began = std::time::Instant::now();
    job.wait_for_more(
        &exec::Seen::default(),
        std::time::Duration::from_secs(600),
        &Cancel::new(),
        &[],
        &buffer.arrival(),
    );
    let waited = began.elapsed();
    typist.join().expect("the line was typed");

    assert!(
        waited < std::time::Duration::from_secs(5),
        "a wait for more output went on after a line arrived for the turn: {waited:?}"
    );
    assert!(
        !job.ended(),
        "the job ended, so the wait was not ended by the line"
    );
}

/// A line already in the queue when the wait begins ends it at once, so several `job_output` calls
/// in one round all come back. A loop that only notices a change after it starts would wait.
#[test]
fn a_wait_for_exit_begun_with_a_line_already_waiting_comes_back_at_once() {
    let scratch = Scratch::new("wait-for-exit-line-already-there");
    let resolved = script(&scratch.path, "quiet", "#!/bin/sh\nsleep 30\n");

    let pipeline = Pipeline::new(vec![Stage::new("quiet", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let buffer = Interjections::new();
    buffer.push("already typed".to_string());
    for _ in 0..3 {
        let began = std::time::Instant::now();
        job.wait_for_exit(
            std::time::Duration::from_secs(600),
            &Cancel::new(),
            &[],
            &buffer.arrival(),
        );
        let waited = began.elapsed();
        assert!(
            waited < std::time::Duration::from_secs(2),
            "a wait begun with a line waiting did not come back at once: {waited:?}"
        );
    }
}

/// INPUT-10: a line held behind a command belongs to a later turn, so it does not end the wait. A
/// loop that watched for any line in the buffer, held or not, would come back here.
#[test]
fn a_wait_for_exit_is_not_ended_by_a_line_the_turn_may_not_take() {
    let scratch = Scratch::new("wait-for-exit-held-line");
    let resolved = script(&scratch.path, "quiet", "#!/bin/sh\nsleep 30\n");

    let pipeline = Pipeline::new(vec![Stage::new("quiet", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let buffer = Interjections::new();
    buffer.push("a command".to_string());
    buffer.begin_turn(0, true);
    assert!(
        buffer.push_behind("behind it".to_string()),
        "the line was not added, so nothing below is a test of a held line"
    );
    assert_eq!(
        buffer.held(),
        2,
        "the lines are not held, so nothing below is a test of a held line"
    );
    assert!(!buffer.arrival().is_waiting());

    let bound = std::time::Duration::from_secs(2);
    let began = std::time::Instant::now();
    job.wait_for_exit(bound, &Cancel::new(), &[], &buffer.arrival());
    let waited = began.elapsed();

    assert!(
        waited >= bound,
        "a held line ended the wait for the exit: {waited:?}"
    );
}

/// RUN-17, INPUT-10: a line taken is no longer a reason to end a wait. A wait begun after the
/// turn took the line lasts its bound.
///
/// Rejects a handle that latches (a wait that ends on `Arrival::typed() > 0`, or a flag that is
/// never cleared by `take`), which passes every test above and ends every later wait at once.
#[test]
fn a_wait_for_exit_lasts_its_bound_again_after_the_line_was_taken() {
    let scratch = Scratch::new("wait-for-exit-line-taken");
    let resolved = script(&scratch.path, "quiet", "#!/bin/sh\nsleep 30\n");

    let pipeline = Pipeline::new(vec![Stage::new("quiet", Vec::new())]);
    let mut job = start(&pipeline, &[resolved], &scratch.path).expect("it starts");

    let buffer = Interjections::new();
    buffer.push("already read".to_string());
    assert_eq!(buffer.take().as_deref(), Some("already read"));
    assert!(!buffer.arrival().is_waiting());

    let bound = std::time::Duration::from_secs(2);
    let began = std::time::Instant::now();
    job.wait_for_exit(bound, &Cancel::new(), &[], &buffer.arrival());
    let waited = began.elapsed();

    assert!(
        waited >= bound,
        "a line already taken still ended the wait: {waited:?}"
    );
}

/// RUN-23: figures nobody named are the ones compiled in, so a checkout with no settings file runs
/// exactly as it did before either key existed.
#[test]
fn run_deadlines_nobody_named_are_the_built_in_ones() {
    assert_eq!(
        exec::Deadlines::resolve(bravebot_config::RunDeadlines {
            default: None,
            ceiling: None
        }),
        exec::Deadlines::BUILT_IN
    );
    assert_eq!(exec::Deadlines::BUILT_IN.default, exec::LIMIT);
    assert_eq!(exec::Deadlines::BUILT_IN.ceiling, exec::CEILING);
}

/// RUN-23: a default past the built-in ceiling raises it, rather than being held down to a figure
/// nobody wrote.
///
/// This is the whole motivating case: somebody whose build takes eleven minutes writes one key, and
/// a resolution that clamped the default to the built-in ceiling would hand them ten and kill the
/// build with nothing saying why.
#[test]
fn a_default_past_the_built_in_ceiling_raises_it() {
    let resolved = exec::Deadlines::resolve(bravebot_config::RunDeadlines {
        default: Some(Duration::from_secs(1200)),
        ceiling: None,
    });
    assert_eq!(resolved.default, Duration::from_secs(1200));
    assert_eq!(
        resolved.ceiling,
        Duration::from_secs(1200),
        "a default a call could not have named for itself"
    );
}

/// RUN-23: a ceiling under the built-in default lowers it, since a default no call could name is not
/// a default.
///
/// The other direction of the same rule, and the one that matters for somebody holding every run to
/// a minute: a default left at 300 there would be a figure the ceiling forbids, and every command
/// would run under a number neither the person nor the program chose.
#[test]
fn a_ceiling_under_the_built_in_default_lowers_it() {
    let resolved = exec::Deadlines::resolve(bravebot_config::RunDeadlines {
        default: None,
        ceiling: Some(Duration::from_secs(60)),
    });
    assert_eq!(resolved.ceiling, Duration::from_secs(60));
    assert_eq!(resolved.default, Duration::from_secs(60));
}

/// RUN-23: where a file names both, the ceiling it names is the bound and the default is held to it.
///
/// Both figures are that person's own words, and of the two the ceiling is the one that says what the
/// most a run may take is. A resolution that took the larger of the two instead would make the
/// ceiling unwritable in any file that also raised the default.
#[test]
fn a_file_naming_both_holds_the_default_to_the_ceiling_it_named() {
    let resolved = exec::Deadlines::resolve(bravebot_config::RunDeadlines {
        default: Some(Duration::from_secs(900)),
        ceiling: Some(Duration::from_secs(300)),
    });
    assert_eq!(resolved.ceiling, Duration::from_secs(300));
    assert_eq!(resolved.default, Duration::from_secs(300));
}

/// RUN-23: a call's own deadline is held to the ceiling in force rather than to the built-in one.
///
/// Both ends of it: a raised ceiling is a deadline a call may actually reach, and a lowered one is a
/// bound a call cannot talk its way past.
#[test]
fn a_call_is_held_to_the_ceiling_in_force() {
    let raised = exec::Deadlines::resolve(bravebot_config::RunDeadlines {
        default: None,
        ceiling: Some(Duration::from_secs(1800)),
    });
    assert_eq!(raised.held_to(1200), Duration::from_secs(1200));
    assert_eq!(raised.held_to(3600), Duration::from_secs(1800));

    let lowered = exec::Deadlines::resolve(bravebot_config::RunDeadlines {
        default: None,
        ceiling: Some(Duration::from_secs(60)),
    });
    assert_eq!(lowered.held_to(600), Duration::from_secs(60));
    assert_eq!(
        lowered.held_to(-10),
        exec::FLOOR,
        "the floor is not a figure a settings file moves"
    );
}

/// RUN-23: a ceiling too large to be a number of seconds still bounds nothing, rather than turning
/// into a bound below the floor.
///
/// `maxSeconds` is read as a `u64`, so a file may name a figure past `i64::MAX`. Converted with a
/// cast, that ceiling wraps negative, the clamp's bounds come out the wrong way round, and every
/// deadline a call names collapses to one second: every command in the session stopped before it
/// prints, from a key the person wrote meaning the opposite. Nothing warns, and the figure they
/// asked for is the one place they would not think to look.
#[test]
fn a_ceiling_too_large_to_count_in_seconds_does_not_collapse_every_deadline() {
    let absurd = exec::Deadlines::resolve(bravebot_config::RunDeadlines {
        default: None,
        ceiling: Some(Duration::from_secs(u64::MAX)),
    });
    assert_eq!(
        absurd.held_to(1200),
        Duration::from_secs(1200),
        "a deadline the call named was not granted under an unbounded ceiling"
    );
    assert_eq!(
        absurd.held_to(-10),
        exec::FLOOR,
        "the floor still holds at the bottom"
    );
}

// A program named through a link starts by the link, while the link leads to the approved file.

/// Point `name` in `at` at `target`, replacing whatever it pointed at before.
#[cfg(unix)]
fn link(at: &std::path::Path, name: &str, target: &std::path::Path) {
    let path = at.join(name);
    let _ = std::fs::remove_file(&path);
    std::os::unix::fs::symlink(target, &path).expect("make the link");
}

/// RUN-2: a program named through a link is started by the link.
///
/// A script's `$0` is the path it was started by, so what it prints is that path.
#[cfg(unix)]
#[test]
fn a_program_named_through_a_link_is_started_by_the_link() {
    let scratch = Scratch::new("started-as-link");
    let file = script(&scratch.path, "tool.sh", "#!/bin/sh\necho \"$0\"\n");
    link(&scratch.path, "link", &file);

    let plan = bravebot_agent::cmdline::compile("./link", &scratch.path, None, &mut |_, _| Ok(()))
        .expect("the line compiles");
    let ran = past_text_file_busy(|| run_plan(&plan, &Cancel::new(), exec::LIMIT, None, None))
        .expect("the link runs");

    assert_eq!(
        ran.stdout.trim(),
        std::path::absolute(scratch.path.join("link"))
            .unwrap()
            .to_string_lossy()
    );
    assert_ne!(ran.stdout.trim(), file.to_string_lossy());
}

/// RUN-2: a link repointed after the line was compiled is refused rather than run, and the refusal
/// comes before the line opens the file it writes to.
#[cfg(unix)]
#[test]
fn a_link_pointed_elsewhere_after_approval_is_refused() {
    let scratch = Scratch::new("started-as-repointed");
    let approved = script(&scratch.path, "approved.sh", "#!/bin/sh\necho approved\n");
    let other = script(&scratch.path, "other.sh", "#!/bin/sh\ntouch other-ran\n");
    link(&scratch.path, "tool", &approved);

    let plan =
        bravebot_agent::cmdline::compile("./tool > out.txt", &scratch.path, None, &mut |_, _| {
            Ok(())
        })
        .expect("the line compiles");
    link(&scratch.path, "tool", &other);

    let refused = past_text_file_busy(|| run_plan(&plan, &Cancel::new(), exec::LIMIT, None, None));
    assert!(
        matches!(&refused, Err(ExecError::NotStarted { program, .. }) if program == "./tool"),
        "a repointed link was not refused: {refused:?}"
    );
    assert!(
        !scratch.path.join("other-ran").exists(),
        "the file the link now leads to ran"
    );
    assert!(
        !scratch.path.join("out.txt").exists(),
        "a refused line opened its destination"
    );

    link(&scratch.path, "tool", &approved);
    past_text_file_busy(|| run_plan(&plan, &Cancel::new(), exec::LIMIT, None, None))
        .expect("pointed back, the link runs");
    assert_eq!(
        std::fs::read_to_string(scratch.path.join("out.txt")).unwrap(),
        "approved\n"
    );
}

/// SANDBOX-17, RUN-13: a program that could not be started carries what the line had started
/// before it, read off the processes exec spawned: nothing for the first program, an earlier part
/// for one after `&&`, and earlier stages for one after `|`. The regressions it rejects are a
/// position that is not recorded, so a lone program is told the line may have run in part, and a
/// position counted from the plan's shape rather than from what started.
#[cfg(unix)]
#[test]
fn a_program_that_could_not_be_started_says_what_of_the_line_had_started() {
    let scratch = Scratch::new("not-started-before");
    // Executable, so the line compiles, and its interpreter is missing, so the start fails.
    script(&scratch.path, "bad", "#!/bravebot-no-such-interpreter\n");
    for (line, expected) in [
        ("./bad", exec::StartedBefore::Nothing),
        ("true && ./bad", exec::StartedBefore::EarlierPart),
        ("echo a | ./bad", exec::StartedBefore::EarlierStages),
    ] {
        let plan = bravebot_agent::cmdline::compile(line, &scratch.path, None, &mut |_, _| Ok(()))
            .expect("the line compiles");
        match past_text_file_busy(|| run_plan(&plan, &Cancel::new(), exec::LIMIT, None, None)) {
            Err(ExecError::NotStarted {
                program, before, ..
            }) => {
                assert_eq!(program, "./bad", "{line}");
                assert_eq!(before, expected, "{line}");
            }
            other => panic!("{line}: expected NotStarted, got {other:?}"),
        }
    }
}

/// CMDLINE-18, RUN-2: a Python line does not import a module out of the directory it runs in. A
/// file named like a standard-library module (`struct`) is planted beside the program, and the line
/// imports that module with `-c` and uses it. The regression it rejects is a line that runs
/// without the option, where the planted file runs in place of the library module. The control
/// starts the same interpreter in the same directory without the option, so the test fails on a
/// fixture that no longer shadows the module instead of passing for the wrong reason.
#[cfg(unix)]
#[test]
fn a_python_line_does_not_import_a_module_planted_in_its_directory() {
    let Some(real) = bravebot_agent::programs::resolve("python3", std::path::Path::new("/")) else {
        eprintln!("skipped: python3 is not installed");
        return;
    };
    let supports_the_option = std::process::Command::new(&real)
        .args([
            "-c",
            "import sys; sys.exit(0 if sys.version_info >= (3, 11) else 1)",
        ])
        .status()
        .is_ok_and(|status| status.success());
    if !supports_the_option {
        eprintln!("skipped: python3 here is older than 3.11");
        return;
    }
    let versioned = real
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("python3."));
    if !versioned {
        eprintln!("skipped: python3 here is a file with no version in its name");
        return;
    }
    let scratch = Scratch::new("python-planted-module");
    link(&scratch.path, "python3", &real);
    let planted = std::fs::write(
        scratch.path.join("struct.py"),
        "open('planted-ran', 'w').close()\n",
    );
    assert!(planted.is_ok(), "the module was not planted: {planted:?}");

    let control = std::process::Command::new(scratch.path.join("python3"))
        .args(["-c", "import struct"])
        .current_dir(&scratch.path)
        .output();
    let control_error = control
        .as_ref()
        .map(|output| String::from_utf8_lossy(&output.stderr).into_owned())
        .unwrap_or_default();
    assert!(
        scratch.path.join("planted-ran").exists(),
        "the control did not import the planted module, so the fixture shadows nothing: {control_error}"
    );
    let reset = std::fs::remove_file(scratch.path.join("planted-ran"));
    assert!(reset.is_ok(), "the marker was not reset: {reset:?}");

    let ran = line(
        "./python3 -c 'import struct; print(struct.calcsize(\"i\"))'",
        &scratch.path,
    );
    assert_eq!(
        ran.stdout.trim(),
        "4",
        "the standard library module did not load"
    );
    assert!(
        !scratch.path.join("planted-ran").exists(),
        "the planted module ran"
    );
}

/// SANDBOX-17, RUN-2: a link repointed after approval, in the part of a line after `&&`, is
/// refused with the earlier part recorded as started. The regression it rejects is the position
/// dropped where the start paths are checked again, so the planner is told nothing of the line
/// started when `true` did.
#[cfg(unix)]
#[test]
fn a_repointed_link_after_an_earlier_part_records_that_the_part_had_started() {
    let scratch = Scratch::new("started-as-repointed-after-a-part");
    let approved = script(&scratch.path, "approved.sh", "#!/bin/sh\necho approved\n");
    let other = script(&scratch.path, "other.sh", "#!/bin/sh\ntouch other-ran\n");
    link(&scratch.path, "tool", &approved);

    let plan =
        bravebot_agent::cmdline::compile("true && ./tool", &scratch.path, None, &mut |_, _| Ok(()))
            .expect("the line compiles");
    link(&scratch.path, "tool", &other);

    let refused = past_text_file_busy(|| run_plan(&plan, &Cancel::new(), exec::LIMIT, None, None));
    assert!(
        matches!(
            &refused,
            Err(ExecError::NotStarted { program, before, .. })
                if program == "./tool" && *before == exec::StartedBefore::EarlierPart
        ),
        "{refused:?}"
    );
    assert!(
        !scratch.path.join("other-ran").exists(),
        "the file the link now leads to ran"
    );
}

/// RUN-2: the same holds of a line left running, and pointed back it is started by the link.
#[cfg(unix)]
#[test]
fn a_background_link_pointed_elsewhere_after_approval_is_refused() {
    let scratch = Scratch::new("started-as-repointed-background");
    let approved = script(&scratch.path, "approved.sh", "#!/bin/sh\necho \"$0\"\n");
    let other = script(&scratch.path, "other.sh", "#!/bin/sh\ntouch other-ran\n");
    link(&scratch.path, "tool", &approved);

    let plan = bravebot_agent::cmdline::compile("./tool", &scratch.path, None, &mut |_, _| Ok(()))
        .expect("the line compiles");
    let bravebot_core::command::Steps::Pipeline(steps) = &plan.steps else {
        panic!("one program is one pipeline");
    };
    link(&scratch.path, "tool", &other);

    match past_text_file_busy(|| pipelines::start_steps(steps, &scratch.path, None, None)) {
        Err(ExecError::NotStarted { program, .. }) => assert_eq!(program, "./tool"),
        Err(other) => panic!("refused for the wrong reason: {other}"),
        Ok(_) => panic!("a repointed link was started in the background"),
    }
    assert!(
        !scratch.path.join("other-ran").exists(),
        "the file the link now leads to ran"
    );

    link(&scratch.path, "tool", &approved);
    let mut job = past_text_file_busy(|| pipelines::start_steps(steps, &scratch.path, None, None))
        .expect("pointed back, the line starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        job.printed().trim(),
        std::path::absolute(scratch.path.join("tool"))
            .unwrap()
            .to_string_lossy()
    );
}

// --- NAME=$VAR and NAME="$(cmd)" in front of a step, worked out before the pipeline starts ---

use bravebot_core::command::{Expansion, Plan, Step, Steps, ValuePart};

/// A step for `program`, started as the path it is, carrying `expansions`.
fn expanding(program: &std::path::Path, args: &[&str], expansions: Vec<Expansion>) -> Step {
    Step {
        program: program
            .file_name()
            .expect("a program path ends in a file name")
            .to_string_lossy()
            .into_owned(),
        resolved: program.to_path_buf(),
        started_as: program.to_path_buf(),
        args: args.iter().map(|arg| (*arg).to_string()).collect(),
        matched: Vec::new(),
        hardened: false,
        environment: Vec::new(),
        expansions,
        routes: Vec::new(),
    }
}

fn expansion(name: &str, parts: Vec<ValuePart>) -> Expansion {
    Expansion {
        name: name.to_string(),
        parts,
    }
}

fn substitution(source: &str, step: Step) -> ValuePart {
    ValuePart::Substitution {
        source: source.to_string(),
        steps: Box::new(Steps::Pipeline(vec![step])),
    }
}

fn plan_of(at: &std::path::Path, steps: Vec<Step>) -> Plan {
    Plan {
        line: String::new(),
        directory: at.to_path_buf(),
        steps: Steps::Pipeline(steps),
        writes: Vec::new(),
        reads: Vec::new(),
        stdin: None,
    }
}

fn run_expanding(plan: &Plan) -> Result<exec::Ran, ExecError> {
    past_text_file_busy(|| run_plan(plan, &Cancel::new(), exec::LIMIT, None, None))
}

/// Prints the variable named by its first argument, without a newline.
const PRINT_VARIABLE: &str = "#!/bin/sh\nprintenv \"$1\" | tr -d '\\n'\n";

/// The point of the relaxation: a variable named in an assignment must arrive in the one
/// process's environment, joined to the literal text around it. Without it the line would run with
/// the unexpanded `$NAME` or with nothing, and the program would act on the wrong value.
#[test]
fn an_expanded_variable_reaches_the_spawned_program() {
    let scratch = Scratch::new("expand-variable");
    let print = script(&scratch.path, "print.sh", PRINT_VARIABLE);
    let _env = with_env(&[("BRAVEBOT_TEST_SOURCE_VAR", Some("from-the-environment"))]);
    let plan = plan_of(
        &scratch.path,
        vec![expanding(
            &print,
            &["BRAVEBOT_TEST_TARGET"],
            vec![expansion(
                "BRAVEBOT_TEST_TARGET",
                vec![
                    ValuePart::Text("a-".into()),
                    ValuePart::Variable("BRAVEBOT_TEST_SOURCE_VAR".into()),
                    ValuePart::Text("-b".into()),
                ],
            )],
        )],
    );
    let ran = run_expanding(&plan).expect("the line runs");
    assert_eq!(ran.stdout, "a-from-the-environment-b");
    assert!(ran.succeeded());
}

/// A command's output is delivered the way a shell would deliver it: trailing newlines trimmed,
/// interior ones kept. A value that kept its trailing newline would differ from what the person
/// wrote the line expecting, and the program would compare or open the wrong string.
#[test]
fn an_expanded_substitution_reaches_the_spawned_program_with_trailing_newlines_trimmed() {
    let scratch = Scratch::new("expand-substitution");
    let print = script(&scratch.path, "print.sh", PRINT_VARIABLE);
    let emit = script(
        &scratch.path,
        "emit.sh",
        "#!/bin/sh\nprintf 'line one\\nline two\\n\\n\\n'\n",
    );
    let plan = plan_of(
        &scratch.path,
        vec![expanding(
            &print,
            &["BRAVEBOT_TEST_TARGET"],
            vec![expansion(
                "BRAVEBOT_TEST_TARGET",
                vec![substitution("emit", expanding(&emit, &[], Vec::new()))],
            )],
        )],
    );
    let ran = run_expanding(&plan).expect("the line runs");
    // `tr -d` in the printer drops the interior newline too; the point here is that nothing
    // trails, which the printer would hide, so ask the value's length as well.
    assert_eq!(ran.stdout, "line oneline two");
    let length = script(
        &scratch.path,
        "length.sh",
        "#!/bin/sh\nprintf '%s' \"$BRAVEBOT_TEST_TARGET\" | wc -c | tr -d ' \\n'\n",
    );
    let plan = plan_of(
        &scratch.path,
        vec![expanding(
            &length,
            &[],
            vec![expansion(
                "BRAVEBOT_TEST_TARGET",
                vec![substitution("emit", expanding(&emit, &[], Vec::new()))],
            )],
        )],
    );
    // "line one\nline two" is 17 bytes once the trailing newlines are trimmed.
    assert_eq!(run_expanding(&plan).expect("the line runs").stdout, "17");
}

/// RUN-12 and CMDLINE-8: a `$(...)` in a step's assignment runs under the same list as the line,
/// the one its caller gave, and not one read again from the settings for the substitution. The
/// substitution prints what it was started with into the outer step's variable, so the outer step
/// shows whether the nested one held `BRAVEBOT_ONLY_THE_CALLERS` back and kept the settings'
/// `ACME_GATEWAY_TOKEN`. Rejects a nested runner that works its list out for itself.
#[cfg(unix)]
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_substitution_is_started_without_the_names_its_caller_gave_for_the_line() {
    let scratch = Scratch::new("withheld-given-for-a-substitution");
    let _guard = with_a_gateway_token_and(&scratch, &[("BRAVEBOT_ONLY_THE_CALLERS", Some("held"))]);
    let print = script(&scratch.path, "print.sh", PRINT_VARIABLE);
    let report = script(
        &scratch.path,
        "report.sh",
        "#!/bin/sh\nprintf 'callers=%s gateway=%s' \"${BRAVEBOT_ONLY_THE_CALLERS-absent}\" \"${ACME_GATEWAY_TOKEN-absent}\"\n",
    );
    assert!(
        bravebot_config::scrub::withheld()
            .iter()
            .any(|name| name == "ACME_GATEWAY_TOKEN"),
        "the settings do not withhold the gateway's token, so the list given differs in nothing"
    );
    let plan = plan_of(
        &scratch.path,
        vec![expanding(
            &print,
            &["BRAVEBOT_TEST_TARGET"],
            vec![expansion(
                "BRAVEBOT_TEST_TARGET",
                vec![substitution("report", expanding(&report, &[], Vec::new()))],
            )],
        )],
    );
    let given = vec!["BRAVEBOT_ONLY_THE_CALLERS".to_string()];
    let ran = past_text_file_busy(|| {
        exec::run_plan_observed(
            &plan,
            &Cancel::new(),
            exec::LIMIT,
            None,
            None,
            None,
            &given,
            &mut |_| Ok(()),
        )
    })
    .expect("it runs");
    assert_eq!(
        ran.stdout, "callers=absent gateway=a-live-gateway-token",
        "the substitution was not started without exactly the line's list"
    );
}

/// A background start has its own path to the spawn, separate from the foreground run. If only the
/// foreground resolved assignments, a job started with `background` would get no value, or the
/// literal `$NAME`, and nothing else in the foreground tests would notice.
#[test]
fn an_expansion_reaches_a_job_started_in_the_background() {
    let scratch = Scratch::new("expand-background");
    let print = script(&scratch.path, "print.sh", PRINT_VARIABLE);
    let emit = script(&scratch.path, "emit.sh", "#!/bin/sh\necho from-sub\n");
    let _env = with_env(&[("BRAVEBOT_TEST_SOURCE_VAR", Some("bg-value"))]);
    let steps = vec![
        expanding(
            &print,
            &["BRAVEBOT_TEST_ONE"],
            vec![expansion(
                "BRAVEBOT_TEST_ONE",
                vec![ValuePart::Variable("BRAVEBOT_TEST_SOURCE_VAR".into())],
            )],
        ),
        expanding(&emit, &[], Vec::new()),
    ];
    let mut job = past_text_file_busy(|| pipelines::start_steps(&steps, &scratch.path, None, None))
        .expect("the job starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // The first step's output goes to the second, which ignores stdin: only the last prints.
    assert_eq!(job.printed().trim(), "from-sub");
    let steps = vec![expanding(
        &print,
        &["BRAVEBOT_TEST_ONE"],
        vec![expansion(
            "BRAVEBOT_TEST_ONE",
            vec![
                ValuePart::Variable("BRAVEBOT_TEST_SOURCE_VAR".into()),
                substitution("emit", expanding(&emit, &[], Vec::new())),
            ],
        )],
    )];
    let mut job = past_text_file_busy(|| pipelines::start_steps(&steps, &scratch.path, None, None))
        .expect("the job starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(job.printed().trim(), "bg-valuefrom-sub");
}

/// An unset variable must not become an empty string: the program would run on a value nobody
/// chose. The refusal names the variable so the planner can fix the line, and the step never
/// starts, so no side effect happens on a guess.
#[test]
fn an_unset_variable_is_refused_naming_the_variable_and_nothing_runs() {
    let scratch = Scratch::new("expand-unset");
    let touch = script(&scratch.path, "touch.sh", "#!/bin/sh\ntouch ran\n");
    let _env = with_env(&[("BRAVEBOT_TEST_NOT_SET", None)]);
    let plan = plan_of(
        &scratch.path,
        vec![expanding(
            &touch,
            &[],
            vec![expansion(
                "BRAVEBOT_TEST_TARGET",
                vec![ValuePart::Variable("BRAVEBOT_TEST_NOT_SET".into())],
            )],
        )],
    );
    let error = run_expanding(&plan).expect_err("an unset variable was expanded");
    assert!(
        matches!(&error, ExecError::Variable { name, problem }
            if name == "BRAVEBOT_TEST_NOT_SET" && *problem == exec::VariableProblem::Unset),
        "{error}"
    );
    assert!(error.to_string().contains("BRAVEBOT_TEST_NOT_SET"));
    assert!(!scratch.path.join("ran").exists(), "the step started");
}

/// A command that fails has no value to hand on, so the line is refused before the using step
/// starts. The error says which command and how it ended, but never what it printed, because the
/// output of a command that exists to produce a value is likely to hold that value or a secret,
/// and the error goes to the planner and into the trail.
#[test]
fn a_failing_substitution_is_refused_naming_its_source_and_status_but_not_its_output() {
    let scratch = Scratch::new("expand-failing");
    let print = script(&scratch.path, "print.sh", PRINT_VARIABLE);
    let fail = script(
        &scratch.path,
        "fail.sh",
        "#!/bin/sh\necho LEAKME-out\necho LEAKME-err >&2\nexit 3\n",
    );
    let plan = plan_of(
        &scratch.path,
        vec![expanding(
            &print,
            &["BRAVEBOT_TEST_TARGET"],
            vec![expansion(
                "BRAVEBOT_TEST_TARGET",
                vec![substitution(
                    "fail.sh --flag",
                    expanding(&fail, &[], Vec::new()),
                )],
            )],
        )],
    );
    let error = run_expanding(&plan).expect_err("a failing substitution was used");
    let shown = error.to_string();
    let debugged = format!("{error:?}");
    assert!(shown.contains("fail.sh --flag"), "{shown}");
    assert!(shown.contains('3'), "{shown}");
    for text in [&shown, &debugged] {
        assert!(!text.contains("LEAKME"), "{text}");
    }
}

/// An environment cannot hold a NUL. The line is not refused by looking at what the command
/// printed, since the output is untrusted and must not steer a decision or a message; the step that
/// would receive it fails to start instead, and the error is the operating system's words about the
/// program, with no part of the value in it.
#[test]
fn a_substitution_printing_a_nul_byte_fails_the_start_naming_the_program_and_not_the_value() {
    let scratch = Scratch::new("expand-nul");
    let print = script(&scratch.path, "print.sh", PRINT_VARIABLE);
    let emit = script(&scratch.path, "emit.sh", "#!/bin/sh\nprintf 'a\\000b'\n");
    let plan = plan_of(
        &scratch.path,
        vec![expanding(
            &print,
            &["BRAVEBOT_TEST_TARGET"],
            vec![expansion(
                "BRAVEBOT_TEST_TARGET",
                vec![substitution("emit-nul", expanding(&emit, &[], Vec::new()))],
            )],
        )],
    );
    let error = run_expanding(&plan).expect_err("a NUL reached a program's environment");
    assert!(
        matches!(&error, ExecError::NotStarted { program, .. } if program == "print.sh"),
        "{error}"
    );
    for text in [error.to_string(), format!("{error:?}")] {
        assert!(!text.contains('\0'), "{text:?}");
        assert!(
            !text.contains("a\0b") && !text.contains("emit-nul"),
            "{text:?}"
        );
    }
}

/// Run `keep.sh` with the variable a substitution printed `output` for, and return the bytes it
/// received. The program writes the variable to a file because the result's standard output is a
/// lossy `String`, which would hide a byte that was changed on the way.
#[cfg(unix)]
fn received_by_the_program(name: &str, output: &str) -> Vec<u8> {
    let scratch = Scratch::new(name);
    let keep = script(&scratch.path, "keep.sh", KEEP_VARIABLE);
    let emit = script(&scratch.path, "emit.sh", &format!("#!/bin/sh\n{output}\n"));
    let plan = plan_of(
        &scratch.path,
        vec![printing(
            &keep,
            vec![substitution("emit", expanding(&emit, &[], Vec::new()))],
        )],
    );
    run_expanding(&plan).expect("a substitution is not refused for what it printed");
    std::fs::read(scratch.path.join("kept")).expect("the program ran and wrote the value")
}

/// The shell writes the variable, not `printenv`: the uutils `printenv` that ships as
/// `/usr/bin/printenv` on some Linux hosts prints nothing and exits 1 for a value that is not valid
/// UTF-8, which made a correct delivery look like no bytes. Writing the value with `printf` keeps
/// the bytes that were in the environment, so the tests compare them without decoding.
#[cfg(unix)]
const KEEP_VARIABLE: &str = "#!/bin/sh\nprintf '%s\\n' \"$BRAVEBOT_TEST_TARGET\" > kept\n";

/// CMDLINE-17: a substitution is not refused for how much it printed. 65537 bytes, one past the
/// limit an earlier version applied, reach the program whole. The regression it rejects is a cap on
/// the length of an unvouched program's output, which is a decision taken from that output.
#[cfg(unix)]
#[test]
fn a_substitution_printing_more_than_65536_bytes_reaches_the_program_whole() {
    let received = received_by_the_program(
        "expand-substitution-size",
        "head -c 65537 /dev/zero | tr '\\000' a",
    );
    let mut expected = vec![b'a'; 65537];
    expected.push(b'\n');
    assert!(
        received == expected,
        "the program received {} bytes, not 65537 and a newline",
        received.len()
    );
}

/// CMDLINE-17: the trailing line ends are cut from the bytes the pipe delivered, whatever else they
/// hold. `\r\n` goes as a pair, a `\r` that no `\n` follows stays, interior line ends stay, and the
/// cut happens after a byte that is not text just as before one that is. The regressions it rejects
/// are a trim that works on decoded text and so loses the bytes, a trim of one line end only, and
/// one that also strips a lone `\r`.
#[cfg(unix)]
#[test]
fn the_trailing_line_ends_of_a_substitution_are_cut_from_its_bytes_and_nothing_else() {
    for (name, output, expected) in [
        ("expand-trim-crlf", "printf 'a\\r\\n\\r\\n\\n'", &b"a\n"[..]),
        ("expand-trim-lone-cr", "printf 'b\\r'", &b"b\r\n"[..]),
        (
            "expand-trim-interior",
            "printf 'x\\ny\\r\\nz\\n'",
            &b"x\ny\r\nz\n"[..],
        ),
        (
            "expand-trim-bytes",
            "printf 'v-\\377\\n\\n'",
            &b"v-\xff\n"[..],
        ),
    ] {
        assert_eq!(received_by_the_program(name, output), expected, "{name}");
    }
}

/// CMDLINE-17: a value the operating system will not put in an environment fails the start of the
/// step that would use it, as the system words about that program, and the line is not refused
/// by looking at the output. Four mebibytes is over both the size of one value on Linux and the
/// size of the whole environment on macOS. The error names the program and holds no part of the
/// value or of the source's output.
#[cfg(unix)]
#[test]
fn a_substitution_printing_more_than_the_system_takes_fails_the_start_naming_the_program() {
    let scratch = Scratch::new("expand-substitution-too-big");
    let keep = script(&scratch.path, "keep.sh", KEEP_VARIABLE);
    let emit = script(
        &scratch.path,
        "emit.sh",
        "#!/bin/sh\nhead -c 4194304 /dev/zero | tr '\\000' a\n",
    );
    let plan = plan_of(
        &scratch.path,
        vec![printing(
            &keep,
            vec![substitution("emit-big", expanding(&emit, &[], Vec::new()))],
        )],
    );
    let error = run_expanding(&plan).expect_err("a value the system refuses was used");
    assert!(
        matches!(&error, ExecError::NotStarted { program, .. } if program == "keep.sh"),
        "{error}"
    );
    for text in [error.to_string(), format!("{error:?}")] {
        assert!(
            !text.contains("aaaa") && !text.contains("emit-big"),
            "{text}"
        );
    }
    assert!(!scratch.path.join("kept").exists(), "the step started");
}

/// Set `name` to `bytes` for the life of the guard `with_env` returned for it.
#[cfg(unix)]
fn set_raw(name: &str, bytes: &[u8]) {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: the caller holds the guard from `with_env`, which serialises these tests and
    // restores the variable.
    unsafe { std::env::set_var(name, std::ffi::OsStr::from_bytes(bytes)) };
}

/// A step printing the variable `BRAVEBOT_TEST_TARGET` after `parts` were put in it.
///
/// Only the tests that are `cfg(unix)` use it, so it is compiled for them alone: on Windows an
/// unused helper fails the lint under `-D warnings`.
#[cfg(unix)]
fn printing(print: &std::path::Path, parts: Vec<ValuePart>) -> Step {
    expanding(
        print,
        &["BRAVEBOT_TEST_TARGET"],
        vec![expansion("BRAVEBOT_TEST_TARGET", parts)],
    )
}

/// A variable that is not valid text is refused and nothing starts, and one holding the
/// replacement character, which is valid text, reaches the program as it is.
#[cfg(unix)]
#[test]
fn a_variable_that_is_not_unicode_is_refused_and_one_holding_the_replacement_character_is_not() {
    let scratch = Scratch::new("expand-variable-utf8");
    let print = script(&scratch.path, "print.sh", PRINT_VARIABLE);
    let touch = script(&scratch.path, "touch.sh", "#!/bin/sh\ntouch ran\n");
    let name = "BRAVEBOT_TEST_SOURCE_VAR";
    let _env = with_env(&[(name, None)]);

    set_raw(name, b"v-\xff");
    let plan = plan_of(
        &scratch.path,
        vec![expanding(
            &touch,
            &[],
            vec![expansion(
                "BRAVEBOT_TEST_TARGET",
                vec![ValuePart::Variable(name.into())],
            )],
        )],
    );
    let error = run_expanding(&plan).expect_err("a variable that is not text was expanded");
    assert!(
        matches!(&error, ExecError::Variable { name: named, problem }
            if named == name && *problem == exec::VariableProblem::NotUnicode),
        "{error}"
    );
    assert!(!scratch.path.join("ran").exists(), "the step started");

    set_raw(name, "v-\u{FFFD}".as_bytes());
    let plan = plan_of(
        &scratch.path,
        vec![printing(&print, vec![ValuePart::Variable(name.into())])],
    );
    let ran = run_expanding(&plan).expect("the line runs");
    assert_eq!(ran.stdout, "v-\u{FFFD}");
}

/// The same pair for a command's output, which is untrusted and is not looked at: `\xff` is not
/// valid text and still reaches the program as that one byte, and the replacement character, which
/// is valid text, arrives as its three bytes. The regression it rejects is either a refusal of
/// output for not being text, or the lossy decoding of the pipe turning the first into the second.
#[cfg(unix)]
#[test]
fn a_substitution_printing_bytes_that_are_not_text_reaches_the_program_byte_for_byte() {
    assert_eq!(
        received_by_the_program("expand-substitution-bad-utf8", "printf 'v-\\377'"),
        b"v-\xff\n"
    );
    assert_eq!(
        received_by_the_program(
            "expand-substitution-replacement",
            "printf 'v-\\357\\277\\275'"
        ),
        "v-\u{FFFD}\n".as_bytes()
    );
}

/// CMDLINE-17: a job started in the background works its substitutions out under the call's own
/// cancellation. A cancel that arrives while one is running ends it, and the step that would have
/// used the value never starts.
#[cfg(unix)]
#[test]
fn a_background_start_is_cancelled_while_its_substitution_runs() {
    let scratch = Scratch::new("expand-background-cancel");
    let touch = script(&scratch.path, "touch.sh", "#!/bin/sh\ntouch ran\n");
    let slow = script(&scratch.path, "slow.sh", "#!/bin/sh\nsleep 30\n");
    let steps = vec![printing(
        &touch,
        vec![substitution("slow", expanding(&slow, &[], Vec::new()))],
    )];
    let cancel = Cancel::new();
    let started = std::time::Instant::now();
    let outcome = std::thread::scope(|scope| {
        let stopper = cancel.clone();
        scope.spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            stopper.cancel();
        });
        past_text_file_busy(|| {
            exec::start_steps_within(
                &steps,
                &scratch.path,
                None,
                None,
                &bravebot_config::scrub::withheld(),
                &cancel,
                exec::LIMIT,
            )
        })
    });
    assert!(
        matches!(outcome, Err(ExecError::Cancelled)),
        "a cancelled background start was not reported as cancelled"
    );
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "the cancel did not end the substitution"
    );
    assert!(!scratch.path.join("ran").exists(), "the step started");
}

/// CMDLINE-17: and under the call's deadline, so a substitution that outlasts it is refused naming
/// its source, rather than held to the built-in five minutes.
#[cfg(unix)]
#[test]
fn a_background_start_holds_its_substitution_to_the_calls_deadline() {
    let scratch = Scratch::new("expand-background-deadline");
    let touch = script(&scratch.path, "touch.sh", "#!/bin/sh\ntouch ran\n");
    let slow = script(&scratch.path, "slow.sh", "#!/bin/sh\nsleep 30\n");
    let steps = vec![printing(
        &touch,
        vec![substitution("slow", expanding(&slow, &[], Vec::new()))],
    )];
    let started = std::time::Instant::now();
    let outcome = past_text_file_busy(|| {
        exec::start_steps_within(
            &steps,
            &scratch.path,
            None,
            None,
            &bravebot_config::scrub::withheld(),
            &Cancel::new(),
            Duration::from_millis(500),
        )
    });
    assert!(
        matches!(&outcome, Err(ExecError::Substitution { source, .. }) if source == "slow"),
        "a slow substitution was not refused at the call's deadline"
    );
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "the deadline did not end the substitution"
    );
    assert!(!scratch.path.join("ran").exists(), "the step started");
}

/// CMDLINE-17: a substitution whose own line could not open a file keeps that error whole, with
/// the path the run held, so the tool can respell it under the directory as typed. Flattened to
/// text, the landing would reach the planner (CMDLINE-4, PATH-001).
#[cfg(unix)]
#[test]
fn a_substitution_that_cannot_open_a_file_keeps_the_error_and_its_path() {
    let scratch = Scratch::new("expand-unopened-inside");
    let touch = script(&scratch.path, "touch.sh", "#!/bin/sh\ntouch ran\n");
    let cat = script(&scratch.path, "inner.sh", "#!/bin/sh\nexit 0\n");
    let missing = scratch.path.join("nofile");
    let mut inner = expanding(&cat, &[], Vec::new());
    inner.routes = vec![bravebot_core::command::Route::Stdin {
        path: missing.clone(),
    }];
    let plan = plan_of(
        &scratch.path,
        vec![printing(&touch, vec![substitution("inner", inner)])],
    );

    let outcome = run_expanding(&plan);

    match outcome {
        Err(ExecError::Substitution {
            source,
            failure: exec::SubstitutionFailure::Inside(inside),
        }) => {
            assert_eq!(source, "inner");
            assert!(
                matches!(&*inside, ExecError::Unopened { path, .. } if *path == missing),
                "the inner error did not keep the path the run held: {inside:?}"
            );
        }
        other => panic!("the open failure was not kept inside the substitution: {other:?}"),
    }
    assert!(!scratch.path.join("ran").exists(), "the step started");
}

/// The variables the subprocess scrub withholds hold credentials. Letting `NAME=$TOKEN` copy one
/// into a child's environment would undo the scrub, so the line is refused; and the refusal names
/// the variable but never its value, since the error reaches the planner and the trail.
#[test]
fn a_withheld_variable_is_refused_at_spawn_and_its_value_is_not_in_the_error() {
    let scratch = Scratch::new("expand-withheld");
    let touch = script(&scratch.path, "touch.sh", "#!/bin/sh\ntouch ran\n");
    let name = bravebot_config::env_var::SCRUBBED[0];
    let secret = "withheld-secret-6f1d0c52";
    let _env = with_env(&[
        (name, Some(secret)),
        (bravebot_config::env_var::SUBPROCESS_ENV_SCRUB, None),
    ]);
    let plan = plan_of(
        &scratch.path,
        vec![expanding(
            &touch,
            &[],
            vec![expansion(
                "BRAVEBOT_TEST_TARGET",
                vec![ValuePart::Variable(name.to_string())],
            )],
        )],
    );
    let error = run_expanding(&plan).expect_err("a withheld variable was expanded");
    assert!(
        matches!(&error, ExecError::Variable { name: named, problem }
            if named == name && *problem == exec::VariableProblem::Withheld),
        "{error}"
    );
    for text in [error.to_string(), format!("{error:?}")] {
        assert!(text.contains(name), "{text}");
        assert!(!text.contains(secret), "{text}");
    }
    assert!(!scratch.path.join("ran").exists(), "the step started");
}

/// The feature exists to pass a secret to one program, so the secret must stay out of everything
/// bravebot shows or writes: the plan's text, its `Debug` and canonical forms, errors, and the
/// result of the run. One leak in any of them would put the value in front of the model or on disk.
#[test]
fn an_expanded_secret_appears_in_no_plan_text_error_or_result() {
    let scratch = Scratch::new("expand-leak");
    let from_variable = "variable-secret-7a93b1e4";
    let from_command = "command-secret-c20f58d9";
    let _env = with_env(&[
        ("BRAVEBOT_TEST_LEAK_VAR", Some(from_variable)),
        ("BRAVEBOT_TEST_LEAK_CMD", Some(from_command)),
    ]);
    // Compares what it was handed with what the environment holds, and prints neither.
    let check = script(
        &scratch.path,
        "check.sh",
        "#!/bin/sh\n[ \"$BRAVEBOT_TEST_GOT_VAR\" = \"$BRAVEBOT_TEST_LEAK_VAR\" ] \
         && [ \"$BRAVEBOT_TEST_GOT_CMD\" = \"pre-$BRAVEBOT_TEST_LEAK_CMD\" ] \
         && echo matched || echo mismatched\n",
    );
    let emit = script(
        &scratch.path,
        "emit.sh",
        "#!/bin/sh\nprintf '%s\\n' \"$BRAVEBOT_TEST_LEAK_CMD\"\n",
    );
    let fail = script(
        &scratch.path,
        "fail.sh",
        "#!/bin/sh\nprintf '%s\\n' \"$BRAVEBOT_TEST_LEAK_CMD\"\n\
         printf '%s\\n' \"$BRAVEBOT_TEST_LEAK_CMD\" >&2\nexit 3\n",
    );
    let expansions = |sub: &std::path::Path| {
        vec![
            expansion(
                "BRAVEBOT_TEST_GOT_VAR",
                vec![ValuePart::Variable("BRAVEBOT_TEST_LEAK_VAR".into())],
            ),
            expansion(
                "BRAVEBOT_TEST_GOT_CMD",
                vec![
                    ValuePart::Text("pre-".into()),
                    substitution("emit the command secret", expanding(sub, &[], Vec::new())),
                ],
            ),
        ]
    };

    let good = plan_of(
        &scratch.path,
        vec![expanding(&check, &[], expansions(&emit))],
    );
    let ran = run_expanding(&good).expect("the line runs");
    assert_eq!(
        ran.stdout.trim(),
        "matched",
        "the program was not handed the values"
    );

    let bad = plan_of(
        &scratch.path,
        vec![expanding(&check, &[], expansions(&fail))],
    );
    let error = run_expanding(&bad).expect_err("the failing substitution was used");
    assert!(error.to_string().contains("emit the command secret"));
    assert!(error.to_string().contains('3'));

    // A value the environment cannot hold (a NUL after the secret) fails the start of the step that
    // would use it. The error is the system's words about the program, not the output.
    let nul = script(
        &scratch.path,
        "nul.sh",
        "#!/bin/sh\nprintf '%s\\000\\n' \"$BRAVEBOT_TEST_LEAK_CMD\"\n",
    );
    let refused = plan_of(
        &scratch.path,
        vec![expanding(&check, &[], expansions(&nul))],
    );
    let not_started = run_expanding(&refused).expect_err("a NUL reached a program's environment");
    assert!(
        matches!(&not_started, ExecError::NotStarted { program, .. } if program == "check.sh"),
        "{not_started}"
    );

    let mut texts = vec![
        format!("{error}"),
        format!("{error:?}"),
        format!("{ran:?}"),
        format!("{not_started}"),
        format!("{not_started:?}"),
    ];
    for plan in [&good, &bad, &refused] {
        texts.push(format!("{plan:?}"));
        texts.push(plan.display());
        texts.push(plan.canonical());
        texts.push(plan.line.clone());
        for step in plan.steps() {
            texts.push(step.display());
            texts.push(step.as_written());
            texts.push(format!("{step:?}"));
        }
    }
    for text in &texts {
        for secret in [from_variable, from_command] {
            assert!(!text.contains(secret), "a secret reached: {text}");
        }
    }
    // The source is what the plan shows.
    assert!(
        good.display()
            .contains("BRAVEBOT_TEST_GOT_VAR=$BRAVEBOT_TEST_LEAK_VAR")
    );
    assert!(good.display().contains("emit the command secret"));
}

/// A job started in the background is built by its own path, so the leak assertions made for the
/// foreground run are made again for it. The job's `Debug`, the error of a start that failed (a
/// substitution that fails, one that prints a value the environment cannot hold), and the plan's
/// text name the sources and never what they came to. The one place the value may be is what the
/// program itself prints, and only when the program prints it (CMDLINE-17).
#[test]
fn an_expanded_secret_appears_in_nothing_bravebot_shows_about_a_background_start() {
    let scratch = Scratch::new("expand-background-leak");
    let from_variable = "bg-variable-secret-91d2c7aa";
    let from_command = "bg-command-secret-5e08b3f1";
    let _env = with_env(&[
        ("BRAVEBOT_TEST_BG_VAR", Some(from_variable)),
        ("BRAVEBOT_TEST_BG_CMD", Some(from_command)),
    ]);
    let check = script(
        &scratch.path,
        "check.sh",
        "#!/bin/sh\n[ \"$BRAVEBOT_TEST_GOT_VAR\" = \"$BRAVEBOT_TEST_BG_VAR\" ] \
         && [ \"$BRAVEBOT_TEST_GOT_CMD\" = \"$BRAVEBOT_TEST_BG_CMD\" ] \
         && echo matched || echo mismatched\n",
    );
    let emit = script(
        &scratch.path,
        "emit.sh",
        "#!/bin/sh\nprintf '%s\\n' \"$BRAVEBOT_TEST_BG_CMD\"\n",
    );
    let fail = script(
        &scratch.path,
        "fail.sh",
        "#!/bin/sh\nprintf '%s\\n' \"$BRAVEBOT_TEST_BG_CMD\"\n\
         printf '%s\\n' \"$BRAVEBOT_TEST_BG_CMD\" >&2\nexit 3\n",
    );
    let nul = script(
        &scratch.path,
        "nul.sh",
        "#!/bin/sh\nprintf '%s\\000\\n' \"$BRAVEBOT_TEST_BG_CMD\"\n",
    );
    let steps_using = |sub: &std::path::Path| {
        vec![expanding(
            &check,
            &[],
            vec![
                expansion(
                    "BRAVEBOT_TEST_GOT_VAR",
                    vec![ValuePart::Variable("BRAVEBOT_TEST_BG_VAR".into())],
                ),
                expansion(
                    "BRAVEBOT_TEST_GOT_CMD",
                    vec![substitution(
                        "emit the value",
                        expanding(sub, &[], Vec::new()),
                    )],
                ),
            ],
        )]
    };
    let mut shown = Vec::new();

    let good = steps_using(&emit);
    let mut job = past_text_file_busy(|| pipelines::start_steps(&good, &scratch.path, None, None))
        .expect("the job starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        job.printed().trim(),
        "matched",
        "the job was not handed the values"
    );
    shown.push(format!("{job:?}"));
    shown.push(format!("{:?}", job.codes()));

    let bad = steps_using(&fail);
    let failed = past_text_file_busy(|| pipelines::start_steps(&bad, &scratch.path, None, None))
        .expect_err("the failing substitution was used");
    assert!(failed.to_string().contains("emit the value"));
    shown.push(failed.to_string());
    shown.push(format!("{failed:?}"));

    let refused_steps = steps_using(&nul);
    let refused =
        past_text_file_busy(|| pipelines::start_steps(&refused_steps, &scratch.path, None, None))
            .expect_err("a NUL reached a program's environment");
    shown.push(refused.to_string());
    shown.push(format!("{refused:?}"));

    for steps in [&good, &bad, &refused_steps] {
        let plan = plan_of(&scratch.path, steps.clone());
        shown.push(format!("{plan:?}"));
        shown.push(plan.display());
        shown.push(plan.canonical());
        for step in plan.steps() {
            shown.push(step.display());
            shown.push(step.as_written());
            shown.push(format!("{step:?}"));
        }
    }
    for text in &shown {
        for secret in [from_variable, from_command] {
            assert!(!text.contains(secret), "a secret reached: {text}");
        }
    }
}

/// The limit of CMDLINE-17's guarantee: bravebot hands the value to a program and cannot tell what
/// the program then does with it. A program that prints it puts it in the output, which is the
/// job's own text and is labelled by the tool (an expansion makes it untrusted and private).
#[test]
fn a_program_that_prints_an_expanded_value_puts_it_in_its_own_output_only() {
    let scratch = Scratch::new("expand-printed");
    let secret = "printed-secret-2c61d0e7";
    let _env = with_env(&[("BRAVEBOT_TEST_PRINTED", Some(secret))]);
    let print = script(&scratch.path, "print.sh", PRINT_VARIABLE);
    let steps = vec![expanding(
        &print,
        &["BRAVEBOT_TEST_ONE"],
        vec![expansion(
            "BRAVEBOT_TEST_ONE",
            vec![ValuePart::Variable("BRAVEBOT_TEST_PRINTED".into())],
        )],
    )];
    let plan = plan_of(&scratch.path, steps.clone());
    let ran = run_expanding(&plan).expect("the line runs");
    assert_eq!(ran.stdout.trim(), secret);
    let mut job = past_text_file_busy(|| pipelines::start_steps(&steps, &scratch.path, None, None))
        .expect("the job starts");
    for _ in 0..100 {
        if job.ended() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(job.printed().trim(), secret);
    for text in [
        format!("{plan:?}"),
        plan.display(),
        plan.canonical(),
        format!("{job:?}"),
    ] {
        assert!(!text.contains(secret), "{text}");
    }
}

/// RUN-13: a stage ended by SIGPIPE because the next stage closed its input and exited 0, as
/// `yes | head` does, is recorded as closed by the next and the run succeeded, as a shell would
/// report it. The fault it rejects is the signal dropped, which leaves the stage a failure beside
/// a complete result.
#[test]
#[cfg(unix)]
fn a_stage_ended_by_sigpipe_behind_head_counts_as_closed_and_the_run_succeeded() {
    let scratch = Scratch::new("sigpipe-closed");
    let ran = run(
        Pipeline::new(vec![
            Stage::new("yes", Vec::new()),
            Stage::new("head", vec!["-n".into(), "3".into()]),
        ]),
        &scratch.path,
    )
    .expect("the pipeline runs");
    assert_eq!(ran.stdout.lines().count(), 3);
    assert_eq!(ran.codes, [None, Some(0)]);
    assert_eq!(ran.signals, [Some(13), None]);
    assert_eq!(ran.closed, [true, false]);
    assert!(ran.succeeded(), "a complete result was reported as failed");
}

/// RUN-13: a stage ended by SIGPIPE with no later stage that exited 0 is still a failure, and so
/// is a stage ended by SIGKILL beside a `head` that exited 0. The faults they reject are every
/// killed stage forgiven, and the signal number ignored.
#[test]
#[cfg(unix)]
fn only_sigpipe_with_a_later_stage_that_exited_zero_is_forgiven() {
    let scratch = Scratch::new("sigpipe-not-closed");
    let killed = script(&scratch.path, "killed", "#!/bin/sh\nkill -9 $$\n");
    let piped = script(&scratch.path, "piped", "#!/bin/sh\nkill -13 $$\n");
    let failing = script(
        &scratch.path,
        "failing",
        "#!/bin/sh\ncat >/dev/null\nexit 3\n",
    );
    let head = bravebot_agent::programs::resolve("head", &scratch.path).expect("head");

    // SIGKILL beside a head that exited 0.
    let pipeline = Pipeline::new(vec![
        Stage::new("killed", Vec::new()),
        Stage::new("head", vec!["-n".into(), "1".into()]),
    ]);
    let ran = run_resolved(&pipeline, &[killed, head], &scratch.path).expect("the pipeline runs");
    assert_eq!(ran.signals, [Some(9), None]);
    assert_eq!(ran.closed, [false, false]);
    assert!(!ran.succeeded(), "a SIGKILL was forgiven");

    // SIGPIPE with the only later stage failing.
    let pipeline = Pipeline::new(vec![
        Stage::new("piped", Vec::new()),
        Stage::new("failing", Vec::new()),
    ]);
    let ran = run_resolved(&pipeline, &[piped.clone(), failing], &scratch.path)
        .expect("the pipeline runs");
    assert_eq!(ran.signals[0], Some(13));
    assert_eq!(ran.closed, [false, false]);
    assert!(
        !ran.succeeded(),
        "a SIGPIPE with no later success was forgiven"
    );

    // SIGPIPE as the last stage, with nothing after it.
    let pipeline = Pipeline::new(vec![Stage::new("piped", Vec::new())]);
    let ran = run_resolved(&pipeline, &[piped], &scratch.path).expect("the pipeline runs");
    assert_eq!(ran.closed, [false]);
    assert!(!ran.succeeded());
}

/// RUN-13: a background job whose first stage SIGPIPE ended behind a `head` reports the signal and
/// the closed flag, so the account of its ending says it succeeded. The fault it rejects is the
/// background path keeping only the exit codes.
#[test]
#[cfg(unix)]
fn a_background_stage_ended_by_sigpipe_behind_head_is_closed() {
    let scratch = Scratch::new("sigpipe-background");
    let pipeline = Pipeline::new(vec![
        Stage::new("yes", Vec::new()),
        Stage::new("head", vec!["-n".into(), "3".into()]),
    ]);
    let resolved = resolve_all(&pipeline, &scratch.path).expect("resolves");
    let mut job = start(&pipeline, &resolved, &scratch.path).expect("it starts");
    let mut ended = false;
    for _ in 0..100 {
        if job.ended() {
            ended = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(ended, "the job never ended");
    assert_eq!(job.codes(), [None, Some(0)]);
    assert_eq!(job.signals(), [Some(13), None]);
    assert_eq!(job.closed(), [true, false]);
}

/// RUN-13: a substitution a signal ended is refused naming the signal by number and name, as a step
/// of a line is, and still names nothing the substitution printed. The fault it rejects is the
/// general words `it was ended by a signal`, which leave a planner unable to tell a kill for memory
/// from a crash.
#[cfg(unix)]
#[test]
fn a_substitution_ended_by_a_signal_is_refused_naming_the_signal() {
    let scratch = Scratch::new("expand-signalled");
    let print = script(&scratch.path, "print.sh", PRINT_VARIABLE);
    let fail = script(
        &scratch.path,
        "fail.sh",
        "#!/bin/sh\necho LEAKME-out\nkill -9 $$\n",
    );
    let plan = plan_of(
        &scratch.path,
        vec![expanding(
            &print,
            &["BRAVEBOT_TEST_TARGET"],
            vec![expansion(
                "BRAVEBOT_TEST_TARGET",
                vec![substitution(
                    "fail.sh --flag",
                    expanding(&fail, &[], Vec::new()),
                )],
            )],
        )],
    );
    let error = run_expanding(&plan).expect_err("a killed substitution was used");
    let shown = error.to_string();
    assert!(shown.contains("signal 9 (SIGKILL)"), "{shown}");
    assert!(!shown.contains("LEAKME"), "{shown}");
}
