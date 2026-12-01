#!/usr/bin/env python3
"""Holds every function that judges a path against the credential locations to the persistence
locations as well, or to an exception that names an issue.

A directory, socket or request a person or a model names is judged against the places a stage is
refused ([SANDBOX-18](docs/specs/sandboxing.md)): the credential locations of the base's table and
the persistence locations (shell startup files, `~/Library/LaunchAgents`, `~/.config/autostart`,
the link-handler files). Several functions make that judgement, each with its own call. When one
of them tests the credential locations and not the persistence locations, a name that leads to a
persistence location is accepted there and refused by the others. That is how a remembered
`/reach <dir> write` grant that was relinked to `~/.config/autostart` was accepted while
`request_path` refused the same place (brave/bravebot#4821).

This script reads every non-test function under `crates/` and fails for:

1. A function that calls a credential predicate (`inside_a_credential_location`,
   `inside_a_credential_location_for`, `outside_every_credential_location`,
   `credential_spellings`, `credential_spellings_for`, `credential_rows`) and calls no persistence
   predicate (`inside_a_persistence_location`, `persistence_locations`, `persistence_spellings`,
   `clear_of_every_refused_location`, which tests both), unless `EXCEPTIONS` lists it.
2. An entry of `EXCEPTIONS` whose function no longer has that shape, so the entry is removed when
   the function is fixed and the table does not outlast the defect.
3. An entry of `EXCEPTIONS` whose reason names no issue (`#1234`) and does not say the function
   judges a read. A refusal of persistence locations is a refusal of writes, so a function that
   decides what a stage may read, or only which text to show, has nothing to add.

It cannot tell that a function with both calls tests the same path with both, or that a judge
whose name this script does not know exists. The judges are found by the predicates they call, so
a new judge that uses neither family is not seen. PATH-009 in docs/best-practices/paths.md asks a
reviewer for what this cannot read.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATES = ROOT / "crates"

CREDENTIAL = (
    "inside_a_credential_location",
    "inside_a_credential_location_for",
    "outside_every_credential_location",
    "credential_spellings",
    "credential_spellings_for",
    "credential_rows",
)
PERSISTENCE = (
    "inside_a_persistence_location",
    "persistence_locations",
    "persistence_spellings",
    "clear_of_every_refused_location",
)

# Functions that test a credential location and no persistence location, each with the reason.
# A reason names the issue that tracks the difference, or says the function judges a read. An entry
# is removed when its function is fixed: this script fails for one that is no longer flagged.
EXCEPTIONS = {
    ("crates/sandbox/src/scope.rs", "judged_directory"): (
        "a remembered /reach write grant is judged by name here and persistence locations are "
        "not refused (#4821)"
    ),
    ("crates/agent/src/confine.rs", "reads_of"): (
        "judges a read: it lists directories a stage may read, and a write refusal has nothing "
        "to add"
    ),
    ("crates/agent/src/workspace/reach.rs", "admit_resolved_directory"): (
        "/add-dir, --add-dir and a settings reference accept a persistence location as a "
        "directory a stage may write (#4822)"
    ),
    ("crates/agent/src/workspace/resolve.rs", "remedy_outside"): (
        "judges a read: it only chooses which remedy the refusal text offers, and the directory "
        "a person then opens is judged by admit_resolved_directory"
    ),
}

FUNCTION = re.compile(
    r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+(\w+)"
)
TESTS_MODULE = re.compile(
    r"^#\[cfg\(\s*(?:test|all\(\s*test\b[^\]]*)\)\s*\]\s*(?:#\[[^\]]*\]\s*)*mod\s+\w+\s*\{",
    re.MULTILINE,
)
ISSUE = re.compile(r"#\d+")


def is_test_path(path):
    """Whether a path under crates/ holds only test code."""
    parts = path.split("/")
    return (
        "tests" in parts
        or "test-support" in parts
        or parts[-1] in ("tests.rs", "testutil.rs")
        or parts[-1].endswith("_tests.rs")
    )


def production_text(text):
    """The text before an inline test module, or all of it where there is none."""
    found = TESTS_MODULE.search(text)
    return text[: found.start()] if found else text


def functions(lines):
    """Each function of a rustfmt-formatted file as (name, first line, last line), from 0.

    A function ends at the first later line that is a closing brace at its own indentation.
    """
    found = []
    for number, line in enumerate(lines):
        start = FUNCTION.match(line)
        if not start:
            continue
        indent = start.group(1)
        end = next(
            (later for later in range(number, len(lines)) if lines[later] == indent + "}"),
            number,
        )
        found.append((start.group(2), number, end))
    return found


def calls_in(line, names):
    """The names of `names` that `line` calls, ignoring a comment line and a definition."""
    if line.lstrip().startswith("//") or FUNCTION.match(line):
        return set()
    return {name for name in names if re.search(r"(?<![\w])" + name + r"\s*\(", line)}


def flagged(text):
    """The functions of `text` that call a credential predicate and no persistence predicate,
    as {name: (first line, credential predicates it calls)}, line numbers from 1."""
    lines = production_text(text).splitlines()
    spans = functions(lines)
    credential = {}
    persistence = set()
    for number, line in enumerate(lines):
        mine = calls_in(line, CREDENTIAL)
        theirs = calls_in(line, PERSISTENCE)
        if not mine and not theirs:
            continue
        # The innermost function that holds the line.
        holders = [span for span in spans if span[1] <= number <= span[2]]
        if not holders:
            continue
        name, start, _ = max(holders, key=lambda span: span[1])
        if mine:
            credential.setdefault((name, start), set()).update(mine)
        if theirs:
            persistence.add((name, start))
    return {
        name: (start + 1, sorted(predicates))
        for (name, start), predicates in credential.items()
        if (name, start) not in persistence
        # A predicate's own definition reads the table it is named for.
        and name not in CREDENTIAL
    }


def complaints(sources, exceptions):
    """Every way the functions in `sources` ({path: text}) and `exceptions` disagree."""
    found = []
    seen = set()
    for path, text in sorted(sources.items()):
        for name, (line, predicates) in flagged(text).items():
            key = (path, name)
            seen.add(key)
            if key not in exceptions:
                found.append(
                    f"{path}:{line}: {name} calls {', '.join(predicates)} and no persistence "
                    "predicate, so a name that leads to a persistence location is accepted "
                    "here and refused by judged_request. Call clear_of_every_refused_location "
                    "or inside_a_persistence_location, or add the function to EXCEPTIONS in "
                    "contrib/check-refused-locations.py with the issue that tracks it "
                    "(PATH-009, GAP-001)."
                )
    for (path, name), reason in sorted(exceptions.items()):
        if (path, name) not in seen:
            found.append(
                f"EXCEPTIONS names {name} in {path}, which no longer calls a credential "
                "predicate without a persistence one. Remove the entry."
            )
        if not ISSUE.search(reason) and "judges a read" not in reason:
            found.append(
                f"EXCEPTIONS gives {name} in {path} a reason that names no issue and does not "
                "say the function judges a read."
            )
    return found


def load_sources():
    """The production Rust files under crates/, by path relative to the root."""
    sources = {}
    for path in sorted(CRATES.rglob("*.rs")):
        label = path.relative_to(ROOT).as_posix()
        if is_test_path(label):
            continue
        sources[label] = path.read_text(encoding="utf-8", errors="replace")
    return sources


JUDGE = """\
pub fn judged_one(path: &Path, home: &Path) -> bool {
    !inside_a_credential_location(path, home, None)
}

pub fn judged_both(path: &Path, home: &Path) -> bool {
    !inside_a_credential_location(path, home, None) && !inside_a_persistence_location(path, home)
}

pub fn judged_together(path: &Path, home: &Path) -> bool {
    clear_of_every_refused_location(path, home, None)
}

pub fn judged_in_a_closure(paths: &[PathBuf], home: &Path) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|path| !inside_a_credential_location(path, home, None))
        .cloned()
        .collect()
}

pub fn inside_a_credential_location(path: &Path, home: &Path, moved: Option<&Path>) -> bool {
    inside_a_credential_location_for(path, home, moved, true)
}

// judged_in_a_comment calls inside_a_credential_location(path) in a comment only.
pub fn judged_in_a_comment() {}

#[cfg(test)]
mod tests {
    fn a_test() {
        inside_a_credential_location(path, home, None);
    }
}
"""


def selftest():
    """Check the script against text that holds each shape, and fail on a shape it misses."""
    failures = []

    def expect(label, actual, wanted):
        if actual != wanted:
            failures.append(f"{label}: wanted {wanted!r}, got {actual!r}")

    found = flagged(JUDGE)
    expect(
        "functions flagged",
        sorted(found),
        ["judged_in_a_closure", "judged_one"],
    )
    expect("a test module is not read", "a_test" in found, False)
    expect("a definition is not flagged", "inside_a_credential_location" in found, False)
    expect("a comment is not a call", "judged_in_a_comment" in found, False)
    expect("the line is reported from 1", found["judged_one"][0], 1)

    path = "crates/sandbox/src/example.rs"
    expect("an unlisted function is reported", len(complaints({path: JUDGE}, {})), 2)
    listed = {
        (path, "judged_one"): "tracked by #4821",
        (path, "judged_in_a_closure"): "judges a read: the rows are only read",
    }
    expect("listed functions pass", complaints({path: JUDGE}, listed), [])
    stale = {**listed, (path, "judged_both"): "tracked by #1"}
    expect("an entry for a fixed function is reported", len(complaints({path: JUDGE}, stale)), 1)
    bare = {**listed, (path, "judged_one"): "later"}
    expect("a reason with no issue is reported", len(complaints({path: JUDGE}, bare)), 1)
    expect("an empty file reports nothing", complaints({path: ""}, {}), [])

    for label, wanted in [
        ("crates/agent/src/confine/tests.rs", True),
        ("crates/sandbox/tests/windows.rs", True),
        ("crates/sandbox/test-support/scratch_root.rs", True),
        ("crates/sandbox/src/scope.rs", False),
    ]:
        expect(f"is_test_path {label}", is_test_path(label), wanted)

    if failures:
        print("check-refused-locations --selftest failed:")
        for failure in failures:
            print(f"  {failure}")
        return 1
    print("check-refused-locations --selftest: ok")
    return 0


def main(arguments):
    if arguments == ["--selftest"]:
        return selftest()
    if arguments:
        print("usage: check-refused-locations.py [--selftest]", file=sys.stderr)
        return 2
    sources = load_sources()
    if not any(
        "inside_a_credential_location" in text for text in sources.values()
    ) or not any("inside_a_persistence_location" in text for text in sources.values()):
        print(
            "check-refused-locations: no predicate was found under crates/. If they moved, "
            "teach contrib/check-refused-locations.py.",
            file=sys.stderr,
        )
        return 1
    found = complaints(sources, EXCEPTIONS)
    for complaint in found:
        print(complaint)
    if found:
        return 1
    print(
        f"check-refused-locations: {len(sources)} files read, "
        f"{len(EXCEPTIONS)} functions listed as exceptions"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
