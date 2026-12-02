//! `lock` cannot be undone, so the process-wide switch is tested in a binary of its own.
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

#[path = "../../session/test-support/profile.rs"]
mod test_profile;

use bravebot_ui_bridge::bridge::Bridge;
use bravebot_ui_bridge::protocol::Request;
use serde_json::{Value, json};

/// The `bypassReachable` of a session opened now in `project`.
fn reachable(project: &std::path::Path) -> Value {
    let mut bridge = Bridge::new(Box::new(|_| {}));
    let line =
        json!({"id": 1, "method": "session.new", "params": {"directory": project}}).to_string();
    let request = Request::parse(&line).expect("well formed");
    bridge.dispatch(&request).expect("opens")["bypassReachable"].clone()
}

/// PERM-17: locked mode puts bypass out of reach where no file says anything about it. The fault it
/// rejects is a bridge that reads the key from the files and not the switch.
#[test]
fn a_session_in_a_locked_process_says_bypass_is_out_of_reach() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = test_profile::project("bypass-locked");
    std::fs::create_dir_all(&project).expect("a project directory");
    assert_eq!(reachable(&project), true);

    bravebot_config::lock();

    assert_eq!(reachable(&project), false);
}
