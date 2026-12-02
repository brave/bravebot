//! The definition a session's turns are addressed to, and where its name came from
//! ([ADDRESS-3](../../../docs/specs/addressing-a-definition.md#ADDRESS-3),
//! [MEMORY-10](../../../docs/specs/definition-memory.md#MEMORY-10)).
//!
//! A bot's turn, the session's record and the person's `agent` setting
//! ([ADDRESS-13](../../../docs/specs/addressing-a-definition.md#ADDRESS-13)) settle one today. The
//! other source is named here so that what depends on the source, such as whether a name is
//! recorded, has one type to read it from.

use bravebot_agent::standing_definition::{Addressed, Settled, Unusable, settle_definition};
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

/// The event's data for a name that matched nothing: what is lost, then why.
fn gone(lost: String, why: &str) -> Value {
    json!({
        "definition": null,
        "source": null,
        "notice": format!("{lost}\n{why}"),
    })
}

impl StandingDefinition {
    /// What a session opens with, where its record carries `name`.
    pub fn recorded(name: Option<String>) -> Self {
        Self {
            recorded: name,
            ..Self::default()
        }
    }

    /// Settle the definition from the recorded name, or from `configured`, the `agent` setting's
    /// name, where none is recorded. Answer with the `session.agent` event's data where there is
    /// something to tell the person.
    ///
    /// `work` says whether a name can be worked under. `Err` is the sentence for a definition whose
    /// model cannot be used (ADDRESS-11). Nothing is settled then, so a turn sent after the person
    /// has fixed it settles again.
    pub fn settle(
        &mut self,
        configured: Option<&str>,
        work: impl FnOnce(&str) -> Result<Addressed, Unusable>,
    ) -> Result<Option<Value>, String> {
        let weighed = settle_definition(None, self.recorded.as_deref(), configured, work)?;
        let (settled, event) = match weighed {
            Settled::Nothing => (Settlement::Nothing, None),
            Settled::Under {
                name,
                found,
                by_setting,
            } => {
                let under = t!(session_working_under, definition = name.as_str());
                let (source, notice) = if by_setting {
                    let why = t!(session_working_under_by_setting);
                    (Source::Setting, format!("{under}\n{why}"))
                } else {
                    (Source::Recorded, under)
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
            Settled::Gone { name, why } => (
                Settlement::Nothing,
                Some(gone(
                    t!(session_recorded_definition_gone, definition = name.as_str()),
                    &why,
                )),
            ),
            Settled::SettingGone { name, why } => (
                Settlement::Nothing,
                Some(gone(
                    t!(session_agent_setting_gone, definition = name.as_str()),
                    &why,
                )),
            ),
        };
        self.settled = settled;
        Ok(event)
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
}
