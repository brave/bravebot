//! Structured schedule management for the desktop window.
//!
//! A thin projection over `bravebot_schedule`: listing entries with their health standing, pending
//! question and recent outcomes; pausing, resuming, clearing pending questions; and starting a
//! background `run-now` whose completion is emitted as the global event `schedule.finished`. Every
//! text field that could carry user- or program-chosen characters is drawn with
//! [`bravebot_agent::confirm::printable_spelled`]: a control character is pictured, and each
//! character that draws as nothing (a zero-width character, a bidirectional control, a tag
//! character) is written out as `‹U+XXXX›` (LAYER-3). An emoji's joiner and variation selector are
//! written out with them, which is the cost LAYER-3 records for every surface that draws through
//! the marking.
//!
//! Every `schedule.*` method is denied to clients of the local host (`allowlist::DENIED`): only a
//! person at the window manages scheduled runs on this machine.

use crate::emit::Emitter;
use crate::protocol::{ErrorCode, Event, Failure, Request};
use bravebot_agent::confirm::printable_spelled;
use bravebot_schedule::{
    EntrySummary, Health, HistoryRecord, Outcome, Reply, clear_entry, format_duration, is_writable,
    list_entries, pause_entry, resume_entry, start_entry_run, state_directory, when_ago,
};
use serde_json::{Value, json};
#[cfg(test)]
use std::path::{Path, PathBuf};

/// `schedule.list`: all stored schedule entries with their standing, pending question, and recent
/// outcomes.
pub fn list() -> Result<Value, Failure> {
    let state = state_directory()
        .map(|path| printable_spelled(&path.display().to_string()))
        .unwrap_or_default();
    Ok(listed(&state, is_writable(), &list_entries()))
}

/// `schedule.pause`: mark entry `id` paused and return the updated list payload.
pub fn pause(request: &Request) -> Result<Value, Failure> {
    let id = request.string("id")?;
    let reply = pause_entry(&id);
    if reply.outcome != Outcome::Done {
        return Err(from_reply(reply));
    }
    list()
}

/// `schedule.resume`: take the pause mark off entry `id` and return the updated list payload.
pub fn resume(request: &Request) -> Result<Value, Failure> {
    let id = request.string("id")?;
    let reply = resume_entry(&id);
    if reply.outcome != Outcome::Done {
        return Err(from_reply(reply));
    }
    list()
}

/// `schedule.clear`: delete the pending question of entry `id` and return the updated list payload.
pub fn clear(request: &Request) -> Result<Value, Failure> {
    let id = request.string("id")?;
    let reply = clear_entry(&id);
    if reply.outcome != Outcome::Done {
        return Err(from_reply(reply));
    }
    list()
}

/// `schedule.run`: start entry `id` in the background and emit `schedule.finished` when it ends.
pub fn run(request: &Request, emitter: &Emitter) -> Result<Value, Failure> {
    run_with(request, emitter, start_entry_run)
}

fn run_with(
    request: &Request,
    emitter: &Emitter,
    start: impl FnOnce(&str) -> Result<std::sync::mpsc::Receiver<Reply>, Reply>,
) -> Result<Value, Failure> {
    let id = request.string("id")?;
    let receiver = start(&id).map_err(from_reply)?;
    let emitter = emitter.clone();
    let finished_id = id.clone();
    std::thread::spawn(move || {
        if let Ok(reply) = receiver.recv() {
            let lines: Vec<String> = reply
                .lines()
                .iter()
                .map(|line| printable_spelled(line))
                .collect();
            let refused = reply.outcome != Outcome::Done;
            emitter.send(Event::global(
                "schedule.finished",
                json!({
                    "id": finished_id,
                    "lines": lines,
                    "refused": refused,
                }),
            ));
        }
    });
    Ok(json!({ "running": true, "id": id }))
}

fn from_reply(reply: Reply) -> Failure {
    let message = reply
        .err
        .or_else(|| reply.out.into_iter().next())
        .map(|text| printable_spelled(&text))
        .unwrap_or_else(|| "schedule operation failed".to_string());
    match reply.outcome {
        Outcome::Argument => Failure::bad_request(message),
        Outcome::Refused => Failure::new(ErrorCode::NotAllowed, message),
        Outcome::Failed | Outcome::Done => Failure::new(ErrorCode::Internal, message),
    }
}

fn listed(state: &str, writable: bool, entries: &[EntrySummary]) -> Value {
    json!({
        "state": state,
        "writable": writable,
        "schedules": entries.iter().map(drawn_entry).collect::<Vec<_>>(),
    })
}

fn drawn_entry(entry: &EntrySummary) -> Value {
    let (failing, consecutive_failures) = match entry.health {
        Health::Healthy => (false, 0),
        Health::Failing {
            consecutive_failures,
        } => (true, consecutive_failures),
    };
    json!({
        "id": entry.id,
        "cron": entry.cron,
        "scheduler": entry.scheduler,
        "directory": printable_spelled(&entry.directory.display().to_string()),
        "mode": entry.mode.word(),
        "destination": entry
            .destination
            .as_deref()
            .map(|path| printable_spelled(&path.display().to_string())),
        "quiet": entry.quiet,
        "prompt": printable_spelled(&entry.prompt),
        "paused": entry.paused,
        "failing": failing,
        "consecutiveFailures": consecutive_failures,
        "pending": entry
            .pending
            .as_ref()
            .map(|lines| lines.iter().map(|line| printable_spelled(line)).collect::<Vec<_>>()),
        "recent": entry.recent.iter().map(drawn_record).collect::<Vec<_>>(),
    })
}

fn drawn_record(record: &HistoryRecord) -> Value {
    json!({
        "when": record.when,
        "whenText": when_ago(record.when),
        "outcome": record.outcome.word(),
        "status": record.status,
        "durationMs": record.duration_ms,
        "durationText": format_duration(record.duration_ms),
        "session": record.session,
    })
}

#[cfg(test)]
fn list_in_store(store: &Path, writable: bool) -> Value {
    listed(
        &printable_spelled(&store.display().to_string()),
        writable,
        &bravebot_schedule::list_entries_in(store),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rejects a serializer that passes control characters through unpictured or drops the failing
    /// streak, pending question, quiet flag, or outcome history.
    #[test]
    fn listed_entry_pictures_text_and_carries_health_pending_and_outcomes() {
        let store = tempfile::tempdir().unwrap();
        std::fs::write(
            store.path().join("1.entry"),
            "cron=0 9 * * *\ndir=/work/proj\nmode=read\nscheduler=crontab\nquiet=true\n",
        )
        .unwrap();
        std::fs::write(store.path().join("1.prompt"), "check\u{1b}[31m status").unwrap();
        std::fs::write(store.path().join("1.pending"), "Pick: Which?\n1. Yes\n").unwrap();
        std::fs::write(
            store.path().join("1.history"),
            "100 1 - failed 120\n101 4 - refused 300\n102 1 - failed 450\n103 - - skipped 0\n",
        )
        .unwrap();

        let payload = list_in_store(store.path(), true);
        assert_eq!(payload["writable"], true);
        let schedules = payload["schedules"].as_array().unwrap();
        assert_eq!(schedules.len(), 1);
        let first = &schedules[0];
        assert_eq!(first["id"], "1");
        assert_eq!(first["cron"], "0 9 * * *");
        assert_eq!(first["quiet"], true);
        assert_eq!(first["paused"], false);
        assert_eq!(first["failing"], true);
        assert_eq!(first["consecutiveFailures"], 3);
        assert!(
            !first["prompt"].as_str().unwrap().contains('\u{1b}'),
            "control character leaked: {}",
            first["prompt"]
        );
        assert_eq!(first["pending"], json!(["Pick: Which?", "1. Yes"]));
        let recent = first["recent"].as_array().unwrap();
        assert_eq!(recent.len(), 4);
        assert_eq!(recent[0]["outcome"], "skipped");
        assert!(recent[0]["status"].is_null());
        assert_eq!(recent[1]["outcome"], "failed");
        assert_eq!(recent[1]["status"], 1);
        assert_eq!(recent[1]["durationMs"], 450);
        assert_eq!(recent[2]["outcome"], "refused");
        assert_eq!(recent[3]["outcome"], "failed");
    }

    /// SCHEDULE-12: the free-text fields the panel draws have each character that draws as
    /// nothing written out, so a zero-width character, a bidirectional control or a tag character
    /// cannot hide in a row or reorder the rest of one.
    #[test]
    fn listed_entry_writes_out_characters_that_draw_as_nothing() {
        let store = tempfile::tempdir().unwrap();
        std::fs::write(
            store.path().join("1.entry"),
            "cron=0 9 * * *\ndir=/work/pro\u{202E}j\nmode=read\nscheduler=crontab\ndeliver=/opt/deploy\u{202E}bin\n",
        )
        .unwrap();
        std::fs::write(store.path().join("1.prompt"), "check\u{200B}status").unwrap();
        std::fs::write(store.path().join("1.pending"), "Pick: deploy\u{E0041}?\n").unwrap();

        let payload = list_in_store(store.path(), true);
        let first = &payload["schedules"][0];
        assert_eq!(first["prompt"], "check\u{2039}U+200B\u{203A}status");
        assert_eq!(first["directory"], "/work/pro\u{2039}U+202E\u{203A}j");
        assert_eq!(first["destination"], "/opt/deploy\u{2039}U+202E\u{203A}bin");
        assert_eq!(
            first["pending"],
            json!(["Pick: deploy\u{2039}U+E0041 A\u{203A}?"])
        );
        let drawn = payload.to_string();
        for raw in ['\u{200B}', '\u{202E}', '\u{E0041}'] {
            assert!(
                !drawn.contains(raw),
                "the raw {raw:?} reached the window: {drawn}"
            );
        }
    }

    /// LAYER-3: `printable_spelled` pictures a C0 control, DEL and a C1 control as `printable`
    /// does, and writes out each character that draws as nothing on top of that.
    #[test]
    fn listed_entry_pictures_control_characters_in_the_fields_that_can_carry_them() {
        let store = tempfile::tempdir().unwrap();
        std::fs::write(
            store.path().join("1.entry"),
            "cron=0 9 * * *\ndir=/work/\u{85}proj\nmode=read\nscheduler=crontab\n",
        )
        .unwrap();
        std::fs::write(
            store.path().join("1.prompt"),
            "check\u{1b}[31m\u{7f} status",
        )
        .unwrap();
        std::fs::write(store.path().join("1.pending"), "Pick: which?\u{7f}\n").unwrap();

        let payload = list_in_store(store.path(), true);
        let first = &payload["schedules"][0];
        assert_eq!(first["prompt"], "check\u{241B}[31m\u{2421} status");
        assert_eq!(first["directory"], "/work/\u{2039}U+0085\u{203A}proj");
        // A pending line is cleaned as the question is written and again as it is read, and that
        // turns a control character into a space or takes it out before the bridge draws the line.
        assert_eq!(first["pending"], json!(["Pick: which?"]));
        // A stored destination holding a control character cannot be read back
        // (`well_formed_destination` refuses one), so the drawing is asked for one directly rather
        // than through a file no `add` could write.
        let mut planted = bravebot_schedule::list_entries_in(store.path()).remove(0);
        planted.destination = Some(PathBuf::from("/opt/del\u{7f}"));
        assert_eq!(drawn_entry(&planted)["destination"], "/opt/del\u{2421}");
    }

    /// Rejects a reply mapper that turns an argument refusal into an internal error, drops the
    /// refusal text, or passes a character that draws as nothing through to the message raw.
    #[test]
    fn reply_outcomes_map_to_expected_error_codes() {
        let arg = from_reply(Reply {
            outcome: Outcome::Argument,
            out: Vec::new(),
            err: Some("No schedule 9 is set.".into()),
            notice: None,
        });
        assert_eq!(arg.code, ErrorCode::BadRequest);
        assert_eq!(arg.message, "No schedule 9 is set.");

        let paused = from_reply(Reply {
            outcome: Outcome::Refused,
            out: Vec::new(),
            err: Some("schedule 1 is paused".into()),
            notice: None,
        });
        assert_eq!(paused.code, ErrorCode::NotAllowed);

        // A refusal sentence holding a bidirectional control is written out, so the message cannot
        // reorder the line it is drawn in (LAYER-3).
        let reordered = from_reply(Reply {
            outcome: Outcome::Refused,
            out: Vec::new(),
            err: Some("schedule \u{202E}1 is paused".into()),
            notice: None,
        });
        assert_eq!(reordered.code, ErrorCode::NotAllowed);
        assert_eq!(
            reordered.message,
            "schedule \u{2039}U+202E\u{203A}1 is paused"
        );
    }

    /// SCHEDULE-12: `schedule.run` against a paused entry emits `schedule.finished` with
    /// `refused: true` and the paused-skip sentence (and records a `skipped` history entry), while
    /// an unknown entry id fails immediately with `BadRequest`.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn run_on_paused_entry_emits_refused_event_and_unknown_id_returns_bad_request() {
        let store = tempfile::tempdir().unwrap();
        std::fs::write(
            store.path().join("1.entry"),
            "cron=0 9 * * *\ndir=/work/proj\nmode=read\nscheduler=crontab\n",
        )
        .unwrap();
        std::fs::write(store.path().join("1.prompt"), "check builds").unwrap();
        std::fs::write(store.path().join("1.paused"), "").unwrap();

        let (sent, received) = std::sync::mpsc::channel();
        let emitter = Emitter::new(Box::new(move |event| {
            drop(sent.send(event));
        }));

        let paused_request = Request {
            id: 1,
            method: "schedule.run".into(),
            params: json!({ "id": "1" }),
        };
        let started = run_with(&paused_request, &emitter, |id| {
            bravebot_schedule::start_entry_run_in(store.path(), id)
        })
        .expect("paused entry starts background check");
        assert_eq!(started, json!({ "running": true, "id": "1" }));

        let event = received
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("schedule.finished event emitted");
        assert_eq!(event.name, "schedule.finished");
        assert!(event.session.is_none());
        assert_eq!(event.data["id"], "1");
        assert_eq!(event.data["refused"], true);
        assert_eq!(
            event.data["lines"],
            json!([printable_spelled(&bravebot_i18n::t!(
                schedule_skipped_paused,
                id = "1"
            ))])
        );

        let listed = bravebot_schedule::list_entries_in(store.path());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].recent.len(), 1);
        assert_eq!(
            listed[0].recent[0].outcome,
            bravebot_schedule::RunOutcome::Skipped
        );

        let missing_request = Request {
            id: 2,
            method: "schedule.run".into(),
            params: json!({ "id": "99" }),
        };
        let err = run_with(&missing_request, &emitter, |id| {
            bravebot_schedule::start_entry_run_in(store.path(), id)
        })
        .expect_err("unknown id must fail");
        assert_eq!(err.code, ErrorCode::BadRequest);
        assert!(
            err.message.contains("99"),
            "missing id error must name the id: {}",
            err.message
        );
    }

    /// SCHEDULE-12: a line a background run reports back is drawn with the marking, so a character
    /// that draws as nothing in it reaches the window written out rather than raw.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn run_reports_a_finished_line_with_its_invisible_characters_written_out() {
        let (sent, received) = std::sync::mpsc::channel();
        let emitter = Emitter::new(Box::new(move |event| {
            drop(sent.send(event));
        }));

        let request = Request {
            id: 1,
            method: "schedule.run".into(),
            params: json!({ "id": "1" }),
        };
        let started = run_with(&request, &emitter, |_id| {
            let (sender, lines) = std::sync::mpsc::channel();
            sender
                .send(Reply {
                    outcome: Outcome::Done,
                    out: vec!["built \u{202E}ok".into()],
                    err: None,
                    notice: None,
                })
                .expect("the receiver is held for the length of the call");
            Ok(lines)
        })
        .expect("a run starts");
        assert_eq!(started, json!({ "running": true, "id": "1" }));

        let event = received
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("schedule.finished event emitted");
        assert_eq!(event.name, "schedule.finished");
        assert_eq!(event.data["refused"], false);
        assert_eq!(
            event.data["lines"],
            json!(["built \u{2039}U+202E\u{203A}ok"])
        );
    }
}
