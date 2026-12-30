//! Where a page of a bounded answer stops, from byte counts alone.
//!
//! A page of `read_git`'s log with messages holds at most a fixed number of bytes
//! ([GIT-12](../../../docs/specs/tools/read-git.md#GIT-12)). The counts added up here are the
//! lengths of lines read from a file, so the sum is worked out where Verus proves it never wraps
//! (docs/development/verification.md). Which lines are counted, and what is done with the answer,
//! is the caller's.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The bytes a page holds once `more` are added to the `used` it holds, where that is at most
/// `most`, and `None` where it would pass `most`. The sum is never worked out where it could pass
/// `most`, so it cannot wrap whatever the counts are.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r is Some <==> used + more <= most,
        r is Some ==> r->Some_0 == used + more,
))]
pub fn within(used: usize, more: usize, most: usize) -> Option<usize> {
    if used > most || more > most - used {
        return None;
    }
    Some(used + more)
}

/// Whether an answer collected in chunks keeps the next one: nothing was left out before it, and
/// the `held` bytes with its `more` are at most `most`. Once a chunk is left out, so is every later
/// one, so what is held is the start of the answer with no gap in it. `bravebot-peer` asks this of
/// each chunk a worker writes (WORKER-6).
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r <==> !cut && held + more <= most,
))]
pub fn keeps(cut: bool, held: usize, more: usize, most: usize) -> bool {
    !cut && within(held, more, most).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page may be filled to its last byte, and not one past it.
    #[test]
    fn a_page_holds_up_to_its_bound_and_not_past_it() {
        assert_eq!(within(0, 0, 0), Some(0));
        assert_eq!(within(19_990, 10, 20_000), Some(20_000));
        assert_eq!(within(19_990, 11, 20_000), None);
        assert_eq!(within(20_001, 0, 20_000), None);
    }

    /// A chunk that fills the cap exactly is kept, one past it is not, and nothing is kept after a
    /// chunk was left out, however small.
    #[test]
    fn a_collected_answer_keeps_up_to_its_cap_and_nothing_after_a_cut() {
        assert!(keeps(false, 90, 10, 100));
        assert!(!keeps(false, 90, 11, 100));
        assert!(!keeps(true, 0, 0, 100));
        assert!(!keeps(false, usize::MAX, 1, 100));
    }

    /// Counts whose sum is past what a `usize` holds are refused rather than wrapped to a small
    /// number that would read as fitting.
    #[test]
    fn counts_whose_sum_would_wrap_do_not_fit() {
        assert_eq!(within(usize::MAX, 1, usize::MAX), None);
        assert_eq!(within(1, usize::MAX, usize::MAX), None);
        assert_eq!(within(usize::MAX, 1, 20_000), None);
        assert_eq!(within(2, usize::MAX - 1, 20_000), None);
    }
}
