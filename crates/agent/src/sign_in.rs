//! The closed list of ways to sign in to a model service (CLI-18), by the words a person types.
//!
//! `bravebot auth` shows and runs these, and an editor over the Agent Client Protocol is offered
//! them as authentication methods (ACP-15). The list lives here, below both, so the two cannot
//! drift apart: `bravebot-ui-bridge` may not depend on `bravebot-cli`. Every word is a constant in
//! code. Nothing in this file reads a service's reply or a setting.

/// The command-line flag with which an editor starts a way's `auth login` through the agent's own
/// command: `bravebot acp --login <way>` (CLI-39). A flag and not a word, so the command still
/// takes no task and no other word.
pub const LOGIN_FLAG: &str = "--login";

/// A way to sign in, in the order `bravebot auth login` lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Brave,
    Bedrock,
    Import,
    Gateway,
    ChatGpt,
    Xai,
    Google,
}

impl Way {
    pub const ALL: [Way; 7] = [
        Way::Brave,
        Way::Bedrock,
        Way::Import,
        Way::Gateway,
        Way::ChatGpt,
        Way::Xai,
        Way::Google,
    ];

    /// The word that names this way on the command line, and the id of its authentication method.
    /// Not translated, because a script and an editor compare it.
    pub fn name(self) -> &'static str {
        match self {
            Way::Brave => "brave",
            Way::Bedrock => "bedrock",
            Way::Import => "import",
            Way::Gateway => "gateway",
            Way::ChatGpt => "chatgpt",
            Way::Xai => "xai",
            Way::Google => "google",
        }
    }

    /// The way `word` names, ignoring ASCII case, as `bravebot auth` reads it.
    pub fn named(word: &str) -> Option<Way> {
        Way::ALL
            .into_iter()
            .find(|way| way.name().eq_ignore_ascii_case(word))
    }

    /// What a person types in a terminal to sign in by this way. The one spelling of the command:
    /// the terminal's refusals, a failed turn's remedy and an editor's authentication methods all
    /// name it.
    pub fn login_command(self) -> &'static str {
        match self {
            Way::Brave => "bravebot auth login brave",
            Way::Bedrock => "bravebot auth login bedrock",
            Way::Import => "bravebot auth login import",
            Way::Gateway => "bravebot auth login gateway",
            Way::ChatGpt => "bravebot auth login chatgpt",
            Way::Xai => "bravebot auth login xai",
            Way::Google => "bravebot auth login google",
        }
    }

    /// The arguments appended to the agent's own command to run this way's `auth login`.
    pub fn login_arguments(self) -> [&'static str; 2] {
        [LOGIN_FLAG, self.name()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CLI-18: the ways are the closed list, each by a distinct lower-case word that reads back as
    /// itself, so an id compared with this list means the way and nothing else.
    #[test]
    fn every_way_reads_back_from_its_own_word() {
        for way in Way::ALL {
            assert_eq!(Way::named(way.name()), Some(way));
            assert_eq!(way.name(), way.name().to_ascii_lowercase());
        }
        let words: std::collections::HashSet<_> = Way::ALL.iter().map(|way| way.name()).collect();
        assert_eq!(words.len(), Way::ALL.len());
        assert_eq!(Way::named("leo"), None);
    }

    /// ACP-8: the terminal's refusals, a failed turn's remedy and an editor's authentication methods
    /// all print this one command, so a person is never told two different commands for one sign-in.
    #[test]
    fn the_login_command_is_the_auth_login_command_and_the_way() {
        let commands: Vec<_> = Way::ALL.iter().map(|way| way.login_command()).collect();
        assert_eq!(
            commands,
            [
                "bravebot auth login brave",
                "bravebot auth login bedrock",
                "bravebot auth login import",
                "bravebot auth login gateway",
                "bravebot auth login chatgpt",
                "bravebot auth login xai",
                "bravebot auth login google",
            ]
        );
        for way in Way::ALL {
            assert_eq!(
                way.login_command(),
                format!("bravebot auth login {}", way.name())
            );
        }
    }

    /// The arguments an editor appends to `bravebot acp` name the flag and the way, and nothing
    /// else (ACP-15).
    #[test]
    fn the_login_arguments_are_the_flag_and_the_way() {
        for way in Way::ALL {
            assert_eq!(way.login_arguments(), ["--login", way.name()]);
        }
    }
}
