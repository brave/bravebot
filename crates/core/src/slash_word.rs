//! The grammar of a slash command word (CMD-2), shared by the terminal's command table and the
//! editor dispatch of ACP-13, so a line is a command in both or in neither.
//!
//! Pure functions over the text a person typed. Nothing here reads a file, a model's output or a
//! tool result: the caller passes the person's own line and a word fixed in code.

/// The argument given to `command`, if that is what the line is.
///
/// The line is trimmed first, so a leading space or a trailing newline does not defeat a command.
/// `None` for anything else, so a prompt that merely mentions the word is still a prompt, and so is
/// a longer word that happens to start with it. The bare command with no argument is `Some("")`,
/// which the caller answers by saying what it needs rather than silently doing nothing. The
/// argument is the rest after one space, trimmed.
#[must_use]
pub fn argument_to<'a>(line: &'a str, command: &str) -> Option<&'a str> {
    let rest = line.trim().strip_prefix(command)?;
    if rest.is_empty() {
        return Some("");
    }
    // A following character that is not a space means a longer word, not this command.
    rest.strip_prefix(' ').map(str::trim)
}

/// Whether a line whose argument [`argument_to`] returned is the command.
///
/// A command that takes no argument is only ever itself: followed by words, the line is a prompt
/// (CMD-2). A command that takes an argument is the command whatever follows.
#[must_use]
pub fn is_the_command(argument: &str, takes_argument: bool) -> bool {
    takes_argument || argument.is_empty()
}

#[cfg(test)]
mod tests {
    use super::{argument_to, is_the_command};

    /// CMD-2. The whole word, and an argument only after a space; the line is trimmed first.
    ///
    /// Rejects: a prefix match on the word, a line that is not trimmed, and a bare word that is
    /// not the command.
    #[test]
    fn the_word_is_whole_and_the_line_is_trimmed() {
        assert_eq!(argument_to("/rename a name", "/rename"), Some("a name"));
        assert_eq!(argument_to("/rename", "/rename"), Some(""));
        assert_eq!(argument_to("/rename\n", "/rename"), Some(""));
        assert_eq!(argument_to(" /rename", "/rename"), Some(""));
        assert_eq!(
            argument_to("  /rename  spaced  ", "/rename"),
            Some("spaced")
        );
        assert_eq!(argument_to("/renamed thing", "/rename"), None);
        assert_eq!(argument_to("/rename\nthing", "/rename"), None);
        assert_eq!(argument_to("please /rename it", "/rename"), None);
    }

    /// CMD-2. A command that takes no argument is not the command when words follow it.
    ///
    /// Rejects: running a no-argument command on a line that carries words.
    #[test]
    fn a_command_without_an_argument_is_not_typed_when_words_follow() {
        assert!(is_the_command("", false));
        assert!(!is_the_command("please", false));
        assert!(is_the_command("", true));
        assert!(is_the_command("a focus", true));
    }
}
