//! Which definition a session or a run works under: the rule every front end shares.

use bravebot_config::{Config, ModelRefusal};
use bravebot_core::delegate::Definitions;
use bravebot_i18n::t;
use std::path::{Path, PathBuf};

/// The definition a person's `/agent` line named, and the model its turn will ask for.
///
/// The model travels with the name because the session's is the wrong one for everything asked
/// about the turn before and after it: a sign-in for a model nothing will use, and a reply from the
/// definition's model read as the session's substituted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addressed {
    pub name: String,
    /// Resolved as the driver resolves it, or `None` where the definition names no model.
    pub model: Option<String>,
}

/// Why a definition a name selects cannot be worked under.
///
/// Kept apart because a session resumed under a name its record carries goes on without a
/// definition that no longer exists and refuses one it cannot reach: continuing without a model
/// that needs a sign-in would substitute the planner's (ADDRESS-11, CLI-9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unusable {
    /// Nothing in the set a turn starting now would resolve has the name.
    Missing(String),
    /// The definition exists, and the model it asks for is refused or needs a sign-in.
    Refused(String),
}

impl Unusable {
    /// The sentence saying why, for whoever is to read it.
    pub fn into_message(self) -> String {
        match self {
            Unusable::Missing(message) | Unusable::Refused(message) => message,
        }
    }
}

/// What a session or a run is to work under, once the name typed on the command line, the name
/// its record carries and the name the person's settings carry have been weighed.
#[derive(Debug, PartialEq, Eq)]
pub enum Settled<T> {
    /// No source named a definition.
    Nothing,
    /// The session works under `name`, which `work` accepted as `found`, and its record says so.
    /// `by_setting` is true where the `agent` setting is what named it.
    Under {
        name: String,
        found: T,
        by_setting: bool,
    },
    /// The record's definition no longer exists. The session goes on without it, says so, and
    /// stops recording the name.
    Gone { name: String, why: String },
    /// The `agent` setting names a definition that does not exist. The session goes on without
    /// one, says so, and records nothing.
    SettingGone { name: String, why: String },
}

/// Decide which definition a session or run works under, the one policy every front end shares
/// (ADDRESS-3, ADDRESS-13).
///
/// A name typed on this command line wins and ends the session when `work` finds nothing for it.
/// A recorded name is next. It is the person's own earlier `--agent`, so one that matches nothing
/// now is reported as [`Settled::Gone`] for the caller to say in its own way, and one whose model
/// is refused or needs a sign-in ends the session too, because going on would substitute the
/// planner's model for the one the definition asked for (ADDRESS-11, CLI-9). The `agent` setting
/// is last and is a default, so one that matches nothing is [`Settled::SettingGone`] and does not
/// end a session that never asked for it, while one whose model is refused ends it for the reason
/// a recorded name does. `work` is given the name to try and is called at most once.
pub fn settle_definition<T>(
    typed: Option<&str>,
    recorded: Option<&str>,
    configured: Option<&str>,
    work: impl FnOnce(&str) -> Result<T, Unusable>,
) -> Result<Settled<T>, String> {
    match (typed, recorded, configured) {
        (Some(name), _, _) => work(name)
            .map(|found| Settled::Under {
                name: name.to_string(),
                found,
                by_setting: false,
            })
            .map_err(Unusable::into_message),
        (None, Some(name), _) => match work(name) {
            Ok(found) => Ok(Settled::Under {
                name: name.to_string(),
                found,
                by_setting: false,
            }),
            Err(Unusable::Missing(why)) => Ok(Settled::Gone {
                name: name.to_string(),
                why,
            }),
            Err(refused) => Err(refused.into_message()),
        },
        (None, None, Some(name)) => match work(name) {
            Ok(found) => Ok(Settled::Under {
                name: name.to_string(),
                found,
                by_setting: true,
            }),
            Err(Unusable::Missing(why)) => Ok(Settled::SettingGone {
                name: name.to_string(),
                why,
            }),
            Err(refused) => Err(refused.into_message()),
        },
        (None, None, None) => Ok(Settled::Nothing),
    }
}

/// The definition `name` selects from `definitions`, or the sentence saying why it selects none.
///
/// Applies the two refusals a `/agent` line with a task can meet, in the same words, so a name
/// given on the command line is refused as the same name typed into the box would be (ADDRESS-5,
/// ADDRESS-11).
pub fn definition_named(
    config: &Config,
    definitions: &Definitions,
    name: &str,
) -> Result<Addressed, Unusable> {
    // A definition meant for a planner alone is not one a person addresses, and is refused as a
    // name nothing holds is, so the set it lists is the one a person may address (ADDRESS-14).
    let Some(definition) = definitions
        .get(name)
        .filter(|definition| definition.startable_by_person())
    else {
        return Err(Unusable::Missing(t!(
            agent_no_such_definition,
            name = name,
            names = definitions.names_for_a_person().join(", ")
        )));
    };
    if let Some(written) = definition.model()
        && let Some(problem) = model_problem(config, written)
    {
        return Err(Unusable::Refused(match problem {
            ModelProblem::NotRequested { file, why } => t!(
                delegate_model_refused,
                definition = name,
                model = written,
                reason = crate::backend::refusal_reason(file.as_deref(), why)
            ),
            ModelProblem::Unconfigured { id } => t!(
                delegate_model_unconfigured,
                definition = name,
                model = written,
                id = id
            ),
            ModelProblem::NeedsSignIn => t!(
                delegate_model_needs_sign_in,
                definition = name,
                model = written
            ),
        }));
    }
    Ok(Addressed {
        name: name.to_string(),
        model: definition
            .model()
            .map(|written| config.model_named(written)),
    })
}

/// Why the model a definition names cannot be used, for a front end to say in its own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelProblem {
    /// This machine does not request it. `file` is the managed file that says so, where one does.
    NotRequested {
        file: Option<PathBuf>,
        why: ModelRefusal,
    },
    /// It is written for the service `id`, which no provider block configures.
    Unconfigured { id: String },
    /// Its service needs a sign-in first.
    NeedsSignIn,
}

/// What stops the model `written` in a definition from being used, where something does.
pub fn model_problem(config: &Config, written: &str) -> Option<ModelProblem> {
    // The machine-level layer first: a model this machine does not request is refused whatever the
    // credentials for it are, and asking about a sign-in would send somebody to fix the wrong thing
    // (BACKEND-48).
    let named = config.model_named(written);
    if let Some((file, why)) = config.model_refused(&named) {
        return Some(ModelProblem::NotRequested {
            file: file.map(Path::to_path_buf),
            why,
        });
    }
    if let Some(id) = config.unconfigured_service(&named) {
        return Some(ModelProblem::Unconfigured { id: id.to_string() });
    }
    crate::backend::Backend::needs_sign_in(config, &named).then_some(ModelProblem::NeedsSignIn)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADDRESS-13. Only a setting naming something unusable by its model ends a session, and a
    /// setting that names nothing never does.
    #[test]
    fn the_agent_setting_is_survivable_where_a_typed_name_is_not() {
        let missing =
            |name: &str| -> Result<(), Unusable> { Err(Unusable::Missing(format!("no {name}"))) };
        let refused = |name: &str| -> Result<(), Unusable> {
            Err(Unusable::Refused(format!("{name} needs a sign-in")))
        };
        assert_eq!(
            settle_definition(None, None, Some("set"), |_| Ok(())),
            Ok(Settled::Under {
                name: "set".to_string(),
                found: (),
                by_setting: true
            })
        );
        assert_eq!(
            settle_definition(None, None, Some("set"), missing),
            Ok(Settled::SettingGone {
                name: "set".to_string(),
                why: "no set".to_string()
            })
        );
        assert_eq!(
            settle_definition(None, None, Some("set"), refused),
            Err("set needs a sign-in".to_string())
        );
        assert_eq!(
            settle_definition(Some("typed"), None, Some("set"), missing),
            Err("no typed".to_string()),
            "the setting's name was tried in place of a typed one"
        );
    }

    /// ADDRESS-3, ADDRESS-11. The policy both front ends share: the typed name wins and a typed
    /// miss ends the run, a recorded miss is reported and dropped, a recorded definition that
    /// exists but cannot be used ends the run, and no name tries nothing.
    #[test]
    fn the_typed_name_outranks_the_recorded_one_and_only_a_recorded_miss_is_survivable() {
        let tried = std::cell::RefCell::new(Vec::new());
        let missing = |name: &str| -> Result<(), Unusable> {
            tried.borrow_mut().push(name.to_string());
            Err(Unusable::Missing(format!("no {name}")))
        };
        let refused = |name: &str| -> Result<(), Unusable> {
            tried.borrow_mut().push(name.to_string());
            Err(Unusable::Refused(format!("{name} needs a sign-in")))
        };
        let found = |name: &str| -> Result<(), Unusable> {
            tried.borrow_mut().push(name.to_string());
            Ok(())
        };

        assert_eq!(
            settle_definition(Some("typed"), Some("recorded"), None, found),
            Ok(Settled::Under {
                name: "typed".to_string(),
                found: (),
                by_setting: false
            })
        );
        assert_eq!(tried.take(), ["typed"], "the recorded name was tried too");

        assert_eq!(
            settle_definition(Some("typed"), Some("recorded"), None, missing),
            Err("no typed".to_string()),
            "a typed name that matches nothing did not end the run"
        );
        assert_eq!(tried.take(), ["typed"]);

        assert_eq!(
            settle_definition(None, Some("recorded"), None, missing),
            Ok(Settled::Gone {
                name: "recorded".to_string(),
                why: "no recorded".to_string()
            })
        );
        assert_eq!(
            settle_definition(None, Some("recorded"), None, refused),
            Err("recorded needs a sign-in".to_string()),
            "a recorded definition that cannot be used was dropped"
        );
        assert_eq!(
            settle_definition(Some("typed"), None, None, refused),
            Err("typed needs a sign-in".to_string())
        );
        tried.take();

        assert_eq!(
            settle_definition(None, None, None, found),
            Ok(Settled::Nothing)
        );
        assert!(
            tried.take().is_empty(),
            "a name was tried where none was given"
        );
    }

    /// ADDRESS-14. A name only a planner may start is refused as a name nothing holds is, and the
    /// refusal lists only the names a person may address. A list naming the planner-only
    /// definition would invite a person to pick one that is then refused, and addressing it would
    /// let a person into a definition its author kept for a planner.
    #[test]
    fn a_name_only_a_planner_may_start_is_not_one_a_person_addresses() {
        use bravebot_core::delegate::{Definition, Kind};
        let built = Config::from_lookup(|key| match key {
            "SERVICES_KEY_AICHAT" => Some("test-key".into()),
            "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
            "BRAVE_AI_CHAT_ENDPOINT" => Some("http://unused.invalid".into()),
            _ => None,
        });
        assert!(built.is_ok(), "the test configuration is not read");
        let Ok(config) = built else {
            return;
        };
        let mut definitions = Definitions::default();
        for (name, by_person, by_planner) in [
            ("both", true, true),
            ("person-only", true, false),
            ("planner-only", false, true),
        ] {
            definitions.insert(
                Definition::from_file(name, "d", Kind::Reader, None, "", name)
                    .startable_by(by_person, by_planner),
            );
        }

        assert!(definition_named(&config, &definitions, "both").is_ok());
        assert!(definition_named(&config, &definitions, "person-only").is_ok());
        let refused = definition_named(&config, &definitions, "planner-only");
        assert!(
            matches!(refused, Err(Unusable::Missing(_))),
            "a planner-only definition was addressed by a person"
        );
        let said = match refused {
            Err(Unusable::Missing(said)) => said,
            _ => String::new(),
        };
        assert!(said.contains("person-only"), "{said}");
        assert!(
            !said.contains("planner-only,") && said.matches("planner-only").count() == 1,
            "the refusal lists the name it refused as one a person may address: {said}"
        );
    }
}
