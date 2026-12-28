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
        pool: None,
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
        ended.finished(DelegateId::nth(8), hidden_report());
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

/// A live edit must reach this board without stopping its delegate or sending a prompt.
#[test]
fn the_live_board_pairs_running_with_target_and_marks_a_hold() {
    let mut session = Session::new("none");
    session.type_char('a');
    assert!(session.submit().is_some());
    let mut board = Board::declare(vec![task("active", &[]), task("pending", &[])]).expect("board");
    board.started(0, DelegateId::nth(1));
    publish(&mut session, &board);
    handle_key_while_working(&mut session, key(KeyCode::F(6)));
    let screen = |s: &mut Session| buffer_text(&drawn_at(s, 100, 24));
    let shown = screen(&mut session);
    assert!(shown.contains("1 running · target 64"), "{shown}");
    for digit in ['0', '2'] {
        for code in [KeyCode::Char(digit), KeyCode::Enter] {
            assert_eq!(
                handle_key_while_working(&mut session, key(code)),
                Action::Redraw
            );
        }
        publish(&mut session, &board);
        let shown = screen(&mut session);
        assert!(
            shown.contains(&format!("1 running · target {digit}")),
            "{shown}"
        );
        assert_eq!(shown.contains("new starts on hold"), digit == '0');
        assert!(session.a_turn_is_running());
    }

    session.type_char('x');
    for digit in ['6', '5'] {
        assert_eq!(
            handle_key_while_working(&mut session, key(KeyCode::Char(digit))),
            Action::Redraw
        );
    }
    assert_eq!(
        handle_key_while_working(&mut session, key(KeyCode::Enter)),
        Action::None
    );
    publish(&mut session, &board);
    let shown = screen(&mut session);
    assert!(shown.contains("1 running · target 2"), "{shown}");
    assert!(session.a_turn_is_running());
    assert_eq!(session.input(), "x");
}

fn hidden_report() -> bravebot_core::Labelled<String> {
    bravebot_core::Labelled::trusted("hidden report".into())
}

/// A failed task can appear before the turn ends. Its retry keys work only between turns.
#[test]
fn an_active_turn_neither_selects_nor_confirms_a_retry() {
    let mut session = Session::new("none");
    session.type_char('a');
    assert!(session.submit().is_some());
    let mut board = Board::declare(vec![task("root", &[])]).expect("board");
    board.refused(0);
    assert_eq!(
        board.snapshot().retries().next().expect("retry").id(),
        "root"
    );
    publish(&mut session, &board);
    assert_eq!(
        handle_key_while_working(&mut session, key(KeyCode::F(6))),
        Action::Redraw
    );
    for c in ['r', 'y'] {
        let shown = buffer_text(&drawn_at(&mut session, 100, 24));
        assert!(
            shown.contains("Failed (1)") && shown.contains("root"),
            "{shown}"
        );
        assert!(session.a_turn_is_running());
        assert_eq!(
            handle_key_while_working(&mut session, key(KeyCode::Char(c))),
            Action::None
        );
        assert!(session.board_choice.is_none());
        assert!(session.confirmed_retry.is_none());
    }
}

/// The successful sibling and prerequisite are not part of the retry. The person
/// must see the blocked join and the risk before committing to another attempt.
#[test]
fn retry_preview_shows_the_waiting_join_before_confirming_the_failed_branch() {
    let mut session = Session::new("none");
    let mut board = Board::declare(vec![
        task("a", &[]),
        task("b", &["a"]),
        task("c", &["a"]),
        task("d", &["b", "c"]),
    ])
    .expect("board");
    for (at, n) in [(0, 1), (2, 3)] {
        let id = DelegateId::nth(n);
        board.started(at, id);
        board.finished(id, hidden_report());
    }
    board.started(1, DelegateId::nth(2));
    board.failed(DelegateId::nth(2));
    publish(&mut session, &board);
    handle_key(&mut session, key(KeyCode::F(6)));
    handle_key(&mut session, key(KeyCode::Char('r')));
    let shown = buffer_text(&drawn_at(&mut session, 100, 24));
    assert!(shown.contains("fresh attempt for b (Failed)"), "{shown}");
    assert!(
        shown
            .lines()
            .any(|line| line.trim_end().ends_with("Waiting on this task: d")),
        "{shown}"
    );
    assert!(shown.contains("Earlier writes or external actions may already have taken effect and could be repeated."), "{shown}");
    assert!(!shown.contains("hidden"));
    assert!(session.confirmed_retry.is_none());
    assert!(board.ready().is_empty());
}

/// Paging through waiting tasks must not move the task or the risk off screen at confirmation.
#[test]
fn retry_keeps_the_question_and_warning_visible_while_paging() {
    let mut session = Session::new("none");
    let mut tasks = vec![task("root", &[])];
    tasks.extend((0..40).map(|i| task(&format!("dependent-{i:02}"), &["root"])));
    let mut board = Board::declare(tasks).expect("fan out");
    board.refused(0);
    publish(&mut session, &board);
    handle_key(&mut session, key(KeyCode::F(6)));
    handle_key(&mut session, key(KeyCode::Char('r')));
    let yes = |s: &mut Session| handle_key(s, key(KeyCode::Char('y')));
    let mut pages = String::new();
    for _ in 0..12 {
        let view = buffer_text(&drawn_at(&mut session, 100, 7));
        assert!(
            view.contains("│ Start a fresh attempt for root (Failed) on this board?"),
            "{view}"
        );
        assert!(view.contains("│ Earlier writes or external actions may already have taken effect and could be repeated."), "{view}");
        assert!(
            view.lines()
                .skip(1)
                .take(5)
                .filter(|line| !line.trim().is_empty())
                .all(|line| line.starts_with("│ ")),
            "{view}"
        );
        pages.push_str(&view);
        if view.contains("y retry") {
            break;
        }
        assert_eq!(yes(&mut session), Action::None);
        handle_key(&mut session, key(KeyCode::PageDown));
    }
    assert!(
        pages.contains("dependent-00") && pages.contains("dependent-39"),
        "{pages}"
    );
    drawn_at(&mut session, 100, 4);
    assert_eq!(yes(&mut session), Action::None);
    drawn_at(&mut session, 100, 7);
    assert!(matches!(yes(&mut session), Action::Submit(_)));
}

/// Buffered keys, paste and a cancelled selection cannot authorize a fresh delegate.
#[test]
fn retry_names_only_waiting_descendants_and_warns_before_confirmation() {
    let mut session = Session::new("none");
    let mut board = Board::declare(vec![
        task("other", &[]),
        task("b", &[]),
        task("d", &["b"]),
        task("unrelated", &["other"]),
    ])
    .expect("board");
    board.refused(0);
    board.refused(1);
    publish(&mut session, &board);
    let press = |s: &mut Session, c| handle_key(s, key(KeyCode::Char(c)));
    handle_key(&mut session, key(KeyCode::F(6)));
    let screen = |s: &mut Session| buffer_text(&drawn_at(s, 100, 24));
    assert!(screen(&mut session).contains("r select retry"));
    press(&mut session, 'r');
    assert!(screen(&mut session).contains("other (Failed)"));
    press(&mut session, 'r');
    assert_eq!(press(&mut session, 'y'), Action::None);
    let shown = screen(&mut session);
    assert!(
        shown.contains("fresh attempt for b (Failed)")
            && shown.contains("Waiting on this task: d")
            && !shown.contains("unrelated"),
        "{shown}"
    );
    assert!(shown.contains("Earlier writes or external actions may already have taken effect and could be repeated."), "{shown}");
    assert_eq!(handle_paste(&mut session, "y"), Action::None);
    handle_key(&mut session, key(KeyCode::Esc));
    assert!(session.confirmed_retry.is_none());
    handle_key(&mut session, key(KeyCode::F(6)));
    press(&mut session, 'r');
    press(&mut session, 'r');
    screen(&mut session);
    assert!(matches!(press(&mut session, 'y'), Action::Submit(_)));
    let retry = session.confirmed_retry.take().expect("confirmed");
    assert_eq!(retry.id(), "b");
    assert!(board.retry(&retry));
    assert_eq!(board.ready(), [1]);
}

/// MODE-7. The retry question is put to the person in every mode, including the ones that answer
/// every permission prompt, and only the `y` that follows the full question confirms it.
///
/// Rejects: a mode that confirms the retry for the person, and a retry confirmed before the
/// question and warning were drawn.
#[test]
fn no_mode_answers_a_board_retry_for_the_person() {
    use bravebot_agent::{ModeCause, PermissionMode};
    for mode in [
        PermissionMode::Ask,
        PermissionMode::AcceptEdits,
        PermissionMode::Plan,
        PermissionMode::Auto,
        PermissionMode::Bypass,
    ] {
        let mut session = Session::new("none");
        session
            .live_permission_mode()
            .set_by(mode, ModeCause::Command);
        let mut board = Board::declare(vec![task("b", &[]), task("d", &["b"])]).expect("board");
        board.refused(0);
        publish(&mut session, &board);
        handle_key(&mut session, key(KeyCode::F(6)));
        handle_key(&mut session, key(KeyCode::Char('r')));
        assert!(session.confirmed_retry.is_none(), "{mode:?}");
        assert_eq!(
            handle_key(&mut session, key(KeyCode::Char('y'))),
            Action::None,
            "{mode:?} confirmed before the question was drawn"
        );
        assert!(session.confirmed_retry.is_none(), "{mode:?}");
        let shown = buffer_text(&drawn_at(&mut session, 100, 24));
        assert!(shown.contains("fresh attempt for b (Failed)"), "{shown}");
        assert_eq!(handle_paste(&mut session, "y"), Action::None, "{mode:?}");
        assert!(session.confirmed_retry.is_none(), "{mode:?}");
        assert!(matches!(
            handle_key(&mut session, key(KeyCode::Char('y'))),
            Action::Submit(_)
        ));
        assert!(session.confirmed_retry.is_some(), "{mode:?}");
        assert_eq!(session.permission_mode(), mode);
    }
}

/// A hold offers no retry, and a question already drawn is withdrawn when a hold is set, so
/// a later `y` confirms nothing. Status and history stay until release and a new selection.
///
/// Rejects: `r` selecting a task under a hold, and `y` confirming a selection made before it.
#[test]
fn a_hold_withdraws_the_retry_offer_and_a_later_y_confirms_nothing() {
    let mut session = Session::new("none");
    let mut board = Board::declare(vec![task("b", &[]), task("d", &["b"])]).expect("board");
    board.refused(0);
    publish(&mut session, &board);
    let before = board.rows();
    let press = |s: &mut Session, c| handle_key(s, key(KeyCode::Char(c)));
    handle_key(&mut session, key(KeyCode::F(6)));
    press(&mut session, 'r');
    let shown = buffer_text(&drawn_at(&mut session, 100, 24));
    assert!(shown.contains("fresh attempt for b (Failed)"), "{shown}");
    board.control().set(0);
    let held = buffer_text(&drawn_at(&mut session, 100, 24));
    assert!(
        !held.contains("fresh attempt") && !held.contains("r select retry"),
        "{held}"
    );
    assert_eq!(press(&mut session, 'y'), Action::None);
    assert!(session.confirmed_retry.is_none());
    press(&mut session, 'r');
    assert!(session.board_choice.is_none());
    assert_eq!(press(&mut session, 'y'), Action::None);
    assert!(session.confirmed_retry.is_none());
    assert_eq!(board.rows(), before);
    board.control().set(1);
    publish(&mut session, &board);
    assert_eq!(press(&mut session, 'y'), Action::None);
    assert!(session.confirmed_retry.is_none());
    press(&mut session, 'r');
    drawn_at(&mut session, 100, 24);
    assert!(matches!(press(&mut session, 'y'), Action::Submit(_)));
    assert!(session.confirmed_retry.is_some());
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
        pool: None,
        status: "running".into(),
        attempt: 0,
        previous: vec![],
        board_target: None,
        board_revision: None,
        open_work: None,
        shared_goal: false,
        groups: Vec::new(),
        fields: None,
        remaining_rounds: None,
        remaining_tokens: None,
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

/// A board taller than the screen, with the first task running so the footer offers the view.
fn a_tall_board_in_a_session() -> Session {
    let mut session = Session::new("none");
    session.status = Status::Working;
    let tasks: Vec<Declared> = (0..40).map(|n| task(&format!("task{n:02}"), &[])).collect();
    let mut board = Board::declare(tasks).expect("a flat board");
    board.started(0, DelegateId::nth(1));
    publish(&mut session, &board);
    session
}

/// While the board is open the wheel scrolls it and every other mouse event is ignored, so a press
/// or a drag cannot select in, or act on, the transcript beneath it.
#[test]
fn the_open_board_takes_the_wheel_and_ignores_the_rest_of_the_mouse() {
    let mut session = a_tall_board_in_a_session();
    drawn_at(&mut session, 100, 24);
    handle_key_while_working(&mut session, key(KeyCode::F(6)));
    drawn_at(&mut session, 100, 24);
    assert_eq!(session.board_top, Some(0));

    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Drag(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
        MouseEventKind::Moved,
    ] {
        assert_eq!(handle_mouse(&mut session, drag(kind, 5, 5)), Action::None);
        assert_eq!(session.board_top, Some(0), "{kind:?} moved the board");
    }

    assert_eq!(
        handle_mouse(&mut session, drag(MouseEventKind::ScrollDown, 5, 5)),
        Action::Redraw
    );
    assert_eq!(session.board_top, Some(1));
    handle_mouse(&mut session, drag(MouseEventKind::ScrollUp, 5, 5));
    assert_eq!(session.board_top, Some(0));
}

/// A click on the board hint opens the view, as the key does (WATCH-26), and there is nothing to
/// open where the session has no board.
#[test]
fn a_click_on_the_board_hint_opens_the_view() {
    let mut session = a_tall_board_in_a_session();
    let buffer = drawn_at(&mut session, 100, 24);
    assert!(session.board_top.is_none());
    let (row, column) = find_cell(&buffer, "F6 board");
    assert_eq!(click(&mut session, row, column), Action::Redraw);
    assert_eq!(session.board_top, Some(0));

    session.board_top = None;
    session.board = None;
    assert!(!buffer_text(&drawn_at(&mut session, 100, 24)).contains("F6 board"));
}

/// A hold set while no turn runs is written to the session's record, so a resume finds the board
/// still on hold (DELEGATE-41).
#[test]
fn a_hold_set_between_turns_survives_a_resume() {
    use bravebot_session::sessions;

    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let root = crate::test_profile::project("bravebot-app-board-hold-resumed");
    std::fs::create_dir_all(&root).expect("create");
    let extra = tempfile::tempdir().expect("extra directory");
    let mut workspace = Workspace::new(&root).expect("a workspace");
    let mut config = a_config_needing_no_sign_in();
    config.swarm = true;
    let mut record = a_recorded_session_in(&root, extra.path());
    record.conversation.board = vec![bravebot_agent::conversation::StoredTask {
        id: "queued".into(),
        title: "work".into(),
        instruction: "work".into(),
        dependencies: vec![],
        kind: "reader".into(),
        isolation: None,
        pool: None,
        status: "waiting".into(),
        attempt: 0,
        previous: vec![],
        board_target: Some(2),
        board_revision: Some(3),
        open_work: None,
        shared_goal: false,
        groups: Vec::new(),
        fields: None,
        remaining_rounds: None,
        remaining_tokens: None,
        report: None,
    }];

    let mut session = Session::new("none");
    let (conversation, mut stored, _) =
        restore_resumed(&mut session, &config, &mut workspace, &record).expect("record available");
    with_standing(
        &session,
        &conversation,
        &TrustStore::new(&root),
        &TrustedPrograms::new(),
        &workspace,
        |standing| stored.save("a session", standing),
    );
    assert_eq!(conversation.board().snapshot().target.get(), 2);

    // The person holds the board between turns: F6, 0, Enter.
    handle_key(&mut session, key(KeyCode::F(6)));
    handle_key(&mut session, key(KeyCode::Char('0')));
    assert_eq!(
        handle_key(&mut session, key(KeyCode::Enter)),
        Action::Redraw
    );
    assert!(session.board_edited);
    save_a_board_edit(&mut session, &mut stored, &conversation);
    assert!(!session.board_edited);

    let saved = sessions::load(&root, stored.id()).expect("the record");
    assert_eq!(saved.conversation.board[0].board_target, Some(0));
    drop(stored);

    let mut resumed = Session::new("none");
    let (conversation, _stored, _) =
        restore_resumed(&mut resumed, &config, &mut workspace, &saved).expect("record is free");
    assert_eq!(conversation.board().snapshot().target.get(), 0);
}
