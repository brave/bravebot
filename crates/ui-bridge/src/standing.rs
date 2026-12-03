//! The definition a session's turns are addressed to, and where its name came from
//! ([ADDRESS-3](../../../docs/specs/addressing-a-definition.md#ADDRESS-3),
//! [MEMORY-10](../../../docs/specs/definition-memory.md#MEMORY-10)).
//!
//! It is settled from a bot's turn, a person's pick through `session.agent`, the session's record or
//! the person's `agent` setting
//! ([ADDRESS-13](../../../docs/specs/addressing-a-definition.md#ADDRESS-13)).

use crate::protocol::{ErrorCode, Failure, Request};
use bravebot_agent::standing_definition::{
    Addressed, ModelProblem, Settled, Unusable, definition_named, model_problem, settle_definition,
};
use bravebot_config::{Config, ModelRefusal};
use bravebot_core::delegate::Definitions;
use bravebot_i18n::t;
use serde_json::{Value, json};

/// Where a session's standing definition was named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The bot's row, sent by the desktop's main process with a turn.
    Bot,
    /// A person picked it for the session.
    Chosen,
    /// The session's record names it.
    Recorded,
    /// The person's `agent` setting names it.
    Setting,
}

impl Source {
    /// The source's name in what a window is sent.
    fn wire(self) -> &'static str {
        match self {
            Source::Bot => "bot",
            Source::Chosen => "chosen",
            Source::Recorded => "recorded",
            Source::Setting => "setting",
        }
    }
}

/// What a session's standing definition has been settled as.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Settlement {
    /// No turn has settled it.
    #[default]
    NotYet,
    /// The session stands under no definition.
    Nothing,
    /// The session stands under this definition, named by this source.
    Under(Addressed, Source),
}

/// The definition a session stands under, and the names it may be settled from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StandingDefinition {
    /// The name a person picked for the session.
    pub picked: Option<String>,
    /// The name the session's record carries.
    pub recorded: Option<String>,
    pub settled: Settlement,
}

/// The event's data for a name that matched nothing.
fn gone(notice: &str) -> Value {
    json!({
        "definition": null,
        "source": null,
        "notice": notice,
    })
}

/// The definition `name` selects, or why it cannot be worked under, in the window's words. The rule
/// is the one every front end shares. The terminal's sentences name `--agent` and list every
/// definition, so the window has its own.
pub fn named_for_window(
    config: &Config,
    definitions: &Definitions,
    name: &str,
) -> Result<Addressed, Unusable> {
    definition_named(config, definitions, name).map_err(|unusable| match unusable {
        Unusable::Missing(_) => Unusable::Missing(t!(desktop_agent_missing, agent = name)),
        Unusable::Refused(why) => Unusable::Refused(
            definitions
                .get(name)
                .and_then(|definition| definition.model())
                .and_then(|model| Some((model, model_problem(config, model)?)))
                .map_or(why, |(model, problem)| refused(name, model, &problem)),
        ),
    })
}

/// The window's sentence for a definition whose model cannot be used.
fn refused(agent: &str, model: &str, problem: &ModelProblem) -> String {
    match problem {
        ModelProblem::NotRequested {
            why: ModelRefusal::Retrieves,
            ..
        } => t!(desktop_agent_model_retrieves, agent = agent, model = model),
        ModelProblem::NotRequested {
            why: ModelRefusal::NotAllowed | ModelRefusal::Denied,
            ..
        } => t!(
            desktop_agent_model_not_allowed,
            agent = agent,
            model = model
        ),
        ModelProblem::Unconfigured { id } => t!(
            desktop_agent_model_unconfigured,
            agent = agent,
            model = model,
            id = id.as_str()
        ),
        ModelProblem::NeedsSignIn => t!(
            desktop_agent_model_needs_sign_in,
            agent = agent,
            model = model
        ),
    }
}

impl StandingDefinition {
    /// What a session opens with, where its record carries `name`.
    pub fn recorded(name: Option<String>) -> Self {
        Self {
            recorded: name,
            ..Self::default()
        }
    }

    /// Settle the definition from the name a person picked, else the recorded name, else
    /// `configured`, the `agent` setting's name. Answer with the `session.agent` event's data where
    /// there is something to tell the person.
    ///
    /// `work` says whether a name can be worked under. `Err` is the failure for a definition whose
    /// model cannot be used (ADDRESS-11), or for a picked name that matches nothing. Nothing is
    /// settled then, so a turn sent after the person has fixed it settles again.
    pub fn settle(
        &mut self,
        configured: Option<&str>,
        work: impl FnOnce(&str) -> Result<Addressed, Unusable>,
    ) -> Result<Option<Value>, Failure> {
        let mut code = ErrorCode::AgentModelUnusable;
        let weighed = settle_definition(
            self.picked.as_deref(),
            self.recorded.as_deref(),
            configured,
            |name| {
                work(name).inspect_err(|unusable| {
                    if matches!(unusable, Unusable::Missing(_)) {
                        code = ErrorCode::AgentMissing;
                    }
                })
            },
        )
        .map_err(|why| Failure::new(code, why))?;
        let (settled, event) = match weighed {
            Settled::Nothing => (Settlement::Nothing, None),
            Settled::Under {
                name,
                found,
                by_setting,
            } => {
                let (source, notice) = if by_setting {
                    (
                        Source::Setting,
                        t!(desktop_agent_by_setting, agent = name.as_str()),
                    )
                } else {
                    let source = if self.picked.is_some() {
                        Source::Chosen
                    } else {
                        Source::Recorded
                    };
                    (source, t!(desktop_agent_standing, agent = name.as_str()))
                };
                (
                    Settlement::Under(found, source),
                    Some(json!({
                        "definition": name,
                        "source": source.wire(),
                        "notice": notice,
                    })),
                )
            }
            Settled::Gone { name, .. } => (
                Settlement::Nothing,
                Some(gone(&t!(desktop_agent_gone, agent = name.as_str()))),
            ),
            Settled::SettingGone { name, .. } => (
                Settlement::Nothing,
                Some(gone(&t!(desktop_agent_setting_gone, agent = name.as_str()))),
            ),
        };
        self.settled = settled;
        Ok(event)
    }

    /// Refuse a pick while a turn is `running`, in a `bots_chat`, which stands under the bot's own
    /// definition (MEMORY-10), and once a turn has settled the definition.
    pub fn may_pick(&self, running: bool, bots_chat: bool) -> Result<(), Failure> {
        if running {
            return Err(Failure::new(
                ErrorCode::TurnInFlight,
                "Wait for the current turn to finish before picking an agent.",
            ));
        }
        if bots_chat {
            return Err(Failure::bad_request(
                "A bot's chat runs under the bot's own agent, so none can be picked.",
            ));
        }
        if self.settled != Settlement::NotYet {
            return Err(Failure::bad_request(
                "An agent can be picked only before this chat's first turn.",
            ));
        }
        Ok(())
    }

    /// What `session.agent` answers: the name the session stands under, or would be settled from if
    /// a turn were sent now, where that name came from, the names `offered` to pick, and whether a
    /// turn has fixed the definition.
    ///
    /// `configured` is the `agent` setting's name. A name not settled yet may match nothing.
    pub fn answer(&self, configured: Option<&str>, offered: &[String]) -> Value {
        let named = match &self.settled {
            Settlement::Under(addressed, source) => Some((addressed.name.as_str(), *source)),
            Settlement::Nothing => None,
            Settlement::NotYet => (self.picked.as_deref().map(|name| (name, Source::Chosen)))
                .or_else(|| {
                    self.recorded
                        .as_deref()
                        .map(|name| (name, Source::Recorded))
                })
                .or_else(|| configured.map(|name| (name, Source::Setting))),
        };
        json!({
            "definition": named.map(|(name, _)| name),
            "source": named.map(|(_, source)| source.wire()),
            "offered": offered,
            "fixed": self.settled != Settlement::NotYet,
        })
    }

    /// The name the session's record is to carry once the definition is settled. A bot's is its
    /// row's and is not recorded.
    pub fn to_record(&self) -> Option<String> {
        match &self.settled {
            Settlement::Under(_, Source::Bot) => None,
            _ => self.name().map(str::to_string),
        }
    }

    /// Stand under the definition `name`, taken from a bot's row.
    ///
    /// The definition is resolved by the turn and not here, so no model is held for it.
    pub fn stand_under_bot(&mut self, name: String) {
        self.settled = Settlement::Under(Addressed { name, model: None }, Source::Bot);
    }

    /// The name of the definition the session stands under, where one has been settled.
    pub fn name(&self) -> Option<&str> {
        match &self.settled {
            Settlement::Under(addressed, _) => Some(&addressed.name),
            Settlement::NotYet | Settlement::Nothing => None,
        }
    }

    /// Where the settled definition was named, as a window is sent it.
    pub fn source(&self) -> Option<&'static str> {
        match &self.settled {
            Settlement::Under(_, source) => Some(source.wire()),
            Settlement::NotYet | Settlement::Nothing => None,
        }
    }

    /// The model the settled definition names. `None` for a bot's, whose model is not held.
    pub fn model(&self) -> Option<&str> {
        match &self.settled {
            Settlement::Under(addressed, _) => addressed.model.as_deref(),
            Settlement::NotYet | Settlement::Nothing => None,
        }
    }
}

/// What a `session.agent` request asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// No `name`: only the answer.
    Read,
    /// A `null` name: drop the pick.
    Clear,
    /// A name to pick.
    Pick(String),
}

impl Asked {
    /// Read the `name` param. Anything but a string or null is refused.
    pub fn of(request: &Request) -> Result<Self, Failure> {
        match request.params.get("name") {
            None => Ok(Asked::Read),
            Some(Value::Null) => Ok(Asked::Clear),
            Some(Value::String(name)) => Ok(Asked::Pick(name.clone())),
            Some(_) => Err(Failure::bad_request("`name` must be a string or null")),
        }
    }
}
