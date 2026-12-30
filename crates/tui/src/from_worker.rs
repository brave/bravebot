//! What the thread that owns the terminal does with a message from the thread that runs a turn, for
//! the messages that ask the person nothing.
//!
//! The loop that waits for a turn, the loop that waits for a manifest run and the tests that hold
//! what a turn leaves behind take a message into the session here, so a test runs the code a turn
//! runs.

use crate::remote_confirm::ToMain;
use crate::state::Session;

/// Take `message` into `session` where a turn and a manifest run take it the same way. A message
/// that is not one of those is handed back, to be taken by the caller or answered.
pub(crate) fn show(session: &mut Session, message: ToMain) -> Option<ToMain> {
    match message {
        ToMain::RequestBuilt(view) => session.set_last_request(*view),
        ToMain::Forked(fork) => session.set_fork(*fork),
        ToMain::Written(written) => session.set_written(written),
        ToMain::Phase(phase) => session.set_phase(phase),
        ToMain::Narration(text) => session.narrate(text),
        ToMain::Notice(text) => session.note_once(text),
        ToMain::Streaming(text) => session.streaming(&text),
        ToMain::Thinking(text) => session.thinking(&text),
        ToMain::Composing(call) => session.composing(call),
        ToMain::Started(activity) => session.start_activity(activity),
        ToMain::Finished(activity) => session.finish_activity(activity),
        ToMain::CheckStarted(checking) => session.checking(checking),
        ToMain::CheckFinished => session.checked(),
        ToMain::HookStarted(moment, program) => session.hook_running(moment, program),
        ToMain::HookFinished => session.hook_over(),
        ToMain::Quarantined(shown) => session.show(shown),
        ToMain::Returned(returned) => session.returned(returned),
        ToMain::Landed(landing) => session.landed(landing),
        // Taken by the manifest run's loop as well, which a turn never needs: a message handed back
        // from either would leave the references it named out of the list.
        ToMain::References(found) => session.add_references(&found),
        other => return Some(other),
    }
    None
}

/// Take `message` into the session of a turn, with `budget` as the context window the turn's
/// reports are measured against and `guessed` as whether that budget is a guess. A question is
/// handed back, which is the only message that needs a reply.
///
/// Each of the others is recorded and the next redraw, one iteration away, shows it. That is what
/// makes a long turn legible while it runs.
pub(crate) fn show_in_a_turn(
    session: &mut Session,
    message: ToMain,
    budget: u64,
    guessed: bool,
) -> Option<ToMain> {
    match message {
        // The session owner takes these before display. Never draw saved reports.
        ToMain::SaveBoard(..) => {}
        ToMain::Board(snapshot, sampled) => {
            if session
                .board
                .as_ref()
                .is_none_or(|(old, _)| !old.target.same_board(&snapshot.target))
            {
                session.board_digits.clear();
            }
            session.board_choice = None;
            session.laid.retry_shown = false;
            session.board = Some((snapshot, sampled));
        }
        ToMain::Todos(rows) => session.set_todos(rows),
        ToMain::Spent(spent) => crate::app::progress_of_a_turn(session, spent, budget, guessed),
        ToMain::Served(served) => session.request_served(served),
        ToMain::PromptRecorded(at) => session.prompt_recorded(at),
        ToMain::Movable(handoff) => session.movable(handoff),
        ToMain::Job(event) => session.job(event),
        ToMain::Printed(output) => session.command_printed(output),
        // The turn has taken the oldest waiting prompt, so it stops being something waiting above
        // the box and becomes something said. Which prompt is not named: the turn takes them in the
        // order they were sent and this end hands them over in that order, so the oldest is the one
        // that has gone.
        ToMain::Interjected(_) => session.interjected(),
        // Whose work the lines that follow are, as the driver said. Nothing here reads a line to
        // find out: several delegates and the turn report at once.
        ToMain::ReportingFor(delegate) => session.reporting_for(delegate),
        ToMain::DelegateWaiting(delegate) => session.waiting_on_delegate(delegate),
        ToMain::DelegateStarted(delegation) => session.delegate_started(delegation),
        ToMain::DelegateFinished {
            id,
            note,
            failed,
            reported,
        } => session.delegate_finished(id, note, failed, reported),
        shown @ (ToMain::RequestBuilt(_)
        | ToMain::Forked(_)
        | ToMain::Written(_)
        | ToMain::Phase(_)
        | ToMain::Narration(_)
        | ToMain::Notice(_)
        | ToMain::Streaming(_)
        | ToMain::Thinking(_)
        | ToMain::Composing(_)
        | ToMain::Started(_)
        | ToMain::Finished(_)
        | ToMain::CheckStarted(_)
        | ToMain::CheckFinished
        | ToMain::HookStarted(..)
        | ToMain::HookFinished
        | ToMain::Quarantined(_)
        | ToMain::Returned(_)
        | ToMain::Landed(_)
        | ToMain::References(_)) => return show(session, shown),
        question @ (ToMain::Write(_)
        | ToMain::Run(_)
        | ToMain::ReadOutput(_)
        | ToMain::Vet(_)
        | ToMain::Fetch(_)
        | ToMain::Vouch(_)
        | ToMain::Exposure(_)
        | ToMain::Server(_)
        | ToMain::Manifest(_)
        | ToMain::ToolList(_)
        | ToMain::McpCall(_)
        | ToMain::Apply(_)
        | ToMain::Move(_)
        | ToMain::Path(_)
        | ToMain::SignIn(_)
        | ToMain::Host(_)
        | ToMain::Hook(_)
        | ToMain::Ask(_)) => return Some(question),
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_core::todo::{Row, Status};

    fn a_task_list() -> Vec<Row> {
        vec![Row {
            content: "write the test".to_string(),
            as_the_planner_had_it: "write the test".to_string(),
            marker: "-",
            status: Status::Active,
            delegate: None,
        }]
    }

    /// The task list is the turn's, and a manifest run has none of its own: the manifest is the task
    /// list. A turn that did not take it would show an empty panel, and a manifest run that took
    /// it would draw a list the plan did not write.
    #[test]
    fn a_turn_takes_the_task_list_into_the_session_and_a_manifest_run_hands_it_back() {
        let mut turn = Session::new("turn");
        let taken = show_in_a_turn(&mut turn, ToMain::Todos(a_task_list()), 100_000, false);
        assert!(taken.is_none(), "{taken:?}");
        assert_eq!(turn.todos, a_task_list());

        let mut manifest = Session::new("manifest");
        let handed_back = show(&mut manifest, ToMain::Todos(a_task_list()));
        assert!(
            matches!(handed_back, Some(ToMain::Todos(_))),
            "{handed_back:?}"
        );
        assert!(manifest.todos.is_empty());
    }

    /// What a turn reports it met is taken into the session as it arrives, by the loop that waits for
    /// a turn and the one that waits for a manifest run alike, and is never handed back: a message
    /// handed back reaches the arm that refuses what it does not draw, which drops it, and the
    /// references it named would be gone from `/issues` and the panel (PANEL-16).
    ///
    /// The faults it rejects: a message left to the caller, and one the manifest loop hands back.
    #[test]
    fn the_references_a_turn_reports_are_taken_by_both_loops_and_never_handed_back() {
        use bravebot_agent::links::{LinkKind, Reference};
        let found = || {
            vec![
                Reference::new("brave", "bravebot", 4223, LinkKind::Issue).expect("valid"),
                Reference::new("brave", "bravebot", 4224, LinkKind::PullRequest).expect("valid"),
            ]
        };

        let mut turn = Session::new("turn");
        let taken = show_in_a_turn(&mut turn, ToMain::References(found()), 100_000, false);
        assert!(taken.is_none(), "{taken:?}");
        assert_eq!(turn.references(), found());

        let mut manifest = Session::new("manifest");
        let handed_back = show(&mut manifest, ToMain::References(found()));
        assert!(handed_back.is_none(), "{handed_back:?}");
        assert_eq!(manifest.references(), found());
    }

    /// A request the planner made reaches the session as it is reported, so that `/cost` in the
    /// terminal has a row for the service and model it went to (SESSION-42). A worker whose report
    /// never reached the session would leave the rows empty with every other test passing.
    #[test]
    fn a_request_a_turn_reports_is_kept_under_the_turn_in_the_session() {
        let served = bravebot_agent::outcome::Served::of(
            "gateway",
            "m1",
            bravebot_aichat::protocol::Usage {
                prompt_tokens: 99,
                completion_tokens: 1,
                ..Default::default()
            },
        );
        let mut session = Session::new("turn");
        let taken = show_in_a_turn(&mut session, ToMain::Served(served), 100_000, false);
        assert!(taken.is_none(), "{taken:?}");
        let kept = session.attributed();
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(
            (
                kept[0].provider.as_str(),
                kept[0].model.as_str(),
                kept[0].tokens
            ),
            ("gateway", "m1", 100)
        );
    }

    /// A question is handed back whole and nothing is taken of it, since the worker is blocked until
    /// the caller answers. A message that asks nothing is taken, and is handed back to nobody. A turn
    /// that took a question as progress would leave the worker waiting for a reply nobody gives.
    #[test]
    fn a_question_is_handed_back_and_a_message_that_asks_nothing_is_taken() {
        let mut session = Session::new("turn");
        let questions = [
            ToMain::Fetch(bravebot_agent::confirm::FetchRequest {
                private_value: false,
                url: "https://example.test/".into(),
                host: "example.test".into(),
                redirected_from: None,
                classified: Default::default(),
                may_keep_host: false,
            }),
            ToMain::Ask(bravebot_core::ask::Asking::default()),
        ];
        for question in questions {
            let handed_back = show_in_a_turn(&mut session, question, 100_000, false);
            assert!(
                matches!(handed_back, Some(ToMain::Fetch(_) | ToMain::Ask(_))),
                "{handed_back:?}"
            );
        }

        let taken = show_in_a_turn(
            &mut session,
            ToMain::Notice("said once".into()),
            100_000,
            false,
        );
        assert!(taken.is_none(), "{taken:?}");
        assert!(
            session
                .transcript
                .iter()
                .any(|entry| entry.text == "said once"),
            "the notice was not taken into the transcript"
        );
    }
}
