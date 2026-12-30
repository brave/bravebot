//! OUTPUT-1 and RUN-24 at the tools a planner calls: a slot the driver could only partly read is
//! refused by `read_output`, even where it holds no bytes, and is not answered as a program that
//! printed nothing.

use super::arguments::{Scratch, policy, told, with_tools};
use super::*;
use bravebot_core::event::RecordingSink;
use bravebot_core::label::Label;

/// Writes `text` to `ref:1` as what a command printed, marked incomplete or not.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn printed(
    slots: &mut SlotStore,
    policy: &mut Policy<'_, RecordingSink>,
    text: &str,
    incomplete: bool,
) -> SlotId {
    let slot = SlotId::new("ref:1");
    slots
        .writer_for(slot.clone(), Label::untrusted_private())
        .expect("a writer")
        .write(text)
        .expect("written");
    policy.came_from_command(&slot, "uname", slots);
    if incomplete {
        policy.came_from_an_incomplete_command(&slot, slots);
    }
    slot
}

/// What `read_output` answers for `ref:1` holding `text`, and whether it failed.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn read_output_of(text: &str, incomplete: bool) -> (String, bool) {
    let scratch = Scratch::new("incomplete-read-output");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink);
    let output = with_tools(&workspace, |tools| {
        printed(tools.slots, &mut policy, text, incomplete);
        read_output(
            &mut policy,
            tools,
            &mut crate::confirm::ApproveWrites,
            &mut crate::report::IgnoreReports,
            &json!({"ref": "ref:1"}),
        )
    });
    let failed = output.failed;
    (told(&mut policy, &output.text), failed)
}

/// What `vet_content` answers for `ref:1` holding `text`, bypassing permissions with no screening,
/// so no check is made and the read is put to a confirmer that approves it.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn vet_content_of(text: &str, incomplete: bool) -> String {
    let scratch = Scratch::new("incomplete-vet-content");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink);
    let output = with_tools(&workspace, |tools| {
        tools.permission_mode = crate::LiveMode::new(crate::PermissionMode::Bypass);
        printed(tools.slots, &mut policy, text, incomplete);
        vet_content(
            &mut policy,
            tools,
            &mut crate::confirm::VetsContent,
            &mut crate::report::IgnoreReports,
            &json!({"ref": "ref:1", "expects": "the name of the system"}),
        )
    });
    told(&mut policy, &output.text)
}

/// OUTPUT-1 and VET-2. `vet_content` refuses a slot the driver could only partly read before any
/// check is made or anybody is asked, with the sentence that tells the planner what to do. Without
/// that refusal the read is put to the confirmer, which approves it, and the kernel's refusal
/// comes back instead, which says nothing about asking again.
#[test]
fn vet_content_refuses_incomplete_output_before_anybody_is_asked() {
    let told = vet_content_of("Darwin\n", true);
    assert!(
        told.starts_with("refused: ref:1 holds only part of what the program printed"),
        "{told}"
    );
    assert!(told.contains("Do not ask for it again."), "{told}");
    assert!(
        !told.contains("Darwin"),
        "the refusal carries the bytes: {told}"
    );
}

/// The same call over whole output is released, so the refusal above is the mark's.
#[test]
fn vet_content_still_releases_whole_output() {
    let told = vet_content_of("Darwin\n", false);
    assert!(told.contains("Darwin"), "{told}");
}

/// RUN-24. A slot left empty by a pipe read that failed is refused as partial output, and is not
/// answered as a program that printed nothing. The regression it rejects is the empty-slot answer
/// running before the driver's incomplete mark is looked at.
#[test]
fn read_output_of_an_empty_incomplete_slot_is_refused_and_not_said_to_have_printed_nothing() {
    let (told, failed) = read_output_of("", true);
    assert!(failed, "{told}");
    assert!(
        told.starts_with("refused: ref:1 holds only part of what the program printed"),
        "{told}"
    );
    assert!(!told.contains("printed nothing"), "{told}");
}

/// The same empty slot without the mark is still answered as printing nothing, so the refusal
/// above is the mark's.
#[test]
fn read_output_of_an_empty_whole_slot_still_says_it_printed_nothing() {
    let (told, _) = read_output_of("", false);
    assert!(
        told.contains("ref:1 printed nothing, so there is nothing to read."),
        "{told}"
    );
}
