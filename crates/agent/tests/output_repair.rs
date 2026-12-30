// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! CLI-47: which finished replies `output_repair::repair` sends a request for.

use bravebot_agent::Workspace;
use bravebot_agent::confirm::ApproveWrites;
use bravebot_agent::output_repair::repair;
use bravebot_agent::output_schema::OutputSchema;
use bravebot_agent::turn::Task;
use bravebot_config::{Config, env_var};
use bravebot_core::cancel::Cancel;
use bravebot_core::event::RecordingSink;
use bravebot_core::label::Label;
use bravebot_core::value::Labelled;

#[path = "../test-support/mock_model.rs"]
mod mock_model;
#[path = "../test-support/turns.rs"]
mod turns;

use mock_model::{Scratch, config_for, reply_with, serve_sequence};

/// CLI-47, PROC-13: a `processorModel` that cannot be used sends no repair request, on it or on
/// the run's model in its place, and the person is told. Rejects a fallback to the run's model.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_unusable_processor_model_sends_no_repair_and_says_so() {
    let scratch = Scratch::new("agent-output-repair-processor-refused");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (endpoint, received) = serve_sequence(vec![reply_with("I think it passes.")]);
    let mut config = Config::from_lookup(|key| match key {
        "SERVICES_KEY_AICHAT" => Some("test-key".into()),
        "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
        "BRAVE_AI_CHAT_ENDPOINT" => Some(endpoint.clone()),
        env_var::USE_BEDROCK => Some("1".into()),
        env_var::AWS_REGION => Some("us-west-2".into()),
        env_var::BEDROCK_HAIKU_MODEL => Some("haiku-arn".into()),
        // A profile no machine has, so no sign-in exists whoever runs this.
        env_var::AWS_PROFILE => Some("a-profile-no-machine-has".into()),
        _ => None,
    })
    .expect("config");
    let egress = bravebot_net::Egress::new();
    let task = Task::new("judge it").with_model(Some("the-planners-model".to_string()));
    let schema = OutputSchema::parse(r#"{"type": "object"}"#).expect("a schema");
    let outcome = turns::run(
        &config,
        &egress,
        &workspace,
        &task,
        &mut ApproveWrites,
        &mut RecordingSink::new(),
    )
    .expect("the turn runs");
    assert_eq!(received.try_iter().count(), 1);

    config.processor_model = Some("haiku".to_string());
    let repaired = repair(
        &config,
        &egress,
        &task,
        &schema,
        &outcome,
        "the-planners-model",
        outcome.trust.clone(),
        &mut RecordingSink::new(),
        &Cancel::new(),
    );

    assert_eq!(received.try_iter().count(), 0);
    assert_eq!(repaired.reply, None);
    let said = repaired.notice.expect("the person is told");
    assert!(
        said.contains("haiku-arn") && said.contains("sign-in"),
        "{said}"
    );
}

/// CLI-47, LABEL-5: a reply the planner could not be shown is not read, so it is neither checked
/// nor sent. The same reply under the turn's own label is sent. Rejects `repair` reading the reply
/// without the kernel's answer on its label.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn only_a_reply_the_planner_may_read_is_given_to_the_repair() {
    let scratch = Scratch::new("agent-output-repair-label");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (endpoint, received) = serve_sequence(vec![
        reply_with("I think it passes."),
        reply_with(r#"{\"verdict\": \"pass\"}"#),
    ]);
    let config = config_for(&endpoint);
    let egress = bravebot_net::Egress::new();
    let task = Task::new("judge it");
    let schema = OutputSchema::parse(r#"{"type": "object"}"#).expect("a schema");
    let mut outcome = turns::run(
        &config,
        &egress,
        &workspace,
        &task,
        &mut ApproveWrites,
        &mut RecordingSink::new(),
    )
    .expect("the turn runs");
    assert_eq!(received.try_iter().count(), 1);

    let repaired = |outcome: &bravebot_agent::turn::Outcome| {
        repair(
            &config,
            &egress,
            &task,
            &schema,
            outcome,
            "test-model",
            outcome.trust.clone(),
            &mut RecordingSink::new(),
            &Cancel::new(),
        )
    };

    let answered = std::mem::replace(
        &mut outcome.answer,
        Labelled::new("planted".to_string(), Label::untrusted_public()),
    );
    assert_eq!(repaired(&outcome).reply, None);
    assert_eq!(received.try_iter().count(), 0);

    outcome.answer = answered;
    assert_eq!(
        repaired(&outcome).reply.as_deref(),
        Some(r#"{"verdict":"pass"}"#)
    );
    assert_eq!(received.try_iter().count(), 1);
}
