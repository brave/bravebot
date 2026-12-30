//! OUTPUT-1: output the driver could only partly read is not released as the whole of what the
//! program printed, by any of the routes that release it.
//!
//! `read_in_the_result` is the route of `run` with `read: true` and of the account of an ended
//! job. `release_output` is the half of `read_output` that follows the reference.

use super::arguments::{config, policy};
use super::*;
use crate::confirm::ReadsOutput;
use crate::report::RecordingReporter;
use bravebot_core::event::RecordingSink;
use bravebot_core::label::Label;

/// A slot holding what a command printed, marked incomplete or not.
fn printed(
    slots: &mut SlotStore,
    policy: &mut Policy<'_, RecordingSink>,
    incomplete: bool,
) -> SlotId {
    let slot = SlotId::new("ref:1");
    slots
        .writer_for(slot.clone(), Label::untrusted_private())
        .unwrap()
        .write("Darwin\n")
        .unwrap();
    policy.came_from_command(&slot, "uname", slots);
    if incomplete {
        policy.came_from_an_incomplete_command(&slot, slots);
    }
    slot
}

fn read_in_the_result_of(
    mode: crate::PermissionMode,
    auto_vetting: bool,
    incomplete: bool,
) -> (ReadInTheResult, bool, usize) {
    let config = config();
    let egress = bravebot_net::Egress::new();
    let account = crate::chatgpt::AccountSession::begin();
    let mut chat = Chat::new(&config, &egress, &account);
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink);
    let mut slots = SlotStore::new();
    let slot = printed(&mut slots, &mut policy, incomplete);
    let mut objections = Objections::default();
    let mut reporter = RecordingReporter::default();
    let read = read_in_the_result(
        &mut policy,
        &slots,
        mode,
        auto_vetting,
        &mut ReadsOutput,
        &mut chat,
        &mut reporter,
        &mut objections,
        &slot,
    );
    let still_quarantined = slots.label_of(&slot) == Some(Label::untrusted_private());
    (read, still_quarantined, reporter.checks.len())
}

/// The route of `read: true` and of an ended job's account hands back no text for a partial slot,
/// in every mode, with the person's approval in hand and with or without a check, and does not
/// relabel it. No check is started on it in any mode: a check spent on a slot that is refused
/// whatever the check says is a request to the model for nothing.
#[test]
fn a_run_asking_to_read_incomplete_output_is_not_given_it() {
    use crate::PermissionMode::{AcceptEdits, Ask, Bypass};
    for (mode, auto_vetting) in [
        (Ask, false),
        (AcceptEdits, false),
        (Bypass, false),
        (Bypass, true),
    ] {
        let (read, still_quarantined, checks) = read_in_the_result_of(mode, auto_vetting, true);
        assert!(
            read.text.is_none(),
            "{mode:?} (auto-vetting {auto_vetting}) released partial output as the whole"
        );
        assert!(!read.completed, "a check was reported for a refused slot");
        assert!(still_quarantined, "the refusal changed the slot's label");
        assert_eq!(
            checks, 0,
            "{mode:?} (auto-vetting {auto_vetting}) started a check on partial output"
        );
    }
}

/// The same route releases whole output, so the refusal above is the mark's. Bypass without
/// auto-vetting is the mode that releases with no question.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_run_asking_to_read_whole_output_is_still_given_it() {
    let (read, _, _) = read_in_the_result_of(crate::PermissionMode::Bypass, false, false);
    let text = read.text.expect("whole output is released");
    assert_eq!(text.label(), Label::trusted_private());
}

/// `release_output`, which `read_output` reaches after the reference is accepted, refuses a
/// partial slot itself, so a caller that skipped the route above would still not release it.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn read_output_refuses_incomplete_output_with_a_reason_the_planner_can_act_on() {
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink);
    let mut slots = SlotStore::new();
    let slot = printed(&mut slots, &mut policy, true);

    let refused = release_output(
        &mut policy,
        &slots,
        crate::PermissionMode::Bypass,
        false,
        &mut ReadsOutput,
        &slot,
        bravebot_core::vetting::Verdict::Inconclusive("the check was not made"),
        (None, None),
        0,
    )
    .expect_err("partial output was released");
    let said = refused.note.clone();
    assert!(
        said.contains("holds only part of what the program printed"),
        "{said}"
    );
    assert!(
        !said.contains("Darwin"),
        "the refusal carries the bytes: {said}"
    );
}
