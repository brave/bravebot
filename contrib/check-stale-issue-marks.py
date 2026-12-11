#!/usr/bin/env python3
"""Fails on a spec mark that names a closed issue as the reason a case is missing.

A spec can say a case is missing, or a behaviour is not built, because an open issue tracks
finishing it, naming the issue with a link such as
`[#919](https://github.com/brave/bravebot/issues/919)`. Nothing notices when that issue closes, so
the mark, and the gap it excuses, can outlive the fix (brave/bravebot#3518): PROMPT-11's register
in docs/specs/prompting.md does this for an untested transition, and a `**Not built:**` paragraph
elsewhere in docs/specs/ does it for a clause only partly built (docs/specs/plugins.md's own
description of that convention). This reads every such mark under docs/specs/ and fails on one
whose issue is closed.

A link is read in any of the three forms the specs use: `[#919](...)`,
`[brave/bravebot#919](...)` and `[issue #919](...)`.

This is narrower than "any issue number in a spec": an ordinary citation that argues for a design,
or a Known cost a spec already accepts, names an issue too, and closing that issue does not mean
the text is now wrong. Only a mark using one of the fixed phrases below, near the link, is read as
naming the issue as the reason a case is missing, and a link inside a paragraph that calls itself
a Known cost is never a mark even then, since a Known cost is a limitation the spec already
accepts rather than a case it is missing.

Reading issue state needs the network and a token, which `make check-spec` and `make
check-security` do not use and so cannot (docs/development/checks.md). This is its own check for
that reason, run by .github/workflows/stale-issue-marks.yml on a schedule rather than by either of
those: an issue can close on a day nobody touches this repository, so a check that only runs on a
pull request would not see it. `--tracker FILE` reads the JSON `gh issue list --json
number,title,state` prints instead, for a run with no network or against an older tree, the same
convention `agents/skills/security-audit/security-audit.py --tracker FILE` already uses.

Standard library only, like the other checks CI runs without a toolchain.
"""

import argparse
import json
import re
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SPECS_DIR = ROOT / "docs" / "specs"
REPO = "brave/bravebot"
GH_TIMEOUT = 30

ISSUE_LINK = re.compile(
    r"\[(?:brave/bravebot#|issue #|#)(?P<shown>\d+)\]"
    r"\(https://github\.com/brave/bravebot/issues/(?P<linked>\d+)\)"
)
HEADING = re.compile(r"^#{2,4}\s+(.+)$", re.MULTILINE)
ANCHOR = re.compile(r'<a id="([^"]+)">')

# The phrases a mark uses to say a case is missing, left out, or not yet built, rather than citing
# an issue for some other reason: a decision's history, a Known cost a spec already accepts, or a
# cross reference to another clause. Matched case-insensitively, within WINDOW characters of the
# link on either side, since the phrase can come before it ("is open as [#919](...)") or after it
# ("[#3811](...) stays open for ...").
TRIGGERS = (
    "not built",
    "is open as",
    "are open as",
    "stays open",
    "remains open",
    "is open (",
    "are open (",
    "not yet",
    "nothing yet",
)
WINDOW = 300

# A Known cost paragraph names a limitation the spec already accepts, not a missing case, even
# when it uses a trigger phrase such as "not built" to describe that limitation.
KNOWN_COST = "known cost"


def heading_before(text, index):
    """The nearest `<a id="...">` anchor above `index`, or the nearest heading with neither, or ""."""
    before = text[:index]
    anchor = None
    for match in ANCHOR.finditer(before):
        anchor = match.group(1)
    if anchor:
        return anchor
    heading = None
    for match in HEADING.finditer(before):
        heading = match.group(1).strip()
    return heading or ""


def marks(text):
    """Every (line, issue number, clause, snippet) in `text` naming an issue as a missing case."""
    found = []
    for match in ISSUE_LINK.finditer(text):
        if match.group("shown") != match.group("linked"):
            continue
        start = max(0, match.start() - WINDOW)
        end = min(len(text), match.end() + WINDOW)
        window = " ".join(text[start:end].split()).lower()
        if KNOWN_COST in window:
            continue
        if not any(trigger in window for trigger in TRIGGERS):
            continue
        line = text.count("\n", 0, match.start()) + 1
        clause = heading_before(text, match.start())
        found.append((line, int(match.group("linked")), clause, paragraph(text, match.start())))
    return found


def paragraph(text, index, limit=220):
    """The blank-line-delimited paragraph holding `index`, whitespace collapsed, cut at `limit`."""
    start = text.rfind("\n\n", 0, index)
    start = 0 if start == -1 else start + 2
    end = text.find("\n\n", index)
    end = len(text) if end == -1 else end
    return " ".join(text[start:end].split())[:limit]


def spec_files(specs_dir):
    return sorted(Path(specs_dir).rglob("*.md"))


def issue_states_live(numbers, repo):
    """{number: state} read with one `gh issue view` per number."""
    states = {}
    for number in sorted(numbers):
        try:
            done = subprocess.run(  # nosemgrep: gitlab.bandit.B603
                ["gh", "issue", "view", str(number), "--repo", repo, "--json", "number,state"],
                capture_output=True,
                text=True,
                check=False,
                timeout=GH_TIMEOUT,
            )
        except (OSError, subprocess.SubprocessError) as problem:
            raise SystemExit(f"check-stale-issue-marks: gh could not be run: {problem}")
        if done.returncode != 0:
            raise SystemExit(
                f"check-stale-issue-marks: gh issue view {number} exited {done.returncode}: "
                f"{done.stderr.strip()}"
            )
        try:
            parsed = json.loads(done.stdout)
        except ValueError as problem:
            raise SystemExit(f"check-stale-issue-marks: gh printed no issue for #{number}: {problem}")
        states[number] = str(parsed.get("state", "")).strip().lower()
    return states


def issue_states_from_file(tracker_file):
    """{number: state}, from the JSON `gh issue list --json number,title,state` prints."""
    try:
        listed = json.loads(Path(tracker_file).read_text(encoding="utf-8"))
    except (OSError, ValueError) as problem:
        raise SystemExit(f"check-stale-issue-marks: {tracker_file} could not be read: {problem}")
    states = {}
    for one in listed if isinstance(listed, list) else []:
        if isinstance(one, dict) and isinstance(one.get("number"), int):
            states[one["number"]] = str(one.get("state", "")).strip().lower()
    return states


def check(specs_dir, repo, tracker_file):
    """Every error line for a spec mark naming a closed issue, under `specs_dir`."""
    by_file = {}
    for path in spec_files(specs_dir):
        found = marks(path.read_text(encoding="utf-8"))
        if found:
            by_file[path] = found
    numbers = {number for found in by_file.values() for _, number, _, _ in found}
    if not numbers:
        return []
    states = issue_states_from_file(tracker_file) if tracker_file else issue_states_live(numbers, repo)
    missing = sorted(n for n in numbers if n not in states)
    if missing:
        raise SystemExit(
            "check-stale-issue-marks: no state read for issue(s) "
            + ", ".join(f"#{n}" for n in missing)
        )
    errors = []
    for path, found in by_file.items():
        try:
            rel = path.relative_to(ROOT)
        except ValueError:
            rel = path
        for line, number, clause, snippet in found:
            if states.get(number) == "closed":
                where = f" ({clause})" if clause else ""
                errors.append(
                    f'{rel}:{line}{where}: issue #{number} is closed but is named as the reason '
                    f'a case is missing: "{snippet}"'
                )
    return sorted(errors)


def selftest():
    failures = []

    def expect(claim, got, want):
        if got != want:
            failures.append(f"{claim}: expected {want!r}, got {got!r}")

    expect(
        "an ordinary citation is not a mark",
        marks("A rule reads this path ([#100](https://github.com/brave/bravebot/issues/100))."),
        [],
    )
    expect(
        "an accepted known cost is not a mark",
        marks(
            "Known cost: a name is not held back "
            "([#200](https://github.com/brave/bravebot/issues/200)), which is accepted."
        ),
        [],
    )
    expect(
        "a known cost paragraph is not a mark even when it uses a trigger phrase",
        marks(
            "**Known cost: a name is not held back "
            "([#201](https://github.com/brave/bravebot/issues/201)).** "
            "The hold-back is not built there."
        ),
        [],
    )
    expect(
        "mismatched link text and target is not a mark",
        marks("is open as [#1](https://github.com/brave/bravebot/issues/2)."),
        [],
    )
    expect(
        "the brave/bravebot#N link form is a mark",
        marks(
            "it is not built "
            "([brave/bravebot#1267](https://github.com/brave/bravebot/issues/1267))."
        ),
        [
            (
                1,
                1267,
                "",
                "it is not built "
                "([brave/bravebot#1267](https://github.com/brave/bravebot/issues/1267)).",
            )
        ],
    )
    expect(
        "the issue #N link form is a mark",
        marks("is open as [issue #23](https://github.com/brave/bravebot/issues/23)."),
        [(1, 23, "", "is open as [issue #23](https://github.com/brave/bravebot/issues/23).")],
    )
    text = '<a id="PROMPT-11"></a>\n### PROMPT-11: the register\n\nAn undo leaves them, which is open as [#919](https://github.com/brave/bravebot/issues/919).\n'
    expect(
        "'is open as' is a mark, and the clause is read from the anchor above it",
        marks(text),
        [(4, 919, "PROMPT-11", 'An undo leaves them, which is open as [#919](https://github.com/brave/bravebot/issues/919).')],
    )
    expect(
        "the phrase can follow the link",
        marks(
            "## A heading\n\n"
            "[#300](https://github.com/brave/bravebot/issues/300) stays open for a case this leaves out.\n"
        ),
        [(3, 300, "A heading", '[#300](https://github.com/brave/bravebot/issues/300) stays open for a case this leaves out.')],
    )
    expect(
        "'Not built' is a mark",
        marks(
            "### A clause\n\n**Not built:** a document attachment, which is dropped "
            "([#400](https://github.com/brave/bravebot/issues/400)).\n"
        ),
        [
            (
                3,
                400,
                "A clause",
                "**Not built:** a document attachment, which is dropped "
                "([#400](https://github.com/brave/bravebot/issues/400)).",
            )
        ],
    )

    with tempfile.TemporaryDirectory() as temp:
        specs = Path(temp) / "specs"
        specs.mkdir()
        (specs / "example.md").write_text(
            '<a id="PROMPT-11"></a>\n### PROMPT-11: the register\n\n'
            "An undo leaves them, which is open as "
            "[#919](https://github.com/brave/bravebot/issues/919).\n"
        )

        closed = Path(temp) / "closed.json"
        closed.write_text(json.dumps([{"number": 919, "title": "x", "state": "CLOSED"}]))
        got = check(specs, REPO, str(closed))
        expect(
            "a closed issue fails the check",
            len(got) == 1 and "example.md:4 (PROMPT-11): issue #919 is closed" in got[0],
            True,
        )

        opened = Path(temp) / "open.json"
        opened.write_text(json.dumps([{"number": 919, "title": "x", "state": "OPEN"}]))
        expect("an open issue is clean", check(specs, REPO, str(opened)), [])

        missing = Path(temp) / "missing.json"
        missing.write_text(json.dumps([{"number": 1, "title": "x", "state": "OPEN"}]))
        try:
            check(specs, REPO, str(missing))
            failures.append("a tracker file naming no state for the cited issue was accepted")
        except SystemExit:
            pass

        clean = Path(temp) / "clean-specs"
        clean.mkdir()
        (clean / "clean.md").write_text("Nothing cites an issue here.\n")
        expect(
            "a directory with no mark needs no tracker and reads no issue",
            check(clean, REPO, "/no/such/file.json"),
            [],
        )

    for failure in failures:
        print(f"selftest: {failure}", file=sys.stderr)
    if failures:
        return 1
    print("selftest: stale-issue-mark checks passed")
    return 0


def main():
    ap = argparse.ArgumentParser(
        description="Fail on a spec mark naming a closed issue as the reason a case is missing."
    )
    ap.add_argument("--specs-dir", type=Path, default=SPECS_DIR, help="the spec files to scan")
    ap.add_argument("--repo", default=REPO, help="the repository issues are read from")
    ap.add_argument(
        "--tracker", metavar="FILE",
        help="read issue state from this JSON file instead of a live gh issue view call",
    )
    ap.add_argument("--selftest", action="store_true", help="check the verdict on known inputs")
    args = ap.parse_args()
    if args.selftest:
        return selftest()
    found = check(args.specs_dir, args.repo, args.tracker)
    for line in found:
        print(f"stale-issue-mark: {line}", file=sys.stderr)
    if found:
        print(
            "stale-issue-mark: write the case, or point the mark at an issue that is still open",
            file=sys.stderr,
        )
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
