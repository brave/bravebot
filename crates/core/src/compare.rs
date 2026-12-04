//! The comparisons a vouched entry and a remembered line are matched with, each with a contract.
//!
//! Verus has no model of a path, so [`same_path_buf`] is assumed to answer the uninterpreted
//! `spec::same_path_buf`, and [`is_number`] is assumed to answer `spec::is_number`, since
//! `remembered::is_number` parses. Verus proves the rest.

use crate::command::Route;
use std::path::PathBuf;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Whether two held paths are the same bytes.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::same_path_buf(*held, *seen),
))]
pub(crate) fn same_path_buf(held: &PathBuf, seen: &PathBuf) -> bool {
    held == seen
}

/// Whether two texts are the same.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == (a@ == b@),
))]
pub(crate) fn same_text(a: &str, b: &str) -> bool {
    a == b
}

/// Whether two argument lists are the same length and equal one for one.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::same_texts(a@, b@),
))]
pub(crate) fn same_texts(a: &[String], b: &[String]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            a.len() == b.len(),
            at <= a.len(),
            forall|i: int| 0 <= i < at ==> (#[trigger] a@[i])@ == b@[i]@,
        decreases a.len() - at,
    ))]
    while at < a.len() {
        let same = same_text(&a[at], &b[at]);
        if !same {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether a text is a number a slot admits, as `remembered::is_number` says.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::is_number(text@),
))]
pub(crate) fn is_number(text: &str) -> bool {
    crate::remembered::is_number(text)
}

/// Whether a text is a number an id slot admits, as `remembered::is_id` says.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::is_id(text@),
))]
pub(crate) fn is_id(text: &str) -> bool {
    crate::remembered::is_id(text)
}

/// Whether a text is a name an option admits, as `remembered::is_name` says.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::is_name(text@),
))]
pub(crate) fn is_name(text: &str) -> bool {
    crate::remembered::is_name(text)
}

/// Whether a text is a list of field names, as `remembered::is_field_list` says.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::is_field_list(text@),
))]
pub(crate) fn is_field_list(text: &str) -> bool {
    crate::remembered::is_field_list(text)
}

/// Whether `seen` is `before`, then a number a slot admits, then `after`.
///
/// The prefix and suffix are compared as bytes and the middle is handed to [`is_number`], so the
/// middle is a number exactly where `remembered::is_number` says it is.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::is_number_between(before@, after@, seen@),
))]
pub(crate) fn is_number_between(before: &str, after: &str, seen: &str) -> bool {
    seen.strip_prefix(before)
        .and_then(|rest| rest.strip_suffix(after))
        .is_some_and(crate::remembered::is_number)
}

/// Whether two lists of assignments are the same length and equal one for one, name and value.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::same_environment(a@, b@),
))]
pub(crate) fn same_environment(a: &[(String, String)], b: &[(String, String)]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            a.len() == b.len(),
            at <= a.len(),
            forall|i: int|
                0 <= i < at ==> (#[trigger] a@[i]).0@ == b@[i].0@ && a@[i].1@ == b@[i].1@,
        decreases a.len() - at,
    ))]
    while at < a.len() {
        let (name, value) = &a[at];
        let (other_name, other_value) = &b[at];
        if !same_text(name, other_name) || !same_text(value, other_value) {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether two routes are the same stream to the same path.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::same_route(*a, *b),
))]
pub(crate) fn same_route(a: &Route, b: &Route) -> bool {
    match (a, b) {
        (
            Route::Stdout { path, append },
            Route::Stdout {
                path: other,
                append: other_append,
            },
        )
        | (
            Route::Stderr { path, append },
            Route::Stderr {
                path: other,
                append: other_append,
            },
        ) => {
            let same_way = *append == *other_append;
            same_way && same_path_buf(path, other)
        }
        (Route::Stdin { path }, Route::Stdin { path: other })
        | (Route::Both { path }, Route::Both { path: other }) => same_path_buf(path, other),
        (Route::StderrToStdout, Route::StderrToStdout) => true,
        // Two different streams, or one stream sent to a file and one merged.
        _ => false,
    }
}

/// Whether two lists of routes are the same length and equal one for one.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::same_routes(a@, b@),
))]
pub(crate) fn same_routes(a: &[Route], b: &[Route]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            a.len() == b.len(),
            at <= a.len(),
            forall|i: int| 0 <= i < at ==> crate::spec::same_route(#[trigger] a@[i], b@[i]),
        decreases a.len() - at,
    ))]
    while at < a.len() {
        if !same_route(&a[at], &b[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// A character with an ASCII capital read as its small letter, as a number.
#[expect(
    clippy::manual_range_contains,
    reason = "Verus reads a comparison and not a range, and this function's contract is proved"
)]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r as int == crate::spec::ascii_folded(c),
))]
fn ascii_folded(c: char) -> u32 {
    if c >= 'A' && c <= 'Z' {
        c as u32 + 32
    } else {
        c as u32
    }
}

/// Whether variable names are compared without regard to ASCII case, as Windows compares them.
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(crate) const FOLD_CASE: bool = cfg!(windows);

/// Whether two variable names are one name, as `str::eq_ignore_ascii_case` answers where `fold`
/// and as `==` answers where not.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::same_variable(a@, b@, fold),
))]
pub(crate) fn same_variable(a: &str, b: &str, fold: bool) -> bool {
    if !fold {
        return same_text(a, b);
    }
    let left = crate::trust::chars_of(a);
    let right = crate::trust::chars_of(b);
    if left.len() != right.len() {
        return false;
    }
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            left@ == a@,
            right@ == b@,
            left.len() == right.len(),
            at <= left.len(),
            forall|i: int| 0 <= i < at ==> crate::spec::ascii_folded(#[trigger] left@[i])
                == crate::spec::ascii_folded(right@[i]),
        decreases left.len() - at,
    ))]
    while at < left.len() {
        // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
        let differs = ascii_folded(left[at]) != ascii_folded(right[at]);
        if differs {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(crate::spec::ascii_folded(a@[at as int])
                    != crate::spec::ascii_folded(b@[at as int]));
            }
            return false;
        }
        at += 1;
    }
    true
}

/// Whether some name in `held` is `name`, as [`same_variable`] compares them.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::inherits(held@, name@, fold),
))]
fn inherits(held: &[String], name: &str, fold: bool) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= held.len(),
            forall|i: int|
                0 <= i < at ==> !crate::spec::same_variable(#[trigger] held@[i]@, name@, fold),
        decreases held.len() - at,
    ))]
    while at < held.len() {
        if same_variable(&held[at], name, fold) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether no name in `held` is any of `names`, as [`same_variable`] compares them.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::inherits_none(held@, names@, fold),
))]
pub(crate) fn inherits_none(held: &[String], names: &[&str], fold: bool) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= names.len(),
            forall|j: int| 0 <= j < at ==> !crate::spec::inherits(held@, #[trigger] names@[j]@, fold),
        decreases names.len() - at,
    ))]
    while at < names.len() {
        // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
        let inherited = inherits(held, names[at], fold);
        if inherited {
            return false;
        }
        at += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that compares variable names without regard to case gives a program
    /// `grep_options` as `GREP_OPTIONS`, so a spelling in another case has to count as the listed
    /// variable there, and as `eq_ignore_ascii_case` folds, since that is how Windows folds. A
    /// host that tells them apart gives the program only the name as written, so there a spelling
    /// in another case is another variable.
    #[test]
    fn a_variable_name_is_folded_only_where_the_host_folds_it() {
        for (a, b) in [
            ("GREP_OPTIONS", "grep_options"),
            ("GREP_OPTIONS", "GREP_OPTIONS"),
            ("GREP_OPTIONS", "GREP_OPTION"),
            ("GREP_OPTIONS", "GREP_OPTIONT"),
            ("\u{c9}", "\u{e9}"),
            ("[", "{"),
            ("@", "`"),
            ("", ""),
        ] {
            assert_eq!(
                same_variable(a, b, true),
                a.eq_ignore_ascii_case(b),
                "{a} and {b} folded"
            );
            assert_eq!(same_variable(a, b, false), a == b, "{a} and {b} as written");
        }
        let held = ["HOME".to_owned(), "grep_options".to_owned()];
        assert!(!inherits_none(&held, &["GREP_OPTIONS"], true));
        assert!(inherits_none(&held, &["GREP_OPTIONS"], false));
        assert!(!inherits_none(&held, &["grep_options"], false));
        assert!(inherits_none(&held, &["POSIXLY_CORRECT"], true));
        assert!(inherits_none(&held, &[], true));
        assert!(inherits_none(&[], &["GREP_OPTIONS"], true));
        assert_eq!(FOLD_CASE, cfg!(windows));
    }
}
