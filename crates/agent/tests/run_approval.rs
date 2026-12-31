//! RUN-2, RUN-4 and RUN-5 through a whole turn: a pipeline of several stages is approved as the
//! plan that executes, and what it prints is labelled by what was vouched for, whatever else was
//! approved in the same turn.
//!
//! The unit tests hold each guarantee alone: the policy tests hold the endorsement, the vouching
//! and the label, and the exec tests hold the pipeline. None of them holds that the plan a person
//! is shown at the prompt is the plan that runs, or that the label the trail states for a
//! multi-stage line is the label of every one of its stages. These tests drive `run` through
//! `turn::resume` with a scripted model and read what the turn leaves behind: what the confirmer
//! was asked, the trail's `grant` and `provenance` entries, and the requests the planner was sent.
//! Where a test says so it also reads a file a line wrote (`upper.txt`, `fed.txt`), to show which
//! plan ran. The requests carry what a program printed only where the line was vouched for, and
//! the tests assert both that they do and that they do not for any other line.
//!
//! The trail's `provenance` entry is the assertion point for a line's label, and the planner's
//! request is the second one: output of a line nobody vouched for is behind a reference, and
//! output of a vouched line is the text itself, so its presence or absence in a request shows the
//! label the driver acted on.
//!
//! No confinement is involved, so none of these depends on the platform's sandbox; the programs
//! they start (`echo`, `tr`, `cat`, `sh`) are the ones every Unix has, so the file is Unix only.
#![cfg(unix)]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(clippy::panic, reason = "a test fails by panicking")]
#![expect(
    clippy::let_underscore_must_use,
    reason = "a file that is not there yet is removed before a test writes it, and a test fails by panicking"
)]

use bravebot_agent::confirm::{RunDecision, RunRequest};
use bravebot_agent::turn::{self, Task};
use bravebot_agent::{Confirmer, Workspace};
use bravebot_core::cancel::Cancel;
use bravebot_core::command::Route;
use bravebot_core::event::{Event, RecordingSink};
use bravebot_core::label::Label;
use bravebot_core::permissions::{Anchors, Permissions};
use bravebot_core::programs::{Command, TrustedPrograms};
use std::collections::VecDeque;
use std::path::Path;

#[path = "../test-support/mock_model.rs"]
mod mock_model;
use mock_model::{
    Scratch, answers::Answers, config_for, reply_with, serve_sequence, tool_request, trust_of,
};

/// A confirmer that answers the first runs it is asked about as it was told, in order, and every
/// later run with `after`. Everything else is [`Answers`], which approves the exposing reads,
/// writes, read output, vetted reads, fetches, servers, manifests, vouches and tool lists it is
/// asked about, and refuses MCP calls, paths, hosts, messages and moves.
struct Scripted {
    answers: Answers,
    queue: VecDeque<RunDecision>,
    after: RunDecision,
}

impl Scripted {
    fn new(queue: impl IntoIterator<Item = RunDecision>, after: RunDecision) -> Self {
        Self {
            answers: Answers::new(after.clone()),
            queue: queue.into_iter().collect(),
            after,
        }
    }
}

impl Confirmer for Scripted {
    fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
        self.answers.run = self.queue.pop_front().unwrap_or_else(|| self.after.clone());
        self.answers.confirm_run(request)
    }
    fn confirm_exposing_read(
        &mut self,
        request: &bravebot_agent::confirm::ExposureRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.answers.confirm_exposing_read(request)
    }
    fn confirm_write(
        &mut self,
        request: &bravebot_agent::confirm::WriteRequest,
    ) -> bravebot_agent::confirm::WriteDecision {
        self.answers.confirm_write(request)
    }
    fn confirm_read_output(
        &mut self,
        request: &bravebot_agent::confirm::OutputRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.answers.confirm_read_output(request)
    }
    fn confirm_vetted_read(
        &mut self,
        request: &bravebot_agent::confirm::VetRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.answers.confirm_vetted_read(request)
    }
    fn confirm_fetch(
        &mut self,
        request: &bravebot_agent::confirm::FetchRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.answers.confirm_fetch(request)
    }
    fn confirm_server(
        &mut self,
        request: &bravebot_agent::confirm::ServerRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.answers.confirm_server(request)
    }
    fn confirm_manifest(
        &mut self,
        request: &bravebot_agent::confirm::ManifestRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.answers.confirm_manifest(request)
    }
    fn confirm_vouch(
        &mut self,
        request: &bravebot_agent::confirm::VouchRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.answers.confirm_vouch(request)
    }
    fn confirm_tool_list(
        &mut self,
        request: &bravebot_agent::confirm::ToolListRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.answers.confirm_tool_list(request)
    }
    fn confirm_mcp_call(
        &mut self,
        request: &bravebot_agent::confirm::McpCallRequest,
    ) -> bravebot_agent::confirm::CallDecision {
        self.answers.confirm_mcp_call(request)
    }
    fn confirm_path(
        &mut self,
        request: &bravebot_agent::confirm::PathRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.answers.confirm_path(request)
    }
    fn confirm_host(
        &mut self,
        request: &bravebot_agent::confirm::HostRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.answers.confirm_host(request)
    }
    fn confirm_message(
        &mut self,
        request: &bravebot_agent::confirm::MessageRequest,
    ) -> bravebot_agent::confirm::MessageDecision {
        self.answers.confirm_message(request)
    }
    fn confirm_move(
        &mut self,
        request: &bravebot_agent::confirm::MoveRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.answers.confirm_move(request)
    }
    fn ask_user(&mut self, asking: &bravebot_core::ask::Asking) -> Vec<bravebot_core::ask::Answer> {
        self.answers.ask_user(asking)
    }
    fn interjection(&mut self) -> Option<String> {
        self.answers.interjection()
    }
}

/// What one scripted turn left behind. The planner's requests hold the output of a vouched line as
/// text and of any other line as a reference; nothing else here holds a byte a program printed.
struct Turned {
    /// What the confirmer was asked about a run, in order.
    asked: Vec<RunRequest>,
    /// The trail, in order.
    trail: Vec<Event>,
    /// Every request the model received. The first holds the task, the next one each tool result.
    bodies: Vec<String>,
    /// What the session has vouched for when the turn ends.
    programs: TrustedPrograms,
}

impl Turned {
    /// How many endorsements of a plan were issued, and how many were consumed by a run.
    fn endorsements(&self) -> (usize, usize) {
        let count = |wanted: &str| {
            self.trail
                .iter()
                .filter(|event| {
                    matches!(
                        event,
                        Event::GatePassed { gate: "grant", detail } if detail.starts_with(wanted)
                    )
                })
                .count()
        };
        (
            count("endorsed run.plan"),
            count("consumed endorsement for run.plan"),
        )
    }

    /// The label each `run` line's `provenance` entry states for its output, in order.
    fn labels(&self) -> Vec<String> {
        self.trail
            .iter()
            .filter_map(|event| match event {
                Event::GatePassed {
                    gate: "provenance",
                    detail,
                } => detail
                    .strip_prefix("run: output labelled ")?
                    .split_once(", ")
                    .map(|(label, _)| label.to_string()),
                _ => None,
            })
            .collect()
    }

    /// The result the planner was sent for its `n`th call (from 0): the content of the last tool
    /// message in the request after it.
    ///
    /// A request holds the system prompt and every earlier result as well, so searching the whole
    /// body finds words that the prompt or an earlier call put there. Every call is answered in
    /// its own round, so the newest tool message answers the call named, whether the answer is
    /// text, a reference or a refusal.
    fn result_of(&self, call: usize) -> String {
        let body = self.bodies.get(call + 1).unwrap_or_else(|| {
            panic!("no request after call {call}: {} bodies", self.bodies.len())
        });
        let request: serde_json::Value = serde_json::from_str(body).expect("a request");
        let newest = request["messages"]
            .as_array()
            .expect("messages")
            .iter()
            .rfind(|message| message["role"] == "tool")
            .unwrap_or_else(|| panic!("no tool message in the request after call {call}: {body}"));
        match &newest["content"] {
            serde_json::Value::String(text) => text.clone(),
            serde_json::Value::Array(parts) => parts
                .iter()
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            other => panic!("a tool message with content {other}"),
        }
    }
}

/// The settings a turn is run under.
struct Settings {
    programs: TrustedPrograms,
    permissions: Permissions,
    /// A state directory and a session, where a test records an answer past the turn.
    remembering: Option<(std::path::PathBuf, String)>,
}

impl Settings {
    fn none() -> Self {
        Self {
            programs: TrustedPrograms::new(),
            permissions: Permissions::default(),
            remembering: None,
        }
    }

    fn vouching(programs: Vec<Command>) -> Self {
        Self {
            programs: TrustedPrograms::from_iter(programs),
            ..Self::none()
        }
    }
}

/// One turn in `work`, a trusted directory whose startup answer did not say confined lines run, in
/// which the planner makes each call of `calls` to `run` in order and then says it is done.
///
/// The turn confines none of its runs, so what asks, and what a line prints is labelled, is the
/// approval and the vouching and not the platform.
fn turn_making(
    work: &Path,
    calls: &[serde_json::Value],
    confirmer: &mut Scripted,
    settings: Settings,
) -> Turned {
    let _starting = SCRIPT_WRITES
        .read()
        .unwrap_or_else(|held| held.into_inner());
    let workspace = Workspace::new(work).expect("workspace");
    let mut replies: Vec<String> = calls
        .iter()
        .map(|call| tool_request("run", &call.to_string()))
        .collect();
    replies.push(reply_with("done"));
    let (endpoint, received) = serve_sequence(replies);
    let config = config_for(&endpoint);
    let egress = bravebot_net::Egress::new();
    let mut sink = RecordingSink::new();
    let mut task = Task::new("run it").with_permissions(settings.permissions);
    if let Some((home, session)) = settings.remembering {
        task = task.with_home(Some(home)).remembering(Some(session));
    }
    let trust = trust_of(&workspace, false);
    let completed = turn::resume(
        &config,
        &egress,
        &workspace,
        &task,
        &mut bravebot_agent::Conversation::new(),
        confirmer,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut sink,
        trust,
        settings.programs,
        None,
        &Cancel::new(),
    );
    completed.outcome.as_ref().expect("the turn runs");
    Turned {
        asked: std::mem::take(&mut confirmer.answers.runs),
        trail: sink.events().to_vec(),
        bodies: received.try_iter().collect(),
        programs: completed.decisions.programs,
    }
}

/// A vouched entry for `program` under `args`, given in `tree`, as a run looks it up.
///
/// The entry holds the path the plan starts the program by and the canonical spelling of `tree`,
/// which is the one a run's directory comes back in: an entry spelled any other way names a tree
/// no run is ever in, so it would cover nothing and a test resting on it would pass for the wrong
/// reason. Each test also asserts that its control is not asked about, so an entry that matched
/// nothing is found there.
fn vouched_in(program: &str, args: &[&str], tree: &Path) -> Command {
    let found = bravebot_agent::programs::find(program, tree).expect("the program exists");
    Command::new(
        found.resolved,
        args.iter().map(|arg| arg.to_string()).collect(),
        tree.canonicalize().expect("the tree exists"),
    )
    .started_as(found.started_as)
}

fn run_of(command: &str) -> serde_json::Value {
    serde_json::json!({ "command": command })
}

fn the_stages(request: &RunRequest) -> Vec<(String, Vec<String>)> {
    request
        .plan
        .steps()
        .iter()
        .map(|step| (step.program.clone(), step.args.clone()))
        .collect()
}

fn untrusted_private() -> String {
    Label::untrusted_private().to_string()
}

fn trusted_private() -> String {
    Label::trusted_private().to_string()
}

/// RUN-2, RUN-4 and RUN-5 through a turn, the walking skeleton: a two-stage line is put to the
/// person as the two stages it compiled to, the approval is issued for that plan and spent by the
/// run, the programs run, and what they printed is stated as `(U,priv)` and reaches the planner as
/// a reference and not as bytes.
///
/// The controls are what stop this passing for the wrong reason. The output file holds the
/// uppercased text, so both stages ran in the order the prompt showed and the approval was acted
/// on, and the planner's request carries the call's own words, lowercase, so the absence of the
/// uppercase text is not an absence of everything. The same two stages, each vouched for, are the
/// control that the label is not `(U,priv)` for every line.
#[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
#[test]
fn a_two_stage_line_is_asked_as_compiled_runs_as_asked_and_prints_untrusted_private() {
    let scratch = Scratch::new("run-approval-skeleton");
    let work = scratch.path.join("work");
    std::fs::create_dir_all(&work).expect("work");
    // The destination exists before the turn, so a run that appended to it and one that truncated
    // it leave different bytes.
    std::fs::write(work.join("upper.txt"), "stale\n").expect("seed upper.txt");
    let workspace = Workspace::new(&work).expect("workspace");
    let line = "echo alpha | tr alph ALPH > upper.txt";

    let mut person = Scripted::new(
        [RunDecision::approve(), RunDecision::approve()],
        RunDecision::reject(),
    );
    // The second line prints `bmqib`, which the planner's own words never spell, so the absence of
    // it below can fail: the first line prints nothing, its stdout going to the file.
    let printing = "echo alpha | tr alph bmqi";
    let turned = turn_making(
        &work,
        &[run_of(line), run_of(printing)],
        &mut person,
        Settings::none(),
    );

    let [request, printed] = turned.asked.as_slice() else {
        panic!("the lines were asked about {} times", turned.asked.len());
    };
    assert_eq!(
        the_stages(printed)[1],
        (
            "tr".to_string(),
            vec!["alph".to_string(), "bmqi".to_string()]
        ),
        "the second question was not about the line that prints"
    );
    assert_eq!(
        the_stages(request),
        [
            ("echo".to_string(), vec!["alpha".to_string()]),
            (
                "tr".to_string(),
                vec!["alph".to_string(), "ALPH".to_string()]
            ),
        ],
        "the prompt did not show the two stages the line compiled to, in order"
    );
    for step in request.plan.steps() {
        assert!(
            step.resolved.is_absolute(),
            "{} was not resolved before it was put to the person: {:?}",
            step.program,
            step.resolved
        );
        assert!(
            step.started_as.is_absolute()
                && step.started_as.file_name() == Some(std::ffi::OsStr::new(&step.program))
                && step.resolved.is_file(),
            "{} was shown as started as {:?} and resolved to {:?}",
            step.program,
            step.started_as,
            step.resolved
        );
    }
    assert_eq!(
        request
            .plan
            .steps()
            .iter()
            .map(|step| step.routes.clone())
            .collect::<Vec<_>>(),
        [
            Vec::new(),
            vec![Route::Stdout {
                path: workspace.root().join("upper.txt"),
                append: false,
            }]
        ],
        "the prompt did not show the second stage's stdout going to upper.txt, truncating it"
    );
    assert_eq!(request.plan.directory, workspace.root());
    assert_eq!(request.plan.writes, [workspace.root().join("upper.txt")]);
    assert!(request.plan.stdin.is_none());
    assert!(!request.feeds_a_reference());

    assert_eq!(
        std::fs::read_to_string(work.join("upper.txt")).expect("the line ran"),
        "ALPHA\n",
        "the approved plan did not run, or ran its stages in another order"
    );
    assert_eq!(
        turned.endorsements(),
        (2, 2),
        "one approval was not issued for each plan and spent by its run"
    );
    assert_eq!(turned.labels(), [untrusted_private(), untrusted_private()]);
    assert!(
        turned.programs.is_empty(),
        "a one-shot yes vouched for a program"
    );
    let told = turned.result_of(0);
    assert!(
        told.contains("It exited 0."),
        "the planner was not told the line succeeded: {told}"
    );
    assert!(
        told.contains("It printed nothing.") && !told.contains("ref:"),
        "the line that redirects its output was handed a reference to nothing: {told}"
    );
    let told = turned.result_of(1);
    assert!(
        told.contains("It exited 0."),
        "the line that prints was not run: {told}"
    );
    assert!(
        told.contains("[ref:") && told.contains("1 lines, 6 bytes, (U,priv)). Quarantined"),
        "what the line printed (`bmqib`, 6 bytes) was not handed back as a quarantined \
         (U,priv) reference: {told}"
    );
    assert!(
        !told.contains("bmqib") && !told.contains("BMQIB"),
        "what the line printed reached the planner: {told}"
    );

    // The control: the same two stages, each vouched for, with no redirection to ask about. What
    // they print is the planner's to read, which is what makes the absence above mean something.
    let line = "echo alpha | tr alph ALPH";
    let vouched = Settings::vouching(vec![
        vouched_in("echo", &["alpha"], &work),
        vouched_in("tr", &["alph", "ALPH"], &work),
    ]);
    let mut person = Scripted::new([], RunDecision::reject());
    let turned = turn_making(&work, &[run_of(line)], &mut person, vouched);
    assert!(
        turned.asked.is_empty(),
        "a line whose every stage was vouched for was asked about, so the entries did not match"
    );
    assert_eq!(turned.endorsements(), (1, 1));
    assert_eq!(turned.labels(), [trusted_private()]);
    let told = turned.result_of(0);
    assert!(told.contains("It exited 0."));
    assert!(
        told.contains("ALPHA") && !told.contains("ref:"),
        "what the vouched line printed was not handed to the planner as text: {told}"
    );
}

/// Rules as a settings file would carry them. A rule that does not parse is dropped, and a test
/// resting on a dropped rule would pass by matching nothing.
fn allowing(allow: &[&str]) -> Permissions {
    let owned: Vec<String> = allow.iter().map(|rule| rule.to_string()).collect();
    let (permissions, rejected) = Permissions::parse(&[], &[], &owned, &Anchors::none());
    assert!(rejected.is_empty(), "a rule in this test did not parse");
    permissions
}

/// RUN-5 and RUN-4 through a turn: stages vouched for one line at a time are covered when a later
/// line joins them, in either order, and what the joined line prints is `(T,priv)`. A joined line
/// with one stage nobody vouched for is asked about and, after a one-shot yes, prints `(U,priv)`
/// and leaves the vouched stages as they were: the yes vouches for nothing.
///
/// This is the recombination control for the approval cases below, which a fixture that refused
/// every line it had not seen whole would fail. It rejects a driver that records a vouch for the
/// line and not for its stages (the joined line would ask), one that treats a vouch as covering
/// any line containing a vouched stage (the line with `tr -d l` would not ask), and one that
/// lets a stage's vouch label the whole line (the line with the unvouched stage would print
/// `(T,priv)`).
#[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
#[test]
fn stages_vouched_one_line_at_a_time_run_recombined_and_an_unvouched_stage_asks_and_quarantines() {
    let scratch = Scratch::new("run-approval-recombine");
    let work = scratch.path.join("work");
    std::fs::create_dir_all(&work).expect("work");

    let mut person = Scripted::new(
        [
            RunDecision::approve_always(),
            RunDecision::approve_always(),
            RunDecision::approve(),
            RunDecision::approve(),
        ],
        RunDecision::reject(),
    );
    // `tr -d a` is vouched for from the start. It drops a byte, so the byte count of what the
    // mixed line prints below shows the filter ran.
    let turned = turn_making(
        &work,
        &[
            run_of("echo alpha"),
            run_of("tr alph ALPH"),
            run_of("echo alpha | tr alph ALPH"),
            run_of("tr alph ALPH | echo alpha"),
            // A vouched producer (`echo alpha`) feeding an unvouched filter that deletes a byte.
            run_of("echo alpha | tr -d l"),
            // An unvouched producer (`echo beta`) feeding a vouched filter (`tr -d a`).
            run_of("echo beta | tr -d a"),
        ],
        &mut person,
        Settings::vouching(vec![vouched_in("tr", &["-d", "a"], &work)]),
    );

    let lines: Vec<Vec<(String, Vec<String>)>> = turned.asked.iter().map(the_stages).collect();
    assert_eq!(
        lines.len(),
        4,
        "the two vouched lines and the two with an unvouched stage were not the lines asked \
         about: {lines:#?}"
    );
    assert_eq!(
        lines[3],
        [
            ("echo".to_string(), vec!["beta".to_string()]),
            ("tr".to_string(), vec!["-d".to_string(), "a".to_string()]),
        ],
        "the fourth question was not about the line whose unvouched stage comes first"
    );
    assert_eq!(
        lines[2],
        [
            ("echo".to_string(), vec!["alpha".to_string()]),
            ("tr".to_string(), vec!["-d".to_string(), "l".to_string()]),
        ],
        "the third question was not about the line with the stage nobody vouched for"
    );
    assert_eq!(
        turned.labels(),
        [
            trusted_private(),
            trusted_private(),
            trusted_private(),
            trusted_private(),
            untrusted_private(),
            untrusted_private(),
        ],
        "the label of each line was not that of its stages: vouched ones trusted, and a line \
         with one unvouched stage, first or last, untrusted"
    );
    assert_eq!(turned.endorsements(), (6, 6));
    assert_eq!(
        turned.programs.len(),
        3,
        "the vouched programs are not exactly the one vouched at the start and the two the person \
         said always to, or a one-shot yes vouched for a stage"
    );
    for call in 0..6 {
        assert!(
            turned.result_of(call).contains("It exited 0."),
            "call {call} did not run: {}",
            turned.result_of(call)
        );
    }
    // The vouched lines' output is the planner's to read, and the lines with an unvouched stage
    // are the only ones whose output is behind a reference.
    // Only the uppercased text is searched for: the lowercase `alpha` is also in the line the
    // result names, so it would not show that the output itself was handed over.
    assert!(
        turned.result_of(2).contains("ALPHA"),
        "what the vouched line printed was not handed to the planner as text: {}",
        turned.result_of(2)
    );
    // The reversed line prints the lowercase `alpha`, which the call also spells, so only the text
    // after the exit sentence is searched, and a reference in it is the output not delivered.
    let reversed = turned.result_of(3);
    let printed = reversed
        .split_once("It exited 0.")
        .map_or("", |(_, rest)| rest);
    assert!(
        printed.contains("alpha") && !printed.contains("ref:"),
        "what the vouched reversed line printed was not handed to the planner as text: {reversed}"
    );
    let newest = turned.result_of(4);
    assert!(
        newest.contains("It exited 0.") && newest.contains("ref:"),
        "the newest result was not found: {newest}"
    );
    // The vouched producer prints `alpha` and a newline, 6 bytes. The unvouched final stage
    // deletes the `l`, so what the line printed is `apha` and a newline, 5 bytes. The count is the
    // final stage's and not the producer's, so it shows the unvouched filter ran and that the
    // reference is to the line's output.
    assert!(
        newest.contains("1 lines, 5 bytes, (U,priv)). Quarantined"),
        "what the line with an unvouched final stage printed was not handed back as a quarantined \
         (U,priv) reference of 5 bytes, so the filter did not run on it: {newest}"
    );
    assert!(
        !newest.contains("6 bytes") && !newest.contains("apha\n") && !newest.contains("ALPHA"),
        "what the line with an unvouched stage printed reached the planner, or was not \
         filtered: {newest}"
    );
    // The unvouched stage comes first and the vouched filter last, so a decision that rested on
    // the last stage alone would print `bet` as text. It is asked about and quarantined. The
    // filter deletes the `a` of `beta`, so what the line printed is `bet` and a newline, 4 bytes.
    // Without the filter it would be `beta` and a newline, 5 bytes, so the count shows the filter
    // ran.
    let first = turned.result_of(5);
    assert!(
        first.contains("It exited 0.")
            && first.contains("[ref:")
            && first.contains("1 lines, 4 bytes, (U,priv)). Quarantined"),
        "what the line with an unvouched first stage printed was not handed back as a \
         quarantined (U,priv) reference of 4 bytes, so the filter did not run on it: {first}"
    );
    assert!(
        !first.contains("5 bytes") && !first.contains("(T,priv)"),
        "what the line with an unvouched first stage printed was not filtered, or was handed \
         over as text: {first}"
    );
}

/// RUN-2 through a turn: the person's yes is for the plan they were shown. A line that differs in
/// one stage, its argument or the file it writes is a different plan, so
/// it is put to the person again, and a refusal leaves it unrun and unendorsed. The directory it
/// runs in is the subject of
/// `a_yes_to_a_line_is_not_a_yes_to_the_same_line_in_another_directory`, which holds the line
/// fixed, because a line that redirects to a relative file also changes the path it writes when the directory changes.
///
/// Each variant is the line `echo alpha | tr alph ALPH > upper.txt` with one thing changed, and each
/// pair is checked to differ in the plan's canonical form, which is what an endorsement is bound
/// to, so a variant that compiled to the same plan could not pass. The first answer is a yes and
/// every later one a refusal. The control is the same pairs under a yes for both, which run:
/// each variant is a line that works, so the refusal is the person's and not a failure.
///
/// The control for the refusal is the same fed call with a no for the second question: the planner
/// is told it was refused and the file it would have written is absent.
///
/// It rejects a driver that takes the yes for the first line as the answer to the next one, and
/// one that endorses the second line without asking. The plan a person endorses is the plan
/// `exec` runs because both are one value in `run_line`; the endorsement's key is the policy
/// unit tests' subject.
#[test]
fn a_yes_to_one_plan_is_not_a_yes_to_a_line_that_differs_in_one_part() {
    let scratch = Scratch::new("run-approval-changed");
    let work = scratch.path.join("work");
    std::fs::create_dir_all(&work).expect("work");
    let original = "echo alpha | tr alph ALPH > upper.txt";
    // (what changed, the second call, the file the second plan would write if it ran, and what
    // it writes there)
    let variants: [(&str, serde_json::Value, &str, &str); 3] = [
        (
            "a stage",
            run_of("echo alpha | cat > upper.txt"),
            "upper.txt",
            "alpha\n",
        ),
        (
            "an argument",
            run_of("echo alpha | tr alph alph > upper.txt"),
            "upper.txt",
            "alpha\n",
        ),
        (
            "the destination",
            run_of("echo alpha | tr alph ALPH > lower.txt"),
            "lower.txt",
            "ALPHA\n",
        ),
    ];

    for (changed, second, lands, written) in variants {
        let _ = std::fs::remove_file(work.join("upper.txt"));
        let _ = std::fs::remove_file(work.join("lower.txt"));
        let calls = [run_of(original), second];

        let mut person = Scripted::new([RunDecision::approve()], RunDecision::reject());
        let turned = turn_making(&work, &calls, &mut person, Settings::none());
        let [first, next] = turned.asked.as_slice() else {
            panic!("{changed}: {} questions, not two", turned.asked.len());
        };
        assert_ne!(
            first.plan.canonical(),
            next.plan.canonical(),
            "{changed}: the variant compiled to the same plan, so it proves nothing"
        );
        // The first plan writes `ALPHA\n`. The stage and argument variants write `alpha\n`
        // to the same file if they run, so the file holding the first plan's bytes is what shows
        // the refused plan did not run; the destination variant writes to a file of its own.
        assert_eq!(
            std::fs::read_to_string(work.join("upper.txt")).expect("the approved plan did not run"),
            "ALPHA\n",
            "{changed}: the approved plan did not run, or the refused plan overwrote its file"
        );
        let landed = work.join(lands);
        assert!(
            lands == "upper.txt" || !landed.exists(),
            "{changed}: the refused plan wrote {lands}"
        );
        assert!(
            turned
                .result_of(1)
                .contains("refused: the user did not approve running this"),
            "{changed}: the changed plan was not refused: {}",
            turned.result_of(1)
        );
        assert_eq!(
            turned.endorsements(),
            (1, 1),
            "{changed}: the changed plan was endorsed"
        );
        assert_eq!(turned.labels(), [untrusted_private()], "{changed}");

        // The control: a yes to both runs both.
        let _ = std::fs::remove_file(work.join("upper.txt"));
        let mut person = Scripted::new([], RunDecision::approve());
        let turned = turn_making(&work, &calls, &mut person, Settings::none());
        assert_eq!(turned.asked.len(), 2, "{changed}");
        let told = turned.result_of(1);
        assert!(
            told.contains("It exited 0."),
            "{changed}: the approved variant did not succeed: {told}"
        );
        assert_eq!(
            std::fs::read_to_string(&landed).expect("the control wrote the file"),
            written,
            "{changed}: the approved variant did not write {lands} in full, so the refusal above \
             is not the person's"
        );
        assert_eq!(turned.endorsements(), (2, 2), "{changed}");
        assert_eq!(
            turned.labels(),
            [untrusted_private(), untrusted_private()],
            "{changed}"
        );
    }
}

/// RUN-2 through a turn: the same two stages in the other order are another plan. The pair has no
/// redirection, so no stage carries a route that the swap moves, and the two plans are asserted to
/// hold the same stages once sorted, so the order is the only difference between them and the
/// canonical forms are asserted to differ by it. `tee copy.txt` writes a file of its own, and `echo`
/// ignores its standard input, so each stage leaves a trace of its own: `echo alpha | tee copy.txt`
/// leaves `alpha\n` in `copy.txt`, and `tee copy.txt | echo alpha` has `tee` read nothing and leave
/// `copy.txt` empty while `echo` prints `alpha\n`.
///
/// The control is a yes to both. The second line starts after the first has written `alpha\n`, so
/// an empty `copy.txt` at the end shows that `tee` started in the reversed order, and `echo`'s six
/// bytes in the planner's result show that it started too. The refusal of the second is then the
/// person's, and the file still holding `alpha\n` after it shows the reversed line did not run.
#[test]
fn a_yes_to_a_line_is_not_a_yes_to_the_same_stages_in_another_order() {
    let scratch = Scratch::new("run-approval-order");
    let work = scratch.path.join("work");
    std::fs::create_dir_all(&work).expect("work");
    let calls = [
        run_of("echo alpha | tee copy.txt"),
        run_of("tee copy.txt | echo alpha"),
    ];

    let mut person = Scripted::new([RunDecision::approve()], RunDecision::reject());
    let turned = turn_making(&work, &calls, &mut person, Settings::none());
    let [first, next] = turned.asked.as_slice() else {
        panic!("{} questions, not two", turned.asked.len());
    };
    let sorted = |request: &RunRequest| {
        let mut stages = the_stages(request);
        stages.sort();
        stages
    };
    assert_eq!(sorted(first), sorted(next));
    assert_ne!(
        the_stages(first),
        the_stages(next),
        "the order did not change"
    );
    assert!(first.plan.writes.is_empty() && next.plan.writes.is_empty());
    assert_eq!(first.plan.directory, next.plan.directory);
    assert_ne!(
        first.plan.canonical(),
        next.plan.canonical(),
        "the plans differ only in the order of their stages and have one canonical form"
    );
    assert!(
        turned
            .result_of(1)
            .contains("refused: the user did not approve running this"),
        "the reordered line was not refused: {}",
        turned.result_of(1)
    );
    assert_eq!(
        std::fs::read_to_string(work.join("copy.txt")).expect("the approved line ran"),
        "alpha\n",
        "the approved line did not run, or the refused line ran and emptied the file"
    );
    assert_eq!(turned.endorsements(), (1, 1));
    assert_eq!(turned.labels(), [untrusted_private()]);

    // The control: a yes to both runs both, and the second leaves the file empty.
    let _ = std::fs::remove_file(work.join("copy.txt"));
    let mut person = Scripted::new([], RunDecision::approve());
    let turned = turn_making(&work, &calls, &mut person, Settings::none());
    assert_eq!(turned.asked.len(), 2);
    for call in [0, 1] {
        let told = turned.result_of(call);
        assert!(
            told.contains("It exited 0.") && told.contains("6 bytes"),
            "call {call}: {told}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(work.join("copy.txt")).expect("the control ran tee"),
        "",
        "the reversed line did not start `tee` after the first line wrote the file"
    );
    assert_eq!(turned.endorsements(), (2, 2));
    assert_eq!(turned.labels(), [untrusted_private(), untrusted_private()]);
}

/// RUN-2 through a turn: the same line run in another directory is another plan. The line
/// `sed -n p fixture.txt | tr abcdefg ABCDEFG` has no redirection, so no path in the plan is built from the
/// directory, and the two plans are asserted to have the same stages, arguments, resolved programs
/// and routes. What differs is `Plan::directory`, which is what the canonical forms are then
/// asserted to differ by. `sed` is used because `cat` of a workspace file is a read the policy
/// answers without asking, and the first line has to be asked about.
///
/// The control is a yes to both, which runs both. `fixture.txt` holds 4 bytes in the workspace
/// root and 8 in `sub`, so the sizes of the two quarantined results show that each line ran in the
/// directory its plan names and that the refusal of the second is the person's. It rejects an
/// approval keyed to the line and its stages and not to where they run, and a run that starts the
/// stages in another directory than the one approved.
#[test]
fn a_yes_to_a_line_is_not_a_yes_to_the_same_line_in_another_directory() {
    let scratch = Scratch::new("run-approval-directory");
    let work = scratch.path.join("work");
    std::fs::create_dir_all(work.join("sub")).expect("work");
    std::fs::write(work.join("fixture.txt"), "abc\n").expect("fixture");
    std::fs::write(work.join("sub/fixture.txt"), "abcdefg\n").expect("fixture");
    let line = "sed -n p fixture.txt | tr abcdefg ABCDEFG";
    let calls = [
        run_of(line),
        serde_json::json!({ "command": line, "directory": "sub" }),
    ];

    let mut person = Scripted::new([RunDecision::approve()], RunDecision::reject());
    let turned = turn_making(&work, &calls, &mut person, Settings::none());
    let [first, next] = turned.asked.as_slice() else {
        panic!("{} questions, not two", turned.asked.len());
    };
    assert_eq!(the_stages(first), the_stages(next));
    let resolved = |request: &RunRequest| -> Vec<std::path::PathBuf> {
        request
            .plan
            .steps()
            .iter()
            .map(|step| step.resolved.clone())
            .collect()
    };
    assert_eq!(resolved(first), resolved(next));
    let routes = |request: &RunRequest| -> Vec<Vec<_>> {
        request
            .plan
            .steps()
            .iter()
            .map(|step| step.routes.clone())
            .collect()
    };
    assert_eq!(routes(first), routes(next));
    assert!(first.plan.writes.is_empty() && next.plan.writes.is_empty());
    assert_ne!(
        first.plan.directory, next.plan.directory,
        "the second call did not run in another directory"
    );
    assert_ne!(
        first.plan.canonical(),
        next.plan.canonical(),
        "the plans differ only in their directory and have one canonical form, so an approval \
         does not say where the line runs"
    );
    assert!(
        turned
            .result_of(1)
            .contains("refused: the user did not approve running this"),
        "the line in another directory was not refused: {}",
        turned.result_of(1)
    );
    assert_eq!(turned.endorsements(), (1, 1));
    assert_eq!(turned.labels(), [untrusted_private()]);

    // The control: a yes to both runs both.
    let mut person = Scripted::new([], RunDecision::approve());
    let turned = turn_making(&work, &calls, &mut person, Settings::none());
    assert_eq!(turned.asked.len(), 2);
    // Each result is a reference to what the line printed, whose size is the fixture's: the line
    // read the `fixture.txt` of the directory it was approved for.
    for (call, bytes, other) in [
        (0, "1 lines, 4 bytes", "8 bytes"),
        (1, "1 lines, 8 bytes", "4 bytes"),
    ] {
        let told = turned.result_of(call);
        assert!(told.contains("It exited 0."), "call {call}: {told}");
        assert!(
            told.contains(bytes) && !told.contains(other),
            "call {call} did not read the fixture of its own directory, so the line did not run \
             where its plan says: {told}"
        );
    }
    assert_eq!(turned.endorsements(), (2, 2));
    assert_eq!(turned.labels(), [untrusted_private(), untrusted_private()]);
}

/// Held shared by every turn and exclusively while a script is written. A program another test's
/// turn starts while a script's write handle is open can inherit the handle, and executing the
/// script then fails with "text file busy" on Linux, so no turn starts a program during a write.
static SCRIPT_WRITES: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// An executable that a link leads to, written as `body`.
fn a_script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let _writing = SCRIPT_WRITES
        .write()
        .unwrap_or_else(|held| held.into_inner());
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).expect("script");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
}

/// Whether a script written in `dir` can be started. A directory on a `noexec` mount accepts mode
/// 0755 and refuses to start the file with a permission error, which a turn would report as a
/// failed line and not as a fixture that cannot run. Only that error means the directory cannot
/// run a script. Any other failure to start the probe, a probe that exits unsuccessfully and a
/// probe that does not exit within the deadline each fail the test with their cause, so a fixture
/// problem is not reported as a skip. The probe is ended and collected before the test fails.
///
/// The deadline is not a measure of anything this check is about: it only has to be longer than a
/// machine ever takes to run `exit 0`. A freshly written script's first start can cost several
/// seconds of wall time with no CPU time on a loaded host, apparently in the kernel or the
/// filesystem rather than in the script, and a second start of the same file is close to instant.
/// On one loaded host, three such first starts took 15.9s, 12.1s and 25.9s, each past a 10 second
/// deadline, so the deadline here is 60 seconds: generous enough that reaching it means the probe
/// is stuck rather than slow.
fn cannot_start_a_script_in(dir: &Path) -> bool {
    let probe = dir.join("probe-exec");
    a_script(&probe, "exit 0");
    #[expect(
        clippy::disallowed_methods,
        reason = "the probe starts the fixture itself, as the turn's run will, and is not a program bravebot starts"
    )]
    let spawned = {
        // The guard is held to start the program and released before the wait, so a probe that
        // does not end cannot keep another test from writing its script.
        let _starting = SCRIPT_WRITES
            .read()
            .unwrap_or_else(|held| held.into_inner());
        std::process::Command::new(&probe).spawn()
    };
    let verdict: Result<bool, String> = match spawned {
        Ok(mut child) => {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            loop {
                match child.try_wait() {
                    Ok(Some(status)) if status.success() => break Ok(false),
                    Ok(Some(status)) => {
                        break Err(format!(
                            "the probe script in {} started and exited with {status}",
                            dir.display()
                        ));
                    }
                    Ok(None) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Ok(None) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err(format!(
                            "the probe script in {} did not exit within 60s",
                            dir.display()
                        ));
                    }

                    Err(error) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err(format!(
                            "the exit of the probe script in {} was not read: {error}",
                            dir.display()
                        ));
                    }
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!(
                "cannot start a script written in {}: {error}",
                dir.display()
            );
            Ok(true)
        }
        Err(error) => Err(format!(
            "the probe script in {} could not be started for a reason other than a permission error: {error}",
            dir.display()
        )),
    };
    let _ = std::fs::remove_file(&probe);
    verdict.unwrap_or_else(|problem| panic!("{problem}"))
}

/// A test that cannot run on this machine says so. On a CI machine it fails instead, since a skip
/// there reports green for a check that never ran.
fn skipped(why: &str) {
    assert!(
        std::env::var_os("CI").is_none(),
        "a CI machine must run this check, and cannot: {why}"
    );
    eprintln!("skipped: {why}");
}

/// RUN-2 through a turn: the same words resolving to another executable are another plan. The line
/// `./tool` is approved while `tool` leads to one script, the link is then repointed by a line the
/// person also approved, and the next `./tool` is put to the person again and, refused, starts
/// the other script. The two plans have the same program word, arguments and directory and differ
/// only in the file the program resolved to.
///
/// The control is the first script, which ran under the first yes, and the third line's own plan,
/// which is shown the second file. It rejects an approval keyed to the words of the line.
#[test]
fn a_yes_to_a_line_is_not_a_yes_to_the_same_words_resolving_to_another_file() {
    let scratch = Scratch::new("run-approval-resolved");
    let work = scratch.path.join("work");
    std::fs::create_dir_all(&work).expect("work");
    if cannot_start_a_script_in(&work) {
        skipped(&format!(
            "{} does not allow a script written there to start (a noexec mount)",
            work.display()
        ));
        return;
    }
    a_script(&work.join("first.sh"), "echo one > ran-first");
    a_script(&work.join("second.sh"), "echo two > ran-second");
    std::os::unix::fs::symlink("first.sh", work.join("tool")).expect("link");

    let mut person = Scripted::new(
        [RunDecision::approve(), RunDecision::approve()],
        RunDecision::reject(),
    );
    let turned = turn_making(
        &work,
        &[
            run_of("./tool"),
            run_of("ln -sf second.sh tool"),
            run_of("./tool"),
        ],
        &mut person,
        Settings::none(),
    );

    let [before, _, after] = turned.asked.as_slice() else {
        panic!("{} questions, not three", turned.asked.len());
    };
    let (before_step, after_step) = (before.plan.steps()[0], after.plan.steps()[0]);
    assert_eq!(before_step.program, after_step.program);
    assert_eq!(before_step.args, after_step.args);
    assert_eq!(before.plan.directory, after.plan.directory);
    assert_ne!(
        before_step.resolved, after_step.resolved,
        "the link was not repointed, so the plans are not told apart by the file they resolve to"
    );
    assert_ne!(before.plan.canonical(), after.plan.canonical());
    assert!(
        work.join("ran-first").exists(),
        "the approved line did not run"
    );
    assert!(
        !work.join("ran-second").exists(),
        "the second script ran under a yes given for the first"
    );
    assert!(
        turned
            .result_of(2)
            .contains("refused: the user did not approve running this"),
        "{}",
        turned.result_of(2)
    );
    assert_eq!(turned.endorsements(), (2, 2));

    // The control: the link now leads to the second script, and a yes to `./tool` runs it, so the
    // absence of `ran-second` above is the refusal's and not a script that cannot run.
    let _ = std::fs::remove_file(work.join("ran-first"));
    let mut person = Scripted::new([], RunDecision::approve());
    let turned = turn_making(&work, &[run_of("./tool")], &mut person, Settings::none());
    assert_eq!(turned.asked.len(), 1);
    assert!(turned.result_of(0).contains("It exited 0."));
    assert_eq!(
        std::fs::read_to_string(work.join("ran-second")).expect("the approved line ran"),
        "two\n",
        "the second script did not run when it was approved, so its absence above proves nothing"
    );
    assert!(
        !work.join("ran-first").exists(),
        "the repointed link started the first script"
    );
}

/// RUN-2, PATH-003 through a turn: the same words resolving to a file whose name is not UTF-8 and
/// to the file named with its replacement-character rendering are two plans. `./tool` leads to
/// `tool-\xff` for one turn and to `tool-\u{FFFD}` for the next. The resolver keeps each name's
/// bytes, and the plans differ, which a lossy rendering of the resolved path would not.
///
/// Linux only: the file system of macOS cannot hold the first name. A Linux directory that refuses
/// the name too (a strict casefold directory answers `EINVAL`, and some file systems `EILSEQ`) skips
/// the test with a line saying so. Any other failure to create the name fails the test.
#[cfg(target_os = "linux")]
#[test]
fn executables_named_alike_under_a_lossy_rendering_resolve_to_different_plans() {
    use std::os::unix::ffi::OsStrExt;

    // `EILSEQ`: the name has an illegal byte sequence. `std` gives it no `ErrorKind`.
    let eilseq = rustix::io::Errno::ILSEQ.raw_os_error();

    let scratch = Scratch::new("run-approval-not-text");
    let work = scratch.path.join("work");
    std::fs::create_dir_all(&work).expect("work");
    let invalid = std::ffi::OsStr::from_bytes(b"tool-\xff");
    let lookalike = std::ffi::OsStr::new("tool-\u{FFFD}");
    assert_ne!(invalid, lookalike);
    assert_eq!(invalid.to_string_lossy(), lookalike.to_string_lossy());
    // The probe is made in `work`, the directory the test uses, since whether it accepts the name
    // is a property of that directory's file system and not of the operating system.
    match std::fs::write(work.join(invalid), "") {
        Ok(()) => std::fs::remove_file(work.join(invalid)).expect("the probe is removed"),
        Err(error)
            if error.kind() == std::io::ErrorKind::InvalidInput
                || error.kind() == std::io::ErrorKind::InvalidFilename
                || error.raw_os_error() == Some(eilseq) =>
        {
            eprintln!(
                "skipped: {} does not accept a name that is not UTF-8: {error}",
                work.display()
            );
            return;
        }
        Err(error) => {
            panic!("the name could not be created for a reason other than its bytes: {error}")
        }
    }
    a_script(&work.join(invalid), "echo one > ran-invalid");
    if cannot_start_a_script_in(&work) {
        skipped(&format!(
            "{} does not allow a script written there to start (a noexec mount)",
            work.display()
        ));
        return;
    }
    a_script(&work.join(lookalike), "echo two > ran-lookalike");

    let mut plans = Vec::new();
    for (target, ran) in [(invalid, "ran-invalid"), (lookalike, "ran-lookalike")] {
        let _ = std::fs::remove_file(work.join("tool"));
        std::os::unix::fs::symlink(target, work.join("tool")).expect("link");
        let mut person = Scripted::new([], RunDecision::approve());
        let turned = turn_making(&work, &[run_of("./tool")], &mut person, Settings::none());
        let [request] = turned.asked.as_slice() else {
            panic!("{} questions, not one", turned.asked.len());
        };
        let step = request.plan.steps()[0];
        assert_eq!(
            step.resolved.file_name().map(std::ffi::OsStr::as_bytes),
            Some(target.as_bytes()),
            "the resolver did not keep the bytes of the name the link leads to"
        );
        assert!(
            work.join(ran).exists(),
            "the approved line did not start {ran}"
        );
        plans.push(request.plan.canonical());
    }
    assert_ne!(
        plans[0], plans[1],
        "the two names were one plan, so a yes to one is a yes to the other"
    );
}

/// RUN-5 and RUN-4 through a turn: an `allow` rule written in advance stops the question for a
/// pipeline and leaves its output `(U,priv)`, and a line the rule does not cover is asked about.
/// A remembered line (`approve_and_record`) does the same in a later session for the same line
/// only. Neither vouches for a program.
///
/// The control is the line a rule does not cover, which asks, so the silence is the rule's. It
/// rejects an answer that stops the asking and also trusts the output, which would turn a line in
/// a settings file into a way to label what a program printed as the person's.
#[test]
fn an_allow_rule_and_a_remembered_line_stop_the_question_and_leave_the_output_untrusted() {
    let scratch = Scratch::new("run-approval-permission-only");
    let work = scratch.path.join("work");
    let home = scratch.path.join("home");
    for directory in [&work, &home] {
        std::fs::create_dir_all(directory).expect("directory");
    }
    let line = "echo alpha | tr alph ALPH";

    let mut person = Scripted::new([], RunDecision::reject());
    let ruled = Settings {
        permissions: allowing(&["Bash(echo *)", "Bash(tr *)"]),
        ..Settings::none()
    };
    let turned = turn_making(
        &work,
        &[run_of(line), run_of("echo alpha | cat")],
        &mut person,
        ruled,
    );
    assert_eq!(
        turned.asked.len(),
        1,
        "the line the rules cover was asked about, or the one they do not cover was not: {:#?}",
        turned.asked.iter().map(the_stages).collect::<Vec<_>>()
    );
    assert_eq!(the_stages(&turned.asked[0])[1].0, "cat");
    let told = turned.result_of(0);
    assert!(told.contains("It exited 0."));
    assert!(
        told.contains("[ref:")
            && told.contains("(U,priv)). Quarantined")
            && !told.contains("ALPHA"),
        "what the line a rule answered printed was not handed back as a quarantined reference: {told}"
    );
    assert_eq!(
        turned.labels(),
        [untrusted_private()],
        "a line a rule answered was labelled as more than a line nobody vouched for"
    );
    assert!(turned.programs.is_empty());

    let remembering = |session: &str| Settings {
        remembering: Some((home.clone(), session.to_string())),
        ..Settings::none()
    };
    let mut person = Scripted::new([RunDecision::approve_and_record()], RunDecision::reject());
    let first = turn_making(&work, &[run_of(line)], &mut person, remembering("first"));
    assert_eq!(first.asked.len(), 1, "the control was not asked about");
    assert_eq!(first.labels(), [untrusted_private()]);
    let record = bravebot_agent::remembered::Store::new(
        &home,
        Workspace::new(&work).expect("workspace").root(),
    )
    .read();
    assert_eq!(
        record.iter().count(),
        1,
        "the answer was not recorded, so the turn below proves nothing"
    );

    let mut person = Scripted::new([], RunDecision::reject());
    let later = turn_making(
        &work,
        &[run_of(line), run_of("echo alpha | tr alph bmqi")],
        &mut person,
        remembering("second"),
    );
    assert_eq!(
        later.asked.len(),
        1,
        "the remembered line was asked about, or the line that differs from it was not"
    );
    assert_eq!(the_stages(&later.asked[0])[1].1, ["alph", "bmqi"]);
    assert_eq!(
        later.labels(),
        [untrusted_private()],
        "a remembered line was labelled as more than a line nobody vouched for"
    );
    assert!(later.programs.is_empty());
    let told = later.result_of(0);
    assert!(told.contains("It exited 0."));
    assert!(
        told.contains("[ref:")
            && told.contains("(U,priv)). Quarantined")
            && !told.contains("ALPHA"),
        "what the remembered line printed was not handed back as a quarantined reference: {told}"
    );
}

/// RUN-3, RUN-4 and RUN-6 through a turn: an earlier line's output named as `stdin_ref` for
/// the first stage of a pipeline is put to the person with the reference named, no answer to it
/// vouches for a program or records the line, what the pipeline prints is `(U,priv)`, and the
/// planner is sent the reference and never the bytes.
///
/// The bytes are `FIXTURE-BYTES`, which the planner's own calls never spell whole (`printf` is
/// given the halves), so a copy of them in a request is the driver's. They reach the program: the
/// file the last stage writes holds them lowercased by the first stage, which is the control that
/// the reference was fed and that the absence from the planner's requests is not an absence of
/// everything. The second control is the same two stages vouched for and given no reference, which
/// are not asked about and print `(T,priv)`; given the reference they are asked about whatever is
/// vouched for and print `(U,priv)`.
///
/// It rejects a reference fed to a program with nobody asked, an answer of `always` or a record
/// that stands for a line fed a reference, and a label that follows the vouch and not the input.
#[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
#[test]
fn a_reference_fed_to_the_first_stage_asks_offers_no_standing_answer_and_taints_the_output() {
    let scratch = Scratch::new("run-approval-stdin-ref");
    let work = scratch.path.join("work");
    let home = scratch.path.join("home");
    for directory in [&work, &home] {
        std::fs::create_dir_all(directory).expect("directory");
    }
    let feed = run_of("printf '%s%s\\n' FIXTURE- BYTES");
    let fed = serde_json::json!({
        "command": "tr FIXTUREBYS fixturebys | cat > fed.txt",
        "stdin_ref": "ref:1",
    });

    for pressed in [
        RunDecision::approve(),
        RunDecision::approve_always(),
        RunDecision::approve_and_record(),
    ] {
        let _ = std::fs::remove_file(work.join("fed.txt"));
        let mut person = Scripted::new(
            [RunDecision::approve(), pressed.clone()],
            RunDecision::reject(),
        );
        let settings = Settings {
            remembering: Some((home.clone(), "session".to_string())),
            ..Settings::none()
        };
        let turned = turn_making(&work, &[feed.clone(), fed.clone()], &mut person, settings);

        let [_, request] = turned.asked.as_slice() else {
            panic!("{} questions, not two", turned.asked.len());
        };
        assert_eq!(request.stdin.as_deref(), Some("ref:1"));
        assert_eq!(
            request.plan.stdin,
            Some(Label::untrusted_private()),
            "{pressed:?}: the plan did not carry the label of what it is fed"
        );
        assert!(request.feeds_a_reference() && request.releases_private());
        assert!(
            !request.can_be_remembered(),
            "{pressed:?}: a standing answer was offered for a line fed a reference"
        );
        assert_eq!(
            std::fs::read_to_string(work.join("fed.txt")).expect("the line ran"),
            "fixture-bytes\n",
            "{pressed:?}: the reference was not fed to the first stage"
        );
        assert_eq!(
            turned.labels(),
            [untrusted_private(), untrusted_private()],
            "{pressed:?}"
        );
        assert!(
            turned.programs.is_empty(),
            "{pressed:?}: answering a fed line vouched for a program"
        );
        assert!(
            bravebot_agent::remembered::Store::new(
                &home,
                Workspace::new(&work).expect("workspace").root()
            )
            .read()
            .is_empty(),
            "{pressed:?}: answering a fed line recorded it"
        );
        for body in &turned.bodies {
            assert!(
                !body.contains("FIXTURE-BYTES") && !body.to_lowercase().contains("fixture-bytes"),
                "{pressed:?}: the bytes reached the planner"
            );
        }
        assert!(
            turned.result_of(0).contains("ref:1"),
            "{pressed:?}: the planner was not given the reference the feed names: {}",
            turned.result_of(0)
        );
        assert!(turned.result_of(1).contains("It exited 0."));

        // The same feed with no redirection, so nothing but the reference bars a standing answer,
        // and the output is the call's own result.
        let plain = serde_json::json!({ "command": "tr FIXTUREBYS fixturebys | cat", "stdin_ref": "ref:1" });
        let mut person = Scripted::new(
            [RunDecision::approve(), pressed.clone()],
            RunDecision::reject(),
        );
        let settings = Settings {
            remembering: Some((home.clone(), "session".to_string())),
            ..Settings::none()
        };
        let turned = turn_making(&work, &[feed.clone(), plain], &mut person, settings);
        let [_, request] = turned.asked.as_slice() else {
            panic!("{} questions, not two", turned.asked.len());
        };
        assert!(request.plan.writes.is_empty() && request.feeds_a_reference());
        assert!(
            !request.can_be_remembered() && !request.may_record(),
            "{pressed:?}: a standing answer was offered for a line fed a reference, with no \
             redirection"
        );
        assert!(
            turned.programs.is_empty(),
            "{pressed:?}: answering a fed line with no redirection vouched for a program"
        );
        assert!(
            bravebot_agent::remembered::Store::new(
                &home,
                Workspace::new(&work).expect("workspace").root()
            )
            .read()
            .is_empty(),
            "{pressed:?}: answering a fed line with no redirection recorded it"
        );
        assert_eq!(
            turned.labels(),
            [untrusted_private(), untrusted_private()],
            "{pressed:?}"
        );
        let told = turned.result_of(1);
        assert!(told.contains("It exited 0."), "{pressed:?}: {told}");
        assert!(
            told.contains("[ref:") && told.contains("(U,priv)). Quarantined"),
            "{pressed:?}: what the fed line printed was not handed back as a quarantined \
             reference: {told}"
        );
        assert!(
            !told.contains("FIXTURE-BYTES") && !told.to_lowercase().contains("fixture-bytes"),
            "{pressed:?}: what the fed line printed reached the planner: {told}"
        );
    }

    // The refusal control: the producer is approved and the call fed the reference is refused,
    // so the person's no is what stops it. The planner is told it was refused, nothing is written
    // to the fresh output path, and the answer vouches for nothing.
    let refused = serde_json::json!({
        "command": "tr FIXTUREBYS fixturebys | cat > refused.txt",
        "stdin_ref": "ref:1",
    });
    let mut person = Scripted::new(
        [RunDecision::approve(), RunDecision::reject()],
        RunDecision::reject(),
    );
    let turned = turn_making(
        &work,
        &[feed.clone(), refused],
        &mut person,
        Settings::none(),
    );
    let [_, request] = turned.asked.as_slice() else {
        panic!("{} questions, not two", turned.asked.len());
    };
    assert!(request.feeds_a_reference());
    assert!(
        turned
            .result_of(1)
            .contains("refused: the user did not approve running this"),
        "the fed call the person refused was not reported to the planner as refused: {}",
        turned.result_of(1)
    );
    assert!(
        !work.join("refused.txt").exists(),
        "the fed call the person refused wrote its output file"
    );
    assert!(turned.programs.is_empty());

    // The vouched control: not asked without a reference, asked with one, and the label follows
    // the input.
    let vouched = || {
        Settings::vouching(vec![
            vouched_in("tr", &["FIXTUREBYS", "fixturebys"], &work),
            vouched_in("cat", &[], &work),
        ])
    };
    let mut person = Scripted::new(
        [RunDecision::approve(), RunDecision::approve()],
        RunDecision::reject(),
    );
    let turned = turn_making(
        &work,
        &[
            feed,
            run_of("tr FIXTUREBYS fixturebys | cat"),
            serde_json::json!({ "command": "tr FIXTUREBYS fixturebys | cat", "stdin_ref": "ref:1" }),
        ],
        &mut person,
        vouched(),
    );
    assert_eq!(
        turned.asked.len(),
        2,
        "the vouched line was asked about without a reference, or not with one"
    );
    assert!(turned.asked[1].feeds_a_reference());
    assert_eq!(
        turned.labels(),
        [untrusted_private(), trusted_private(), untrusted_private()],
        "a vouched line's label did not follow what it was fed"
    );
    // What the planner is told of the fed call: a quarantined reference to the 14 bytes
    // (`fixture-bytes` and a newline) and not the text, whatever the vouching says.
    let told = turned.result_of(2);
    assert!(told.contains("It exited 0."), "{told}");
    assert!(
        told.contains("[ref:") && told.contains("1 lines, 14 bytes, (U,priv)). Quarantined"),
        "what the vouched line fed a reference printed was not handed back as a quarantined \
         (U,priv) reference of 14 bytes: {told}"
    );
    assert!(
        !told.contains("FIXTURE-BYTES") && !told.to_lowercase().contains("fixture-bytes"),
        "what the vouched line fed a reference printed reached the planner: {told}"
    );
}
