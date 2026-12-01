// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! `memory.list` (MEMORY-12): the listing the terminal's `/memory` draws, answered for an open
//! session.

use super::*;
use crate::bridge::test_profile;

const DEFINITION: &str =
    "---\nname: notes-keeper\ndescription: d\nkind: worker\nmemory: project\n---\n\nbody\n";

/// A bridge with one session open in `directory`, which holds a definition that keeps a memory.
/// `trust` sets up the session's map after `.` is trusted.
fn opened(directory: &Path, trust: impl FnOnce(&mut TrustStore)) -> (Bridge, String) {
    let agents = directory.join(".bravebot/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(agents.join("notes-keeper.md"), DEFINITION).unwrap();
    let mut store = TrustStore::new(directory);
    store.trust(".");
    trust(&mut store);
    let mut bridge = Bridge::new(Box::new(|_| {}));
    let handle = bridge.mint(Open::opened(
        directory.to_path_buf(),
        State::fresh(store),
        true,
        None,
        false,
    ));
    (bridge, handle)
}

/// `memory.list` asked of the session `session`.
fn call(bridge: &mut Bridge, session: &str) -> Result<Value, Failure> {
    let line =
        json!({"id": 1, "method": "memory.list", "params": {"session": session}}).to_string();
    bridge.dispatch(&Request::parse(&line).unwrap())
}

/// The one entry the listing holds, which is `notes-keeper`'s.
fn only_entry(listed: &Value) -> &Value {
    // Anything but a list is taken as empty, which the length below rejects.
    let memories = listed["memories"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    assert_eq!(memories.len(), 1, "{listed}");
    assert_eq!(memories[0]["name"], "notes-keeper", "{listed}");
    &memories[0]
}

/// MEMORY-12: a trusted memory with nothing at its path is empty, and kept once a file is there.
/// The path is the one a run is told, under the resolved working directory.
#[test]
fn a_trusted_memory_is_empty_and_then_kept() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let directory = test_profile::project("memory-list-kept");
    std::fs::create_dir_all(&directory).unwrap();
    let directory = directory.canonicalize().unwrap();
    let (mut bridge, handle) = opened(&directory, |_| {});
    let path = directory.join(".bravebot/memory/notes-keeper.md");

    let listed = call(&mut bridge, &handle).unwrap();
    let entry = only_entry(&listed);
    assert_eq!(entry["standing"], "empty", "{listed}");
    assert_eq!(entry["recorded"], false, "{listed}");
    assert_eq!(entry["path"], path.to_string_lossy().as_ref(), "{listed}");
    assert_eq!(listed["left"], json!([]), "{listed}");

    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "a note").unwrap();
    let listed = call(&mut bridge, &handle).unwrap();
    assert_eq!(only_entry(&listed)["standing"], "kept", "{listed}");
}

/// MEMORY-12, MEMORY-4: a memory the session's map distrusts is withheld while a file is on disk.
/// The bridge-level twin of the agent's test that the map decides whatever is there.
#[test]
fn a_distrusted_memory_is_withheld_with_a_file_on_disk() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let directory = test_profile::project("memory-list-withheld");
    std::fs::create_dir_all(directory.join(".bravebot/memory")).unwrap();
    let directory = directory.canonicalize().unwrap();
    std::fs::write(directory.join(".bravebot/memory/notes-keeper.md"), "a note").unwrap();
    let (mut bridge, handle) = opened(&directory, |trust| {
        trust.distrust(".bravebot/memory/notes-keeper.md");
    });

    let listed = call(&mut bridge, &handle).unwrap();
    let entry = only_entry(&listed);
    assert_eq!(entry["standing"], "withheld", "{listed}");
    assert_eq!(entry["recorded"], false, "{listed}");
}

/// MEMORY-12 paragraph 2: the map listed is the session's with the record applied, so a memory
/// the record names is withheld and said to be recorded, though the session's map trusts it.
#[test]
fn a_recorded_memory_is_withheld_and_said_to_be_recorded() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let directory = test_profile::project("memory-list-recorded");
    std::fs::create_dir_all(directory.join(".bravebot/memory")).unwrap();
    let directory = directory.canonicalize().unwrap();
    std::fs::write(directory.join(".bravebot/memory/notes-keeper.md"), "a note").unwrap();
    let key = bravebot_agent::workspace::key_of(&directory);
    bravebot_agent::memory::Record::new(&bravebot_agent::home::directory().unwrap(), &key)
        .keep(&format!("{key}/.bravebot/memory/notes-keeper.md"))
        .unwrap();
    let (mut bridge, handle) = opened(&directory, |trust| {
        trust.trust(".bravebot/memory/notes-keeper.md");
    });

    let listed = call(&mut bridge, &handle).unwrap();
    let entry = only_entry(&listed);
    assert_eq!(entry["standing"], "withheld", "{listed}");
    assert_eq!(entry["recorded"], true, "{listed}");
}

/// MEMORY-12: a session whose working directory is the profile directory keeps no memory, since
/// its memory would be under the state directory, and the definition is named in `left`.
#[test]
fn a_definition_in_the_home_directory_is_left_without_a_memory() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let directory = bravebot_agent::home::profile().unwrap();
    std::fs::create_dir_all(&directory).unwrap();
    let directory = directory.canonicalize().unwrap();
    let (mut bridge, handle) = opened(&directory, |_| {});

    let listed = call(&mut bridge, &handle).unwrap();
    assert_eq!(listed["memories"], json!([]), "{listed}");
    assert_eq!(listed["left"], json!(["notes-keeper"]), "{listed}");
}

/// While a turn holds the session's state the listing is refused at once as `turn_in_flight`,
/// rather than waiting on dispatch's one thread for the turn's length.
#[test]
fn a_listing_while_a_turn_holds_the_state_is_refused() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let directory = test_profile::project("memory-list-turn");
    std::fs::create_dir_all(&directory).unwrap();
    let directory = directory.canonicalize().unwrap();
    let (mut bridge, handle) = opened(&directory, |_| {});
    let state = std::sync::Arc::clone(&bridge.open.get(&handle).unwrap().state);
    let held = state.lock().unwrap();

    let refused = call(&mut bridge, &handle).unwrap_err();
    assert_eq!(refused.code, ErrorCode::TurnInFlight, "{}", refused.message);

    drop(held);
    let listed = call(&mut bridge, &handle).unwrap();
    assert_eq!(only_entry(&listed)["standing"], "empty", "{listed}");
}

/// A handle that names no open session is refused as one.
#[test]
fn an_unknown_session_is_refused() {
    let mut bridge = Bridge::new(Box::new(|_| {}));
    let refused = call(&mut bridge, "no-such-session").unwrap_err();
    assert!(
        matches!(refused.code, ErrorCode::NoSuchSession),
        "{}",
        refused.message
    );
}
