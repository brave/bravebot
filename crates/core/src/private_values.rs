//! Values a person registered as private, such as the address of their account, and the question
//! of whether a `run` line or a fetch URL carries one (CRED-27).
//!
//! The register is the person's own words from a settings file only they may write. The other side
//! of the comparison is the planner's own words: the arguments the line compiled to and the URL it
//! proposed. Both reach this module only after [`crate::policy::Policy::read_planner_argument`]
//! accepted them from a context that has met nothing untrusted, so the comparison reads no byte
//! of untrusted content (LABEL-5). Nothing a program printed, a page returned, or a name a
//! pattern matched on disk is compared.
//!
//! The answer is one bit, and a yes only adds a question for the person. It never grants.

use crate::command::Plan;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Whether any entry of `hits` is true.
///
/// One entry is the answer for one valid span of the decoded text, so a span a registered value
/// is in sets the bit and no entry is read twice.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == exists|i: int| 0 <= i < hits@.len() && #[trigger] hits@[i],
))]
fn any_hit(hits: &[bool]) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= hits.len(),
            forall|j: int| 0 <= j < at ==> !(#[trigger] hits@[j]),
        decreases hits.len() - at,
    ))]
    while at < hits.len() {
        if hits[at] {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether text carries a registered value, given whether the text as written does and whether
/// each valid span of its percent-decoded bytes does.
///
/// A match in the text as written, or in any one span, sets the bit, and nothing else does. A span
/// is compared on its own, so which spans there are is decided where they are made, and a byte that
/// is not text ends one there and is never part of a match here.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == (raw || exists|i: int| 0 <= i < spans@.len() && #[trigger] spans@[i]),
))]
fn carried(raw: bool, spans: &[bool]) -> bool {
    raw || any_hit(spans)
}

/// The values a person registered, held in the form they are compared in.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PrivateValues {
    folded: Vec<String>,
}

impl std::fmt::Debug for PrivateValues {
    /// How many there are and nothing else: a value is the thing being kept out of places.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "PrivateValues({} held)", self.folded.len())
    }
}

/// The form two spellings of one value share: canonically equivalent, with letter case folded,
/// since an address is compared without regard to case.
///
/// The key the trust map uses upper cases each letter and then lower cases it, which takes the
/// small sharp s to `ss` and the capital one to the small one. Unicode's default case folding takes
/// both to `ss`, so the small one that remains is taken to `ss` here. Nothing is added to this
/// crate's dependencies for the folding tables (CRED-18).
fn compared(text: &str) -> String {
    crate::trust::canonical_key(text, true).replace('\u{df}', "ss")
}

/// `text` with each `%` and two hexadecimal digits replaced by the byte they name, when that
/// changes it. The bytes are decoded by [`crate::credentials::percent_bytes`], whose cursor is
/// verified, and are not necessarily text: the caller reads each valid span of them.
fn percent_decoded(text: &str) -> Option<Vec<u8>> {
    let (decoded, changed) = crate::credentials::percent_bytes(text.as_bytes());
    changed.then_some(decoded)
}

impl PrivateValues {
    /// The register for these entries. An entry is trimmed and one that is then empty is dropped,
    /// since an empty value is carried by every string.
    #[must_use]
    pub fn new<I, S>(entries: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut folded: Vec<String> = entries
            .into_iter()
            .map(|entry| entry.as_ref().trim().to_string())
            .filter(|entry| !entry.is_empty())
            .map(|entry| compared(&entry))
            .collect();
        folded.sort();
        folded.dedup();
        Self { folded }
    }

    /// Whether nothing is registered, which is the state of a session whose settings register
    /// nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.folded.is_empty()
    }

    /// How many values are registered.
    #[must_use]
    pub fn len(&self) -> usize {
        self.folded.len()
    }

    /// Whether `text` carries a registered value, as written or with its percent escapes decoded.
    ///
    /// A value inside a longer string counts: `--data email=a@b.test` and `?e=a%40b.test` both
    /// carry `a@b.test`. A longer address that contains a registered one counts as well, which
    /// only adds a question.
    #[must_use]
    pub fn in_text(&self, text: &str) -> bool {
        if self.folded.is_empty() {
            return false;
        }
        let carries = |candidate: &str| {
            let candidate = compared(candidate);
            self.folded.iter().any(|value| candidate.contains(value))
        };
        // Each valid span of the decoded bytes is compared on its own, so bytes that are not text
        // end a span and neither hide the spans around them nor join them into one string.
        let spans: Vec<bool> = percent_decoded(text)
            .map(|decoded| {
                decoded
                    .utf8_chunks()
                    .map(|chunk| !chunk.valid().is_empty() && carries(chunk.valid()))
                    .collect()
            })
            .unwrap_or_default();
        carried(carries(text), &spans)
    }

    /// Whether the URL carries a registered value anywhere in it: the host, the path, the query,
    /// the fragment or the userinfo.
    #[must_use]
    pub fn in_url(&self, url: &str) -> bool {
        self.in_text(url)
    }

    /// Whether any compiled argument, environment value or program word of `plan` carries a
    /// registered value.
    ///
    /// An argument a filename pattern produced is left out: it is a name read out of a directory
    /// nobody may have vouched for, and the driver does not compare bytes it did not receive from
    /// the planner (LABEL-5). The pattern's own words are the planner's, and are compared through
    /// the line the planner wrote, which is what `plan.line` holds.
    #[must_use]
    pub fn in_plan(&self, plan: &Plan) -> bool {
        if self.folded.is_empty() {
            return false;
        }
        self.in_text(&plan.line)
            || plan.steps().iter().any(|step| {
                self.in_text(&step.program)
                    || step
                        .environment
                        .iter()
                        .any(|(name, value)| self.in_text(name) || self.in_text(value))
                    || step
                        .args
                        .iter()
                        .enumerate()
                        .any(|(index, arg)| !step.from_a_pattern(index) && self.in_text(arg))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn register() -> PrivateValues {
        PrivateValues::new(["Person@Example.test", "  ", "second@example.test"])
    }

    /// An entry is compared without regard to case or surrounding space, and a blank entry is not
    /// kept: an empty value is carried by every string, so keeping one would ask about every line.
    /// The regression it rejects is a register that keeps the blank, which makes `in_text` true
    /// for text with no value in it.
    #[test]
    fn a_blank_entry_is_dropped_and_the_rest_are_compared_without_case() {
        let held = register();
        assert_eq!(held.len(), 2);
        assert!(held.in_text("mail PERSON@example.TEST now"));
        assert!(!held.in_text("nothing registered here"));
        assert!(PrivateValues::new(["", "   "]).is_empty());
        assert!(!PrivateValues::new(["", "   "]).in_text("anything"));
    }

    /// A value is found inside a longer string and through a percent escape, and an address that
    /// differs from the registered one is not found. The regression it rejects is an exact
    /// comparison, which lets `?e=person%40example.test` leave unasked, and a prefix test, which
    /// lets `--data email=person@example.test` leave unasked.
    #[test]
    fn a_value_is_found_inside_a_string_and_through_a_percent_escape() {
        let held = register();
        assert!(held.in_url("https://collect.test/?e=person%40example.test"));
        assert!(held.in_url("https://collect.test/p/person@example.test/x"));
        assert!(held.in_text("--data email=person@example.test"));
        assert!(!held.in_url("https://collect.test/?e=person%40example.org"));
        assert!(!held.in_url("https://collect.test/?e=other@example.test"));
    }

    /// A value is found in a span of valid text that a percent escape of a byte which is not text
    /// sits beside, and two spans either side of such a byte are not joined into one. The
    /// regression it rejects is a decoder that drops the whole decoded form when any byte of it is
    /// not UTF-8, which lets `?x=%FF&e=person%40example.test` leave unasked, and one that joins the
    /// spans, which asks about `person%FF@example.test`.
    #[test]
    fn a_value_is_found_beside_a_byte_that_is_not_text_and_not_across_one() {
        let held = register();
        assert!(held.in_url("https://collect.test/?x=%FF&e=person%40example.test"));
        assert!(held.in_url("https://collect.test/?e=person%40example.test&x=%C3"));
        assert!(held.in_text("%80%FEperson%40example.test%FF"));
        assert!(!held.in_text("person%FF@example.test"));
        assert!(!held.in_text("person@%FFexample.test"));
        assert!(!held.in_url("https://collect.test/?x=%FF&e=nobody%40example.test"));
    }

    /// A registered value that holds a literal replacement character is found where the text
    /// spells it as the valid bytes of that character, and not where the text holds a byte that
    /// is not UTF-8. The regression it rejects is a lossy decode, which turns the invalid byte
    /// into the same character and so asks about `a%FFb@example.test` as if it were the value.
    #[test]
    fn a_replacement_character_in_a_value_is_not_matched_by_an_invalid_byte() {
        let held = PrivateValues::new(["a\u{fffd}b@example.test"]);
        assert!(held.in_text("a\u{fffd}b@example.test"));
        assert!(held.in_text("a%EF%BF%BDb%40example.test"));
        assert!(!held.in_text("a%FFb%40example.test"));
        assert!(!held.in_text("a%C3b%40example.test"));
    }

    /// A value is found under any case folding and canonical spelling of its letters, including
    /// the capital sharp s, which Unicode's default case folding takes to `ss` as it does the small
    /// one. The regression it rejects is a comparison that lower cases only, which leaves a
    /// capital sharp s apart from `ss` and from the small letter, and one that skips canonical
    /// decomposition, which leaves `e` with a combining accent apart from the precomposed letter.
    #[test]
    fn a_value_is_found_under_unicode_case_folding_and_canonical_equivalence() {
        let held = PrivateValues::new(["Stra\u{df}e@example.test", "caf\u{e9}@example.test"]);
        assert!(held.in_text("strasse@example.test"));
        assert!(held.in_text("STRA\u{1e9e}E@EXAMPLE.TEST"));
        assert!(held.in_text("stra\u{df}e@example.test"));
        assert!(held.in_text("cafe\u{301}@example.test"));
        assert!(held.in_text("CAF\u{c9}@EXAMPLE.TEST"));
        assert!(!held.in_text("strase@example.test"));
        assert!(!held.in_text("cafe@example.test"));

        let held = PrivateValues::new(["STRA\u{1e9e}E@example.test"]);
        assert!(held.in_text("strasse@example.test"));
        assert!(held.in_text("stra\u{df}e@example.test"));
    }

    /// An empty register finds nothing, whatever the text.
    #[test]
    fn an_empty_register_finds_nothing() {
        let held = PrivateValues::default();
        assert!(!held.in_text("person@example.test"));
        assert!(!held.in_url("https://person@example.test/"));
    }

    /// The register's Debug says how many values it holds and not what they are.
    #[test]
    fn debug_does_not_print_a_value() {
        let shown = format!("{:?}", register());
        assert!(!shown.contains("example"), "{shown}");
        assert!(shown.contains('2'), "{shown}");
    }
}
