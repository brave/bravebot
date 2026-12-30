//! The one request that may follow a one-shot reply that is off its schema (CLI-47).
//!
//! It is not a turn. The request holds no tools and no conversation: a fixed instruction, the
//! person's schema and the finished reply, and the planner is not asked anything again. How many
//! may be made, none or one, is the person's flag, read before the run begins.
//!
//! The reply is read here only through [`Policy::present`], so a reply the planner could not be
//! shown is neither checked nor sent, and whether a request is made is never decided by untrusted
//! bytes (LABEL-5).

use std::time::Instant;

use bravebot_aichat::protocol::{ChatRequest, Message, ResponseFormat, Usage};
use bravebot_aichat::{Subscription, SubscriptionCredential};
use bravebot_config::Config;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::Sink;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::reference::Presentation;
use bravebot_core::slot::{SlotId, SlotStore};
use bravebot_core::trust::TrustStore;
use bravebot_core::value::Labelled;
use bravebot_net::Egress;

use crate::outcome::{Purpose, Spent};
use crate::output_schema::OutputSchema;
use crate::processor::Chat;
use crate::spend_limit::SpendLimit;
use crate::turn::{Outcome, Task};

const INSTRUCTION: &str = "\
You rewrite one reply so that it matches a JSON Schema. You have no tools and no memory: your \
whole output is the rewritten reply. Output exactly one JSON value that satisfies the schema, with \
no preamble and no code fence. Keep what the reply says, and add nothing it does not support.";

/// What the request came to.
#[derive(Debug, Default)]
pub struct Repaired {
    /// A reply that matches the schema, on one line as [`OutputSchema::check`] writes it. `None`
    /// where no request was made, or its answer did not match.
    pub reply: Option<String>,
    /// What the request cost, to be added to what the run spent.
    pub spent: Spent,
    /// What to tell the person about the model the request named, in the driver's words.
    pub notice: Option<String>,
    /// The model that answered a request asked of the run's own model, for the caller to compare
    /// with the one in force (CLI-10). `None` where `processorModel` named the model, which
    /// `notice` reports, or where no answer came.
    pub served: Option<String>,
}

/// A subscription that counts each credential it gives out against the run's spend limit, as a
/// turn's own requests are counted (TURN-8).
struct Counting<'a, T: Subscription> {
    inner: &'a mut T,
    limit: SpendLimit,
}

impl<T: Subscription> Subscription for Counting<'_, T> {
    fn next_credential(&mut self) -> SubscriptionCredential {
        let credential = self.inner.next_credential();
        self.limit.add_credit();
        credential
    }
}

/// Whether the run has used up a limit its person gave it, so that no further request is sent.
fn out_of_budget(task: &Task, spent_tokens: u64, wall_ms: u64) -> bool {
    let tokens = task.limits.tokens.is_some_and(|most| spent_tokens >= most);
    let seconds = task
        .limits
        .seconds
        .is_some_and(|most| wall_ms / 1000 >= most);
    let spend = task.spend_limit.limit().is_some_and(|limit| {
        crate::spend_limit::spent_in(limit.unit, &task.spend_limit, spent_tokens) >= limit.figure
    });
    tokens || seconds || spend
}

/// Ask once for the finished reply in the shape `schema` names, where it is not already in it.
///
/// `model` is the run's own, used unless `processorModel` names another. The schema is sent with
/// the request only to the run's own model, the one that was checked for taking it (CLI-28).
#[expect(
    clippy::too_many_arguments,
    reason = "each is a separate part of the finished run the repair is checked against"
)]
pub fn repair<S: Sink>(
    config: &Config,
    egress: &Egress,
    task: &Task,
    schema: &OutputSchema,
    outcome: &Outcome,
    model: &str,
    trust: TrustStore,
    sink: &mut S,
    cancel: &bravebot_core::cancel::Cancel,
) -> Repaired {
    let mut repaired = Repaired::default();
    if out_of_budget(task, outcome.tokens, outcome.timing.wall_ms) {
        return repaired;
    }
    let mut routing = Routing::new();
    routing.insert_trusted("task", "rewrite one reply to match the output schema");
    let capabilities = CapabilitySet::from_iter([Capability::WebFetch]);
    let Ok(policy) = Policy::begin(routing, ReleasePlan::new(), capabilities, sink) else {
        return repaired;
    };
    let mut policy = policy
        .with_trust(trust)
        .resuming(outcome.answer.label().integrity);

    // An empty reply says nothing to rewrite, so a value made of it would be the request's own.
    if let Some(body) = shown(&mut policy, "the finished reply", &outcome.answer)
        && !body.trim().is_empty()
        && schema.check(&body).is_err()
    {
        send(
            &mut policy,
            config,
            egress,
            task,
            schema,
            &body,
            model,
            cancel,
            &mut repaired,
        );
    }
    policy.finish();
    repaired
}

/// The text of `value` where the kernel lets the planner see it, which is where the driver may
/// read it too.
fn shown<S: Sink>(
    policy: &mut Policy<'_, S>,
    origin: &str,
    value: &Labelled<String>,
) -> Option<String> {
    match policy.present(
        "output_repair",
        SlotId::new("output_repair"),
        origin,
        value,
        &mut SlotStore::new(),
    ) {
        Ok(Presentation::Visible(body)) => Some(body),
        Ok(Presentation::Quarantined(_)) | Err(_) => None,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "each is a separate part of the one request"
)]
fn send<S: Sink>(
    policy: &mut Policy<'_, S>,
    config: &Config,
    egress: &Egress,
    task: &Task,
    schema: &OutputSchema,
    body: &str,
    session_model: &str,
    cancel: &bravebot_core::cancel::Cancel,
    repaired: &mut Repaired,
) {
    let configured = config.processor();
    let named = configured.is_some();
    let model = match crate::compact::named_model_or_session(
        config,
        egress,
        configured,
        Some(session_model),
    ) {
        Ok(model) => model,
        Err(refusal) => {
            repaired.notice = Some(crate::report::processor_model_refusal(&refusal));
            return;
        }
    };
    let model = model.as_ref();

    let messages = vec![
        Message::system(INSTRUCTION.to_string()),
        Message::user(format!(
            "The JSON Schema:\n{}\n\nThe reply to rewrite:\n{body}",
            schema.value()
        )),
    ];
    policy.record_processor_model("output_repair", model);
    let request = ChatRequest::new(model, messages).giving_up_its_conversation();
    let request = if model == session_model {
        request.with_response_format(Some(ResponseFormat::json_schema(schema.value().clone())))
    } else {
        request
    };

    let mut subscription = crate::turn::discover_subscription(config, egress, Some(model));
    let mut counting = subscription.as_mut().map(|inner| Counting {
        inner,
        limit: task.spend_limit.clone(),
    });
    let mut chat = Chat::new(config, egress, task.account_session())
        .spending(counting.as_mut())
        .stoppable_by(cancel);
    let began = Instant::now();
    let completion = chat
        .backend(model)
        .complete_streaming(policy, &request, |_| {});
    let took = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
    repaired.spent.timing.wall_ms = took;
    repaired.spent.timing.inference_ms = took;

    let completion = match completion {
        Ok(completion) => completion,
        Err(failure) => {
            if let Some(usage) = failure.completed_usage() {
                charge(&mut repaired.spent, usage);
            }
            return;
        }
    };
    charge(&mut repaired.spent, completion.usage);
    if !named {
        repaired.served = Some(completion.model.clone());
    }
    // Compared as a processor's model is (PROC-13): against the name that was sent, and never where
    // the name is a handle the reply resolves.
    if named
        && crate::backend::Backend::reports_the_model_it_was_asked_for(config, model)
        && crate::backend::Backend::name_as_asked(config, model) != completion.model
        && let Some(asked) = &config.processor_model
    {
        repaired.notice = Some(bravebot_i18n::t!(
            processor_model_substituted,
            model = asked
        ));
    }
    let Ok(written) = policy.adopt_model_output("output_repair", completion.content) else {
        return;
    };
    repaired.reply =
        shown(policy, "the rewritten reply", &written).and_then(|reply| schema.check(&reply).ok());
}

fn charge(spent: &mut Spent, usage: Usage) {
    spent.add_request(Purpose::Processor, usage);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_config::limit::{Limit, Unit};
    use bravebot_core::label::Label;

    /// CLI-47, LABEL-5: a reply the planner could not be shown is not read, so it is neither
    /// checked nor sent. Rejects reading the reply without the kernel's answer on its label.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn only_a_reply_the_planner_may_read_is_given_to_the_repair() {
        let mut sink = bravebot_core::event::RecordingSink::default();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .expect("a policy");

        let trusted = Labelled::new("plain".to_string(), Label::trusted_public());
        assert_eq!(
            shown(&mut policy, "reply", &trusted).as_deref(),
            Some("plain")
        );
        let untrusted = Labelled::new("planted".to_string(), Label::untrusted_public());
        assert_eq!(shown(&mut policy, "reply", &untrusted), None);
    }

    /// CLI-47: each limit the run was given stops the request once it is used up. Rejects a check
    /// of the token limit alone.
    #[test]
    fn each_limit_used_up_stops_the_repair() {
        let task = Task::new("judge it");
        assert!(!out_of_budget(&task, u64::MAX, u64::MAX));

        let mut tokens = Task::new("judge it");
        tokens.limits.tokens = Some(10);
        assert!(!out_of_budget(&tokens, 9, 0));
        assert!(out_of_budget(&tokens, 10, 0));

        let mut seconds = Task::new("judge it");
        seconds.limits.seconds = Some(2);
        assert!(!out_of_budget(&seconds, 0, 1999));
        assert!(out_of_budget(&seconds, 0, 2000));

        let mut spend = Task::new("judge it");
        spend.spend_limit = SpendLimit::new(Some(Limit {
            figure: 10,
            unit: Unit::Tokens,
        }));
        assert!(!out_of_budget(&spend, 9, 0));
        assert!(out_of_budget(&spend, 10, 0));
    }
}
