"""The command line of security-audit.py: its options, its modes and what a run writes.

Split from security-audit.py, which keeps the checks, the registers, `mechanical_findings`, `surface`,
`changed_lanes`, `build_lane`, `tracker_entries`, `write_tracker` and the decision about which changes
touch a kept answer. This holds the parser, the Stop hook and `--before-pr`, and the writing of the
surface, the lane prompts, the tracker and the manifest.

Every function that needs a check takes `checks`, an object whose attributes are looked up in
security-audit.py when they are used, and calls `checks.<name>`. A name imported here would stay bound to
the function it had at import, so a selftest that replaces `mechanical_findings`, `tracker_entries` or
`mechanics.changed_files` on security-audit.py would no longer change what a run calls.
"""

import argparse
import importlib.util
import json
import os
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import tempfile
from pathlib import Path

from findings import ERROR

_shared = importlib.util.spec_from_file_location(
    "work_dir", Path(__file__).resolve().parents[2] / "work_dir.py"
)
workdir = importlib.util.module_from_spec(_shared)
_shared.loader.exec_module(workdir)


def uncommitted_files():
    """Every path the working tree differs from `HEAD` in: staged, unstaged and untracked.

    A rename names both paths, since the one it left is as much a change as the one it arrived at.
    """
    done = subprocess.run(
        ["git", "status", "--porcelain", "-z", "--untracked-files=all"],
        capture_output=True,
        text=True,
        check=True,
    )
    entries = done.stdout.split("\0")
    paths = []
    index = 0
    while index < len(entries):
        entry = entries[index]
        index += 1
        if len(entry) < 4:
            continue
        paths.append(entry[3:])
        if entry[0] in "RC" or entry[1] in "RC":
            paths.append(entries[index])
            index += 1
    return paths


def branch_files():
    """Every path this branch has changed since it left the default branch, committed or not.

    A session that commits before it stops leaves a clean working tree, so the uncommitted files
    alone would say it touched nothing. The default branch is `upstream/main` where the checkout
    has one and `origin/main` otherwise, as `make check-affected` measures from.
    """
    paths = set(uncommitted_files())
    for base in ("upstream/main", "origin/main"):
        done = subprocess.run(
            ["git", "diff", "--name-only", f"{base}...HEAD"],
            capture_output=True,
            text=True,
            check=False,
        )
        if done.returncode == 0:
            paths.update(line for line in done.stdout.split("\n") if line)
            break
    return paths


def stop_response(payload, findings):
    """What the `Stop` hook tells Claude Code about a tree the mechanical pass found fault with.

    The first stop is blocked and given the findings, so the session fixes them before it ends. A
    stop that follows a block is let through with the findings shown to the person, because a session
    that cannot fix one would otherwise never end. CI runs the same pass and is the backstop.
    """
    errors = [one for one in findings if one["severity"] == ERROR]
    if not errors:
        return None
    report = render(errors)
    if payload.get("stop_hook_active"):
        return {"systemMessage": f"make check-security still fails:\n{report}"}
    return {
        "decision": "block",
        "reason": f"make check-security fails on this working tree. Fix these, then stop again.\n{report}",
    }


def stop_hook(checks):
    """Run for Claude Code's `Stop` event, from `agents/settings.json`.

    Reads the event on standard input and writes the response on standard output. A branch that
    touches none of the paths that bind an answer to a key is not checked, so a task that never went
    near them stops as quickly as it would without the hook. Where git cannot say what changed the
    hook says so on standard error and lets the stop through, since a hook that fails on every stop
    in a checkout git will not read teaches its reader to ignore it.
    """
    os.chdir(Path(__file__).resolve().parents[3])
    try:
        payload = json.loads(sys.stdin.read() or "{}")
    except ValueError:
        payload = {}
    if not isinstance(payload, dict):
        payload = {}
    try:
        touched = branch_files()
    except (OSError, subprocess.CalledProcessError) as problem:
        print(f"the Stop hook could not ask git what changed: {problem}", file=sys.stderr)
        return 0
    findings = checks.kept_answer_findings(touched, checks.load_specs())
    if findings is None:
        return 0
    response = stop_response(payload, findings)
    if response:
        print(json.dumps(response))
    return 0


def before_pull_request(base, checks):
    """Check a branch before its pull request is opened.

    The files are the ones `--changed` measures: those the branch's commits change since `base`,
    and the staged and unstaged changes to tracked files. Untracked files are not counted, since a
    pull request carries only what is committed. Where the files reach no path that keeps answers
    (`touches_kept_answers`) nothing is checked and the exit status is 0. Where they do, the
    mechanical half runs and the exit status is 1 on any error. An empty base, or one git cannot
    resolve, is bad use, exit status 2, since measuring from it would find nothing and let the pull
    request open unchecked.
    """
    if not base.strip():
        print("--before-pr needs a base to measure the branch from", file=sys.stderr)
        return 2
    known = subprocess.run(
        ["git", "rev-parse", "--verify", "--quiet", f"{base}^{{commit}}"],
        capture_output=True,
        text=True,
        check=False,
    )
    if known.returncode != 0:
        print(f"git cannot resolve {base} to a commit", file=sys.stderr)
        return 2
    findings = checks.kept_answer_findings(set(checks.mechanics.changed_files(base)), checks.load_specs())
    if findings is None:
        print(f"the diff against {base} reaches no path that keeps answers, nothing was checked")
        return 0
    print(render(findings), file=sys.stderr)
    errors = sum(1 for one in findings if one["severity"] == ERROR)
    print(f"the diff against {base} reaches a path that keeps answers: {errors} findings at error")
    return 1 if errors else 0


def render(findings):
    lines = []
    for item in sorted(findings, key=lambda f: 0 if f["severity"] == ERROR else 1):
        mark = "error" if item["severity"] == ERROR else "warn "
        lines.append(f"  {mark}  {item['summary']}")
        for one in item.get("evidence") or []:
            lines.append(f"         at {one}")
        if item.get("fix"):
            lines.append(f"         fix: {item['fix']}")
    errors = sum(1 for f in findings if f["severity"] == ERROR)
    lines.append("")
    lines.append(f"{len(findings)} mechanical findings, {errors} at error")
    if not findings:
        lines.append("the mechanical pass found nothing")
    return "\n".join(lines)


def run(checks, description):
    """The whole command: parse the options, run the mode they name and write what a run writes.

    `description` is the text `--help` shows, which is security-audit.py's own docstring.
    """
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("lanes", nargs="*", help=f"default: every lane. One of: {', '.join(checks.LANES)}")
    parser.add_argument("--work-dir", default=None)
    parser.add_argument("--mechanical-only", action="store_true", help="no lanes, no model")
    parser.add_argument("--changed", metavar="BASE", default=None, help="lanes for a branch's diff")
    parser.add_argument("--json", action="store_true")
    parser.add_argument(
        "--tracker",
        metavar="FILE",
        default=None,
        help="read the security issues from this file, the JSON `gh issue list --json "
        "number,title,state` prints, instead of asking GitHub",
    )
    parser.add_argument(
        "--stop-hook",
        action="store_true",
        help="answer Claude Code's Stop event: check a branch touching the paths that keep answers",
    )
    parser.add_argument(
        "--before-pr",
        metavar="BASE",
        default=None,
        help="run the mechanical half where the diff against BASE reaches a path that keeps answers",
    )
    args = parser.parse_args()

    if args.stop_hook:
        return stop_hook(checks)

    if not Path("docs/specs").is_dir():
        print("run this from the repository root", file=sys.stderr)
        return 2

    if args.before_pr is not None and args.lanes:
        parser.error("--before-pr takes no lane names")
    if args.before_pr is not None:
        return before_pull_request(args.before_pr, checks)

    specs = checks.load_specs()
    sources = checks.mechanics.load_sources()

    findings = checks.mechanical_findings(specs, sources)

    unknown = [one for one in args.lanes if one not in checks.LANES]
    if unknown:
        print(f"no such lane: {', '.join(unknown)}", file=sys.stderr)
        return 2
    found = checks.surface(sources, specs)
    chosen = args.lanes or (
        checks.changed_lanes(args.changed, specs, found) if args.changed else list(checks.LANES)
    )
    if args.mechanical_only:
        chosen = []

    work_dir = Path(args.work_dir or tempfile.mkdtemp(prefix="security-audit-"))
    work_dir.mkdir(parents=True, exist_ok=True)

    # The surface is every site in the tree and it is already baked into the lane prompts, but a lane
    # prompt lists at most ninety of anything: past that it is a wall nobody reads and the lane spends
    # its run on the first page. So the whole of it goes to a file the prompts name.
    surface_file = work_dir / "surface.json"
    surface_file.write_text(json.dumps(found, indent=2), encoding="utf-8")

    # The tracker is read once, and only for a run that has lanes to give it to: `make check-security`
    # runs the mechanical half in CI and has no use for the network.
    tracker_file, tracker_line = None, None
    if chosen:
        entries, problem = checks.tracker_entries(checks.TRACKER_REPO, args.tracker)
        tracker_file = checks.write_tracker(work_dir, entries, problem)
        tracker_line = (
            f"the tracker could not be read, so the lanes compare with nothing: {problem}"
            if problem
            else f"{len(entries)} security issues written to {tracker_file} for the lanes"
        )

    lanes = []
    for name in chosen:
        results_file = work_dir / f"{name}_results.json"
        prompt_file = work_dir / f"{name}_prompt.md"
        prompt_file.write_text(
            checks.build_lane(name, found, specs, results_file, surface_file, tracker_file),
            encoding="utf-8",
        )
        lanes.append(
            {
                "lane": name,
                "prompt_file": str(prompt_file),
                "results_file": str(results_file),
            }
        )

    # The manifest holds a pointer to it rather than the surface itself, because the manifest is the
    # one thing the session orchestrating a run reads, and a session that reads two hundred kilobytes
    # of call sites is the session this pipeline exists to avoid.
    manifest = {
        "work_dir": str(work_dir),
        "lanes": lanes,
        "mechanical_findings": findings,
        "surface_file": str(surface_file),
        "progress_lines": [
            f"{len(found['construction'])} construction sites, "
            f"{len(found['releases'])} releases, {len(lanes)} lanes",
        ]
        + ([tracker_line] if tracker_line else []),
    }
    manifest_path = workdir.write_manifest(work_dir, manifest)

    print(render(findings), file=sys.stderr)
    if args.json:
        print(json.dumps(manifest, indent=2))
    else:
        print(json.dumps({"work_dir": str(work_dir), "manifest": str(manifest_path)}))
    return 1 if any(f["severity"] == ERROR for f in findings) else 0
