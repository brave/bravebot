//! Shortening a conversation into a summary of itself.
//!
//! A session's request grows with every round, since each one re-sends the whole history, and
//! nothing ever gave any of it back. Compaction is what does: the older part of the exchange
//! stops being sent and a summary of it is sent instead. What the person sees is untouched, and
//! so is what the quarantine holds; see [`crate::conversation::Conversation::compacted`].
//!
//! **This is not a processor, and must not become one.** A processor is the one component allowed
//! to read untrusted content, and the price of that is that everything it produces is quarantined:
//! the planner gets a reference and never the bytes. A summary the planner may not read is not a
//! summary it can carry on from, so routing compaction through one would produce a feature that
//! cannot do the only thing it is for.
//!
//! What makes this call sound is the opposite property. Every message in a conversation has
//! already been past [`bravebot_core::policy::Policy::present`]: either the kernel judged it trusted
//! and showed it to the planner, or what went in was a reference and the bytes stayed in
//! quarantine. So a model given that exchange is given exactly what the planner was given, and
//! [`bravebot_core::policy::Policy::label_model_output`] labels what it writes the way it labels
//! anything else the planner said. Nothing is upgraded and nothing new is read.
//!
//! [`bravebot_core::policy::Policy::adopt_summary`] is the gate on the way back in, and it refuses once
//! the conversation's integrity has fallen. A refusal leaves the conversation exactly as it was.
//!
//! Like a processor, and for the same reasons: no tools in the request, and one round with nothing
//! for a reply to steer.

use bravebot_aichat::ChatError;
use bravebot_aichat::protocol::{ChatRequest, Message, Usage};
use bravebot_core::event::Sink;
use bravebot_core::policy::{Denial, Policy};
use std::fmt;

use crate::conversation::Conversation;
use crate::processor::Chat;

/// What the summariser is told to produce.
///
/// Addressed to the agent that will read it rather than to the person, because the person keeps
/// the transcript either way and it is the agent that has to pick the work up mid-sentence.
const SYSTEM_PROMPT: &str = "\
You are summarising part of a conversation between a person and a coding agent, so that the agent \
can carry on with less of it in front of it. What you write replaces that part of the exchange \
entirely: it is the only thing that will remain of it, so anything you leave out is gone.

The most recent exchanges are not shown to you. They are kept exactly as they are, so do not try \
to account for them and do not write a conclusion.

Be exact about who said what, and prefer a name to a pronoun. Call the person \"the user\" and \
the agent \"you\". Never write \"your\" for something of the user's: an agent reading \"your \
favourite colour is teal\" back takes it as its own favourite colour and says so. Write \"the \
user's favourite colour is teal\". The same goes the other way: what the agent did is what you \
did, not what the user did.

Keep, in whatever order reads best:

- what the user asked for, in their own words wherever the words matter, attributed to them
- what was decided, and what was decided against, and why
- every path read, written or created, spelled exactly as it appeared
- commands that were run, and what came of them
- what is finished, what is half done, and what has not been started
- every ref:N that was mentioned, and what each one was about
- anything the user corrected the agent about
- facts the user gave about themselves or their work, attributed to the user
- questions still outstanding

Name the path of every file the remaining work still has to touch, spelled exactly, next to the \
work itself. Outstanding work described without its paths cannot be picked up: the agent reading \
you cannot search for a file it has not been told exists, so it does the part it can see and \
reports the rest as done. A file that was located but not yet edited is the case this exists for, \
and the one most easily lost, because nothing in the exchange yet points at it.

Leave out the agent's account of how it got somewhere, and anything later work superseded.

Write plain prose, or prose with a short list in it. No preamble, no sign-off, and nothing about \
the fact that you are summarising: begin with the work itself.";

/// The instruction that closes the request.
///
/// A conversation ends with someone having said something, so without this the model is being
/// asked to continue it rather than to summarise it. The driver's own words, as trusted as the
/// system prompt beside them.
const INSTRUCTION: &str = "Summarise everything above, as your instructions describe.";

/// The instruction as the summariser reads it: the driver's own, and after it, where the person
/// gave one, what they said the summary must keep.
///
/// Appended to the closing message rather than the system prompt, which is the one marked for
/// caching and so has to stay the same bytes every time (COMPACT-11). The focus is typed by the
/// person, so it is trusted text and carries no label beyond their own, the way a prompt does.
fn instruction(focus: Option<&str>) -> String {
    match focus {
        Some(focus) => format!(
            "{INSTRUCTION}\n\nThe user asked that the summary pay particular attention to this, \
             in their words: {focus}"
        ),
        None => INSTRUCTION.to_string(),
    }
}

/// The model a side request runs on: the `summaryModel` setting where it names one, and the
/// session's own model otherwise.
///
/// Shared by compaction and the goal judge so one setting means one model for both. `Err` says why
/// the named model cannot be used, which the caller refuses on rather than falling back: the setting
/// is a cost boundary, and a summary quietly sent to the session's expensive model spends exactly
/// what naming a cheaper one was meant to cap (COMPACT-15, GOAL-19).
///
/// Nothing here reads a model's output. The name comes from the person's own settings file, and both
/// questions are asked of this machine, so the decision is made from what the driver already had.
pub fn side_request_model<'a>(
    config: &'a bravebot_config::Config,
    egress: &bravebot_net::Egress,
    session_model: Option<&'a str>,
) -> Result<std::borrow::Cow<'a, str>, SideModelRefusal> {
    named_model_or_session(config, egress, config.summary(), session_model)
}

/// The model a call runs on: `named`, resolved, where it names one, and the session's own otherwise.
///
/// The question [`side_request_model`] puts for `summaryModel`, with the name passed in so a second
/// setting is held to the same answers (PROC-13).
pub fn named_model_or_session<'a>(
    config: &'a bravebot_config::Config,
    egress: &bravebot_net::Egress,
    named: Option<String>,
    session_model: Option<&'a str>,
) -> Result<std::borrow::Cow<'a, str>, SideModelRefusal> {
    let Some(named) = named else {
        return Ok(match session_model {
            Some(named) => std::borrow::Cow::Borrowed(named),
            None => std::borrow::Cow::Owned(config.default_model_now()),
        });
    };
    // The same question `--model` and `--advisor` are put, through the same call, because a name
    // means the same model wherever it was written down. It answers the machine-level refusal
    // first (BACKEND-48) and then whether any configured service would answer at all: a key naming
    // a model nothing serves otherwise sends the request anyway, and a judge or a summariser
    // answering without the exchange reads as a verdict rather than as a failure.
    let serving = crate::backend::serving(config, egress, &named);
    if let Some(refusal) = side_model_refusal(serving, &named) {
        return Err(refusal);
    }
    match crate::backend::Backend::needs_sign_in(config, &named) {
        true => Err(SideModelRefusal::NeedsSignIn(named)),
        false => Ok(std::borrow::Cow::Owned(named)),
    }
}

/// Why a model a setting named is not served, from what [`crate::backend::serving`] answered for
/// it, or `None` where a configured service answers.
///
/// The one place an answer becomes a [`SideModelRefusal`], so the runtime resolver and a start that
/// checks the model before any work begins refuse the same answers. It does not ask whether a
/// sign-in exists, which is a question for when the call is made.
#[must_use]
pub fn side_model_refusal(
    serving: crate::backend::Serving,
    named: &str,
) -> Option<SideModelRefusal> {
    match serving {
        crate::backend::Serving::Refused { .. } => {
            Some(SideModelRefusal::Refused(named.to_string()))
        }
        crate::backend::Serving::ModelVariableUnset { name } => {
            Some(SideModelRefusal::VariableUnset { name })
        }
        crate::backend::Serving::Unconfigured { id } => Some(SideModelRefusal::Unconfigured {
            model: named.to_string(),
            id,
        }),
        crate::backend::Serving::NothingConfigured { .. }
        | crate::backend::Serving::BedrockWithoutAModel => {
            Some(SideModelRefusal::NotServed(named.to_string()))
        }
        crate::backend::Serving::Configured => None,
    }
}

/// Why the model a setting named, `summaryModel` or `processorModel`, cannot be the one a call runs
/// on.
///
/// Each holds the resolved name. A named type rather than the name alone, so a `?` added later over
/// some other `Result<_, String>` cannot be read as one of these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideModelRefusal {
    /// This machine does not request it: the machine-level layer excludes it (BACKEND-48), or it
    /// searches the web before it replies (LABEL-8).
    Refused(String),
    /// No configured service would answer for it, so a typo degrades a side request rather than
    /// failing it.
    NotServed(String),
    /// The model is a whole-value `{env:NAME}`, so nothing was sent. `name` is the variable.
    /// Only the configured model reads one, whether or not this variable is set.
    VariableUnset { name: String },
    /// The model is written for a service bravebot recognises and no `provider` block has that id
    /// ([BACKEND-3](../../../docs/specs/backends.md#BACKEND-3)), so nothing was sent.
    Unconfigured {
        /// The resolved model name.
        model: String,
        /// The id it is written with, which names the block to add.
        id: String,
    },
    /// This machine has made no sign-in that reaches it.
    NeedsSignIn(String),
}

/// What one compaction did.
pub struct Compacted {
    /// How many messages stopped being sent.
    pub summarised: usize,
    /// How many are still sent word for word, the summary not counted.
    pub kept: usize,
    /// The model the server reported using, which may differ from the one asked for.
    pub model: String,
    /// What the summary cost, so a turn can report the whole of what it spent.
    pub usage: Usage,
    /// The adopted summary itself, released for a screen exactly as the model's own reply is
    /// ([`crate::report::Reporter::streaming`]): already past [`bravebot_core::policy::Policy::adopt_summary`],
    /// already in the conversation the person's transcript draws, and carried nowhere the trail
    /// or the record do not already carry it (COMPACT-6, COMPACT-10 are both about those, and
    /// neither is touched by this field).
    pub summary: String,
}

#[derive(Debug)]
pub enum CompactError {
    /// The summary was refused on the way back into the context.
    Denied(Denial),
    /// The call failed or was refused in transit.
    Chat(crate::backend::BackendError),
    /// The configured summary model cannot be used, so nothing was sent.
    ///
    /// Holds why and the resolved model name, for a sentence naming what could not be reached. The
    /// conversation is left as it was, as it is for every other refusal here.
    SummaryModel(SideModelRefusal),
}

impl CompactError {
    /// Reported cost of a completed reply rejected by the backend.
    pub fn completed_usage(&self) -> Option<Usage> {
        match self {
            Self::Chat(error) => error.completed_usage(),
            Self::Denied(_) | Self::SummaryModel(_) => None,
        }
    }

    /// A safe category for the caller's failure message.
    pub fn category(&self) -> crate::outcome::Category {
        match self {
            Self::Chat(error) => error.diagnosis().category,
            Self::Denied(_) => crate::outcome::Category::Blocked,
            // Nothing local could send the request: no sign-in reaches the model, or this machine
            // excludes it. No gate in this process refused to let one leave, which is what
            // `Blocked` says, and the category name is often the whole of what a caller shows.
            Self::SummaryModel(_) => crate::outcome::Category::Unconfigured,
        }
    }
}

impl fmt::Display for CompactError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Denied(d) => write!(f, "{d}"),
            Self::Chat(e) => write!(f, "{e}"),
            // Rendered by the reporting surface, since every string in this module is read by the
            // planner and this one is read by a person (`tests/audience.rs`).
            Self::SummaryModel(refusal) => {
                write!(f, "{}", crate::report::summary_model_refusal(refusal))
            }
        }
    }
}

impl std::error::Error for CompactError {}

impl From<Denial> for CompactError {
    fn from(value: Denial) -> Self {
        Self::Denied(value)
    }
}

impl From<SideModelRefusal> for CompactError {
    fn from(value: SideModelRefusal) -> Self {
        Self::SummaryModel(value)
    }
}

impl From<crate::backend::BackendError> for CompactError {
    fn from(value: crate::backend::BackendError) -> Self {
        Self::Chat(value)
    }
}

impl From<ChatError> for CompactError {
    fn from(value: ChatError) -> Self {
        Self::Chat(value.into())
    }
}

/// The messages a summary is asked for with: the summariser's own system prompt over the part of
/// the conversation before `boundary`, and the closing instruction. The conversation holds no
/// output style and this takes none (INSTR-12).
fn summary_messages(
    conversation: &Conversation,
    boundary: usize,
    focus: Option<&str>,
) -> Vec<Message> {
    let mut messages = conversation.to_summarise(boundary, SYSTEM_PROMPT);
    messages.push(Message::user(instruction(focus)));
    messages
}

/// Compact a conversation, where there is anything worth compacting.
///
/// `Ok(None)` means there was not: a conversation that is all recent, or one whose older part is
/// already nothing but an earlier summary. Not an error, since asking is how a caller finds out,
/// and there is nothing wrong with the answer being no.
///
/// Nothing happens to the conversation unless the whole of this succeeds. A refused summary, a
/// failed request or a cancelled turn leaves a session with the history it already had, which is
/// longer than anyone wanted but is the one thing here that is never wrong.
///
/// `round` is the tool-calling round this happened on, for the trail. A compaction lands in the
/// middle of a turn's work, and where it landed is most of what a reader afterwards wants: it is
/// the point the turn stopped being able to remember what it had done. `/compact` passes zero,
/// having no round to be in the middle of.
///
/// `focus` is what the person typed after `/compact`, and only that: a budget-forced compaction
/// has no one to ask and passes `None`.
pub fn compact<S: Sink>(
    policy: &mut Policy<'_, S>,
    chat: &mut Chat<'_>,
    conversation: &mut Conversation,
    round: usize,
    focus: Option<&str>,
) -> Result<Option<Compacted>, CompactError> {
    let Some(boundary) = conversation.compaction_boundary() else {
        return Ok(None);
    };

    let messages = summary_messages(conversation, boundary, focus);

    // No tools, deliberately and visibly: `ChatRequest::new` leaves the field empty, and a client
    // never takes the keys that name a tool list from a model's `options` (BACKEND-15), so nothing
    // below adds to it. A summariser with a tool would be a second planner, and a second planner
    // is a second thing to reason about rather than a shorter conversation.
    // The model this runs on: the `summaryModel` setting where it names one, and the session's own
    // otherwise (COMPACT-15). A configured model with no sign-in refuses the compaction and leaves
    // the conversation whole, which is this module's answer to every other refusal too.
    let model = side_request_model(chat.config, chat.egress, chat.model)?;
    let model = model.as_ref();
    let request = ChatRequest::new(model, messages).giving_up_its_conversation();

    let mut client = chat.backend(model);

    // Streamed because that is the shape the backend answers in. Nothing watches the pieces go
    // by: a summary appearing a word at a time in place of the transcript it replaces would read
    // as the agent saying it, and it is not saying it to anyone.
    let completion = client.complete_streaming(policy, &request, |_| {})?;

    // Relabelled from the context the way a round's own words are, and for the same reason: what
    // comes back from the client carries the label the network gave it, and the kernel is the
    // only thing that knows what this model was shown.
    let written = policy.adopt_model_output("compact", completion.content)?;
    let summary = policy.adopt_summary(&written)?;
    let kept = conversation.len() - boundary;
    conversation.compacted(boundary, &summary);

    // After the conversation is shortened, so the figures describe what actually happened rather
    // than what was about to be attempted: a summary refused above leaves no line saying it
    // worked.
    policy.record_compaction(
        boundary,
        kept,
        round,
        completion.usage.total(),
        focus.map(|focus| focus.chars().count()),
    );

    Ok(Some(Compacted {
        summarised: boundary,
        kept,
        model: completion.model,
        usage: completion.usage,
        summary,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A build reaching only the aichat endpoint, which needs no sign-in for anything.
    fn aichat_only(key: &str) -> Option<String> {
        match key {
            "SERVICES_KEY_AICHAT" => Some("test-key".into()),
            "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
            "BRAVE_AI_CHAT_ENDPOINT" => Some("https://example.invalid".into()),
            _ => None,
        }
    }

    /// COMPACT-15, GOAL-19: the setting names the model, and nothing named leaves the session's own
    /// in place. Both arms are checked against the same configuration, so a resolver that returned
    /// one of them always would fail on the other.
    #[test]
    fn the_summary_setting_names_the_model_a_side_request_runs_on() {
        let mut config = bravebot_config::Config::from_lookup(aichat_only).expect("configured");

        // Nothing named: the session's model, and the configured default where the session has no
        // choice of its own.
        assert_eq!(
            side_request_model(
                &config,
                &bravebot_net::Egress::new(),
                Some("a-session-model")
            )
            .expect("no sign-in is needed"),
            "a-session-model"
        );
        assert_eq!(
            side_request_model(&config, &bravebot_net::Egress::new(), None)
                .expect("no sign-in is needed"),
            config.default_model
        );

        // Named: that model, whichever model the session is on.
        config.summary_model = Some("a-cheap-summary-model".to_string());
        for session in [Some("a-session-model"), None] {
            assert_eq!(
                side_request_model(&config, &bravebot_net::Egress::new(), session)
                    .expect("no sign-in is needed"),
                "a-cheap-summary-model",
                "{session:?}"
            );
        }
    }

    /// COMPACT-15: a tier word in the setting resolves to the model that word names, so the key
    /// takes the spellings `model` takes. Left as the word, the request would carry a name no
    /// service has heard of.
    #[test]
    fn a_tier_word_in_the_summary_setting_resolves_before_the_request_carries_it() {
        let mut config = bravebot_config::Config::from_lookup(|key| match key {
            bravebot_config::env_var::USE_BEDROCK => Some("1".into()),
            bravebot_config::env_var::AWS_REGION => Some("us-west-2".into()),
            bravebot_config::env_var::BEDROCK_HAIKU_MODEL => Some("haiku-arn".into()),
            other => aichat_only(other),
        })
        .expect("configured");
        config.summary_model = Some("haiku".to_string());

        // This machine has whatever AWS session it has, so the word resolving is what is asserted
        // here and the sign-in is the test below's.
        let resolved = match side_request_model(
            &config,
            &bravebot_net::Egress::new(),
            Some("a-session-model"),
        ) {
            Ok(model) => model.to_string(),
            Err(
                SideModelRefusal::NeedsSignIn(model)
                | SideModelRefusal::Refused(model)
                | SideModelRefusal::NotServed(model)
                | SideModelRefusal::Unconfigured { model, .. }
                | SideModelRefusal::VariableUnset { name: model },
            ) => model,
        };
        assert_eq!(resolved, "haiku-arn", "the tier word did not resolve");
    }

    /// COMPACT-15, GOAL-19: a configured summary model the machine has no sign-in for is reported
    /// rather than quietly replaced by the session's model, which would spend the rate the person
    /// named the key to avoid.
    #[test]
    fn a_summary_model_with_no_sign_in_is_refused_rather_than_falling_back() {
        let mut config = bravebot_config::Config::from_lookup(|key| match key {
            bravebot_config::env_var::USE_BEDROCK => Some("1".into()),
            bravebot_config::env_var::AWS_REGION => Some("us-west-2".into()),
            bravebot_config::env_var::BEDROCK_HAIKU_MODEL => Some("haiku-arn".into()),
            // A profile no machine has, so no session exists whoever runs this.
            bravebot_config::env_var::AWS_PROFILE => Some("a-profile-no-machine-has".into()),
            other => aichat_only(other),
        })
        .expect("configured");
        config.summary_model = Some("haiku".to_string());

        let refused = side_request_model(
            &config,
            &bravebot_net::Egress::new(),
            Some("a-session-model"),
        );
        assert_eq!(
            refused.expect_err("a model with no sign-in must refuse"),
            SideModelRefusal::NeedsSignIn("haiku-arn".to_string()),
            "the refusal did not name the model that could not be reached"
        );

        // And the sentence the caller shows names the model and the sign-in, since a notice saying
        // only that something failed leaves nobody knowing which model to sign in to.
        let said =
            CompactError::from(SideModelRefusal::NeedsSignIn("haiku-arn".to_string())).to_string();
        assert!(
            said.contains("haiku-arn") && said.contains("sign-in"),
            "{said}"
        );
    }

    /// A name no configured service answers for is refused rather than sent, and the sentence
    /// names the key's value.
    ///
    /// The refusal itself goes through the same `backend::serving` call `--model` and `--advisor`
    /// are put through, so a name means the same model wherever it was written down. The
    /// classification of a name nothing serves is pinned by
    /// `a_summary_model_no_configured_service_answers_for_is_refused_rather_than_sent`, and this
    /// test pins the mapping and the message. A summary or a verdict written without the exchange
    /// reads as an answer, so the refusal has to name the value the key holds.
    #[test]
    fn a_summary_model_nothing_serves_is_named_in_the_refusal_it_causes() {
        let said = CompactError::from(SideModelRefusal::NotServed(
            "a-model-nobody-has".to_string(),
        ))
        .to_string();
        assert!(
            said.contains("a-model-nobody-has"),
            "the refusal does not name the value the key holds: {said}"
        );
        assert!(
            !said.contains("sign-in"),
            "a model nothing serves was reported as one needing a sign-in: {said}"
        );

        // Absence is still the session's own model, so the refusal is about the key and not about
        // every side request.
        let mut config = bravebot_config::Config::from_lookup(aichat_only).expect("configured");
        config.summary_model = None;
        assert_eq!(
            side_request_model(
                &config,
                &bravebot_net::Egress::new(),
                Some("a-session-model")
            )
            .expect("absent"),
            "a-session-model"
        );
    }

    /// BACKEND-3, COMPACT-15: a summary model written for a service bravebot knows, with no block
    /// for it, is refused with the id named, even where the endpoint is a deployment of the
    /// person's own, which answers for a name no service claims. The message names the block to
    /// add and not a sign-in.
    #[test]
    fn a_summary_model_written_for_a_service_with_no_block_is_refused_naming_it() {
        let mut config = bravebot_config::Config::from_lookup(aichat_only).unwrap();
        config.summary_model = Some("ollama/some-model".to_string());

        let refused = side_request_model(
            &config,
            &bravebot_net::Egress::new(),
            Some("a-session-model"),
        )
        .unwrap_err();
        assert_eq!(
            refused,
            SideModelRefusal::Unconfigured {
                model: "ollama/some-model".to_string(),
                id: "ollama".to_string()
            }
        );
        let said = CompactError::from(refused).to_string();
        assert!(
            said.contains("ollama/some-model") && said.contains("no provider block named ollama"),
            "the refusal did not name the model and the missing block: {said}"
        );
    }

    /// COMPACT-15, GOAL-19: a name no configured service answers for is refused rather than sent.
    ///
    /// Brave's own endpoint with no premium host, no gateway and no AWS account is a build that
    /// nothing answers for. The same name against a deployment of the person's own is answered
    /// for, so whether the name is refused follows the configuration.
    #[test]
    fn a_summary_model_no_configured_service_answers_for_is_refused_rather_than_sent() {
        let mut config = bravebot_config::Config::from_lookup(|key| match key {
            "SERVICES_KEY_AICHAT" => Some("test-key".into()),
            "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
            "BRAVE_AI_CHAT_ENDPOINT" => Some("https://ai-chat.bsg.brave.com".into()),
            _ => None,
        })
        .expect("configured");
        config.summary_model = Some("a-model-nobody-has".to_string());

        assert_eq!(
            side_request_model(
                &config,
                &bravebot_net::Egress::new(),
                Some("a-session-model")
            )
            .expect_err("a model nothing answers for must be refused"),
            SideModelRefusal::NotServed("a-model-nobody-has".to_string()),
            "the name was not refused as one no configured service answers for"
        );

        config.endpoint = "https://example.invalid".to_string();
        assert_eq!(
            side_request_model(
                &config,
                &bravebot_net::Egress::new(),
                Some("a-session-model")
            )
            .expect("a deployment of the person's own answers for any name"),
            "a-model-nobody-has"
        );
    }

    /// BACKEND-39, COMPACT-15: with the Bedrock switch on, a region and no tier model, a summary
    /// model that is named is refused as one no configured service answers for, and one that is not
    /// named leaves the session's own model.
    ///
    /// Rejects leaving `Serving::BedrockWithoutAModel` out of the answers `named_model_or_session`
    /// refuses on, which hands the name back and sends the summary to Brave's endpoint.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_summary_model_with_bedrock_on_and_no_tier_model_is_refused_as_not_served() {
        let mut config = bravebot_config::Config::from_lookup(|key| match key {
            bravebot_config::env_var::USE_BEDROCK => Some("1".into()),
            bravebot_config::env_var::AWS_REGION => Some("us-west-2".into()),
            // A profile no machine has, so no session exists whoever runs this.
            bravebot_config::env_var::AWS_PROFILE => Some("a-profile-no-machine-has".into()),
            "BRAVE_AI_CHAT_ENDPOINT" => Some("https://ai-chat.bsg.brave.com".into()),
            other => aichat_only(other),
        })
        .expect("configured");
        config.summary_model = Some("a-model-nobody-has".to_string());
        assert_eq!(
            crate::backend::serving(&config, &bravebot_net::Egress::new(), "a-model-nobody-has"),
            crate::backend::Serving::BedrockWithoutAModel,
            "this test needs the account that holds no model"
        );

        assert_eq!(
            side_request_model(
                &config,
                &bravebot_net::Egress::new(),
                Some("a-session-model")
            )
            .expect_err("a model nothing answers for must be refused"),
            SideModelRefusal::NotServed("a-model-nobody-has".to_string()),
        );

        config.summary_model = None;
        assert_eq!(
            side_request_model(
                &config,
                &bravebot_net::Egress::new(),
                Some("a-session-model")
            )
            .expect("no summary model named leaves the session's own"),
            "a-session-model"
        );
    }

    /// BACKEND-48 over this route. A model the machine-level layer excludes is refused whichever
    /// route named it, and `summaryModel` is a route that names one: without the check here a
    /// person's own settings file would send the whole older conversation, and every goal check,
    /// to a model an administrator ruled out.
    ///
    /// Refused rather than fallen back from, as the sign-in case above is, so the two failures are
    /// the same shape to a caller.
    #[test]
    fn a_summary_model_the_machine_refuses_is_not_the_one_a_side_request_runs_on() {
        let managed = std::env::temp_dir().join(format!(
            "bravebot-summary-refused-{}.json",
            std::process::id()
        ));
        std::fs::write(&managed, r#"{"models": {"deny": ["an-excluded-model"]}}"#)
            .expect("write the managed file");
        let mut config = bravebot_config::Config::from_lookup(aichat_only).expect("configured");
        config.models = bravebot_config::Managed::at(&managed).models().clone();
        let _ = std::fs::remove_file(&managed);

        config.summary_model = Some("an-excluded-model".to_string());
        assert_eq!(
            side_request_model(
                &config,
                &bravebot_net::Egress::new(),
                Some("a-session-model")
            )
            .expect_err("a model the machine refuses must refuse here too"),
            SideModelRefusal::Refused("an-excluded-model".to_string()),
            "the excluded model was handed back as the one to summarise on"
        );

        // The sentence names the model, since a person reading it has to know which key to change.
        let said = CompactError::from(SideModelRefusal::Refused("an-excluded-model".to_string()))
            .to_string();
        assert!(said.contains("an-excluded-model"), "{said}");

        // A model the layer does not exclude still comes back, so the check refuses what it names
        // and nothing else.
        config.summary_model = Some("a-permitted-model".to_string());
        assert_eq!(
            side_request_model(
                &config,
                &bravebot_net::Egress::new(),
                Some("a-session-model")
            )
            .expect("not excluded"),
            "a-permitted-model"
        );
    }

    /// LABEL-8, BACKEND-19, COMPACT-15: a model that searches the web before it replies is refused
    /// as the model a side request runs on when it is reached over chat completions, because its
    /// reply is adopted with the label of the context sent to it and holds pages that context does
    /// not. The same id over the Responses protocol is not refused. The regressions it rejects are
    /// a `summaryModel` that resolves the name, and a refusal that holds for the Responses route
    /// as well.
    #[test]
    fn a_summary_model_that_searches_the_web_is_refused_over_chat_completions_only() {
        let with_entry = |entry: &str| {
            let mut config = bravebot_config::Config::from_lookup(aichat_only).expect("configured");
            let serde_json::Value::Object(root) = serde_json::from_str(entry).expect("json") else {
                panic!("not an object");
            };
            config.providers = bravebot_config::provider::Provider::all(&root);
            config.summary_model = Some("openai/gpt-5-search-api".to_string());
            config
        };
        let chat = with_entry(
            r#"{"provider": {"openai": {"npm": "@ai-sdk/openai-compatible",
                "options": {"apiKey": "test-token"},
                "models": {"gpt-5-search-api": {}}}}}"#,
        );
        assert_eq!(
            side_request_model(&chat, &bravebot_net::Egress::new(), Some("a-session-model"))
                .expect_err("a model that searches the web must be refused here"),
            SideModelRefusal::Refused("openai/gpt-5-search-api".to_string()),
        );

        let responses = with_entry(
            r#"{"provider": {"openai": {"options": {"apiKey": "test-token"},
                "models": {"gpt-5-search-api": {}}}}}"#,
        );
        assert_eq!(
            side_request_model(
                &responses,
                &bravebot_net::Egress::new(),
                Some("a-session-model")
            )
            .expect("search over the Responses protocol is a tool a request has to ask for"),
            "openai/gpt-5-search-api"
        );
    }

    /// A summary that says work remains without saying which files it remains in cannot be picked
    /// up: the agent reading it cannot search for a file it has not been told exists, so it
    /// finishes the visible part and reports the rest as done. The instruction has to reach the
    /// summariser in the request, not merely exist as a constant.
    #[test]
    fn the_summariser_is_told_to_name_the_paths_work_still_has_to_touch() {
        let mut conversation = Conversation::new();
        for (asked, answered) in [
            ("add the feature", "reading the source"),
            ("carry on", "wrote the source, tests still to do"),
            ("and now", "half way"),
            ("keep going", "nearly"),
        ] {
            conversation.push(Message::user(asked));
            conversation.push(Message::assistant(answered));
        }

        let boundary = conversation
            .compaction_boundary()
            .expect("something to compact");
        let messages = conversation.to_summarise(boundary, SYSTEM_PROMPT);

        let system = messages
            .first()
            .expect("a request has a system message")
            .content
            .text();
        assert!(
            system.contains("Name the path of every file the remaining work still has to touch"),
            "the summariser was not asked for the paths of outstanding work"
        );
        // The failure this exists for: a file found but not yet edited, which nothing else in the
        // exchange points at.
        assert!(
            system.contains("located but not yet edited"),
            "the summariser was not told which case is most easily lost"
        );
    }

    /// INSTR-12. The request a summary is asked for under is the summariser's own system prompt and
    /// closing instruction, whatever the person is working in: the conversation holds no style and
    /// the builder takes none. Rejects a style's words, or any other, added to the system message.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_summariser_is_sent_under_its_own_system_prompt_and_no_style() {
        let mut conversation = Conversation::new();
        for (asked, answered) in [
            ("add the feature", "reading the source"),
            ("carry on", "wrote the source"),
            ("and now", "half way"),
            ("keep going", "nearly"),
        ] {
            conversation.push(Message::user(asked));
            conversation.push(Message::assistant(answered));
        }
        let boundary = conversation
            .compaction_boundary()
            .expect("something to compact");

        let messages = summary_messages(&conversation, boundary, None);

        assert_eq!(
            messages.first().expect("a system message").content.text(),
            SYSTEM_PROMPT
        );
        assert_eq!(
            messages.last().expect("an instruction").content.text(),
            INSTRUCTION
        );
    }
}
