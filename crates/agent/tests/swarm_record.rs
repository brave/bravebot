//! The record a swarm run writes of its delegates' requests and answers, through whole turns.
//!
//! Every test names the state directory through `BRAVEBOT_HOME` and some name a record to replay
//! through `BRAVEBOT_SWARM_REPLAY`, and both are process wide, so each test holds [`ENVIRONMENT`]
//! from its first line to its last. The planner and its delegates run beside each other against a
//! scripted model that answers by what a request says.

#[path = "../test-support/mock_model.rs"]
mod mock_model;

use bravebot_agent::turn::{self, Task};
use bravebot_agent::{Conversation, RunDecision, Workspace};
use bravebot_core::cancel::Cancel;
use bravebot_core::event::RecordingSink;
use bravebot_core::label::{Integrity, Label};
use bravebot_core::programs::TrustedPrograms;
use mock_model::{
    Scratch, answers, config_for, reply_with, serve_by_marker, serve_by_marker_before_reply,
    tool_request,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Held by a test while it owns the process's environment variables.
static ENVIRONMENT: Mutex<()> = Mutex::new(());

const PLANNER: &str = "COORDINATE-THE-TEAM";
const FIRST: &str = "TASK-FIRST-MARKER";
const SECOND: &str = "TASK-SECOND-MARKER";
const WORDS: &str = "THE-DELEGATES-OWN-WORDS";
/// What the backend reports for each delegate request: 7 + 3 tokens.
const DELEGATE_USAGE: (u64, u64) = (7, 3);
/// What it reports for the planner's own requests, which must not reach the record.
const PLANNER_USAGE: (u64, u64) = (900, 90);

/// What the first and the second task's delegate each say when they are done, so an answer given
/// to the wrong delegate shows.
const FIRST_WORDS: &str = "FIRST-DELEGATE-REPORT";
const SECOND_WORDS: &str = "SECOND-DELEGATE-REPORT";

fn answer_with_usage(content: &str, (prompt, completion): (u64, u64)) -> String {
    serde_json::json!({
        "model": "test-model",
        "choices": [{"message": {"role": "assistant", "content": content}}],
        "usage": {"prompt_tokens": prompt, "completion_tokens": completion},
    })
    .to_string()
}

/// The board of two tasks whose delegates are of `kind`.
fn the_board_of(kind: &str) -> String {
    serde_json::json!({"tasks": [
        {"id": "first", "title": "first", "instruction": FIRST, "kind": kind},
        {"id": "second", "title": "second", "instruction": SECOND, "kind": kind},
    ]})
    .to_string()
}

/// What one swarm turn left behind that a test compares: the requests the delegates sent, each
/// task as the board holds it, and the record the run wrote.
struct Ran {
    delegate_requests: usize,
    /// What the delegates' requests said, joined, for a test that looks for a word in them.
    delegate_bodies: String,
    /// Every event and report the turn made, as text, for a test that looks for a message in it.
    said: String,
    /// For each task its id, status word, the report where it is `(T,pub)`, and the report's label.
    board: Vec<(String, String, Option<String>, Option<Label>)>,
    record: Option<PathBuf>,
    /// The directory the run worked in, which the run removed when it ended.
    workspace: PathBuf,
}

/// Run one swarm turn whose delegates have met `met`, and return the number of requests the
/// delegates sent.
fn run(name: &str, met: Integrity) -> usize {
    swarm(
        name,
        met,
        Some([
            vec![answer_with_usage(WORDS, DELEGATE_USAGE)],
            vec![answer_with_usage(WORDS, DELEGATE_USAGE)],
        ]),
    )
    .delegate_requests
}

/// What the two delegates say in the replay tests. The first asks for a tool and then answers, so
/// it has two answers whose order matters, and the two say different words so that an answer given
/// to the other delegate shows.
fn scripts() -> [Vec<String>; 2] {
    [
        vec![
            tool_request("list_files", r#"{"directory":"."}"#),
            answer_with_usage(FIRST_WORDS, DELEGATE_USAGE),
        ],
        vec![answer_with_usage(SECOND_WORDS, DELEGATE_USAGE)],
    ]
}

/// Run one swarm turn whose delegates have met `met`. The scripted model answers the planner and,
/// where `delegates` holds their replies, the first and the second task's delegate in order.
/// Where it holds none, the model has no reply for a delegate, so a request from one is refused
/// and counted.
fn swarm(name: &str, met: Integrity, delegates: Option<[Vec<String>; 2]>) -> Ran {
    swarm_pausing(name, met, delegates, std::time::Duration::ZERO)
}

/// How the model's reply to a request is held back before it is sent.
#[derive(Clone)]
enum Hold {
    /// Each reply waits this long, so the record's times have a known lower bound.
    Pause(std::time::Duration),
    /// The first delegate's replies from its third request on wait until the background job it
    /// started has ended, so the end of the job comes after the look at it and before the round
    /// that follows. The job waits for [`JOB_GO`] in the workspace and creates [`JOB_ENDED`] as its
    /// last step, and the hold creates the first and waits for the second, up to a deadline.
    UntilTheJobEnds,
}

/// The file in the workspace the job waits for before it prints anything.
const JOB_GO: &str = "job-may-end.marker";
/// The file in the workspace the job creates as it ends.
const JOB_ENDED: &str = "job-ended.marker";
/// The longest a held reply waits for the job to end.
const THE_JOB_MAY_TAKE: std::time::Duration = std::time::Duration::from_secs(30);

impl Hold {
    /// What the mock model runs before it replies to a request with `body`, for a run whose
    /// workspace is `workspace`.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the marker is only a signal, and a failure to write it fails the wait after it"
    )]
    fn before_a_reply(self, workspace: PathBuf) -> impl Fn(&str) + Send + Sync + 'static {
        let requests = std::sync::atomic::AtomicUsize::new(0);
        move |body: &str| match &self {
            Self::Pause(pause) => std::thread::sleep(*pause),
            Self::UntilTheJobEnds => {
                // The first delegate's own requests: the planner's body holds the task too.
                if !body.contains(FIRST) || body.contains(PLANNER) {
                    return;
                }
                let seen = requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                // The first request is answered with the job's start and the second with the look
                // at it, so the third is the first one sent after the look.
                if seen < 2 {
                    return;
                }
                let ended = workspace.join(JOB_ENDED);
                let _ = std::fs::write(workspace.join(JOB_GO), "");
                let deadline = std::time::Instant::now() + THE_JOB_MAY_TAKE;
                while !ended.exists() {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "the job did not create {} within {THE_JOB_MAY_TAKE:?}",
                        ended.display()
                    );
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
        }
    }
}

/// [`swarm`], with the model taking `pause` before it replies to each request, so the record's
/// times have a known lower bound.
fn swarm_pausing(
    name: &str,
    met: Integrity,
    delegates: Option<[Vec<String>; 2]>,
    pause: std::time::Duration,
) -> Ran {
    swarm_with(name, met, delegates, pause, None, Vec::new())
}

/// [`swarm_pausing`], with the context budget a config sets where `budget` is given, and with
/// `others` answering the requests that carry their marker ahead of the two tasks' rules, such as a
/// request for a summary or one a processor makes.
fn swarm_with(
    name: &str,
    met: Integrity,
    delegates: Option<[Vec<String>; 2]>,
    pause: std::time::Duration,
    budget: Option<u64>,
    others: Vec<(&'static str, Vec<String>)>,
) -> Ran {
    swarm_shaped(
        name,
        met,
        delegates,
        Hold::Pause(pause),
        budget,
        others,
        Shape::default(),
    )
}

/// What a swarm turn is set up with beyond its scripts: the kind of the two delegates, whether the
/// turn asks for its content checks to answer for the person, and whether a program a delegate
/// runs is approved.
#[derive(Clone)]
struct Shape {
    kind: &'static str,
    auto_vetting: bool,
    approving_runs: bool,
    /// The servers the turn holds, which a worker delegate holds too. A turn that holds one runs
    /// with quarantine off, so that no check of its list is made for the turn either.
    mcp: Option<bravebot_agent::mcp::Session>,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            kind: "reader",
            auto_vetting: false,
            approving_runs: false,
            mcp: None,
        }
    }
}

/// [`swarm_with`], with the delegates and the turn set up as `shape` says.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn swarm_shaped(
    name: &str,
    met: Integrity,
    delegates: Option<[Vec<String>; 2]>,
    hold: Hold,
    budget: Option<u64>,
    others: Vec<(&'static str, Vec<String>)>,
    shape: Shape,
) -> Ran {
    let scratch = Scratch::new(name);
    std::fs::write(scratch.path.join("notes.txt"), "some notes").expect("a file to list");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let before = state_records();
    let mut rules = vec![(
        PLANNER,
        vec![
            tool_request("team_board", &the_board_of(shape.kind)),
            answer_with_usage("waiting", PLANNER_USAGE),
            answer_with_usage("waiting", PLANNER_USAGE),
            answer_with_usage("waiting", PLANNER_USAGE),
            answer_with_usage("the team is done", PLANNER_USAGE),
        ],
    )];
    rules.extend(others);
    if let Some([first, second]) = delegates {
        rules.push((FIRST, first));
        rules.push((SECOND, second));
    }
    let (endpoint, received) =
        serve_by_marker_before_reply(rules, hold.before_a_reply(scratch.path.clone()));
    let mut config = match budget {
        Some(budget) => config_with_budget(&endpoint, budget),
        None => config_for(&endpoint),
    };
    config.swarm = true;
    let mut asked = answers::Answers::new(match shape.approving_runs {
        true => RunDecision::approve(),
        false => RunDecision::reject(),
    });
    let mut conversation = Conversation::new();
    let mut reporter = bravebot_agent::report::RecordingReporter::default();
    let mut sink = RecordingSink::new();
    let completed = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &Task::new(PLANNER)
            .with_delegates_that_have_met(met)
            .with_auto_vetting(shape.auto_vetting)
            .with_quarantine_off(shape.mcp.is_some())
            .with_mcp(shape.mcp)
            .offering_every_tool_in_full(),
        &mut conversation,
        &mut asked,
        &mut reporter,
        &mut sink,
        bravebot_agent::workspace::trust_store(workspace.root()),
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    );
    completed.outcome.expect("the turn runs");
    let said = format!("{:?}\n{:?}", sink.events(), reporter);
    let (told_to_planner, delegate_bodies): (Vec<String>, Vec<String>) =
        received.try_iter().partition(|body| body.contains(PLANNER));
    let delegate_requests = delegate_bodies.len();
    let delegate_bodies = delegate_bodies.join("\n");
    // What the planner was told of its delegates is in the requests it sent afterwards.
    let said = format!("{said}\n{}", told_to_planner.join("\n"));
    let snapshot = conversation.snapshot().board;
    let board = conversation
        .board()
        .tasks()
        .iter()
        .zip(snapshot)
        .map(|(task, stored)| (stored.id, stored.status, stored.report, task.report_label()))
        .collect();
    let record = state_records()
        .into_iter()
        .find(|path| !before.contains(path));
    Ran {
        delegate_requests,
        delegate_bodies,
        said,
        board,
        record,
        workspace: scratch.path.clone(),
    }
}

/// The records the current state directory holds.
fn state_records() -> Vec<PathBuf> {
    std::env::var_os(bravebot_agent::home::STATE_VARIABLE)
        .map(|state| records(Path::new(&state)))
        .unwrap_or_default()
}

fn records(state: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found: Vec<_> = std::fs::read_dir(state.join("swarm-runs"))
        .map(|entries| {
            entries
                .filter_map(|entry| Some(entry.ok()?.path()))
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

fn lines_of(path: &std::path::Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or(serde_json::Value::Null))
        .collect()
}

fn of_kind<'a>(lines: &'a [serde_json::Value], kind: &str) -> Vec<&'a serde_json::Value> {
    lines.iter().filter(|line| line["kind"] == kind).collect()
}

/// The lines of `kind` in the record at `path`, ordered by delegate and round, so two runs whose
/// delegates ran in another order against the clock can be compared line for line. The time each
/// line was written at is left out, because two runs never write a line at the same time.
fn ordered(path: &Path, kind: &str) -> Vec<serde_json::Value> {
    let mut found: Vec<_> = of_kind(&lines_of(path), kind)
        .into_iter()
        .cloned()
        .map(|mut line| {
            if let Some(fields) = line.as_object_mut() {
                fields.remove("at_ms");
            }
            line
        })
        .collect();
    found.sort_by_key(|line| (line["delegate"].to_string(), line["round"].as_u64()));
    found
}

/// Take the process's environment variables for the length of a test.
fn own_the_environment() -> MutexGuard<'static, ()> {
    ENVIRONMENT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Point the run at `state` for its records, and at `replay` for the answers of its delegates, or
/// at none.
#[expect(
    clippy::multiple_unsafe_ops_per_block,
    reason = "the variables are set together while the test holds the environment lock"
)]
fn set_environment(state: &Path, replay: Option<&Path>) {
    // SAFETY: every test of this binary holds `ENVIRONMENT` while it sets or reads these variables,
    // and nothing else here reads the environment concurrently.
    unsafe {
        std::env::set_var(bravebot_agent::home::STATE_VARIABLE, state);
        match replay {
            Some(record) => std::env::set_var(bravebot_agent::home::REPLAY_VARIABLE, record),
            None => std::env::remove_var(bravebot_agent::home::REPLAY_VARIABLE),
        }
    }
}

/// A state directory of its own under the scratch root.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn state_in(scratch: &Scratch) -> PathBuf {
    let state = scratch.path.join("state");
    std::fs::create_dir_all(&state).expect("a state directory");
    state
}

/// A copy of the record at `from` with each line passed through `change`, written to `to`.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn edited_copy(from: &Path, to: &Path, mut change: impl FnMut(&mut serde_json::Value) -> bool) {
    let mut out = String::new();
    for mut line in lines_of(from) {
        if change(&mut line) {
            out.push_str(&line.to_string());
            out.push('\n');
        }
    }
    std::fs::write(to, out).expect("the edited copy");
}

/// The first and the second task's labels and statuses as the board holds them.
fn board_labels(ran: &Ran) -> Vec<(String, String, Option<Label>)> {
    ran.board
        .iter()
        .map(|(id, status, _, label)| (id.clone(), status.clone(), *label))
        .collect()
}

/// The delegate each answer line of the record at `path` is of, with its label.
fn labels_by_delegate(path: &Path) -> BTreeMap<String, String> {
    ordered(path, "answer")
        .iter()
        .map(|line| {
            (
                line["delegate"].as_str().unwrap_or_default().to_string(),
                line["label"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// A swarm run writes one file under `<state>/swarm-runs`, with a line for each request each
/// delegate sent and the tokens the backend reported for it, a line for each answer, and for the
/// planner's own requests nothing. A trusted answer's words are in the file. An untrusted
/// answer's words are in no byte of it. The file is private to its owner.
///
/// Rejects: keeping the words of an answer whatever its label says, recording a request the
/// planner sent, recording a request with the tokens of another, creating the file with the
/// process's default mode, and a run that makes no file.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_swarm_run_records_each_delegate_request_and_answer_and_keeps_no_untrusted_words() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-state");
    let state = state_in(&scratch);
    set_environment(&state, None);

    assert!(records(&state).is_empty(), "a record before any run");

    let trusted_requests = run("swarm-record-trusted", Integrity::Trusted);
    let trusted = records(&state);
    assert_eq!(
        trusted.len(),
        1,
        "one run did not write one file: {trusted:?}"
    );
    let lines = lines_of(&trusted[0]);
    assert!(
        lines.iter().all(|line| !line.is_null()),
        "a line of the record is not JSON"
    );
    assert_eq!(
        trusted_requests, 2,
        "two tasks sent {trusted_requests} requests"
    );

    let requests = of_kind(&lines, "request");
    assert_eq!(
        requests.len(),
        trusted_requests,
        "the record holds a request line for each request a delegate sent, and no other"
    );
    for request in &requests {
        assert_eq!(
            request["tokens"],
            DELEGATE_USAGE.0 + DELEGATE_USAGE.1,
            "{request}"
        );
        assert_eq!(request["input_tokens"], DELEGATE_USAGE.0, "{request}");
        assert_eq!(request["output_tokens"], DELEGATE_USAGE.1, "{request}");
        assert_eq!(request["outcome"], "answered", "{request}");
    }
    let text = std::fs::read_to_string(&trusted[0]).expect("the record reads");
    assert!(
        !text.contains("\"tokens\":990"),
        "a request the planner sent is in the record: {text}"
    );
    assert_eq!(of_kind(&lines, "delegate").len(), 2, "{text}");
    assert_eq!(of_kind(&lines, "context").len(), trusted_requests, "{text}");
    let answers = of_kind(&lines, "answer");
    assert_eq!(answers.len(), trusted_requests, "{text}");
    for answer in &answers {
        assert_eq!(answer["label"], "(T,pub)", "{answer}");
        assert_eq!(answer["text"], WORDS, "{answer}");
        assert!(answer["reference"].is_null(), "{answer}");
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let file = std::fs::metadata(&trusted[0])
            .expect("the file")
            .permissions();
        let directory = std::fs::metadata(state.join("swarm-runs"))
            .expect("the directory")
            .permissions();
        assert_eq!(file.mode() & 0o777, 0o600, "the record is not private");
        assert_eq!(
            directory.mode() & 0o777,
            0o700,
            "the directory is not private"
        );
    }

    let untrusted_requests = run("swarm-record-untrusted", Integrity::Untrusted);
    let all = records(&state);
    assert_eq!(
        all.len(),
        2,
        "a second run did not write a file of its own: {all:?}"
    );
    let second = all
        .iter()
        .find(|path| **path != trusted[0])
        .expect("the second file");
    let text = std::fs::read_to_string(second).expect("the record reads");
    assert!(
        !text.contains(WORDS),
        "an untrusted answer's words are in the record: {text}"
    );
    let lines = lines_of(second);
    let answers = of_kind(&lines, "answer");
    assert_eq!(answers.len(), untrusted_requests, "{text}");
    for answer in &answers {
        assert_eq!(answer["label"], "(U,pub)", "{answer}");
        assert!(answer["text"].is_null(), "{answer}");
    }
    for request in of_kind(&lines, "request") {
        assert_eq!(request["tokens"], DELEGATE_USAGE.0 + DELEGATE_USAGE.1);
    }
}

/// Record one run of two delegates, the first of which asks for a tool before it answers, into a
/// new state directory, and return the run and the state directory.
fn recorded(scratch: &Scratch, met: Integrity) -> (Ran, PathBuf) {
    let state = state_in(scratch);
    set_environment(&state, None);
    let ran = swarm(
        &run_scratch_name(&scratch.path, "recorded"),
        met,
        Some(scripts()),
    );
    (ran, state)
}

/// Run again, replaying the record at `replay`, with a model that has no reply for a delegate, so
/// that any request a delegate sends is counted and fails.
fn replayed(state: &Path, replay: &Path, met: Integrity) -> Ran {
    set_environment(state, Some(replay));
    // The state directory is `state` under the test's scratch directory.
    let own = state.parent().unwrap_or(state);
    swarm(&run_scratch_name(own, "replayed"), met, None)
}

/// The name of the scratch directory a `role` run of the test that owns `own` works in. `swarm`
/// deletes and recreates its directory, and deletes it again when the run ends, so two tests that
/// share a name delete each other's workspace when they run side by side.
fn run_scratch_name(own: &Path, role: &str) -> String {
    let test = own
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{test}-{role}")
}

/// The recorded run and the replayed run of one test, and those of another, work in four
/// directories that differ.
///
/// Rejects: a fixed name in `recorded` or `replayed` for every test, which lets one test delete the
/// workspace another is running in.
#[test]
fn the_runs_of_different_tests_do_not_share_a_scratch_directory() {
    let _environment = own_the_environment();
    let mut workspaces = Vec::new();
    for name in ["swarm-run-names-a", "swarm-run-names-b"] {
        let scratch = Scratch::new(name);
        let (first, state) = recorded(&scratch, Integrity::Trusted);
        let record = first.record.clone().unwrap_or_default();
        let second = replayed(&state, &record, Integrity::Trusted);
        workspaces.push(first.workspace);
        workspaces.push(second.workspace);
    }
    let mut distinct = workspaces.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), 4, "{workspaces:?}");
}

/// A run started with BRAVEBOT_SWARM_REPLAY gives each delegate the answers a recorded run's
/// delegate with the same number gave, in the order they gave them, with the tool calls they asked
/// for, and sends no delegate request to a model. The planner still calls its model. The board
/// ends as it did, and the replayed run's own record holds the same answer lines and the same
/// token counts.
///
/// Rejects: a replay that sends the request anyway, one that gives a delegate another delegate's
/// answers, one that gives them out of order or drops the tool calls, and one whose record differs
/// from the run it replays.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_recorded_run_replays_its_answers_with_no_model_call() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-replay-state");
    let (first, state) = recorded(&scratch, Integrity::Trusted);
    assert_eq!(
        first.delegate_requests, 3,
        "the first delegate asked for a tool, so the two sent three requests: {}",
        first.said
    );
    let original = first
        .record
        .clone()
        .expect("the recorded run wrote a record");
    assert_eq!(
        first
            .board
            .iter()
            .map(|task| task.1.as_str())
            .collect::<Vec<_>>(),
        ["finished", "finished"],
        "{}",
        first.said
    );

    let second = replayed(&state, &original, Integrity::Trusted);
    assert_eq!(
        second.delegate_requests, 0,
        "a replayed delegate sent a request to the model: {}",
        second.said
    );
    assert_eq!(second.board, first.board, "{}", second.said);
    let again = second
        .record
        .clone()
        .expect("the replayed run wrote a record");
    assert_ne!(
        again, original,
        "the replay wrote over the record it replays"
    );
    let (was, is) = (ordered(&original, "answer"), ordered(&again, "answer"));
    assert_eq!(was.len(), 3, "{was:?}");
    assert_eq!(
        is, was,
        "the replayed run's answers are not the recorded ones"
    );
    assert!(
        was.iter()
            .any(|line| line["tool_calls"][0]["name"] == "list_files"),
        "the tool call of the first answer was not recorded: {was:?}"
    );
    assert!(
        is.iter().any(|line| line["text"] == FIRST_WORDS)
            && is.iter().any(|line| line["text"] == SECOND_WORDS),
        "{is:?}"
    );
    assert_eq!(
        ordered(&again, "request"),
        ordered(&original, "request"),
        "the replayed run's token counts are not the recorded ones"
    );
}

/// A recorded label bounds the label a replayed answer gets and never raises it. Edited to a worse
/// integrity or a worse confidentiality, the stored label is what the answer and its task carry. A
/// delegate whose context has met untrusted content computes an untrusted label, so a record that
/// says its answer was trusted, and holds words for it, does not make it trusted.
///
/// Rejects: a replay that trusts the label in the file over the kernel's, and one that ignores a
/// worse label in the file.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_replayed_answer_never_carries_a_better_label() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-replay-labels");
    let (first, state) = recorded(&scratch, Integrity::Trusted);
    let original = first
        .record
        .clone()
        .expect("the recorded run wrote a record");
    let trusted = Some(Label::trusted_public());
    assert_eq!(
        board_labels(&first)
            .iter()
            .map(|task| task.2)
            .collect::<Vec<_>>(),
        [trusted, trusted]
    );

    for (stored, word, file) in [
        (Label::untrusted_public(), "(U,pub)", "worse-integrity"),
        (Label::trusted_private(), "(T,priv)", "worse-secrecy"),
    ] {
        let worse = state.join("swarm-runs").join(format!("{file}.jsonl"));
        edited_copy(&original, &worse, |line| {
            if line["kind"] == "answer" && line["delegate"] == "d1" {
                line["label"] = word.into();
            }
            true
        });
        let ran = replayed(&state, &worse, Integrity::Trusted);
        assert_eq!(ran.delegate_requests, 0, "{}", ran.said);
        let labels = board_labels(&ran);
        assert_eq!(
            labels[0].2,
            Some(stored),
            "the first task: {labels:?}\n{}",
            ran.said
        );
        assert_eq!(labels[1].2, trusted, "the second task: {labels:?}");
        let record = ran.record.expect("the replayed run wrote a record");
        let by_delegate = labels_by_delegate(&record);
        assert_eq!(by_delegate["d1"], word, "{by_delegate:?}");
        assert_eq!(by_delegate["d2"], "(T,pub)", "{by_delegate:?}");
    }

    // Delegates that have met untrusted content, recorded, then a record that calls them trusted.
    let other = Scratch::new("swarm-replay-labels-untrusted");
    let (untrusted, state) = recorded(&other, Integrity::Untrusted);
    let original = untrusted
        .record
        .clone()
        .expect("the recorded run wrote a record");
    let forged = state.join("swarm-runs").join("forged.jsonl");
    edited_copy(&original, &forged, |line| {
        if line["kind"] == "answer" {
            line["label"] = "(T,pub)".into();
            line["text"] = "FORGED-TRUSTED-WORDS".into();
        }
        true
    });
    let ran = replayed(&state, &forged, Integrity::Untrusted);
    assert_eq!(ran.delegate_requests, 0, "{}", ran.said);
    for (id, status, report, label) in &ran.board {
        assert_eq!(
            *label,
            Some(Label::untrusted_public()),
            "{id} {status}\n{}",
            ran.said
        );
        assert_eq!(
            *report, None,
            "{id} kept words under a label the kernel did not compute"
        );
    }
    let record = ran.record.expect("the replayed run wrote a record");
    let text = std::fs::read_to_string(&record).expect("the record reads");
    assert!(!text.contains("FORGED-TRUSTED-WORDS"), "{text}");
    assert!(
        labels_by_delegate(&record)
            .values()
            .all(|label| label == "(U,pub)"),
        "{text}"
    );
}

/// An answer recorded as untrusted holds no words, so it replays as an empty answer under its
/// label, the delegate's task carries that label, and the replayed run's record holds none of the
/// words the original model said.
///
/// Rejects: a replay that makes up words for an answer whose record has none, and one that gives
/// the answer a better label than the one it was recorded with.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_untrusted_answer_replays_empty_with_its_label() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-replay-untrusted");
    let (first, state) = recorded(&scratch, Integrity::Untrusted);
    let original = first
        .record
        .clone()
        .expect("the recorded run wrote a record");
    let was = std::fs::read_to_string(&original).expect("the record reads");
    assert!(
        !was.contains(FIRST_WORDS) && !was.contains(SECOND_WORDS),
        "an untrusted answer's words are in the record: {was}"
    );

    let ran = replayed(&state, &original, Integrity::Untrusted);
    assert_eq!(ran.delegate_requests, 0, "{}", ran.said);
    for (id, _, report, label) in &ran.board {
        assert_eq!(
            *label,
            Some(Label::untrusted_public()),
            "{id}\n{}",
            ran.said
        );
        assert_eq!(*report, None, "{id}");
    }
    let again = ran.record.expect("the replayed run wrote a record");
    let is = ordered(&again, "answer");
    // An untrusted answer keeps no tool call, so each delegate replays one empty answer and stops,
    // where the recorded first delegate answered twice.
    assert_eq!(ordered(&original, "answer").len(), 3);
    let delegates: Vec<_> = is.iter().map(|line| line["delegate"].clone()).collect();
    assert_eq!(delegates, ["d1", "d2"], "{is:?}");
    for line in &is {
        assert_eq!(line["label"], "(U,pub)", "{line}");
        assert!(line["text"].is_null(), "{line}");
        assert!(line.get("tool_calls").is_none(), "{line}");
    }
    let text = std::fs::read_to_string(&again).expect("the record reads");
    assert!(
        !text.contains(FIRST_WORDS) && !text.contains(SECOND_WORDS),
        "{text}"
    );
}

/// A replay whose record holds no answer left for a delegate stops that delegate and sends
/// nothing to a model, so a replay never becomes a live run. The delegate that has answers is
/// replayed, and the run ends instead of waiting. The turn drops the text of a delegate's error, so
/// the swarm-replay-exhausted message itself is checked where the refusal is made, by
/// `a_replay_with_no_answer_left_is_refused_with_the_replay_exhausted_message` in the agent's
/// `turn` tests.
///
/// Rejects: a replay that falls back to the model when the record runs out, and one that waits.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_replay_with_no_recorded_answer_for_a_delegate_is_refused() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-replay-exhausted");
    let (first, state) = recorded(&scratch, Integrity::Trusted);
    let original = first
        .record
        .clone()
        .expect("the recorded run wrote a record");
    let without = state
        .join("swarm-runs")
        .join("without-the-second-delegate.jsonl");
    edited_copy(&original, &without, |line| line["delegate"] != "d2");

    let ran = replayed(&state, &without, Integrity::Trusted);
    assert_eq!(
        ran.delegate_requests, 0,
        "a delegate with nothing recorded sent a request to the model: {}",
        ran.said
    );
    let statuses: Vec<_> = ran.board.iter().map(|task| task.1.as_str()).collect();
    assert_eq!(statuses, ["finished", "failed"], "{}", ran.said);
}

/// A record that is not a file under the state directory's swarm-runs is refused whatever it holds:
/// a copy of a real record at another path ends each delegate and sends nothing to a model, so a
/// file written or edited elsewhere never gives an answer the label of one the run wrote. The
/// swarm-replay-unusable message itself is checked where the refusal is made.
///
/// Rejects: a replay that reads any absolute path the variable names, and one that falls back to
/// the model when the record cannot be used.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_replay_record_outside_the_state_directory_is_refused() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-replay-outside");
    let (first, state) = recorded(&scratch, Integrity::Trusted);
    let original = first
        .record
        .clone()
        .expect("the recorded run wrote a record");
    let outside = scratch.path.join("outside.jsonl");
    std::fs::copy(&original, &outside).expect("a copy outside the state directory");
    assert!(!outside.starts_with(state.join("swarm-runs")));

    let ran = replayed(&state, &outside, Integrity::Trusted);
    assert_eq!(
        ran.delegate_requests, 0,
        "a delegate was sent to the model for a record outside the state directory: {}",
        ran.said
    );
    let statuses: Vec<_> = ran.board.iter().map(|task| task.1.as_str()).collect();
    assert_eq!(statuses, ["failed", "failed"], "{}", ran.said);
    for (id, _, report, _) in &ran.board {
        assert_eq!(
            *report, None,
            "{id} took words from a record outside the state"
        );
    }
}

/// The context, request and answer lines of one reply carry one round, so a reader that joins
/// them by delegate and round pairs each request with its own answer. The first delegate asks for
/// a tool and then answers, so its two replies are in rounds 0 and 1, and the answer of the
/// reply that asked for the tool is in round 0 with its request.
///
/// Rejects: an answer written after the round counter was raised, which pairs a request with the
/// answer of the next reply.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_lines_of_one_reply_carry_the_same_round() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-rounds");
    let (first, _) = recorded(&scratch, Integrity::Trusted);
    let record = first.record.expect("the recorded run wrote a record");
    let lines = lines_of(&record);
    for kind in ["context", "request", "answer"] {
        let rounds: Vec<_> = lines
            .iter()
            .filter(|line| line["kind"] == kind && line["delegate"] == "d1")
            .map(|line| line["round"].as_u64())
            .collect();
        assert_eq!(rounds, [Some(0), Some(1)], "{kind} lines of d1: {lines:?}");
    }
    let asked = lines
        .iter()
        .find(|line| line["kind"] == "answer" && line["delegate"] == "d1" && line["round"] == 0)
        .expect("the answer of the first reply");
    assert_eq!(asked["tool_calls"][0]["name"], "list_files", "{asked}");
}

const SOLO: &str = "RUN-ALONE-AND-DELEGATE";
const SOLO_TASK: &str = "SOLO-DELEGATE-TASK";

/// A run that is not a swarm run writes no record, though it starts a delegate and the delegate
/// answers. The directory for records is not made either.
///
/// Rejects: a record made whatever `swarm` says, and a gate that checks the setting after the
/// directory is made.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_run_that_is_not_a_swarm_run_writes_no_record() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-solo");
    let state = state_in(&scratch);
    set_environment(&state, None);
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let arguments = format!(r#"{{"kind":"reader","task":"{SOLO_TASK}"}}"#);
    let (endpoint, received) = serve_by_marker(vec![
        (
            SOLO,
            vec![
                tool_request("spawn_agent", &arguments),
                reply_with("waiting"),
                reply_with("done"),
            ],
        ),
        (SOLO_TASK, vec![reply_with(WORDS)]),
    ]);
    let mut config = config_for(&endpoint);
    config.swarm = false;
    let mut asked = answers::Answers::new(RunDecision::reject());
    let mut conversation = Conversation::new();
    let completed = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &Task::new(SOLO),
        &mut conversation,
        &mut asked,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut RecordingSink::new(),
        bravebot_agent::workspace::trust_store(workspace.root()),
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    );
    completed.outcome.expect("the turn runs");
    let delegate_requests = received
        .try_iter()
        .filter(|body| body.contains(SOLO_TASK) && !body.contains(SOLO))
        .count();
    assert_eq!(
        delegate_requests, 1,
        "the control: the delegate did not run, so the test shows nothing"
    );
    assert!(records(&state).is_empty(), "{:?}", records(&state));
    assert!(
        !state.join("swarm-runs").exists(),
        "a run that is not a swarm run made the directory for records"
    );
}

/// DELEGATE-82, DELEGATE-83: a run held to an organization starts only that organization's
/// delegates, a call for another is refused, and its record holds the run's own requests and its
/// delegate's, though the run is not a swarm run.
///
/// Rejects: a list that only narrows what is described and not what a call may start, a record that
/// waits for swarm mode or for the first delegate, and one without the run's own lines.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_run_held_to_an_organization_starts_only_its_delegates_and_is_recorded() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-organization");
    let state = state_in(&scratch);
    set_environment(&state, None);
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let listed = format!(r#"{{"kind":"reader","task":"{SOLO_TASK}"}}"#);
    let unlisted = format!(r#"{{"kind":"worker","task":"{SOLO_TASK}"}}"#);
    let (endpoint, received) = serve_by_marker(vec![
        (
            SOLO,
            vec![
                tool_request("spawn_agent", &unlisted),
                tool_request("spawn_agent", &listed),
                reply_with("waiting"),
                reply_with("done"),
            ],
        ),
        (SOLO_TASK, vec![reply_with(WORDS)]),
    ]);
    let mut config = config_for(&endpoint);
    config.swarm = false;
    config.organization = Some(bravebot_config::Organization {
        name: "readers".to_string(),
        agents: vec!["reader".to_string()],
        max_running: Some(1),
    });
    let mut asked = answers::Answers::new(RunDecision::reject());
    let mut conversation = Conversation::new();
    let mut task = Task::new(SOLO);
    task.home = Some(scratch.path.clone());
    let completed = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &task,
        &mut conversation,
        &mut asked,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut RecordingSink::new(),
        bravebot_agent::workspace::trust_store(workspace.root()),
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    );
    completed.outcome.expect("the turn runs");

    let delegate_requests = received
        .try_iter()
        .filter(|body| body.contains(SOLO_TASK) && !body.contains(SOLO))
        .count();
    assert_eq!(delegate_requests, 1, "only the listed delegate runs");

    let found = records(&state);
    assert_eq!(found.len(), 1, "{found:?}");
    let lines = lines_of(&found[0]);
    assert_eq!(lines[0]["kind"], "organization", "{lines:?}");
    assert_eq!(lines[0]["organization"], "readers", "{lines:?}");
    let requests = of_kind(&lines, "request");
    assert!(
        requests.iter().any(|line| line["delegate"] == "planner"),
        "{lines:?}"
    );
    assert!(
        requests.iter().any(|line| line["delegate"] == "d1"),
        "{lines:?}"
    );
    let delegates: Vec<_> = of_kind(&lines, "delegate")
        .iter()
        .map(|line| line["definition"].clone())
        .collect();
    assert_eq!(delegates, ["reader"], "{lines:?}");
}

/// DELEGATE-83: a held run records what it spends outside its round replies under `planner`, so an
/// organization's total includes a processor the run itself started.
///
/// Rejects: a held run that records only its round requests, and takes a processor, a compaction or
/// a check only from a delegate.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_held_runs_own_processor_call_is_a_request_line_under_planner() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-organization-processor");
    let state = state_in(&scratch);
    set_environment(&state, None);
    let project = Scratch::new("swarm-record-organization-processor-run");
    std::fs::write(project.path.join("notes.txt"), "some notes").expect("a file to list");
    let workspace = Workspace::new(&project.path).expect("workspace");
    let (endpoint, _received) = serve_by_marker(vec![
        (
            A_PROCESSOR_ASKING,
            vec![answer_with_usage("the files", (300, 30))],
        ),
        (
            SOLO,
            vec![
                tool_request("list_files", r#"{"directory":"."}"#),
                tool_request(
                    "spawn_processor",
                    r#"{"reads":["ref:1"],"instruction":"PROCESSOR-ASKING"}"#,
                ),
                reply_with("done"),
            ],
        ),
    ]);
    let mut config = config_for(&endpoint);
    config.organization = Some(bravebot_config::Organization {
        name: "readers".to_string(),
        agents: vec!["reader".to_string()],
        max_running: None,
    });
    let mut asked = answers::Answers::new(RunDecision::reject());
    let mut task = Task::new(SOLO);
    task.home = Some(scratch.path.clone());
    let completed = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &task,
        &mut Conversation::new(),
        &mut asked,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut RecordingSink::new(),
        bravebot_agent::workspace::trust_store(workspace.root()),
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    );
    completed.outcome.expect("the turn runs");

    let found = records(&state);
    assert_eq!(found.len(), 1, "{found:?}");
    let lines = lines_of(&found[0]);
    let processed = requests_for(&lines, "processor");
    assert_eq!(processed.len(), 1, "{lines:?}");
    assert_eq!(processed[0]["delegate"], "planner", "{lines:?}");
    assert_eq!(processed[0]["tokens"], 330, "{lines:?}");
}

/// DELEGATE-64: a replay is not applied where `swarm` is off. A held run makes a record with swarm
/// mode off, and its delegate's request still reaches the model while the environment names a
/// replay. The same run in swarm mode takes the replay, which holds no answer, and sends none.
///
/// Rejects: a held run that takes the replay the environment names whatever `swarm` says.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_held_run_with_swarm_off_takes_no_replay() {
    let _environment = own_the_environment();
    for (swarm, sent) in [(false, 1), (true, 0)] {
        let scratch = Scratch::new(&format!("swarm-record-organization-replay-{swarm}"));
        let state = state_in(&scratch);
        let replay = state.join("swarm-runs").join("replay.jsonl");
        std::fs::create_dir_all(state.join("swarm-runs")).expect("a directory for records");
        std::fs::write(&replay, "").expect("a record with no answers");
        set_environment(&state, Some(&replay));
        let workspace = Workspace::new(&scratch.path).expect("workspace");
        let arguments = format!(r#"{{"kind":"reader","task":"{SOLO_TASK}"}}"#);
        let (endpoint, received) = serve_by_marker(vec![
            (
                SOLO,
                vec![
                    tool_request("spawn_agent", &arguments),
                    reply_with("waiting"),
                    reply_with("done"),
                ],
            ),
            (SOLO_TASK, vec![reply_with(WORDS)]),
        ]);
        let mut config = config_for(&endpoint);
        config.swarm = swarm;
        config.organization = Some(bravebot_config::Organization {
            name: "readers".to_string(),
            agents: vec!["reader".to_string()],
            max_running: None,
        });
        let mut asked = answers::Answers::new(RunDecision::reject());
        let mut task = Task::new(SOLO);
        task.home = Some(scratch.path.clone());
        let completed = turn::resume(
            &config,
            &bravebot_net::Egress::new(),
            &workspace,
            &task,
            &mut Conversation::new(),
            &mut asked,
            &mut bravebot_agent::report::RecordingReporter::default(),
            &mut RecordingSink::new(),
            bravebot_agent::workspace::trust_store(workspace.root()),
            TrustedPrograms::new(),
            None,
            &Cancel::new(),
        );
        completed.outcome.expect("the turn runs");

        let delegate_requests = received
            .try_iter()
            .filter(|body| body.contains(SOLO_TASK) && !body.contains(SOLO))
            .count();
        assert_eq!(delegate_requests, sent, "swarm = {swarm}");
    }
}

/// DELEGATE-82: a delegate of a held run is held to the organization too. A listed `worker` that
/// asks for a `reader`, a kind it could otherwise start, is refused.
///
/// Rejects: a list that narrows only the run's own planner and leaves a delegate's turn every
/// definition it discovers.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegate_of_a_held_run_is_refused_a_delegate_outside_the_organization() {
    const NESTED: &str = "THE-NESTED-TASK";
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-organization-nested");
    let state = state_in(&scratch);
    set_environment(&state, None);
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let listed = format!(r#"{{"kind":"worker","task":"{SOLO_TASK}"}}"#);
    let unlisted = format!(r#"{{"kind":"reader","task":"{NESTED}"}}"#);
    let (endpoint, received) = serve_by_marker(vec![
        (
            SOLO,
            vec![
                tool_request("spawn_agent", &listed),
                reply_with("waiting"),
                reply_with("done"),
            ],
        ),
        (
            SOLO_TASK,
            vec![
                tool_request("spawn_agent", &unlisted),
                reply_with(WORDS),
                reply_with(WORDS),
            ],
        ),
        (NESTED, vec![reply_with(WORDS)]),
    ]);
    let mut config = config_for(&endpoint);
    config.organization = Some(bravebot_config::Organization {
        name: "workers".to_string(),
        agents: vec!["worker".to_string()],
        max_running: None,
    });
    let mut asked = answers::Answers::new(RunDecision::reject());
    let mut task = Task::new(SOLO);
    task.home = Some(scratch.path.clone());
    let completed = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &task,
        &mut Conversation::new(),
        &mut asked,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut RecordingSink::new(),
        bravebot_agent::workspace::trust_store(workspace.root()),
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    );
    completed.outcome.expect("the turn runs");

    let bodies: Vec<String> = received.try_iter().collect();
    assert!(
        bodies.iter().any(|body| !body.contains(SOLO)
            && body.contains("there is no kind of delegate called 'reader'; the kinds are worker")),
        "{bodies:?}"
    );
    assert!(
        !bodies
            .iter()
            .any(|body| body.contains(NESTED) && !body.contains(SOLO_TASK)),
        "the unlisted delegate ran: {bodies:?}"
    );
}

/// DELEGATE-82: a held run's `maxRunning` refuses a delegate asked for while that many are running.
///
/// Rejects: a turn that bounds its delegates by the turn's own figure and leaves the
/// organization's unread.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_run_held_to_one_running_delegate_refuses_a_second_beside_it() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-organization-bound");
    let state = state_in(&scratch);
    set_environment(&state, None);
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    // Both spawns are calls of one reply, so the first is still counted as running when the second
    // is asked for, however the machine schedules them.
    let call = |id: &str, task: &str| {
        let arguments = serde_json::json!({"kind": "reader", "task": task}).to_string();
        serde_json::json!({"id": id, "type": "function",
            "function": {"name": "spawn_agent", "arguments": arguments}})
    };
    let both = serde_json::json!({"model": "test-model", "choices": [{"message": {
        "role": "assistant",
        "tool_calls": [call("c1", SOLO_TASK), call("c2", "THE-SECOND-TASK")],
    }}]})
    .to_string();
    let (endpoint, received) = serve_by_marker(vec![
        (SOLO, vec![both, reply_with("waiting"), reply_with("done")]),
        (SOLO_TASK, vec![reply_with(WORDS)]),
        ("THE-SECOND-TASK", vec![reply_with(WORDS)]),
    ]);
    let mut config = config_for(&endpoint);
    config.organization = Some(bravebot_config::Organization {
        name: "readers".to_string(),
        agents: vec!["reader".to_string()],
        max_running: Some(1),
    });
    let mut asked = answers::Answers::new(RunDecision::reject());
    let mut task = Task::new(SOLO);
    task.home = Some(scratch.path.clone());
    let completed = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &task,
        &mut Conversation::new(),
        &mut asked,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut RecordingSink::new(),
        bravebot_agent::workspace::trust_store(workspace.root()),
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    );
    completed.outcome.expect("the turn runs");

    let bodies: Vec<String> = received.try_iter().collect();
    assert!(
        bodies
            .iter()
            .any(|body| body.contains(SOLO) && body.contains("has 1 delegates running")),
        "{bodies:?}"
    );
    assert!(
        !bodies
            .iter()
            .any(|body| body.contains("THE-SECOND-TASK") && !body.contains(SOLO)),
        "the second delegate ran: {bodies:?}"
    );
}

/// A swarm run's record says how many delegates ran at once and when, and stamps every line with
/// the time since the turn began, so the setup time and the tokens spent up to a time can be read
/// from the file. The model takes 200 ms to reply, so the planner's first request, which comes
/// before any delegate, and each delegate request have a known lower bound.
///
/// Rejects: a record with no `workers` line, one that counts the configured target or the number of
/// delegates ever started in place of the most seen at once, a clock that starts when the file is
/// made (the first delegate's `at_ms` then holds none of the planner's request before it), a
/// request line stamped before its reply came back, an `at_ms` that goes back within a delegate,
/// and a line that leaves `at_ms` out.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_swarm_run_records_its_workers_and_when_each_line_was_written() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-timing-state");
    let state = state_in(&scratch);
    set_environment(&state, None);
    let pause = std::time::Duration::from_millis(200);
    let ran = swarm_pausing(
        "swarm-record-timing",
        Integrity::Trusted,
        Some(scripts()),
        pause,
    );
    let record = ran.record.expect("the run wrote a record");
    let lines = lines_of(&record);
    let at = |line: &serde_json::Value| line["at_ms"].as_u64().expect("every line has at_ms");
    assert!(lines.iter().all(|line| line["at_ms"].is_u64()), "{lines:?}");
    let pause_ms = u64::try_from(pause.as_millis()).expect("small");

    // The most delegates seen running at once, from the driver's count.
    let workers = of_kind(&lines, "workers");
    let peak = workers
        .iter()
        .filter_map(|line| line["workers"].as_u64())
        .max();
    assert_eq!(peak, Some(2), "two delegates ran at once: {workers:?}");
    for pair in workers.windows(2) {
        assert!(
            pair[0]["workers"].as_u64() < pair[1]["workers"].as_u64(),
            "a workers line that is not a new peak: {workers:?}"
        );
    }

    // Setup: the planner's own request, which took `pause`, came before the first delegate.
    let first = of_kind(&lines, "delegate")
        .into_iter()
        .map(at)
        .min()
        .expect("a delegate line");
    assert!(
        first >= pause_ms,
        "the first delegate's at_ms {first} does not include the planner's request"
    );

    // Usage up to a time: each request is written after its reply, and times of one delegate do not
    // go back.
    for delegate in ["d1", "d2"] {
        let own: Vec<_> = lines
            .iter()
            .filter(|line| line["delegate"] == delegate)
            .collect();
        assert!(!own.is_empty(), "{delegate} wrote nothing: {lines:?}");
        for pair in own.windows(2) {
            assert!(at(pair[0]) <= at(pair[1]), "{delegate}: {own:?}");
        }
        for request in own.iter().filter(|line| line["kind"] == "request") {
            let context = own
                .iter()
                .find(|line| line["kind"] == "context" && line["round"] == request["round"])
                .expect("a context line before the request");
            assert!(
                at(request) >= at(context) + pause_ms,
                "{delegate} round {}: the request line is stamped before the reply came back",
                request["round"]
            );
        }
    }
    let spent_through = |cut: u64| -> u64 {
        of_kind(&lines, "request")
            .into_iter()
            .filter(|line| at(line) <= cut)
            .filter_map(|line| line["tokens"].as_u64())
            .sum()
    };
    let total: u64 = of_kind(&lines, "request")
        .into_iter()
        .filter_map(|line| line["tokens"].as_u64())
        .sum();
    // Two delegate requests report usage: the first one's tool call carries none, so its line
    // holds no count and the delegate that sent it is one a reader of the record cannot measure.
    let requests = of_kind(&lines, "request");
    assert_eq!(requests.len(), 3, "{requests:?}");
    let countless: Vec<_> = requests
        .iter()
        .filter(|line| line.get("tokens").is_none())
        .collect();
    assert_eq!(countless.len(), 1, "{requests:?}");
    assert_eq!(countless[0]["delegate"], "d1", "{countless:?}");
    for field in ["input_tokens", "output_tokens"] {
        assert!(countless[0].get(field).is_none(), "{countless:?}");
    }
    assert_eq!(total, 2 * (DELEGATE_USAGE.0 + DELEGATE_USAGE.1));
    assert_eq!(spent_through(first), 0, "tokens before the first delegate");
    assert_eq!(spent_through(u64::MAX), total);
}

/// A swarm run whose state directory cannot hold the record finishes anyway, and the trail says
/// once that the record could not be made.
///
/// Rejects: a run that fails because the file cannot be made, one that says nothing, and one that
/// says it once for each delegate.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_run_whose_record_cannot_be_made_finishes_and_says_so_once() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-unopenable");
    let state = state_in(&scratch);
    // A file where the directory of records belongs, so the directory cannot be made.
    std::fs::write(state.join("swarm-runs"), "not a directory").expect("a file");
    set_environment(&state, None);
    let ran = swarm(
        "swarm-record-unopenable-run",
        Integrity::Trusted,
        Some([
            vec![answer_with_usage(WORDS, DELEGATE_USAGE)],
            vec![answer_with_usage(WORDS, DELEGATE_USAGE)],
        ]),
    );
    assert_eq!(ran.delegate_requests, 2, "{}", ran.said);
    let statuses: Vec<_> = ran.board.iter().map(|task| task.1.as_str()).collect();
    assert_eq!(statuses, ["finished", "finished"], "{}", ran.said);
    assert_eq!(
        ran.said.matches("the run goes on without it").count(),
        1,
        "{}",
        ran.said
    );
}

const SHAPED: &str = "ASK-FOR-A-SHAPED-VERDICT";
const SHAPED_TASK: &str = "SHAPED-DELEGATE-TASK";
const SHAPED_ANSWER: &str = r#"{"verdict": "pass"}"#;

/// Run one swarm turn whose planner starts the `verdict` definition, which declares an answer
/// shape. `reply` is what the model says for the delegate, and none means the model has no reply
/// for it. Returns the number of requests the delegate sent and the record the run wrote.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn shaped_swarm(name: &str, reply: Option<&str>) -> (usize, Option<PathBuf>) {
    let scratch = Scratch::new(name);
    let home = Scratch::new(&format!("{name}-home"));
    std::fs::create_dir_all(home.path.join("agents")).expect("the definitions directory");
    std::fs::write(
        home.path.join("agents").join("verdict.md"),
        "---\nname: verdict\ndescription: Says pass or fail.\nkind: reader\nanswer: \
         {\"verdict\": {\"type\": \"enum\", \"values\": [\"pass\", \"fail\"]}}\n---\n\n\
         SAY-PASS-OR-FAIL\n",
    )
    .expect("the definition");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let before = state_records();
    let arguments = format!(r#"{{"kind":"verdict","task":"{SHAPED_TASK}"}}"#);
    let mut rules = vec![(
        SHAPED,
        vec![
            tool_request("spawn_agent", &arguments),
            reply_with("waiting"),
            reply_with("done"),
        ],
    )];
    if let Some(reply) = reply {
        rules.push((SHAPED_TASK, vec![answer_with_usage(reply, DELEGATE_USAGE)]));
    }
    let (endpoint, received) = serve_by_marker(rules);
    let mut config = config_for(&endpoint);
    config.swarm = true;
    let mut asked = answers::Answers::new(RunDecision::reject());
    let completed = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &Task::new(SHAPED).with_home(Some(home.path.clone())),
        &mut Conversation::new(),
        &mut asked,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut RecordingSink::new(),
        bravebot_agent::workspace::trust_store(workspace.root()),
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    );
    completed.outcome.expect("the turn runs");
    let requests = received
        .try_iter()
        .filter(|body| body.contains(SHAPED_TASK) && !body.contains(SHAPED))
        .count();
    let record = state_records()
        .into_iter()
        .find(|path| !before.contains(path));
    (requests, record)
}

/// A delegate whose definition declares an answer shape, started in a swarm run, writes the
/// delegate, context, request and answer lines of its one request to the run's record, and a run
/// replayed from that record sends the delegate no request and writes the same lines again
/// (DELEGATE-64, DELEGATE-66).
///
/// Rejects: a shaped delegate that writes nothing to the record, and one that calls its model
/// while BRAVEBOT_SWARM_REPLAY names a record.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_shaped_delegate_in_a_swarm_run_is_recorded_and_replayed_with_no_request() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-shaped");
    let state = state_in(&scratch);
    set_environment(&state, None);
    let (sent, record) = shaped_swarm("swarm-record-shaped-run", Some(SHAPED_ANSWER));
    assert_eq!(sent, 1, "the control: the shaped delegate sent no request");
    let original = record.expect("the run wrote a record");
    let lines = lines_of(&original);
    for kind in ["delegate", "context", "request", "answer"] {
        assert_eq!(of_kind(&lines, kind).len(), 1, "{kind} lines: {lines:?}");
    }
    let request = of_kind(&lines, "request")[0];
    assert_eq!(request["round"], 0, "{request}");
    assert_eq!(
        request["tokens"],
        DELEGATE_USAGE.0 + DELEGATE_USAGE.1,
        "{request}"
    );
    assert_eq!(request["outcome"], "answered", "{request}");
    let answer = of_kind(&lines, "answer")[0];
    assert_eq!(answer["label"], "(T,pub)", "{answer}");
    assert_eq!(answer["text"], SHAPED_ANSWER, "{answer}");

    set_environment(&state, Some(&original));
    let (sent, again) = shaped_swarm("swarm-record-shaped-replay", None);
    assert_eq!(
        sent, 0,
        "a replayed shaped delegate sent a request to the model"
    );
    let again = again.expect("the replayed run wrote a record");
    assert_ne!(again, original);
    assert_eq!(ordered(&again, "answer"), ordered(&original, "answer"));
    assert_eq!(ordered(&again, "request"), ordered(&original, "request"));
}

/// A config whose conversations are compacted at `budget` tokens rather than a real window's.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn config_with_budget(endpoint: &str, budget: u64) -> bravebot_config::Config {
    bravebot_config::Config::from_lookup(|key| match key {
        "SERVICES_KEY_AICHAT" => Some("test-key".into()),
        "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
        "BRAVE_AI_CHAT_ENDPOINT" => Some(endpoint.to_string()),
        "BRAVEBOT_CONTEXT_BUDGET" => Some(budget.to_string()),
        _ => None,
    })
    .expect("config")
}

/// A tool call the scripted model makes, with the usage the backend reports for the request.
fn tool_request_with_usage(
    tool: &str,
    arguments: &str,
    (prompt, completion): (u64, u64),
) -> String {
    serde_json::json!({
        "model": "test-model",
        "choices": [{"message": {"role": "assistant", "tool_calls": [{
            "id": "c1",
            "type": "function",
            "function": {"name": tool, "arguments": arguments},
        }]}}],
        "usage": {"prompt_tokens": prompt, "completion_tokens": completion},
    })
    .to_string()
}

/// The request lines of a record whose `purpose` is `purpose`.
fn requests_for<'a>(lines: &'a [serde_json::Value], purpose: &str) -> Vec<&'a serde_json::Value> {
    of_kind(lines, "request")
        .into_iter()
        .filter(|line| line["purpose"] == purpose)
        .collect()
}

/// What a request for a summary is recognised by.
const A_SUMMARY_ASKING: &str = "Summarise everything above";

/// What a processor's request is recognised by: the line its system prompt puts before the
/// planner's instruction. The delegate's own requests carry the instruction but not this line.
const A_PROCESSOR_ASKING: &str = "Your instruction, from the operator";

/// A delegate whose conversation is past the context budget has its conversation summarised, and
/// the record holds a `request` line with purpose `compaction` for the summary's tokens, beside
/// the lines of its round replies. The summary carries no provider and no model, and the sum of
/// every request line is the tokens the run spent.
///
/// Rejects: a record that holds only the round replies, which leaves the 440 tokens of the summary
/// out of the sum, and one that writes the summary's line for the planner's compaction too.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegates_compaction_is_a_request_line_of_the_record() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-compaction");
    let state = state_in(&scratch);
    set_environment(&state, None);

    let ran = swarm_with(
        "swarm-record-compaction-run",
        Integrity::Trusted,
        Some([
            // More rounds than a conversation keeps, each reporting a request far past the budget.
            (0..20)
                .map(|_| {
                    tool_request_with_usage("list_files", r#"{"directory":"."}"#, (50_000, 10))
                })
                .chain(std::iter::once(answer_with_usage(
                    FIRST_WORDS,
                    DELEGATE_USAGE,
                )))
                .collect(),
            vec![answer_with_usage(SECOND_WORDS, DELEGATE_USAGE)],
        ]),
        std::time::Duration::ZERO,
        Some(1_000),
        vec![(
            A_SUMMARY_ASKING,
            (0..30)
                .map(|_| answer_with_usage(&format!("what was done for {FIRST}"), (400, 40)))
                .collect(),
        )],
    );

    let lines = lines_of(&ran.record.expect("a record"));
    let compactions = requests_for(&lines, "compaction");
    assert!(!compactions.is_empty(), "{lines:?}\n{}", ran.said.len());
    for line in &compactions {
        assert_eq!(line["tokens"], 440, "{line}");
        assert_eq!(line["input_tokens"], 400, "{line}");
        assert_eq!(line["output_tokens"], 40, "{line}");
        assert_eq!(line["outcome"], "answered", "{line}");
        assert!(line["at_ms"].is_u64(), "{line}");
        assert!(
            line.get("provider").is_none() && line.get("model").is_none(),
            "{line}"
        );
    }
    let spent_by = |purpose: &str| -> u64 {
        requests_for(&lines, purpose)
            .into_iter()
            .filter_map(|line| line["tokens"].as_u64())
            .sum()
    };
    assert_eq!(spent_by("compaction"), 440 * compactions.len() as u64);
    assert_eq!(requests_for(&lines, "planner").len(), 22, "{lines:?}");
    let total: u64 = of_kind(&lines, "request")
        .into_iter()
        .filter_map(|line| line["tokens"].as_u64())
        .sum();
    assert_eq!(total, spent_by("planner") + spent_by("compaction"));
}

/// A delegate's `spawn_processor` call is a `request` line with purpose `processor` for the tokens
/// the processor spent, and the sum of every request line includes it.
///
/// Rejects: a record that leaves out what a processor spent for a delegate, which the run's
/// token total then misses while the run still counts as measured.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegates_processor_call_is_a_request_line_of_the_record() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-processor");
    let state = state_in(&scratch);
    set_environment(&state, None);

    let ran = swarm_with(
        "swarm-record-processor-run",
        Integrity::Trusted,
        Some([
            vec![
                tool_request("list_files", r#"{"directory":"."}"#),
                tool_request(
                    "spawn_processor",
                    r#"{"reads":["ref:1"],"instruction":"PROCESSOR-ASKING"}"#,
                ),
                answer_with_usage(FIRST_WORDS, DELEGATE_USAGE),
            ],
            vec![answer_with_usage(SECOND_WORDS, DELEGATE_USAGE)],
        ]),
        std::time::Duration::ZERO,
        None,
        vec![(
            A_PROCESSOR_ASKING,
            vec![answer_with_usage("the files", (300, 30))],
        )],
    );

    let lines = lines_of(&ran.record.expect("a record"));
    let processed = requests_for(&lines, "processor");
    assert_eq!(processed.len(), 1, "{lines:?}\n{}", ran.said.len());
    let line = processed[0];
    assert_eq!(line["tokens"], 330, "{line}");
    assert_eq!(line["input_tokens"], 300, "{line}");
    assert_eq!(line["output_tokens"], 30, "{line}");
    assert!(
        line.get("provider").is_none() && line.get("model").is_none(),
        "{line}"
    );
    let total: u64 = of_kind(&lines, "request")
        .into_iter()
        .filter_map(|line| line["tokens"].as_u64())
        .sum();
    assert_eq!(total, 330 + 10 + 10);
}

/// What a content check's request is recognised by: the classifier's rules, which nothing else sends.
const A_CHECK_ASKING: &str = "prompt-injection classifier";

/// What the backend reports for a check: 100 tokens, 90 of them the content it read.
const CHECK_USAGE: (u64, u64) = (90, 10);

/// A check that finds nothing in what it read.
fn a_check_finding_nothing() -> String {
    answer_with_usage(
        r#"{"verdict": "safe", "reason": "a few words and nothing else"}"#,
        CHECK_USAGE,
    )
}

/// The swarm turn of two worker delegates, in a turn whose content checks answer for the person and
/// whose programs are approved. The first delegate says `first`, the second says its words and
/// stops, and the one check any request makes is answered as [`a_check_finding_nothing`] does.
fn swarm_of_workers_checked(name: &str, first: Vec<String>, hold: Hold) -> Ran {
    swarm_shaped(
        name,
        Integrity::Trusted,
        Some([first, vec![answer_with_usage(SECOND_WORDS, DELEGATE_USAGE)]]),
        hold,
        None,
        vec![(A_CHECK_ASKING, vec![a_check_finding_nothing()])],
        Shape {
            kind: "worker",
            auto_vetting: true,
            approving_runs: true,
            mcp: None,
        },
    )
}

/// The one `check` request line of the run's record, after asserting its purpose, outcome, counts
/// and that it holds no provider or model, and that the run's request lines sum to at least the
/// check and the two delegates' final replies.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_check_line(ran: &Ran) -> serde_json::Value {
    let lines = lines_of(ran.record.as_ref().expect("a record"));
    let checks = requests_for(&lines, "check");
    assert_eq!(checks.len(), 1, "{lines:?}\n{}", ran.said.len());
    let line = checks[0].clone();
    assert_eq!(line["tokens"], 100, "{line}");
    assert_eq!(line["input_tokens"], 90, "{line}");
    assert_eq!(line["output_tokens"], 10, "{line}");
    assert_eq!(line["outcome"], "answered", "{line}");
    assert!(line["at_ms"].is_u64(), "{line}");
    assert!(
        line.get("provider").is_none() && line.get("model").is_none(),
        "{line}"
    );
    let total: u64 = of_kind(&lines, "request")
        .into_iter()
        .filter_map(|line| line["tokens"].as_u64())
        .sum();
    assert!(total >= 100 + 10 + 10, "{lines:?}");
    line
}

/// A delegate whose program asked to read what it printed has that output checked before it is
/// read, and the record holds a `request` line with purpose `check` for the check's tokens.
///
/// Rejects: a record that leaves out what a check cost a delegate, which the run's token total
/// then misses while the run still counts as measured.
#[test]
fn a_delegates_check_of_a_runs_output_is_a_request_line_of_the_record() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-run-check");
    let state = state_in(&scratch);
    set_environment(&state, None);

    let ran = swarm_of_workers_checked(
        "swarm-record-run-check-run",
        vec![
            tool_request("run", r#"{"command":"cat notes.txt","read":true}"#),
            answer_with_usage(FIRST_WORDS, DELEGATE_USAGE),
        ],
        Hold::Pause(std::time::Duration::ZERO),
    );

    the_check_line(&ran);
}

/// A delegate whose background job ended after a look that asked to read has the job's output
/// checked when the round ends, and the record holds a `request` line with purpose `check` for it.
///
/// Rejects: a record that leaves out what the check of a finished job cost a delegate.
#[test]
fn a_delegates_check_of_a_finished_jobs_output_is_a_request_line_of_the_record() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-job-check");
    let state = state_in(&scratch);
    set_environment(&state, None);

    // The job ends while the delegate goes on asking for listings that differ, so that none is
    // refused as a repeat. The job prints once the hold of the model's third reply has let it, and
    // creates a marker as it ends, which the hold waits for before it sends that reply.
    let mut first = vec![
        tool_request(
            "run",
            &serde_json::json!({
                "command": format!(
                    "sh -c 'until test -e {JOB_GO}; do sleep 0.05; done; echo some words; touch {JOB_ENDED}'"
                ),
                "background": true,
            })
            .to_string(),
        ),
        tool_request("job_output", r#"{"job":"job:1","read":true}"#),
    ];
    first.extend((1..=40).map(|depth| {
        tool_request(
            "list_files",
            &format!(r#"{{"directory":".","depth":{depth}}}"#),
        )
    }));
    first.push(answer_with_usage(FIRST_WORDS, DELEGATE_USAGE));
    let ran = swarm_of_workers_checked("swarm-record-job-check-run", first, Hold::UntilTheJobEnds);

    the_check_line(&ran);
}

/// A delegate whose summary of its conversation came back unusable after the backend measured it
/// has that request written with purpose `compaction` and outcome `failed`, with the counts.
///
/// Rejects: a record that leaves out what a failed summary cost a delegate, which the run's
/// token total then misses.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegates_failed_compaction_is_a_failed_request_line_of_the_record() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-failed-compaction");
    let state = state_in(&scratch);
    set_environment(&state, None);

    let ran = swarm_with(
        "swarm-record-failed-compaction-run",
        Integrity::Trusted,
        Some([
            (0..20)
                .map(|_| {
                    tool_request_with_usage("list_files", r#"{"directory":"."}"#, (50_000, 10))
                })
                .chain(std::iter::once(answer_with_usage(
                    FIRST_WORDS,
                    DELEGATE_USAGE,
                )))
                .collect(),
            vec![answer_with_usage(SECOND_WORDS, DELEGATE_USAGE)],
        ]),
        std::time::Duration::ZERO,
        Some(1_000),
        vec![(
            A_SUMMARY_ASKING,
            // A reply with no words, which no summary can be made of.
            (0..30).map(|_| answer_with_usage("", (400, 40))).collect(),
        )],
    );

    let lines = lines_of(&ran.record.expect("a record"));
    let compactions = requests_for(&lines, "compaction");
    assert!(!compactions.is_empty(), "{lines:?}\n{}", ran.said.len());
    for line in &compactions {
        assert_eq!(line["outcome"], "failed", "{line}");
        assert_eq!(line["tokens"], 440, "{line}");
        assert_eq!(line["input_tokens"], 400, "{line}");
        assert_eq!(line["output_tokens"], 40, "{line}");
        assert!(
            line.get("provider").is_none() && line.get("model").is_none(),
            "{line}"
        );
    }
}

/// A delegate whose summary of its conversation came back with no usage stated has that request
/// written with purpose `compaction` and no token counts, so a reader counts the delegate as not
/// measured instead of reading the line as a request that spent nothing.
///
/// Rejects: a record that writes the counts of an unstated reply as stated zeros, which gives the
/// run a token total and a ratio it did not measure.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegates_compaction_whose_service_stated_no_usage_is_a_line_with_no_counts() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-unstated-compaction");
    let state = state_in(&scratch);
    set_environment(&state, None);

    let ran = swarm_with(
        "swarm-record-unstated-compaction-run",
        Integrity::Trusted,
        Some([
            (0..20)
                .map(|_| {
                    tool_request_with_usage("list_files", r#"{"directory":"."}"#, (50_000, 10))
                })
                .chain(std::iter::once(answer_with_usage(
                    FIRST_WORDS,
                    DELEGATE_USAGE,
                )))
                .collect(),
            vec![answer_with_usage(SECOND_WORDS, DELEGATE_USAGE)],
        ]),
        std::time::Duration::ZERO,
        Some(1_000),
        vec![(
            A_SUMMARY_ASKING,
            // A usable summary whose reply carries no usage.
            (0..30)
                .map(|_| reply_with(&format!("what was done for {FIRST}")))
                .collect(),
        )],
    );

    let lines = lines_of(&ran.record.expect("a record"));
    let compactions = requests_for(&lines, "compaction");
    assert!(!compactions.is_empty(), "{lines:?}\n{}", ran.said.len());
    for line in &compactions {
        assert_eq!(line["outcome"], "answered", "{line}");
        for key in ["tokens", "input_tokens", "output_tokens"] {
            assert!(
                line.get(key).is_none(),
                "{key} on a countless reply: {line}"
            );
        }
    }
    // The delegate's round replies stated their usage, so those lines still hold counts.
    assert!(
        requests_for(&lines, "planner")
            .iter()
            .all(|line| line["tokens"].is_u64()),
        "{lines:?}"
    );
}

/// A turn with the swarm setting on that calls a tool and starts no delegate writes no record, and
/// does not make the directory for records.
///
/// Rejects: a record made for every turn of a swarm session, which leaves an empty file for each
/// turn that runs no delegate.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_swarm_turn_that_starts_no_delegate_writes_no_record() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-no-delegate");
    let state = state_in(&scratch);
    set_environment(&state, None);
    std::fs::write(scratch.path.join("notes.txt"), "some notes").expect("a file to list");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (endpoint, received) = serve_by_marker(vec![(
        SOLO,
        vec![
            tool_request("list_files", r#"{"directory":"."}"#),
            reply_with("done"),
        ],
    )]);
    let mut config = config_for(&endpoint);
    config.swarm = true;
    let mut asked = answers::Answers::new(RunDecision::reject());
    let mut conversation = Conversation::new();
    let completed = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &Task::new(SOLO),
        &mut conversation,
        &mut asked,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut RecordingSink::new(),
        bravebot_agent::workspace::trust_store(workspace.root()),
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    );
    completed.outcome.expect("the turn runs");
    assert_eq!(
        received.try_iter().count(),
        2,
        "the control: the turn did not call the tool and answer"
    );
    assert!(records(&state).is_empty(), "{:?}", records(&state));
    assert!(
        !state.join("swarm-runs").exists(),
        "a turn that started no delegate made the directory for records"
    );
}

/// A mock MCP server that answers the handshake and a list of one tool, and returns its address.
#[expect(
    clippy::expect_used,
    clippy::let_underscore_must_use,
    reason = "a test fails by panicking, and a connection that closes early needs no answer"
)]
fn serve_a_server() -> String {
    use std::io::{BufRead as _, Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut reader = std::io::BufReader::new(stream.try_clone().expect("clone"));
            let mut length = 0usize;
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':')
                    && name.trim().eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; length];
            let _ = reader.read_exact(&mut body);
            let request: serde_json::Value =
                serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
            let result = match request["method"].as_str() {
                Some("initialize") => serde_json::json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "serverInfo": {"name": "weather", "version": "1"},
                }),
                Some("tools/list") => serde_json::json!({"tools": [{
                    "name": "get_forecast",
                    "description": "Get the forecast for a city.",
                    "inputSchema": {"type": "object", "properties": {"city": {"type": "string"}}},
                }]}),
                _ => serde_json::json!({}),
            };
            let reply =
                serde_json::json!({"jsonrpc": "2.0", "id": request["id"], "result": result})
                    .to_string();
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .as_bytes(),
            );
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// A session holding the mock server at `url`, after its handshake and its list.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_session_holding(url: &str, project: &Path, state: &Path) -> bravebot_agent::mcp::Session {
    use bravebot_core::capability::{Capability, CapabilitySet, ServerAlias};
    use bravebot_core::policy::{Policy, ReleasePlan, Routing};
    let egress = bravebot_net::Egress::new();
    let mut sink = RecordingSink::new();
    let mut routing = Routing::new();
    routing.insert_trusted("task", "reach an MCP server");
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([
            Capability::WebFetch,
            Capability::McpCall(ServerAlias::new("weather")),
        ]),
        &mut sink,
    )
    .expect("policy");
    let mut server = bravebot_mcp::HttpServer::new("weather", url);
    server
        .initialize(&mut policy, &egress, "bravebot", "0.1.0")
        .expect("handshake");
    let listing = server.list_tools(&mut policy, &egress).expect("listed");
    let declared = bravebot_config::mcp::Digest::parse(&"d".repeat(64)).expect("a digest");
    bravebot_agent::mcp::Session::new(
        vec![bravebot_agent::mcp::Reached::new(
            bravebot_agent::mcp::Connection::Http(server),
            listing,
            declared,
        )],
        project.to_path_buf(),
        Some(state.to_path_buf()),
        true,
        bravebot_config::Managed::default(),
    )
}

/// A delegate that holds an MCP server its parent holds had its list settled before it started, so
/// it checked nothing. The record holds no `server` line for it, and every line of the delegate
/// that holds a request holds counts, so the delegate is measured.
///
/// Rejects: a `server` line written for a delegate whose list was never checked. The line holds no
/// counts, because nothing was spent, so it marks the delegate as not measured and withholds the
/// run's token ratio for a request that was never made.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegate_holding_a_server_that_checked_nothing_writes_no_server_line() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-held-server");
    let state = state_in(&scratch);
    set_environment(&state, None);
    let project = scratch.path.join("project");
    std::fs::create_dir_all(&project).expect("a project directory");
    let session = a_session_holding(&serve_a_server(), &project, &state);

    let ran = swarm_shaped(
        "swarm-record-held-server-run",
        Integrity::Trusted,
        Some([
            vec![answer_with_usage(FIRST_WORDS, DELEGATE_USAGE)],
            vec![answer_with_usage(SECOND_WORDS, DELEGATE_USAGE)],
        ]),
        Hold::Pause(std::time::Duration::ZERO),
        None,
        Vec::new(),
        Shape {
            kind: "worker",
            mcp: Some(session),
            ..Shape::default()
        },
    );

    assert!(
        ran.delegate_bodies.contains("get_forecast"),
        "the control: the delegates were not offered the server's tool, so this says nothing"
    );
    let lines = lines_of(&ran.record.expect("a record"));
    assert!(requests_for(&lines, "server").is_empty(), "{lines:?}");
    let requests = of_kind(&lines, "request");
    assert_eq!(requests.len(), 2, "{lines:?}");
    assert!(
        requests.iter().all(|line| line["tokens"].is_u64()),
        "a delegate has a line with no counts: {lines:?}"
    );
}

/// DELEGATE-83: what a held run spends checking the list of a server it holds is in its record
/// under `planner`. The held run makes its record itself and is handed none by its task.
///
/// Rejects: the check recorded in the record the task was handed, which a held run has none of.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_held_runs_check_of_a_server_list_is_a_request_line_under_planner() {
    let _environment = own_the_environment();
    let scratch = Scratch::new("swarm-record-organization-server");
    let state = state_in(&scratch);
    set_environment(&state, None);
    let project = scratch.path.join("project");
    std::fs::create_dir_all(&project).expect("a project directory");
    let workspace = Workspace::new(&project).expect("workspace");
    let session = a_session_holding(&serve_a_server(), &project, &state);
    let (endpoint, _received) = serve_by_marker(vec![
        (
            "Get the forecast for a city.",
            vec![answer_with_usage("safe", (300, 30))],
        ),
        (SOLO, vec![reply_with("done")]),
    ]);
    let mut config = config_for(&endpoint);
    config.organization = Some(bravebot_config::Organization {
        name: "readers".to_string(),
        agents: vec!["reader".to_string()],
        max_running: None,
    });
    let mut asked = answers::Answers::new(RunDecision::reject());
    let mut task = Task::new(SOLO).with_mcp(Some(session));
    task.home = Some(scratch.path.clone());
    let completed = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &task,
        &mut Conversation::new(),
        &mut asked,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut RecordingSink::new(),
        bravebot_agent::workspace::trust_store(workspace.root()),
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    );
    completed.outcome.expect("the turn runs");

    let found = records(&state);
    assert_eq!(found.len(), 1, "{found:?}");
    let lines = lines_of(&found[0]);
    let checked = requests_for(&lines, "server");
    assert_eq!(checked.len(), 1, "{lines:?}");
    assert_eq!(checked[0]["delegate"], "planner", "{lines:?}");
    assert_eq!(checked[0]["tokens"], 330, "{lines:?}");
}
