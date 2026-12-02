//! The definition a session's turns are addressed to, and where its name came from
//! ([MEMORY-10](../../../docs/specs/definition-memory.md#MEMORY-10)).
//!
//! Only a bot's turn settles one today. The other sources are named here so that what depends on
//! the source, such as whether a name is recorded, has one type to read it from.

use bravebot_agent::standing_definition::Addressed;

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

impl StandingDefinition {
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
