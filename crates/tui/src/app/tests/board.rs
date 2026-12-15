#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use super::*;
use bravebot_agent::report::{DelegateId, Reporter};
use bravebot_core::board::{Board, Declared};

fn task(id: &str, after: &[&str]) -> Declared {
    Declared {
        id: id.into(),
        title: "hidden title".into(),
        instruction: "hidden instruction".into(),
        dependencies: after.iter().map(|id| (*id).into()).collect(),
        kind: "reader".into(),
        isolation: None,
    }
}

fn publish(session: &mut Session, board: &Board) {
    let (send, receive) = std::sync::mpsc::channel();
    crate::remote_confirm::RemoteReporter::new(send).board_changed(board.snapshot());
    let message = receive.try_recv().expect("board event");
    assert!(crate::from_worker::show_in_a_turn(session, message, 100_000, false).is_none());
}

/// Opening while the turn runs must not consume the draft or expose a report. A stale
/// frame would keep root running and a wait based on unfinished counts would miss both paths.
#[test]
fn the_live_board_shows_only_the_graph_and_leaves_the_turn_alone() {
    let mut session = Session::new("none");
    session.type_char('a');
    assert_eq!(session.submit().as_deref(), Some("a"));
    assert!(session.a_turn_is_running());
    session.type_char('x');
    session.note("hidden message");
    let id = DelegateId::nth(7);
    let mut board = Board::declare(vec![
        task("root", &[]),
        task("left", &["root"]),
        task("right", &["root"]),
        task("end", &["left", "right"]),
        task("other", &[]),
    ])
    .expect("diamond");
    board.started(0, id);
    publish(&mut session, &board);
    let screen = |session: &mut Session| buffer_text(&drawn_at(session, 100, 24));
    assert!(screen(&mut session).contains("F6 board"));
    assert_eq!(
        handle_key_while_working(&mut session, key(KeyCode::F(6))),
        Action::Redraw
    );
    let live = screen(&mut session);
    assert!(
        live.contains("Running (1)") && live.contains("root  ·  delegate d7"),
        "{live}"
    );
    assert!(
        live.contains("other  ·  0s  ·  ready, waiting for a delegate slot"),
        "{live}"
    );
    for stopped in [false, true] {
        let mut ended = board.clone();
        if stopped {
            ended.stopped(id);
        } else {
            ended.failed(id);
        }
        ended.started(4, DelegateId::nth(8));
        publish(&mut session, &ended);
        let (view, sampled) = session.board.as_mut().expect("snapshot");
        *sampled -= std::time::Duration::from_secs(12);
        let root_seconds = view
            .groups
            .iter()
            .flat_map(|g| &g.tasks)
            .find(|t| t.id == "root")
            .expect("root")
            .elapsed
            .as_secs();
        let progressing = screen(&mut session);
        assert!(
            progressing.contains(&format!("root  ·  delegate d7  ·  {root_seconds}s")),
            "{progressing}"
        );
        let seconds = progressing
            .split_once("other  ·  delegate d8  ·  ")
            .and_then(|(_, tail)| tail.split_once('s'))
            .and_then(|(n, _)| n.parse::<u64>().ok())
            .expect("elapsed seconds");
        assert!(seconds >= 12, "{progressing}");
        ended.finished(
            DelegateId::nth(8),
            bravebot_core::Labelled::trusted("hidden report".into()),
        );
        publish(&mut session, &ended);
        let seen = screen(&mut session);
        let reason = if stopped { "Stopped" } else { "Failed" };
        for branch in ["left", "right"] {
            assert!(
                seen.contains(&format!("end → {branch} → root ({reason})")),
                "{seen}"
            );
        }
        assert!(
            seen.contains("Waiting (3)") && seen.contains("waiting for left, right"),
            "{seen}"
        );
        assert!(
            !seen.contains("ready") && !seen.contains("hidden"),
            "{seen}"
        );
        assert_eq!(
            handle_key_while_working(&mut session, key(KeyCode::Enter)),
            Action::None
        );
        assert_eq!(handle_paste(&mut session, "ignored"), Action::None);
        assert_eq!(screen(&mut session), seen);
    }
    assert!(!stops_the_turn(&session, key(KeyCode::Esc)));
    assert_eq!(
        handle_key_while_working(&mut session, key(KeyCode::Esc)),
        Action::Redraw
    );
    assert!(session.a_turn_is_running());
    assert!(screen(&mut session).contains("F6 board"));
    assert_eq!(session.input(), "x");
}

/// The driver records one `stopped` status for a delegate a person stopped and for one that used
/// its whole bound, so the view names it only as stopped and does not say which cause it was.
#[test]
fn a_stopped_task_is_shown_neutrally_whatever_stopped_it() {
    let mut session = Session::new("none");
    session.type_char('a');
    assert!(session.submit().is_some());
    let mut board =
        Board::declare(vec![task("halted", &[]), task("after", &["halted"])]).expect("board");
    board.started(0, DelegateId::nth(3));
    board.stopped(DelegateId::nth(3));
    publish(&mut session, &board);
    handle_key_while_working(&mut session, key(KeyCode::F(6)));
    let seen = buffer_text(&drawn_at(&mut session, 100, 24));
    assert!(
        seen.contains("Stopped (1)") && seen.contains("after → halted (Stopped)"),
        "{seen}"
    );
    let lowered = seen.to_lowercase();
    for cause in [
        "person", "user", "you", "bound", "limit", "budget", "cancel", "reached",
    ] {
        assert!(!lowered.contains(cause), "{cause}: {seen}");
    }
}

/// A worker lost before the final update cannot leave a live clock behind. A final
/// snapshot that did arrive remains available after the turn.
#[test]
fn a_turn_end_discards_only_a_board_still_showing_live_work() {
    for settled in [false, true] {
        let mut session = Session::new("none");
        session.type_char('a');
        assert!(session.submit().is_some());
        let mut board = Board::declare(vec![task("orphan", &[])]).expect("board");
        let id = DelegateId::nth(5);
        board.started(0, id);
        publish(&mut session, &board);
        handle_key_while_working(&mut session, key(KeyCode::F(6)));
        let screen = |session: &mut Session| buffer_text(&drawn_at(session, 100, 24));
        assert!(screen(&mut session).contains("Running (1)"));
        if settled {
            board.stopped(id);
            publish(&mut session, &board);
        }
        session.stopped(None);
        let seen = screen(&mut session);
        assert!(!seen.contains("Running (1)"), "{seen}");
        assert_eq!(seen.contains("Stopped (1)"), settled, "{seen}");
        assert_eq!(session.board.is_some(), settled);
        assert_eq!(session.board_top.is_some(), settled);
    }
}

/// The saved worker is gone. Its row must wait for a fresh assignment, and the same
/// record must not make the board available when swarm is off.
#[test]
fn a_resumed_board_waits_for_a_new_delegate_only_with_swarm_enabled() {
    let extra = tempfile::tempdir().expect("extra directory");
    let mut workspace = workspace_for_test();
    let mut record = a_recorded_session_in(workspace.root(), extra.path());
    record.conversation.board = vec![bravebot_agent::conversation::StoredTask {
        id: "interrupted".into(),
        title: "work".into(),
        instruction: "work".into(),
        dependencies: vec![],
        kind: "reader".into(),
        isolation: None,
        status: "running".into(),
        report: None,
    }];
    let mut config = a_config_needing_no_sign_in();
    for swarm in [false, true] {
        config.swarm = swarm;
        let mut session = Session::new("none");
        let (conversation, _handle, _) =
            restore_resumed(&mut session, &config, &mut workspace, &record)
                .expect("record available");
        let screen = |session: &mut Session| buffer_text(&drawn_at(session, 100, 24));
        assert_eq!(screen(&mut session).contains("F6 board"), swarm);
        handle_key(&mut session, key(KeyCode::F(6)));
        let seen = screen(&mut session);
        assert_eq!(seen.contains("Swarm board"), swarm, "{seen}");
        if !swarm {
            assert!(!seen.contains("interrupted"), "{seen}");
            continue;
        }
        assert!(
            seen.contains("Waiting (1)") && seen.contains("Running (0)"),
            "{seen}"
        );
        assert!(
            seen.contains("interrupted  ·  0s  ·  ready, waiting for a delegate slot"),
            "{seen}"
        );
        let mut board = conversation.board().clone();
        board.started(0, DelegateId::nth(42));
        publish(&mut session, &board);
        let restarted = screen(&mut session);
        assert!(
            restarted.contains("Waiting (0)")
                && restarted.contains("Running (1)")
                && restarted.contains("interrupted  ·  delegate d42"),
            "{restarted}"
        );
    }
}
