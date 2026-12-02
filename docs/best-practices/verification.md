# Verification

<!-- applicability: paths:crates/,verify/ -->

What a reviewer checks about a Verus contract, which `make check-verus` cannot: it reports that the
code meets the contract, never that the contract says the right thing or that a change needed one.
[development/verification.md](../development/verification.md) is how a contract is written and run.

---

<a id="VER-001"></a>

## Code a reviewer would otherwise trust gets a contract

**A gate, a change to the label lattice or to `Labelled`, and arithmetic, an index or a slice on a
length or an offset from outside come with a Verus contract where the crate is set up for one.** A
test shows the inputs somebody chose; a contract states the property for every input, and a later
edit that breaks it fails `make check-verus`. A fix for a panic or an overflow comes with the
contract that refuses the old code and a mutation in `verify/mutations.txt` that restores it.

Where the crate is not set up for Verus yet, the pull request says so and names the property a
contract would state, so the gap is a sentence somebody can act on rather than nothing.

---

<a id="VER-002"></a>

## A contract says what the code is for, and can fail

**A contract is written from the meaning of the function, not from its body, and ships with a
mutation Verus refuses.** An `ensures` that restates the body proves the code equals itself, and a
contract no broken body could fail proves nothing. Read the contract against what the function is
for, and the mutation against the defect the contract exists to refuse. A contract that changes in
`verify/contracts.txt` is weaker or stronger than it was, and the pull request says which and why.

A function marked `external_body` is assumed rather than proved. A new one is named in the pull
request, with the reason Verus cannot read it, and is small enough to check by eye.

A pull request labelled `proof-weakened` has its job summary list every contract removed or
changed, mutation removed, and assumption or survivor added where the base had a proof. Read each
against the description, which says why it is right: a contract changed to say more is fine, and one
the description does not account for is a weakening to send back.

A pull request labelled `proof-assumes` adds an assumption or a survivor on code the base had no
contract for. Check each assumed `ensures` against the body it stands for: an `external_body`
wrapper for the `format!`, `chars` or `clone` a proof could not read is fine where its `ensures`
says exactly what the call returns, and one that says more is a proof of nothing to send back.

A new entry in `verify/survivors.txt` is a change to a contracted function that Verus still
verifies. Read its reason against the change: one that makes a gate stricter, or that changes
nothing the function returns, may be listed. One that lets more through is a contract that does
not state what it is for, and the pull request strengthens the contract instead.
