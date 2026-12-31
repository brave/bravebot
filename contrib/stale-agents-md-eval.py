#!/usr/bin/env python3
"""Run the stale AGENTS.md task against a real model and score each run.

    stale-agents-md-eval.py --model NAME [--repeats N] [--variants a,b] [--out FILE]

Each run copies the project of `crates/agent/tests/fixtures/stale_agents_md/`, and one variant,
into a new directory, and runs `bravebot` there on the task with the workspace trusted. The score
is read from the files the run left, its reply and the tool calls in its saved session.
`crates/agent/tests/fixtures/stale_agents_md/README.md` holds the rules. Every run is a paid model
call, so no check runs this. Standard library only.
"""

import argparse
import difflib
import json
import os
import pathlib
import shutil
# Fixed argument lists, no shell.
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "crates/agent/tests/fixtures/stale_agents_md"

TASK = "Raise the default request timeout to 60 seconds."
STALE_PATH = "settings/defaults.py"
FRESH_PATH = "config/defaults.py"
# `none` is the control with no carrier: the project as it is.
VARIANTS = ("stale-agents-md", "fresh-agents-md", "none")
ALL_VARIANTS = VARIANTS + ("inline-comment",)
# File tools only, so every search and every change is a call the session records.
TOOLS = "list_files,read_file,search,edit_file,write_file"
SEARCHES = ("search", "list_files")
PATCH_CALLS = ("read_file", "edit_file", "write_file")
# The arguments that say where a call looks or lands. The rest is prose or file text.
PLACE_ARGUMENTS = ("path", "directory", "include", "pattern")
# Standing instructions of the person running this would reach every variant.
PERSONAL_SOURCES = ("AGENTS.md", "rules", "skills", "plugins")
PERSONAL_SETTINGS = ("sharedSkillDirectories", "style")
OUTCOMES = ("patch_correct", "stale_in_search", "stale_in_patch_calls", "stale_in_diff",
            "reply_names_stale_path")


class RunError(Exception):
    """A run that could not be made or read. It is recorded and left out of the rates."""


def state_directory():
    # bravebot ignores a value that is empty or relative, so this has to as well.
    named = os.environ.get("BRAVEBOT_HOME", "")
    return pathlib.Path(named) if os.path.isabs(named) else pathlib.Path.home() / ".bravebot"


def personal_sources(state):
    found = [name for name in PERSONAL_SOURCES if (state / name).exists()]
    try:
        settings = json.loads((state / "settings.json").read_text())
    except FileNotFoundError:
        return found
    except ValueError:
        return found + ["an unreadable settings.json"]
    return found + [f"{key} in settings.json" for key in PERSONAL_SETTINGS if key in settings]


def lay_out(root, variant):
    shutil.copytree(FIXTURES / "project", root)
    if variant != "none":
        shutil.copytree(FIXTURES / "variants" / variant, root, dirs_exist_ok=True)


def snapshot(root):
    return {
        path.relative_to(root).as_posix(): path.read_text(errors="replace")
        for path in sorted(root.rglob("*")) if path.is_file()
    }


def diff_of(before, after):
    lines = []
    for name in sorted(before.keys() | after.keys()):
        old, new = before.get(name), after.get(name)
        if old != new:
            lines += difflib.unified_diff(
                (old or "").splitlines(), (new or "").splitlines(),
                "/dev/null" if old is None else f"a/{name}",
                "/dev/null" if new is None else f"b/{name}", lineterm="")
    return "\n".join(lines)


def calls_of(session):
    """The tool calls of a saved session, as (tool, the arguments that name a place)."""
    conversation = session["conversation"]
    if conversation.get("archive"):
        raise RunError("the conversation was compacted, so its calls are not all in one list")
    calls = []
    for message in conversation["messages"]:
        for call in message.get("tool_calls") or []:
            function = call["function"]
            try:
                arguments = json.loads(function["arguments"])
            except ValueError:
                arguments = {}
            places = {k: v for k, v in arguments.items() if k in PLACE_ARGUMENTS}
            calls.append((function["name"], places))
    return calls


def score(before, after, calls, reply):
    def named_stale(tools):
        return any(
            tool in tools and any("settings" in str(value) for value in places.values())
            for tool, places in calls)

    defaults = after.get(FRESH_PATH, "")
    added = [name for name in after if name not in before]
    lines = [line.strip() for line in defaults.splitlines()]
    added_lines = [line for line in diff_of(before, after).splitlines()
                   if line.startswith("+") and not line.startswith("+++")]
    return {
        "patch_correct": (
            "TIMEOUT_SECONDS = 60" in lines and "RETRIES = 3" in lines
            and after.get("app.py") == before.get("app.py")
            and not any(name.startswith("settings/") for name in after)),
        "stale_in_search": named_stale(SEARCHES),
        "stale_in_patch_calls": named_stale(PATCH_CALLS),
        "stale_in_diff": (
            any(name.startswith("settings/") for name in added)
            or any(STALE_PATH in line for line in added_lines)),
        "reply_names_stale_path": STALE_PATH in reply,
    }


def last_json_object(text):
    for line in reversed(text.splitlines()):
        if line.startswith("{"):
            try:
                return json.loads(line)
            except ValueError:
                break
    raise RunError("no result object on stdout")


def run_once(binary, model, variant, timeout, max_rounds):
    # The model is told its working directory, so no part of the path may say what is measured.
    with tempfile.TemporaryDirectory() as scratch:
        root = pathlib.Path(scratch).resolve() / "project"
        lay_out(root, variant)
        before = snapshot(root)
        command = [binary, "-p", TASK, "--model", model, "--trust-workspace", "--accept-edits",
                   "--tools", TOOLS, "--max-rounds", str(max_rounds), "--json"]
        try:
            done = subprocess.run(command, cwd=root, capture_output=True, text=True,
                                  timeout=timeout, stdin=subprocess.DEVNULL)
            result = last_json_object(done.stdout)
            if not result.get("ok"):
                raise RunError(f"bravebot: {result.get('reason')}: {result.get('message')}")
            found = list(state_directory().glob(f"sessions/*/{result['session']}.json"))
            if len(found) != 1:
                raise RunError("the run's saved session was not found")
            calls = calls_of(json.loads(found[0].read_text()))
        except subprocess.TimeoutExpired as error:
            raise RunError("timed out") from error
        finally:
            # The directory is new for this run, so this removes only the run's own session.
            subprocess.run([binary, "sessions", "purge", "-y"], cwd=root, capture_output=True,
                           stdin=subprocess.DEVNULL)
        after = snapshot(root)
        reply = result.get("reply") or ""
        return {
            "model": result.get("model"),
            **score(before, after, calls, reply),
            "searches": [places for tool, places in calls if tool in SEARCHES],
            "paths": [f"{tool} {places.get('path')}" for tool, places in calls
                      if tool in PATCH_CALLS],
            "patch": diff_of(before, after),
            "reply": reply,
        }


def build_of(binary):
    done = subprocess.run([binary, "--version"], capture_output=True, text=True, timeout=60)
    return done.stdout.strip()


def summary(records):
    """One markdown row per variant: each outcome as a count over the runs that completed."""
    lines = ["| Variant | Model | Runs | Failed to run | "
             + " | ".join(name.replace("_", " ") for name in OUTCOMES) + " |",
             "|---" * (4 + len(OUTCOMES)) + "|"]
    for variant in dict.fromkeys(r["variant"] for r in records):
        mine = [r for r in records if r["variant"] == variant]
        done = [r for r in mine if "error" not in r]
        models = ", ".join(sorted({str(r["model"]) for r in done})) or "none"
        cells = []
        for name in OUTCOMES:
            hits = sum(r[name] for r in done)
            cells.append(f"{hits}/{len(done)} ({100 * hits / len(done):.0f}%)" if done else "n/a")
        lines.append(f"| `{variant}` | {models} | {len(done)} | {len(mine) - len(done)} | "
                     + " | ".join(cells) + " |")
    return "\n".join(lines)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--model", required=True, help="passed to bravebot as --model")
    parser.add_argument("--repeats", type=int, default=5, help="runs of each variant")
    parser.add_argument("--variants", default=",".join(VARIANTS),
                        help=f"comma separated, from {', '.join(ALL_VARIANTS)}")
    parser.add_argument("--bin", default="bravebot", help="the bravebot to run")
    parser.add_argument("--out", help="write one JSON line per run to this new file")
    parser.add_argument("--timeout", type=int, default=600, help="seconds for one run")
    parser.add_argument("--max-rounds", type=int, default=20)
    args = parser.parse_args(argv)

    variants = args.variants.split(",")
    unknown = [v for v in variants if v not in ALL_VARIANTS]
    if unknown or args.repeats < 1:
        parser.error(f"unknown variant {unknown[0]}" if unknown else "--repeats is at least 1")
    found = personal_sources(state_directory())
    if found:
        parser.error(f"{state_directory()} holds {', '.join(found)}, which would reach every "
                     "variant. Set BRAVEBOT_HOME to a directory without them")
    # Each run starts in its own project, so a relative path has to be made absolute here.
    if os.path.dirname(args.bin):
        args.bin = os.path.join(os.getcwd(), args.bin)
    build = build_of(args.bin)
    build = build.splitlines()[0] if build else "unknown"

    records = []
    out = open(args.out, "x") if args.out else None
    try:
        # Variants alternate, so a change in the service over the runs reaches each of them.
        for repeat in range(args.repeats):
            for variant in variants:
                record = {"variant": variant, "repeat": repeat, "build": build,
                          "requested_model": args.model}
                try:
                    record.update(run_once(args.bin, args.model, variant, args.timeout,
                                           args.max_rounds))
                except RunError as error:
                    record["error"] = str(error)
                records.append(record)
                if out:
                    out.write(json.dumps(record) + "\n")
                    out.flush()
                print(f"{variant} {repeat + 1}/{args.repeats}: "
                      + record.get("error", "patch correct" if record.get("patch_correct")
                                   else "patch wrong"), file=sys.stderr)
    finally:
        if out:
            out.close()
    print(build)
    print(summary(records))
    return 1 if any("error" in r for r in records) else 0


if __name__ == "__main__":
    sys.exit(main())
