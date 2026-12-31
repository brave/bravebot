//! The argument to `/watch`.
//!
//! The mechanism a watch is, and every bound on it, is [`bravebot_agent::watch`], because a watch
//! is not a terminal thing and a front end that draws nothing keeps them on the same terms. What
//! is here is the half that *is* a terminal thing: the words a person types at this interface to
//! see what is live, to end one, and to arm one on a path they name.
//!
//! The argument is read by [`bravebot_agent::watch::parse_typed`], which the desktop's typed
//! `/watch` reads it with too, so both take the same forms. The names here are the terminal's.

/// What the argument to `/watch` asked for.
pub use bravebot_agent::watch::Typed as Asked;

/// Read the argument to `/watch`.
pub use bravebot_agent::watch::parse_typed as parse;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bare_word_lists_what_is_live() {
        assert_eq!(parse(""), Asked::List);
        assert_eq!(parse("   "), Asked::List);
    }

    #[test]
    fn stop_and_a_number_ends_that_watch() {
        assert_eq!(parse("stop 3"), Asked::Stop(3));
        assert_eq!(parse("stop   12  "), Asked::Stop(12));
    }

    #[test]
    fn a_path_arms_a_watch_on_it() {
        assert_eq!(parse("src/main.rs"), Asked::Arm("src/main.rs".to_string()));
        assert_eq!(parse("  @notes.md "), Asked::Arm("notes.md".to_string()));
        assert_eq!(parse("my notes.md"), Asked::Arm("my notes.md".to_string()));
        assert_eq!(
            parse("stopwatch.md"),
            Asked::Arm("stopwatch.md".to_string())
        );
    }

    /// Answered by saying what the command takes rather than by guessing which watch was meant:
    /// ending the wrong one is the mistake a guess makes here.
    #[test]
    fn anything_else_is_answered_by_saying_what_the_command_takes() {
        for argument in ["stop", "stop all", "3", "stop three", "@", "a\u{7}b.md"] {
            assert_eq!(parse(argument), Asked::Unreadable, "{argument}");
        }
    }
}
