//! Which steps a `parallel` or `repeat` block of a plan may hold
//! ([RECIPE-10](../../../docs/specs/recipes.md#RECIPE-10),
//! [RECIPE-12](../../../docs/specs/recipes.md#RECIPE-12)).
//!
//! The block ranges come from a recipe file and index the plan's steps, so they are checked where
//! Verus proves that no index is out of bounds and that an accepted block holds only the steps its
//! rules allow (docs/development/verification.md). Where a block's steps come from is `manifest`'s.
//! The sentence for each rule refused here is written here, and `manifest` adds the step number.

use crate::compare::same_text;
use std::ops::Range;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The refusal at step `at` of a range that is empty, out of order or past the plan's end.
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(crate) fn misplaced(at: usize) -> (usize, &'static str) {
    (
        at,
        "a block holds no steps, or its steps are not the plan's next ones",
    )
}

/// What a step does, as far as a block's rules ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(verus_keep_ghost, verus_verify, derive(Structural))]
pub(crate) enum Kind {
    Read,
    Transform,
    Write,
    Other,
}

/// A step's kind, the slot it fills and the slots it reads.
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(crate) struct Held {
    pub(crate) kind: Kind,
    pub(crate) out: Option<String>,
    pub(crate) reads: Vec<String>,
}

/// The kind of the step that uses `tool`.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::kind_of_tool(tool@),
))]
pub(crate) fn kind_of(tool: &str) -> Kind {
    if same_text(tool, "read_file") || same_text(tool, "list_files") || same_text(tool, "search") {
        Kind::Read
    } else if same_text(tool, "process") {
        Kind::Transform
    } else if same_text(tool, "write_file") {
        Kind::Write
    } else {
        Kind::Other
    }
}

/// Whether a step in `held[from..to]` fills `slot`.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires
        from <= to <= held@.len(),
    ensures
        r == crate::spec::written_within(held@, from as int, to as int, slot@),
))]
fn written_within(held: &[Held], from: usize, to: usize, slot: &str) -> bool {
    let mut at = from;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            from <= at <= to <= held@.len(),
            forall|j: int| from <= j < at ==> !crate::spec::fills(#[trigger] held@[j], slot@),
        decreases to - at,
    ))]
    while at < to {
        let filled = match &held[at].out {
            Some(out) => same_text(out, slot),
            None => false,
        };
        if filled {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether step `step` reads a slot a step in `held[from..to]` fills.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires
        from <= to <= held@.len(),
        step < held@.len(),
    ensures
        r == crate::spec::reads_within(held@, from as int, to as int, step as int),
))]
fn reads_from(held: &[Held], from: usize, to: usize, step: usize) -> bool {
    let reads = &held[step].reads;
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            from <= to <= held@.len(),
            step < held@.len(),
            reads@ == held@[step as int].reads@,
            at <= reads@.len(),
            forall|k: int| 0 <= k < at ==>
                !crate::spec::written_within(held@, from as int, to as int,
                    #[trigger] reads@[k]@),
        decreases reads@.len() - at,
    ))]
    while at < reads.len() {
        if written_within(held, from, to, &reads[at]) {
            return true;
        }
        at += 1;
    }
    false
}

/// The step the branch `held[start..end]` of the block starting at `block` is refused at, and why.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires
        block <= start <= end <= held@.len(),
    ensures
        r is None <==> forall|i: int| start <= i < end ==>
            #[trigger] crate::spec::in_a_branch(held@, block as int, start as int, i),
))]
fn branch_refused(
    held: &[Held],
    block: usize,
    start: usize,
    end: usize,
) -> Option<(usize, &'static str)> {
    let mut at = start;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            block <= start <= at <= end <= held@.len(),
            forall|i: int| start <= i < at ==>
                #[trigger] crate::spec::in_a_branch(held@, block as int, start as int, i),
        decreases end - at,
    ))]
    while at < end {
        if !(held[at].kind == Kind::Read || held[at].kind == Kind::Transform) {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(!crate::spec::in_a_branch(held@, block as int, start as int, at as int));
            }
            return Some((
                at,
                "a branch holds only FILE_READ, FILE_LIST, FILE_SEARCH and TRANSFORM",
            ));
        }
        if reads_from(held, block, start, at) {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(!crate::spec::in_a_branch(held@, block as int, start as int, at as int));
            }
            return Some((
                at,
                "a branch reads only what was written before the block or earlier in itself",
            ));
        }
        at += 1;
    }
    None
}

/// The step a `parallel` block starting at `block` is refused at, and why. A block is accepted
/// exactly when its branches follow one another from `block` with no gap, lie inside the plan, hold
/// only reads and transforms, and read nothing an earlier branch writes. A read of a later branch's
/// slot is refused before this is asked, by `manifest`'s walk of the whole plan.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r is None <==> forall|b: int| 0 <= b < branches@.len() ==>
            #[trigger] crate::spec::branch_accepted(held@, block as int, branches@, b),
))]
pub(crate) fn parallel_refused(
    held: &[Held],
    block: usize,
    branches: &[Range<usize>],
) -> Option<(usize, &'static str)> {
    let mut next = block;
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= branches@.len(),
            block <= next,
            next as int == (if at == 0 { block as int } else { branches@[at - 1].end as int }),
            forall|b: int| 0 <= b < at ==>
                #[trigger] crate::spec::branch_accepted(held@, block as int, branches@, b),
        decreases branches@.len() - at,
    ))]
    while at < branches.len() {
        let start = branches[at].start;
        let end = branches[at].end;
        if start != next || end <= start || end > held.len() {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(!crate::spec::branch_accepted(held@, block as int, branches@, at as int));
            }
            return Some(misplaced(start));
        }
        let refused = branch_refused(held, block, start, end);
        if refused.is_some() {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(!crate::spec::branch_accepted(held@, block as int, branches@, at as int));
            }
            return refused;
        }
        next = end;
        at += 1;
    }
    None
}

/// The step a `repeat` block over `held[start..end]` is refused at, and why. A block is accepted
/// exactly when it lies inside the plan and holds no action but `write_file`.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r is None <==> start <= end <= held@.len()
            && forall|i: int| start <= i < end ==> (#[trigger] held@[i]).kind != Kind::Other,
))]
pub(crate) fn repeat_refused(
    held: &[Held],
    start: usize,
    end: usize,
) -> Option<(usize, &'static str)> {
    if end < start || end > held.len() {
        return Some(misplaced(start));
    }
    let mut at = start;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            start <= at <= end <= held@.len(),
            forall|i: int| start <= i < at ==> (#[trigger] held@[i]).kind != Kind::Other,
        decreases end - at,
    ))]
    while at < end {
        if held[at].kind == Kind::Other {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(held@[at as int].kind == Kind::Other);
            }
            return Some((
                at,
                "a repeat holds only FILE_READ, FILE_LIST, FILE_SEARCH, TRANSFORM and FILE_WRITE",
            ));
        }
        at += 1;
    }
    None
}
