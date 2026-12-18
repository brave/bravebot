// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! Operator selection, invalidation and nonblocking live edits (DELEGATE-38, DELEGATE-53).
use super::*;
use crate::bridge::{Running, test_profile};
use bravebot_agent::Conversation;
use bravebot_core::trust::TrustStore;
use std::sync::Arc;

fn request(method: &str, params: Value) -> Request {
    Request {
        id: 1,
        method: method.to_string(),
        params,
    }
}

fn edit(session: &str, view: &Value, target: u64, run_ready: bool) -> Request {
    request(
        "board.setTarget",
        json!({
            "session": session, "boardId": view["boardId"], "sequence": view["sequence"],
            "target": target, "runReady": run_ready,
        }),
    )
}

fn chat() -> (tempfile::TempDir, Bridge, String, Value) {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let file = directory.path().join("settings.json");
    std::fs::write(&file, r#"{"swarm":true}"#).unwrap();
    let mut bridge = Bridge::new(Box::new(|_| {})).with_settings(Some(file.clone()));
    let mut state = State::fresh(TrustStore::new(&project));
    let mut record = state.conversation.snapshot();
    record.board = serde_json::from_value(json!([
        {"id":"a","kind":"reader","title":"private title","instruction":"private instruction","status":"failed"},
        {"id":"b","kind":"reader","title":"B","instruction":"B","status":"waiting","dependencies":["a"]},
        {"id":"c","kind":"reader","title":"C","instruction":"C","status":"waiting","dependencies":["a","b"]},
        {"id":"free","kind":"reader","title":"D","instruction":"D","status":"waiting"},
        {"id":"exhausted","kind":"reader","title":"E","instruction":"E","status":"stopped","remaining_rounds":0}
    ])).unwrap();
    state.conversation = Conversation::restored(record);
    let open = Open::opened(project.clone(), state, true, None, false);
    let settings = crate::settings::layers(Some(&project), Some(&file));
    let view = open.board.restore(&open.state.lock().unwrap(), &settings);
    let handle = bridge.mint(open);
    (directory, bridge, handle, view)
}

#[test]
fn live_target_changes_do_not_take_the_state_a_turn_holds() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (_directory, mut bridge, session, view) = chat();
    let open = bridge.open.get_mut(&session).unwrap();
    let state = Arc::clone(&open.state);
    let guard = state.lock().unwrap();
    open.running = Some(Running::start().running);
    open.board.worker.set_running(true);
    let read = request("board.get", json!({"session":session}));
    assert_eq!(bridge.dispatch(&read).unwrap()["board"], view);
    assert!(!view.to_string().contains("private"));
    assert!(bridge.dispatch_as("other", &read).is_err());
    assert!(bridge.dispatch(&edit(&session, &view, 65, false)).is_err());
    assert!(bridge.dispatch(&edit(&session, &view, 1, true)).is_err());
    let pause = edit(&session, &view, 0, false);
    let held = bridge.dispatch(&pause).unwrap();
    assert_eq!(held["started"], false);
    assert!(held["persisted"].is_null());
    assert_eq!(guard.conversation.board().target(), 0);
    assert!(bridge.dispatch(&pause).is_err());
    let raised = bridge
        .dispatch(&edit(&session, &held["board"], 3, false))
        .unwrap();
    assert_eq!(raised["board"]["target"], 3);
    assert_eq!(guard.conversation.board().target(), 3);
}

#[test]
fn a_retry_preview_is_scoped_single_use_and_invalidated_by_a_hold() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (_directory, mut bridge, session, view) = chat();
    let ask = |id: &str| {
        request(
            "board.previewRetry",
            json!({
                "session":session, "boardId":view["boardId"], "sequence":view["sequence"], "id":id,
            }),
        )
    };
    assert!(bridge.dispatch(&ask("exhausted")).is_err());
    assert!(bridge.dispatch(&ask("b")).is_err());
    let preview = bridge.dispatch(&ask("a")).unwrap();
    assert_eq!(preview["affected"], json!(["b", "c"]));
    assert_eq!(preview["status"], "failed");
    let key = json!({"session":session, "preview":preview["preview"]});
    assert!(
        bridge
            .dispatch(&request("board.cancelRetry", key.clone()))
            .is_ok()
    );
    assert!(
        bridge
            .dispatch(&request("board.confirmRetry", key))
            .is_err()
    );
    let next = bridge.dispatch(&ask("a")).unwrap();
    let stale = request(
        "board.confirmRetry",
        json!({"session":session, "preview":next["preview"]}),
    );
    let held = bridge.dispatch(&edit(&session, &view, 0, false)).unwrap();
    assert_eq!(held["persisted"], true);
    assert!(bridge.dispatch(&stale).is_err());
    assert!(bridge.dispatch(&ask("a")).is_err());
    assert!(
        bridge
            .dispatch(&edit(&session, &held["board"], 2, false))
            .is_err()
    );
    let state = bridge.open[&session].state.lock().unwrap();
    assert_eq!(state.conversation.board().target(), 0);
    assert_eq!(state.turns, 0);
    let saved = bravebot_session::sessions::load(
        &bridge.open[&session].project,
        state.handle.as_ref().unwrap().id(),
    )
    .unwrap();
    assert_eq!(saved.conversation.board[0].board_target, Some(0));
    assert_eq!(saved.turns, 0);
    assert_eq!(
        state.conversation.board().tasks()[0].status().as_str(),
        "failed"
    );
}

#[test]
fn an_unwritten_target_still_applies_to_the_open_session() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    bravebot_core::incognito::engage();
    let (_directory, mut bridge, session, view) = chat();
    let held = bridge.dispatch(&edit(&session, &view, 0, false)).unwrap();
    assert_eq!(held["persisted"], false);
    assert_eq!(held["started"], false);
    assert_eq!(held["board"]["target"], 0);
    let state = bridge.open[&session].state.lock().unwrap();
    assert_eq!(state.conversation.board().target(), 0);
}

#[test]
fn retry_keys_cannot_be_swapped_between_sessions_or_cross_a_replacement() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (_directory, mut bridge, session, view) = chat();
    let (_other, mut second, other, other_view) = chat();
    let other = bridge.mint(second.open.remove(&other).unwrap());
    let ask = |session: &str, view: &Value| {
        request(
            "board.previewRetry",
            json!({
                "session":session, "boardId":view["boardId"], "sequence":view["sequence"], "id":"a"
            }),
        )
    };
    let first = bridge.dispatch(&ask(&session, &view)).unwrap();
    let second = bridge.dispatch(&ask(&other, &other_view)).unwrap();
    let confirm = |session: &str, selected: &Value| {
        request(
            "board.confirmRetry",
            json!({"session":session, "preview":selected["preview"]}),
        )
    };
    assert!(bridge.dispatch(&confirm(&other, &first)).is_err());
    assert!(bridge.dispatch(&confirm(&session, &second)).is_err());
    assert!(bridge.open[&other].board.preview.is_some());
    assert!(bridge.open[&session].board.preview.is_some());

    // Identical rows still describe a different board after a restore.
    {
        let mut state = bridge.open[&session].state.lock().unwrap();
        state.conversation = Conversation::restored(state.conversation.snapshot());
    }
    assert!(bridge.dispatch(&confirm(&session, &first)).is_err());
    assert!(bridge.open[&session].board.preview.is_none());
    assert!(bridge.dispatch(&edit(&session, &view, 0, false)).is_err());
    assert_eq!(bridge.open[&session].state.lock().unwrap().turns, 0);
}

#[test]
fn an_unanswered_trust_question_refuses_idle_board_changes() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (_directory, mut bridge, session, view) = chat();
    bridge.open.get_mut(&session).unwrap().answered_trust = false;
    assert!(bridge.dispatch(&edit(&session, &view, 0, false)).is_err());
    assert!(bridge.dispatch(&edit(&session, &view, 2, true)).is_err());
    assert!(bridge.dispatch(&request("board.previewRetry", json!({
        "session":session, "boardId":view["boardId"], "sequence":view["sequence"], "id":"a"
    }))).is_err());
    let state = bridge.open[&session].state.lock().unwrap();
    assert_eq!(state.conversation.board().target(), 64);
    assert_eq!(state.turns, 0);
}

#[test]
fn only_the_current_board_in_this_session_can_be_edited() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (_directory, mut bridge, session, view) = chat();
    let (_other, _bridge, _handle, other_view) = chat();
    assert!(
        bridge
            .dispatch(&edit(&session, &other_view, 0, false))
            .is_err()
    );
    let held = bridge.dispatch(&edit(&session, &view, 0, false)).unwrap();
    let file = bridge.settings.clone().unwrap();
    std::fs::write(&file, r#"{"swarm":false}"#).unwrap();
    assert!(bridge.dispatch(&edit(&session, &view, 0, false)).is_err());
    let disabled = bridge
        .dispatch(&request("board.get", json!({"session":session})))
        .unwrap();
    assert_eq!(disabled["board"]["controls"], false);
    assert_eq!(disabled["board"]["target"], 0);
    assert_eq!(disabled["board"]["boardId"], held["board"]["boardId"]);
    std::fs::write(file, r#"{"swarm":true}"#).unwrap();
    let enabled = bridge
        .dispatch(&request("board.get", json!({"session":session})))
        .unwrap();
    assert_eq!(enabled["board"]["controls"], true);
    assert_eq!(enabled["board"]["target"], 0);
    assert_eq!(enabled["board"]["boardId"], held["board"]["boardId"]);
    assert_ne!(enabled["board"]["sequence"], disabled["board"]["sequence"]);
}

#[test]
fn operator_turns_take_the_bot_and_its_pinned_model_from_the_saved_chat() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (directory, mut bridge, session, view) = chat();
    let open = bridge.open.get_mut(&session).unwrap();
    let id = open
        .state
        .lock()
        .unwrap()
        .handle_or_begin(&open.project)
        .id()
        .to_string();
    let row = json!({
        "slug":"reviewer","name":"Reviewer","purpose":"Review code",
        "definition":"reviewer","model":"local/pinned","home":directory.path(),
        "conversations":[{"directory":open.project,"id":id}],
    });
    let mut other = row.clone();
    other["slug"] = json!("second-reviewer");
    other["model"] = json!("local/other");
    other["conversations"] = json!([
        {"directory":directory.path(),"id":id},
        {"directory":open.project,"id":"other-chat"}
    ]);
    bravebot_agent::bots::replace(directory.path(), &[other, row]).unwrap();
    let mut request = edit(&session, &view, 2, true);
    request.params["definition"] = json!("impostor");
    request.params["model"] = json!("local/selected");
    request.params["address"] = json!("impostor");
    let action = Action::Release(Edit::read(&request).unwrap());
    let internal = operator_request(open, &request, &action).unwrap();
    assert_eq!(internal.params["definition"], "reviewer");
    assert_eq!(internal.params["model"], "local/pinned");
    assert!(internal.params.get("address").is_none());
    let retry = open
        .state
        .lock()
        .unwrap()
        .conversation
        .board()
        .snapshot()
        .retries()
        .next()
        .unwrap();
    open.standing.stand_under_bot("reviewer".into());
    let internal = operator_request(open, &request, &Action::Retry(retry)).unwrap();
    assert_eq!(internal.params["definition"], "reviewer");
    assert_eq!(internal.params["model"], "local/pinned");
    assert!(
        crate::bots::board_bot(directory.path(), Some("other-chat"), &Default::default())
            .unwrap()
            .is_none()
    );
}

#[test]
fn bot_fallback_requires_no_recorded_owner_and_a_unique_standing_definition() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (directory, mut bridge, session, _view) = chat();
    let open = bridge.open.get_mut(&session).unwrap();
    open.standing.stand_under_bot("reviewer".into());
    let lookup = |id| crate::bots::board_bot(&open.project, id, &open.standing);
    let first = json!({
        "slug":"first","name":"First","purpose":"Review code",
        "definition":"reviewer","model":"local/one","home":directory.path(),
        "conversations":[{"directory":open.project,"id":"shared"}],
    });
    let mut second = json!({
        "slug":"second","name":"Second","purpose":"Review code",
        "definition":"other","model":"local/two","home":directory.path(),
        "conversations":[{"directory":open.project,"id":"shared"},{"directory":open.project,"id":"mismatch"}],
    });
    bravebot_agent::bots::replace(directory.path(), &[first.clone(), second.clone()]).unwrap();
    assert_eq!(
        lookup(None).unwrap().unwrap().model.as_deref(),
        Some("local/one")
    );
    // Two owners are ambiguous even if one matches the standing definition.
    assert_eq!(
        lookup(Some("shared")).unwrap_err().code,
        ErrorCode::AgentMissing
    );
    // An exact owner with a conflicting definition must never fall back to another bot.
    assert_eq!(
        lookup(Some("mismatch")).unwrap_err().code,
        ErrorCode::AgentMissing
    );
    second["definition"] = json!("reviewer");
    bravebot_agent::bots::replace(directory.path(), &[first, second]).unwrap();
    assert_eq!(lookup(None).unwrap_err().code, ErrorCode::AgentMissing);
    assert_eq!(
        lookup(Some("unrecorded")).unwrap_err().code,
        ErrorCode::AgentMissing
    );
    assert_eq!(
        lookup(Some("shared")).unwrap_err().code,
        ErrorCode::AgentMissing
    );
}

#[test]
fn invalid_model_cannot_release_and_changed_settings_publish_a_refusal() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let (_directory, mut bridge, session, view) = chat();
    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = Arc::clone(&events);
    bridge.emitter =
        crate::emit::Emitter::new(Box::new(move |event| kept.lock().unwrap().push(event)));
    let mut release = edit(&session, &view, 4, true);
    release.params["model"] = json!({"prompt":"other"});
    assert_eq!(
        bridge.dispatch(&release).unwrap_err().code,
        ErrorCode::BadRequest
    );
    assert_eq!(
        bridge.open[&session]
            .state
            .lock()
            .unwrap()
            .conversation
            .board()
            .target(),
        64
    );
    std::fs::write(bridge.settings.as_ref().unwrap(), r#"{"swarm":false}"#).unwrap();
    assert_eq!(
        bridge.dispatch(&release).unwrap_err().code,
        ErrorCode::BoardDisabled
    );
    let events = events.lock().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].name, "board");
    assert_eq!(events[0].data["controls"], false);
    assert_eq!(events[0].data["target"], 64);
}
