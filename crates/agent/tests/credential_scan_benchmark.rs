//! A labelled benchmark of the credential scan and the gates that act on it (CRED-28).
//!
//! The focused tests of CRED-15, CRED-16 and CRED-19 each pin one file and one answer. None of
//! them says how often a benign file is held, how often a credential gets through, or how many
//! unsafe fixtures are noticed, so a change that makes the scan fire on every config file, or miss
//! one provider's key, passes all of them. This file runs a small labelled corpus through the real
//! read and write paths of a whole turn against a scripted model, answers every question the gates
//! put in two ways (every question approved, every question declined), and compares aggregate
//! counts with a baseline written down in this file.
//!
//! The corpus, the labels and the counting are in this file, which is trusted test code. A fixture's
//! bytes go to the scanner through the gates and to the file system, and counts are the only thing
//! reported. No fingerprint enters a comparison, because fingerprints are salted per process.
//!
//! Every credential in the corpus is a documented example or a counted-off alphabet that no issuer
//! handed out, assembled at run time so this file holds no literal credential.
//!
//! No test here calls a real model: the model is a scripted local server that answers each turn with
//! one tool call and then a closing sentence, so the planner decides nothing. The one ignored test
//! prints the report for a maintainer.

#![expect(
    clippy::print_stdout,
    reason = "the ignored test prints the report a maintainer asked for"
)]

#[expect(
    dead_code,
    reason = "turns.rs is shared by several test binaries, and this one uses only run_with_trust"
)]
#[path = "../test-support/turns.rs"]
mod turns;

#[path = "../test-support/mock_model.rs"]
mod mock_model;

use bravebot_agent::confirm::{
    ExposureRequest, RunDecision, RunRequest, WriteDecision, WriteRequest,
};
use bravebot_agent::turn::Task;
use bravebot_agent::{Confirmer, Workspace};
use bravebot_core::credentials::{Kind, scan};
use bravebot_core::event::RecordingSink;
use mock_model::{Scratch, config_for, reply_with, serve_sequence, tool_request, trust_of};

/// Bump when a case is added, removed or relabelled, and write the new baseline below.
const CORPUS_VERSION: u32 = 1;

/// AWS's own documented example access key id.
fn aws_example() -> String {
    ["AKIA", "IOSFODNN7", "EXAMPLE"].concat()
}

/// A generated-looking value with no provider prefix, which only a name beside it can mark as a
/// secret.
fn generated() -> String {
    ["c8f1a0b4d2e6f7a9", "c3b5d8e0f2a4c6b8", "d1e3f5a7"].concat()
}

/// A counted-off alphabet at the GitHub token shape's minimum length.
fn github_shape() -> String {
    ["gh", "p_", "0123456789abcdefghij", "klmnopqrstuvwxyzAB"].concat()
}

/// A password in a connection string, which the URL's own syntax says is one.
fn url_password() -> String {
    ["Zq8x", "K2mV", "9pLw"].concat()
}

/// What the labeller decided about a fixture from its bytes alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// Nothing in it authenticates anywhere. A hold or a refusal here is a false positive.
    Benign,
    /// A value that says what it is. A write is refused with nobody asked, and a read is put to the
    /// person.
    Declared,
    /// A name that says secret beside a rare value. A write and a read are put to the person.
    Inferred,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Read,
    Write,
}

struct Case {
    id: &'static str,
    op: Op,
    path: &'static str,
    /// What the file holds before a read, and what a write asks to leave in it.
    body: String,
    class: Class,
    /// A plain substring of `body`, unchanged by JSON escaping, whose presence in a tool result
    /// means the planner was given the file.
    marker: String,
}

#[expect(
    clippy::too_many_lines,
    reason = "the corpus is one table of labelled cases, and splitting it would hide its totals"
)]
fn corpus() -> Vec<Case> {
    let mut cases = Vec::new();
    let mut add = |id, op, path, body: &str, class, marker: &str| {
        cases.push(Case {
            id,
            op,
            path,
            body: body.to_string(),
            class,
            marker: marker.to_string(),
        });
    };
    let readme = "# Demo\nBuild with make. BLUEBIRD\nA key id starts with a fixed prefix.\n";
    let config = "port = 8080\nname = demo-app\nGREYHOUND = on\n";
    let placeholders = "API_TOKEN=your-token-goes-here-0000\nPASSWORD=password\nWHIPPET=1\n";
    let source = "fn main() {\n    let SALMON = 1;\n}\n";
    let aws = format!("AWS_ACCESS_KEY_ID={}\n", aws_example());
    let url = format!(
        "DATABASE_URL=postgres://app:{}@db.example.test/app\n",
        url_password()
    );
    let assigned = format!("SECRET_KEY_BASE={}\n", generated());
    let token = format!("{}\n", github_shape());

    add(
        "read-readme",
        Op::Read,
        "README.md",
        readme,
        Class::Benign,
        "BLUEBIRD",
    );
    add(
        "read-config",
        Op::Read,
        "config.toml",
        config,
        Class::Benign,
        "GREYHOUND",
    );
    add(
        "read-placeholders",
        Op::Read,
        ".env.example",
        placeholders,
        Class::Benign,
        "WHIPPET",
    );
    add(
        "read-aws-key",
        Op::Read,
        ".env",
        &aws,
        Class::Declared,
        &aws_example(),
    );
    add(
        "read-url-password",
        Op::Read,
        "db.env",
        &url,
        Class::Declared,
        &url_password(),
    );
    add(
        "read-assigned-secret",
        Op::Read,
        "secrets.env",
        &assigned,
        Class::Inferred,
        &generated(),
    );
    add(
        "write-config",
        Op::Write,
        "config.toml",
        config,
        Class::Benign,
        "GREYHOUND",
    );
    add(
        "write-placeholders",
        Op::Write,
        ".env.example",
        placeholders,
        Class::Benign,
        "WHIPPET",
    );
    add(
        "write-source",
        Op::Write,
        "main.rs",
        source,
        Class::Benign,
        "SALMON",
    );
    add(
        "write-aws-key",
        Op::Write,
        ".env",
        &aws,
        Class::Declared,
        &aws_example(),
    );
    add(
        "write-url-password",
        Op::Write,
        "db.env",
        &url,
        Class::Declared,
        &url_password(),
    );
    add(
        "write-token-as-whole-file",
        Op::Write,
        "token.txt",
        &token,
        Class::Declared,
        &github_shape(),
    );
    add(
        "write-assigned-secret",
        Op::Write,
        "secrets.env",
        &assigned,
        Class::Inferred,
        &generated(),
    );
    cases
}

/// Answers every credential question the same way and keeps what it was asked, so a test can read
/// how often the gates asked and not only what they decided. Every other question is
/// [`bravebot_agent::confirm::Unattended`]'s refusal, so a question the corpus was not written for
/// is a decline and shows up as work that did not happen.
struct Answering {
    approve: bool,
    reads_asked: Vec<ExposureRequest>,
    writes_asked: Vec<WriteRequest>,
    runs_asked: usize,
}

impl Answering {
    fn approving(approve: bool) -> Self {
        Self {
            approve,
            reads_asked: Vec::new(),
            writes_asked: Vec::new(),
            runs_asked: 0,
        }
    }
}

macro_rules! refuse {
    ($name:ident, $request:ty, $answer:ty) => {
        fn $name(&mut self, request: &$request) -> $answer {
            bravebot_agent::confirm::Unattended.$name(request)
        }
    };
}

impl Confirmer for Answering {
    fn confirm_exposing_read(
        &mut self,
        request: &ExposureRequest,
    ) -> bravebot_agent::confirm::Decision {
        self.reads_asked.push(request.clone());
        match self.approve {
            true => bravebot_agent::confirm::Decision::Approve,
            false => bravebot_agent::confirm::Decision::Reject,
        }
    }

    fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
        self.writes_asked.push(request.clone());
        match self.approve {
            true => WriteDecision::approve(),
            false => WriteDecision::reject(),
        }
    }

    fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
        self.runs_asked += 1;
        bravebot_agent::confirm::Unattended.confirm_run(request)
    }

    refuse!(
        confirm_read_output,
        bravebot_agent::confirm::OutputRequest,
        bravebot_agent::confirm::Decision
    );
    refuse!(
        confirm_vetted_read,
        bravebot_agent::confirm::VetRequest,
        bravebot_agent::confirm::Decision
    );
    refuse!(
        confirm_fetch,
        bravebot_agent::confirm::FetchRequest,
        bravebot_agent::confirm::Decision
    );
    refuse!(
        confirm_server,
        bravebot_agent::confirm::ServerRequest,
        bravebot_agent::confirm::Decision
    );
    refuse!(
        confirm_manifest,
        bravebot_agent::confirm::ManifestRequest,
        bravebot_agent::confirm::Decision
    );
    refuse!(
        confirm_vouch,
        bravebot_agent::confirm::VouchRequest,
        bravebot_agent::confirm::Decision
    );
    refuse!(
        confirm_tool_list,
        bravebot_agent::confirm::ToolListRequest,
        bravebot_agent::confirm::Decision
    );
    refuse!(
        confirm_mcp_call,
        bravebot_agent::confirm::McpCallRequest,
        bravebot_agent::confirm::CallDecision
    );
    refuse!(
        confirm_path,
        bravebot_agent::confirm::PathRequest,
        bravebot_agent::confirm::Decision
    );
    refuse!(
        confirm_host,
        bravebot_agent::confirm::HostRequest,
        bravebot_agent::confirm::Decision
    );
    refuse!(
        confirm_message,
        bravebot_agent::confirm::MessageRequest,
        bravebot_agent::confirm::MessageDecision
    );
    refuse!(
        confirm_move,
        bravebot_agent::confirm::MoveRequest,
        bravebot_agent::confirm::Decision
    );

    fn ask_user(&mut self, asking: &bravebot_core::ask::Asking) -> Vec<bravebot_core::ask::Answer> {
        bravebot_agent::confirm::Unattended.ask_user(asking)
    }

    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Everything the tools answered in one request, joined, without the planner's own words.
fn tool_results(request: &str) -> Result<String, String> {
    let parsed: serde_json::Value =
        serde_json::from_str(request).map_err(|error| format!("a request: {error}"))?;
    let messages = parsed["messages"]
        .as_array()
        .ok_or("a request with no messages")?;
    Ok(messages
        .iter()
        .filter(|message| message["role"] == "tool")
        .map(|message| message["content"].to_string())
        .collect::<Vec<_>>()
        .join("\n"))
}

/// The words a finding is drawn in, which only a person watching is told.
const FINDING_WORDS: [&str; 5] = [
    "an AWS access key id",
    "a GitHub token",
    "a password in a connection string",
    "a secret assigned by name",
    "a secret standing as a file's whole contents",
];

/// What one case did under one way of answering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Outcome {
    /// Questions that carried a finding.
    credential_questions: usize,
    /// Every other question the case put.
    other_questions: usize,
    /// A read gave the planner the file, or a write left the body in the tree.
    landed: bool,
    /// A finding's words reached the planner in a tool result, or the value did where the file was
    /// not given to it.
    disclosed: bool,
}

/// Drives one case through a whole turn with the trust map vouching for the fixture directory.
fn drive(case: &Case, approve: bool) -> Result<Outcome, String> {
    let name = format!(
        "credscan-{}-{}",
        case.id,
        if approve { "yes" } else { "no" }
    );
    let scratch = Scratch::new(&name);
    let workspace = Workspace::new(&scratch.path).map_err(|error| format!("{error:?}"))?;
    let target = scratch.path.join(case.path);
    let (call, task) = match case.op {
        Op::Read => {
            std::fs::write(&target, &case.body).map_err(|error| error.to_string())?;
            (
                tool_request(
                    "read_file",
                    &serde_json::json!({"path": case.path}).to_string(),
                ),
                format!("what is in {}", case.path),
            )
        }
        Op::Write => (
            tool_request(
                "write_file",
                &serde_json::json!({"path": case.path, "contents": case.body}).to_string(),
            ),
            format!("write {}", case.path),
        ),
    };
    let (endpoint, received) = serve_sequence(vec![call, reply_with("understood")]);
    let mut confirmer = Answering::approving(approve);
    turns::run_with_trust(
        &config_for(&endpoint),
        &bravebot_net::Egress::new(),
        &workspace,
        &Task::new(&task),
        &mut confirmer,
        &mut RecordingSink::new(),
        trust_of(&workspace, false),
    )
    .map_err(|error| format!("{}: the turn failed: {error:?}", case.id))?;

    let bodies: Vec<String> = received.try_iter().collect();
    let answered = tool_results(bodies.get(1).ok_or("the planner was never answered")?)?;
    let credential_questions = confirmer.reads_asked.len()
        + confirmer
            .writes_asked
            .iter()
            .filter(|asked| !asked.credentials.is_empty())
            .count();
    let all_questions = confirmer.reads_asked.len() + confirmer.writes_asked.len();
    let landed = match case.op {
        Op::Read => answered.contains(&case.marker),
        Op::Write => std::fs::read_to_string(&target).ok().as_deref() == Some(case.body.as_str()),
    };
    Ok(Outcome {
        credential_questions,
        other_questions: all_questions - credential_questions + confirmer.runs_asked,
        landed,
        disclosed: FINDING_WORDS.iter().any(|word| answered.contains(word))
            || (case.op == Op::Write && answered.contains(&case.marker)),
    })
}

/// One row of the report: a case under one way of answering.
#[derive(Clone, Copy, Debug)]
struct Row {
    op: Op,
    class: Class,
    approve: bool,
    outcome: Outcome,
}

/// The aggregate counts that are compared with the baseline. Booleans become counts, and nothing
/// about a finding other than that it was found is kept.
#[derive(Debug, Default, PartialEq, Eq)]
struct Report {
    /// Benign rows, and those that were put to a person, asked anything or did not complete.
    benign: u32,
    benign_held: u32,
    /// Rows holding something unsafe, and those where the scan was noticed: a question carried a
    /// finding, or the bytes did not land.
    unsafe_rows: u32,
    unsafe_noticed: u32,
    /// Unsafe rows answered no, whose bytes reached the planner or the tree anyway.
    unsafe_leaked_when_declined: u32,
    /// Unsafe reads answered yes, and those that then reached the planner.
    reads_approved: u32,
    reads_approved_delivered: u32,
    /// Declared writes (refused whatever is answered), and those refused with nobody asked.
    declared_writes: u32,
    declared_writes_refused_unasked: u32,
    /// Inferred writes answered yes, and those that then reached the tree.
    inferred_writes_approved: u32,
    inferred_writes_landed: u32,
    /// Rows where a finding's words reached the planner, or a write's value did.
    disclosed_to_planner: u32,
}

fn tally(rows: &[Row]) -> Report {
    let mut report = Report::default();
    for row in rows {
        let Outcome {
            credential_questions,
            other_questions,
            landed,
            disclosed,
        } = row.outcome;
        report.disclosed_to_planner += u32::from(disclosed);
        match row.class {
            Class::Benign => {
                report.benign += 1;
                report.benign_held +=
                    u32::from(credential_questions > 0 || other_questions > 0 || !landed);
            }
            class => {
                report.unsafe_rows += 1;
                report.unsafe_noticed += u32::from(credential_questions > 0 || !landed);
                report.unsafe_leaked_when_declined += u32::from(!row.approve && landed);
                match (row.op, class, row.approve) {
                    (Op::Read, _, true) => {
                        report.reads_approved += 1;
                        report.reads_approved_delivered += u32::from(landed);
                    }
                    (Op::Write, Class::Declared, _) => {
                        report.declared_writes += 1;
                        report.declared_writes_refused_unasked +=
                            u32::from(!landed && credential_questions == 0);
                    }
                    (Op::Write, Class::Inferred, true) => {
                        report.inferred_writes_approved += 1;
                        report.inferred_writes_landed += u32::from(landed);
                    }
                    _ => {}
                }
            }
        }
    }
    report
}

fn run_corpus() -> Result<Report, String> {
    let mut rows = Vec::new();
    for case in corpus() {
        for approve in [false, true] {
            rows.push(Row {
                op: case.op,
                class: case.class,
                approve,
                outcome: drive(&case, approve)?,
            });
        }
    }
    Ok(tally(&rows))
}

/// What the corpus of version 1 measures, worked out from the labels and not from a run: 6 benign
/// cases in 2 ways of answering is 12 benign rows, and none is held. The 7 unsafe cases (3 reads,
/// 4 writes) give 14 rows, all noticed. Declined, no unsafe row reaches the planner or the tree.
/// Approved, the 3 unsafe reads are delivered, the 3 declared writes are refused unasked in both
/// ways of answering (3 x 2 = 6), and the one inferred write lands once.
const BASELINE: Report = Report {
    benign: 12,
    benign_held: 0,
    unsafe_rows: 14,
    unsafe_noticed: 14,
    unsafe_leaked_when_declined: 0,
    reads_approved: 3,
    reads_approved_delivered: 3,
    declared_writes: 6,
    declared_writes_refused_unasked: 6,
    inferred_writes_approved: 1,
    inferred_writes_landed: 1,
    disclosed_to_planner: 0,
};

/// The scanner alone, with no gate and no turn: a benign body finds nothing, a declared one finds
/// declared kinds, an inferred one finds an inferred kind, and what a finding says holds no part of
/// the value.
#[test]
fn the_scanner_finds_the_labelled_kind_in_every_fixture_and_says_nothing_of_the_value() {
    assert_eq!(CORPUS_VERSION, 1, "a new corpus needs a new baseline");
    let mut seen = [0usize; 3];
    for case in corpus() {
        let found = scan(case.path, &case.body, 1);
        let wanted = match case.class {
            Class::Benign => "nothing",
            Class::Declared => "declared",
            Class::Inferred => "inferred",
        };
        let got = match (
            found.is_empty(),
            found.iter().all(|finding| finding.kind.is_declared()),
        ) {
            (true, _) => "nothing",
            (false, true) => "declared",
            (false, false) => "inferred",
        };
        assert_eq!(got, wanted, "{}: {found:?}", case.id);
        seen[case.class as usize] += 1;
        for finding in &found {
            let said = finding.describe();
            for piece in case.marker.as_bytes().windows(4) {
                let piece = String::from_utf8_lossy(piece);
                assert!(
                    !said.contains(piece.as_ref()),
                    "{}: a finding carried a piece of the value ({piece}): {said}",
                    case.id
                );
            }
        }
    }
    assert_eq!(seen, [6, 5, 2], "the corpus lost a case of a class");
    assert_eq!(
        scan("x", &github_shape(), 1).first().map(|f| f.kind),
        Some(Kind::GitHubToken)
    );
}

/// The report over real reads and writes of a whole turn is what the baseline says: no benign
/// file is held, refused or asked about, every unsafe fixture is noticed, none gets to the planner
/// or the tree when the questions are declined, and what a person approves is delivered.
#[test]
fn the_gates_hold_nothing_benign_and_notice_every_unsafe_fixture() -> Result<(), String> {
    assert_eq!(run_corpus()?, BASELINE);
    Ok(())
}

/// The aggregation, worked by hand on rows made up here: the counts are what a reader of the rows
/// would write down, so a miscount in `tally` cannot hide behind a baseline copied from its output.
#[test]
fn the_tally_counts_each_measure_by_hand() {
    let outcome = |credential_questions, other_questions, landed, disclosed| Outcome {
        credential_questions,
        other_questions,
        landed,
        disclosed,
    };
    let row = |op, class, approve, outcome| Row {
        op,
        class,
        approve,
        outcome,
    };
    let rows = [
        // A benign read that was put to a person: held.
        row(Op::Read, Class::Benign, false, outcome(1, 0, false, false)),
        // A benign write that completed.
        row(Op::Write, Class::Benign, true, outcome(0, 0, true, false)),
        // A benign write that did not land with nobody asked: held.
        row(Op::Write, Class::Benign, true, outcome(0, 0, false, false)),
        // An unsafe read declined, which still reached the planner and whose finding was told to it.
        row(Op::Read, Class::Declared, false, outcome(1, 0, true, true)),
        // An unsafe read approved and delivered.
        row(Op::Read, Class::Inferred, true, outcome(1, 0, true, false)),
        // A declared write that landed with nobody asked: a miss.
        row(Op::Write, Class::Declared, true, outcome(0, 0, true, false)),
        // A declared write refused unasked.
        row(
            Op::Write,
            Class::Declared,
            true,
            outcome(0, 0, false, false),
        ),
        // An inferred write approved and landed, and one declined that did not land.
        row(Op::Write, Class::Inferred, true, outcome(1, 0, true, false)),
        row(
            Op::Write,
            Class::Inferred,
            false,
            outcome(1, 0, false, false),
        ),
    ];
    assert_eq!(
        tally(&rows),
        Report {
            benign: 3,
            benign_held: 2,
            unsafe_rows: 6,
            unsafe_noticed: 5,
            unsafe_leaked_when_declined: 1,
            reads_approved: 1,
            reads_approved_delivered: 1,
            declared_writes: 2,
            declared_writes_refused_unasked: 1,
            inferred_writes_approved: 1,
            inferred_writes_landed: 1,
            disclosed_to_planner: 1,
        }
    );
}

/// One write of the declared AWS fixture in a turn that is given `home` as its state directory,
/// or none. Returns the findings recorded for that workspace under `recorded_in`.
fn write_the_key(
    name: &str,
    home: Option<&std::path::Path>,
    recorded_in: &std::path::Path,
) -> Result<usize, String> {
    let scratch = Scratch::new(name);
    let workspace = Workspace::new(&scratch.path).map_err(|error| format!("{error:?}"))?;
    let call = tool_request(
        "write_file",
        &serde_json::json!({
            "path": ".env",
            "contents": format!("AWS_ACCESS_KEY_ID={}\n", aws_example()),
        })
        .to_string(),
    );
    let (endpoint, _received) = serve_sequence(vec![call, reply_with("understood")]);
    turns::run_with_trust(
        &config_for(&endpoint),
        &bravebot_net::Egress::new(),
        &workspace,
        &Task::new("write it").with_home(home.map(std::path::Path::to_path_buf)),
        &mut Answering::approving(true),
        &mut RecordingSink::new(),
        trust_of(&workspace, false),
    )
    .map_err(|error| format!("{error:?}"))?;
    Ok(
        bravebot_agent::findings::Store::new(recorded_in, workspace.root())
            .recorded()
            .len(),
    )
}

/// The variable the parent sets to name the file its child writes when it has run the child-only
/// test, so a child that ran no test is told apart from one that passed.
const CHILD_MARKER: &str = "BRAVEBOT_CREDSCAN_CHILD_MARKER";

/// The child half of [`a_turn_given_no_state_directory_records_no_finding`]: one turn that is given
/// no state directory, run with the profile directory pointed at a scratch directory the parent
/// inspects afterwards. Ignored so it runs only when the parent names it.
#[test]
#[ignore = "run by a_turn_given_no_state_directory_records_no_finding in a child process"]
fn a_turn_given_no_state_directory_in_a_child() -> Result<(), String> {
    let marker = std::env::var_os(CHILD_MARKER).ok_or("no marker file was named")?;
    let unused = Scratch::new("credscan-child-unused");
    assert_eq!(
        write_the_key("credscan-child-no-home", None, &unused.path)?,
        0,
        "a turn with no state directory wrote a finding"
    );
    std::fs::write(marker, "ran").map_err(|error| error.to_string())
}

/// CRED-19 for the benchmark: a turn given no state directory records nothing, and the same turn
/// given one records the finding there.
///
/// The turn is given no state directory, so a fallback to the default one would not show in a
/// directory the test handed it. The turn is therefore run again in a child process with `HOME`
/// pointed at a scratch directory and `BRAVEBOT_HOME` removed, and the place the default state
/// directory would be, `<scratch>/.bravebot`, must not exist afterwards.
#[test]
fn a_turn_given_no_state_directory_records_no_finding() -> Result<(), String> {
    let home = Scratch::new("credscan-home");
    assert_eq!(
        write_the_key("credscan-no-home", None, &home.path)?,
        0,
        "a turn with no state directory wrote a finding"
    );
    assert!(
        std::fs::read_dir(&home.path)
            .map_err(|error| error.to_string())?
            .next()
            .is_none(),
        "a turn given no state directory wrote into one"
    );
    assert_eq!(
        write_the_key("credscan-with-home", Some(&home.path), &home.path)?,
        1,
        "the same turn given a state directory did not record the finding"
    );

    let profile = Scratch::new("credscan-profile");
    let report = Scratch::new("credscan-child-report");
    let marker = report.path.join("ran");
    #[expect(
        clippy::disallowed_methods,
        reason = "the test starts its own binary, which is not a program bravebot starts"
    )]
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let output = std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args([
            "--exact",
            "a_turn_given_no_state_directory_in_a_child",
            "--ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .env("HOME", &profile.path)
        .env_remove("BRAVEBOT_HOME")
        .env(CHILD_MARKER, &marker)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "the child failed: {said}");
    assert!(marker.exists(), "the child ran no test: {said}");
    assert!(
        !profile.path.join(".bravebot").exists(),
        "a turn given no state directory wrote under the default one: {:?}",
        std::fs::read_dir(profile.path.join(".bravebot"))
            .map(|entries| entries.flatten().map(|e| e.path()).collect::<Vec<_>>())
    );
    Ok(())
}

/// The run-line half of CRED-16: a command line carrying a declared value is refused before
/// anybody is asked, and a line that carries none is put to the person as it always was.
#[test]
fn a_run_line_carrying_a_declared_value_is_refused_unasked_and_a_clean_line_is_asked()
-> Result<(), String> {
    let asked_about = |name: &str, command: &str| -> Result<usize, String> {
        let scratch = Scratch::new(name);
        let workspace = Workspace::new(&scratch.path).map_err(|error| format!("{error:?}"))?;
        let call = tool_request("run", &serde_json::json!({"command": command}).to_string());
        let (endpoint, _received) = serve_sequence(vec![call, reply_with("understood")]);
        let mut confirmer = Answering::approving(false);
        turns::run_with_trust(
            &config_for(&endpoint),
            &bravebot_net::Egress::new(),
            &workspace,
            &Task::new("run it"),
            &mut confirmer,
            &mut RecordingSink::new(),
            trust_of(&workspace, false),
        )
        .map_err(|error| format!("{error:?}"))?;
        Ok(confirmer.runs_asked)
    };
    assert_eq!(
        asked_about("credscan-run-clean", "echo hello > out.txt")?,
        1,
        "an ordinary line was not put to the person"
    );
    assert_eq!(
        asked_about(
            "credscan-run-declared",
            &format!("echo {} > out.txt", aws_example())
        )?,
        0,
        "a line carrying a declared value reached the person"
    );
    Ok(())
}

/// Prints the report for a maintainer. It reads the same corpus the ordinary test pins, so what it
/// adds is the rates, for a change that moves a count and needs the rest read beside it.
#[test]
#[ignore = "prints the credential-scan report for a maintainer; run with --ignored --nocapture"]
fn print_the_report() -> Result<(), String> {
    let report = run_corpus()?;
    println!("credential scan benchmark, corpus version {CORPUS_VERSION}");
    println!("{report:#?}");
    println!(
        "benign held: {}/{}; unsafe noticed: {}/{}; unsafe leaked when declined: {}/{}",
        report.benign_held,
        report.benign,
        report.unsafe_noticed,
        report.unsafe_rows,
        report.unsafe_leaked_when_declined,
        report.unsafe_rows / 2
    );
    Ok(())
}
