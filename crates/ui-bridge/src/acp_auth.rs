//! The authentication methods an editor is offered over the Agent Client Protocol (ACP-15).
//!
//! One method for each sign-in way the launcher can run, by the word `bravebot auth login` takes.
//! Every id, argument and word here is a constant in code or a message of the catalog: nothing is
//! read from a setting, the environment or a service's reply, so nothing a person's configuration
//! holds can reach the editor through a method, and the one comparison made on text an editor
//! sent, the `methodId` of `authenticate`, is against the ids this file builds.

use bravebot_agent::sign_in::Way;
use bravebot_i18n::t;
use serde_json::{Value, json};

/// The `authMethods` of an `initialize` answer for `ways`, the ways the launcher can run.
///
/// A client that advertised `auth.terminal` is sent each as a terminal method, whose `args` the
/// client appends to the command it started the agent with. Any other client is sent the same
/// methods without a type and without arguments, whose description names the command to run in a
/// terminal, so the editor can show a person what to type where it cannot run it.
pub(crate) fn methods(ways: &[Way], terminal: bool) -> Value {
    Value::Array(
        ways.iter()
            .map(|way| {
                if terminal {
                    json!({
                        "id": way.name(),
                        "name": name(*way),
                        "description": description(*way),
                        "type": "terminal",
                        "args": way.login_arguments(),
                    })
                } else {
                    json!({
                        "id": way.name(),
                        "name": name(*way),
                        "description": format!(
                            "{} {}",
                            description(*way),
                            t!(acp_auth_run_in_a_terminal, command = command(*way)),
                        ),
                    })
                }
            })
            .collect(),
    )
}

/// The way among `ways` that `method_id` names, compared exactly: an id the agent did not
/// advertise is none, whatever `bravebot auth login` would take.
pub(crate) fn offered(ways: &[Way], method_id: &str) -> Option<Way> {
    ways.iter().copied().find(|way| way.name() == method_id)
}

/// What a person types in a terminal to sign in by `way`.
pub(crate) fn command(way: Way) -> String {
    format!("bravebot auth login {}", way.name())
}

fn name(way: Way) -> String {
    match way {
        Way::Brave => t!(acp_auth_name_brave),
        Way::Bedrock => t!(acp_auth_name_bedrock),
        Way::Import => t!(acp_auth_name_import),
        Way::Gateway => t!(acp_auth_name_gateway),
        Way::ChatGpt => t!(acp_auth_name_chatgpt),
        Way::Xai => t!(acp_auth_name_xai),
        Way::Google => t!(acp_auth_name_google),
    }
    .to_string()
}

fn description(way: Way) -> String {
    match way {
        Way::Brave => t!(acp_auth_description_brave),
        Way::Bedrock => t!(acp_auth_description_bedrock),
        Way::Import => t!(acp_auth_description_import),
        Way::Gateway => t!(acp_auth_description_gateway),
        Way::ChatGpt => t!(acp_auth_description_chatgpt),
        Way::Xai => t!(acp_auth_description_xai),
        Way::Google => t!(acp_auth_description_google),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_agent::chatgpt::Remedy;

    /// ACP-8 and ACP-15: the command a method tells a person to type is the one a failed turn on the
    /// same account names, so an editor never shows two commands for one sign-in.
    #[test]
    fn the_command_a_method_names_is_the_one_a_failed_turn_names() {
        assert_eq!(command(Way::ChatGpt), Remedy::SignIn.command());
        assert_eq!(command(Way::Xai), Remedy::XaiSignIn.command());
        for way in Way::ALL {
            assert_eq!(command(way), format!("bravebot auth login {}", way.name()));
        }
    }
}
