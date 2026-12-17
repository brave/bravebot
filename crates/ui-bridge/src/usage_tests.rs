// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! A usage update follows each round, with the tokens the driver's own conversation holds against
//! the conversation budget BACKEND-7 holds for the model, and a cost only where the session has
//! spent one (ACP-18).

use super::*;
use crate::emit::Emitter;
use bravebot_agent::report::Request;
use bravebot_agent::{SpendLimit, Spent};

/// An emitter nobody is listening to but this channel, and what it hears.
#[expect(
    clippy::let_underscore_must_use,
    reason = "the test reads what was sent, and a send after it stops listening is not a fault"
)]
fn heard_events() -> (Emitter, Receiver<(&'static str, Value)>) {
    let (sender, heard) = std::sync::mpsc::channel();
    let emitter = Emitter::new(Box::new(move |event| {
        let _ = sender.send((event.name, event.data));
    }));
    (emitter, heard)
}

/// A reporter measuring usage against `window`, sharing `spend_limit`, and what it sends.
fn measuring(
    window: u64,
    spend_limit: SpendLimit,
) -> (BridgeReporter, Receiver<(&'static str, Value)>) {
    let (emitter, heard) = heard_events();
    let reporter = BridgeReporter::new(emitter, "s1").measuring_usage(window, spend_limit);
    (reporter, heard)
}

fn a_request() -> Request {
    Request {
        usage: bravebot_aichat::protocol::Usage::default(),
        from: None,
        interval: None,
        since_previous_request_ms: None,
    }
}

fn a_spend(context_tokens: u64) -> Spent {
    Spent {
        context_tokens,
        ..Default::default()
    }
}

/// A credential spent through the one public path that counts one against a [`SpendLimit`]
/// (`Counted::spend_one`), since [`SpendLimit::add_credit`] is private to `bravebot-agent`.
struct Wallet;

impl bravebot_agent::shared::Spends for Wallet {
    fn spend_one(&self) -> bravebot_aichat::SubscriptionCredential {
        bravebot_aichat::SubscriptionCredential {
            key: bravebot_config::Secret::new("a-lent-key"),
        }
    }
}

fn spend_a_credit(limit: &SpendLimit) {
    use bravebot_agent::shared::Spends;
    bravebot_agent::shared::Counted::new(&Wallet, limit.clone()).spend_one();
}

/// Of the events heard, the data of the one named `usage`, if any.
fn usage_of(heard: &Receiver<(&'static str, Value)>) -> Option<Value> {
    heard
        .try_iter()
        .find(|(name, _)| *name == "usage")
        .map(|(_, data)| data)
}

/// ACP-18: a round's `request_spent` sends a `usage` event with the tokens the request left in
/// context and the window the reporter was given, and request_spent also reports the cumulative
/// total through `Reporter::spent`.
#[test]
fn a_round_sends_a_usage_update_with_the_tokens_in_context_and_the_window() {
    let (mut reporter, heard) = measuring(128_000, SpendLimit::default());

    reporter.request_spent(a_request(), a_spend(4_200));

    let usage = usage_of(&heard);
    assert_eq!(usage, Some(json!({ "used": 4_200, "size": 128_000 })));
    // request_spent also reports the cumulative total through Reporter::spent.
    assert_eq!(reporter.spent(), Some(a_spend(4_200)));
}

/// A reporter nobody called `measuring_usage` on sends no usage update at all: the number is never
/// invented, and a caller that does not hold a window for the model gets silence instead of a
/// guess.
#[test]
fn a_reporter_given_no_window_sends_no_usage_update() {
    let (emitter, heard) = heard_events();
    let mut reporter = BridgeReporter::new(emitter, "s1");

    reporter.request_spent(a_request(), a_spend(4_200));

    assert_eq!(usage_of(&heard), None);
}

/// The cost is sent only where the session has spent a credit. The first round of a session that
/// never does carries no `cost` field at all, never one invented as zero.
#[test]
fn a_usage_update_carries_no_cost_until_the_session_spends_one() {
    let (mut reporter, heard) = measuring(50_000, SpendLimit::default());

    reporter.request_spent(a_request(), a_spend(900));

    let usage = usage_of(&heard).unwrap();
    assert!(usage.get("cost").is_none(), "{usage}");
}

/// Once the session has spent a credit, every later usage update carries the cumulative total as
/// the protocol's cost, in the unit the session spends (`credits`), and not as tokens or money.
#[test]
fn a_usage_updates_cost_is_the_sessions_cumulative_credits_once_it_has_spent_one() {
    let limit = SpendLimit::default();
    spend_a_credit(&limit);
    spend_a_credit(&limit);
    let (mut reporter, heard) = measuring(50_000, limit);

    reporter.request_spent(a_request(), a_spend(900));

    let usage = usage_of(&heard).unwrap();
    assert_eq!(
        usage["cost"],
        json!({ "amount": 2.0, "currency": "credits" })
    );
}
