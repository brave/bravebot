//! Changes to one board during a turn and across session resume.
#![allow(clippy::expect_used, reason = "a missing test event fails the test")]

use super::*;
use bravebot_agent::report::{DelegateId, Reporter};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

/// A session saved without a target must not put its interrupted tasks on hold.
#[test]
fn an_interrupted_board_without_a_target_resumes_at_full_capacity() {
    let mut saved = Conversation::new().snapshot();
    saved.board = serde_json::from_str(
        r#"[{"id":"one","title":"one","kind":"reader","instruction":"work","status":"running"}]"#,
    )
    .expect("board without a target");
    let restored = Conversation::restored(saved);
    assert_eq!(restored.board().target(), 64);
    assert_eq!(restored.board().ready(), [0]);
    assert_eq!(restored.stored_board().rows[0].status, "waiting");
}

fn waiting(count: usize, target: usize) -> Conversation {
    let mut saved = Conversation::new().snapshot();
    for n in 1..=count {
        saved.board.push(
            serde_json::from_value(serde_json::json!({
                "id": format!("t{n}"), "title": format!("task {n}"), "kind":"reader",
                "instruction": format!("WORK-{n}-TASK"), "status":"waiting"
            }))
            .expect("task"),
        );
    }
    let conversation = Conversation::restored(saved);
    conversation.board().control().set(target);
    conversation
}

fn replies(count: usize) -> Vec<(&'static str, Vec<String>)> {
    vec![
        (
            PLANNER,
            (0..=count).map(|_| reply_with("waiting")).collect(),
        ),
        ("WORK-", (0..count).map(|_| reply_with("done")).collect()),
    ]
}

struct Operator<F> {
    views: Vec<Snapshot>,
    on_wait: F,
}

impl<F: FnMut(&Snapshot)> Reporter for Operator<F> {
    fn todos(&mut self, _: Vec<bravebot_core::todo::Row>) {}
    fn board_changed(&mut self, view: Snapshot) {
        self.views.push(view);
    }
    fn delegate_waiting(&mut self, _: DelegateId) {
        (self.on_wait)(self.views.last().expect("running board"));
    }
}

fn run(
    name: &str,
    conversation: &mut Conversation,
    ceiling: u32,
    task: Task,
    endpoint: &str,
    reporter: &mut (impl Reporter + Send),
    asked: &mut answers::Answers,
) -> Vec<String> {
    let scratch = Scratch::new(name);
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut config = config_for(endpoint);
    config.swarm = true;
    config.max_running_delegates = Some(ceiling);
    let mut sink = RecordingSink::new();
    let cancel = Cancel::new();
    let watchdog = cancel.clone();
    let (finish, done) = mpsc::channel();
    std::thread::spawn(move || {
        if done.recv_timeout(Duration::from_secs(20)).is_err() {
            watchdog.cancel();
        }
    });
    let result = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &task.offering_every_tool_in_full(),
        conversation,
        asked,
        reporter,
        &mut sink,
        bravebot_agent::workspace::trust_store(workspace.root()),
        TrustedPrograms::new(),
        None,
        &cancel,
    );
    finish.send(()).expect("turn did not settle");
    result.outcome.expect("turn");
    started_tasks(sink.events())
}

struct Lower {
    release: mpsc::Sender<()>,
    finished: usize,
    released_seventh: bool,
    started_ninth: bool,
}

impl Reporter for Lower {
    fn todos(&mut self, _: Vec<bravebot_core::todo::Row>) {}
    fn board_changed(&mut self, view: Snapshot) {
        let [waiting, running, finished, failed, stopped] =
            view.groups.each_ref().map(|g| g.count());
        assert_eq!((failed, stopped), (0, 0));
        if running == 8 {
            view.target.set(2);
        }
        self.finished = finished;
        if waiting == 0 && !self.started_ninth {
            assert_eq!((running, finished), (2, 7));
            self.started_ninth = true;
            self.release.send(()).expect("last response");
        }
    }
    fn delegate_waiting(&mut self, _: DelegateId) {
        if self.finished == 6 && !self.released_seventh {
            self.released_seventh = true;
            self.release.send(()).expect("seventh response");
        }
    }
}

/// A lower target must leave the eight already admitted alone. Hold two responses
/// until the driver waits at two, then one until the ninth task has started.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a held response that times out is released anyway, and the assertions on the board decide the test"
)]
#[test]
fn lowering_from_eight_to_two_waits_for_seven_finishes_before_the_next_start() {
    let mut board = waiting(9, 8);
    let (release, blocked) = mpsc::channel();
    let blocked = Mutex::new(blocked);
    let (endpoint, _) = mock_model::serve_by_marker_before_reply(replies(9), move |body| {
        if !body.contains(PLANNER) && (body.contains("WORK-7-TASK") || body.contains("WORK-8-TASK"))
        {
            let _ = blocked
                .lock()
                .expect("lock")
                .recv_timeout(Duration::from_secs(5));
        }
    });
    let mut lower = Lower {
        release,
        finished: 0,
        released_seventh: false,
        started_ninth: false,
    };
    let starts = run(
        "lower-target",
        &mut board,
        9,
        Task::new(PLANNER),
        &endpoint,
        &mut lower,
        &mut answers::Answers::new(RunDecision::reject()),
    );
    assert_eq!(
        starts,
        ["t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8", "t9"]
    );
    assert!(lower.released_seventh && lower.started_ninth);
    assert_eq!(board.board().snapshot().groups[2].count(), 9);
}

/// A hold leaves ready work saved without waiting on it or stopping either active delegate.
#[test]
fn a_zero_target_drains_active_tasks_and_ends_with_ready_work() {
    struct Hold;
    impl Reporter for Hold {
        fn todos(&mut self, _: Vec<bravebot_core::todo::Row>) {}
        fn board_changed(&mut self, view: Snapshot) {
            if view.groups[1].count() == 2 {
                view.target.set(0);
            }
        }
    }
    let mut board = waiting(3, 2);
    let (endpoint, received) = serve_by_marker(replies(3));
    assert_eq!(
        run(
            "hold-target",
            &mut board,
            3,
            Task::new(PLANNER),
            &endpoint,
            &mut Hold,
            &mut answers::Answers::new(RunDecision::reject())
        ),
        ["t1", "t2"]
    );
    assert_eq!(
        board
            .board()
            .snapshot()
            .groups
            .each_ref()
            .map(|g| g.count()),
        [1, 0, 2, 0, 0]
    );
    assert_eq!(board.stored_board().rows[0].board_target, Some(0));
    assert_eq!(board.board().ready(), [2]);
    assert_eq!(delegates(&received.try_iter().collect::<Vec<_>>()).len(), 2);
}

/// Neither a resume nor a new declaration can discard a hold. Only a positive
/// target releases the pending work, before the tool-free operator report.
#[test]
fn a_resumed_hold_refuses_replacement_until_explicit_release() {
    let original = waiting(2, 0);
    let mut board = round_trip(&original);
    assert_eq!(board.board().target(), 0);
    let (requests, trail) = run_recorded(
        "held-resume",
        true,
        Some(2),
        Integrity::Trusted,
        PLANNER,
        &mut board,
        vec![the_planner(tool_request("team_board", &two_tasks()))],
    );
    assert!(started_tasks(&trail).is_empty());
    assert!(
        requests
            .iter()
            .any(|body| body.contains("pending work on hold"))
    );
    assert_eq!(board.stored_board(), original.stored_board());
    board.board().control().set(1);
    let (endpoint, received) = serve_by_marker(replies(2));
    let mut events = Boards::default();
    assert_eq!(
        run(
            "release-target",
            &mut board,
            2,
            Task::new(PLANNER).release_board(),
            &endpoint,
            &mut events,
            &mut answers::Answers::new(RunDecision::reject())
        ),
        ["t1", "t2"]
    );
    assert!(events.0.iter().all(|v| v.groups[1].count() <= 1));
    let requests: Vec<_> = received.try_iter().collect();
    assert_eq!(requests.len(), 3);
    assert!(requests[2].contains(PLANNER) && tool_names(&requests[2]).is_empty());
    assert_eq!(original.board().target(), 0);
}

/// The first response cannot wake the scheduler. Raising one board above the
/// turn limit must start a second delegate while the first is still running.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a held response that times out is released anyway, and a send to a finished turn changes nothing the assertions read"
)]
#[test]
fn raising_wakes_the_scheduler_within_the_turn_ceiling_and_only_on_this_board() {
    let mut other = waiting(3, 1);
    let mut saved = other.snapshot();
    let mut failed = saved.board[0].clone();
    failed.id = "failed".into();
    failed.status = "failed".into();
    let mut blocked = saved.board[0].clone();
    blocked.id = "blocked".into();
    blocked.dependencies = vec![failed.id.clone()];
    saved.board.extend([failed, blocked]);
    let mut board = Conversation::restored(saved);
    let (release, blocked) = mpsc::channel();
    let blocked = Mutex::new(blocked);
    let (endpoint, _) = mock_model::serve_by_marker_before_reply(replies(3), move |body| {
        if body.contains(PLANNER) {
            return;
        }
        if body.contains("WORK-1-TASK") {
            let _ = blocked
                .lock()
                .expect("lock")
                .recv_timeout(Duration::from_secs(5));
        } else if body.contains("WORK-2-TASK") {
            let _ = release.send(());
        }
    });
    let mut reporter = Operator {
        views: Vec::new(),
        on_wait: |view: &Snapshot| view.target.set(4),
    };
    assert_eq!(
        run(
            "raise-target",
            &mut board,
            2,
            Task::new(PLANNER),
            &endpoint,
            &mut reporter,
            &mut answers::Answers::new(RunDecision::reject())
        ),
        ["t1", "t2", "t3"]
    );
    assert_eq!(reporter.views[0].groups[1].count(), 1);
    assert!(
        reporter
            .views
            .iter()
            .any(|v| v.groups[1].count() == 2 && v.groups[2].count() == 0)
    );
    assert!(reporter.views.iter().all(|v| v.groups[1].count() <= 2));
    assert_eq!(
        board
            .board()
            .snapshot()
            .groups
            .each_ref()
            .map(|g| g.count()),
        [1, 0, 3, 1, 0]
    );
    assert_eq!(board.board().target(), 4);
    assert_eq!(other.board().target(), 1);
    let (_, trail, views) = run_under(
        "other-target",
        true,
        Some(3),
        None,
        Integrity::Trusted,
        PLANNER,
        &mut other,
        replies(3),
    );
    assert_eq!(started_tasks(&trail), ["t1", "t2", "t3"]);
    assert!(views.iter().all(|v| v.groups[1].count() <= 1));
}

/// Releasing a previous attempt must not approve its write or renew its one remaining round.
#[test]
fn release_still_asks_for_a_write_and_honours_the_remaining_round() {
    let mut saved = waiting(1, 0).snapshot();
    saved.board[0].kind = "worker".into();
    saved.board[0].remaining_rounds = Some(1);
    let mut board = Conversation::restored(saved);
    board.board().control().set(2);
    let (endpoint, received) = serve_by_marker(vec![
        (PLANNER, vec![reply_with("done")]),
        (
            "WORK-",
            vec![
                tool_request("write_file", r#"{"path":"note","contents":"ok"}"#),
                reply_with("report"),
            ],
        ),
    ]);
    let mut asked = answers::Answers::new(RunDecision::reject());
    assert_eq!(
        run(
            "release-budget",
            &mut board,
            2,
            Task::new(PLANNER).release_board(),
            &endpoint,
            &mut Boards::default(),
            &mut asked
        ),
        ["t1"]
    );
    assert_eq!(asked.writes.len(), 1);
    let requests: Vec<_> = received.try_iter().collect();
    let worker = delegates(&requests);
    assert_eq!(worker.len(), 2);
    assert!(
        tool_names(worker[0])
            .iter()
            .any(|name| name == "write_file")
    );
    assert!(tool_names(worker[1]).is_empty());
    assert_eq!(board.stored_board().rows[0].status, "stopped");
    assert_eq!(board.stored_board().rows[0].remaining_rounds, Some(0));
}
