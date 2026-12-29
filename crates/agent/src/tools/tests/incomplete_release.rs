//! OUTPUT-1 and RUN-24 at the tools a planner calls: a slot the driver could only partly read is
//! refused by `read_output`, even where it holds no bytes, and is not answered as a program that
//! printed nothing.

use super::arguments::{Scratch, policy, told, with_tools};
use super::*;
use bravebot_core::event::RecordingSink;
use bravebot_core::label::Label;

/// Writes `text` to `ref:1` as what a command printed, marked incomplete or not.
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
