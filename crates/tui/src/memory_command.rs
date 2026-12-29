//! The argument to `/memory` ([MEMORY-15]).
//!
//! The bare word lists each definition's memory. `withdraw <name>` and `restore <name>` take one
//! listed memory out of the offered ones and put it back, each after the person confirms. The name
//! is typed by the person, so it is checked against the listing before anything is asked or
//! recorded; what is here only reads the words.
//!
//! [MEMORY-15]: ../../../docs/specs/definition-memory.md

/// The word that withdraws a memory.
const WITHDRAW: &str = "withdraw";
/// The word that offers a withdrawn memory again.
const RESTORE: &str = "restore";

/// What the argument to `/memory` asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// The bare word: list each definition's memory.
    List,
    /// Withdraw the memory of the definition with this name.
    Withdraw(String),
    /// Offer the withdrawn memory of the definition with this name again.
    Restore(String),
    /// Anything else, answered by saying what the command takes.
    Unreadable,
}

/// Read the argument to `/memory`.
///
/// Exactly one word after `withdraw` or `restore` is a name. Anything else is unreadable rather
/// than a guess, since a guessed name would change which memory a run is told of.
pub fn parse(argument: &str) -> Asked {
    let mut words = argument.split_whitespace();
    let Some(word) = words.next() else {
        return Asked::List;
    };
    let (Some(name), None) = (words.next(), words.next()) else {
        return Asked::Unreadable;
    };
    match word {
        WITHDRAW => Asked::Withdraw(name.to_owned()),
        RESTORE => Asked::Restore(name.to_owned()),
        _ => Asked::Unreadable,
    }
}

#[cfg(test)]
mod tests {
    use super::{Asked, parse};

    /// MEMORY-15. The bare word lists, and each of the two words takes exactly one name.
    ///
    /// Rejects: a withdrawal that guesses a name where none or several are typed, a restore read
    /// as a withdrawal, and a word that is not one of the two taken as a listing.
    #[test]
    fn withdraw_and_restore_take_exactly_one_name() {
        assert_eq!(parse(""), Asked::List);
        assert_eq!(parse("  "), Asked::List);
        assert_eq!(
            parse("withdraw keeper"),
            Asked::Withdraw("keeper".to_string())
        );
        assert_eq!(
            parse("restore  keeper "),
            Asked::Restore("keeper".to_string())
        );
        for unreadable in [
            "withdraw",
            "restore",
            "withdraw a b",
            "restore a b",
            "keeper",
            "Withdraw keeper",
            "forget keeper",
        ] {
            assert_eq!(parse(unreadable), Asked::Unreadable, "{unreadable}");
        }
    }
}
