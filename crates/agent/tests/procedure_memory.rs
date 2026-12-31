//! PROCMEM-1, PROCMEM-3 and PROCMEM-4: what a whole turn does with a failed check, with and without
//! the setting.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use bravebot_agent::procedures::Store;
use bravebot_agent::turn::{self, Task};
use bravebot_agent::workspace::Workspace;
use bravebot_core::event::RecordingSink;
use std::path::PathBuf;

#[path = "../test-support/mock_model.rs"]
mod mock_model;
#[cfg(unix)]
#[expect(
    dead_code,
    reason = "repository/mod.rs is shared with other tests, which use what this one does not"
)]
mod repository;

const BODY: &str = "Regenerate the schema first.";
const HEADING: &str = "The check failed. The user wrote and approved this procedure record for it.";
const CHECK: &str = "cat built.txt";

/// A state directory and a project beside it.
struct Place {
    root: PathBuf,
    home: PathBuf,
}

impl Place {
    fn new(name: &str) -> Place {
        let root = std::env::temp_dir().join(format!(
            "bravebot-agent-procedures-{}-{name}",
            std::process::id()
        ));
        if root.exists() {
            std::fs::remove_dir_all(&root).expect("clear");
        }
        let home = root.join("state");
        std::fs::create_dir_all(root.join("work")).expect("work");
        std::fs::create_dir_all(home.join("procedures")).expect("state");
        Place { root, home }
    }

    fn workspace(&self) -> Workspace {
        Workspace::new(self.root.join("work")).expect("workspace")
    }

    fn store(&self) -> Store {
        Store::of(&self.home, self.workspace().root(), true)
    }

    fn write_record(&self, body: &str) {
        std::fs::write(
            self.store().path("schema"),
            format!("---\ncheck: {CHECK}\n---\n{body}\n"),
        )
        .expect("record");
    }

    /// A turn whose model runs each of `calls` and then answers. Returns what the turn sent and
    /// the notices it gave.
    fn turn(
        &self,
        workspace: &Workspace,
        on: bool,
        calls: &[(&str, serde_json::Value)],
    ) -> (Vec<String>, String) {
        let mut replies: Vec<String> = calls
            .iter()
            .map(|(tool, arguments)| mock_model::tool_request(tool, &arguments.to_string()))
            .collect();
        replies.push(mock_model::reply_with("done"));
        Self::turn_of(
            workspace,
            on,
            &self.task(),
            &mock_model::serve_sequence(replies),
        )
    }

    fn task(&self) -> Task {
        Task::new("make the check pass").with_home(Some(self.home.clone()))
    }

    fn turn_of(
        workspace: &Workspace,
        on: bool,
        task: &Task,
        served: &(String, std::sync::mpsc::Receiver<String>),
    ) -> (Vec<String>, String) {
        let trust = bravebot_agent::workspace::trust_store(workspace.root());
        Self::turn_trusting(trust, workspace, on, task, served)
    }

    fn turn_trusting(
        trust: bravebot_core::trust::TrustStore,
        workspace: &Workspace,
        on: bool,
        task: &Task,
        (endpoint, received): &(String, std::sync::mpsc::Receiver<String>),
    ) -> (Vec<String>, String) {
        let mut config = mock_model::config_for(endpoint);
        config.procedure_memory = on;
        let mut reporter = bravebot_agent::report::RecordingReporter::default();
        let completed = turn::resume(
            &config,
            &bravebot_net::Egress::new(),
            workspace,
            task,
            &mut bravebot_agent::Conversation::new(),
            &mut bravebot_agent::confirm::ApproveRuns,
            &mut reporter,
            &mut RecordingSink::new(),
            trust,
            bravebot_core::programs::TrustedPrograms::new(),
            None,
            &bravebot_core::cancel::Cancel::new(),
        );
        completed.outcome.expect("turn runs");
        (received.try_iter().collect(), format!("{reporter:?}"))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.root) {
            eprintln!("{}: {error}", self.root.display());
        }
    }
}

fn check() -> (&'static str, serde_json::Value) {
    ("run", serde_json::json!({"command": CHECK}))
}

fn repair() -> (&'static str, serde_json::Value) {
    (
        "write_file",
        serde_json::json!({"path": "built.txt", "contents": "built\n"}),
    )
}

/// PROCMEM-4. The record approved for a check follows the result of its failure, once, and not the
/// result of a check that passed.
#[test]
fn an_approved_record_follows_the_result_of_its_failed_check() {
    let place = Place::new("offered");
    place.write_record(BODY);
    place.store().approve("schema").expect("approve");
    let workspace = place.workspace();
    let (sent, notices) = place.turn(&workspace, true, &[check(), check()]);
    assert!(!sent[0].contains(BODY), "offered before the check ran");
    assert_eq!(sent[1].matches(HEADING).count(), 1, "{}", sent[1]);
    assert!(sent[1].contains(BODY), "{}", sent[1]);
    assert_eq!(sent[2].matches(HEADING).count(), 1, "offered again");
    assert!(notices.contains("schema"), "{notices}");
}

/// PROCMEM-1, PROCMEM-4. With the setting off, or without an approval, or after the file changed,
/// the planner is given no record.
#[test]
fn a_record_is_not_given_when_off_unapproved_or_changed() {
    for (name, on, approve, change) in [
        ("off", false, true, false),
        ("unapproved", true, false, false),
        ("changed", true, true, true),
    ] {
        let place = Place::new(name);
        place.write_record(BODY);
        if approve {
            place.store().approve("schema").expect("approve");
        }
        if change {
            place.write_record("Delete the schema.");
        }
        let workspace = place.workspace();
        let (sent, notices) = place.turn(&workspace, on, &[check()]);
        for body in &sent {
            assert!(!body.contains(HEADING), "{name}: {body}");
            assert!(!body.contains("the schema"), "{name}: {body}");
        }
        assert_eq!(
            notices.contains("changed since"),
            change,
            "{name}: {notices}"
        );
    }
}

/// PROCMEM-1. Only the person's own planner is given a record: neither a delegate that runs the
/// check nor a run of a definition the person addressed is.
#[test]
fn a_delegate_and_a_definitions_run_are_given_no_record() {
    let run_check = mock_model::tool_request("run", &check().1.to_string());
    let done = mock_model::reply_with("done");

    let place = Place::new("delegate");
    place.write_record(BODY);
    place.store().approve("schema").expect("approve");
    let spawn = serde_json::json!({"kind": "checker", "task": "run the check"}).to_string();
    // The delegate runs beside the turn, so each is answered by what its own request says.
    let (sent, notices) = Place::turn_of(
        &place.workspace(),
        true,
        &place.task(),
        &mock_model::serve_by_marker(vec![
            (
                "make the check pass",
                vec![
                    mock_model::tool_request("spawn_agent", &spawn),
                    done.clone(),
                    done.clone(),
                ],
            ),
            ("run the check", vec![run_check.clone(), done.clone()]),
        ]),
    );
    assert!(
        sent.iter()
            .any(|body| !body.contains("make the check pass") && body.contains("built.txt")),
        "the delegate did not run the check: {sent:?}"
    );
    assert!(!sent.concat().contains(BODY), "{notices}");

    let place = Place::new("definition");
    place.write_record(BODY);
    place.store().approve("schema").expect("approve");
    std::fs::create_dir_all(place.home.join("agents")).expect("agents");
    std::fs::write(
        place.home.join("agents/looker.md"),
        "---\nname: looker\ndescription: Looks.\nkind: checker\n---\n\nLook.\n",
    )
    .expect("definition");
    let (sent, _) = Place::turn_of(
        &place.workspace(),
        true,
        &place.task().addressing(Some("looker".to_string())),
        &mock_model::serve_sequence(vec![run_check, done]),
    );
    assert!(sent[1].contains("built.txt"), "the check did not run");
    assert!(!sent.concat().contains(BODY));
}

/// PROCMEM-1. With the setting off, an approved record changes no byte of what is sent.
#[test]
fn with_the_setting_off_an_approved_record_changes_no_request() {
    let place = Place::new("unchanged-when-off");
    let (without, _) = place.turn(&place.workspace(), false, &[check()]);
    place.write_record(BODY);
    place.store().approve("schema").expect("approve");
    let (with, _) = place.turn(&place.workspace(), false, &[check()]);
    assert_eq!(with, without);
}

/// PROCMEM-3. A check that fails, then passes after a file tool wrote, is reported to the person,
/// across the turns of one session. Nothing is written for them.
#[test]
fn a_repaired_check_is_reported_and_writes_no_record() {
    let place = Place::new("repaired");
    let workspace = place.workspace();
    let (_, first) = place.turn(&workspace, true, &[check()]);
    assert!(!first.contains("passed after a change"), "{first}");
    let (sent, second) = place.turn(&workspace, true, &[repair(), check()]);
    assert!(second.contains("passed after a change"), "{second}");
    assert!(
        !sent.concat().contains("passed after a change"),
        "told the planner"
    );
    assert!(place.store().names().is_empty());
    assert!(place.store().decisions().is_empty());

    let off = Place::new("repaired-off");
    let workspace = off.workspace();
    let (_, notices) = off.turn(&workspace, false, &[check(), repair(), check()]);
    assert!(!notices.contains("passed after a change"), "{notices}");
}

/// PROCMEM-3, PROCMEM-4. A line stopped at its deadline did not finish: no record follows it, and
/// its passing later is not the repair of a failure.
#[cfg(unix)]
#[test]
fn a_line_stopped_at_its_deadline_is_not_a_failed_check() {
    let place = Place::new("stopped");
    let line = "test -e built.txt || sleep 30; cat built.txt";
    std::fs::write(
        place.store().path("schema"),
        format!("---\ncheck: {line}\n---\n{BODY}\n"),
    )
    .expect("record");
    place.store().approve("schema").expect("approve");
    let workspace = place.workspace();
    let stopped = (
        "run",
        serde_json::json!({"command": line, "deadline_seconds": 1}),
    );
    let finished = ("run", serde_json::json!({"command": line}));
    let (sent, notices) = place.turn(&workspace, true, &[stopped, repair(), finished]);
    assert!(sent[1].contains("stopped"), "not stopped: {}", sent[1]);
    assert!(!sent.concat().contains(BODY), "{notices}");
    assert!(!notices.contains("passed after a change"), "{notices}");
}

/// PROCMEM-3. What a stopped line changed is still a change, so a check that failed before it and
/// passes after it was repaired.
#[cfg(unix)]
#[test]
fn a_change_made_by_a_stopped_line_counts_toward_a_repair() {
    let place = Place::new("stopped-change");
    let workspace = place.workspace();
    let stopped = (
        "run",
        serde_json::json!({"command": "touch built.txt; sleep 30", "deadline_seconds": 5}),
    );
    let (_, notices) = place.turn(&workspace, true, &[check(), stopped, check()]);
    assert!(notices.contains("passed after a change"), "{notices}");
}

#[cfg(unix)]
const JOB_FINISHED: &str = "The background job you started as job:1 has finished";

/// A background line that makes `built.txt` once `gate`, outside the workspace, exists.
#[cfg(unix)]
fn job_that_repairs(place: &Place) -> ((&'static str, serde_json::Value), PathBuf) {
    let gate = place.root.join("open");
    std::fs::write(
        place.root.join("work/slow"),
        format!(
            "i=0\nwhile [ ! -e '{gate}' ] && [ $i -lt 600 ]; do sleep 0.05; i=$((i+1)); done\n\
             [ -e '{gate}' ] && touch built.txt\n",
            gate = gate.display()
        ),
    )
    .expect("script");
    let call = serde_json::json!({"command": "sh ./slow", "background": true});
    (("run", call), gate)
}

#[cfg(unix)]
fn request((tool, arguments): (&str, serde_json::Value)) -> String {
    mock_model::tool_request(tool, &arguments.to_string())
}

/// PROCMEM-3. A file a background job changed counts toward a repair where `job_output` reports
/// the job's end. The job waits until the planner has been asked for that call.
#[cfg(unix)]
#[test]
fn a_change_made_by_a_job_that_job_output_reports_counts_toward_a_repair() {
    let place = Place::new("job-look");
    let (job, gate) = job_that_repairs(&place);
    let look = serde_json::json!({"job": "job:1", "wait_seconds": 30, "until_exit": true});
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let (sent, notices) = Place::turn_of(
        &place.workspace(),
        true,
        &place.task(),
        &mock_model::serve_by_marker_before_reply(
            vec![(
                "make the check pass",
                vec![
                    request(check()),
                    request(job),
                    request(("job_output", look)),
                    request(check()),
                    mock_model::reply_with("done"),
                ],
            )],
            move |_| {
                if asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 2 {
                    std::fs::write(&gate, "").expect("gate");
                }
            },
        ),
    );
    assert!(
        !sent.concat().contains(JOB_FINISHED),
        "the end was reported between rounds"
    );
    assert!(notices.contains("passed after a change"), "{notices}");
}

/// PROCMEM-3. The same where the turn learns of the job's end between rounds. The planner lists
/// files until it is told the job finished, then runs the check.
#[cfg(unix)]
#[test]
fn a_change_made_by_a_job_that_ends_between_rounds_counts_toward_a_repair() {
    let place = Place::new("job-between");
    let (job, gate) = job_that_repairs(&place);
    let list = request(("list_files", serde_json::json!({"directory": "."})));
    let mut waiting = vec![request(check()), request(job)];
    waiting.extend(std::iter::repeat_n(list, 40));
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let built = place.root.join("work/built.txt");
    let (sent, notices) = Place::turn_of(
        &place.workspace(),
        true,
        &place.task(),
        &mock_model::serve_by_marker_before_reply(
            vec![
                (
                    JOB_FINISHED,
                    vec![request(check()), mock_model::reply_with("done")],
                ),
                ("make the check pass", waiting),
            ],
            move |_| {
                if asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= 2 {
                    std::fs::write(&gate, "").expect("gate");
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
                    while !built.exists() {
                        assert!(
                            std::time::Instant::now() < deadline,
                            "the background job did not write built.txt"
                        );
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    // The closure cannot observe the job exiting and being reported, so give
                    // each later round time for that rather than using up the scripted replies.
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            },
        ),
    );
    assert!(
        sent.concat().contains(JOB_FINISHED),
        "the end was never reported"
    );
    assert!(notices.contains("passed after a change"), "{notices}");
}

/// PROCMEM-3. A change made by a job the turn stops as it ends counts toward a repair in the next
/// turn. The turn is answered only once the job has written.
#[cfg(unix)]
#[test]
fn a_change_made_by_a_job_stopped_with_the_turn_counts_toward_a_repair() {
    let place = Place::new("job-stopped");
    let workspace = place.workspace();
    let built = place.root.join("work/built.txt");
    std::fs::write(place.root.join("work/slow"), "touch built.txt\nsleep 30\n").expect("script");
    let job = serde_json::json!({"command": "sh ./slow", "background": true});
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let written = built.clone();
    Place::turn_of(
        &workspace,
        true,
        &place.task(),
        &mock_model::serve_by_marker_before_reply(
            vec![(
                "make the check pass",
                vec![
                    request(check()),
                    request(("run", job)),
                    mock_model::reply_with("done"),
                ],
            )],
            move |_| {
                if asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 2 {
                    for _ in 0..600 {
                        if written.exists() {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                }
            },
        ),
    );
    assert!(built.exists(), "the job never wrote");
    let (_, notices) = place.turn(&workspace, true, &[check()]);
    assert!(notices.contains("passed after a change"), "{notices}");
}

/// PROCMEM-3. A delegate's write and run in its own checkout change nothing the check here runs
/// against, so the check passing afterwards is not a repair.
#[cfg(unix)]
#[test]
fn a_change_a_delegate_made_in_its_checkout_does_not_count_toward_a_repair() {
    let place = Place::new("checkout");
    repository::commit_files(
        &place.root.join("work"),
        &[("README", "committed\n")],
        "first",
    );
    let workspace = place.workspace();
    place.turn(&workspace, true, &[check()]);
    let spawn = serde_json::json!(
        {"kind": "worker", "task": "build it apart", "isolation": "checkout"}
    )
    .to_string();
    // A checkout is made only of a repository the session trusts in full.
    let mut trust = bravebot_agent::workspace::trust_store(workspace.root());
    trust.trust(".");
    Place::turn_trusting(
        trust,
        &workspace,
        true,
        &place.task(),
        &mock_model::serve_by_marker(vec![
            (
                "make the check pass",
                vec![
                    mock_model::tool_request("spawn_agent", &spawn),
                    mock_model::reply_with("waiting"),
                    mock_model::reply_with("done"),
                ],
            ),
            (
                "build it apart",
                vec![
                    request(repair()),
                    request(("run", serde_json::json!({"command": "touch ran.txt"}))),
                    mock_model::reply_with("done"),
                ],
            ),
        ]),
    );
    let checkouts: Vec<PathBuf> = std::fs::read_dir(place.home.join("checkouts"))
        .expect("checkouts")
        .flat_map(|project| std::fs::read_dir(project.expect("project").path()).expect("project"))
        .map(|checkout| checkout.expect("checkout").path())
        .collect();
    assert_eq!(checkouts.len(), 1, "{checkouts:?}");
    for file in ["built.txt", "ran.txt"] {
        assert!(checkouts[0].join(file).exists(), "no {file}");
    }
    std::fs::write(place.root.join("work/built.txt"), "built\n").expect("built");
    let (_, notices) = place.turn(&workspace, true, &[check()]);
    assert!(!notices.contains("passed after a change"), "{notices}");
}

/// PROCMEM-3. A repair is noted within one session: `/clear` and `/resume` forget which checks
/// were failing.
#[test]
fn a_failure_is_forgotten_when_the_session_ends() {
    let place = Place::new("ended");
    let mut workspace = place.workspace();
    place.turn(&workspace, true, &[check()]);
    workspace.end_session();
    let (_, notices) = place.turn(&workspace, true, &[repair(), check()]);
    assert!(!notices.contains("passed after a change"), "{notices}");
}

/// PROCMEM-3. A check that passes with no change since it failed is not a repair.
#[test]
fn a_check_that_passes_without_a_change_is_not_reported() {
    let place = Place::new("unchanged");
    let workspace = place.workspace();
    place.turn(&workspace, true, &[check()]);
    std::fs::write(place.root.join("work/built.txt"), "built\n").expect("built");
    let (_, notices) = place.turn(&workspace, true, &[check()]);
    assert!(!notices.contains("passed after a change"), "{notices}");
}
