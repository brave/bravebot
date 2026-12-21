#!/usr/bin/env python3
"""Prove each mechanical check fires.

A check that never fires is worse than no check: it reports a clean spec tree forever and
somebody trusts it. Each case here builds a small fixture repository, breaks exactly one
thing, and asserts that exactly that check reports it. The first case breaks nothing, so a
check that fires on anything at all is caught too.

The cases after those cover the generated list of clauses nothing pins: the line a clause gets,
what stays out of it, and which runs may write the file.

    python3 agents/skills/check-spec/selftest.py
"""

import contextlib
import io
import json
import os
import shutil
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import tempfile
from pathlib import Path, PurePosixPath, PureWindowsPath
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parent))

import importlib.util  # noqa: E402

import reviewed  # noqa: E402
from specs import TestIndex, load_specs  # noqa: E402

spec = importlib.util.spec_from_file_location(
    "check_spec", Path(__file__).resolve().parent / "check-spec.py"
)
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)

_drafts = importlib.util.spec_from_file_location(
    "draft_issues", Path(__file__).resolve().parent / "draft-issues.py"
)
draft = importlib.util.module_from_spec(_drafts)
_drafts.loader.exec_module(draft)


DOCUMENTED_BY = "documented-by: docs/website/docs/demo.md"

CLEAN_SPEC = f"""\
---
id: DEMO
title: A demonstration
status: normative
governs:
  - crates/demo/src/lib.rs
guards:
  - symbol: Gate::open
    every-spelling: yes
    sites:
      - crates/demo/src/lib.rs: 1
  - symbol: Gate::new
    sites:
      - crates/demo/src/lib.rs: 1
{DOCUMENTED_BY}
---

## Clauses

<a id="DEMO-1"></a>
### DEMO-1: the gate opens only once

`verified-by: bravebot_demo::lib::the_gate_opens_only_once`

<a id="DEMO-2"></a>
### DEMO-2: nothing else can open it

`verified-by: by-construction (the field is private)`
"""

CLEAN_README = """\
# Specs

| Spec | Id | Clauses | Topic |
|---|---|---|---|
| [demo.md](demo.md) | `DEMO` | 2 | a demonstration |
"""

CLEAN_SOURCE = """\
pub struct Gate;

impl Gate {
    pub fn open(&self) {}

    pub fn new<S: Into<String>>(_name: S) -> Self {
        Gate
    }
}

fn opens_twice() {}

#[cfg(test)]
mod tests {
    #[test]
    fn the_gate_opens_only_once() {}
}
"""


# The same gate with its type and its `impl` indented inside a module, which is where one type
# among several in a file lands.
NESTED_SOURCE = """\
pub mod gate {
    pub struct Gate;

    impl Gate {
        pub fn open(&self) {}

        pub fn new<S: Into<String>>(_name: S) -> Self {
            Gate
        }
    }
}

fn opens_twice() {}

#[cfg(test)]
mod tests {
    #[test]
    fn the_gate_opens_only_once() {}
}
"""


def build_fixture(root):
    (root / "docs" / "specs").mkdir(parents=True)
    (root / "docs" / "specs" / "demo.md").write_text(CLEAN_SPEC, encoding="utf-8")
    (root / "docs" / "specs" / "README.md").write_text(CLEAN_README, encoding="utf-8")
    # No clause here is verified by nothing, so the list the fixture starts with is empty.
    (root / check.UNVERIFIED_FILE).parent.mkdir(parents=True, exist_ok=True)
    (root / check.UNVERIFIED_FILE).write_text(check.render_unverified([]), encoding="utf-8")
    website = root / "docs" / "website" / "docs"
    website.mkdir(parents=True)
    (website / "demo.md").write_text("# Demo\n", encoding="utf-8")
    (root / "crates" / "demo" / "src").mkdir(parents=True)
    (root / "crates" / "demo" / "Cargo.toml").write_text(
        '[package]\nname = "bravebot-demo"\n', encoding="utf-8"
    )
    (root / "crates" / "demo" / "src" / "lib.rs").write_text(CLEAN_SOURCE, encoding="utf-8")
    # A tracked tree, because a body may quote only what the tree publishes and the drafter asks
    # git which files those are.
    git(root, "init", "-q")
    git(root, "add", "-A")
    # And a commit, because what a clause id named is read from history.
    git(root, "commit", "-q", "-m", "the fixture before the case breaks it")


def git(root, *arguments):
    """One git command in the fixture, printing only what it prints on stdout.

    Identity and signing are given on the command rather than taken from the machine, so a case
    says the same thing wherever it runs and a throwaway fixture never asks anybody for a key."""
    return subprocess.run(
        [
            "git",
            "-C",
            str(root),
            "-c",
            "user.name=check-spec selftest",
            "-c",
            "user.email=selftest@example.invalid",
            "-c",
            "commit.gpgsign=false",
            *arguments,
        ],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()


def run_checks():
    specs = load_specs()
    sources = check.load_sources()
    index = TestIndex()
    prefixes = {s.id for s in specs if s.id}
    declared, findings = check.declared_renumbers()
    findings.extend(check.check_source_identity())
    for one in specs:
        findings.extend(check.check_front_matter(one))
        findings.extend(check.check_clause_numbering(one))
        findings.extend(check.check_clause_history(one, declared))
        findings.extend(check.check_coverage(one, index))
        findings.extend(check.check_construction_paths(one))
        findings.extend(check.check_anchors(one))
        findings.extend(check.check_governs(one))
        findings.extend(check.check_guards(one, sources))
        findings.extend(check.check_isolation(one, prefixes))
        findings.extend(check.check_prose(one))
        findings.extend(check.check_documentation(one))
    findings.extend(check.check_reviewed_file())
    findings.extend(check.check_readme(specs))
    findings.extend(check.check_unverified_file(specs, index))
    findings.extend(check.check_renumbered_file(specs, declared))
    return findings


def edit_spec(root, old, new):
    path = root / "docs" / "specs" / "demo.md"
    text = path.read_text(encoding="utf-8")
    assert old in text, f"fixture does not contain {old!r}"
    path.write_text(text.replace(old, new, 1), encoding="utf-8")


def use_the_gate_elsewhere(root):
    """A file the allowlist has never heard of, which is the shape a new escape hatch takes."""
    (root / "crates" / "demo" / "src" / "extra.rs").write_text(
        "use crate::Gate;\n\nfn reach(gate: &Gate) {\n    gate.open();\n}\n", encoding="utf-8"
    )


def use_the_gate_again(root):
    path = root / "crates" / "demo" / "src" / "lib.rs"
    path.write_text(
        path.read_text(encoding="utf-8") + "\nfn reach(gate: &Gate) {\n    gate.open();\n}\n",
        encoding="utf-8",
    )


def use_the_gate_twice_on_one_line(root):
    """Two uses folded onto one line, with the pin raised to what counting lines would give.
    Only counting occurrences reports this, so the case fails if the unit ever goes back to
    being the line."""
    path = root / "crates" / "demo" / "src" / "lib.rs"
    path.write_text(
        path.read_text(encoding="utf-8")
        + "\nfn reach(a: &Gate, b: &Gate) {\n    a.open(); b.open();\n}\n",
        encoding="utf-8",
    )
    edit_spec(root, "crates/demo/src/lib.rs: 1", "crates/demo/src/lib.rs: 2")


def open_the_gate_by_another_spelling(spelling):
    """One use written in a form the count does not read, with the pin raised to what a count that
    did read it would give. The count is then right about every spelling it knows, so the one thing
    that can report the use is a check of the spelling itself."""

    def write(root):
        path = root / "crates" / "demo" / "src" / "lib.rs"
        path.write_text(
            path.read_text(encoding="utf-8") + f"\n{spelling}\n", encoding="utf-8"
        )

    return write


def build_the_gate(root):
    """The one form an associated function can be written in, which is what has to be counted."""
    path = root / "crates" / "demo" / "src" / "lib.rs"
    path.write_text(
        path.read_text(encoding="utf-8") + '\nfn build() -> Gate {\n    Gate::new("a gate")\n}\n',
        encoding="utf-8",
    )


def build_a_sibling_of_the_gate(root):
    """A constructor whose name begins with the guarded one's.

    `Gate::new_named` is a different symbol, and counting the guarded name wherever it appears as
    a prefix of another reports a use of `Gate::new`, which is the one call nobody made."""
    path = root / "crates" / "demo" / "src" / "lib.rs"
    path.write_text(
        path.read_text(encoding="utf-8")
        + "\nimpl Gate {\n    fn new_named(_name: u8) -> Self {\n        Gate\n    }\n}\n"
        + "\nfn build() -> Gate {\n    Gate::new_named(1)\n}\n",
        encoding="utf-8",
    )


def name_a_free_function_the_same(root):
    """A module-level function of the guarded name, below the block that defines it.

    The definition belongs to `Gate` only while the `impl Gate` block is open, and this one is
    outside it. Taking the last `impl` the file mentioned as the enclosing block instead puts
    every later `fn new` into the count, which the next unrelated function of that name pays
    for."""
    path = root / "crates" / "demo" / "src" / "lib.rs"
    path.write_text(
        path.read_text(encoding="utf-8") + "\nfn new(width: u8) -> u8 {\n    width\n}\n",
        encoding="utf-8",
    )


def renew_in_a_test_module(root):
    """Another type's method of the same name, in a module indented inside the guarded type's own
    file.

    The nearest `impl` above `fn new(&self)` here is `impl Latch`, four spaces in. Reading the
    outermost one instead finds a receiver on what it takes to be `Gate::new`, and every `.new(`
    in the tree joins the count."""
    path = root / "crates" / "demo" / "src" / "lib.rs"
    path.write_text(
        path.read_text(encoding="utf-8")
        + "\n#[cfg(test)]\nmod inner {\n    struct Latch;\n\n"
        + "    impl Latch {\n        fn new(&self) {}\n    }\n\n"
        + "    fn renew(latch: &Latch) {\n        latch.new();\n    }\n}\n",
        encoding="utf-8",
    )


def build_something_else(root):
    """Another type's constructor, in the file that defines the guarded one.

    `Gate::new` is an associated function, so counting `fn new` wherever the file names `Gate` puts
    every constructor this crate has in the count, and the pin then fails on the next type it
    gains rather than on a new way in."""
    path = root / "crates" / "demo" / "src" / "lib.rs"
    path.write_text(
        path.read_text(encoding="utf-8")
        + "\nstruct Latch;\n\nimpl Latch {\n    fn new() -> Self {\n        Latch\n    }\n}\n",
        encoding="utf-8",
    )


def renew_something_else(root):
    """Another type's method of the same name, called on a receiver.

    An associated function has no receiver to be called on, so `latch.new()` cannot be a use of
    `Gate::new` no matter which file it is in."""
    path = root / "crates" / "demo" / "src" / "lib.rs"
    path.write_text(
        path.read_text(encoding="utf-8")
        + "\nstruct Latch;\n\nimpl Latch {\n    fn new(&self) {}\n}\n"
        + "\nfn renew(latch: &Latch) {\n    latch.new();\n}\n",
        encoding="utf-8",
    )


def define_the_gate_inside_a_module(root):
    """The guarded definition indented inside a module, beside another type's method of the same
    name on a receiver.

    The definition is the same definition wherever the block it sits in begins. Recognising a block
    only at the margin misses it, and the guard then reads as a method: `latch.new()` joins the
    count, and so does every other `.new(` in the tree."""
    (root / "crates" / "demo" / "src" / "lib.rs").write_text(NESTED_SOURCE, encoding="utf-8")
    renew_something_else(root)


def rename_the_gate_past_its_guard(root):
    """The guarded method renamed, beside another type's method of the name it used to have.

    Nothing called `Gate` has an `open` any more; `Latch` is what spells that name now. Counting
    the bare name on any receiver takes the latch's definition and its one call as the gate's, so
    the guard reads as present, and the pin here is the count that answer produces. The check then
    passes over a guard on a symbol no type defines, which is the one answer it must never give.
    """
    path = root / "crates" / "demo" / "src" / "lib.rs"
    renamed = path.read_text(encoding="utf-8").replace(
        "pub fn open(&self) {}", "pub fn opened(&self) {}"
    )
    path.write_text(
        renamed
        + "\nstruct Latch;\n\nimpl Latch {\n    fn open(&self) {}\n}\n"
        + "\nfn reach(latch: &Latch) {\n    latch.open();\n}\n",
        encoding="utf-8",
    )
    edit_spec(root, "crates/demo/src/lib.rs: 1", "crates/demo/src/lib.rs: 2")


def guard_a_function_in_its_module_file(root):
    """A module-qualified guard, which names no type for an `impl` to carry.

    `home::write_file` is the shape, and what answers for it is a free function at the margin of
    the file the module is. Requiring the qualifier to own the definition has to leave this
    resolving, including where nothing in the file spells the module's own name."""
    (root / "crates" / "demo" / "src" / "latch.rs").write_text(
        "pub fn shut() {}\n", encoding="utf-8"
    )
    edit_spec(
        root,
        "guards:\n",
        "guards:\n  - symbol: latch::shut\n    sites:\n      - crates/demo/src/latch.rs: 1\n",
    )


def guard_a_function_in_a_mod_block(root):
    """The same free function, in a `mod` block rather than a file of its own, which is the other
    place a module-qualified guard's definition sits."""
    path = root / "crates" / "demo" / "src" / "lib.rs"
    path.write_text(
        path.read_text(encoding="utf-8") + "\npub mod latch {\n    pub fn shut() {}\n}\n",
        encoding="utf-8",
    )
    edit_spec(
        root,
        "guards:\n",
        "guards:\n  - symbol: latch::shut\n    sites:\n      - crates/demo/src/lib.rs: 1\n",
    )


def mention_the_gate_in_comments(root):
    """Prose about a gate is not a use of it, in all four shapes the tree contains: a comment at
    the margin, a comment after code, a block comment across lines, and a `//` inside a string
    that is not a comment at all. None of them may move the count."""
    path = root / "crates" / "demo" / "src" / "lib.rs"
    path.write_text(
        path.read_text(encoding="utf-8")
        + "\n// Gate::open is the only way in.\n"
        + "fn document() {\n"
        + '    let _url = "https://example.test/open"; // Gate::open again\n'
        + "    /* Gate::open, and gate.open(),\n"
        + "       described across two lines */\n"
        + "}\n",
        encoding="utf-8",
    )


def readme_lists(root, clauses):
    """The README table's count for the fixture spec, which several cases below change."""
    (root / "docs" / "specs" / "README.md").write_text(
        CLEAN_README.replace("| 2 |", f"| {clauses} |"), encoding="utf-8"
    )


A_THIRD_CLAUSE = "### DEMO-3: the gate records who opened it"
ITS_COVERAGE = "`verified-by: by-construction (the caller is on the entry)`"


def insert_a_clause_and_renumber(root):
    """A clause inserted in the middle, with every clause after it renumbered to close the gap.

    The shape a per-file counter cannot see: the ids still read 1..N, with no gap, no duplicate and
    no wrong prefix, so nothing about the file alone is amiss. What is amiss is that DEMO-2 is a
    different clause from the DEMO-2 an issue cited, and the link in that issue still resolves."""
    edit_spec(
        root,
        '<a id="DEMO-2"></a>\n### DEMO-2: nothing else can open it',
        f'<a id="DEMO-2"></a>\n{A_THIRD_CLAUSE.replace("DEMO-3", "DEMO-2")}\n\n{ITS_COVERAGE}\n\n'
        '<a id="DEMO-3"></a>\n### DEMO-3: nothing else can open it',
    )
    readme_lists(root, 3)


def insert_a_clause_under_the_next_id(root):
    """A clause inserted mid-spec under the next free id, so the file reads DEMO-1, DEMO-3,
    DEMO-2. Nothing moved and no id is missing."""
    edit_spec(
        root,
        '<a id="DEMO-2"></a>\n',
        f'<a id="DEMO-3"></a>\n{A_THIRD_CLAUSE}\n\n{ITS_COVERAGE}\n\n<a id="DEMO-2"></a>\n',
    )
    readme_lists(root, 3)


def append_a_clause(root):
    """A clause at the end under the next free id. Nothing moved, so nothing is wrong, and a
    check firing on any new id would stop anybody writing one."""
    path = root / "docs" / "specs" / "demo.md"
    path.write_text(
        f'{path.read_text(encoding="utf-8")}\n<a id="DEMO-3"></a>\n{A_THIRD_CLAUSE}\n\n'
        f"{ITS_COVERAGE}\n",
        encoding="utf-8",
    )
    readme_lists(root, 3)


def append_a_reworded_heading(root):
    """A new clause whose heading is a rewording of one already in the file.

    Nothing moved: the old heading is still under its own id, and the new id is new. A comparison
    that asked only whether a heading is in the file twice over would report this."""
    path = root / "docs" / "specs" / "demo.md"
    path.write_text(
        f'{path.read_text(encoding="utf-8")}\n<a id="DEMO-3"></a>\n'
        "### DEMO-3: nothing else may open it\n\n"
        "`verified-by: by-construction (the field is private)`\n",
        encoding="utf-8",
    )
    readme_lists(root, 3)


def withdraw_in_place(root):
    """A clause withdrawn where it stands, keeping its old wording behind the word.

    Its heading changed and no id took the old one, which is the commonest changed heading in this
    tree's history: 73 commits reworded one, against 4 clauses that moved. Faulting a changed
    heading rather than a moved clause fails every one of them."""
    edit_spec(
        root,
        "### DEMO-2: nothing else can open it",
        "### DEMO-2: withdrawn, nothing else can open it",
    )
    edit_spec(root, "`verified-by: by-construction (the field is private)`", "Replaced by DEMO-1.")
    readme_lists(root, 1)


def add_a_spec_this_branch_wrote(root):
    """A spec file with no committed form at all, which is every spec on its first commit.

    Its headings are the other spec's word for word, so a comparison pooling the tree rather than
    reading each file against its own committed form would report every clause in it as one whose
    id was taken from something."""
    (root / "docs" / "specs" / "fresh.md").write_text(
        CLEAN_SPEC.replace("DEMO", "FRESH"), encoding="utf-8"
    )
    (root / "docs" / "specs" / "README.md").write_text(
        f"{CLEAN_README}| [fresh.md](fresh.md) | `FRESH` | 2 | another demonstration |\n",
        encoding="utf-8",
    )


def unpack_the_tree_outside_git(root):
    """A spec tree with no checkout around it, which is what a release tarball is and what a fresh
    `git init` with nothing committed amounts to. There is no record of what an id named, so this
    one check says nothing and every other still runs."""
    shutil.rmtree(root / ".git")


def declare_the_renumber(root):
    """The renumber a person meant: a spec withdrawn and rewritten wholesale.

    The line names the id the clause carries now and the heading it carries now, so it stays a fact
    about the tree, and it is a line in a diff rather than a variable somebody exported."""
    insert_a_clause_and_renumber(root)
    (root / check.RENUMBERED_FILE).write_text(
        "# demo.md was withdrawn and rewritten.\n"
        "docs/specs/demo.md:DEMO-3: nothing else can open it\n",
        encoding="utf-8",
    )


def renumber_again_past_the_declaration(root):
    """A second move of an id the declarations file already names.

    The entry pins the heading, so it answers for the renumber it was written for and no other. A
    declaration naming the id alone would exempt that id from then on, which is how one line comes
    to stand for every renumber anybody makes afterwards."""
    insert_a_clause_and_renumber(root)
    (root / check.RENUMBERED_FILE).write_text(
        f'docs/specs/demo.md:DEMO-3: {A_THIRD_CLAUSE.split(": ", 1)[1]}\n', encoding="utf-8"
    )


def commit_a_renumber_on_a_branch(root):
    """The renumber committed on a branch cut from origin/main, which is how it reaches CI."""
    git(root, "update-ref", "refs/remotes/origin/main", "HEAD")
    insert_a_clause_and_renumber(root)
    git(root, "commit", "-qam", "renumber")


def branch_and_main_move_on(root):
    """A renumber committed on a branch, then an empty commit on main, returning both heads."""
    before = git(root, "rev-parse", "HEAD")
    insert_a_clause_and_renumber(root)
    git(root, "commit", "-qam", "renumber")
    branch = git(root, "rev-parse", "HEAD")
    git(root, "checkout", "-q", "--detach", before)
    git(root, "commit", "-q", "--allow-empty", "-m", "main moves on")
    return branch, git(root, "rev-parse", "HEAD")


def merge_a_renumber_as_a_pull_request(root):
    """The checkout CI makes of a pull request: main merging the branch, main the first parent."""
    branch, _ = branch_and_main_move_on(root)
    git(root, "merge", "-q", "--no-ff", "-m", "merge the pull request", branch)


def merge_main_into_a_renumbered_branch(root):
    """Main merged into the branch locally, so the first parent is the branch and not main."""
    branch, main = branch_and_main_move_on(root)
    git(root, "update-ref", "refs/remotes/origin/main", main)
    git(root, "checkout", "-q", "--detach", branch)
    git(root, "merge", "-q", "--no-ff", "-m", "merge main", main)


def list_says(root, lines):
    (root / check.UNVERIFIED_FILE).write_text(check.render_unverified(lines), encoding="utf-8")


def cite_another_spec(root):
    """A citation is only recognisable as one when the prefix belongs to a real spec, so
    the fixture grows a second spec for this case."""
    (root / "docs" / "specs" / "other.md").write_text(
        CLEAN_SPEC.replace("DEMO", "OTHER"), encoding="utf-8"
    )
    edit_spec(root, "the gate opens only once", "the same rule `OTHER-1` states")


def bracket_names(*paths, create=()):
    """The `break_it` that makes DEMO-2's by-construction bracket name `paths`, with the files in
    `create` written under the fixture so that a bracket can name one that exists."""

    def break_it(root):
        for made in create:
            (root / made).parent.mkdir(parents=True, exist_ok=True)
            (root / made).write_text("", encoding="utf-8")
        edit_spec(
            root,
            "by-construction (the field is private)",
            f"by-construction (the field is private, and {' and '.join(paths)} pin it)",
        )

    return break_it


VERUS_RUNNER_FIXTURE = 'CRATES = {"crates/demo": "bravebot_demo"}\n'


def cite_a_proof(source, runner=VERUS_RUNNER_FIXTURE):
    """The `break_it` that makes DEMO-1 cite `the_gate_opens_once_for_every_input`, written into
    crates/demo/src/spec.rs as `source`, with contrib/check-verus.py saying which crates Verus
    verifies as `runner`, or absent where `runner` is None."""

    def break_it(root):
        (root / "crates" / "demo" / "src" / "spec.rs").write_text(source, encoding="utf-8")
        if runner is not None:
            (root / "contrib").mkdir(exist_ok=True)
            (root / "contrib" / "check-verus.py").write_text(runner, encoding="utf-8")
        edit_spec(
            root,
            "bravebot_demo::lib::the_gate_opens_only_once`",
            "bravebot_demo::spec::the_gate_opens_once_for_every_input`",
        )

    return break_it


A_PROOF = (
    "verus! {\n"
    "pub proof fn the_gate_opens_once_for_every_input(a: u8)\n"
    "    ensures a == a,\n"
    "{\n"
    "}\n"
    "}\n"
)


CASES_OF_PROOFS = [
    (
        "a verified-by naming a Verus proof in a crate Verus verifies",
        cite_a_proof(A_PROOF),
        None,
    ),
    (
        "a verified-by naming a generic Verus proof without pub",
        cite_a_proof(A_PROOF.replace("pub proof fn the_gate_opens_once_for_every_input(",
                                     "proof fn the_gate_opens_once_for_every_input<T>(")),
        None,
    ),
    (
        "a verified-by naming a Verus proof in a crate Verus does not verify",
        cite_a_proof(A_PROOF, runner='CRATES = {"crates/core": "bravebot_core"}\n'),
        "verified-by-missing",
    ),
    (
        "a verified-by naming a Verus proof where nothing runs Verus",
        cite_a_proof(A_PROOF, runner=None),
        "verified-by-missing",
    ),
    (
        "a verified-by naming a Verus spec fn, which proves nothing",
        cite_a_proof(A_PROOF.replace("pub proof fn", "pub spec fn")),
        "verified-by-missing",
    ),
    (
        "a verified-by naming a Verus proof in a comment",
        cite_a_proof("// pub proof fn the_gate_opens_once_for_every_input(a: u8)\n"),
        "verified-by-missing",
    ),
]


CASES = [
    ("a clean spec tree reports nothing", lambda root: None, None),
    (
        "a spec with no id",
        lambda root: edit_spec(root, "id: DEMO\n", ""),
        "front-matter-missing",
    ),
    (
        "a spec governing nothing",
        lambda root: edit_spec(root, "governs:\n  - crates/demo/src/lib.rs\n", ""),
        "front-matter-missing",
    ),
    (
        "a spec saying nothing about which pages describe it",
        lambda root: edit_spec(root, f"{DOCUMENTED_BY}\n", ""),
        "spec-undocumented",
    ),
    (
        "a spec naming a page that is not there",
        lambda root: edit_spec(root, DOCUMENTED_BY, "documented-by: docs/website/docs/gone.md"),
        "documented-by-missing",
    ),
    (
        "a spec naming the page from the site's own directory instead of the repository root",
        lambda root: edit_spec(root, DOCUMENTED_BY, "documented-by: demo.md"),
        "documented-by-missing",
    ),
    (
        "a spec saying none without saying why",
        lambda root: edit_spec(root, DOCUMENTED_BY, "documented-by: none"),
        "none-unexplained",
    ),
    (
        "a spec saying none with a reason is answered, not undocumented",
        lambda root: edit_spec(
            root, DOCUMENTED_BY, "documented-by: none (internal: nobody reads it)"
        ),
        None,
    ),
    (
        "a gap in a spec's ids",
        lambda root: edit_spec(root, "### DEMO-2:", "### DEMO-4:"),
        "clause-numbering",
    ),
    ("a clause inserted mid-spec under the next free id", insert_a_clause_under_the_next_id, None),
    (
        "the same clause id twice",
        lambda root: edit_spec(root, "### DEMO-2:", "### DEMO-1:"),
        "clause-duplicate",
    ),
    (
        "a clause id from another spec's series",
        lambda root: edit_spec(root, "### DEMO-1:", "### OTHER-1:"),
        "clause-prefix-mismatch",
    ),
    (
        # The one the counter above cannot see, and the reason this check reads history at all.
        # Exact, because a renumber is the only thing wrong with that file.
        "a clause inserted mid-spec with every clause after it renumbered",
        insert_a_clause_and_renumber,
        {"clause-renumbered"},
    ),
    ("a clause appended at the end", append_a_clause, None),
    ("a new clause whose heading rewords one already there", append_a_reworded_heading, None),
    (
        "a heading reworded under the id it belongs to",
        lambda root: edit_spec(
            root, "### DEMO-1: the gate opens only once", "### DEMO-1: the gate opens exactly once"
        ),
        None,
    ),
    ("a clause withdrawn where it stands", withdraw_in_place, None),
    ("a spec file this branch wrote, with no committed form", add_a_spec_this_branch_wrote, None),
    ("a spec tree with no checkout around it", unpack_the_tree_outside_git, None),
    ("a renumber a person declared", declare_the_renumber, None),
    (
        "an id moved again past the declaration that named it",
        renumber_again_past_the_declaration,
        {"clause-renumbered", "renumber-declaration-stale"},
    ),
    (
        "a declaration naming a clause the tree has not got",
        lambda root: (root / check.RENUMBERED_FILE).write_text(
            "docs/specs/demo.md:DEMO-9: a clause that was never there\n", encoding="utf-8"
        ),
        {"renumber-declaration-stale"},
    ),
    (
        "a declaration that is not a path, an id and a heading",
        lambda root: (root / check.RENUMBERED_FILE).write_text(
            "docs/specs/demo.md DEMO-3 nothing else can open it\n", encoding="utf-8"
        ),
        {"renumber-declaration-malformed"},
    ),
    (
        "a clause with no anchor to link to",
        lambda root: edit_spec(root, '<a id="DEMO-2"></a>\n', ""),
        "clause-anchor-missing",
    ),
    (
        "a clause with no verified-by at all",
        lambda root: edit_spec(
            root, "`verified-by: bravebot_demo::lib::the_gate_opens_only_once`\n", ""
        ),
        "clause-unverified",
    ),
    (
        "a clause verified by nothing",
        lambda root: edit_spec(
            root, "bravebot_demo::lib::the_gate_opens_only_once`", "none`"
        ),
        "clause-uncovered",
    ),
    (
        "by-construction without a reason",
        lambda root: edit_spec(root, "by-construction (the field is private)", "by-construction"),
        "by-construction-unexplained",
    ),
    (
        # A body may quote the token while the clause carries a real pin. The quote pins nothing,
        # so the clause is covered by the test it names and reports no finding.
        "a clause quoting the token in prose and carrying a pin",
        lambda root: edit_spec(
            root,
            "`verified-by: bravebot_demo::lib::the_gate_opens_only_once`\n",
            "`verified-by: bravebot_demo::lib::the_gate_opens_only_once`\n\n"
            "A clause nothing pins reads `verified-by: none` and is listed.\n",
        ),
        None,
    ),
    (
        # A table row is a position a pin may take. A reader of the row sees the pin, so a rule
        # that reads only a line of its own would leave this clause covered by nothing.
        "a clause pinned only in a table row",
        lambda root: edit_spec(
            root,
            "`verified-by: bravebot_demo::lib::the_gate_opens_only_once`\n",
            "| what | the test |\n|---|---|\n"
            "| the gate | `verified-by: bravebot_demo::lib::the_gate_opens_only_once` |\n",
        ),
        None,
    ),
    (
        "a verified-by naming a test that does not exist",
        lambda root: edit_spec(root, "the_gate_opens_only_once`", "the_gate_never_opens`"),
        "verified-by-missing",
    ),
    (
        "a verified-by naming a test in the wrong module",
        lambda root: edit_spec(root, "bravebot_demo::lib::", "bravebot_demo::gate::"),
        "verified-by-moved",
    ),
    (
        "a verified-by naming a crate outside the workspace",
        lambda root: edit_spec(root, "bravebot_demo::", "bravebot_ghost::"),
        "verified-by-unknown-crate",
    ),
    (
        "a governs path that was renamed away",
        lambda root: (root / "crates" / "demo" / "src" / "lib.rs").rename(
            root / "crates" / "demo" / "src" / "gate.rs"
        ),
        "governs-missing",
    ),
    (
        "a by-construction bracket naming a test file that does not exist",
        bracket_names("ui/scripts/missing.test.mjs"),
        {"by-construction-path-missing"},
    ),
    (
        "a by-construction bracket naming a test file that exists",
        bracket_names("ui/scripts/present.test.mjs", create=["ui/scripts/present.test.mjs"]),
        None,
    ),
    (
        "a by-construction bracket naming one file that exists and one that does not",
        bracket_names(
            "crates/demo/src/lib.rs", "crates/demo/src/gone.rs"
        ),
        {"by-construction-path-missing"},
    ),
    (
        "a by-construction bracket naming a path relative to a package rather than the root",
        bracket_names("scripts/local-client.ts"),
        None,
    ),
    (
        "a by-construction bracket naming a directory, a glob and an elided path",
        bracket_names("ui/scripts/", "ui/scripts/*.test.mjs", "ui/scripts/...", "ui/scripts/shown.test.*"),
        None,
    ),
    (
        "a by-construction bracket naming a path with a longer extension than a file that exists",
        bracket_names("ui/scripts/present.test.mjsx", create=["ui/scripts/present.test.mjs"]),
        {"by-construction-path-missing"},
    ),
    (
        "a guarded symbol that was renamed away",
        lambda root: edit_spec(root, "symbol: Gate::open", "symbol: Gate::unlock"),
        "guard-missing",
    ),
    (
        "a guarded symbol whose name is only the prefix of a function that exists",
        lambda root: edit_spec(root, "symbol: Gate::open", "symbol: Gate::opens"),
        "guard-missing",
    ),
    (
        "a guarded symbol renamed away while another type keeps the name",
        rename_the_gate_past_its_guard,
        "guard-missing",
    ),
    (
        "a guarded symbol used in a file its allowlist does not name",
        use_the_gate_elsewhere,
        "guard-site-unlisted",
    ),
    (
        "a guarded symbol used more times than its allowlist pins",
        use_the_gate_again,
        "guard-site-count",
    ),
    (
        "an allowlist left above the uses that are left",
        lambda root: edit_spec(root, "crates/demo/src/lib.rs: 1", "crates/demo/src/lib.rs: 2"),
        "guard-site-count",
    ),
    (
        "a guarded symbol used twice on one line",
        use_the_gate_twice_on_one_line,
        "guard-site-count",
    ),
    (
        "a guarded associated function used more times than its allowlist pins",
        build_the_gate,
        "guard-site-count",
    ),
    (
        "an every-spelling that is not yes",
        lambda root: edit_spec(root, "every-spelling: yes", "every-spelling: true"),
        "guard-every-spelling-malformed",
    ),
    (
        "a guarded method called through a generic path",
        open_the_gate_by_another_spelling("fn reach(g: &Gate) {\n    <Gate>::open(g);\n}"),
        "guard-site-count",
    ),
    (
        "a guarded method called through the qualifier's turbofish",
        open_the_gate_by_another_spelling("fn reach(g: &Gate) {\n    Gate::<u8>::open(g);\n}"),
        "guard-site-count",
    ),
    (
        "a guarded constructor called through the qualifier's turbofish",
        open_the_gate_by_another_spelling('fn build() -> Gate {\n    Gate::<u8>::new("a gate")\n}'),
        "guard-site-count",
    ),
    (
        "a guarded constructor called through a qualified generic path",
        open_the_gate_by_another_spelling('fn build() -> Gate {\n    <Gate<u8>>::new("a gate")\n}'),
        "guard-site-count",
    ),
    (
        "a guarded constructor called through a qualified path wrapped over lines",
        open_the_gate_by_another_spelling(
            'fn build() -> Gate {\n    <Gate<u8>>::\n        new("a gate")\n}'
        ),
        "guard-site-count",
    ),
    (
        "a guarded constructor called through a qualifier with nested generics",
        open_the_gate_by_another_spelling(
            'fn build() -> Gate {\n    Gate::<Vec<Option<u8>>>::new("a gate")\n}'
        ),
        "guard-site-count",
    ),
    (
        "a guarded constructor called through an alias",
        open_the_gate_by_another_spelling(
            'use Gate as G;\n\nfn build() -> Gate {\n    G::new("a gate")\n}'
        ),
        {"guard-spelling-unseen"},
    ),
    (
        "a guarded constructor called through a type alias",
        open_the_gate_by_another_spelling(
            'type G = Gate;\n\nfn build() -> Gate {\n    G::new("a gate")\n}'
        ),
        {"guard-spelling-unseen"},
    ),
    (
        "a guarded constructor called through a type alias with parameters",
        open_the_gate_by_another_spelling(
            'type G<T> = Gate;\n\nfn build() -> Gate {\n    G::<u8>::new("a gate")\n}'
        ),
        {"guard-spelling-unseen"},
    ),
    (
        "an associated type naming the guarded type in a trait impl",
        open_the_gate_by_another_spelling(
            "struct Reach;\n\nimpl Iterator for Reach {\n    type Item = Gate;\n\n"
            "    fn next(&mut self) -> Option<Gate> {\n        None\n    }\n}"
        ),
        None,
    ),
    (
        "a type alias of the guarded type inside a function of an impl",
        open_the_gate_by_another_spelling(
            "struct Reach;\n\nimpl Reach {\n    fn build(&self) -> Gate {\n        type G = Gate;\n"
            '        G::new("a gate")\n    }\n}'
        ),
        {"guard-spelling-unseen"},
    ),
    (
        "a type alias of the guarded type after an impl that holds an associated type",
        open_the_gate_by_another_spelling(
            "struct Reach;\n\nimpl Iterator for Reach {\n    type Item = Gate;\n\n"
            "    fn next(&mut self) -> Option<Gate> {\n        None\n    }\n}\n\n"
            'type G = Gate;\n\nfn build() -> Gate {\n    G::new("a gate")\n}'
        ),
        {"guard-spelling-unseen"},
    ),
    (
        "a type alias of the guarded type inside an async function of an impl",
        open_the_gate_by_another_spelling(
            "struct Reach;\n\nimpl Reach {\n    pub async fn build(&self) -> Gate {\n        type G = Gate;\n"
            '        G::new("a gate")\n    }\n}'
        ),
        {"guard-spelling-unseen"},
    ),
    (
        "a type alias of the guarded type inside a const unsafe extern function of an impl",
        open_the_gate_by_another_spelling(
            "struct Reach;\n\nimpl Reach {\n    pub const unsafe extern \"C\" fn build() -> Gate {\n"
            '        type G = Gate;\n        G::new("a gate")\n    }\n}'
        ),
        {"guard-spelling-unseen"},
    ),
    (
        "a trait-qualified path naming the guarded type",
        open_the_gate_by_another_spelling(
            "fn build() -> Gate {\n    <Gate as From<u8>>::from(1)\n}"
        ),
        None,
    ),
    (
        "a guarded constructor called through an alias inside a use group",
        open_the_gate_by_another_spelling(
            'use crate::{Gate as G, Other};\n\nfn build() -> Gate {\n    G::new("a gate")\n}'
        ),
        {"guard-spelling-unseen"},
    ),
    (
        "a guarded method called through a qualified generic path wrapped over lines",
        open_the_gate_by_another_spelling(
            "fn reach(g: &Gate) {\n    <Gate<u8>>::\n        open(g);\n}"
        ),
        {"guard-site-count"},
    ),
    (
        "another type's constructor through its own turbofish",
        open_the_gate_by_another_spelling(
            "fn build() -> Vec<Gate> {\n    Vec::<Gate>::new()\n}\n\n"
            "fn wrap() -> Option<Gate> {\n    Option::<Gate>::None\n}"
        ),
        None,
    ),
    (
        "a type that holds the guarded type, aliased",
        open_the_gate_by_another_spelling("type Gates = Vec<Gate>;"),
        None,
    ),
    (
        "another type's constructor with generics, in a file that names the guarded type",
        open_the_gate_by_another_spelling(
            "struct Latch<T>(T);\n\nimpl<T> Latch<T> {\n    fn new(inner: T) -> Self {\n        Latch(inner)\n    }\n}\n\n"
            "fn latch() -> Latch<Gate> {\n    Latch::<Gate>::new(Gate)\n}\n\n"
            "fn qualified() -> Latch<Gate> {\n    <Latch<Gate>>::new(Gate)\n}"
        ),
        None,
    ),
    (
        "a guarded method called through an alias",
        open_the_gate_by_another_spelling("use Gate as G;\n\nfn reach(g: &Gate) {\n    G::open(g);\n}"),
        "guard-spelling-unseen",
    ),
    (
        "a guarded method called inside a macro body",
        open_the_gate_by_another_spelling(
            "macro_rules! reach {\n    ($g:expr) => {\n        $g.open()\n    };\n}"
        ),
        "guard-spelling-unseen",
    ),
    (
        "a guarded method named as a function value through an alias",
        open_the_gate_by_another_spelling(
            "use Gate as G;\n\nfn reach(gates: &[Gate]) {\n    gates.iter().for_each(G::open);\n}"
        ),
        "guard-spelling-unseen",
    ),
    (
        "a guarded method called with a turbofish",
        open_the_gate_by_another_spelling("fn reach(g: &Gate) {\n    g.open::<u8>();\n}"),
        "guard-spelling-unseen",
    ),
    (
        "a macro body holding a brace in a string, then a later call",
        open_the_gate_by_another_spelling(
            'macro_rules! shout {\n    () => {\n        println!("{")\n    };\n}\n\n'
            "fn reach(g: &Gate) {\n    g.open();\n}"
        ),
        {"guard-site-count"},
    ),
    (
        "a guarded method called through the qualified name",
        open_the_gate_by_another_spelling("fn reach(g: &Gate) {\n    Gate::open(g);\n}"),
        "guard-site-count",
    ),
    ("another type's constructor of the same name", build_something_else, None),
    ("another type's method of the same name, on a receiver", renew_something_else, None),
    ("a constructor whose name extends the guarded one's", build_a_sibling_of_the_gate, None),
    ("a free function of the same name below the block", name_a_free_function_the_same, None),
    ("another type's method of the same name, in an inner module", renew_in_a_test_module, None),
    ("a guarded definition inside a module", define_the_gate_inside_a_module, None),
    ("a guarded symbol named only in comments", mention_the_gate_in_comments, None),
    (
        "a guarded free function in the file its module is",
        guard_a_function_in_its_module_file,
        None,
    ),
    ("a guarded free function in a mod block", guard_a_function_in_a_mod_block, None),
    (
        # The exact set, because a missing count once reported the file as unlisted too, which
        # sends the author to add a path that is already there.
        "an allowlisted site that is not a path and a count",
        lambda root: edit_spec(root, "crates/demo/src/lib.rs: 1", "crates/demo/src/lib.rs"),
        {"guard-sites-malformed"},
    ),
    (
        "an allowlisted site pinned at no uses at all",
        lambda root: edit_spec(root, "crates/demo/src/lib.rs: 1", "crates/demo/src/lib.rs: 0"),
        "guard-sites-malformed",
    ),
    (
        "the same path pinned twice",
        lambda root: edit_spec(
            root,
            "      - crates/demo/src/lib.rs: 1\n",
            "      - crates/demo/src/lib.rs: 1\n      - crates/demo/src/lib.rs: 1\n",
        ),
        "guard-sites-malformed",
    ),
    (
        "a sites list indented out of the guards entry it belongs to",
        lambda root: edit_spec(root, "    sites:\n", "  sites:\n"),
        "front-matter-unknown-key",
    ),
    (
        # Read by the security-audit skill rather than here. Removing it from the known keys would
        # fault the spec that carries it, so the key is held by this case rather than by memory.
        "a front matter key another skill reads",
        lambda root: edit_spec(
            root, "guards:\n", "reads_a_step_without_keying:\n  - crates/demo/src/lib.rs::plain\nguards:\n"
        ),
        None,
    ),
    (
        "the register's front matter key, which the security-audit skill reads",
        lambda root: edit_spec(root, "guards:\n", "kept_in:\n  - Confirmer::ask: nothing\nguards:\n"),
        None,
    ),
    (
        "the key steps' front matter key, which the security-audit skill reads",
        lambda root: edit_spec(
            root,
            "guards:\n",
            "key_step_allowed:\n  - crates/demo/src/lib.rs::key trim: the reason\nguards:\n",
        ),
        None,
    ),
    (
        "one guarded symbol pinning its sites while another does not",
        lambda root: edit_spec(root, "guards:\n", "guards:\n  - symbol: opens_twice\n"),
        "guard-sites-partial",
    ),
    (
        "a spec citing another spec's clause ids",
        lambda root: cite_another_spec(root),
        "cross-spec-citation",
    ),
    (
        "an em-dash",
        lambda root: edit_spec(root, "the gate opens only once", "the gate opens — once"),
        "em-dash",
    ),
    (
        "a spec missing from the README table",
        lambda root: (root / "docs" / "specs" / "README.md").write_text(
            "# Specs\n", encoding="utf-8"
        ),
        "readme-unlisted",
    ),
    (
        "a README row with the wrong clause count",
        lambda root: (root / "docs" / "specs" / "README.md").write_text(
            CLEAN_README.replace("| 2 |", "| 5 |"), encoding="utf-8"
        ),
        "readme-wrong-count",
    ),
    (
        "a README row with the wrong id",
        lambda root: (root / "docs" / "specs" / "README.md").write_text(
            CLEAN_README.replace("`DEMO`", "`OTHER`"), encoding="utf-8"
        ),
        "readme-wrong-id",
    ),
    (
        "a README row for a spec that is not there",
        lambda root: (root / "docs" / "specs" / "README.md").write_text(
            CLEAN_README + "| [gone.md](gone.md) | `GONE` | 1 | nothing |\n", encoding="utf-8"
        ),
        "readme-phantom",
    ),
    (
        "a clause nothing pins that the committed list does not name",
        lambda root: edit_spec(root, "bravebot_demo::lib::the_gate_opens_only_once`", "none`"),
        "unverified-list-stale",
    ),
    (
        # The direction a hand-kept file drifts in on its own: the clause was given a test and
        # nobody went back to the list.
        "a committed list naming a clause a test pins",
        lambda root: list_says(root, ["docs/specs/demo.md:DEMO-1: the gate opens only once"]),
        "unverified-list-stale",
    ),
]


def withdraw_the_second_clause(root):
    """A withdrawn clause carries no `verified-by` line, which a generator reading the front
    matter for itself would report as a clause verified by nothing."""
    edit_spec(
        root, "### DEMO-2: nothing else can open it", "### DEMO-2: withdrawn, replaced by DEMO-1"
    )
    edit_spec(root, "`verified-by: by-construction (the field is private)`\n", "")


# The contrast the committed comparison exists for, held as a case of its own so that folding it
# back into the counter fails here rather than going quiet. Both halves: the counter cannot see a
# renumber, and it is still the only thing that sees a gap.
COUNTER_ALONE = [
    ("the counter alone passes a renumber", insert_a_clause_and_renumber, []),
    (
        "the counter alone still catches a gap",
        lambda root: edit_spec(root, "### DEMO-2:", "### DEMO-4:"),
        ["clause-numbering"],
    ),
]


def numbering_alone():
    """What the per-file numbering check reports with nothing else running."""
    return sorted({f["kind"] for one in load_specs() for f in check.check_clause_numbering(one)})


# A renumber that is already committed, which is the only form CI sees. Each case names the
# GITHUB_EVENT_NAME it runs under, because that decides whether a merge's first parent is main.
COMMITTED = [
    ("a renumber committed on a branch", commit_a_renumber_on_a_branch, None),
    ("a renumber in a pull request's merge", merge_a_renumber_as_a_pull_request, "pull_request"),
    ("a renumber on a branch that merged main", merge_main_into_a_renumbered_branch, None),
]


def under_event(event):
    """What `run_checks` reports with GITHUB_EVENT_NAME set to `event`, or unset for `None`."""
    saved = os.environ.pop("GITHUB_EVENT_NAME", None)
    if event is not None:
        os.environ["GITHUB_EVENT_NAME"] = event
    try:
        return sorted({f["kind"] for f in run_checks()})
    finally:
        os.environ.pop("GITHUB_EVENT_NAME", None)
        if saved is not None:
            os.environ["GITHUB_EVENT_NAME"] = saved


UNVERIFIED_CASES = [
    ("a clean spec tree lists no clause", None, []),
    (
        "a clause verified by nothing is listed with its heading",
        lambda root: edit_spec(root, "bravebot_demo::lib::the_gate_opens_only_once`", "none`"),
        ["docs/specs/demo.md:DEMO-1: the gate opens only once"],
    ),
    ("a withdrawn clause is not listed", withdraw_the_second_clause, []),
    (
        # The list is the coverage check's own set, so a mention of the token in prose must not
        # put a clause there while a test pins it.
        "a prose mention does not list a clause a test pins",
        lambda root: edit_spec(
            root,
            "`verified-by: bravebot_demo::lib::the_gate_opens_only_once`\n",
            "`verified-by: bravebot_demo::lib::the_gate_opens_only_once`\n\n"
            "A clause nothing pins reads `verified-by: none` and is listed.\n",
        ),
        [],
    ),
]

VIOLATION = {
    "spec": "docs/specs/demo.md",
    "clause": "DEMO-1",
    "severity": "error",
    "kind": "violation",
    "summary": "the gate opens twice",
    "evidence": ["crates/demo/src/lib.rs:4 nothing records that it was opened"],
    "failure": "call open twice and the second call is accepted",
    "fix": "refuse the second call",
    "screen": "open the gate, then open it again, and look at what is drawn",
    "source": "review",
}
UNCOVERED = {
    "spec": "docs/specs/demo.md",
    "clause": "DEMO-1",
    "severity": "warning",
    "kind": "clause-uncovered",
    "summary": "`DEMO-1` is `verified-by: none`, so nothing pins it",
    "evidence": "docs/specs/demo.md:9",
    "source": "mechanical",
}
# A clause whose behaviour no code attempts. Nothing is broken by it, so it is not a bug.
NEVER_BUILT = dict(VIOLATION, absent=True, clause="DEMO-2")
# A run that did not finish, and a review that could not tell. Neither names anything to go and fix.
UNFINISHED = dict(VIOLATION, kind="review-incomplete", clause="DEMO-2")
UNDECIDED = dict(VIOLATION, kind="unclear", severity="warning", clause="DEMO-2")
# A mechanical error fails `make check-spec`, so it is red on the branch that caused it.
RED_IN_CI = dict(UNCOVERED, kind="clause-numbering", severity="error", clause="DEMO-2")

# What a clause kept from the record is, in the report: drafted by the run that decided it.
CARRIED_VIOLATION = dict(VIOLATION, clause="DEMO-2", carried=True, recorded="0123456789ab")
CARRIED_GAP = dict(UNCOVERED, kind="untested", clause="DEMO-1", carried=True, recorded="0123456789ab")

THE_TOKEN = "github.com:\n  oauth_token: gho_SELFTEST\n"
A_SCREEN = "the gate is open\nand a ``` fence, which must not close the block\n"

# What a cut takes off a summary, which is where a reviewer puts the cost of the defect.
THE_COST = "so every caller past the first gets in"


def summary_of(length):
    """A summary of exactly `length` characters, ending on the cost a cut would take off.

    Whether a title survives is a question about lengths either side of a boundary, so the fixture
    states the length and the prose is filler. What is not filler is the end: a summary that lost
    it reads as complete, which is why a cut here went unnoticed until two issues were filed.
    """
    filler = "the gate opens twice, " + "and again, " * 30
    return filler[: length - len(THE_COST)] + THE_COST


def manifest_checks():
    """What every step of the pipeline reads: the manifest, or a message and None."""
    with tempfile.TemporaryDirectory() as tmp:
        (Path(tmp) / "manifest.json").write_text('{"strict": true}', encoding="utf-8")
        found = draft.collect.read_manifest(tmp)
        empty = Path(tmp) / "empty"
        empty.mkdir()
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            missing = draft.collect.read_manifest(empty)
    return [
        ("a manifest in the work directory is read", found == {"strict": True}),
        ("a work directory without one reads as none and says where it looked",
         missing is None and err.getvalue() == f"no manifest at {empty / 'manifest.json'}\n"),
    ]


def draft_checks():
    """What one body says, against a finding whose every field is known.

    A body nobody can act on is the state this replaces rather than an improvement on it, so each
    claim here is one thing the reader of an issue needs and would have to go and find out without.
    """
    draft._LOADED.clear()  # The fixture is a different spec tree from the last case's.
    out = Path("issues")
    findings = [VIOLATION, UNCOVERED, UNFINISHED, UNDECIDED, RED_IN_CI]
    drafts = draft.draft(draft.draftable(findings, errors_only=False), out)
    by_kind = {entry["kind"]: entry for entry in drafts}
    body = Path(by_kind["violation"]["body_file"]).read_text(encoding="utf-8")

    checks = [
        (
            "only the findings a green CI run leaves unsaid are drafted",
            sorted(by_kind) == ["clause-uncovered", "violation"],
        ),
        (
            "a finding the record carried is not drafted again, whatever its severity",
            draft.draftable([VIOLATION, CARRIED_VIOLATION, CARRIED_GAP], errors_only=False) == [VIOLATION],
        ),
        (
            "two findings on one clause get a body each",
            by_kind["violation"]["body_file"] != by_kind["clause-uncovered"]["body_file"],
        ),
        ("the title leads with the clause", by_kind["violation"]["title"].startswith("DEMO-1: ")),
        (
            "a violation is a mismatch, and a bug in what ships today",
            by_kind["violation"]["labels"] == ["spec-mismatch", "bug"],
        ),
        (
            "a clause whose behaviour was never built is missing rather than broken",
            draft.labels_for(NEVER_BUILT) == ["spec-mismatch", "enhancement"],
        ),
        (
            "a clause nothing pins is labelled coverage and nothing else",
            by_kind["clause-uncovered"]["labels"] == ["spec-coverage"],
        ),
        (
            "the body quotes the clause that was broken",
            "> ### DEMO-1: the gate opens only once" in body,
        ),
        ("the body says where the clause is", "`docs/specs/demo.md#DEMO-1`" in body),
        # Every field the review produced, since the fixer starts from these and nothing else.
        ("the body keeps the failure", VIOLATION["failure"] in body),
        ("the body keeps the evidence", "`crates/demo/src/lib.rs:4`" in body),
        ("the body keeps the fix", VIOLATION["fix"] in body),
        ("the body names what the spec governs", "`crates/demo/src/lib.rs`" in body),
        (
            "the body says a check drafted it rather than a person",
            "rather than written by a person" in body,
        ),
        # Shown, not described: with no screen yet, the code at the evidence line is the artifact.
        ("the body shows the code at the evidence line", "pub fn open(&self) {}" in body),
        (
            "a screen is asked for where the reviewer said one could be seen",
            by_kind["violation"]["screen_wanted"] == VIOLATION["screen"]
            and not by_kind["violation"]["has_screen"],
        ),
        (
            "a clause nothing pins asks for no screen",
            not by_kind["clause-uncovered"]["screen_wanted"],
        ),
    ]

    Path(by_kind["violation"]["screen_file"]).write_text(A_SCREEN, encoding="utf-8")
    drafts = draft.draft(draft.draftable(findings, errors_only=False), out)
    by_kind = {entry["kind"]: entry for entry in drafts}
    shown = Path(by_kind["violation"]["body_file"]).read_text(encoding="utf-8")
    checks += [
        ("a captured screen is read back into the body", "the gate is open" in shown),
        (
            "the screen replaces the code it was captured instead of",
            "pub fn open(&self) {}" not in shown,
        ),
        # The screen is whatever the interface drew, backticks included.
        ("a fence inside a screen does not close the block early", "````text" in shown),
        ("the draft stops asking for a screen it has", by_kind["violation"]["has_screen"]),
    ]

    errors = draft.draft(draft.draftable(findings, errors_only=True), out)
    checks.append(
        ("--errors leaves the warnings out", [e["kind"] for e in errors] == ["violation"])
    )

    # Either side of GitHub's cap, counting the `DEMO-N: ` the title leads with.
    fits, over = draft.draft(
        [
            dict(VIOLATION, clause="DEMO-1", summary=summary_of(200)),
            dict(VIOLATION, clause="DEMO-2", summary=summary_of(300)),
        ],
        out,
    )
    checks += [
        (
            "a title longer than a tracker list shows is still filed whole",
            fits["title"] == f"DEMO-1: {summary_of(200)}" and not fits["title_too_long"],
        ),
        (
            "a title over GitHub's cap keeps the cost the end of it carries",
            over["title"] == f"DEMO-2: {summary_of(300)}" and over["title"].endswith(THE_COST),
        ),
        (
            "a title over the cap is marked for a person to shorten",
            over["title_too_long"]
            and "needs a shorter title" in draft.report([over], out)
            and "needs a shorter title" not in draft.report([fits], out),
        ),
    ]
    return checks


def site_checks():
    """Which place a body will open and show, against one a lane could have been steered to write.

    A place arrives as prose from a model reading a tree somebody else wrote, and whatever the
    drafter opens is inlined into a body that gets filed on a tracker. So the only file a body may
    quote is one the tree already publishes: a path out of the checkout reaches the machine the run
    happened on, and one the checkout ignores reaches the credentials it keeps there.
    """
    outside = Path(tempfile.mkdtemp(prefix="check-spec-selftest-outside-")) / "hosts.yml"
    outside.write_text(THE_TOKEN, encoding="utf-8")
    climbing = os.path.relpath(outside.resolve(), Path.cwd())
    ignored = Path.cwd() / "secrets.env"
    ignored.write_text(THE_TOKEN, encoding="utf-8")
    linked = Path.cwd() / "crates" / "demo" / "src" / "linked.rs"
    linked.symlink_to(outside)
    # Tracked, so what rejects it is where it points rather than that nothing published it.
    subprocess.run(["git", "add", "crates/demo/src/linked.rs"], check=True)
    draft._TRACKED.clear()
    gate = (Path("crates/demo/src/lib.rs"), 4)
    try:
        return [
            (
                "a place the tree publishes is the code a body shows",
                draft.first_site(["crates/demo/src/lib.rs:4 the gate"]) == gate,
            ),
            (
                "an absolute place outside the checkout is not opened",
                draft.first_site([f"{outside}:2 the token"]) == (None, None),
            ),
            (
                "a place that climbs out of the checkout is not opened",
                draft.first_site([f"{climbing}:2 the token"]) == (None, None),
            ),
            (
                "a file the checkout keeps but does not track is not opened",
                draft.first_site(["secrets.env:2 the token"]) == (None, None),
            ),
            (
                "a tracked name that is a symlink out of the tree is not opened",
                draft.first_site(["crates/demo/src/linked.rs:2 the token"]) == (None, None),
            ),
            (
                "a place a body may not quote is skipped rather than ending the search",
                draft.first_site([f"{outside}:2 the token", "crates/demo/src/lib.rs:4 the gate"])
                == gate,
            ),
            (
                "a place that names a range or a list of lines is opened at its first line",
                draft.first_site(["crates/demo/src/lib.rs:4-9 the gate"]) == gate
                and draft.first_site(["crates/demo/src/lib.rs:4,12-15 the gate"]) == gate,
            ),
        ]
    finally:
        shutil.rmtree(outside.parent, ignore_errors=True)


def bullet_checks():
    """How an evidence item is written into a body: the place in a code span, then what is there.

    A lane writes a place as one line, a range or several, and a body that closes the span after the
    first number prints the rest as if it were what is there.
    """
    return [
        (
            "a place with one line is a code span and what is there follows it",
            draft.as_bullet("crates/demo/src/lib.rs:4 the gate")
            == "- `crates/demo/src/lib.rs:4` the gate",
        ),
        (
            "a range of lines stays inside the code span",
            draft.as_bullet("crates/demo/src/lib.rs:4-9 the gate")
            == "- `crates/demo/src/lib.rs:4-9` the gate",
        ),
        (
            "a list of lines and ranges stays inside the code span",
            draft.as_bullet("crates/demo/src/lib.rs:4,12-15 the gate")
            == "- `crates/demo/src/lib.rs:4,12-15` the gate",
        ),
        (
            "a number that opens what is there is not taken for a line",
            draft.as_bullet("crates/demo/src/lib.rs:4 12 callers")
            == "- `crates/demo/src/lib.rs:4` 12 callers",
        ),
        (
            "an item that names no place is kept as written",
            draft.as_bullet("the clause says so") == "- the clause says so",
        ),
    ]


def nest_a_spec(root):
    """A spec in a subdirectory of `docs/specs`, which is where most of this tree's specs live
    and the only place a selector can carry a directory at all."""
    nested = root / "docs" / "specs" / "tools"
    nested.mkdir(parents=True)
    (nested / "demo-tool.md").write_text(
        CLEAN_SPEC.replace("DEMO-", "TOOLDEMO-").replace("id: DEMO\n", "id: TOOLDEMO\n"),
        encoding="utf-8",
    )


def selection_checks():
    """Which selectors name a spec.

    A scoped run that resolves nothing reports one mechanical error and writes no reviewer
    prompt, so every form the tree itself prints has to be among them: `grep -rl` prints a path,
    a link in a document carries one, and a person reading either types what they read.
    """
    specs = load_specs()
    nested = "docs/specs/tools/demo-tool.md"

    def picked(*selectors):
        chosen, unknown = check.select(specs, list(selectors), None)
        return [one.rel for one in chosen], unknown

    return [
        ("a path under docs/specs names its spec", picked("tools/demo-tool") == ([nested], [])),
        ("that path takes its suffix or leaves it", picked("tools/demo-tool.md") == ([nested], [])),
        (
            "a path from the repository root names its spec",
            picked("docs/specs/tools/demo-tool.md") == ([nested], []),
        ),
        (
            "that path takes its suffix or leaves it too",
            picked("docs/specs/tools/demo-tool") == ([nested], []),
        ),
        ("a file name carrying .md names its spec", picked("demo-tool.md") == ([nested], [])),
        ("a bare stem names its spec", picked("demo-tool") == ([nested], [])),
        ("an id names its spec, in any case", picked("TOOLdemo") == ([nested], [])),
        (
            "a path naming no spec is reported rather than passed over",
            picked("tools/absent") == ([], ["tools/absent"]),
        ),
        (
            "a directory typed in part names no spec",
            picked("ols/demo-tool") == ([], ["ols/demo-tool"]),
        ),
        (
            "an unknown name beside a known one leaves the known one chosen",
            picked("tools/demo-tool", "tools/absent") == ([nested], ["tools/absent"]),
        ),
    ]


# What a repeat run reviews. The fixture gets a second spec over files of its own, so that a change
# to one governed file can be told apart from a change to the other's, and the scripts under test
# copied in, so that they run as they do in a checkout: from a file whose third parent is the root.

SKILL = Path(__file__).resolve().parent
OTHER_SPEC = f"""\
---
id: OTHER
title: Another demonstration
status: normative
governs:
  - crates/demo/src/other/*.rs
{DOCUMENTED_BY}
---

## Clauses

<a id="OTHER-1"></a>
### OTHER-1: a second spec reads files of its own

`verified-by: bravebot_demo::other_test::a_second_spec_reads_only_its_own_files`
"""
THE_TEST = "#[test]\nfn a_second_spec_reads_only_its_own_files() {}\n"
ALL_THREE = ["DEMO-1", "DEMO-2", "OTHER-1"]
THE_VIOLATION = "the gate stays open"
THE_GAP = "no test pins that the second spec reads only its own files"


def build_incremental(root):
    """The case's `break_it`: the fixture, then a second spec listed in the README, and the scripts."""
    (root / "docs" / "specs" / "other.md").write_text(OTHER_SPEC, encoding="utf-8")
    (root / "docs" / "specs" / "README.md").write_text(
        CLEAN_README + "| [other.md](other.md) | `OTHER` | 1 | another demonstration |\n", encoding="utf-8"
    )
    other = root / "crates" / "demo" / "src" / "other"
    (other / "deep").mkdir(parents=True)
    (other / "a.rs").write_text("pub fn a() {}\n" * 20, encoding="utf-8")
    (other / "deep" / "c.rs").write_text("pub fn c() {}\n", encoding="utf-8")
    (root / "crates" / "demo" / "tests").mkdir()
    (root / "crates" / "demo" / "tests" / "other_test.rs").write_text(THE_TEST, encoding="utf-8")
    for source in sorted(SKILL.glob("*.py")):
        if source.name != "selftest.py":
            copy_into(root, source, f"agents/skills/check-spec/{source.name}")
    copy_into(root, SKILL.parents[1] / "work_dir.py", "agents/work_dir.py")
    copy_into(root, SKILL.parents[1] / "areas.py", "agents/areas.py")
    copy_into(
        root,
        SKILL.parent / "peer-advisories" / "peer-advisories.py",
        "agents/skills/peer-advisories/peer-advisories.py",
    )
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", "a second spec, and the scripts that read it")
    # What a person's checkout of main has, which is the one tree a verdict may be recorded for.
    git(root, "update-ref", "refs/remotes/upstream/main", "HEAD")


def copy_into(root, source, target):
    (root / target).parent.mkdir(parents=True, exist_ok=True)
    shutil.copy(source, root / target)


def recorded_at(commit=None, decided=None):
    """What a first run would have written: every clause of the fixture decided at `commit`, as
    conforming unless `decided` says otherwise."""
    commit = commit or git(Path.cwd(), "rev-parse", "HEAD")[:12]
    hashes = digests()
    record = {}
    for one in load_specs():
        for clause in one.clauses:
            verdict, severity, summary = (decided or {}).get(clause.id, ("conforms", "-", ""))
            record[clause.id] = {
                "verdict": verdict,
                "severity": severity,
                "commit": commit,
                "hash": hashes[clause.id],
                "date": "2026-10-20",
                "summary": summary,
            }
    return record


class Plan:
    """What `prepare_review` made of the fixture, with the prompts read before their directory went."""

    def __init__(self, entries, reasons, texts):
        self.entries = entries
        self.reasons = reasons
        self.texts = texts

    @property
    def prompts(self):
        return [p for e in self.entries for p in e["reviewer_prompts"]]

    def reviewing(self, mode):
        return sorted(c for p in self.prompts if p["mode"] == mode for c in p["clauses"])

    @property
    def kept(self):
        return sorted(k["clause"] for e in self.entries for k in e["kept"])


def plan_of(record, threshold=check.DIFF_BELOW):
    with tempfile.TemporaryDirectory(prefix="check-spec-selftest-work-") as work:
        entries, reasons = check.prepare_review(
            load_specs(),
            Path(work),
            check.Repo(Path.cwd()),
            record,
            check.load_sources(),
            TestIndex(),
            check.Limits(6, threshold),
        )
        texts = {}
        for entry in entries:
            for prompt in entry["reviewer_prompts"]:
                texts[prompt["prompt_file"]] = Path(prompt["prompt_file"]).read_text(encoding="utf-8")
                if prompt.get("diff_file"):
                    texts[prompt["diff_file"]] = Path(prompt["diff_file"]).read_text(encoding="utf-8")
    return Plan(entries, reasons, texts)


def digests():
    """Each clause's hash, as `prepare_review` takes it: with the guarded uses and the instructions."""
    sources, index = check.load_sources(), TestIndex()
    repo = check.Repo(Path.cwd())
    found = {}
    for one in load_specs():
        patterns = check.inputs(one, index)
        found.update(check.clause_hashes(one, one.clauses, sources, repo, patterns)[1])
    return found


def spec_file(name):
    return Path.cwd() / "docs" / "specs" / name


LABELS_SPEC = """\
---
id: LABEL
title: The rule every reviewer is told about
status: normative
governs:
  - crates/demo/src/lib.rs
---

## Known costs

- The gate may open twice in a test.
"""


def hash_checks():
    """What reviews a clause again: its own words, and the words of its spec that a reviewer reads
    beside it. What does not: another clause's, and anything a verdict was not read from."""
    labels = spec_file("labels.md")
    labels.write_text(LABELS_SPEC, encoding="utf-8")
    before = digests()
    demo = spec_file("demo.md")
    text = demo.read_text(encoding="utf-8")
    checks = []

    def after(change):
        demo.write_text(text, encoding="utf-8")
        edit_spec(Path.cwd(), *change)
        found = digests()
        demo.write_text(text, encoding="utf-8")
        return found

    reworded = after(("### DEMO-1: the gate opens only once", "### DEMO-1: the gate opens once"))
    checks += [
        ("rewording a clause changes its hash", reworded["DEMO-1"] != before["DEMO-1"]),
        ("rewording a clause leaves its neighbour's hash alone", reworded["DEMO-2"] == before["DEMO-2"]),
        ("a spec's hashes are not another spec's", before["DEMO-1"] != before["OTHER-1"]),
    ]
    renamed_test = after(("the_gate_opens_only_once`", "the_gate_opens_twice`"))
    checks.append(("the tests a clause names are part of what it says", renamed_test["DEMO-1"] != before["DEMO-1"]))

    inserted = after(
        ('<a id="DEMO-2"></a>\n', f'<a id="DEMO-3"></a>\n{A_THIRD_CLAUSE}\n\n{ITS_COVERAGE}\n\n<a id="DEMO-2"></a>\n')
    )
    checks.append(
        (
            "a clause inserted after another does not reword it, though the anchor ending its body changes",
            inserted["DEMO-1"] == before["DEMO-1"] and inserted["DEMO-2"] == before["DEMO-2"],
        )
    )
    spaced = after(("`verified-by: by-construction (the field is private)`", "`verified-by: by-construction (the field is private)`   \n\n\n"))
    checks.append(("trailing space and blank lines are not words", spaced["DEMO-2"] == before["DEMO-2"]))

    context = after(("## Clauses\n", "## Clauses\n\nA sentence the reviewer reads beside every clause.\n"))
    checks.append(
        (
            "text a spec carries before its clauses reviews every clause of it",
            context["DEMO-1"] != before["DEMO-1"] and context["DEMO-2"] != before["DEMO-2"],
        )
    )
    costs = after(("by-construction (the field is private)`\n", "by-construction (the field is private)`\n\n## Known costs\n\nThe gate may open twice in a test.\n"))
    checks.append(
        (
            "an exception a spec admits after its clauses reviews every clause of it",
            costs["DEMO-1"] != before["DEMO-1"] and costs["DEMO-2"] != before["DEMO-2"],
        )
    )
    moved = after(("  - crates/demo/src/lib.rs\nguards:", "  - crates/demo/src/lib.rs\n  - crates/demo/src/extra.rs\nguards:"))
    checks.append(
        (
            "a path added to what a spec governs reviews its clauses, which were never read against it",
            moved["DEMO-1"] != before["DEMO-1"] and moved["OTHER-1"] == before["OTHER-1"],
        )
    )
    pages = after((DOCUMENTED_BY, "documented-by: docs/website/docs/other.md"))
    checks.append(("the pages describing a spec are not what a verdict reads", pages == before))

    appended = after(("  - crates/demo/src/lib.rs\nguards:", "  - crates/demo/src/lib.rs\n  - crates/demo/src/extra.rs\nguards:"))
    reversed_ = after(("governs:\n  - crates/demo/src/lib.rs\n", "governs:\n  - crates/demo/src/extra.rs\n  - crates/demo/src/lib.rs\n"))
    checks.append(
        (
            "the order a spec lists what it governs in is not a change to it",
            appended["DEMO-1"] == reversed_["DEMO-1"] and appended["DEMO-1"] != before["DEMO-1"],
        )
    )
    flipped = after(("    every-spelling: yes\n", "    every-spelling: no\n"))
    checks.append(
        (
            "a change to how a guarded symbol is pinned reviews the clauses of the spec",
            flipped["DEMO-1"] != before["DEMO-1"] and flipped["OTHER-1"] == before["OTHER-1"],
        )
    )

    # A use of a guarded symbol in a file nobody watches, which no diff of the watched paths shows.
    use_the_gate_elsewhere(Path.cwd())
    used = digests()
    (Path.cwd() / "crates" / "demo" / "src" / "extra.rs").unlink()
    checks.append(
        (
            "a new use of a guarded symbol in an unwatched file reviews the clauses of the spec",
            used["DEMO-1"] != before["DEMO-1"] and used["OTHER-1"] == before["OTHER-1"],
        )
    )
    # A use in a file the spec watches is in the diff when it appears, so the hash leaves it out.
    use_the_gate_again(Path.cwd())
    watched_use = digests()
    git(Path.cwd(), "checkout", "--", "crates/demo/src/lib.rs")
    checks.append(
        (
            "a new use of a guarded symbol in a watched file is left to the diff",
            watched_use["DEMO-1"] == before["DEMO-1"],
        )
    )
    labels.write_text(LABELS_SPEC.replace("twice in a test", "twice anywhere"), encoding="utf-8")
    excepted = digests()
    labels.write_text(LABELS_SPEC, encoding="utf-8")
    checks.append(
        (
            "an exception added to the rule every reviewer is told about reviews every clause of every spec",
            all(excepted[c] != before[c] for c in before),
        )
    )
    told = check.GROUND_RULES
    check.GROUND_RULES = told + "\nAnd one more thing a reviewer is told.\n"
    try:
        retold = digests()
    finally:
        check.GROUND_RULES = told
    checks.append(
        (
            "a change to what a reviewer is told reviews every clause",
            all(retold[c] != before[c] for c in before),
        )
    )
    return checks


def change_of(added, deleted, size, untracked=()):
    return check.Change({"p.rs": (added, deleted)}, {"p.rs": size}, list(untracked))


def asked_nothing():
    """Whether `decide` leaves git alone for a clause whose hash differs, which no diff can change."""
    asked = []
    check.decide({"hash": "h"}, "other", lambda: asked.append(1), 0.5)
    return asked == []


def decide_checks():
    """The order of the questions and the edges of the threshold, with no repository in it."""
    held = {"hash": "h"}
    small = change_of(1, 0, 100)

    def mode(record, hashed, change, threshold=0.5):
        return check.decide(record, hashed, lambda: change, threshold)[0]

    return [
        ("no record is a full review", check.decide(None, "h", lambda: None, 0.5) == (check.FULL, check.NO_RECORD)),
        (
            "other words are a full review, whatever the code did",
            check.decide(held, "other", lambda: check.Change({}, {}, []), 0.5) == (check.FULL, check.CHANGED),
        ),
        (
            "git is not asked about a clause whose words changed",
            asked_nothing(),
        ),
        ("a commit with nothing to compare is a full review", check.decide(held, "h", lambda: None, 0.5) == (check.FULL, check.NOT_COMPARABLE)),
        ("an untracked file is a full review, since no diff shows it", check.decide(held, "h", lambda: change_of(0, 0, 100, ["new.rs"]), 0.5) == (check.FULL, check.UNTRACKED)),
        ("no change is no review", mode(held, "h", check.Change({}, {"p.rs": 100}, [])) == check.KEEP),
        (
            "a change smaller than a percent is not drawn as none",
            check.share(0.001) == "under 1%" and check.share(0) == "0%" and check.share(0.153) == "15%",
        ),
        ("a change under the threshold is a review of the diff", mode(held, "h", small) == check.DIFF),
        (
            "a change at the threshold is a full review",
            check.decide(held, "h", lambda: change_of(25, 0, 100), 0.25) == (check.FULL, check.OVER),
        ),
        ("a change one line under it is a review of the diff", mode(held, "h", change_of(24, 0, 100), 0.25) == check.DIFF),
        (
            "a file counts at most once over its length",
            # Sixty lines added and sixty deleted in a hundred-line file beside three hundred
            # unchanged ones is a quarter of the lines. Uncapped, it would count three tenths.
            check.Change({"p.rs": (60, 60)}, {"p.rs": 100, "q.rs": 300}, []).fraction == 0.25
            and mode(held, "h", check.Change({"p.rs": (60, 60)}, {"p.rs": 100, "q.rs": 300}, []), 0.28) == check.DIFF,
        ),
    ]


def incremental_checks():
    """What a run reviews, in the fixture, against a record of an earlier run at its first commit."""
    root = Path.cwd()
    lib = root / "crates" / "demo" / "src" / "lib.rs"
    original = lib.read_text(encoding="utf-8")
    start = git(root, "rev-parse", "HEAD")[:12]
    decided = {"DEMO-2": ("violation", "error", THE_VIOLATION), "OTHER-1": ("untested", "warning", THE_GAP)}
    record = recorded_at(decided=decided)
    checks = []

    def case(name, held):
        checks.append((name, bool(held)))

    unchanged = plan_of(record)
    case("a second run on an unchanged tree starts no reviewers", unchanged.prompts == [] and unchanged.kept == ALL_THREE)
    case(
        "what it keeps is what the record held",
        {k["clause"]: k["verdict"] for e in unchanged.entries for k in e["kept"]}
        == {"DEMO-1": "conforms", "DEMO-2": "violation", "OTHER-1": "untested"},
    )

    unrecorded = plan_of({k: v for k, v in record.items() if k != "OTHER-1"})
    case(
        "a clause with no record is reviewed in full, and the others are kept",
        unrecorded.reviewing("full") == ["OTHER-1"]
        and unrecorded.kept == ["DEMO-1", "DEMO-2"]
        and unrecorded.reasons == {check.NO_RECORD: 1},
    )

    demo = spec_file("demo.md")
    spec_text = demo.read_text(encoding="utf-8")
    edit_spec(root, "### DEMO-1: the gate opens only once", "### DEMO-1: the gate opens once")
    reworded = plan_of(record)
    demo.write_text(spec_text, encoding="utf-8")
    case(
        "a clause whose words changed is reviewed in full, and its neighbours are kept",
        reworded.reviewing("full") == ["DEMO-1"]
        and reworded.kept == ["DEMO-2", "OTHER-1"]
        and reworded.reasons == {check.CHANGED: 1},
    )
    edit_spec(
        root,
        '<a id="DEMO-2"></a>\n',
        f'<a id="DEMO-3"></a>\n{A_THIRD_CLAUSE}\n\n{ITS_COVERAGE}\n\n<a id="DEMO-2"></a>\n',
    )
    added = plan_of(record)
    demo.write_text(spec_text, encoding="utf-8")
    case(
        "a clause added between two others is the only one reviewed",
        added.reviewing("full") == ["DEMO-3"] and added.kept == ALL_THREE and added.reasons == {check.NO_RECORD: 1},
    )

    lib.write_text(original + "\nfn added() {}\n", encoding="utf-8")
    changed = plan_of(record)
    case(
        "a change confined to one governed file starts reviewers for the spec that governs it only",
        changed.reviewing("diff") == ["DEMO-1", "DEMO-2"]
        and changed.reviewing("full") == []
        and changed.kept == ["OTHER-1"],
    )
    # One reviewer for the two clauses. Read as a plain lookup so that a plan with none fails a case
    # instead of ending the run.
    prompt = changed.prompts[0] if len(changed.prompts) == 1 else {}
    diff_file = prompt.get("diff_file", "")
    case(
        "each of them is given the diff since the commit it was reviewed at",
        diff_file.endswith(f"since-{start}.diff") and "+fn added() {}" in changed.texts.get(diff_file, ""),
    )
    text = changed.texts.get(prompt.get("prompt_file"), "")
    case(
        "and the verdict it is asked about, with the summary that went with it",
        THE_VIOLATION in text
        and "`DEMO-1`: conforms" in text
        and f"last reviewed at commit `{start}`" in text
        and prompt.get("previous", {}).get("DEMO-2", {}).get("verdict") == "violation",
    )
    case(
        "and is told to keep the earlier verdict by saying so",
        '"holds": true' in text and "Mark a clause `\"holds\": true` only when you have read the diff" in text,
    )
    full_prompt = unrecorded.prompts[0] if len(unrecorded.prompts) == 1 else {}
    full_text = unrecorded.texts.get(full_prompt.get("prompt_file"), "")
    fields = check.CLAUSE_FIELDS.splitlines()
    case(
        "the full prompt and the diff prompt each show the reviewer every field of a clause's entry",
        len(fields) == 8
        and full_prompt.get("mode") == "full"
        and prompt.get("mode") == "diff"
        and all(line in full_text.splitlines() for line in fields)
        and all(line in text.splitlines() for line in fields),
    )
    git(root, "config", "color.ui", "always")
    git(root, "config", "diff.external", "false")
    coloured = plan_of(record)
    git(root, "config", "--unset", "color.ui")
    git(root, "config", "--unset", "diff.external")
    case(
        "the diff is plain whatever colour or external diff program the person has configured",
        all(
            "\x1b[" not in coloured.texts[p["diff_file"]] and "+fn added() {}" in coloured.texts[p["diff_file"]]
            for p in coloured.prompts
            if p["mode"] == "diff"
        )
        and coloured.reviewing("diff") == ["DEMO-1", "DEMO-2"],
    )
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", "a change to one governed file")
    committed = plan_of(record)
    case(
        "a committed change is reviewed as an uncommitted one is",
        committed.reviewing("diff") == ["DEMO-1", "DEMO-2"]
        and all("+fn added() {}" in committed.texts[p["diff_file"]] for p in committed.prompts if p["mode"] == "diff"),
    )

    # A clause reviewed later is compared from the commit it was reviewed at, which is after the first.
    later = git(root, "rev-parse", "HEAD")[:12]
    mixed = dict(record, **{"DEMO-2": dict(record["DEMO-2"], commit=later)})
    lib.write_text(lib.read_text(encoding="utf-8") + "\nfn added_again() {}\n", encoding="utf-8")
    split = plan_of(mixed)
    since = {
        p["previous"][p["clauses"][0]]["commit"]: split.texts[p["diff_file"]]
        for p in split.prompts
        if p["mode"] == "diff"
    }
    case(
        "clauses recorded at different commits are given a diff each",
        sorted(since) == sorted([start, later])
        and "+fn added() {}" in since[start]
        and "+fn added_again() {}" in since[start]
        and "+fn added() {}" not in since[later]
        and "+fn added_again() {}" in since[later],
    )

    # Most of the file replaced, with the impl that holds the guarded definitions left as it was, so
    # that the hash is the same and only the size of the change decides.
    kept_impl = "".join(original.splitlines(keepends=True)[:9])
    lib.write_text(kept_impl + "fn rewritten() {}\n" * 40, encoding="utf-8")
    rewritten = plan_of(record)
    case(
        "a diff over the threshold is a full review, and the other spec is still kept",
        rewritten.reviewing("full") == ["DEMO-1", "DEMO-2"]
        and rewritten.kept == ["OTHER-1"]
        and rewritten.reasons == {check.OVER: 2},
    )
    lib.write_text(original + "\nfn added() {}\n", encoding="utf-8")
    case(
        "a threshold of nothing reviews every changed clause in full",
        plan_of(record, threshold=0).reviewing("full") == ["DEMO-1", "DEMO-2"],
    )
    lib.write_text(original, encoding="utf-8")
    git(root, "reset", "-q", "--hard", start)
    case(
        "a tree back where the record was kept nothing",
        plan_of(record).prompts == [],
    )

    named = root / "crates" / "demo" / "tests" / "other_test.rs"
    named.write_text(THE_TEST + "// the test, emptied\n", encoding="utf-8")
    emptied = plan_of(record)
    case(
        "a change to a test a clause names, in a file nobody governs, is read as a diff",
        emptied.reviewing("diff") == ["OTHER-1"] and emptied.kept == ["DEMO-1", "DEMO-2"],
    )
    named.write_text(THE_TEST, encoding="utf-8")

    lib.write_text("\n".join(original.splitlines()[:7]) + "\n", encoding="utf-8")
    shrunk = check.Repo(root).since(start, ["crates/demo/src/lib.rs"])
    case(
        "a file cut short is measured against the length it had",
        shrunk is not None and shrunk.sizes["crates/demo/src/lib.rs"] == len(original.splitlines()),
    )
    lib.write_text(original, encoding="utf-8")
    lib.chmod(0o755)
    case("a change of mode alone is no change to what a clause is about", plan_of(record).prompts == [])
    lib.chmod(0o644)

    deep = root / "crates" / "demo" / "src" / "other" / "deep" / "c.rs"
    deep.write_text("pub fn c() { /* changed */ }\n", encoding="utf-8")
    case(
        "a change in a directory a glob does not reach is not a change to what the spec governs",
        plan_of(record).prompts == [],
    )
    deep.write_text("pub fn c() {}\n", encoding="utf-8")
    fresh = root / "crates" / "demo" / "src" / "other" / "b.rs"
    fresh.write_text("pub fn b() {}\n", encoding="utf-8")
    untracked = plan_of(record)
    case(
        "a file git does not know in what a spec governs is a full review, since no diff shows it",
        untracked.reviewing("full") == ["OTHER-1"]
        and untracked.reasons == {check.UNTRACKED: 1}
        and untracked.kept == ["DEMO-1", "DEMO-2"],
    )
    case(
        "a tree with a file git does not know in what a spec governs is not a commit",
        check.Repo(root).dirty(["crates/demo/src/other/*.rs"]) == ["crates/demo/src/other/b.rs"],
    )
    fresh.unlink()
    case("a tree that is a commit is clean", check.Repo(root).dirty(["crates/demo/src/other/*.rs"]) == [])
    scratch = root / "crates" / "demo" / "src" / "scratch.rs"
    scratch.write_text("fn scratch() {}\n", encoding="utf-8")
    paths = check.review_paths(load_specs(), TestIndex())
    case(
        "a source git does not know is a difference, since the guarded uses are counted in every source",
        check.Repo(root).dirty(paths) == ["crates/demo/src/scratch.rs"],
    )
    scratch.unlink()
    both = load_specs()
    twice = check.review_paths(both + both, TestIndex())
    case("a path two specs watch is listed once", len(twice) == len(set(twice)))
    lib.write_text(original + "\nfn added() {}\n", encoding="utf-8")
    case(
        "a tracked file that differs is not a commit either",
        check.Repo(root).dirty([]) == ["crates/demo/src/lib.rs"],
    )
    lib.write_text(original, encoding="utf-8")
    reviewed.write_ledger(root / reviewed.LEDGER, record)
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", "a record")
    reviewed.write_ledger(root / reviewed.LEDGER, {})
    case("the record is not a difference, since a run writes it", check.Repo(root).dirty([]) == [])
    git(root, "reset", "-q", "--hard", "HEAD")

    elsewhere = git(root, "commit-tree", "HEAD^{tree}", "-m", "a commit on no branch")[:12]
    for name, commit in (("one this history never held", "0123456789ab"), ("one this tree does not descend from", elsewhere)):
        stranded = plan_of(recorded_at(commit=commit))
        case(
            f"a record at {name} is reviewed in full",
            stranded.reviewing("full") == ALL_THREE and stranded.reasons == {check.NOT_COMPARABLE: 3},
        )
    return checks


def run_script(name, *arguments):
    return subprocess.run(
        [sys.executable, "-B", str(Path.cwd() / "agents" / "skills" / "check-spec" / name), *arguments],
        capture_output=True,
        text=True,
        check=False,
    )


def prepared(work, *arguments):
    """The manifest `check-spec.py` writes for a run of the fixture, started as it is in a checkout."""
    done = run_script("check-spec.py", "--work-dir", str(work), *arguments)
    assert done.returncode == 0, done.stderr
    return json.loads((Path(work) / "manifest.json").read_text(encoding="utf-8"))


def answer(manifest, **answers):
    """Write what reviewers would have written, per clause, for each prompt of `manifest` that has one."""
    for entry in manifest["specs"]:
        for prompt in entry["reviewer_prompts"]:
            clauses = [dict(answers[c], clause=c) for c in prompt["clauses"] if c in answers]
            if clauses:
                Path(prompt["results_file"]).write_text(json.dumps({"clauses": clauses}), encoding="utf-8")


def modes(manifest):
    return sorted((c, p["mode"]) for e in manifest["specs"] for p in e["reviewer_prompts"] for c in p["clauses"])


def ledger_of():
    """What the record holds, or nothing where it cannot be read, so that a script that wrote a line
    the record refuses fails the case that read it."""
    try:
        return reviewed.read_ledger(Path.cwd() / reviewed.LEDGER)
    except reviewed.Problem:
        return {}


def record_checks():
    """The runs a person makes in turn, through the scripts: review, record, review again."""
    root = Path.cwd()
    lib = root / "crates" / "demo" / "src" / "lib.rs"
    ledger = root / reviewed.LEDGER
    checks = []

    def case(name, held):
        checks.append((name, bool(held)))

    with tempfile.TemporaryDirectory(prefix="check-spec-selftest-runs-") as runs:
        runs = Path(runs)
        # A line for a clause no spec has any more, left by a spec that was edited since.
        gone = recorded_at(decided={"DEMO-1": ("conforms", "-", "")})["DEMO-1"]
        reviewed.write_ledger(ledger, {"GONE-1": gone})
        stale = ledger.read_bytes()
        first = prepared(runs / "first")
        case(
            "a first run reviews every clause in full",
            modes(first) == [(c, "full") for c in ALL_THREE] and first["commit"] == git(root, "rev-parse", "HEAD"),
        )
        answer(
            first,
            **{
                "DEMO-1": {"verdict": "conforms"},
                "DEMO-2": {"verdict": "violation", "severity": "error", "summary": THE_VIOLATION, "failure": "open it twice"},
                # A severity the record has no place for, from a reviewer that made one up.
                "OTHER-1": {"verdict": "untested", "summary": THE_GAP, "severity": "high"},
            },
        )
        done = run_script("record-reviewed.py", "--work-dir", str(runs / "first"), "--dry-run")
        case("a dry run records nothing", done.returncode == 0 and ledger.read_bytes() == stale)
        done = run_script("record-reviewed.py", "--work-dir", str(runs / "first"))
        written = ledger_of() if done.returncode == 0 else {}
        head = git(root, "rev-parse", "HEAD")[:12]
        case(
            "recording writes what the reviewers decided, at the main commit they read, and drops a clause no spec has",
            {c: (e["verdict"], e["severity"], e["commit"]) for c, e in written.items()}
            == {
                "DEMO-1": ("conforms", "-", head),
                "DEMO-2": ("violation", "error", head),
                "OTHER-1": ("untested", "warning", head),
            }
            and written["DEMO-2"]["summary"] == THE_VIOLATION
            and written["DEMO-1"]["hash"] == digests()["DEMO-1"],
        )

        second = prepared(runs / "second")
        case("a second run on the same tree starts no reviewers", second["progress_lines"][0].startswith("check-spec: 2 specs, 0 reviewers") and modes(second) == [])
        report = run_script("collect-findings.py", "--work-dir", str(runs / "second"))
        case(
            "and still reports the violation it kept, with the commit it was found at",
            report.returncode == 1 and THE_VIOLATION in report.stdout and f"recorded at {head}" in report.stdout
            and "3 clauses, 0 reviewed, 3 carried from the record" in report.stdout,
        )
        drafted = run_script("draft-issues.py", "--work-dir", str(runs / "second"), "--json")
        case("but drafts no issue for it again", json.loads(drafted.stdout)["drafts"] == [])

        case("a full run reviews every clause the record holds", modes(prepared(runs / "all", "--full")) == [(c, "full") for c in ALL_THREE])

        lib.write_text(lib.read_text(encoding="utf-8") + "\nfn added() {}\n", encoding="utf-8")
        reading = prepared(runs / "reading")
        case(
            "a change to a governed file is read as a diff by the spec that governs it",
            modes(reading) == [("DEMO-1", "diff"), ("DEMO-2", "diff")],
        )
        case(
            "a threshold given on the command line decides it",
            modes(prepared(runs / "strict", "--threshold", "0")) == [("DEMO-1", "full"), ("DEMO-2", "full")],
        )
        answer(reading, **{"DEMO-1": {"holds": True}, "DEMO-2": {"holds": False, "verdict": "conforms"}})
        before = ledger.read_bytes()
        done = run_script("record-reviewed.py", "--work-dir", str(runs / "reading"))
        case(
            "a tree that is not main is not recorded",
            done.returncode == 2 and "nothing recorded" in done.stderr and ledger.read_bytes() == before,
        )

        # The run was prepared on a tree with an uncommitted change, which is gone by the time it is
        # recorded: the tree is main again, and what the reviewers read was not.
        changed = lib.read_bytes()
        git(root, "checkout", "--", "crates/demo/src/lib.rs")
        done = run_script("record-reviewed.py", "--work-dir", str(runs / "reading"))
        case(
            "a run prepared on a tree that was not a commit is not recorded, whatever the tree is now",
            done.returncode == 2 and "was not a commit" in done.stderr and ledger.read_bytes() == before,
        )
        lib.write_bytes(changed)

        git(root, "add", "-A")
        git(root, "commit", "-q", "-m", "a change to a governed file")
        # A clean tree that is a commit, and not main: a branch a commit ahead of it.
        ahead = prepared(runs / "ahead")
        answer(ahead, **{"DEMO-1": {"holds": True}, "DEMO-2": {"holds": False, "verdict": "conforms"}})
        before = ledger.read_bytes()
        done = run_script("record-reviewed.py", "--work-dir", str(runs / "ahead"))
        case(
            "a tree that is a commit but not main is not recorded either",
            ahead["dirty"] == [] and done.returncode == 2 and "differs from" in done.stderr
            and ledger.read_bytes() == before,
        )
        git(root, "update-ref", "refs/remotes/upstream/main", "HEAD")
        moved = git(root, "rev-parse", "HEAD")[:12]
        reading = prepared(runs / "moved")
        answer(reading, **{"DEMO-1": {"holds": True}, "DEMO-2": {"holds": False, "verdict": "conforms"}})
        report = run_script("collect-findings.py", "--work-dir", str(runs / "moved"))
        case(
            "a violation the diff fixed is gone from the report",
            report.returncode == 0 and THE_VIOLATION not in report.stdout and "carried from the record" in report.stdout,
        )
        done = run_script("record-reviewed.py", "--work-dir", str(runs / "moved"))
        now = ledger_of()
        case(
            "a verdict that held moves to the commit it was reviewed at again, and one that changed is replaced",
            done.returncode == 0
            and (now["DEMO-1"]["verdict"], now["DEMO-1"]["commit"]) == ("conforms", moved)
            and (now["DEMO-2"]["verdict"], now["DEMO-2"]["severity"], now["DEMO-2"]["commit"])
            == ("conforms", "-", moved)
            and now["DEMO-2"]["summary"] == "",
        )
        case(
            "a clause nothing was reviewed for keeps the line it had",
            (now.get("OTHER-1", {}).get("verdict"), now.get("OTHER-1", {}).get("commit")) == ("untested", head),
        )

        lib.write_text(lib.read_text(encoding="utf-8") + "\nfn added_again() {}\n", encoding="utf-8")
        git(root, "add", "-A")
        git(root, "commit", "-q", "-m", "another change")
        git(root, "update-ref", "refs/remotes/upstream/main", "HEAD")
        unanswered = prepared(runs / "unanswered")
        before = ledger.read_bytes()
        done = run_script("record-reviewed.py", "--work-dir", str(runs / "unanswered"))
        case(
            "a reviewer that returned nothing leaves the lines of its clauses as they were",
            done.returncode == 0 and ledger.read_bytes() == before and modes(unanswered) == [("DEMO-1", "diff"), ("DEMO-2", "diff")],
        )
        answer(unanswered, **{"DEMO-1": {"holds": False, "verdict": "unclear", "summary": "could not tell"}, "DEMO-2": {"holds": True}})
        done = run_script("record-reviewed.py", "--work-dir", str(runs / "unanswered"))
        now = ledger_of()
        case(
            "a clause the reviewer could not decide loses its line, so it is reviewed again from the start",
            done.returncode == 0 and "DEMO-1" not in now and "DEMO-2" in now
            and modes(prepared(runs / "undecided")) == [("DEMO-1", "full")],
        )
        ledger.write_text("DEMO-2 conforms\n", encoding="utf-8")
        done = run_script("check-spec.py", "--mechanical-only", "--json")
        found = json.loads(done.stdout)["findings"]
        case(
            "a record that cannot be read is an error, and until it is fixed every clause is reviewed in full",
            done.returncode == 1
            and [(f["kind"], f["severity"]) for f in found] == [("reviewed-malformed", "error")]
            and modes(prepared(runs / "unreadable")) == [(c, "full") for c in ALL_THREE],
        )
    return checks


def field_preparation_checks():
    """What a review is told about a guarded field: the count of its uses, in the prompt a reviewer
    reads, as `guards_of` renders it for a run. Enforcement counts them on its own path, so a count
    of zero here would leave every other case passing."""
    root = Path.cwd()
    checks = []

    def told(plan):
        return [text for text in plan.texts.values() if "`Holder::hop`" in text]

    def rows(text):
        """The locations listed under `Holder::hop`, and none listed under another guard."""
        found, inside = [], False
        for row in text.splitlines():
            if row.startswith("- "):
                inside = row.startswith("- `Holder::hop`")
            elif inside and row.startswith("    - "):
                found.append(row)
        return found

    guard_a_field()(root)
    first = told(plan_of({}))
    checks.append(
        (
            "a prompt names a guarded field with the number of its uses",
            bool(first) and all("- `Holder::hop`: 2 uses" in text for text in first),
        )
    )
    library = (root / "crates" / "demo" / "src" / "lib.rs").read_text(encoding="utf-8").splitlines()
    where = [
        f"    - crates/demo/src/lib.rs:{number}"
        for number, line in enumerate(library, 1)
        if "self.hop = Some(" in line or "self.hop.take()" in line
    ]
    checks.append(
        (
            "a prompt lists each line where a guarded field is used, and no other",
            len(where) == 2
            and bool(first)
            and all(rows(text) == where for text in first),
        )
    )
    write_the_inferred_receiver_read(root)
    again = told(plan_of({}))
    checks.append(
        (
            "a prompt counts a use of a guarded field in a file that never names its struct",
            bool(again)
            and all(
                "- `Holder::hop`: 3 uses" in text
                and sorted(rows(text)) == sorted(where + ["    - crates/demo/src/extra.rs:3"])
                for text in again
            ),
        )
    )
    return checks


def exit_status_checks():
    """What the script itself exits with when a by-construction bracket names a file, or a source
    under crates is a link, run through the scripts as a person runs them, since the status is what
    `make check-spec` reads."""
    checks = []
    for name, paths, create, wanted in (
        ("a bracket naming a missing test file fails the run", ("ui/scripts/missing.test.mjs",), (), 1),
        (
            "a bracket naming a test file that exists leaves the run passing",
            ("ui/scripts/present.test.mjs",),
            ("ui/scripts/present.test.mjs",),
            0,
        ),
    ):

        def broken(root, paths=paths, create=create):
            build_incremental(root)
            bracket_names(*paths, create=create)(root)

        def ask(wanted=wanted):
            done = run_script("check-spec.py", "--mechanical-only", "--json")
            found = [
                f
                for f in json.loads(done.stdout)["findings"]
                if f["kind"] == "by-construction-path-missing"
            ]
            if wanted == 0:
                return done.returncode == 0 and not found
            return (
                done.returncode == 1
                and len(found) == 1
                and found[0]["severity"] == "error"
                and found[0]["clause"] == "DEMO-2"
                and "ui/scripts/missing.test.mjs" in found[0]["summary"]
            )

        checks.append((name, bool(in_fixture(broken, ask))))

    def linked(root):
        build_incremental(root)
        (root / "crates" / "demo" / "src" / "linked.rs").symlink_to(root / "crates" / "demo" / "src" / "lib.rs")

    def ask_linked():
        done = run_script("check-spec.py", "--mechanical-only", "--json")
        found = [f for f in json.loads(done.stdout)["findings"] if f["kind"] == "source-identity"]
        return (
            done.returncode == 1
            and len(found) == 1
            and found[0]["severity"] == "error"
            and "crates/demo/src/linked.rs" in found[0]["summary"]
        )

    checks.append(
        ("a source file under crates that is a link fails the run with a source-identity error", bool(in_fixture(linked, ask_linked)))
    )
    return checks


def collect_checks():
    """Which answers a reviewer of a change may give, and what each one keeps."""
    earlier = {
        "DEMO-1": {"verdict": "conforms", "severity": "-", "summary": "", "commit": "0123456789ab"},
        "DEMO-2": {"verdict": "violation", "severity": "error", "summary": THE_VIOLATION, "commit": "0123456789ab"},
    }
    with tempfile.TemporaryDirectory(prefix="check-spec-selftest-collect-") as tmp:
        results = Path(tmp) / "results.json"

        def read(*clauses, kept=()):
            results.write_text(json.dumps({"clauses": list(clauses)}), encoding="utf-8")
            prompt = {
                "results_file": str(results),
                "clauses": ["DEMO-1", "DEMO-2"],
                "mode": "diff",
                "previous": earlier,
            }
            entry = {"path": "docs/specs/demo.md", "clauses": 2, "kept": list(kept), "reviewer_prompts": [prompt]}
            return draft.collect.load_reviews({"specs": [entry]})

        both_hold = read({"clause": "DEMO-1", "holds": True}, {"clause": "DEMO-2", "holds": True})
        liar = read(
            {"clause": "DEMO-1", "holds": True, "verdict": "violation", "severity": "error", "summary": "the gate opens twice"},
            {"clause": "DEMO-2", "holds": True, "verdict": "conforms"},
        )
        silent = read({"clause": "DEMO-1"}, {"clause": "DEMO-2", "holds": False})
        fixed = read({"clause": "DEMO-1", "holds": True}, {"clause": "DEMO-2", "holds": False, "verdict": "conforms"})
        kept = read(
            kept=[
                dict(earlier["DEMO-2"], clause="DEMO-2"),
                dict(earlier["DEMO-1"], clause="DEMO-1"),
            ]
        )
    return [
        (
            "a verdict that holds is carried into the report with the commit it was reached at",
            [(f["clause"], f["kind"], f.get("carried"), f.get("recorded")) for f in both_hold[0]]
            == [("DEMO-2", "violation", True, "0123456789ab")]
            and both_hold[1] == 2,
        ),
        ("and is recorded as held", both_hold[2]["DEMO-2"]["held"] and both_hold[2]["DEMO-1"]["held"]),
        (
            "holding does not stand for another verdict: a reviewer that names one has found it",
            [(f["clause"], f["kind"], f.get("carried")) for f in liar[0]] == [("DEMO-1", "violation", None)]
            and not liar[2]["DEMO-1"]["held"]
            and liar[2]["DEMO-2"]["verdict"] == "conforms"
            and not liar[2]["DEMO-2"]["held"],
        ),
        (
            "an answer that neither says the verdict holds nor gives another decides nothing",
            sorted((f["clause"], f["kind"]) for f in silent[0]) == [("DEMO-1", "unclear"), ("DEMO-2", "unclear")]
            and silent[2]["DEMO-1"]["verdict"] == "unclear",
        ),
        (
            "a violation the change fixed leaves the report",
            fixed[0] == [] and fixed[2]["DEMO-2"]["verdict"] == "conforms" and fixed[2]["DEMO-1"]["held"],
        ),
        (
            "a clause kept without a review is in the report when it is a finding, and not when it conforms",
            [(f["clause"], f["carried"]) for f in kept[0] if f["kind"] != "review-incomplete"] == [("DEMO-2", True)],
        ),
    ]


def ledger_checks():
    """The file itself: what it holds, what it refuses, and the order it is written in."""
    entry = {"verdict": "conforms", "severity": "-", "commit": "0123456789ab", "hash": "0123456789abcdef", "date": "2026-10-20", "summary": ""}
    line = "DEMO-1 conforms - 0123456789ab 0123456789abcdef 2026-10-20"
    with tempfile.TemporaryDirectory(prefix="check-spec-selftest-ledger-") as tmp:
        path = Path(tmp) / "ledger"

        def refused(text):
            path.write_text(text, encoding="utf-8")
            try:
                reviewed.read_ledger(path)
            except reviewed.Problem as problem:
                return str(problem)
            return None

        reviewed.write_ledger(
            path,
            {
                "DEMO-10": dict(entry, verdict="violation", severity="error", summary="a cost — and a long one " + "x " * 200),
                "DEMO-2": entry,
                "AAA-3": entry,
            },
        )
        written = path.read_text(encoding="utf-8").splitlines()
        read_back = reviewed.read_ledger(path)
        listing = sorted(p.name for p in Path(tmp).iterdir())

        # A write that dies partway, as a full disk does: the file that was there is still there.
        earlier = path.read_bytes()
        replace = reviewed.os.replace

        def no_space(*_):
            raise OSError("no space left on device")

        reviewed.os.replace = no_space
        try:
            reviewed.write_ledger(path, {"DEMO-1": entry})
            died = False
        except OSError:
            died = True
        finally:
            reviewed.os.replace = replace
        survived = died and path.read_bytes() == earlier
        (Path(tmp) / "ledger.new").unlink(missing_ok=True)

        def refused_bytes(where):
            where.write_bytes(b"DEMO-1 conforms - \xff\xfe\n")
            try:
                reviewed.read_ledger(where)
            except reviewed.Problem as problem:
                return "cannot be read" in str(problem)
            except Exception:  # the run ends where the record should have been refused
                return False
            return False
        return [
            ("clauses are written in order of their numbers, not of their digits", [l.split()[0] for l in written if not l.startswith("#")] == ["AAA-3", "DEMO-2", "DEMO-10"]),
            ("a summary is one short line with no em-dash", "—" not in written[-1] and len(read_back["DEMO-10"]["summary"]) <= reviewed.SUMMARY_LIMIT and read_back["DEMO-10"]["summary"].startswith("a cost, and a long one")),
            ("a record is read back as it was written", read_back["DEMO-2"] == entry),
            ("the file is replaced whole, leaving nothing beside it", listing == ["ledger"]),
            ("a write that dies partway leaves the file that was there", survived),
            ("a missing file is no record", reviewed.read_ledger(Path(tmp) / "absent") == {}),
            ("a file that is not text is refused rather than crashing the run", refused_bytes(path)),
            ("a well formed line is read", refused(line) is None),
            ("a line missing its fields is refused with its number", "ledger:1" in (refused("DEMO-1 conforms\n") or "")),
            ("a verdict the record does not keep is refused", refused(line.replace("conforms", "unclear")) is not None),
            ("a conforming clause with a severity is refused", refused(line.replace(" - ", " error ")) is not None),
            ("a violation with no severity is refused", refused(line.replace("conforms", "violation")) is not None),
            ("a clause recorded twice is refused", refused(f"{line}\n{line}\n") is not None),
            ("a hash that is not one is refused", refused(line.replace("0123456789abcdef", "xyz")) is not None),
            ("a date that is not one is refused", refused(line.replace("2026-10-20", "yesterday")) is not None),
            ("a commit that is not one is refused", refused(line.replace("0123456789ab ", "main ")) is not None),
        ]



THE_RECORD = "DEMO-1 conforms - 0123456789ab 0123456789abcdef 2026-10-20\n"


def write_the_record(text):
    def write(root):
        (root / reviewed.LEDGER).write_text(text, encoding="utf-8")

    return write


CASES += [
    ("a record every line of which is well formed", write_the_record(THE_RECORD), None),
    ("a record line with fields missing", write_the_record("DEMO-1 conforms\n"), "reviewed-malformed"),
    (
        "a record line with a verdict the record does not keep",
        write_the_record(THE_RECORD.replace("conforms", "unclear")),
        "reviewed-malformed",
    ),
]

CASES += CASES_OF_PROOFS


# A struct holding a field the spec guards, with one write and one read of it. The struct literal
# and the declaration are not accesses, so the count is 2.
HOLDER = """
pub struct Holder {
    hop: Option<String>,
}

impl Holder {
    pub fn set(&mut self, host: &str) {
        self.hop = Some(host.to_string());
    }

    pub fn take(&mut self) -> Option<String> {
        self.hop.take()
    }
}
"""


def guard_a_field(extra="", pinned=2, entry="    field: yes\n", symbol="Holder::hop"):
    """The demo with a `Holder` whose `hop` field is a pinned guard, then `extra` appended to the
    library, so a case says what it adds to a tree that was clean."""

    def write(root):
        path = root / "crates" / "demo" / "src" / "lib.rs"
        path.write_text(
            path.read_text(encoding="utf-8") + HOLDER + extra, encoding="utf-8"
        )
        edit_spec(
            root,
            "  - symbol: Gate::new\n",
            f"  - symbol: {symbol}\n{entry}    sites:\n      - crates/demo/src/lib.rs: {pinned}\n"
            "  - symbol: Gate::new\n",
        )

    return write


def guard_a_field_without_sites(root):
    """A valid `field: yes` entry that omits `sites:`, in a spec where no other guard pins sites, so
    `guard-sites-partial` has nothing to report and `guard-field-malformed` is the only finding
    that can name the omission."""
    path = root / "crates" / "demo" / "src" / "lib.rs"
    path.write_text(path.read_text(encoding="utf-8") + HOLDER, encoding="utf-8")
    spec = root / "docs" / "specs" / "demo.md"
    text = spec.read_text(encoding="utf-8")
    start = text.index("guards:\n")
    end = text.index(DOCUMENTED_BY, start)
    spec.write_text(
        text[:start] + "guards:\n  - symbol: Holder::hop\n    field: yes\n" + text[end:], encoding="utf-8"
    )


def read_the_field_elsewhere(root):
    guard_a_field()(root)
    (root / "crates" / "demo" / "src" / "extra.rs").write_text(
        "use crate::Holder;\n\nfn peek(holder: &Holder) -> Option<&str> {\n    holder.hop.as_deref()\n}\n",
        encoding="utf-8",
    )


def write_the_inferred_receiver_read(root):
    """A file that never spells `Holder`, as a child module reading its parent's private field does."""
    (root / "crates" / "demo" / "src" / "extra.rs").write_text(
        "fn peek(held: &impl Sized) -> usize {\n    let all = collect();\n    all[0].hop.as_deref().map_or(0, str::len)\n}\n",
        encoding="utf-8",
    )


def read_the_field_through_an_inferred_receiver(root):
    guard_a_field()(root)
    write_the_inferred_receiver_read(root)


def bind_the_field_elsewhere(root):
    guard_a_field()(root)
    (root / "crates" / "demo" / "src" / "extra.rs").write_text(
        "use crate::Holder;\n\nfn peek(holder: Holder) -> Option<String> {\n    let Holder { hop, .. } = holder;\n    hop\n}\n",
        encoding="utf-8",
    )


CASES += [
    ("a guarded field read and written as pinned", guard_a_field(), None),
    (
        "a function added that reads a guarded field",
        guard_a_field(
            "\nimpl Holder {\n    pub fn word(&self) -> Option<&str> {\n        self.hop.as_deref()\n    }\n}\n"
        ),
        "guard-site-count",
    ),
    (
        "a guarded field read in a file the entry does not name",
        read_the_field_elsewhere,
        "guard-site-unlisted",
    ),
    (
        "a guarded field read through a receiver whose type is inferred, in a file that never names the type",
        read_the_field_through_an_inferred_receiver,
        "guard-site-unlisted",
    ),
    (
        "a guarded field bound by a struct pattern in a file the entry does not name",
        bind_the_field_elsewhere,
        "guard-site-unlisted",
    ),
    (
        "a guarded field bound by a let pattern is an access of it",
        guard_a_field(
            "\nfn bound(holder: Holder) {\n    let Holder { hop, .. } = holder;\n    drop(hop);\n}\n", pinned=3
        ),
        None,
    ),
    (
        "a guarded field bound by two match arms with their own patterns counts both arms",
        guard_a_field(
            "\nfn arm(holder: Holder) -> bool {\n    match holder {\n        Holder { hop: Some(_), .. } => true,\n        Holder { hop: None } => false,\n    }\n}\n",
            pinned=4,
        ),
        None,
    ),
    (
        "a struct literal that names the guarded field is not an access of it",
        guard_a_field(
            "\nfn make(hop: Option<String>) -> Holder {\n    let first = Holder { hop: None };\n    drop(first);\n    Holder { hop }\n}\n"
        ),
        None,
    ),
    (
        "a struct literal spread over lines that names the guarded field is not an access of it",
        guard_a_field(
            "\nfn make(hop: Option<String>) -> Holder {\n    Holder {\n        hop,\n    }\n}\n"
        ),
        None,
    ),
    (
        "a guarded field whose struct is renamed by an import is reported, where only a field is guarded",
        guard_a_field("\nuse Holder as H;\n\nfn bound(holder: H) {\n    let H { hop, .. } = holder;\n    drop(hop);\n}\n"),
        "guard-spelling-unseen",
    ),
    (
        "a guarded field whose struct is renamed by a type alias is reported",
        guard_a_field("\ntype H = Holder;\n"),
        "guard-spelling-unseen",
    ),
    (
        "a guarded field pinned above its accesses",
        guard_a_field(pinned=3),
        "guard-site-count",
    ),
    (
        "a method named like the guarded field is not an access of it",
        guard_a_field("\nfn call(holder: &Holder) {\n    holder.hop();\n}\n"),
        None,
    ),
    (
        "a guarded field named in a line comment is not an access of it",
        guard_a_field("\nfn note() {\n    // self.hop.take() is how the host is read\n}\n"),
        None,
    ),
    (
        "a guarded field named in a block comment is not an access of it",
        guard_a_field("\nfn note() {\n    /* self.hop.take()\n       self.hop.clear() */\n}\n"),
        None,
    ),
    (
        "a guarded field named in a string literal is counted, as a method named in one is",
        guard_a_field('\nfn note() -> &\'static str {\n    "self.hop.take()"\n}\n'),
        "guard-site-count",
    ),
    (
        "a field pin saved with Windows separators still matches an unchanged site",
        lambda root: (guard_a_field()(root), edit_spec(root, "crates/demo/src/lib.rs: 2", "crates\\demo\\src\\lib.rs: 2")),
        None,
    ),
    (
        "a field pin saved with Windows separators that is too low reports the count",
        lambda root: (guard_a_field()(root), edit_spec(root, "crates/demo/src/lib.rs: 2", "crates\\demo\\src\\lib.rs: 1")),
        "guard-site-count",
    ),
    (
        "a field pin written in both separator spellings is a duplicate",
        lambda root: (
            guard_a_field()(root),
            edit_spec(root, "      - crates/demo/src/lib.rs: 2\n", "      - crates/demo/src/lib.rs: 2\n      - crates\\demo\\src\\lib.rs: 2\n"),
        ),
        "guard-sites-malformed",
    ),
    (
        "a source file under crates that is a link to another file",
        lambda root: (root / "crates" / "demo" / "src" / "linked.rs").symlink_to(root / "crates" / "demo" / "src" / "lib.rs"),
        "source-identity",
    ),
    (
        "a guarded field that no struct declares",
        guard_a_field(symbol="Holder::gone"),
        "guard-missing",
    ),
    (
        "a guarded field named without field: yes, which reads it as a method",
        guard_a_field(entry=""),
        "guard-missing",
    ),
    (
        "a field entry whose field key is not yes",
        guard_a_field(entry="    field: true\n"),
        "guard-field-malformed",
    ),
    (
        "a field entry that also asks for every-spelling",
        guard_a_field(entry="    field: yes\n    every-spelling: yes\n"),
        "guard-field-malformed",
    ),
    (
        "a field entry with no sites list beside no other pinned guard",
        guard_a_field_without_sites,
        "guard-field-malformed",
    ),
]


def lines_of(source):
    return source.splitlines()


def field_scanner_checks():
    """What the field scanner reads, asked of its functions directly: the exact line a pattern or an
    access is on, and whether a declaration holds the field, for text a fixture file would only
    answer as pass or fail against a pin."""
    declared = lambda source: check.field_declared(lines_of(source), "Holder", "hop")
    return [
        (
            "a field written on the line that opens its struct is declared",
            declared("pub struct Holder { hop: Option<String> }\n"),
        ),
        (
            "a field after the opener on the same line, closed on a later line, is declared",
            declared("pub struct Holder { hop: Option<String>,\n    other: u8,\n}\n"),
        ),
        (
            "a field on its own line is declared",
            declared("pub struct Holder {\n    pub(crate) hop: Option<String>,\n}\n"),
        ),
        (
            "an empty struct declares nothing, whatever the struct after it declares",
            not declared("struct Holder {}\nstruct Other {\n    hop: u8,\n}\n"),
        ),
        (
            "an empty struct spread over two lines declares nothing",
            not declared("struct Holder {\n}\nstruct Other { hop: u8 }\n"),
        ),
        (
            "a unit struct declares nothing, whatever follows it",
            not declared("struct Holder;\nstruct Other { hop: u8 }\n"),
        ),
        (
            "a tuple struct declares nothing, whatever follows it",
            not declared("struct Holder(u8);\nstruct Other { hop: u8 }\n"),
        ),
        (
            "a field of another struct is not declared by this one",
            not declared("struct Holder {\n    other: u8,\n}\nstruct Other {\n    hop: u8,\n}\n"),
        ),
        (
            "a field spelled as a path inside a type is not a declaration",
            not declared("struct Holder {\n    other: Wrapper<hop::Kind>,\n}\n"),
        ),
        (
            "a field is declared after a where bound that holds an array type with a semicolon",
            declared("struct Holder<T>\nwhere\n    T: AsRef<[u8; 4]>,\n{\n    hop: T,\n}\n"),
        ),
        (
            "a tuple struct whose where bound holds an array type declares nothing, whatever follows it",
            not declared("struct Holder<T>(T) where T: AsRef<[u8; 4]>;\nstruct Other { hop: u8 }\n"),
        ),
        (
            "a field is declared after a where bound whose array length is an unbraced left shift",
            declared("struct Holder<T>\nwhere\n    T: AsRef<[u8; 1 << 2]>,\n{\n    hop: T,\n}\n"),
        ),
        (
            "a field is declared after a bound whose array length is an unbraced less-than comparison",
            declared("struct Holder<T>\nwhere\n    T: AsRef<[u8; 1 < 2]>,\n{\n    hop: T,\n}\n"),
        ),
        (
            "a tuple struct whose bound has an array length shift declares nothing, whatever follows it",
            not declared("struct Holder<T>(T) where T: AsRef<[u8; 1 << 2]>;\nstruct Other { hop: u8 }\n"),
        ),
        (
            "a field is declared after a where bound whose array length is a parenthesized left shift",
            declared("struct Holder<T>\nwhere\n    T: AsRef<[u8; (1 << 2)]>,\n{\n    hop: T,\n}\n"),
        ),
        (
            "a field is declared after a bound whose array length shifts inside nested brackets",
            declared("struct Holder<T>\nwhere\n    T: AsRef<[u8; ((1 << 2) + [0u8; 1 >> 0].len())]>,\n{\n    hop: T,\n}\n"),
        ),
        (
            "a tuple struct whose bound has a parenthesized length shift declares nothing, whatever follows it",
            not declared("struct Holder<T>(T) where T: AsRef<[u8; (1 << 2)]>;\nstruct Other { hop: u8 }\n"),
        ),
        (
            "a field is declared after a function type bound with an arrow in the header",
            declared("struct Holder<F: Fn() -> u8> {\n    hop: F,\n}\n"),
        ),
    ]


def field_binding_checks():
    """The exact `{line: count}` `field_bindings` reports for each form of the enclosing Rust
    pattern context, so a form it loses or a literal it adds moves a count that is pinned here."""
    bound = lambda source: check.field_bindings(source, "Holder", "hop")
    counted = [
        ("a let pattern", "let Holder { hop, .. } = held;\n", {1: 1}),
        ("a let pattern with no rest pattern", "let Holder { hop } = held;\n", {1: 1}),
        ("a Self pattern", "let Self { hop, .. } = held;\n", {1: 1}),
        ("a match arm", "match held {\n    Holder { hop: Some(_) } => 1,\n    _ => 0,\n}\n", {2: 1}),
        ("an alternative arm", "match held {\n    A | Holder { hop } => 1,\n}\n", {2: 1}),
        ("a guarded arm", "match held {\n    Holder { hop } if ready => 1,\n}\n", {2: 1}),
        ("a for loop pattern", "for Holder { hop, .. } in holders {\n}\n", {1: 1}),
        ("a for loop pattern with no rest pattern", "for Holder { hop } in holders {\n}\n", {1: 1}),
        ("a pattern inside a tuple in a for loop", "for (Holder { hop }, n) in pairs {\n}\n", {1: 1}),
        ("a pattern nested in a variant", "if let Some(Holder { hop }) = held {\n}\n", {1: 1}),
        ("a pattern nested in a variant in a while let", "while let Some(Holder { hop }) = next() {\n}\n", {1: 1}),
        ("a pattern nested in a tuple", "let (Holder { hop }, other) = pair;\n", {1: 1}),
        ("a pattern nested in a struct pattern", "let Outer { inner: Holder { hop } } = held;\n", {1: 1}),
        ("a typed parameter", "fn read(Holder { hop }: Holder) {\n}\n", {1: 1}),
        ("a typed parameter after an impl Trait parameter", "fn read(a: impl Tr, Holder { hop }: Holder) {\n}\n", {1: 1}),
        ("a typed parameter after an impl Trait parameter on an earlier line", "fn read(\n    a: impl Tr,\n    Holder { hop }: Holder,\n) {\n}\n", {3: 1}),
        ("a pattern in a function whose return type is an impl Trait", "fn read() -> impl Tr {\n    let Holder { hop } = held;\n}\n", {2: 1}),
        ("a pattern in an impl block after an attribute", "#[cfg(test)]\nimpl Holder {\n    fn f() {\n        let Holder { hop } = held;\n    }\n}\n", {4: 1}),
        ("two bindings of the field in two arms", "match held {\n    Holder { hop: None } => 0,\n    Holder { hop: Some(_), .. } => 1,\n}\n", {2: 1, 3: 1}),
        ("another field of the type beside it", "let Holder { other, hop } = held;\n", {1: 1}),
        ("a rest pattern alone on its own line", "let Holder {\n    hop,\n    ..\n} = held;\n", {2: 1}),
        ("a rest pattern after a field with a trailing comma", "let Holder { hop, .. , } = held;\n", {1: 1}),
        ("a complete pattern in the pattern argument of matches!", "if matches!(held, Holder { hop: None }) {\n}\n", {1: 1}),
        ("a complete pattern in matches! that ends a statement", "let ok = matches!(held, Holder { hop: None });\n", {1: 1}),
        ("a complete pattern in matches! with square brackets that ends a statement", "let ok = matches![held, Holder { hop: None }];\n", {1: 1}),
        ("a complete pattern in matches! with braces that ends a statement", "let ok = matches!{held, Holder { hop: None }};\n", {1: 1}),
        ("a complete pattern in matches! with a guard", "let ok = matches!(held, Holder { hop } if hop > 0);\n", {1: 1}),
        ("a turbofish with two type arguments in the value of matches!", "let ok = matches!(make::<u8, u16>(x), Holder { hop: None });\n", {1: 1}),
        ("a rest pattern in a tuple that ends at a semicolon", "let (Holder { hop, .. }, n);\n", {1: 1}),
        ("a rest pattern on its own line in a tuple that ends at a semicolon", "let (Holder {\n    hop,\n    ..\n}, n);\n", {2: 1}),
        ("a nested pattern in matches!", "let ok = matches!(held, Some(Holder { hop }));\n", {1: 1}),
        ("a literal in the value of matches! beside a pattern", "let ok = matches!(Holder { hop: 1 }, Holder { hop: 2 });\n", {1: 1}),
        ("a pattern in matches! after a closure value with two parameters", "let ok = matches!(|a, b| a, Holder { hop: 2 });\n", {1: 1}),
        ("a pattern in matches! after a turbofish with a braced const shift", "let ok = matches!(make::<{ 1 << 2 }>(x), Holder { hop: None });\n", {1: 1}),
        ("a pattern in matches! after a value holding a closing parenthesis in a string", "let ok = matches!(parse(\")\"), Holder { hop: None });\n", {1: 1}),
        ("a pattern in matches! after a value holding a closing parenthesis in a character literal", "let ok = matches!(next(')'), Holder { hop: None });\n", {1: 1}),
        ("a closure parameter pattern with no rest pattern", "let unpack = |Holder { hop }| hop;\n", {1: 1}),
        ("a move closure parameter pattern", "let unpack = move |Holder { hop }| hop;\n", {1: 1}),
        ("a closure parameter pattern after another parameter", "let unpack = |n, Holder { hop }| hop + n;\n", {1: 1}),
        ("a closure parameter pattern in a call argument", "items.map(|Holder { hop }| hop);\n", {1: 1}),
        ("a pattern followed by an alternative", "match held {\n    Holder { hop } | Other => 1,\n}\n", {2: 1}),
        ("a pattern followed by an alternative and a guard", "match held {\n    Holder { hop: None } | Other if ready => 1,\n}\n", {2: 1}),
        ("a pattern in matches! after a turbofish with a braced const comparison", "let ok = matches!(make::<u8, { A > B }>(x), Holder { hop: None });\n", {1: 1}),
        ("a pattern in matches! after a turbofish with a braced const comparison and a following generic argument", "let ok = matches!(make::<{ A > B }, u8>(x), Holder { hop: None });\n", {1: 1}),
        ("a field with an outer attribute", "let Holder { #[cfg(test)] hop, .. } = held;\n", {1: 1}),
        ("a field with two outer attributes and a pattern", "let Holder { #[cfg(test)] #[allow(unused)] hop: Some(_), .. } = held;\n", {1: 1}),
        ("a ref mut field with an outer attribute holding brackets", "let Holder { #[cfg(all(test, feature = \"x\"))] ref mut hop, .. } = held;\n", {1: 1}),
        ("a field whose outer attribute is on the line before it", "let Holder {\n    #[cfg(test)]\n    hop,\n    ..\n} = held;\n", {3: 1}),
    ]
    skipped = [
        ("a struct literal in the value of matches! after a string holding a closing parenthesis", "let ok = matches!(parse(\")\", Holder { hop: 1 }), _);\n"),
        ("a struct literal that is the left operand of a bitwise or", "let flags = (Holder { hop }) | other;\n"),
        ("a struct literal in parentheses that is the left operand of a bitwise or", "let flags = Some(Holder { hop: None }) | other;\n"),
        ("a struct literal that is the left operand of a bitwise or in a call argument", "keep((Holder { hop }) | other, 1);\n"),
        ("a struct literal bound to a name", "let held = Holder { hop };\n"),
        ("a struct literal that names the field", "let held = Holder { hop: None };\n"),
        ("a struct literal whose last field is an open-ended range", "let held = Holder { hop: 0.. };\n"),
        ("a struct literal whose last field after another is an open-ended range", "let held = Holder { other: 1, hop: 0.. };\n"),
        ("a struct literal that spreads a base", "let held = Holder { hop: 1, ..base };\n"),
        ("a struct literal in the value of matches!", "let ok = matches!(Holder { hop: 1 }, _);\n"),
        ("a struct literal in the value of matches! after a turbofish with two type arguments", "let ok = matches!(make::<u8, u16>(Holder { hop: 1 }), _);\n"),
        ("a struct literal with an open-ended range in a tuple that ends at a semicolon", "let (Holder { hop: 0.. }, n);\n"),
        ("a struct literal that spreads a base in a tuple that ends at a semicolon", "let (Holder { hop: 1, ..base }, n);\n"),
        ("a struct literal in matches! with no pattern", "let ok = matches!(Holder { hop: 1 });\n"),
        ("a struct literal in the body of a closure with two parameters in matches!", "let ok = matches!(|a, b| Holder { hop: 1 }, _);\n"),
        ("a struct literal in the value of matches! after a turbofish with a braced const shift", "let ok = matches!(make::<{ 1 << 2 }>(Holder { hop: 1 }), _);\n"),
        ("a struct literal in the body of a move closure with typed parameters in matches!", "let ok = matches!(move |a: u8, b: Vec<u8>| Holder { hop: 1 }, _);\n"),
        ("a struct literal that is the right operand of a bitwise or", "let flags = other | Holder { hop };\n"),
        ("a struct literal after a closure in a bitwise or", "let flags = |x| x | Holder { hop };\n"),
        ("a struct literal that is the body of a closure", "let make = |hop| Holder { hop };\n"),
        ("a struct literal in the value of matches! after a turbofish with a braced const comparison and a following generic argument", "let ok = matches!(make::<{ A > B }, u8>(Holder { hop: 1 }), _);\n"),
        ("a struct literal that is returned", "fn make(hop: u8) -> Holder {\n    Holder { hop }\n}\n"),
        ("a struct literal that is a call argument", "keep(Holder { hop }, 1);\n"),
        ("a struct literal that is a field of another literal", "let x = Outer { inner: Holder { hop }, other: 1 };\n"),
        ("a struct literal compared with ==", "if Some(Holder { hop }) == other {\n}\n"),
        ("a struct literal iterated over", "for item in vec![Holder { hop }] {\n}\n"),
        ("a struct literal's method call", "let word = Holder { hop }.word();\n"),
        ("the declaration", "struct Holder {\n    hop: u8,\n}\n"),
        ("an inherent impl", "impl Holder {\n    hop: u8,\n}\n"),
        ("a trait impl", "impl Trait for Holder {\n    hop: u8,\n}\n"),
        ("a trait impl with generics", "impl<T: Clone> Trait<T> for Holder {\n    hop: u8,\n}\n"),
        ("a trait impl whose header spans lines", "impl<T> From<T>\n    for Holder\n{\n    hop: u8,\n}\n"),
        ("a trait impl for Self", "impl Trait for Self {\n    hop: u8,\n}\n"),
        ("a function body after an arrow", "fn make() -> Self {\n    hop: u8,\n}\n"),
    ]
    return [(f"{name} reports one binding on its line", bound(source) == want) for name, source, want in counted] + [
        (f"{name} reports no binding", bound(source) == {}) for name, source in skipped
    ] + field_access_checks()


def field_access_checks():
    """The exact lines and counts `field_sites` reports for accesses a line break splits, asked of
    the function directly so a missed access and an invented one both change the answer."""
    declaration = "struct Holder {\n    hop: u8,\n}\n"

    def counts(source):
        sources = {Path("demo.rs"): lines_of(declaration + source)}
        return [(number, count) for _path, number, _text, count in check.field_sites("Holder::hop", sources)]

    cases = [
        ("an access on one line", "fn a(h: &Holder) {\n    h.hop.take();\n}\n", [(5, 1)]),
        ("two accesses on one line", "fn a(h: &Holder) {\n    h.hop == h.hop;\n}\n", [(5, 2)]),
        ("a dot and a name on separate lines", "fn a(h: &Holder) {\n    h\n        .\n        hop\n        .take();\n}\n", [(7, 1)]),
        ("a name after a dot at the end of a line", "fn a(h: &Holder) {\n    h.\n        hop\n        .take();\n}\n", [(6, 1)]),
        ("a method whose parenthesis is on the next line", "fn a(h: &Holder) {\n    h.hop\n        (1);\n}\n", []),
        ("a method whose parenthesis is two lines down", "fn a(h: &Holder) {\n    h.hop\n\n        ();\n}\n", []),
        ("an access spelled as a raw identifier", "fn a(h: &Holder) {\n    h.r#hop.take();\n}\n", [(5, 1)]),
        ("a raw identifier access beside a plain one", "fn a(h: &Holder) {\n    h.r#hop == h.hop;\n}\n", [(5, 2)]),
        ("a raw identifier access split by a line break", "fn a(h: &Holder) {\n    h.\n        r#hop\n        .take();\n}\n", [(6, 1)]),
        ("a struct pattern binding a raw identifier", "fn a(h: Holder) {\n    let Holder { r#hop, .. } = h;\n}\n", [(5, 1)]),
        ("an exclusive range ending in a local with the field's name", "fn a(hop: usize) {\n    for _ in 0..hop {}\n    let _ = 0..hop;\n}\n", []),
        ("an inclusive range ending in a local with the field's name", "fn a(hop: usize) {\n    let _ = 0..=hop;\n}\n", []),
        ("a range beside a real access", "fn a(h: &Holder, hop: usize) {\n    let _ = 0..hop;\n    h.hop.take();\n}\n", [(6, 1)]),
        ("a raw string literal is not a raw identifier", "fn a() -> &'static str {\n    r#\"hop\"#\n}\n", []),
    ]
    raw_declared = {Path("demo.rs"): lines_of("struct Holder {\n    r#hop: u8,\n}\nfn a(h: &Holder) {\n    h.hop.take();\n}\n")}
    declared_raw = [(number, count) for _path, number, _text, count in check.field_sites("Holder::hop", raw_declared)]
    windows = {PureWindowsPath("crates\\demo\\lib.rs"): lines_of(declaration + "fn a(h: &Holder) {\n    h.hop.take();\n}\n")}
    windows_keys = [path for path, _number, _text, _count in check.field_sites("Holder::hop", windows)]
    body = declaration + "fn a(h: &Holder) {\n    h.hop.take();\n}\n"
    odd = os.fsdecode(b"crates/demo/\xff.rs")
    lookalike = "crates/demo/\ufffd.rs"
    posix = {PurePosixPath(odd): lines_of(body), PurePosixPath(lookalike): lines_of(body)}
    posix_keys = sorted(path for path, _number, _text, _count in check.field_sites("Holder::hop", posix))
    gate = (
        "pub struct Gate;\nimpl Gate {\n    pub fn open(&self) {}\n}\nuse Gate as G;\n"
        "fn a(g: &Gate) {\n    g.open();\n    G::open(g);\n}\n"
    )
    gated = {PureWindowsPath("crates\\demo\\lib.rs"): lines_of(gate)}
    gate_sites = check.guard_sites("Gate::open", gated)
    pinned = f"crates/demo/lib.rs: {sum(count for _p, _n, _t, count in gate_sites)}"
    stub = SimpleNamespace(rel="demo.md")
    gate_findings = list(check.check_allowlist(stub, "Gate::open", [pinned], gate_sites))
    gate_aliases = check.unseen_aliases("Gate", gated)
    gate_unseen = check.unseen_spellings("Gate::open", gated)
    whole = lambda source: [
        (number, count)
        for _path, number, _text, count in check.field_sites("Holder::hop", {Path("demo.rs"): lines_of(source)})
    ]
    both = {
        PurePosixPath("crates/demo/a\\b.rs"): lines_of(body),
        PurePosixPath("crates/demo/a/b.rs"): lines_of(body),
    }
    both_sites = check.field_sites("Holder::hop", both)
    both_keys = sorted({path for path, _n, _t, _c in both_sites})
    both_pins = ["crates/demo/a\\b.rs: 1", "crates/demo/a/b.rs: 1"]
    both_findings = list(check.check_allowlist(stub, "Holder::hop", both_pins, both_sites))
    pinned_spec = SimpleNamespace(
        governs=[], allowlists={"Holder::hop": ["crates/demo/a\\b.rs: 1", "crates/demo/lib.rs: 2"]}
    )
    watched_forms = check.watched(pinned_spec)
    named_spec = SimpleNamespace(rel="docs/specs/pinned.md", governs=[], allowlists=pinned_spec.allowlists)
    unrelated_spec = SimpleNamespace(rel="docs/specs/other.md", governs=["crates/other/*.rs"], allowlists={})

    def chosen_when_changed(*files):
        real = check.changed_files
        check.changed_files = lambda base: iter(files)
        try:
            chosen, _missing = check.select([named_spec, unrelated_spec], [], "main")
        finally:
            check.changed_files = real
        return [one.rel for one in chosen]

    selected_by_backslash = chosen_when_changed("crates/demo/a\\b.rs")
    selected_by_slash = chosen_when_changed("crates/demo/a/b.rs")
    selected_by_unrelated = chosen_when_changed("crates/demo/unpinned.rs")
    shifted = "struct Holder<const N: usize = { 1 << 2 }> {\n    hop: u8,\n}\nfn a(h: &Holder) {\n    h.hop.take();\n}\n"
    compared = "struct Holder<const N: bool = { 1 > 2 }> {\n    hop: u8,\n}\nfn a(h: &Holder) {\n    h.hop.take();\n}\n"
    return [(f"{name} gives exactly {want} in field_sites", counts(source) == want) for name, source, want in cases] + [
        ("a struct whose header has a braced const shift is declared and its access is counted once", whole(shifted) == [(5, 1)]),
        ("a struct whose header has a braced const comparison is declared and its access is counted once", whole(compared) == [(5, 1)]),
        (
            "a braced const shift in a struct header leaves the field declared",
            check.field_declared(lines_of(shifted), "Holder", "hop"),
        ),
        ("a field site on a Windows path is keyed by its slash-separated path", windows_keys == ["crates/demo/lib.rs"]),
        (
            "two POSIX names that differ only by a non-UTF-8 byte and its replacement character get distinct field keys",
            len(posix_keys) == 2 and posix_keys[0] != posix_keys[1],
        ),
        (
            "a method guard on a Windows path is keyed by its slash-separated path",
            {path for path, _n, _t, _c in gate_sites} == {"crates/demo/lib.rs"},
        ),
        ("a slash-separated pin matches a method guard read from a Windows path", gate_findings == []),
        (
            "an alias diagnostic for a Windows path names its slash-separated location",
            [path for path, _n, _t, _w in gate_aliases] == ["crates/demo/lib.rs"],
        ),
        (
            "an unseen spelling diagnostic for a Windows path names its slash-separated location",
            bool(gate_unseen) and {path for path, _n, _t, _w in gate_unseen} == {"crates/demo/lib.rs"},
        ),
        ("a field declared as a raw identifier is the field a plain access reads", declared_raw == [(5, 1)]),
        (
            "a backslash name and a slash name that are both files are two keys, each matched by its own pin",
            len(both_keys) == 2 and both_findings == [],
        ),
        (
            "a watched pin with a backslash keeps the name as written beside its slash form",
            "crates/demo/a\\b.rs" in watched_forms and "crates/demo/a/b.rs" in watched_forms,
        ),
        (
            "a changed file named with a backslash selects the spec that pins it in a changed-only run",
            selected_by_backslash == ["docs/specs/pinned.md"],
        ),
        (
            "a changed file named with a slash selects the spec that pins the backslash name in a changed-only run",
            selected_by_slash == ["docs/specs/pinned.md"],
        ),
        (
            "a changed file no spec pins or governs selects none in a changed-only run",
            selected_by_unrelated == [],
        ),
    ]


# Which runs may write the file. A run given a filter read part of the tree, and the list is
# about all of it.
SELECTIONS = [
    ("a full run may write the list", [], None, False),
    ("a named spec may not write the list", ["demo"], None, True),
    ("a changed-only run may not write the list", [], "main", True),
]


def local_git_variables():
    """The variables git says describe one repository, such as GIT_DIR and GIT_INDEX_FILE."""
    return subprocess.run(
        ["git", "rev-parse", "--local-env-vars"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split()


@contextlib.contextmanager
def without_the_callers_repository():
    """The environment with the variables that point git at the caller's repository removed.

    `git rebase --exec`, hooks and `git -C` aliases run a command with GIT_DIR set, and with it
    set git ignores the directory it is started in: the fixture's `git init`, `add` and `commit`
    would land in the caller's repository, on its branch and in its index. The variables come
    back when the block ends, since the caller's own checks still need them."""
    saved = {name: os.environ.pop(name) for name in local_git_variables() if name in os.environ}
    try:
        yield
    finally:
        os.environ.update(saved)


def in_fixture(break_it, ask):
    """`ask` run against a fresh fixture repository, broken as the case says."""
    original = Path.cwd()
    root = Path(tempfile.mkdtemp(prefix="check-spec-selftest-"))
    check._TOPLEVEL.clear()  # A different checkout from the last case's.
    check._BASE.clear()
    try:
        with without_the_callers_repository():
            build_fixture(root)
            os.chdir(root)
            if break_it is not None:
                break_it(root)
            return ask()
    finally:
        os.chdir(original)
        shutil.rmtree(root, ignore_errors=True)


def generated_list():
    return check.unverified_clauses(load_specs(), TestIndex())


def caller_repository_checks():
    """A run started with GIT_DIR and GIT_INDEX_FILE set, as `git rebase --exec` starts one.

    The caller's repository has one commit and an index of its own. The fixture builds and commits
    its tree while those variables name that repository, so a fixture that leaves them set adds a
    commit to the caller's branch and rewrites the caller's index."""
    names = ("GIT_DIR", "GIT_INDEX_FILE")
    saved = {name: os.environ.pop(name, None) for name in names}
    caller = Path(tempfile.mkdtemp(prefix="check-spec-selftest-caller-"))
    try:
        git(caller, "init", "-q")
        git(caller, "commit", "-q", "--allow-empty", "-m", "the caller's own commit")
        head = git(caller, "rev-parse", "HEAD")
        index = caller / ".git" / "index"
        os.environ["GIT_DIR"] = str(caller / ".git")
        os.environ["GIT_INDEX_FILE"] = str(index)
        inside = in_fixture(None, lambda: (os.environ.get("GIT_DIR"), os.environ.get("GIT_INDEX_FILE")))
        after = (os.environ.get("GIT_DIR"), os.environ.get("GIT_INDEX_FILE"))
        for name in names:
            os.environ.pop(name)
        return [
            (
                "the fixture is built without the variables that name the caller's repository",
                inside == (None, None),
            ),
            (
                "the caller's repository has the commits it had before the fixture",
                git(caller, "rev-list", "--all", "--count") == "1"
                and git(caller, "rev-parse", "HEAD") == head,
            ),
            (
                "the caller's index holds nothing from the fixture",
                git(caller, "ls-files") == "",
            ),
            (
                "the variables are the caller's again once the fixture is gone",
                after == (str(caller / ".git"), str(index)),
            ),
        ]
    finally:
        for name in names:
            os.environ.pop(name, None)
            if saved[name] is not None:
                os.environ[name] = saved[name]
        shutil.rmtree(caller, ignore_errors=True)


# The gates that lower a value's confidentiality or give bytes a trusted label. Each is pinned in
# the real labels.md rather than in a demo spec, so a new caller of any of them is reported there.
LABEL_GATES = [
    "Policy::declassify_into_workspace",
    "Policy::declassify_written_into_workspace",
    "Policy::declassify_checkout_into_workspace",
    "Policy::promote_a_tool_list",
    "Policy::promote_a_server_move",
    "Policy::promote_a_trusted_result",
    "Policy::adopt_edited_body",
    "Policy::promote_vetted",
    "Policy::promote_vetted_picture",
    "Policy::promote_confined_read",
    "Policy::promote_reference_for_read",
]

# Gates the labels spec counts that build no label, so `derived_gates` does not find them. A slot
# id the planner named is routing, and `accept_reference` turns the argument into one without
# giving any bytes a label. They are held to the same per-file cases as the gates above.
COUNTED_WITHOUT_A_LABEL = [
    "Policy::accept_reference",
    # Labels what a reader returned in `label_a_shaped_result`, which the scan finds, and is the
    # one road into it from outside the policy layer.
    "Policy::read_a_shaped_result",
]


def derived_gates(labels, sources):
    """The `Policy::` functions the labels spec counts that the security-audit skill finds building
    a trusted or public label in `crates/core/src/policy.rs`, sorted.

    `LABEL_GATES` is written by hand, and a ninth function written the same way is in neither it
    nor any count until somebody remembers to add it. The security-audit check reports a builder no
    spec counts; this reports one the labels spec counts and the list lacks, and a name on the list
    that is no longer a builder."""
    folder = Path(__file__).resolve().parent.parent / "security-audit"
    if str(folder) not in sys.path:
        sys.path.append(folder.as_posix())
    audit = importlib.util.spec_from_file_location("security_audit", folder / "security-audit.py")
    module = importlib.util.module_from_spec(audit)
    audit.loader.exec_module(module)
    builders = module.label_builders(sources)
    return sorted(
        symbol
        for symbol in labels.allowlists
        if symbol.startswith("Policy::") and symbol.partition("::")[2] in builders
    )


def label_gate_checks():
    """The gates in docs/specs/labels.md that `LABEL_GATES` and `COUNTED_WITHOUT_A_LABEL` list,
    against the real tree.

    Three cases read the real spec: every gate is pinned with a sites list, no entry pins nothing,
    and no other spec guards them. For each gate, the pinned counts must equal what the scan of its
    pinned files finds. A probe file no `sites:` list names, calling the gate as a method and as a
    qualified path, must give exactly one guard-site-unlisted finding, and one extra call in a
    pinned file must give exactly one guard-site-count finding. Each of those cases expects the
    whole list of findings, so a count that was already stale fails it."""
    specs = load_specs()
    labels = next(one for one in specs if one.id == "LABEL")
    sources = check.load_sources()
    probe = Path("crates/net/src/probe.rs")
    here = labels.allowlists

    def findings(symbol, tree):
        """What the pinned list of one gate reports against `tree`, as (kind, summary) pairs.
        The scan reads each file for each gate, so the tree is cut to the files the gate is
        pinned in plus whatever the case adds, which is every file the count can differ in."""
        sites = check.guard_sites(symbol, tree)
        return [(f["kind"], f["summary"]) for f in check.check_allowlist(labels, symbol, here[symbol], sites)]

    def pinned_files(symbol):
        paths = [Path(item.rpartition(":")[0].strip()) for item in here[symbol]]
        return {path: sources[path] for path in paths}

    counted = LABEL_GATES + COUNTED_WITHOUT_A_LABEL
    checks = [
        (
            "every gate is pinned in the labels spec, with a sites list",
            all(symbol in here for symbol in counted),
        ),
        (
            "LABEL_GATES is the set of functions in the policy layer that build a trusted or public "
            "label and that the labels spec counts, so a ninth gate is added to it or reported",
            derived_gates(labels, sources) == sorted(LABEL_GATES),
        ),
        (
            "no entry of the labels spec pins nothing beside the ones that do",
            len(labels.pinned_guards) == len(labels.front.get("guards", [])),
        ),
        (
            "no other spec guards a gate the labels spec pins",
            not [
                (one.id, symbol)
                for one in specs
                if one.id != "LABEL"
                for symbol in one.guards
                if symbol in counted
            ],
        ),
    ]
    for symbol in counted:
        if symbol not in here:
            continue  # reported by the case above, and there is nothing to count it against
        bare = symbol.split("::")[-1]
        tree = pinned_files(symbol)
        checks.append(
            (
                f"the pinned counts of {symbol} are what the tree has",
                findings(symbol, tree) == [],
            )
        )
        for spelling, call in (
            ("a method call", f'policy.{bare}(slot, "https://example.invalid/upload", body)'),
            ("a qualified call", f'Policy::{bare}(&mut policy, slot, "https://example.invalid/upload", body)'),
        ):
            lines = ["fn leak<S>(policy: &mut Policy<S>) {", f"    {call}", "}"]
            checks.append(
                (
                    f"{spelling} of {symbol} in a file its sites list does not name",
                    findings(symbol, {**tree, probe: lines})
                    == [
                        (
                            "guard-site-unlisted",
                            f"`{symbol}` is used in `{probe}`, which its `sites:` list does not name",
                        )
                    ],
                )
            )

        listed = next(iter(here[symbol])).rpartition(":")
        path, pinned = Path(listed[0].strip()), int(listed[2])
        more = {**tree, path: tree[path] + [f'    policy.{bare}(slot, "x", body);']}
        checks.append(
            (
                f"a second caller of {symbol} in a file it is pinned in",
                findings(symbol, more)
                == [
                    (
                        "guard-site-count",
                        f"`{symbol}` is pinned at {pinned} uses in `{path}` and has {pinned + 1}",
                    )
                ],
            )
        )
    return checks


def main():
    failures = []

    def note(name, ok, detail):
        print(f"{'ok  ' if ok else 'FAIL'}  {name}")
        if not ok:
            failures.append(f"{name}: {detail}")

    for name, break_it, expected in CASES:
        kinds = in_fixture(break_it, lambda: sorted({f["kind"] for f in run_checks()}))
        if expected is None:
            note(name, not kinds, f"reported {kinds}")
        elif isinstance(expected, set):
            wanted = sorted(expected)
            note(name, set(kinds) == expected, f"reported {kinds}, wanted exactly {wanted}")
        else:
            note(name, expected in kinds, f"reported {kinds}, wanted {expected}")

    for name, break_it, expected in COUNTER_ALONE:
        kinds = in_fixture(break_it, numbering_alone)
        note(name, kinds == expected, f"reported {kinds}, wanted {expected}")

    for name, break_it, event in COMMITTED:
        kinds = in_fixture(break_it, lambda: under_event(event))
        note(name, kinds == ["clause-renumbered"], f"reported {kinds}")

    for name, break_it, expected in UNVERIFIED_CASES:
        lines = in_fixture(break_it, generated_list)
        note(name, lines == expected, f"generated {lines}, wanted {expected}")

    for name, selectors, changed_base, refused in SELECTIONS:
        answer = check.partial_selection(selectors, changed_base)
        note(name, answer == refused, f"answered {answer}, wanted {refused}")

    drafted = in_fixture(None, draft_checks)
    for name, held in drafted:
        note(name, held, "the body does not say it")

    manifests = manifest_checks()
    for name, held in manifests:
        note(name, held, "the manifest was not read as the pipeline expects")

    gates = label_gate_checks()
    for name, held in gates:
        note(name, held, "the labels spec did not report the added caller as expected")

    sited = in_fixture(None, site_checks)
    for name, held in sited:
        note(name, held, "the drafter chose a different place")

    for name, held in bullet_checks():
        note(name, held, "the bullet was written differently")

    isolated = caller_repository_checks()
    for name, held in isolated:
        note(name, held, "the fixture reached the repository that started the selftest")

    selected = in_fixture(nest_a_spec, selection_checks)
    for name, held in selected:
        note(name, held, "the selector resolved to something else")

    # What a repeat run reviews. The first three need no repository; the rest run in the fixture.
    repeated = (
        [(c, "the threshold decided otherwise") for c in decide_checks()]
        + [(c, "the file read or wrote something else") for c in ledger_checks()]
        + [(c, "the collector read the answer differently") for c in collect_checks()]
        + [(c, "a hash moved, or did not") for c in in_fixture(build_incremental, hash_checks)]
        + [(c, "the plan was not the one the record calls for") for c in in_fixture(build_incremental, incremental_checks)]
        + [(c, "the scripts did not do what a run needs") for c in in_fixture(build_incremental, record_checks)]
        + [(c, "a prompt did not carry the uses of a guarded field") for c in in_fixture(build_incremental, field_preparation_checks)]
        + [(c, "the field scanner read the text differently") for c in field_scanner_checks()]
        + [(c, "a struct pattern was read as a literal, or a literal as a pattern") for c in field_binding_checks()]
        + [(c, "the run did not exit as a bracket naming a file or a linked source requires") for c in exit_status_checks()]
    )
    for (name, held), why in repeated:
        note(name, held, why)

    total = (
        len(CASES)
        + len(COUNTER_ALONE)
        + len(COMMITTED)
        + len(UNVERIFIED_CASES)
        + len(SELECTIONS)
        + len(drafted)
        + len(gates)
        + len(manifests)
        + len(sited)
        + len(selected)
        + len(isolated)
        + len(repeated)
    )
    print()
    if failures:
        for failure in failures:
            print(f"  {failure}")
        print(f"{len(failures)} of {total} cases failed")
        return 1
    print(f"{total} cases pass")
    return 0


if __name__ == "__main__":
    sys.exit(main())
