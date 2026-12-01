// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The files a turn's writes landed on, which the session asks git about for its open loops
//! (OPEN-1).

use super::*;
use crate::emit::Emitter;
use bravebot_agent::report::Written;

fn write_to(path: &str) -> Activity {
    Activity::running("Update", path).with_written(Some(Written {
        landed: PathBuf::from(path),
        ..Written::default()
    }))
}

/// A finished write's landed file is listed once, in the order first written, and a failed write's
/// file is not listed. The regression it rejects is a reporter that lists nothing, so the desktop
/// session never counts a file it wrote as uncommitted, or one that lists a write that failed.
#[test]
fn a_finished_write_is_listed_once_and_a_failed_one_is_not() {
    let mut reporter = BridgeReporter::new(Emitter::new(Box::new(|_| {})), "s1");
    reporter.tool_finished(write_to("b.rs").done("wrote"));
    reporter.tool_finished(write_to("a.rs").done("wrote"));
    reporter.tool_finished(write_to("b.rs").done("wrote again"));
    reporter.tool_finished(write_to("c.rs").failed("refused"));
    reporter.tool_finished(Activity::running("Run", "make").done("ok"));

    assert_eq!(
        reporter.written(),
        [PathBuf::from("b.rs"), PathBuf::from("a.rs")]
    );
}

/// A name that is not UTF-8 and its lossy lookalike are two files, so both are listed (PATH-003).
/// The regression it rejects is a dedupe that compares names through `to_string_lossy`, which
/// would drop the second and leave one of the session's writes out of its uncommitted files.
#[cfg(unix)]
#[test]
fn a_name_that_is_not_utf8_is_listed_beside_its_lossy_lookalike() {
    use std::os::unix::ffi::OsStrExt;
    let raw = PathBuf::from(std::ffi::OsStr::from_bytes(b"a-\xff"));
    let lookalike = PathBuf::from("a-\u{FFFD}");
    let landed_on = |landed: &PathBuf| {
        Activity::running("Update", "a-").with_written(Some(Written {
            landed: landed.clone(),
            ..Written::default()
        }))
    };
    let mut reporter = BridgeReporter::new(Emitter::new(Box::new(|_| {})), "s1");
    reporter.tool_finished(landed_on(&raw).done("wrote"));
    reporter.tool_finished(landed_on(&lookalike).done("wrote"));

    assert_eq!(reporter.written(), [raw, lookalike]);
}

/// OPEN-6: the files a turn wrote are its own write calls'. A write a delegate reports lands in the
/// delegate's checkout, so it is not kept as one the session wrote, and the window still hears that
/// the call finished.
#[expect(
    clippy::let_underscore_must_use,
    reason = "the test reads what was sent, and a send after it stops listening is not a fault"
)]
#[test]
fn a_delegates_write_is_not_kept_as_one_the_session_wrote() {
    let (sender, heard) = std::sync::mpsc::channel();
    let emitter = Emitter::new(Box::new(move |event| {
        let _ = sender.send(event.name);
    }));
    let mut reporter = BridgeReporter::new(emitter, "s1");
    reporter.reporting_for(Some(DelegateId::nth(1)));
    reporter.tool_finished(write_to("/work/delegate.txt").done("wrote"));
    assert!(reporter.written().is_empty());
    reporter.reporting_for(None);
    reporter.tool_finished(write_to("/work/out.txt").done("wrote"));
    assert_eq!(reporter.written(), [PathBuf::from("/work/out.txt")]);
    let finished = heard
        .try_iter()
        .filter(|name| *name == "tool.finished")
        .count();
    assert_eq!(finished, 2);
}

/// Issue 3477: a command's released lines are sent on `tool.finished` as `output` and the session
/// view's row does not keep them. The regressions it rejects are an event without the lines (the
/// editor has nothing to draw) and a view that retains a log of thousands of lines for each call.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_commands_output_is_sent_and_kept_out_of_the_view() {
    use bravebot_agent::report::CommandOutput;
    let (sender, heard) = std::sync::mpsc::channel();
    let emitter = Emitter::new(Box::new(move |event| {
        sender.send(event).expect("the test listens");
    }));
    emitter.start_view("s1", true).unwrap();
    let mut reporter = BridgeReporter::new(emitter, "s1");
    reporter.tool_finished(
        write_to("a.rs")
            .with_output(Some(CommandOutput {
                lines: vec!["SENTINEL-OUT".to_string()],
                total: 3,
            }))
            .done("ran"),
    );
    let events: Vec<_> = heard.try_iter().collect();
    let finished = events
        .iter()
        .find(|event| event.name == "tool.finished")
        .expect("a finish");
    assert_eq!(
        finished.data["output"],
        serde_json::json!({"lines": ["SENTINEL-OUT"], "total": 3})
    );
    for update in events
        .iter()
        .filter(|event| event.name == "session.view.update")
    {
        assert!(
            !update.data.to_string().contains("SENTINEL-OUT"),
            "the view kept the output: {}",
            update.data
        );
    }
}

/// Issue 3477: a landed write's `tool.finished` carries the whole old and new text as
/// `writtenText` for an editor's diff, one past the bound on either side carries none, and the
/// session view's row for the call does not keep it. The regressions it rejects are an event with
/// no text (the editor has nothing to draw), a cut text (a file that was never there), and a view
/// that retains every written file in full.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_written_text_is_sent_within_its_bound_and_kept_out_of_the_view() {
    use bravebot_agent::report::WrittenText;
    let (sender, heard) = std::sync::mpsc::channel();
    let emitter = Emitter::new(Box::new(move |event| {
        sender.send(event).expect("the test listens");
    }));
    emitter.start_view("s1", true).unwrap();
    let mut reporter = BridgeReporter::new(emitter, "s1");
    let write = |new: String| {
        write_to("a.rs")
            .with_texts(Some(WrittenText {
                old: Some("old\n".to_string()),
                new,
            }))
            .done("wrote")
    };
    reporter.tool_finished(write("new\n".to_string()));
    reporter.tool_finished(write("x".repeat(crate::wire::WRITTEN_TEXT_BYTES + 1)));
    reporter.tool_finished(write_to("b.rs").done("wrote"));

    let events: Vec<_> = heard.try_iter().collect();
    let finished: Vec<_> = events
        .iter()
        .filter(|event| event.name == "tool.finished")
        .collect();
    assert_eq!(
        finished[0].data["writtenText"],
        serde_json::json!({"old": "old\n", "new": "new\n"})
    );
    assert!(
        finished[1].data.get("writtenText").is_none(),
        "a text past the bound"
    );
    assert!(
        finished[2].data.get("writtenText").is_none(),
        "a write with no text"
    );
    for update in events
        .iter()
        .filter(|event| event.name == "session.view.update")
    {
        assert!(
            !update.data.to_string().contains("writtenText"),
            "the view kept a whole file: {}",
            update.data
        );
    }
}
