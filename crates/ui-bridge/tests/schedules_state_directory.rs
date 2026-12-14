//! The state directory path `schedule.list` reports, drawn with the marking (SCHEDULE-12,
//! LAYER-3).
//!
//! The directory is read from the process environment, so the value under test is set here rather
//! than in a unit test, and this binary holds this one test so nothing else reads the variable
//! while it is set.

#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

use std::path::Path;

/// SCHEDULE-12: the state directory path in the `schedule.list` payload has each character that
/// draws as nothing written out, so a bidirectional control in the directory's name cannot reorder
/// the row that shows it.
///
/// The fault this rejects is a path drawn with `printable` alone, which leaves U+202E raw.
#[test]
fn the_state_directory_path_is_reported_with_its_invisible_characters_written_out() {
    let scratch = tempfile::tempdir().unwrap();
    let named = scratch.path().join("state\u{202E}dir");
    std::fs::create_dir_all(&named).unwrap();
    // SAFETY: this binary holds one test, so no other test reads the variable while this one runs.
    unsafe { std::env::set_var("BRAVEBOT_HOME", &named) };

    let payload = bravebot_ui_bridge::schedules::list().expect("the list is answered");
    let shown = Path::new(&named).display().to_string();
    assert_eq!(
        payload["state"],
        serde_json::json!(shown.replace('\u{202E}', "\u{2039}U+202E\u{203A}"))
    );
    assert!(
        !payload["state"].as_str().unwrap().contains('\u{202E}'),
        "the raw bidirectional control reached the window: {}",
        payload["state"]
    );
}
