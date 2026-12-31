//! The argument to `/memory` ([MEMORY-15], [MEMORY-17]).
//!
//! The bare word lists each definition's memory. `withdraw <name>` and `restore <name>` take one
//! listed memory out of the offered ones and put it back, recorded as typed. `show <name>` and
//! `delete <name> <number>` read and delete the dated records of one. The name is typed by the
//! person, so it is checked against the listing before anything is done; what is here only reads
//! the words.
//!
//! [MEMORY-15]: ../../../docs/specs/definition-memory.md
//! [MEMORY-17]: ../../../docs/specs/definition-memory.md

use bravebot_agent::memory::records::{is_date, number};

/// The word that withdraws a memory.
const WITHDRAW: &str = "withdraw";
/// The word that offers a withdrawn memory again.
const RESTORE: &str = "restore";
/// The word that shows a memory's records.
const SHOW: &str = "show";
/// The word that deletes one of them.
const DELETE: &str = "delete";
/// The flag naming the date `show` answers for.
const AS_OF: &str = "--as-of";

/// What the argument to `/memory` asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// The bare word: list each definition's memory.
    List,
    /// Withdraw the memory of the definition with this name.
    Withdraw(String),
    /// Offer the withdrawn memory of the definition with this name again.
    Restore(String),
    /// Show the records of this definition's memory that hold on a date, today where none is
    /// given.
    Show { name: String, as_of: Option<String> },
    /// Delete the record of this number from this definition's memory.
    Delete { name: String, id: usize },
    /// `--as-of` followed by a word that is not a date.
    BadDate(String),
    /// Anything else, answered by saying what the command takes.
    Unreadable,
}

/// Read the argument to `/memory`.
///
/// Each form takes exactly the words it names. Anything else is unreadable rather than a guess,
/// since a guessed name would change which memory a run is told of, or which record is deleted.
pub fn parse(argument: &str) -> Asked {
    let words: Vec<&str> = argument.split_whitespace().collect();
    match words.as_slice() {
        [] => Asked::List,
        [WITHDRAW, name] => Asked::Withdraw(name.to_string()),
        [RESTORE, name] => Asked::Restore(name.to_string()),
        [SHOW, name] => Asked::Show {
            name: name.to_string(),
            as_of: None,
        },
        [SHOW, name, AS_OF, date] if is_date(date) => Asked::Show {
            name: name.to_string(),
            as_of: Some(date.to_string()),
        },
        [SHOW, _, AS_OF, date] => Asked::BadDate(date.to_string()),
        [DELETE, name, id] => match number(id) {
            Some(id) => Asked::Delete {
                name: name.to_string(),
                id,
            },
            None => Asked::Unreadable,
        },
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

    /// MEMORY-17. `show` takes a name and at most one date after `--as-of`, and `delete` a name
    /// and one record number.
    ///
    /// Rejects: a date that is no date read as today, so a person is shown what holds now and told
    /// it held then; a delete guessing a record where the number is missing, zero or not a
    /// number; and words past the form ignored.
    #[test]
    fn show_takes_a_date_and_delete_takes_a_record_number() {
        assert_eq!(
            parse("show keeper"),
            Asked::Show {
                name: "keeper".to_string(),
                as_of: None
            }
        );
        assert_eq!(
            parse("show keeper --as-of 2026-01-31"),
            Asked::Show {
                name: "keeper".to_string(),
                as_of: Some("2026-01-31".to_string())
            }
        );
        assert_eq!(
            parse("delete keeper 12"),
            Asked::Delete {
                name: "keeper".to_string(),
                id: 12
            }
        );
        for bad in ["yesterday", "2026-02-30", "2026-1-1"] {
            assert_eq!(
                parse(&format!("show keeper --as-of {bad}")),
                Asked::BadDate(bad.to_string())
            );
        }
        for unreadable in [
            "show",
            "show keeper now",
            "show keeper --as-of",
            "show keeper --as-of 2026-01-01 more",
            "delete keeper",
            "delete keeper 0",
            "delete keeper -1",
            "delete keeper +1",
            "delete keeper one",
            "delete keeper 1 2",
        ] {
            assert_eq!(parse(unreadable), Asked::Unreadable, "{unreadable}");
        }
    }
}
