//! A reviewed schedule of model retirements, shipped with the release
//! ([BACKEND-80](../../../docs/specs/backends.md#BACKEND-80)).
//!
//! A pick that serves a turn today can stop being served on a day its own service already
//! published. [`SCHEDULE`] is that fact, read by a developer off a provider's own documentation and
//! written into the source before a release, the way the Responses-only list and the OpenAI
//! `shutdown_date` filter in [`crate::provider`] and [`bravebot_aichat::models`] already are. A
//! running program never reads a provider's page: it reads this table and the model a turn is
//! about to ask for, both of which are already in its own process.

use crate::{Config, Serves};

/// One row of the shipped schedule: the id a block or a built-in service is named by, the model id
/// as that provider spells it, and the day its own published schedule retires it.
///
/// Two providers can set two different dates for what looks like the same model, because a
/// partner-operated platform (Amazon Bedrock among them) sets its own retirement schedule rather
/// than inheriting the one a model's first-party API states. The row is keyed by both fields for
/// that reason, and a date is never read against the clock: the table says what a provider has
/// published, and a release that no longer needs a row removes it rather than leaving a date to be
/// compared against today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retirement {
    /// The id a `provider` block is keyed by, or `"bedrock"` for an account reached through
    /// [`Config::bedrock_for`]. The same key a picker files a model's roster under
    /// ([BACKEND-19](../../../docs/specs/backends.md#BACKEND-19)).
    pub provider: &'static str,
    /// The model id that provider's own listing or documentation spells it with.
    pub model: &'static str,
    /// The day that provider's own published schedule retires the model, as `YYYY-MM-DD`.
    pub date: &'static str,
}

/// The schedule shipped with this release.
///
/// Read from each provider's own published deprecation page, not fetched by this program: Claude's
/// model deprecations page for the Anthropic rows, OpenAI's deprecations page for the OpenAI rows,
/// and the Amazon Bedrock model lifecycle page, whose own date differs from Anthropic's for the
/// model Bedrock calls `anthropic.claude-opus-4-1-20250805-v1:0`, for the Bedrock row.
pub const SCHEDULE: &[Retirement] = &[
    Retirement {
        provider: "anthropic",
        model: "claude-opus-4-5-20251101",
        date: "2027-01-22",
    },
    // The same retirement includes the alias without the dated snapshot.
    Retirement {
        provider: "anthropic",
        model: "claude-opus-4-5",
        date: "2027-01-22",
    },
    Retirement {
        provider: "openai",
        model: "gpt-4o",
        date: "2027-01-14",
    },
    Retirement {
        provider: "openai",
        model: "gpt-4o-mini",
        date: "2027-01-14",
    },
    Retirement {
        provider: "openai",
        model: "gpt-4.1",
        date: "2027-01-14",
    },
    Retirement {
        provider: "openai",
        model: "whisper-1",
        date: "2027-02-26",
    },
    Retirement {
        provider: "bedrock",
        model: "anthropic.claude-opus-4-1-20250805-v1:0",
        date: "2027-01-08",
    },
];

/// The row of `table` naming both `provider` and `model`, by an exact match of each: `None` for a
/// pair the table does not hold.
///
/// Separated from [`retirement_for`] so a test can exercise the matching rule itself against a
/// fixture, without the shipped table changing what the test proves.
fn scheduled(table: &[Retirement], provider: &str, model: &str) -> Option<Retirement> {
    table
        .iter()
        .find(|row| row.provider == provider && row.model == model)
        .copied()
}

/// What [`SCHEDULE`] says about `model` on `provider`, by an exact match of both: `None` for a pair
/// it does not hold, which is every pair but the ones reviewed for this release.
pub fn retirement_for(provider: &str, model: &str) -> Option<Retirement> {
    scheduled(SCHEDULE, provider, model)
}

/// The provider id and the model id `config` would actually send `model` to, read off
/// [`Config::serves`] so the pair names the service a turn on `model` actually reaches, in the same
/// order a request is routed in ([BACKEND-3](../../../docs/specs/backends.md#BACKEND-3)): an
/// account reached through [`Config::bedrock_for`] before a configured gateway (which a built-in
/// `anthropic` or `openai` block is, once a person names one). The model id is the one the request
/// names on the wire, `route.sent` ([BACKEND-76](../../../docs/specs/backends.md#BACKEND-76)), not
/// the key a block lists the entry under, which can differ where the entry sets its own `modelID`.
/// `None` for the ChatGPT and xAI accounts and for Brave's own endpoint, which is every turn sent to
/// the aichat endpoint Brave runs: that roster is Brave's own to keep current, not a person's saved
/// pick of a schedule a release ships.
fn configured_provider_and_model(config: &Config, model: &str) -> Option<(String, String)> {
    match config.serves(model) {
        Serves::Bedrock(_) => Some(("bedrock".to_string(), model.to_string())),
        Serves::Gateway(route) => Some((route.provider.id.clone(), route.sent.to_string())),
        Serves::Chatgpt(_) | Serves::Xai(_) | Serves::Aichat => None,
    }
}

impl Config {
    /// What the shipped schedule says about the model a turn would actually ask for, given the name
    /// a definition, the command line, a record or the settings picked: `None` where the pair is
    /// not in [`SCHEDULE`], whichever service the name resolves to.
    ///
    /// Reading alone: nothing here changes `model`, picks a replacement, or is carried to the
    /// planner. A person reads the date from whatever shows this, the terminal's startup notice or
    /// a one-shot run's stderr, and decides whether and when to change their own saved pick.
    pub fn scheduled_retirement(&self, model: &str) -> Option<Retirement> {
        let (provider, model_id) = configured_provider_and_model(self, model)?;
        retirement_for(&provider, &model_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Settings, env_var};

    fn complete_env(key: &str) -> Option<String> {
        match key {
            env_var::SIGNING_KEY => Some("test-signing-key".into()),
            env_var::KEY_ID => Some("test-key-id".into()),
            env_var::ENDPOINT => Some("https://example.invalid".into()),
            _ => None,
        }
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn blank_config() -> Config {
        Config::from_lookup(complete_env).expect("a configured environment")
    }

    /// A configuration with one `provider` block named `id`, offering one model keyed `model`.
    fn config_with_a_gateway(id: &str, model: &str) -> Config {
        let settings = Settings::parse(&format!(
            r#"{{"provider": {{"{id}": {{
                "env": ["A_KEY"],
                "models": {{"{model}": {{}}}}
            }}}}}}"#
        ));
        let mut config = blank_config();
        config.providers = settings.providers().to_vec();
        config
    }

    /// Rejects an implementation that matches on the model id alone: a table holding the same id
    /// under two providers with two different dates would otherwise answer with whichever row
    /// happened to be found first, for a provider that holds no row at all.
    #[test]
    fn two_providers_naming_the_same_model_id_keep_their_own_date() {
        let table = [
            Retirement {
                provider: "alpha",
                model: "shared-id",
                date: "2030-01-01",
            },
            Retirement {
                provider: "beta",
                model: "shared-id",
                date: "2031-06-15",
            },
        ];
        assert_eq!(
            scheduled(&table, "alpha", "shared-id").map(|row| row.date),
            Some("2030-01-01")
        );
        assert_eq!(
            scheduled(&table, "beta", "shared-id").map(|row| row.date),
            Some("2031-06-15")
        );
        assert_eq!(scheduled(&table, "gamma", "shared-id"), None);
    }

    /// Rejects a match keyed by provider alone, which would warn about every model a provider the
    /// table mentions serves rather than the one row the table actually reviewed.
    #[test]
    fn a_provider_in_the_table_with_a_model_not_in_it_has_no_entry() {
        assert_eq!(retirement_for("openai", "a-model-nobody-reviewed"), None);
    }

    /// Rejects an implementation that reads the shipped table against the clock: a date already in
    /// the past still answers, because the table is pruned by a release and not by comparing a date
    /// to the day the program happens to run.
    #[test]
    fn a_date_already_past_still_answers() {
        let table = [Retirement {
            provider: "openai",
            model: "long-gone",
            date: "2000-01-01",
        }];
        assert_eq!(
            scheduled(&table, "openai", "long-gone").map(|row| row.date),
            Some("2000-01-01")
        );
    }

    /// Rejects an implementation that resolves a configured gateway's model to its provider id but
    /// keeps the person's qualified spelling as the "model" half of the pair, which would never
    /// match a row the table spells with the gateway's bare, sent id.
    #[test]
    fn a_configured_gateway_resolves_to_its_own_id_and_sent_id() {
        let config = config_with_a_gateway("openai", "gpt-4o");
        assert_eq!(
            configured_provider_and_model(&config, "openai/gpt-4o"),
            Some(("openai".to_string(), "gpt-4o".to_string()))
        );
    }

    /// Rejects reading the key a block names an entry by instead of the id the entry actually sends
    /// (BACKEND-76): "coding-default": {"modelID": "gpt-4o"} is sent `gpt-4o` and must be checked
    /// against the table's `gpt-4o` row, not against a row keyed `coding-default`, which the table
    /// never holds.
    #[test]
    fn a_configured_entry_resolves_to_its_sent_id_not_its_key() {
        let settings = Settings::parse(
            r#"{"provider": {"openai": {
                "env": ["A_KEY"],
                "models": {"coding-default": {"modelID": "gpt-4o"}}
            }}}"#,
        );
        let mut config = blank_config();
        config.providers = settings.providers().to_vec();
        assert_eq!(
            configured_provider_and_model(&config, "openai/coding-default"),
            Some(("openai".to_string(), "gpt-4o".to_string()))
        );
        assert_eq!(
            config.scheduled_retirement("openai/coding-default"),
            Some(Retirement {
                provider: "openai",
                model: "gpt-4o",
                date: "2027-01-14",
            })
        );
    }

    /// Rejects an implementation that only resolves the qualified spelling: a gateway's bare name,
    /// which a pick made before this crate qualified anything still holds, resolves to the same
    /// pair.
    #[test]
    fn a_bare_gateway_model_resolves_the_same_as_its_qualified_spelling() {
        let config = config_with_a_gateway("openai", "gpt-4o");
        assert_eq!(
            configured_provider_and_model(&config, "gpt-4o"),
            Some(("openai".to_string(), "gpt-4o".to_string()))
        );
    }

    /// Rejects an implementation that never reaches Bedrock, leaving every Bedrock row in
    /// [`SCHEDULE`] unreachable from a real configuration.
    #[test]
    fn a_bedrock_model_resolves_under_the_bedrock_id() {
        let settings = Settings::parse(
            r#"{"provider": {"amazon-bedrock": {
                "options": {"region": "us-east-1"},
                "models": {"anthropic.claude-opus-4-1-20250805-v1:0": {}}
            }}}"#,
        );
        let mut config = blank_config();
        config.providers = settings.providers().to_vec();
        assert_eq!(
            configured_provider_and_model(&config, "anthropic.claude-opus-4-1-20250805-v1:0"),
            Some((
                "bedrock".to_string(),
                "anthropic.claude-opus-4-1-20250805-v1:0".to_string()
            ))
        );
    }

    /// Rejects trying a configured gateway before Bedrock: [`Config::serves`] routes a Bedrock
    /// account first ([BACKEND-3](../../../docs/specs/backends.md#BACKEND-3)), so where a gateway
    /// block and a Bedrock account both offer the same name, the schedule read is Bedrock's row,
    /// not the gateway's, which the table holds no row for.
    #[test]
    fn a_model_offered_by_both_bedrock_and_a_gateway_resolves_under_bedrock() {
        let settings = Settings::parse(
            r#"{"provider": {
                "amazon-bedrock": {
                    "options": {"region": "us-east-1"},
                    "models": {"anthropic.claude-opus-4-1-20250805-v1:0": {}}
                },
                "openai": {
                    "env": ["A_KEY"],
                    "models": {"anthropic.claude-opus-4-1-20250805-v1:0": {}}
                }
            }}"#,
        );
        let mut config = blank_config();
        config.providers = settings.providers().to_vec();
        assert_eq!(
            configured_provider_and_model(&config, "anthropic.claude-opus-4-1-20250805-v1:0"),
            Some((
                "bedrock".to_string(),
                "anthropic.claude-opus-4-1-20250805-v1:0".to_string()
            ))
        );
        assert_eq!(
            config.scheduled_retirement("anthropic.claude-opus-4-1-20250805-v1:0"),
            Some(Retirement {
                provider: "bedrock",
                model: "anthropic.claude-opus-4-1-20250805-v1:0",
                date: "2027-01-08",
            })
        );
    }

    /// Rejects an implementation that resolves every model to some provider, which would warn
    /// about a default Brave-served pick the shipped table was never reviewed against: Brave keeps
    /// that roster current itself, and this table is a person's own configured gateway or account.
    #[test]
    fn a_model_no_gateway_or_bedrock_account_names_resolves_to_nothing() {
        let config = blank_config();
        assert_eq!(
            configured_provider_and_model(&config, "claude-opus-4-5-20251101"),
            None
        );
    }

    /// Rejects an implementation that warns about a model the person configured but the table was
    /// never reviewed for, which is every model but the rows above.
    #[test]
    fn a_configured_model_the_table_says_nothing_about_has_no_scheduled_retirement() {
        let config = config_with_a_gateway("openai", "gpt-4o-mini-audio");
        assert_eq!(
            config.scheduled_retirement("openai/gpt-4o-mini-audio"),
            None
        );
    }

    /// Demonstrates the whole path end to end: a configured `openai` block naming a model the
    /// shipped table reviewed answers with the row the table ships.
    #[test]
    fn a_configured_model_the_table_reviewed_answers_with_its_row() {
        let config = config_with_a_gateway("openai", "gpt-4o");
        assert_eq!(
            config.scheduled_retirement("openai/gpt-4o"),
            Some(Retirement {
                provider: "openai",
                model: "gpt-4o",
                date: "2027-01-14",
            })
        );
    }

    /// Rejects an implementation that maps the ChatGPT account to the `openai` provider id, which
    /// would warn about `chatgpt/gpt-4o` from the table's `openai`/`gpt-4o` row even though that
    /// row was reviewed for a person's own configured gateway, not the account Brave keeps current
    /// itself.
    #[test]
    fn a_chatgpt_account_model_resolves_to_nothing() {
        let config = blank_config();
        assert_eq!(config.scheduled_retirement("chatgpt/gpt-4o"), None);
    }

    /// Rejects an implementation that maps the xAI account to a provider id a row in the table
    /// happens to spell the same way, for the same reason the ChatGPT account must resolve to
    /// nothing above. `gpt-4o`, not an xAI model, is the wire name: the table holds a row for it
    /// under `openai`, so a mapping to that id would answer with its date instead of `None`.
    #[test]
    fn an_xai_account_model_resolves_to_nothing() {
        let config = blank_config();
        assert_eq!(config.scheduled_retirement("xai/gpt-4o"), None);
    }
}
