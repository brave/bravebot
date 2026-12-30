//! `/schedule edit` sent to the bridge (SCHEDULE-15).
//!
//! The state directory is read from the process environment, so this binary holds this one test.

use bravebot_ui_bridge::bridge::Bridge;
use bravebot_ui_bridge::protocol::Request;
use serde_json::{Value, json};

fn call(bridge: &mut Bridge, method: &str, params: &Value) -> Option<Value> {
    let line = json!({ "id": 1, "method": method, "params": params }).to_string();
    bridge.dispatch(&Request::parse(&line).ok()?).ok()
}

/// SCHEDULE-15: the window's `schedule.command` changes no expression. The state directory is
/// empty, so a bridge that carries the line out as a session's answers that there is no entry 1.
#[test]
fn a_new_expression_typed_in_the_window_is_refused() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = tempfile::tempdir()?;
    // SAFETY: this binary holds one test, so no other test reads the variable while this one runs.
    unsafe { std::env::set_var("BRAVEBOT_HOME", scratch.path().join("state")) };

    let mut bridge = Bridge::new(Box::new(|_| {}));
    let opened = call(
        &mut bridge,
        "session.new",
        &json!({ "directory": scratch.path().display().to_string() }),
    )
    .ok_or("no session")?;
    let handle = opened["session"].clone();
    call(
        &mut bridge,
        "trust.reply",
        &json!({ "session": &handle, "trusted": false }),
    )
    .ok_or("trust was not answered")?;
    let answer = call(
        &mut bridge,
        "schedule.command",
        &json!({ "session": &handle, "argument": "edit 1 --cron \"30 17 * * *\"" }),
    )
    .ok_or("the line was not answered")?;
    assert_eq!(answer["refused"], true, "{answer}");
    assert!(
        answer["lines"]
            .to_string()
            .contains("not changed from the window"),
        "{answer}"
    );
    Ok(())
}
