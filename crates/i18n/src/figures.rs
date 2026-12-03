//! How long something took and how many tokens it spent, shared by the terminal and the desktop
//! bridge so both say them in the same words (SHARE-001). Each is in the locale the process chose
//! ([`crate::locale`]).
//!
//! The messages are reached by their generated items, which is what [`crate::t!`] expands to: an
//! exported macro cannot be named by path inside the crate that generates it.

use crate::messages::{
    CountTokens, CountTokensThousands, ElapsedMinutes, ElapsedSeconds, number_decimal_separator,
};

/// A whole number of seconds the way someone waiting reads it.
///
/// Seconds alone up to a minute, then minutes and seconds. No hours: a turn that ran that long
/// has gone wrong, and `73m 04s` says so more plainly than `1h 13m`.
pub fn format_elapsed(seconds: u64) -> String {
    if seconds < 60 {
        return ElapsedSeconds { seconds }.render();
    }
    // Zero-padded here rather than in the catalog, since the padding is what keeps the line from
    // twitching as the seconds roll over and is not something a translation gets a say in.
    ElapsedMinutes {
        minutes: seconds / 60,
        seconds: format!("{:02}", seconds % 60),
    }
    .render()
}

/// A token count in the units a person reads it in: whole up to a thousand, then thousands to one
/// decimal.
pub fn format_tokens(count: u64) -> String {
    if count < 1_000 {
        return CountTokens { count }.render();
    }
    // The one fraction the interface shows, so the one place a language that does not write a
    // point between a whole number and its fraction has anything to say about it.
    let thousands =
        format!("{:.1}", count as f64 / 1_000.0).replace('.', number_decimal_separator());
    CountTokensThousands { thousands }.render()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rejects minutes shown one second early or late, seconds that are not padded, and hours.
    #[test]
    fn a_duration_changes_to_minutes_at_sixty_seconds() {
        assert_eq!(format_elapsed(0), "0s");
        assert_eq!(format_elapsed(59), "59s");
        assert_eq!(format_elapsed(60), "1m 00s");
        assert_eq!(format_elapsed(61), "1m 01s");
        assert_eq!(format_elapsed(4_384), "73m 04s");
    }

    /// Rejects thousands shown one token early or late, and a plural for one token.
    #[test]
    fn a_token_count_changes_to_thousands_at_a_thousand() {
        assert_eq!(format_tokens(0), "0 tokens");
        assert_eq!(format_tokens(1), "1 token");
        assert_eq!(format_tokens(999), "999 tokens");
        assert_eq!(format_tokens(1_000), "1.0k tokens");
        assert_eq!(format_tokens(12_400), "12.4k tokens");
    }
}
