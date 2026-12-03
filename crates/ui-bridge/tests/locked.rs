//! `lock` cannot be undone, so the process-wide switch is tested in a binary of its own.
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

#[path = "../../session/test-support/profile.rs"]
mod test_profile;

use bravebot_ui_bridge::bridge::Bridge;
use bravebot_ui_bridge::protocol::{ErrorCode, Request};
use serde_json::{Value, json};

/// The `bypassReachable` of a session opened now in `project`.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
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
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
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

/// PERM-17: a locked process refuses bypass and says locked mode is why, with no file to name. The
/// fault it rejects is a refusal read from the files alone, which allows the mode here.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_session_in_a_locked_process_is_refused_bypass_and_told_why() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = test_profile::project("bypass-locked-refusal");
    std::fs::create_dir_all(&project).expect("a project directory");
    bravebot_config::lock();
    let mut bridge = Bridge::new(Box::new(|_| {}));
    let mut call = |method: &str, params: Value| {
        let line = json!({"id": 1, "method": method, "params": params}).to_string();
        bridge.dispatch(&Request::parse(&line).expect("well formed"))
    };
    let opened = call("session.new", json!({"directory": project})).expect("opens");

    let refused = call(
        "session.mode",
        json!({"session": opened["session"], "mode": "bypass"}),
    )
    .expect_err("a locked process entered bypass");

    assert_eq!(refused.code, ErrorCode::BadRequest);
    assert!(
        refused.message.contains("locked mode"),
        "{}",
        refused.message
    );
}
