// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! BACKEND-82: the terminal client says once that the service refused the service tier an
//! `amazon-bedrock` entry asks for, and `/status` draws the tier the entry states.

use super::*;

/// A configuration whose default model is served by an `amazon-bedrock` entry that states `tier`
/// in `options.serviceTier` and names `model`.
fn a_config_asking_for_a_tier(model: &str, tier: &str) -> Config {
    let mut config = a_config_with_a_named_roster();
    config.providers = bravebot_config::Settings::parse(&format!(
        r#"{{"provider": {{"amazon-bedrock": {{
            "options": {{"region": "us-east-1", "serviceTier": "{tier}"}},
            "models": {{"{model}": {{}}}}
        }}}}}}"#
    ))
    .providers()
    .to_vec();
    assert!(
        config.bedrock_for(model).is_some(),
        "the block configured no AWS entry"
    );
    config.default_model = model.to_string();
    config
}

/// How many times the session has said the service refused the tier.
fn told_of_the_refusal(session: &Session) -> usize {
    let said = t!(session_service_tier_refused).to_string();
    session
        .transcript
        .iter()
        .filter(|entry| entry.speaker == crate::state::Speaker::System && entry.text == said)
        .count()
}

/// A turn that ends after the service refused the tier says so, once: the request without the
/// tier is the one that was answered, so nothing else on the turn says the tier is not in force.
/// A later turn on the same model says nothing more, and a model that was not refused the tier
/// says nothing. A second model refused the tier is said once more, and going back to the first
/// says nothing.
///
/// Rejects an end of a turn that never asks, one that says it on every turn, one that says it
/// for a model that holds the tier, and one that says it once for the session instead of once for
/// each model.
#[test]
fn a_refused_service_tier_is_said_once_at_the_end_of_a_turn() {
    let model = "tier-note-refused-bedrock-arn";
    let config = a_config_asking_for_a_tier(model, "flex");
    let mut session = a_turn_running_on("first");
    stop_through_finish_turn_under(&mut session, &config, "first");
    assert_eq!(told_of_the_refusal(&session), 0, "said before any refusal");

    bravebot_agent::backend::record_service_tier_refused_for_test(model);
    for (turn, text) in ["second", "third", "fourth"].into_iter().enumerate() {
        type_line(&mut session, text);
        handle_key(&mut session, key(KeyCode::Enter));
        assert!(session.a_turn_is_running(), "no turn on {text}");
        stop_through_finish_turn_under(&mut session, &config, text);
        assert_eq!(
            told_of_the_refusal(&session),
            1,
            "said {} times after turn {}",
            told_of_the_refusal(&session),
            turn + 2
        );
    }

    let other = "tier-note-refused-second-bedrock-arn";
    let other_config = a_config_asking_for_a_tier(other, "flex");
    bravebot_agent::backend::record_service_tier_refused_for_test(other);
    for (turn, (text, config, said)) in [
        ("fifth", &other_config, 2),
        ("sixth", &other_config, 2),
        ("seventh", &config, 2),
    ]
    .into_iter()
    .enumerate()
    {
        type_line(&mut session, text);
        handle_key(&mut session, key(KeyCode::Enter));
        assert!(session.a_turn_is_running(), "no turn on {text}");
        stop_through_finish_turn_under(&mut session, config, text);
        assert_eq!(
            told_of_the_refusal(&session),
            said,
            "said {} times after turn {}",
            told_of_the_refusal(&session),
            turn + 5
        );
    }
}

/// A run that ends after the service refused the tier says so as a turn does.
///
/// Rejects an end of a run that never asks.
#[test]
fn a_refused_service_tier_is_said_at_the_end_of_a_manifest_run() {
    let model = "tier-note-run-bedrock-arn";
    let config = a_config_asking_for_a_tier(model, "priority");
    bravebot_agent::backend::record_service_tier_refused_for_test(model);
    let mut session = Session::new("none");
    session.begin_aside();
    let worker = std::thread::spawn(|| {
        (
            Err(bravebot_agent::TurnError::Cancelled { attempts: None }),
            Trail::new(),
            TrustStore::new("/work"),
        )
    });
    let cancel = Cancel::new();
    cancel.cancel();

    finish_manifest_run(
        &mut session,
        &config,
        &workspace_for_test(),
        worker,
        &mut TrustStore::new("/work"),
        &cancel,
        &crate::manifest_run::Run::default(),
        "summarise",
    );

    assert_eq!(told_of_the_refusal(&session), 1, "the run did not say it");
}

/// BACKEND-82: `/status` is built from the session and the configuration, so its `Service tier`
/// row names the tier the entry states, and says so where the service refused it. The faults it
/// rejects are a report built with no tier, which draws no row, and one that never reads the
/// refusal.
#[test]
fn the_status_of_a_session_names_the_service_tier_its_entry_states() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    the_profiles_state_directory();
    let root = crate::test_profile::project("bravebot-app-status-service-tier");
    std::fs::create_dir_all(&root).unwrap();
    let workspace = Workspace::new(&root).unwrap();
    let stored = bravebot_session::sessions::Handle::begin(
        &root,
        bravebot_session::sessions::Front::Terminal,
        bravebot_stamp::BUILD,
    );
    let model = "tier-status-bedrock-arn";
    let config = a_config_asking_for_a_tier(model, "flex");
    let session = Session::new("none");
    let row = |config: &Config| {
        status_report(&session, &stored, &workspace, None, config, None)
            .lines
            .into_iter()
            .find(|line| line.label == t!(status_service_tier))
            .map(|line| line.value)
    };

    assert_eq!(row(&config), Some("flex".to_string()));

    bravebot_agent::backend::record_service_tier_refused_for_test(model);
    assert_eq!(
        row(&config),
        Some(t!(status_service_tier_refused, tier = "flex").to_string())
    );

    let stating_none = a_config_with_a_named_roster();
    assert_eq!(row(&stating_none), None, "a row for an entry with no tier");
}
