//! DELEGATE-35: a delegate may not call a tool the command line's `--tools` took away, whatever
//! its kind holds.
//!
//! # Why a binary of its own
//!
//! The limit is read once for the process ([`bravebot_core::tool_set::settle`]), so a test that
//! settles it cannot share a binary with tests that need it unset. This file holds one test, which
//! asks before the limit is settled as its control and again after.

use bravebot_agent::tools::delegate_may_call;
use bravebot_core::delegate::Kind;

/// The regression it rejects: a delegate whose kind holds the capability and whose definition
/// names no `tools:` line being offered or allowed a tool the run's `--tools` list leaves out.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegate_may_not_call_a_tool_the_command_line_took_away() {
    let reader = Kind::from_name("reader").expect("a kind").capabilities();

    assert!(
        delegate_may_call("list_files", &reader, None, true, false),
        "the control: a reader may call list_files before the limit is settled"
    );

    bravebot_core::tool_set::settle(bravebot_core::tool_set::Limit {
        only: Some(vec!["read_file".into()]),
        no_shell: false,
    });

    assert!(
        delegate_may_call("read_file", &reader, None, true, false),
        "a tool the limit names was refused"
    );
    assert!(
        !delegate_may_call("list_files", &reader, None, true, false),
        "a reader may call list_files although the command line's --tools left it out"
    );
}
