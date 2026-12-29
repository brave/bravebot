//! A scripted loop with a known improvement ceiling, and the evidence it leaves (LOOP-19).
//!
//! The fixture is a loop of eight ticks. The first three each change a file and end with a passing
//! program, so the ceiling is tick 3. Ticks 4 to 8 change nothing, run a program that passes and
//! spend tokens. The assertions are about what the evidence shows after the ceiling: the spend, the
//! accepted edits, the program endings and the events in the trail, and what a report is asked with.

#[path = "../test-support/mock_model.rs"]
mod mock_model;

use bravebot_agent::outcome::Work;
use bravebot_agent::saturation::{self, Check, Ledger, TickEvidence};
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::{Event, RecordingSink};
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use mock_model::{config_for, reply_with, serve_sequence};

/// The last tick that changed a file.
const CEILING: usize = 3;
/// Tokens every tick of the fixture spends.
const TOKENS: u64 = 1_000;

/// One tick of the fixture: a tick that edited, and a tick that only ran a passing program.
fn work_of(tick: usize) -> Work {
    let mut work = Work::default();
    work.count(tick <= CEILING, tick > CEILING, false);
    if tick <= CEILING {
        work.count(false, true, false);
    }
    work
}

/// Records the eight ticks of the fixture into `ledger` and `sink`.
fn drive(ledger: &mut Ledger, sink: &mut RecordingSink) {
    for tick in 1..=8 {
        ledger.record(sink, TickEvidence::of_turn(1, tick, TOKENS, work_of(tick)));
    }
}

/// The report of the fixture counts three accepted edits in all and none after the ceiling, and
/// five ticks and 5000 tokens after it. A wrong implementation that counts every tick's edit
/// after the ceiling, or leaves the post-ceiling interval out, gives a different figure.
#[test]
fn a_loop_past_its_ceiling_shows_its_spend_and_no_accepted_edit() {
    let (mut ledger, mut sink) = (Ledger::default(), RecordingSink::new());
    drive(&mut ledger, &mut sink);
    let summary = ledger.summary(CEILING);

    assert_eq!((summary.whole.ticks, summary.whole.accepted_edits), (8, 3));
    assert_eq!(summary.whole.tokens, 8 * TOKENS);
    assert_eq!(summary.after_ceiling.ticks, 5);
    assert_eq!(summary.after_ceiling.accepted_edits, 0);
    assert_eq!(summary.after_ceiling.tokens, 5 * TOKENS);
    assert_eq!(summary.after_ceiling.passed, 5);
    assert_eq!(
        (summary.after_ceiling.failed, summary.after_ceiling.not_run),
        (0, 0)
    );
}

/// Each tick puts one `loop_evidence` event in the trail, carrying the figures and the label the
/// driver gave them. A wrong implementation that records nothing leaves the trail without them.
#[test]
fn each_tick_leaves_one_labelled_event_in_the_trail() {
    let (mut ledger, mut sink) = (Ledger::default(), RecordingSink::new());
    drive(&mut ledger, &mut sink);

    let details: Vec<&str> = sink
        .events()
        .iter()
        .filter_map(|event| match event {
            Event::GatePassed { gate, detail } if *gate == "loop_evidence" => Some(detail.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(details.len(), 8);
    assert!(details[0].contains("loop 1 tick 1: 1000 tokens, 1 accepted edits"));
    assert!(details[7].contains("tick 8: 1000 tokens, 0 accepted edits, last program passed"));
    assert!(
        details
            .iter()
            .all(|detail| detail.ends_with("labelled (T,pub)"))
    );
}

/// The check is the driver's reading of the exit status it kept. A wrong implementation that
/// reports a failed last program as passed, or a tick with no program as passed, is caught.
#[test]
fn the_check_comes_from_the_programs_the_turn_ran() {
    let mut failed = Work::default();
    failed.count(false, true, true);
    let mut passed = Work::default();
    passed.count(true, true, false);

    let of = |work| TickEvidence::of_turn(1, 1, 0, work).check;
    assert_eq!(of(Work::default()), Check::NotRun);
    assert_eq!(of(failed), Check::Failed);
    assert_eq!(of(passed), Check::Passed);
}

/// A line started in the background, or moved to it, has no exit status when the tick ends. A
/// wrong implementation that reads it as exit status 0 records `Passed`, and one that reads it as
/// a failure records `Failed`; both are caught. A line that ran to its end after it is read by its
/// own status.
#[test]
fn a_line_left_running_in_the_background_is_not_read_as_passed() {
    let mut background = Work::default();
    background.count(false, true, false);
    background.last_command_not_ended = true;
    let of = |work| TickEvidence::of_turn(1, 1, 0, work).check;
    assert_eq!(of(background), Check::NotEnded);

    let mut then_a_foreground_one = background;
    then_a_foreground_one.count(false, true, false);
    assert_eq!(of(then_a_foreground_one), Check::Passed);

    let mut ledger = Ledger::default();
    ledger.record(
        &mut RecordingSink::new(),
        TickEvidence::of_turn(1, 1, 0, background),
    );
    let whole = ledger.summary(0).whole;
    assert_eq!((whole.not_ended, whole.passed, whole.failed), (1, 0, 0));
}

/// The report is one request that holds the figures and no tool, its text is not trusted, and
/// only the display release hands it to a screen. A wrong implementation that sends tools with
/// the request, or labels the answer trusted, is caught.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[test]
fn the_report_is_one_request_with_no_tools_and_quarantined_text() {
    let (mut ledger, mut trail) = (Ledger::default(), RecordingSink::new());
    drive(&mut ledger, &mut trail);
    let summary = ledger.summary(CEILING);

    let (endpoint, received) = serve_sequence(vec![reply_with("The loop kept spending.")]);
    let config = config_for(&endpoint);
    let egress = bravebot_net::Egress::new();
    let account = bravebot_agent::chatgpt::AccountSession::begin();
    let mut chat = bravebot_agent::processor::Chat::new(&config, &egress, &account)
        .on(Some(&config.default_model));
    let mut sink = RecordingSink::new();
    let mut routing = Routing::new();
    routing.insert_trusted("task", "report a loop");
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::WebFetch]),
        &mut sink,
    )
    .expect("policy");

    let reported = saturation::report(&mut policy, &mut chat, &summary).expect("a report");
    assert!(
        reported
            .text
            .as_ref()
            .is_some_and(|t| !t.label().is_trusted())
    );
    assert_eq!(
        reported.for_display(&mut policy).as_deref(),
        Some("The loop kept spending.")
    );

    let body = received.recv().unwrap_or_default();
    assert!(
        body.contains("Ticks after the ceiling: 5 ticks, 5000 tokens"),
        "{body}"
    );
    assert!(
        !body.contains("\"tools\""),
        "the report was requested with tools: {body}"
    );
    assert!(
        received.try_recv().is_err(),
        "the report made a second request"
    );
}
