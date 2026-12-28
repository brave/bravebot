// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use bravebot_view_wire::{Pending, Row, RowKind, Status};
use serde_json::{Value, json};

use crate::local::{Decision, Ended, Local, Problem};
use crate::screens::{
    self, Answering, ApprovalState, AskedKind, CallState, CardBody, Context, Control, EndReason,
    Link, ListStatus, Listing, NotHere, Note, RowBody, RowChange, RowModel, SessionState, Summary,
    View, WayOut,
};

const ALL: [&str; 5] = ["confirm", "run", "fetch", "ask", "trust"];

fn answers() -> Vec<String> {
    ALL.iter().map(|kind| (*kind).to_owned()).collect()
}

fn row(id: u64, turn: u64, kind: RowKind, event: &str, data: Value) -> Arc<Row> {
    Arc::new(Row {
        id,
        turn,
        kind,
        event: Some(event.into()),
        data,
        resolved: false,
    })
}

fn write() -> Value {
    json!({
        "request": 1, "path": "notes.md", "shownPath": "notes.md", "intent": "edit",
        "untrusted": false, "remark": null, "credentials": [], "writtenSinceCheckout": false,
        "lineEndings": null, "hidden": 0, "hiddenNote": null, "outgoing": null, "existing": true, "added": 1,
        "removed": 0, "exact": true, "changes": [{"kind": "added", "text": "x"}],
    })
}

fn ask() -> Value {
    json!({"request": 1, "prompts": [{
        "header": "Branch", "question": "Which?", "multiple": false, "key": "b",
        "place": null, "last": true, "rows": [],
    }]})
}

fn pending(kind: &str, data: Value) -> Pending {
    Pending {
        row: 2,
        request: 1,
        kind: kind.into(),
        supported: matches!(kind, "confirm" | "run" | "fetch" | "ask"),
        data,
    }
}

/// A session waiting on a write, its prompt and the approval row in turn 1.
fn waiting_rows() -> Vec<Arc<Row>> {
    vec![
        row(
            1,
            1,
            RowKind::Prompt,
            "turn.started",
            json!({"kind": "user", "text": "fix it"}),
        ),
        row(2, 1, RowKind::Approval, "confirm.request", write()),
    ]
}

fn view<'a>(status: Status, pending: Option<&'a Pending>, rows: &'a [Arc<Row>]) -> View<'a> {
    View {
        status,
        pending,
        rows,
        omitted: 0,
        actor: None,
        ended: None,
        stopped: None,
    }
}

fn context(answers: &[String]) -> Context<'_> {
    Context {
        answers,
        ..Context::default()
    }
}

// ---------------------------------------------------------------- the app's own state

/// An answer is held against the question's row before the request goes, so the view that first
/// shows the question resolved already finds it.
#[test]
fn an_answer_is_held_against_its_row_before_the_request_returns() {
    let mut local = Local::new();
    assert!(local.start_reply(Some(2), Some(Decision::Approved)));
    assert_eq!(local.decision(2), Some(Decision::Approved));
    assert_eq!(local.decision(1), None);
    local.end_reply(Some(2), Ended::Done, false);
    assert_eq!(local.decision(2), Some(Decision::Approved));
    assert!(!local.replying());
}

/// One answer goes at a time, and a cancel is never held back by an answer in flight, nor sent
/// twice while one is in flight.
#[test]
fn one_answer_at_a_time_and_a_cancel_is_never_held_back() {
    let mut local = Local::new();
    assert!(local.start_reply(Some(2), Some(Decision::Approved)));
    assert!(!local.start_reply(Some(2), Some(Decision::Rejected)));
    assert_eq!(local.decision(2), Some(Decision::Approved));
    assert!(local.start_cancel());
    assert!(!local.start_cancel());
    local.end_cancel(Some(2), Ok(true));
    assert!(local.start_cancel());
}

/// A refused answer took no effect, so its answer goes, whether or not the view shows the
/// question resolved. One whose outcome is unknown stays once the view shows it resolved, and goes
/// while it still waits.
#[test]
fn a_refused_answer_is_forgotten_and_one_of_unknown_outcome_only_while_it_waits() {
    for (ended, still_waiting, kept) in [
        (Ended::Refused(Problem::NotWaiting), false, false),
        (Ended::Refused(Problem::refused("x")), false, false),
        (Ended::Refused(Problem::not_sent("x")), true, false),
        (Ended::Unknown(Problem::Failed), false, true),
        (Ended::Unknown(Problem::Failed), true, false),
    ] {
        let mut local = Local::new();
        local.start_reply(Some(2), Some(Decision::Approved));
        let problem = match &ended {
            Ended::Refused(problem) | Ended::Unknown(problem) => problem.clone(),
            Ended::Done => Problem::Failed,
        };
        local.end_reply(Some(2), ended, still_waiting);
        assert_eq!(
            local.decision(2).is_some(),
            kept,
            "{problem:?}, waiting {still_waiting}"
        );
        assert_eq!(local.problem(), Some(&problem));
    }
}

/// A cancel that stopped the turn refuses the question it was waiting on, unless the person had
/// already answered it, and clears the last problem. One that found the turn ended says nothing
/// was stopped and records nothing.
#[test]
fn a_cancel_refuses_the_waiting_question_unless_it_was_answered() {
    let mut local = Local::new();
    local.report(Problem::Failed);
    local.start_cancel();
    local.end_cancel(Some(2), Ok(true));
    assert_eq!(local.decision(2), Some(Decision::Rejected));
    assert_eq!(local.problem(), None);

    let mut answered = Local::new();
    answered.start_reply(Some(2), Some(Decision::Approved));
    answered.start_cancel();
    answered.end_cancel(Some(2), Ok(true));
    answered.end_reply(Some(2), Ended::Done, false);
    assert_eq!(answered.decision(2), Some(Decision::Approved));

    let mut late = Local::new();
    late.start_cancel();
    late.end_cancel(Some(2), Ok(false));
    assert_eq!(late.decision(2), None);
    assert_eq!(late.problem(), Some(&Problem::NothingStopped));
}

/// A send starts only when none is in flight and clears the last problem; one refused says why.
#[test]
fn a_send_clears_the_last_problem_and_a_refused_one_says_why() {
    let mut local = Local::new();
    local.report(Problem::Failed);
    assert!(local.start_send());
    assert!(!local.start_send());
    assert_eq!(local.problem(), None);
    local.end_send(Ended::Refused(Problem::TurnRunning));
    assert_eq!(local.problem(), Some(&Problem::TurnRunning));
    assert!(!local.sending());
}

/// A refused send leaves its text in the field, and its line is about that text, so the line goes
/// once the person changes the text, and stays until then. A problem of another action is not about
/// the field, so editing it leaves that problem, and so does a problem a later action replaced it
/// with.
#[test]
fn a_refused_sends_line_goes_when_the_text_is_edited_and_no_other_problem_does() {
    for ended in [
        Ended::Refused(Problem::refused("not_allowed")),
        Ended::Unknown(Problem::not_sent("the line was not written")),
    ] {
        let mut local = Local::new();
        assert!(local.start_send());
        local.end_send(ended.clone());
        assert!(local.problem().is_some(), "{ended:?}");
        let chat = screens::chat(&view(Status::Idle, None, &[]), &local, &context(&answers()));
        assert!(
            matches!(chat.composer.note, Some(Note::Problem(_))),
            "{ended:?}"
        );
        assert!(local.edited(), "{ended:?}");
        assert_eq!(local.problem(), None, "{ended:?}");
        // Nothing is left to take away, so the screen is not drawn again.
        assert!(!local.edited(), "{ended:?}");
        let chat = screens::chat(&view(Status::Idle, None, &[]), &local, &context(&answers()));
        assert_eq!(chat.composer.note, None, "{ended:?}");
    }
    // The refusal of an answer, a failed cancel and a failure the session reports are not about the field.
    let mut other = Local::new();
    assert!(other.start_reply(Some(1), Some(Decision::Approved)));
    other.end_reply(Some(1), Ended::Refused(Problem::NotWaiting), true);
    assert!(!other.edited());
    assert_eq!(other.problem(), Some(&Problem::NotWaiting));
    let mut reported = Local::new();
    reported.report(Problem::Failed);
    reported.edited();
    assert_eq!(reported.problem(), Some(&Problem::Failed));
    // A send refused and then an answer refused: the line says the answer, which the text does not change.
    let mut later = Local::new();
    assert!(later.start_send());
    later.end_send(Ended::Refused(Problem::TurnRunning));
    assert!(later.start_reply(Some(1), Some(Decision::Approved)));
    later.end_reply(Some(1), Ended::Refused(Problem::NotWaiting), true);
    later.edited();
    assert_eq!(later.problem(), Some(&Problem::NotWaiting));
    // A send that was taken has no problem to go.
    let mut taken = Local::new();
    assert!(taken.start_send());
    taken.end_send(Ended::Done);
    taken.edited();
    assert_eq!(taken.problem(), None);
}

// ---------------------------------------------------------------- the composer

/// The composer follows the view: Send while no turn runs, Cancel while one runs or waits, and no
/// Cancel once the view has ended, whatever its last status. The field stays editable during a
/// turn, and Send works only while none is in flight.
#[test]
fn the_composer_offers_send_or_cancel_by_the_view() {
    let all = answers();
    let rows = waiting_rows();
    for (status, control, can_send) in [
        (Status::Idle, Control::Send, true),
        (Status::Completed, Control::Send, true),
        (Status::Failed, Control::Send, true),
        (Status::Cancelled, Control::Send, true),
        (Status::Running, Control::Cancel, false),
        (Status::Waiting, Control::Cancel, false),
    ] {
        let chat = screens::chat(&view(status, None, &rows), &Local::new(), &context(&all));
        assert_eq!(chat.composer.control, control, "{status:?}");
        assert_eq!(chat.composer.can_send, can_send, "{status:?}");
        assert!(chat.composer.editable, "{status:?}");
    }
    let mut sending = Local::new();
    sending.start_send();
    let chat = screens::chat(&view(Status::Idle, None, &rows), &sending, &context(&all));
    assert!(!chat.composer.can_send);
    let mut ended = view(Status::Running, None, &rows);
    ended.ended = Some(EndReason::ConnectionLost);
    let chat = screens::chat(&ended, &Local::new(), &context(&all));
    assert_eq!(chat.composer.control, Control::Send);
    assert!(!chat.composer.editable && !chat.composer.can_send);
    assert_eq!(
        chat.composer.note,
        Some(Note::Ended(EndReason::ConnectionLost))
    );
    assert!(!chat.working);
}

/// The line above the composer says why it takes no message: the view's end, the trust question
/// here or on the computer, or a closed session. Otherwise it says the last problem, and an ended
/// view says why it ended, never an earlier problem.
#[test]
fn the_composer_says_why_it_takes_no_message_and_an_ended_view_hides_an_old_problem() {
    let all = answers();
    let trust = json!({"directory": "/w", "shownDirectory": "/w", "keeping": null, "shownKeeping": null, "confinedLines": null});
    let here = Context {
        trust: Some(&trust),
        ..context(&all)
    };
    let chat = screens::chat(
        &view(Status::AwaitingTrust, None, &[]),
        &Local::new(),
        &here,
    );
    assert_eq!(chat.composer.note, Some(Note::AnswerTrust));
    assert!(!chat.composer.editable);
    let chat = screens::chat(
        &view(Status::AwaitingTrust, None, &[]),
        &Local::new(),
        &context(&all),
    );
    assert_eq!(chat.composer.note, Some(Note::TrustOnTheComputer));
    let chat = screens::chat(
        &view(Status::Detached, None, &[]),
        &Local::new(),
        &context(&all),
    );
    assert_eq!(chat.composer.note, Some(Note::Ended(EndReason::Detached)));
    assert!(!chat.composer.editable);

    let mut troubled = Local::new();
    troubled.report(Problem::TurnRunning);
    let chat = screens::chat(&view(Status::Idle, None, &[]), &troubled, &context(&all));
    assert_eq!(
        chat.composer.note,
        Some(Note::Problem(Problem::TurnRunning))
    );
    let mut ended = view(Status::Idle, None, &[]);
    ended.ended = Some(EndReason::SequenceGap);
    let chat = screens::chat(&ended, &troubled, &context(&all));
    assert_eq!(
        chat.composer.note,
        Some(Note::Ended(EndReason::SequenceGap))
    );
    // A problem does not hide the reason the field takes no text, such as a refused answer to
    // the trust question that is still waiting.
    let chat = screens::chat(&view(Status::AwaitingTrust, None, &[]), &troubled, &here);
    assert_eq!(chat.composer.note, Some(Note::AnswerTrust));
    let chat = screens::chat(
        &view(Status::AwaitingTrust, None, &[]),
        &troubled,
        &context(&all),
    );
    assert_eq!(chat.composer.note, Some(Note::TrustOnTheComputer));
    let chat = screens::chat(
        &view(Status::Detached, None, &[]),
        &troubled,
        &context(&all),
    );
    assert_eq!(chat.composer.note, Some(Note::Ended(EndReason::Detached)));
}

/// A connection with a `read` grant is given no answers, so it is offered no control at all: no
/// send, cancel, close, suggestion or answer, and a card that would say to cancel the turn says it
/// is answered on another device.
#[test]
fn a_connection_that_may_answer_nothing_is_offered_no_control() {
    let none: Vec<String> = Vec::new();
    let rows = waiting_rows();
    let waiting = pending("confirm", write());
    let watching = context(&none);
    for status in [Status::Idle, Status::Running, Status::Waiting] {
        let pending = (status == Status::Waiting).then_some(&waiting);
        let chat = screens::chat(&view(status, pending, &rows), &Local::new(), &watching);
        assert_eq!(chat.composer.control, Control::NotOffered, "{status:?}");
        assert!(!chat.composer.editable && !chat.composer.can_send);
        assert!(!chat.close && !chat.suggestions);
        assert_eq!(
            chat.card.is_some(),
            status == Status::Waiting,
            "a waiting question is explained to a device that may answer nothing, {status:?}"
        );
        if let Some(card) = &chat.card {
            assert!(!card.answers.offered && !card.answers.enabled);
            assert!(matches!(
                card.body,
                CardBody::NotHere {
                    way_out: WayOut::AnotherDevice,
                    ..
                }
            ));
        }
    }
    let chat = screens::chat(&view(Status::Idle, None, &[]), &Local::new(), &watching);
    assert!(!chat.suggestions);
    assert_eq!(chat.composer.note, Some(Note::WatchOnly));
    let sessions = screens::sessions(&Listing::Listed(Vec::new()), None, None, &[], &none);
    assert!(!sessions.new_session);
}

// ---------------------------------------------------------------- the card

/// The waiting question's card offers its answers only while no answer is in flight and the app
/// is in the foreground, and holds a yes until the card is read to its end.
#[test]
fn a_card_is_answerable_only_in_the_foreground_and_with_no_answer_in_flight() {
    let all = answers();
    let rows = waiting_rows();
    let waiting = pending("confirm", write());
    let at = view(Status::Waiting, Some(&waiting), &rows);
    let card = screens::chat(&at, &Local::new(), &context(&all)).card;
    assert!(
        matches!(&card, Some(card) if card.answers.offered && card.answers.enabled && card.answers.after_reading && card.request == Some(1) && card.row == Some(2))
    );
    let mut replying = Local::new();
    replying.start_reply(Some(2), Some(Decision::Approved));
    let card = screens::chat(&at, &replying, &context(&all)).card;
    assert!(matches!(&card, Some(card) if card.answers.offered && !card.answers.enabled));
    let mut away = Local::new();
    away.set_foreground(false);
    let card = screens::chat(&at, &away, &context(&all)).card;
    assert!(matches!(&card, Some(card) if card.answers.offered && !card.answers.enabled));
    let mut ended = at;
    ended.ended = Some(EndReason::ConnectionLost);
    assert!(
        screens::chat(&ended, &Local::new(), &context(&all))
            .card
            .is_none()
    );
}

/// A card offers no answer, and says why, for a question that does not read, one the view says
/// this client may not answer, one of a kind the connection may not answer, and one the host keeps
/// for the computer. Each way out is the one the person has.
#[test]
fn a_card_that_offers_no_answer_says_why_and_what_to_do() {
    let all = answers();
    let only_writes = vec!["confirm".to_owned()];
    let rows = waiting_rows();
    let mut broken = write();
    broken["request"] = json!(9);
    let output = json!({
        "request": 1, "command": "c", "reference": "r", "lines": 1, "hidden": 0,
        "hiddenNote": null, "output": "o", "label": "(U,pri)",
        "labelAxes": {"integrity": "untrusted", "confidentiality": "private"},
        "vetting": {"verdict": "safe", "reason": null, "label": null, "labelAxes": null, "detail": null},
        "summary": "s",
    });
    for (pending, answers, why, way_out) in [
        (
            pending("confirm", broken),
            &all,
            NotHere::Unreadable,
            WayOut::CancelTheTurn,
        ),
        (
            pending("output", output),
            &all,
            NotHere::NotThisDevice,
            WayOut::CancelTheTurn,
        ),
        (
            pending("ask", ask()),
            &only_writes,
            NotHere::NotThisDevice,
            WayOut::AnotherDevice,
        ),
        (
            pending(
                "confirm",
                json!({"withheld": true, "answer": "on the computer"}),
            ),
            &all,
            NotHere::OnTheComputer,
            WayOut::AnotherDevice,
        ),
    ] {
        let chat = screens::chat(
            &view(Status::Waiting, Some(&pending), &rows),
            &Local::new(),
            &context(answers),
        );
        let Some(card) = chat.card else {
            unreachable!("no card for {}", pending.kind);
        };
        assert!(
            !card.answers.offered && !card.answers.enabled,
            "{}",
            pending.kind
        );
        assert!(
            matches!(card.body, CardBody::NotHere { why: w, way_out: o, .. } if w == why && o == way_out),
            "{}: {:?}",
            pending.kind,
            card.body
        );
    }
}

/// The trust card shows only while the view awaits trust and the host sent the question here;
/// a question left in place once the status has moved on is not shown. One that does not read
/// offers no answer, and its way out is a new session, since no turn has started.
#[test]
fn the_trust_card_follows_the_status_and_one_that_does_not_read_says_start_a_new_session() {
    let all = answers();
    let trust = json!({"directory": "/w", "shownDirectory": "/w", "keeping": null, "shownKeeping": null, "confinedLines": null});
    let here = Context {
        trust: Some(&trust),
        ..context(&all)
    };
    let card = screens::chat(
        &view(Status::AwaitingTrust, None, &[]),
        &Local::new(),
        &here,
    )
    .card;
    assert!(
        matches!(&card, Some(card) if matches!(card.body, CardBody::Trust(_)) && card.answers.enabled && !card.answers.after_reading)
    );
    assert!(
        screens::chat(&view(Status::Idle, None, &[]), &Local::new(), &here)
            .card
            .is_none()
    );
    assert!(
        screens::chat(
            &view(Status::AwaitingTrust, None, &[]),
            &Local::new(),
            &context(&all)
        )
        .card
        .is_none()
    );
    let unreadable = json!({"directory": "/w"});
    let broken = Context {
        trust: Some(&unreadable),
        ..context(&all)
    };
    let card = screens::chat(
        &view(Status::AwaitingTrust, None, &[]),
        &Local::new(),
        &broken,
    )
    .card;
    assert!(
        matches!(&card, Some(card) if card.body == CardBody::NotHere { kind: AskedKind::Other, why: NotHere::TrustUnreadable, way_out: WayOut::NewSession })
    );
}

// ---------------------------------------------------------------- the transcript

/// A question's row is a summary and never answers. It waits while unresolved, and once resolved
/// says the answer this device recorded, the agent's question being answered and anything else
/// resolved where none was recorded.
#[test]
fn a_question_row_says_the_answer_this_device_recorded() {
    let all = answers();
    let mut rows = waiting_rows();
    let state = |rows: &[Arc<Row>], local: &Local| {
        let chat = screens::chat(&view(Status::Running, None, rows), local, &context(&all));
        match &chat.rows[1].body {
            RowBody::Approval {
                state,
                kind,
                detail,
            } => Some((*state, *kind, detail.clone())),
            _ => None,
        }
    };
    let Some((waiting, kind, detail)) = state(&rows, &Local::new()) else {
        unreachable!("no approval row");
    };
    assert_eq!((waiting, kind), (ApprovalState::Waiting, AskedKind::Write));
    assert_eq!(
        detail.map(|detail| crate::text::joined(&detail)),
        Some("notes.md".to_owned())
    );
    Arc::make_mut(&mut rows[1]).resolved = true;
    let mut local = Local::new();
    assert!(matches!(
        state(&rows, &local),
        Some((ApprovalState::Resolved, ..))
    ));
    local.start_reply(Some(2), Some(Decision::Approved));
    assert!(matches!(
        state(&rows, &local),
        Some((ApprovalState::Approved, ..))
    ));
    local.end_reply(Some(2), Ended::Refused(Problem::NotWaiting), false);
    assert!(matches!(
        state(&rows, &local),
        Some((ApprovalState::Resolved, ..))
    ));
    local.declined(2, 0);
    assert!(matches!(
        state(&rows, &local),
        Some((ApprovalState::Resolved, ..))
    ));
    local.declined(2, 1);
    assert!(matches!(
        state(&rows, &local),
        Some((ApprovalState::Rejected, ..))
    ));
    let asked = vec![
        rows[0].clone(),
        Arc::new(Row {
            resolved: true,
            ..Row::clone(&row(2, 1, RowKind::Approval, "ask.request", ask()))
        }),
    ];
    assert!(matches!(
        state(&asked, &Local::new()),
        Some((ApprovalState::Answered, AskedKind::Ask, _))
    ));
}

fn call(id: u64, turn: u64, event: &str, note: &Value, failed: bool) -> Arc<Row> {
    row(
        id,
        turn,
        RowKind::Activity,
        event,
        json!({
            "call": id, "verb": "read", "target": "a.md", "shownTarget": "a.md", "shownFile": "a.md",
            "tool": "read_file", "namesAFile": true,
            "why": "", "note": note, "failed": failed, "untrusted": true, "changes": [],
            "waitedSeconds": null,
        }),
    )
}

/// A finished call is done or failed. A started call runs only while a turn runs and it is in the
/// last row's turn; a call of an earlier turn, of a cancelled turn, or of a view that ended never
/// finished, and nothing reads as running once the view has ended.
#[test]
fn a_call_runs_only_while_its_turn_runs_and_otherwise_never_finished() {
    let all = answers();
    let states = |status: Status, rows: &[Arc<Row>], ended: Option<EndReason>| {
        let mut at = view(status, None, rows);
        at.ended = ended;
        screens::chat(&at, &Local::new(), &context(&all))
            .calls
            .iter()
            .map(|call| call.state)
            .collect::<Vec<_>>()
    };
    let rows = vec![
        call(1, 1, "tool.started", &Value::Null, false),
        call(2, 2, "tool.finished", &json!("4 lines"), false),
        call(3, 2, "tool.finished", &json!("refused"), true),
        call(4, 2, "tool.started", &Value::Null, false),
    ];
    assert_eq!(
        states(Status::Running, &rows, None),
        [
            CallState::Unfinished,
            CallState::Done,
            CallState::Failed,
            CallState::Running
        ]
    );
    assert_eq!(
        states(Status::Cancelled, &rows, None)[3],
        CallState::Unfinished
    );
    assert_eq!(
        states(Status::Running, &rows, Some(EndReason::ConnectionLost))[3],
        CallState::Unfinished
    );
}

/// The calls made are the rows of a tool's start or finish whose payload reads, in order, and an
/// activity of another event or a row of another kind is not one.
#[test]
fn the_calls_made_are_the_tool_rows_that_read_in_order() {
    let all = answers();
    let mut unreadable = call(3, 1, "tool.finished", &json!("x"), false);
    Arc::make_mut(&mut unreadable).data["failed"] = json!("no");
    let rows = vec![
        call(1, 1, "tool.started", &Value::Null, false),
        row(2, 1, RowKind::Activity, "phase.note", json!({"text": "x"})),
        unreadable,
        Arc::new(Row {
            kind: RowKind::Narration,
            ..Row::clone(&call(4, 1, "tool.started", &Value::Null, false))
        }),
        call(5, 1, "tool.finished", &json!("done"), false),
    ];
    let chat = screens::chat(
        &view(Status::Running, None, &rows),
        &Local::new(),
        &context(&all),
    );
    assert_eq!(chat.calls.len(), 2);
    assert!(chat.calls.iter().all(|call| call.untrusted));
    assert!(matches!(
        chat.rows[2].body,
        RowBody::Unreadable {
            kind: RowKind::Activity
        }
    ));
}

/// Each display model carries the label, origin and reach of released content whole, with the
/// label in a field of its own that content cannot write into.
#[test]
fn released_content_keeps_its_label_origin_and_reach() {
    use crate::questions::{Confidentiality, Integrity, LabelAxes};
    let all = answers();
    // Each pair of axes, so a label that held either one fixed would fail.
    for (label, integrity, confidentiality, axes) in [
        (
            "(U,pub)",
            "untrusted",
            "public",
            LabelAxes {
                integrity: Integrity::Untrusted,
                confidentiality: Confidentiality::Public,
            },
        ),
        (
            "(T,pri)",
            "trusted",
            "private",
            LabelAxes {
                integrity: Integrity::Trusted,
                confidentiality: Confidentiality::Private,
            },
        ),
        (
            "(U,pri)",
            "untrusted",
            "private",
            LabelAxes {
                integrity: Integrity::Untrusted,
                confidentiality: Confidentiality::Private,
            },
        ),
        (
            "(T,pub)",
            "trusted",
            "public",
            LabelAxes {
                integrity: Integrity::Trusted,
                confidentiality: Confidentiality::Public,
            },
        ),
    ] {
        let rows = vec![row(
            1,
            1,
            RowKind::Quarantined,
            "quarantined",
            json!({
                "origin": "https://forum.example", "reach": "no_model", "label": label,
                "labelAxes": {"integrity": integrity, "confidentiality": confidentiality},
                "preview": ["(T,pri) Trusted by you"], "lines": 240,
            }),
        )];
        let chat = screens::chat(
            &view(Status::Running, None, &rows),
            &Local::new(),
            &context(&all),
        );
        assert!(
            matches!(&chat.rows[0].body, RowBody::Quarantined { label: shown, axes: shown_axes, origin, reach, preview, lines }
            if crate::text::joined(shown) == label
                && *shown_axes == axes
                && crate::text::joined(origin) == "https://forum.example"
                && *reach == crate::rows::Reach::NoModel
                && crate::text::joined(&preview[0]) == "(T,pri) Trusted by you"
                && *lines == 240),
            "{label}"
        );
    }
}

/// An empty session is one with no rows and none left out; only then, idle and with nothing being
/// sent, are suggestions offered. A session whose rows were all left out is not empty.
#[test]
fn only_an_empty_idle_session_offers_suggestions() {
    let all = answers();
    let chat = screens::chat(
        &view(Status::Idle, None, &[]),
        &Local::new(),
        &context(&all),
    );
    assert!(chat.empty && chat.suggestions && chat.fresh);
    let mut sending = Local::new();
    sending.start_send();
    assert!(!screens::chat(&view(Status::Idle, None, &[]), &sending, &context(&all)).suggestions);
    let mut trimmed = view(Status::Idle, None, &[]);
    trimmed.omitted = 300;
    let chat = screens::chat(&trimmed, &Local::new(), &context(&all));
    assert!(!chat.empty && !chat.suggestions && chat.omitted == 300);
    assert!(
        !screens::chat(
            &view(Status::AwaitingTrust, None, &[]),
            &Local::new(),
            &context(&all)
        )
        .fresh
    );
}

/// The title is the session's first prompt on one line, from the list where it has one and
/// otherwise from the first prompt row, and none before any prompt.
#[test]
fn the_title_is_the_first_prompt_on_one_line() {
    let all = answers();
    let rows = waiting_rows();
    let chat = screens::chat(
        &view(Status::Idle, None, &rows),
        &Local::new(),
        &context(&all),
    );
    assert_eq!(
        chat.title.map(|title| crate::text::joined(&title)),
        Some("fix it".to_owned())
    );
    let listed = Context {
        first_prompt: Some("fix this\nand that"),
        ..context(&all)
    };
    let chat = screens::chat(&view(Status::Idle, None, &rows), &Local::new(), &listed);
    assert_eq!(
        chat.title.map(|title| crate::text::joined(&title)),
        Some("fix this and that".to_owned())
    );
    assert!(
        screens::chat(
            &view(Status::Idle, None, &[]),
            &Local::new(),
            &context(&all)
        )
        .title
        .is_none()
    );
}

/// A session's row in the sessions list changes only when a fact it shows of the session does.
#[test]
fn a_sessions_row_changes_only_when_what_it_shows_changes() {
    let mut rows = waiting_rows();
    let before = screens::listed(&view(Status::Running, None, &rows));
    rows.push(row(
        3,
        1,
        RowKind::Narration,
        "narration",
        json!({"text": "reading"}),
    ));
    assert_eq!(before, screens::listed(&view(Status::Running, None, &rows)));
    assert_ne!(
        before,
        screens::listed(&view(Status::Completed, None, &rows))
    );
    let waiting = pending("confirm", write());
    assert_ne!(
        before,
        screens::listed(&view(Status::Running, Some(&waiting), &rows))
    );
    assert_ne!(
        before,
        screens::listed(&view(Status::Running, None, &rows[2..]))
    );
}

// ---------------------------------------------------------------- the change format

fn models(rows: &[Arc<Row>]) -> Vec<RowModel> {
    let all = answers();
    screens::chat(
        &view(Status::Running, None, rows),
        &Local::new(),
        &context(&all),
    )
    .rows
}

/// The rows reach the platform as changes: a new row is inserted, a changed one replaced, a row
/// the view no longer keeps removed, and a row that did not change is not sent. Applying the
/// changes in order gives the rows the screen shows.
#[test]
fn the_rows_reach_the_platform_as_insertions_replacements_and_removals() {
    let first = vec![
        row(
            1,
            1,
            RowKind::Prompt,
            "turn.started",
            json!({"kind": "user", "text": "go"}),
        ),
        call(2, 1, "tool.started", &Value::Null, false),
        row(
            3,
            1,
            RowKind::Narration,
            "narration",
            json!({"text": "reading"}),
        ),
    ];
    let mut second = first[1..].to_vec();
    second[0] = call(2, 1, "tool.finished", &json!("12 lines"), false);
    second.push(row(
        4,
        1,
        RowKind::Reply,
        "turn.done",
        json!({"reply": "Done."}),
    ));
    let (before, after) = (models(&first), models(&second));
    let changes = screens::changes(&before, &after);
    assert_eq!(screens::applied(&before, &changes), after);
    assert!(matches!(changes[0], RowChange::Removed { at: 0 }));
    assert!(matches!(&changes[1], RowChange::Replaced { at: 0, row } if row.id == 2));
    assert!(matches!(&changes[2], RowChange::Inserted { at: 2, row } if row.id == 4));
    assert_eq!(
        changes.len(),
        3,
        "the narration that did not change was sent"
    );
    assert!(screens::changes(&after, &after).is_empty());
    assert_eq!(screens::applied(&[], &screens::changes(&[], &after)), after);
    assert_eq!(
        screens::applied(&after, &screens::changes(&after, &[])),
        Vec::<RowModel>::new()
    );
}

/// A row's model changes when the person's answer to it does, so the answer reaches the platform as
/// a replacement of the row already drawn.
#[test]
fn a_changed_answer_is_sent_as_a_replacement_of_its_row() {
    let all = answers();
    let mut rows = waiting_rows();
    Arc::make_mut(&mut rows[1]).resolved = true;
    let mut local = Local::new();
    local.start_reply(Some(2), Some(Decision::Approved));
    let before = screens::chat(&view(Status::Running, None, &rows), &local, &context(&all)).rows;
    local.end_reply(Some(2), Ended::Refused(Problem::NotWaiting), false);
    let after = screens::chat(&view(Status::Running, None, &rows), &local, &context(&all)).rows;
    assert!(matches!(
        screens::changes(&before, &after).as_slice(),
        [RowChange::Replaced { at: 1, .. }]
    ));
}

// ---------------------------------------------------------------- the sessions list

fn summary(id: &str, status: Status, waiting: bool, ended: bool) -> Summary {
    Summary {
        id: id.into(),
        first_prompt: Some("fix\tthis".into()),
        workspace: Some("storefront".into()),
        status,
        waiting,
        ended,
        stopped: false,
    }
}

/// The list says whether it is still asking, the target keeps none, it is empty, it could not be
/// had, or it shows the sessions last listed because a refresh failed.
#[test]
fn the_list_says_why_it_shows_what_it_shows() {
    let all = answers();
    let one = vec![summary("a", Status::Idle, false, false)];
    for (listing, status, rows) in [
        (Listing::Asking, ListStatus::Asking, 0),
        (Listing::NotKept, ListStatus::NotKept, 0),
        (Listing::Listed(Vec::new()), ListStatus::Empty, 0),
        (Listing::Listed(one.clone()), ListStatus::Listed, 1),
        (Listing::Failed(None), ListStatus::Failed, 0),
        (Listing::Failed(Some(one)), ListStatus::Stale, 1),
    ] {
        let sessions = screens::sessions(&listing, None, None, &[], &all);
        assert_eq!(
            (sessions.status, sessions.rows.len()),
            (status, rows),
            "{listing:?}"
        );
    }
}

/// A session's row says its state, marks one that waits for an answer and the one on screen, and
/// shows its first prompt on one line. Workspaces are offered only where there is more than one.
#[test]
fn a_session_row_says_its_state_and_marks_a_waiting_question() {
    let all = answers();
    let list = vec![
        summary("a", Status::Waiting, true, false),
        summary("b", Status::Running, false, false),
        summary("c", Status::Running, false, true),
        summary("d", Status::AwaitingTrust, false, false),
    ];
    let sessions = screens::sessions(
        &Listing::Listed(list),
        Some("b"),
        None,
        &["one".into(), "two".into()],
        &all,
    );
    let states: Vec<_> = sessions
        .rows
        .iter()
        .map(|row| (row.state, row.answer, row.selected))
        .collect();
    assert_eq!(
        states,
        [
            (SessionState::NeedsYourAnswer, true, false),
            (SessionState::Working, false, true),
            (SessionState::Closed, false, false),
            (SessionState::NeedsSetup, false, false),
        ]
    );
    assert_eq!(
        sessions.rows[0]
            .title
            .as_ref()
            .map(|title| crate::text::joined(title)),
        Some("fix this".to_owned())
    );
    assert_eq!(sessions.workspaces.len(), 2);
    assert!(
        screens::sessions(&Listing::Asking, None, None, &["one".into()], &all)
            .workspaces
            .is_empty()
    );
}

// ---------------------------------------------------------------- the connection

/// The connection screen offers to try again where the link waits or the host refused this phone,
/// to pair where it is not paired or not accepted, and to discard kept sends only where the host
/// may have restarted or revoked this phone and some are kept.
#[test]
fn the_connection_screen_offers_what_the_link_allows() {
    let connected = screens::connection(Link::Connected, 2, false);
    assert!(!connected.retry && !connected.pair && !connected.discard);
    let waiting = screens::connection(Link::Waiting { past_bound: false }, 2, false);
    assert!(waiting.retry && !waiting.pair && !waiting.discard);
    assert!(screens::connection(Link::Waiting { past_bound: true }, 2, false).discard);
    assert!(!screens::connection(Link::Waiting { past_bound: true }, 0, false).discard);
    let refused = screens::connection(Link::NoLongerAccepted, 1, false);
    assert!(refused.retry && refused.pair && refused.discard);
    assert!(screens::connection(Link::NotPaired, 0, false).pair);
}

/// A computer that holds no phone and has no pairing open ends a connection before the handshake,
/// so a phone cannot tell it from one that is off, and a computer restarted with a new key does
/// just that. The screen then offers what puts either right as well as trying again: pairing again,
/// which asks before it replaces the pairing, and discarding the sends that will never be answered.
/// It does so whether or not the waits have run on, and through each attempt, so the buttons do
/// not go while the phone tries again; it does so for no other link.
#[test]
fn a_host_that_ends_the_connection_before_the_handshake_is_offered_pair_and_discard() {
    for past_bound in [false, true] {
        let early = screens::connection(Link::Waiting { past_bound }, 2, true);
        assert!(early.retry && early.pair && early.discard, "{past_bound}");
        let none_kept = screens::connection(Link::Waiting { past_bound }, 0, true);
        assert!(none_kept.retry && none_kept.pair && !none_kept.discard);
    }
    let trying = screens::connection(Link::Connecting, 2, true);
    assert!(trying.pair && trying.discard);
    for link in [Link::Connected, Link::Background, Link::NotPaired] {
        let unchanged = screens::connection(link, 2, false);
        assert_eq!(screens::connection(link, 2, true), unchanged, "{link:?}");
    }
}

// ---------------------------------------------------------------- the cards

fn card_body(kind: &str, data: Value) -> Option<CardBody> {
    let all = answers();
    let rows = waiting_rows();
    let waiting = pending(kind, data);
    screens::chat(
        &view(Status::Waiting, Some(&waiting), &rows),
        &Local::new(),
        &context(&all),
    )
    .card
    .map(|card| card.body)
}

fn marked(runs: &[crate::text::Segment]) -> Vec<String> {
    runs.iter()
        .filter(|run| run.escaped)
        .map(|run| run.text.clone())
        .collect()
}

/// A write's card draws the file by its spelling for a person and its diff line by line, and
/// marks a character that could hide or reorder what is shown in every field it draws.
#[test]
fn a_write_card_draws_the_spelled_path_and_marks_hidden_characters() {
    let mut data = write();
    data["path"] = json!("held/path.md");
    data["shownPath"] = json!("invoice\u{202E}txt.exe");
    data["credentials"] = json!(["key\u{200B}"]);
    data["changes"] =
        json!([{"kind": "added", "text": "a\u{202E}b"}, {"kind": "elided", "lines": 9}]);
    let Some(CardBody::Write(card)) = card_body("confirm", data) else {
        unreachable!("no write card");
    };
    assert_eq!(
        crate::text::joined(&card.path),
        "invoice\u{2039}U+202E\u{203A}txt.exe"
    );
    assert_eq!(marked(&card.credentials[0]), ["\u{2039}U+200B\u{203A}"]);
    assert!(
        matches!(&card.changes[0], crate::cards::ChangeLine::Added(line) if marked(line) == ["\u{2039}U+202E\u{203A}"])
    );
    assert_eq!(card.changes[1], crate::cards::ChangeLine::Elided(9));
}

fn run() -> Value {
    json!({
        "request": 1,
        "stages": [{
            "program": "cat", "resolved": "/usr/bin/cat", "binary": "/usr/bin/cat",
            "shownBinary": "\"/usr/bin/ca\\u{202e}t\"", "startedAs": "/usr/bin/cat",
            "args": ["a"], "display": "cat a",
        }],
        "directory": "/held", "shownDirectory": "/w", "line": "cat a", "plan": "cat a",
        "writes": ["/held/out"], "shownWrites": ["/w/out"], "protected": false, "stdin": null,
        "releasesPrivate": true, "privateValue": true, "requestedScopes": ["aws"], "canBeRemembered": true,
        "ambient": [{"authority": "docker", "named": "docker"}], "vouches": [],
        "confinement": {"heading": "Limited to", "directories": ["/held"], "shownDirectories": ["/w"], "sentences": ["Cannot reach the network."]},
        "notSandboxed": null, "unconfined": false, "unconfinedNote": null, "notRememberedNote": null,
        "summary": "Read a",
    })
}

/// A command's card draws its directory, its writes and each step's file by their spellings for
/// a person, its plan only where it reads otherwise than the line, and what confines it or the
/// sentence saying nothing does.
#[test]
fn a_command_card_draws_the_spelled_paths_and_what_confines_it() {
    let Some(CardBody::Run(card)) = card_body("run", run()) else {
        unreachable!("no command card");
    };
    assert_eq!(crate::text::joined(&card.directory), "/w");
    assert_eq!(crate::text::joined(&card.writes[0]), "/w/out");
    assert_eq!(
        crate::text::joined(&card.stages[0].runs),
        "\"/usr/bin/ca\\u{202e}t\""
    );
    assert!(card.plan.is_none() && card.releases_private);
    // The card says the line carries a value the person registered as private.
    assert!(card.private_value);
    assert!(
        matches!(&card.confinement, Ok(confined) if crate::text::joined(&confined.directories[0]) == "/w")
    );
    let mut planned = run();
    planned["plan"] = json!("cat ./a");
    planned["confinement"] = Value::Null;
    planned["notSandboxed"] = json!("Nothing confines this command.");
    let Some(CardBody::Run(card)) = card_body("run", planned) else {
        unreachable!("no command card");
    };
    assert_eq!(
        card.plan.map(|plan| crate::text::joined(&plan)),
        Some("cat ./a".to_owned())
    );
    assert!(
        matches!(&card.confinement, Err(sentence) if crate::text::joined(sentence) == "Nothing confines this command.")
    );
}

/// A fetch's card draws the host a yes agrees to talk to apart from the address as sent.
#[test]
fn a_fetch_card_draws_the_host_apart_from_the_address() {
    let data = json!({
        "request": 1, "url": "https://docs.example.dev@releases.example.net/2.4",
        "host": "releases.example.net", "redirectedFrom": null, "maySession": true,
        "privateValue": true, "ambient": [], "summary": "Fetch a page",
    });
    let Some(CardBody::Fetch(card)) = card_body("fetch", data) else {
        unreachable!("no fetch card");
    };
    assert_eq!(crate::text::joined(&card.host), "releases.example.net");
    assert_eq!(
        crate::text::joined(&card.url),
        "https://docs.example.dev@releases.example.net/2.4"
    );
    assert!(card.may_session);
    // The card says the address carries a value the person registered as private.
    assert!(card.private_value);
}

/// The agent's questions keep their choices by the index an answer names, with every word marked.
#[test]
fn a_question_card_keeps_its_choices_and_marks_their_words() {
    let data = json!({"request": 1, "prompts": [{
        "header": "Bra\u{202E}nch", "question": "Which?", "multiple": true, "key": "b",
        "place": "Question 1 of 1", "last": true,
        "rows": [{"index": 4, "label": "main\u{200B}", "detail": null}],
    }]});
    let Some(CardBody::Ask(card)) = card_body("ask", data) else {
        unreachable!("no question card");
    };
    let prompt = &card.prompts[0];
    assert!(prompt.multiple && prompt.last);
    assert_eq!(prompt.choices[0].index, 4);
    assert_eq!(marked(&prompt.header), ["\u{2039}U+202E\u{203A}"]);
    assert_eq!(marked(&prompt.choices[0].label), ["\u{2039}U+200B\u{203A}"]);
}

/// The trust card says where a yes is kept by its spelling, and that it is not kept where the
/// host keeps none.
#[test]
fn the_trust_card_says_where_a_yes_is_kept() {
    let all = answers();
    for (keeping, kept) in [(json!("/state/k.jsonl"), true), (Value::Null, false)] {
        let trust = json!({"directory": "/held", "shownDirectory": "/w", "keeping": keeping, "shownKeeping": keeping, "confinedLines": null});
        let here = Context {
            trust: Some(&trust),
            ..context(&all)
        };
        let card = screens::chat(
            &view(Status::AwaitingTrust, None, &[]),
            &Local::new(),
            &here,
        )
        .card;
        assert!(
            matches!(&card, Some(card) if matches!(&card.body, CardBody::Trust(trust)
            if crate::text::joined(&trust.directory) == "/w" && trust.keeping.is_some() == kept))
        );
    }
}

/// A question of a kind a phone has no card for is not offered to answer: today because the view
/// says only a local client may answer it, and still where the view and the connection would let
/// it be answered.
#[test]
fn a_kind_with_no_card_on_the_phone_offers_no_answer() {
    let mut kinds = answers();
    kinds.push("host".into());
    let rows = waiting_rows();
    let real = pending("host", json!({"request": 1, "hosts": ["registry.example"]}));
    let card = screens::chat(
        &view(Status::Waiting, Some(&real), &rows),
        &Local::new(),
        &context(&kinds),
    )
    .card;
    assert!(matches!(&card, Some(card) if !card.answers.offered
        && matches!(card.body, CardBody::NotHere { why: NotHere::NotThisDevice, .. })));
    let mut waiting = pending("host", json!({"request": 1, "hosts": ["registry.example"]}));
    waiting.supported = true;
    let card = screens::chat(
        &view(Status::Waiting, Some(&waiting), &rows),
        &Local::new(),
        &context(&kinds),
    )
    .card;
    assert!(matches!(&card, Some(card) if !card.answers.offered
        && matches!(card.body, CardBody::NotHere { why: NotHere::NotThisDevice, way_out: WayOut::CancelTheTurn, .. })));
}

// ---------------------------------------------------------------- the fixtures

/// The fixtures the apps' screenshot tests draw hold the chat screen with every kind of card,
/// every reason a card offers no answer, a card whose answers are offered and held back, a card
/// read to its end and one not, the agent's questions chosen and typed, every composer control
/// and every note above the composer, each under a name of its own.
#[test]
fn the_fixtures_hold_every_state_of_the_card_and_the_composer() {
    let fixtures = crate::fixtures::fixtures();
    let mut names: Vec<_> = fixtures.iter().map(|fixture| fixture.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), fixtures.len(), "two fixtures share a name");
    let card = |test: &dyn Fn(&crate::screens::Card) -> bool| {
        fixtures
            .iter()
            .any(|fixture| fixture.chat.card.as_ref().is_some_and(test))
    };
    for (what, held) in [
        (
            "trust",
            card(&|card| matches!(card.body, CardBody::Trust(_))),
        ),
        (
            "write",
            card(&|card| matches!(card.body, CardBody::Write(_))),
        ),
        ("run", card(&|card| matches!(card.body, CardBody::Run(_)))),
        (
            "fetch",
            card(&|card| matches!(card.body, CardBody::Fetch(_))),
        ),
        ("ask", card(&|card| matches!(card.body, CardBody::Ask(_)))),
        (
            "held back",
            card(&|card| card.answers.offered && !card.answers.enabled),
        ),
        (
            "unread",
            card(&|card| card.answers.enabled && !card.answers.yes_enabled),
        ),
        (
            "read",
            card(&|card| card.answers.after_reading && card.answers.yes_enabled),
        ),
        (
            "chosen",
            card(
                &|card| matches!(&card.body, CardBody::Ask(ask) if matches!(ask.prompts[0].answer, crate::local::PromptAnswer::Chosen(_))),
            ),
        ),
        (
            "typed",
            card(
                &|card| matches!(&card.body, CardBody::Ask(ask) if matches!(ask.prompts[0].answer, crate::local::PromptAnswer::Typed(_))),
            ),
        ),
    ] {
        assert!(held, "no fixture of a {what} card");
    }
    for why in [
        NotHere::Unreadable,
        NotHere::TrustUnreadable,
        NotHere::NotThisDevice,
        NotHere::OnTheComputer,
    ] {
        assert!(
            card(&|card| matches!(card.body, CardBody::NotHere { why: w, .. } if w == why)),
            "no fixture of {why:?}"
        );
    }
    for control in [Control::Send, Control::Cancel, Control::NotOffered] {
        assert!(
            fixtures
                .iter()
                .any(|fixture| fixture.chat.composer.control == control),
            "no fixture of {control:?}"
        );
    }
    let notes: Vec<Note> = vec![
        Note::Ended(EndReason::Detached),
        Note::Ended(EndReason::ConnectionLost),
        Note::Ended(EndReason::SequenceGap),
        Note::Ended(EndReason::ProtocolError),
        Note::AnswerTrust,
        Note::TrustOnTheComputer,
        Note::WatchOnly,
        Note::Stopped,
        Note::Problem(Problem::stopped("s1")),
        Note::Problem(Problem::KeptOut),
        Note::Problem(Problem::PastCeilingAtStart),
        Note::Problem(Problem::NotWaiting),
        Note::Problem(Problem::TurnRunning),
        Note::Problem(Problem::refused("not_allowed")),
        Note::Problem(Problem::not_sent("the answers are not a JSON array")),
        Note::Problem(Problem::NothingStopped),
        Note::Problem(Problem::Failed),
    ];
    for note in notes {
        assert!(
            fixtures
                .iter()
                .any(|fixture| fixture.chat.composer.note.as_ref() == Some(&note)),
            "no fixture of {note:?}"
        );
    }
}

// ---------------------------------------------------------------- reading and answering a card

/// A yes waits until the card of its request has been read to its end, which the platform reports,
/// and a no never waits. Reading one card does not count for the next request's.
#[test]
fn a_yes_waits_until_its_card_is_read_to_the_end_and_a_no_never_waits() {
    let all = answers();
    let rows = waiting_rows();
    let waiting = pending("confirm", write());
    let at = view(Status::Waiting, Some(&waiting), &rows);
    let answers_of = |local: &Local| {
        screens::chat(&at, local, &context(&all))
            .card
            .map(|card| card.answers)
    };
    let mut local = Local::new();
    assert!(
        matches!(answers_of(&local), Some(answers) if answers.enabled && !answers.yes_enabled && answers.after_reading)
    );
    local.read_to_end(1);
    assert!(matches!(answers_of(&local), Some(answers) if answers.enabled && answers.yes_enabled));
    local.read_to_end(2);
    assert!(matches!(answers_of(&local), Some(answers) if !answers.yes_enabled));
    local.read_to_end(1);
    local.start_reply(Some(2), Some(Decision::Approved));
    assert!(
        matches!(answers_of(&local), Some(answers) if !answers.enabled && !answers.yes_enabled)
    );
    let asked = pending("ask", ask());
    let card = screens::chat(
        &view(Status::Waiting, Some(&asked), &rows),
        &Local::new(),
        &context(&all),
    )
    .card;
    // The agent's questions have no reading to wait for, and their yes waits for an answer.
    assert!(
        matches!(card, Some(card) if !card.answers.yes_enabled && card.answers.enabled && !card.answers.after_reading)
    );
    let mut answering = Local::new();
    answering.choose(1, 1, 0, 1, false);
    let card = screens::chat(
        &view(Status::Waiting, Some(&asked), &rows),
        &answering,
        &context(&all),
    )
    .card;
    assert!(matches!(card, Some(card) if card.answers.yes_enabled && !card.answers.after_reading));
}

fn two_questions() -> Value {
    json!({"request": 1, "prompts": [
        {"header": "Branch", "question": "Which?", "multiple": false, "key": "same", "place": null, "last": false,
         "rows": [{"index": 0, "label": "main", "detail": null}, {"index": 1, "label": "fix", "detail": null}]},
        {"header": "Files", "question": "Which?", "multiple": true, "key": "same", "place": null, "last": true,
         "rows": [{"index": 0, "label": "a.rs", "detail": null}, {"index": 1, "label": "b.rs", "detail": null}]},
    ]})
}

fn prompt_answers(at: &View<'_>, local: &Local, all: &[String]) -> Vec<crate::local::PromptAnswer> {
    match screens::chat(at, local, &context(all))
        .card
        .map(|card| card.body)
    {
        Some(CardBody::Ask(card)) => card
            .prompts
            .into_iter()
            .map(|prompt| prompt.answer)
            .collect(),
        _ => Vec::new(),
    }
}

/// The agent's questions keep an answer for each by its place, not its key. Choosing drops typed
/// text and typing drops the choices, so what the card shows is what is sent. A question of one
/// choice holds the last taken and one of several takes and drops each. Nothing is sent until some
/// question has an answer, and declining sends `null` for every question.
#[test]
fn what_a_question_card_shows_is_what_is_sent() {
    use crate::local::PromptAnswer;
    let all = answers();
    let rows = waiting_rows();
    let asked = pending("ask", two_questions());
    let at = view(Status::Waiting, Some(&asked), &rows);
    let mut local = Local::new();
    assert!(screens::answers_to_send(&at, &local, 1).is_none());
    assert!(
        matches!(screens::chat(&at, &local, &context(&all)).card.map(|card| card.body),
        Some(CardBody::Ask(card)) if !card.answered)
    );
    screens::choose(&at, &mut local, 1, 0, 0);
    screens::choose(&at, &mut local, 1, 0, 1);
    screens::choose(&at, &mut local, 1, 1, 0);
    screens::choose(&at, &mut local, 1, 1, 1);
    screens::choose(&at, &mut local, 1, 1, 0);
    assert_eq!(
        prompt_answers(&at, &local, &all),
        [PromptAnswer::Chosen(vec![1]), PromptAnswer::Chosen(vec![1])]
    );
    assert_eq!(
        screens::answers_to_send(&at, &local, 1),
        Some(vec![json!({"chosen": [1]}), json!({"chosen": [1]})])
    );
    screens::type_answer(&at, &mut local, 1, 1, "  Keep it short ".into());
    assert_eq!(
        screens::answers_to_send(&at, &local, 1),
        Some(vec![
            json!({"chosen": [1]}),
            json!({"typed": "Keep it short"})
        ])
    );
    screens::choose(&at, &mut local, 1, 1, 0);
    assert_eq!(
        prompt_answers(&at, &local, &all)[1],
        PromptAnswer::Chosen(vec![0])
    );
    screens::type_answer(&at, &mut local, 1, 0, "   ".into());
    assert_eq!(
        prompt_answers(&at, &local, &all)[0],
        PromptAnswer::Chosen(vec![1])
    );
    assert!(
        matches!(screens::chat(&at, &local, &context(&all)).card.map(|card| card.body),
        Some(CardBody::Ask(card)) if card.answered)
    );
    assert_eq!(
        screens::declined(&at, 1),
        Some(vec![Value::Null, Value::Null])
    );
}

/// A choice the question does not offer, a question the card does not have, and a request that is
/// not the one waiting change nothing, and a new request starts with no answer.
#[test]
fn a_question_card_takes_only_its_own_choices_and_a_new_request_starts_fresh() {
    let all = answers();
    let rows = waiting_rows();
    let asked = pending("ask", two_questions());
    let at = view(Status::Waiting, Some(&asked), &rows);
    let mut local = Local::new();
    screens::choose(&at, &mut local, 1, 0, 7);
    screens::choose(&at, &mut local, 1, 5, 0);
    screens::choose(&at, &mut local, 2, 0, 0);
    screens::type_answer(&at, &mut local, 2, 0, "elsewhere".into());
    assert!(screens::answers_to_send(&at, &local, 1).is_none());
    screens::choose(&at, &mut local, 1, 0, 0);
    let mut next = two_questions();
    next["request"] = json!(2);
    let mut later = pending("ask", next);
    later.request = 2;
    let at = view(Status::Waiting, Some(&later), &rows);
    assert!(screens::answers_to_send(&at, &local, 2).is_none());
    assert!(
        prompt_answers(&at, &local, &all)
            .iter()
            .all(|answer| *answer == crate::local::PromptAnswer::None)
    );
}

// ---------------------------------------------------------------- the sessions drawer

use crate::drawer::{Arrival, Drawer};

fn listed(ids: &[&str]) -> Vec<Summary> {
    ids.iter()
        .map(|id| summary(id, Status::Idle, false, false))
        .collect()
}

fn ids(listing: &Listing) -> Vec<String> {
    match listing {
        Listing::Listed(list) | Listing::Failed(Some(list)) => {
            list.iter().map(|summary| summary.id.clone()).collect()
        }
        _ => Vec::new(),
    }
}

/// A list answer older than the one shown is not shown, whichever finishes first. A newer request
/// that fails leaves an older answer to be shown, marked as stale, and a newer answer that
/// arrives clears the mark.
#[test]
fn a_list_answer_older_than_the_one_shown_is_not_shown_and_a_newer_failure_marks_it_stale() {
    let mut drawer = Drawer::new(None);
    assert_eq!(drawer.listing(), Listing::Asking);
    let (first, second) = (drawer.ask(), drawer.ask());
    drawer.listed(second, Ok(Some(listed(&["a"]))));
    drawer.listed(first, Ok(Some(Vec::new())));
    assert_eq!(ids(&drawer.listing()), ["a"]);

    let mut drawer = Drawer::new(None);
    let (first, second) = (drawer.ask(), drawer.ask());
    drawer.listed(second, Err(()));
    assert_eq!(drawer.listing(), Listing::Failed(None));
    drawer.listed(first, Ok(Some(listed(&["a"]))));
    assert!(matches!(drawer.listing(), Listing::Failed(Some(_))));
    assert_eq!(ids(&drawer.listing()), ["a"]);
    let third = drawer.ask();
    drawer.listed(third, Ok(Some(listed(&["a", "b"]))));
    assert!(matches!(drawer.listing(), Listing::Listed(list) if list.len() == 2));
    let fourth = drawer.ask();
    drawer.listed(fourth, Ok(None));
    assert_eq!(drawer.listing(), Listing::NotKept);
}

/// Only the newest pick puts a session on screen: one opened or made for an earlier pick that
/// arrives late is dropped, and stays open on the host. Picking the session on screen opens
/// nothing, keeps it on screen over a pick still opening, and clears what the drawer said.
#[test]
fn only_the_newest_pick_goes_on_screen_and_a_late_one_is_dropped() {
    let mut drawer = Drawer::new(Some("new-1".into()));
    let Some(making) = drawer.new_session(false) else {
        unreachable!("no session to make");
    };
    let Some(opening) = drawer.pick("a") else {
        unreachable!("no session to open");
    };
    assert_eq!(drawer.arrived(opening, Ok("a".into())), Arrival::Shown);
    assert_eq!(drawer.arrived(making, Ok("new-2".into())), Arrival::Dropped);
    assert_eq!(drawer.current(), Some("a"));

    let Some(opening) = drawer.pick("b") else {
        unreachable!("no session to open");
    };
    assert_eq!(drawer.pick("a"), None);
    assert_eq!(drawer.arrived(opening, Ok("b".into())), Arrival::Dropped);
    assert_eq!(drawer.current(), Some("a"));
}

/// A session that cannot be opened is said in the drawer and leaves the one on screen, and the
/// drawer stops saying so once it is opened again or another pick is made. A new session on a
/// fresh one only closes the drawer.
#[test]
fn a_failed_open_is_said_until_the_drawer_opens_and_a_fresh_session_is_not_made_twice() {
    let mut drawer = Drawer::new(Some("a".into()));
    let Some(opening) = drawer.pick("b") else {
        unreachable!("no session to open");
    };
    assert_eq!(
        drawer.arrived(opening, Err(Problem::Failed)),
        Arrival::Failed
    );
    assert_eq!(drawer.current(), Some("a"));
    assert_eq!(drawer.problem(), Some(&Problem::Failed));
    let all = answers();
    let screen = screens::sessions(
        &drawer.listing(),
        drawer.current(),
        drawer.problem(),
        &[],
        &all,
    );
    assert_eq!(screen.problem, Some(Problem::Failed));
    drawer.opened();
    assert_eq!(drawer.problem(), None);
    let Some(again) = drawer.pick("b") else {
        unreachable!("no session to open");
    };
    drawer.arrived(again, Err(Problem::Failed));
    assert_eq!(drawer.pick("a"), None);
    assert_eq!(drawer.problem(), None);
    assert_eq!(drawer.new_session(true), None);
    assert!(drawer.new_session(false).is_some());
}

/// A session the phone holds is listed as its live view says: its status, whether a question
/// waits, whether the view ended, and its first prompt where the list has none.
#[test]
fn a_held_session_is_listed_as_its_view_says() {
    let rows = waiting_rows();
    let waiting = pending("confirm", write());
    let mut summary = Summary {
        id: "s1".into(),
        first_prompt: None,
        workspace: None,
        status: Status::Idle,
        waiting: false,
        ended: false,
        stopped: false,
    };
    summary.follow(&view(Status::Waiting, Some(&waiting), &rows));
    assert_eq!(
        (summary.status, summary.waiting, summary.ended),
        (Status::Waiting, true, false)
    );
    assert_eq!(summary.first_prompt.as_deref(), Some("fix it"));
    let mut ended = view(Status::Running, None, &rows);
    ended.ended = Some(EndReason::ConnectionLost);
    summary.follow(&ended);
    assert!(!summary.ended && !summary.waiting);
    ended.ended = Some(EndReason::Detached);
    summary.follow(&ended);
    assert!(summary.ended && !summary.waiting);
}

/// An answer is checked against the card on screen when it is made: none works in the background,
/// while another answer is in flight, for a request that is not the card's, or for a card this
/// connection may not answer, and a yes waits for the card to be read to its end where it must.
#[test]
fn an_answer_is_checked_against_the_card_when_it_is_made() {
    use Answering::{HeldBack, May, NotWaiting};
    let all = answers();
    let only_asks = vec!["ask".to_owned()];
    let none: Vec<String> = Vec::new();
    let rows = waiting_rows();
    let waiting = pending("confirm", write());
    let at = view(Status::Waiting, Some(&waiting), &rows);
    let check = |local: &Local, answers: &[String], request: Option<u64>, yes: bool| {
        screens::answering(&at, local, &context(answers), request, yes)
    };
    let mut local = Local::new();
    assert_eq!(check(&local, &all, Some(1), false), May);
    assert_eq!(
        check(&local, &all, Some(1), true),
        HeldBack,
        "a yes before the card was read"
    );
    local.read_to_end(1);
    assert_eq!(check(&local, &all, Some(1), true), May);
    assert_eq!(check(&local, &all, Some(2), false), NotWaiting);
    assert_eq!(check(&local, &all, None, false), NotWaiting);
    assert_eq!(check(&local, &only_asks, Some(1), false), HeldBack);
    assert_eq!(check(&local, &none, Some(1), false), HeldBack);
    local.set_foreground(false);
    assert_eq!(
        check(&local, &all, Some(1), false),
        HeldBack,
        "an answer from the background"
    );
    local.set_foreground(true);
    local.start_reply(Some(2), Some(Decision::Rejected));
    assert_eq!(
        check(&local, &all, Some(1), false),
        HeldBack,
        "a second answer in flight"
    );
    let trust = json!({"directory": "/w", "shownDirectory": "/w", "keeping": null, "shownKeeping": null, "confinedLines": null});
    let here = Context {
        trust: Some(&trust),
        ..context(&all)
    };
    let starting = view(Status::AwaitingTrust, None, &[]);
    assert_eq!(
        screens::answering(&starting, &Local::new(), &here, None, true),
        May
    );
    assert_eq!(
        screens::answering(&starting, &Local::new(), &here, Some(1), true),
        NotWaiting
    );
    // A readable trust question, to a connection whose grant does not include `trust`, is not
    // offered, and answering it is held back.
    let without: Vec<String> = all
        .iter()
        .filter(|kind| kind.as_str() != "trust")
        .cloned()
        .collect();
    let no_grant = Context {
        trust: Some(&trust),
        ..context(&without)
    };
    assert_eq!(
        screens::answering(&starting, &Local::new(), &no_grant, None, true),
        HeldBack
    );
    let chat = screens::chat(&starting, &Local::new(), &no_grant);
    let Some(card) = chat.card else {
        unreachable!("a card that says why");
    };
    assert!(!card.answers.offered && !card.answers.enabled);
    assert!(matches!(card.body, CardBody::NotHere { .. }));
}

/// A session whose rows the view all left out has something in it, so it is not fresh.
#[test]
fn a_session_with_every_row_left_out_is_not_fresh() {
    let all = answers();
    let mut trimmed = view(Status::Idle, None, &[]);
    trimmed.omitted = 12;
    assert!(!screens::chat(&trimmed, &Local::new(), &context(&all)).fresh);
}

/// A session whose view has ended is not listed as waiting for an answer, though the view keeps
/// its last question, so its row and its chat screen agree that nothing can be answered.
#[test]
fn an_ended_session_is_not_listed_as_waiting_for_an_answer() {
    let rows = waiting_rows();
    let waiting = pending("confirm", write());
    let mut summary = summary("s1", Status::Idle, true, false);
    let mut ended = view(Status::Waiting, Some(&waiting), &rows);
    ended.ended = Some(EndReason::SequenceGap);
    summary.follow(&ended);
    assert!(!summary.ended && !summary.waiting);
    // The lost view's last status does not replace the one the host's list gave.
    assert_eq!(summary.status, Status::Idle);
    ended.ended = Some(EndReason::Detached);
    summary.follow(&ended);
    assert!(summary.ended && !summary.waiting);
}

/// After an answer to a question and a cancel that stops the turn, the question reads the same
/// whichever reply comes back first: as what the person tapped where the host took the answer, as
/// rejected where it refused it or the answer's outcome is unknown and the question still waited,
/// and as neither where the outcome is unknown and the cancel may be what resolved the question.
#[test]
fn a_question_reads_the_same_whichever_reply_comes_first() {
    use Decision::{Approved, Rejected};
    let unknown = || Ended::Unknown(Problem::Failed);
    let refused = || Ended::Refused(Problem::NotWaiting);
    let cases = [
        (Some(Approved), Ended::Done, false, Some(Approved)),
        (None, Ended::Done, false, None),
        (Some(Approved), refused(), false, Some(Rejected)),
        (None, refused(), false, Some(Rejected)),
        (Some(Approved), unknown(), false, None),
        (None, unknown(), false, None),
        (Some(Approved), unknown(), true, Some(Rejected)),
        (None, unknown(), true, Some(Rejected)),
    ];
    for (tapped, ended, still_waiting, expected) in cases {
        let mut answer_first = Local::new();
        answer_first.start_reply(Some(2), tapped);
        answer_first.start_cancel();
        answer_first.end_reply(Some(2), ended.clone(), still_waiting);
        answer_first.end_cancel(Some(2), Ok(true));
        let mut cancel_first = Local::new();
        cancel_first.start_reply(Some(2), tapped);
        cancel_first.start_cancel();
        cancel_first.end_cancel(Some(2), Ok(true));
        cancel_first.end_reply(Some(2), ended.clone(), still_waiting);
        for (order, local) in [
            ("answer first", &answer_first),
            ("cancel first", &cancel_first),
        ] {
            assert_eq!(
                local.decision(2),
                expected,
                "{tapped:?} ended {ended:?}, still waiting {still_waiting}, {order}"
            );
        }
    }
}

/// An answer in flight keeps what was tapped when a cancel stops the turn, one begun while the
/// cancel is out is left to its answer, and a question with no answer is rejected at once.
#[test]
fn a_cancel_leaves_an_answer_in_flight_and_rejects_a_question_with_none() {
    let mut local = Local::new();
    local.start_reply(Some(2), Some(Decision::Approved));
    local.start_cancel();
    local.end_cancel(Some(2), Ok(true));
    assert_eq!(local.decision(2), Some(Decision::Approved));
    local.end_reply(Some(2), Ended::Done, false);
    assert_eq!(local.decision(2), Some(Decision::Approved));

    let mut local = Local::new();
    local.start_cancel();
    local.start_reply(Some(2), Some(Decision::Approved));
    local.end_cancel(Some(2), Ok(true));
    local.end_reply(Some(2), Ended::Done, false);
    assert_eq!(local.decision(2), Some(Decision::Approved));

    let mut local = Local::new();
    local.start_cancel();
    local.end_cancel(Some(2), Ok(true));
    assert_eq!(local.decision(2), Some(Decision::Rejected));
}

/// An earlier answer of unknown outcome, ended with the question still waiting, does not keep it
/// from a later cancel, whether or not an earlier cancel failed in between.
#[test]
fn an_earlier_unknown_answer_does_not_keep_a_question_from_a_later_cancel() {
    for held in [Some(Decision::Approved), None] {
        let mut local = Local::new();
        local.start_reply(Some(2), held);
        local.start_cancel();
        local.end_reply(Some(2), Ended::Unknown(Problem::Failed), true);
        local.end_cancel(Some(2), Err(Ended::Unknown(Problem::Failed)));
        assert_eq!(local.decision(2), None, "nothing stopped yet");
        local.start_cancel();
        local.end_cancel(Some(2), Ok(true));
        assert_eq!(local.decision(2), Some(Decision::Rejected));
    }
}

/// An answer of unknown outcome that ended while a cancel was out reads as neither approved nor
/// rejected only while that cancel is out. Once the cancel did not stop the turn, the question was
/// resolved by the answer, so it reads as what was tapped.
#[test]
fn a_cancel_that_stopped_nothing_leaves_an_unknown_answer_as_it_was() {
    let mut local = Local::new();
    local.start_reply(Some(2), Some(Decision::Approved));
    local.start_cancel();
    local.end_reply(Some(2), Ended::Unknown(Problem::Failed), false);
    assert_eq!(local.decision(2), None, "while the cancel is out");
    local.end_cancel(Some(2), Ok(false));
    assert_eq!(local.decision(2), Some(Decision::Approved));
}

/// A cancel of unknown outcome may have resolved the question as much as one that stopped the turn,
/// so an approval of unknown outcome reads as neither approved nor rejected after it, whichever
/// reply comes back first. A cancel the host refused did not, so the approval reads as tapped.
#[test]
fn a_cancel_of_unknown_outcome_may_have_resolved_an_unknown_answer() {
    let unknown = || Ended::Unknown(Problem::Failed);
    for (cancel_ended, expected) in [
        (Err(unknown()), None),
        (
            Err(Ended::Refused(Problem::Failed)),
            Some(Decision::Approved),
        ),
    ] {
        let mut answer_first = Local::new();
        answer_first.start_reply(Some(2), Some(Decision::Approved));
        answer_first.start_cancel();
        answer_first.end_reply(Some(2), unknown(), false);
        answer_first.end_cancel(Some(2), cancel_ended.clone());
        let mut cancel_first = Local::new();
        cancel_first.start_reply(Some(2), Some(Decision::Approved));
        cancel_first.start_cancel();
        cancel_first.end_cancel(Some(2), cancel_ended.clone());
        cancel_first.end_reply(Some(2), unknown(), false);
        for (order, local) in [
            ("answer first", &answer_first),
            ("cancel first", &cancel_first),
        ] {
            assert_eq!(
                local.decision(2),
                expected,
                "cancel ended {cancel_ended:?}, {order}"
            );
        }
    }
}

/// A cancel changes only what the answers that met it read as. A later cancel, in another turn,
/// leaves an earlier question as it was.
#[test]
fn a_later_cancel_leaves_an_earlier_question_as_it_was() {
    let mut local = Local::new();
    local.start_reply(Some(2), Some(Decision::Approved));
    local.start_cancel();
    local.end_reply(Some(2), Ended::Unknown(Problem::Failed), false);
    local.end_cancel(Some(2), Ok(false));
    assert_eq!(local.decision(2), Some(Decision::Approved));
    local.start_cancel();
    assert_eq!(
        local.decision(2),
        Some(Decision::Approved),
        "an unrelated cancel changed an earlier question"
    );
}

/// A cancel sent while no question waited still meets the question that came up and was answered
/// while it was out, in either order of the replies, so a cancel that stopped the turn does not
/// leave that answer reading as approved.
#[test]
fn a_cancel_meets_a_question_answered_while_it_was_out() {
    let unknown = || Ended::Unknown(Problem::Failed);
    let refused = || Ended::Refused(Problem::NotWaiting);
    for (ended, resolved, expected) in [
        (unknown(), true, None),
        (unknown(), false, Some(Decision::Rejected)),
        (refused(), true, Some(Decision::Rejected)),
    ] {
        // The answer's reply comes first, then the cancel's.
        let mut local = Local::new();
        local.start_cancel();
        local.start_reply(Some(5), Some(Decision::Approved));
        local.end_reply(Some(5), ended.clone(), !resolved);
        local.end_cancel(None, Ok(true));
        assert_eq!(local.decision(5), expected, "answer first");
        // The cancel's reply comes first.
        let mut local = Local::new();
        local.start_cancel();
        local.start_reply(Some(5), Some(Decision::Approved));
        local.end_cancel(None, Ok(true));
        local.end_reply(Some(5), ended, !resolved);
        assert_eq!(local.decision(5), expected, "cancel first");
    }
}

/// An answer the platform gave up may still be sent by the client, and its outcome never comes
/// back, so a cancel that stops the turn does not read the question as rejected: it reads as
/// neither approved nor rejected.
#[test]
fn a_given_up_answer_is_not_rejected_by_a_cancel() {
    let mut local = Local::new();
    local.start_reply(Some(2), Some(Decision::Approved));
    local.end_reply(Some(2), Ended::Unknown(Problem::Failed), true);
    local.gave_up(Some(2), 7);
    local.start_cancel();
    local.end_cancel(Some(2), Ok(true));
    assert_eq!(local.decision(2), None);
}

/// A cancel does not meet a question whose answer began before it was sent: the view never runs
/// ahead of the host, so the cancel cannot have resolved that question, and a refusal of the
/// answer is not a rejection by the cancel.
#[test]
fn a_cancel_does_not_meet_an_answer_begun_before_it_was_sent() {
    let refused = || Ended::Refused(Problem::NotWaiting);
    // The answer's reply comes first.
    let mut local = Local::new();
    local.start_reply(Some(1), Some(Decision::Approved));
    local.start_cancel();
    local.end_reply(Some(1), refused(), false);
    local.end_cancel(Some(2), Ok(true));
    assert_eq!(local.decision(1), None);
    // The cancel's reply comes first.
    let mut local = Local::new();
    local.start_reply(Some(1), Some(Decision::Approved));
    local.start_cancel();
    local.end_cancel(Some(2), Ok(true));
    local.end_reply(Some(1), refused(), false);
    assert_eq!(local.decision(1), None);
}

/// An answer given up after the view showed its question resolved reads as an answer of unknown
/// outcome does, as what was tapped where no cancel may have resolved it.
#[test]
fn an_answer_given_up_after_its_question_resolved_reads_as_tapped() {
    let mut local = Local::new();
    local.start_reply(Some(2), Some(Decision::Approved));
    local.end_reply(Some(2), Ended::Unknown(Problem::Failed), false);
    local.gave_up(None, 7);
    assert_eq!(local.decision(2), Some(Decision::Approved));
}

/// A refusal's code and the client's reason are text the host sent, so each is one line with a
/// mark for each character that could hide or reorder it, chosen here and not by the platform.
#[test]
fn a_refusals_code_and_the_clients_reason_mark_hidden_characters() {
    for problem in [
        Problem::refused("for\u{202e}bidden"),
        Problem::not_sent("a\nquestion\u{200b}"),
    ] {
        let (Problem::Refused { code: runs } | Problem::NotSent { detail: runs }) = problem else {
            unreachable!("a text problem");
        };
        assert!(runs.iter().any(|run| run.escaped));
        assert!(
            runs.iter()
                .filter(|run| !run.escaped)
                .all(|run| !run.text.contains(['\u{202e}', '\u{200b}', '\n']))
        );
    }
    assert_eq!(
        Problem::refused("forbidden"),
        Problem::Refused {
            code: vec![crate::text::Segment {
                text: "forbidden".into(),
                escaped: false
            }]
        }
    );
}

// ---------------------------------------------------------------- a session the host stopped

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

/// A phone the host stopped for a session is told so at the head, with what went past in plain
/// words and what to type on the computer. Its message box and Send do not work and say why, and
/// no card, Close or suggestion is offered, since the host sends nothing more of the session.
#[test]
fn a_stopped_session_says_so_and_offers_nothing_to_act_on() {
    use crate::stopped::{Stopped, Went};
    let all = answers();
    let rows = waiting_rows();
    let waiting = pending("confirm", write());
    let went = names(&["the trusted paths", "the sandbox mode"]);
    let mut stopped = view(Status::Waiting, Some(&waiting), &rows);
    stopped.stopped = Some(&went);
    let here = Context {
        session: Some("s1"),
        ..context(&all)
    };
    let chat = screens::chat(&stopped, &Local::new(), &here);
    let Some(Stopped {
        went: said,
        session,
    }) = chat.stopped
    else {
        unreachable!("the stop was not shown");
    };
    assert_eq!(said, [Went::TrustedPaths, Went::SandboxMode]);
    assert_eq!(
        session.as_deref().map(crate::text::joined),
        Some("s1".to_owned())
    );
    assert!(chat.card.is_none(), "a stopped session offers a card");
    let mut running = view(Status::Running, None, &rows);
    running.stopped = Some(&went);
    let running = screens::chat(&running, &Local::new(), &here);
    assert!(!running.working, "a stopped session says it is working");
    assert_eq!(running.composer.control, Control::Send);
    assert!(!chat.close, "a stopped session offers Close");
    assert_eq!(chat.composer.control, Control::Send);
    assert!(!chat.composer.editable && !chat.composer.can_send);
    assert_eq!(chat.composer.note, Some(Note::Stopped));
    assert_eq!(
        screens::answering(&stopped, &Local::new(), &here, Some(1), true),
        Answering::NotWaiting
    );
    // The tap's problem is not said over the stop.
    let mut tapped = Local::new();
    tapped.report(Problem::NotWaiting);
    assert_eq!(
        screens::chat(&stopped, &tapped, &here).composer.note,
        Some(Note::Stopped)
    );
    // Sessions that are not stopped are as before.
    let ordinary = screens::chat(&view(Status::Idle, None, &rows), &Local::new(), &here);
    assert!(ordinary.stopped.is_none() && ordinary.composer.editable);
    // An empty session offers no suggestion while stopped.
    let mut empty = view(Status::Idle, None, &[]);
    assert!(screens::chat(&empty, &Local::new(), &here).suggestions);
    empty.stopped = Some(&went);
    assert!(!screens::chat(&empty, &Local::new(), &here).suggestions);
}

/// The stop reads whatever the host names, once each in the order named: a name this phone does not
/// know, or none at all, is said as something the computer did not approve for this phone.
#[test]
fn what_went_past_is_read_once_each_and_a_name_not_known_says_so() {
    use crate::stopped::{Stopped, Went};
    for (given, expected) in [
        (
            names(&["the sandbox mode", "the trusted paths", "the sandbox mode"]),
            vec![Went::SandboxMode, Went::TrustedPaths],
        ),
        (
            names(&["the trusted paths", "a field a later host adds"]),
            vec![Went::TrustedPaths, Went::Unknown],
        ),
        (names(&["a", "b"]), vec![Went::Unknown]),
        (names(&[]), vec![Went::Unknown]),
    ] {
        assert_eq!(Stopped::of(&given, None).went, expected, "{given:?}");
    }
}

/// Each name the host gives a field of the scope is one the phone reads, and no two fields read the
/// same, so a field the host adds shows up here as one this phone does not yet say.
#[test]
fn every_name_the_host_gives_a_field_is_read_as_its_own() {
    use crate::stopped::Went;
    use bravebot_core::scope::Field;
    let read: Vec<Went> = Field::ALL
        .iter()
        .map(|field| Went::from_host(field.name()))
        .collect();
    assert!(!read.contains(&Went::Unknown), "{read:?}");
    for (at, went) in read.iter().enumerate() {
        assert!(!read[..at].contains(went), "{went:?} says two fields");
    }
}

/// An ended view says why it ended and shows no stop, whatever the stop was.
#[test]
fn an_ended_view_shows_no_stop() {
    let all = answers();
    let went = names(&["the trusted paths"]);
    let mut ended = view(Status::Running, None, &[]);
    ended.stopped = Some(&went);
    ended.ended = Some(EndReason::Detached);
    let chat = screens::chat(&ended, &Local::new(), &context(&all));
    assert!(chat.stopped.is_none());
    assert_eq!(chat.composer.note, Some(Note::Ended(EndReason::Detached)));
}

/// The sessions list marks a session the phone is stopped in, from the live view of a session it
/// holds, and tells the drawer again when that changes.
#[test]
fn the_list_marks_the_session_the_phone_is_stopped_in() {
    let went = names(&["the trusted paths"]);
    let mut stopped = view(Status::Idle, None, &[]);
    stopped.stopped = Some(&went);
    assert!(screens::listed(&stopped).stopped);
    assert!(!screens::listed(&view(Status::Idle, None, &[])).stopped);

    let mut held = summary("a", Status::Idle, false, false);
    held.follow(&stopped);
    assert!(held.stopped);
    held.follow(&view(Status::Idle, None, &[]));
    assert!(!held.stopped, "the stop outlived the view that said it");

    let mut other = summary("b", Status::Idle, false, false);
    other.stopped = false;
    let list = screens::sessions(
        &Listing::Listed(vec![
            Summary {
                stopped: true,
                ..summary("a", Status::Idle, false, false)
            },
            other,
        ]),
        None,
        None,
        &[],
        &answers(),
    );
    // The row says Stopped in place of the state the last view gave, which is no longer true.
    assert_eq!(
        list.rows.iter().map(|row| row.state).collect::<Vec<_>>(),
        [SessionState::Stopped, SessionState::Ready]
    );
    // A session that was closed says so, whatever else is told of it, and a stopped session
    // offers no answer to a question still in its last view.
    let closed = Summary {
        stopped: true,
        ..summary("c", Status::Idle, false, true)
    };
    let waiting = Summary {
        stopped: true,
        ..summary("d", Status::Waiting, true, false)
    };
    let list = screens::sessions(
        &Listing::Listed(vec![closed, waiting]),
        None,
        None,
        &[],
        &answers(),
    );
    assert_eq!(list.rows[0].state, SessionState::Closed);
    assert_eq!(list.rows[1].state, SessionState::Stopped);
    assert!(
        !list.rows[1].answer,
        "a stopped row marked as waiting for an answer"
    );
    let waiting_view = pending("confirm", write());
    let mut asked = view(Status::Waiting, Some(&waiting_view), &[]);
    asked.stopped = Some(&went);
    let mut held = summary("e", Status::Idle, false, false);
    held.follow(&asked);
    assert!(
        held.stopped && !held.waiting,
        "a stopped session marked as waiting for an answer"
    );
}

/// A join the host refused as stopped marks that session's row until the phone joins it, and a
/// session the host refused for a grant, or any other way, is not marked.
#[test]
fn a_join_refused_as_stopped_marks_the_row_until_it_is_joined() {
    let mut drawer = Drawer::new(None);
    let ticket = drawer.ask();
    drawer.listed(
        ticket,
        Ok(Some(vec![
            summary("a", Status::Idle, false, false),
            summary("b", Status::Idle, false, false),
        ])),
    );
    let marks = |drawer: &Drawer| match drawer.listing() {
        Listing::Listed(list) => list
            .iter()
            .map(|session| session.stopped)
            .collect::<Vec<_>>(),
        other => unreachable!("{other:?}"),
    };
    assert_eq!(marks(&drawer), [false, false]);
    drawer.stopped_in("a");
    assert_eq!(marks(&drawer), [true, false]);
    let Some(opening) = drawer.pick("a") else {
        unreachable!("no session to open");
    };
    assert_eq!(drawer.arrived(opening, Ok("a".into())), Arrival::Shown);
    assert_eq!(marks(&drawer), [false, false]);
}

/// A line about a refused action is about what the phone could do before the stop began or ended, so
/// it goes when either happens, and a stop told again leaves a later problem alone.
#[test]
fn a_problem_does_not_outlive_the_stop_it_was_said_before_or_during() {
    let mut local = Local::new();
    local.report(Problem::stopped("s1"));
    local.set_stopped(true);
    assert_eq!(
        local.problem(),
        None,
        "the problem outlived the start of the stop"
    );
    local.report(Problem::NotWaiting);
    local.set_stopped(true);
    assert_eq!(local.problem(), Some(&Problem::NotWaiting));
    local.set_stopped(false);
    assert_eq!(
        local.problem(),
        None,
        "the problem outlived the end of the stop"
    );
    local.report(Problem::TurnRunning);
    local.set_stopped(false);
    assert_eq!(local.problem(), Some(&Problem::TurnRunning));
}

/// The fixtures draw the stopped head with one thing and with many, with the name this phone does
/// not know among them, and the session to name on the computer.
#[test]
fn the_fixtures_draw_the_stopped_head_with_one_thing_and_with_many() {
    use crate::stopped::Went;
    let fixtures = crate::fixtures::fixtures();
    let stopped = |name: &str| {
        fixtures
            .iter()
            .find(|fixture| fixture.name == name)
            .and_then(|fixture| fixture.chat.stopped.clone())
            .unwrap_or_else(|| unreachable!("no stopped fixture {name}"))
    };
    assert_eq!(stopped("stopped-one-thing").went, [Went::TrustedPaths]);
    let many = stopped("stopped-many-things");
    assert_eq!(many.went.len(), 5);
    assert!(many.went.contains(&Went::Unknown));
    assert!(many.session.is_some());
}
