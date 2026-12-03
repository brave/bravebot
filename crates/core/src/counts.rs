//! Sums of counts a gateway states, worked out where Verus proves they never wrap.
//!
//! A reply states how many tokens a request used, and a gateway can state any number a `u64`
//! holds. The figure only feeds accounting, so a sum that passes the largest number stops there
//! and does not fail a turn. Without that, a debug build panics and a release build wraps to a
//! small number that reads as the real one (docs/development/verification.md).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The sum of two counts, held at the largest number a count holds where it would pass it. The
/// sum is never worked out where it could pass that number, so it cannot wrap whatever the counts
/// are.
///
/// The contract states the sum as `crate::spec::held_at_the_largest`, and that it is never less
/// than either count, which a wrapped sum is.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r as int == crate::spec::held_at_the_largest(a as int, b as int),
        r >= a,
        r >= b,
))]
pub fn saturating_token_sum(a: u64, b: u64) -> u64 {
    if a > u64::MAX - b {
        return u64::MAX;
    }
    a + b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts that fit are added exactly, up to the last number a count holds.
    #[test]
    fn counts_that_fit_are_added_exactly() {
        assert_eq!(saturating_token_sum(0, 0), 0);
        assert_eq!(saturating_token_sum(3, 4), 7);
        assert_eq!(saturating_token_sum(u64::MAX, 0), u64::MAX);
        assert_eq!(saturating_token_sum(0, u64::MAX), u64::MAX);
        assert_eq!(saturating_token_sum(u64::MAX - 1, 1), u64::MAX);
        assert_eq!(saturating_token_sum(1, u64::MAX - 1), u64::MAX);
    }

    /// A sum past the largest number stops there, whichever count is the large one. The regression
    /// it rejects is an unchecked `a + b`, which panics a debug build and wraps in a release build
    /// to a number below both counts.
    #[test]
    fn a_sum_past_the_largest_number_stops_there() {
        assert_eq!(saturating_token_sum(u64::MAX, 1), u64::MAX);
        assert_eq!(saturating_token_sum(1, u64::MAX), u64::MAX);
        assert_eq!(saturating_token_sum(u64::MAX - 1, 2), u64::MAX);
        assert_eq!(saturating_token_sum(2, u64::MAX - 1), u64::MAX);
        assert_eq!(saturating_token_sum(u64::MAX, u64::MAX), u64::MAX);
        assert_eq!(
            saturating_token_sum(u64::MAX / 2 + 1, u64::MAX / 2 + 1),
            u64::MAX
        );
    }

    /// The sum is never below either count, so it cannot read as a smaller figure than one stated.
    #[test]
    fn a_sum_is_never_below_either_count() {
        for (a, b) in [
            (0, 0),
            (1, u64::MAX),
            (u64::MAX, u64::MAX),
            (u64::MAX / 2, u64::MAX / 2 + 2),
        ] {
            let sum = saturating_token_sum(a, b);
            assert!(sum >= a && sum >= b, "{a} + {b} gave {sum}");
        }
    }
}
