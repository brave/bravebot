"""The selftest of bench.py: `bench.py --selftest` imports this module and calls `selftest()`."""

import contextlib
import http.client
import http.server
import io
import json
import math
import os
import pathlib
import shutil
# The selftest starts its stub MCP server with an argument list, never a shell.
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import tempfile
import threading
import urllib.request
from types import SimpleNamespace
from unittest.mock import patch

import bench


# ---------------------------------------------------------------------------------------------
# Selftest. CLAUDE_SAMPLE, BRAVEBOT_SAMPLE, BRAVEBOT_DELEGATE_SAMPLE and the Codex and opencode events
# are output captured from the real tools, so a parser that reads the wrong field fails on numbers
# that were checked by hand against each tool's own totals. The bravebot `--json` samples for skills,
# refactor and manifest runs are written by hand to the shape of docs/specs/cli.md
# CLI-12 (the manifest one is the refactor sample with no session), so they check that a parser reads
# the fields that clause names.
# ---------------------------------------------------------------------------------------------

CLAUDE_SAMPLE = json.dumps({
    "type": "result", "is_error": False, "num_turns": 3, "session_id": "s-1",
    "total_cost_usd": 0.0312, "result": "The total is **3 lines**",
    "usage": {"input_tokens": 4, "cache_creation_input_tokens": 8907,
              "cache_read_input_tokens": 30287, "output_tokens": 591}})

BRAVEBOT_SAMPLE = json.dumps({
    "schema": 1, "ok": True, "status": 0, "reply": "The total is 3 lines.", "session": "b-1",
    "steps": 1, "tokens": {"total": 70020, "output": 257, "context": 35014,
                           "cache_read": 34745, "cache_written": 35012},
    "calls": [{"tool": "read_file", "target": "a.txt", "refused": False},
              {"tool": "read_file", "target": "b.txt", "refused": False}]})


BRAVEBOT_DELEGATE_SAMPLE = json.dumps({
    "schema": 1, "ok": True, "status": 0, "reply": "a-b", "session": "b-2", "steps": 2,
    "tokens": {"total": 90000, "output": 400, "context": 20000,
               "cache_read": 50000, "cache_written": 30000},
    "calls": [{"tool": "spawn_agent", "target": "reader", "refused": False},
              {"tool": "spawn_agent", "target": "reader", "refused": False},
              {"tool": "spawn_agent", "target": "worker", "refused": True},
              {"tool": "read_file", "target": "a.txt", "refused": False}]})


# What `--json` says for a run whose one `spawn_agent` call started four delegates with `each`: one
# call in the list and `delegates` 4, the driver's count of the delegates it started (CLI-12).
BRAVEBOT_FANOUT_SAMPLE = json.dumps({
    "schema": 1, "ok": True, "status": 0, "reply": "a-b-c-d", "session": "b-6", "steps": 2,
    "tokens": {"total": 90000, "output": 400, "context": 20000,
               "cache_read": 50000, "cache_written": 30000},
    "calls": [{"tool": "spawn_agent", "target": "reader", "refused": False}],
    "delegates": 4})


BRAVEBOT_SKILL_SAMPLE = json.dumps({
    "schema": 1, "ok": True, "status": 0, "reply": bench.SKILL_WORD, "session": "b-3", "steps": 2,
    "tokens": {"total": 52000, "output": 90, "context": 26000,
               "cache_read": 25000, "cache_written": 26000},
    "calls": [{"tool": "load_skill", "target": bench.SKILL_NAME, "refused": False},
              {"tool": "load_skill", "target": bench.SKILL_NAME + "x", "refused": True},
              {"tool": "search_skills", "target": "rounding", "refused": False}]})


FAKE_BRAVEBOT = '''#!%(python)s
import json, os, pathlib, sys
args = sys.argv[1:]
if args[:1] == ["sessions"]:
    sys.exit(0)
home = pathlib.Path(os.environ["BRAVEBOT_HOME"])
prompt = args[args.index("-p") + 1]
skills = sorted(p.name for p in (home / "skills").iterdir())
loads = os.environ.get("FAKE_LOADS") == "1"
body = (home / "skills" / %(skill)r / "SKILL.md").read_text()
word = [l for l in body.splitlines() if l.startswith("Code word:")][0].split()[-1]
step = [l for l in body.splitlines() if l.startswith("Step 2")][0].split()[-1].rstrip(".")
reply = word if "code word" in prompt else step
calls = [{"tool": "load_skill", "target": %(skill)r, "refused": False}] if (
    loads and "Load the skill" in prompt) else []
print(json.dumps({"schema": 1, "ok": True, "status": 0, "reply": reply, "session": "s",
                  "steps": 1, "tokens": {"total": 1000, "output": 10, "context": 1,
                  "cache_read": 500, "cache_written": 0}, "calls": calls,
                  "seen": ["--safe" in args, skills]}))
'''


# Seconds the selftest lets the stand-in server take for its whole exchange.
STUB_DEADLINE = 30


def selftest_overlapping_runs_keep_private_fixtures():
    """A second invocation can finish while the first still needs its workspace and home."""
    with tempfile.TemporaryDirectory() as tmp:
        scratch = pathlib.Path(tmp)
        config = scratch / "config.json"
        config.write_text(json.dumps({"contestants": [
            {"name": name, "tool": "bravebot", "configured": True} for name in ("a", "b")]}))
        outer, inner = [], []

        def invoke(name, seen):
            args = SimpleNamespace(config=config, only=None, scenarios="configured_hello",
                                   out=scratch / name, no_warmup=False, repeats=2)

            def turn(contestant, workdir, *args, **kwargs):
                home = pathlib.Path(contestant["env"]["BRAVEBOT_HOME"])
                seen.append((workdir, home))
                marker = workdir / "marker"
                assert not marker.exists()
                marker.write_text(name)
                if seen is outer and len(seen) == 1:
                    invoke("inner", inner)
                    assert marker.read_text() == name
                    assert (home / "settings.json").is_file()
                    assert all(not path.parent.exists() for path in inner[0])
                if name == "failed":
                    raise RuntimeError("interrupted turn")
                return bench.TurnResult(bench.Usage(fresh=1), "8 ledger_probe")

            with patch.object(bench, "run_turn", turn), contextlib.redirect_stdout(io.StringIO()), \
                    contextlib.redirect_stderr(io.StringIO()):
                bench.cmd_run(args)
            # Two contestants each run one warm-up and two scored repeats at the same paths.
            assert len(seen) == 6 and len(set(seen)) == 1, seen
            assert len(bench.load_records(args.out)) == 4

        invoke("outer", outer)
        assert set(outer[0]).isdisjoint(inner[0])
        failed = []
        try:
            invoke("failed", failed)
            raise AssertionError("the interrupted turn did not propagate")
        except RuntimeError as error:
            assert str(error) == "interrupted turn"
        for workdir, home in (outer[0], inner[0], failed[0]):
            assert workdir != home and workdir.parent == home.parent
            assert not workdir.parent.exists()


def run_and_check_cleanup(contestant, scenario, records):
    """Standalone scenarios must leave neither a workspace nor a fixture home behind."""
    with tempfile.TemporaryDirectory() as tmp, patch.object(tempfile, "tempdir", tmp):
        bench.run_scenario(contestant, scenario, 0, records.append)
        assert not list(pathlib.Path(tmp).iterdir())


def selftest_configuration():
    """The scenarios that load skills and MCP servers: their fixtures, checks and report."""
    by_name = {s.name: s for s in bench.scenarios()}
    configured, load, inline = (by_name[n] for n in ("configured_hello", "skill_load", "skill_inline"))

    # configured_hello: eight skills the overview counts and an MCP server that is requested,
    # declared in the format of mcp.json (SERVERS-1) and holding eight tools. A skill needs a name
    # and a description (SKILL-1).
    home = pathlib.Path(tempfile.mkdtemp())
    try:
        configured.home(home)
        names = sorted(p.name for p in (home / "skills").iterdir())
        assert names == sorted(n for n, _ in bench.TYPICAL_SKILLS) and len(names) == 8, names
        for name, description in bench.TYPICAL_SKILLS:
            lines = (home / "skills" / name / "SKILL.md").read_text().splitlines()
            assert lines[0] == "---" and lines[1] == f"name: {name}", lines[:2]
            assert lines[2] == f"description: {description}" and lines[3] == "---", lines[:4]
        declared = json.loads((home / "mcp.json").read_text())
        assert list(declared) == ["servers"], declared
        entry = declared["servers"]["bench"]
        assert entry["transport"] == "stdio" and os.path.isabs(entry["argv"][0]), entry
        assert pathlib.Path(entry["argv"][1]).is_file() and entry["reads"] == [entry["argv"][1]]
        assert set(entry) == {"transport", "argv", "reads"}, entry
        assert json.loads((home / "settings.json").read_text()) == {
            "mcp": {"request": ["bench"]}}
    finally:
        shutil.rmtree(home)

    # The stand-in server completes a handshake and lists tools with a name and an input schema.
    server = subprocess.Popen([sys.executable, str(bench.STUB_MCP_SERVER)], stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, text=True)
    # A server that stops answering ends the selftest: the timer kills it, `readline` then returns
    # an empty line and the JSON read fails.
    watchdog = threading.Timer(STUB_DEADLINE, server.kill)
    watchdog.start()
    try:
        def ask(method, params=None):
            message = {"jsonrpc": "2.0", "id": 1, "method": method}
            if params is not None:
                message["params"] = params
            server.stdin.write(json.dumps(message) + "\n")
            server.stdin.flush()
            return json.loads(server.stdout.readline())

        assert ask("initialize", {})["result"]["protocolVersion"]
        server.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"})
                           + "\n")
        tools = ask("tools/list")["result"]["tools"]
        assert len(tools) == 8 and tools[0]["name"] == "ledger_probe", tools
        assert all(t["inputSchema"]["type"] == "object" and t["description"] for t in tools)
        assert "result" in ask("tools/call", {"name": "ledger_probe", "arguments": {}})
        assert "error" in ask("no/such")
    finally:
        watchdog.cancel()
        server.kill()
        server.wait()

    # The check wants the skill count the overview states and a tool name only the server has. The
    # wrong count and a missing tool name are the two near misses.
    check = configured.turns[0].check
    assert check(None, "8 ledger_probe") and check(None, "There are 8: ledger_probe")
    assert not check(None, "4 ledger_probe") and not check(None, "8 ledger_search")
    assert not check(None, "ok")

    # skill_load: the values live only in the skill, so neither prompt gives them away, and the
    # inline control states the same values in its prompts.
    home = pathlib.Path(tempfile.mkdtemp())
    try:
        load.home(home)
        names = sorted(p.name for p in (home / "skills").iterdir())
        assert names == sorted([bench.SKILL_NAME, *(n for n, _ in bench.TYPICAL_SKILLS[:3])]), names
        body = (home / "skills" / bench.SKILL_NAME / "SKILL.md").read_text()
        assert body.startswith(f"---\nname: {bench.SKILL_NAME}\ndescription: ")
        assert body.count(bench.SKILL_WORD) == 1 and body.count(bench.SKILL_STEP) == 1
        assert 4000 < len(body) < 8000, len(body)
    finally:
        shutil.rmtree(home)
    assert bench.SKILL_WORD != bench.SKILL_STEP and bench.SKILL_STEP.startswith("R-")
    for turn in load.turns:
        assert bench.SKILL_WORD not in turn.prompt and bench.SKILL_STEP not in turn.prompt
    for turn in inline.turns:
        assert bench.SKILL_WORD in turn.prompt or bench.SKILL_STEP in turn.prompt
    assert load.turns[0].loads == bench.SKILL_NAME and not load.turns[1].loads
    assert not any(t.loads for t in inline.turns)

    # A turn that has to load a skill fails where the tool reports its calls and none was loaded,
    # or the load was refused, or another skill was loaded. A tool that does not report calls is
    # judged on the reply, which only the skill holds.
    first = load.turns[0]
    brave, _ = bench.parse_bravebot(BRAVEBOT_SKILL_SAMPLE)
    assert brave.loaded == [bench.SKILL_NAME], brave
    assert bench.turn_ok(first, brave, None)
    assert not bench.turn_ok(first, bench.TurnResult(bench.Usage(), bench.SKILL_WORD, 0, loaded=[]), None)
    assert not bench.turn_ok(first, bench.TurnResult(bench.Usage(), bench.SKILL_WORD, 0, loaded=["commit-style"]), None)
    assert bench.turn_ok(first, bench.TurnResult(bench.Usage(), bench.SKILL_WORD, 0, loaded=None), None)
    assert not bench.turn_ok(first, bench.TurnResult(bench.Usage(), "guess", 0, loaded=[bench.SKILL_NAME]), None)
    assert bench.parse_claude(CLAUDE_SAMPLE)[0].loaded is None
    assert bench.parse_bravebot(BRAVEBOT_SAMPLE)[0].loaded == []
    assert bench.turn_ok(load.turns[1], bench.TurnResult(bench.Usage(), bench.SKILL_STEP, 0, loaded=[]), None)
    assert not bench.turn_ok(load.turns[1], bench.TurnResult(bench.Usage(), "R-00000000", 0, loaded=[]), None)

    # Which contestant runs which scenario. A configured contestant reads no home but the fixture's,
    # so it runs the fixture scenarios and nothing else, and a `--safe` one never runs them.
    safe = {"name": "s", "tool": "bravebot", "args": ["--safe"]}
    real = {"name": "r", "tool": "bravebot", "configured": True, "baseline": "s"}
    other = {"name": "c", "tool": "claude", "args": ["--bare"]}
    assert [bench.applies(real, s) for s in (configured, load, inline, by_name["hello"])] == [
        True, True, True, False]
    assert [bench.applies(safe, s) for s in (configured, load, inline, by_name["hello"])] == [
        False, False, False, True]
    assert not bench.applies(dict(other, configured=True), load) and not bench.applies(other, load)
    assert bench.with_home(real, "/h")["env"] == {"BRAVEBOT_HOME": "/h"} and "env" not in real
    assert bench.expand("${BENCH_DIR}") == str(bench.HERE)

    # A configured contestant that passes --safe, or is not bravebot, is refused when the file is
    # read, since a run of either would measure no configuration.
    scratch = pathlib.Path(tempfile.mkdtemp())
    try:
        for bad in (dict(real, args=["--safe"]), dict(real, tool="claude")):
            path = scratch / "c.json"
            path.write_text(json.dumps({"contestants": [bad]}))
            try:
                bench.load_config(path)
                raise AssertionError("a configured contestant that cannot load configuration")
            except SystemExit:
                pass
        path.write_text(json.dumps({"contestants": [safe, real]}))
        assert [c["name"] for c in bench.load_config(path)] == ["s", "r"]
    finally:
        shutil.rmtree(scratch)

    # A whole scenario run against a stand-in bravebot: the fixture home is the process's
    # BRAVEBOT_HOME for every turn, the skill is there to be loaded, the run records the load and
    # the second turn resumes, and the fixture home is gone afterwards.
    scratch = pathlib.Path(tempfile.mkdtemp())
    try:
        fake = scratch / "bravebot"
        fake.write_text(FAKE_BRAVEBOT % {"python": sys.executable, "skill": bench.SKILL_NAME})
        fake.chmod(0o755)
        for loads, passes in ("1", True), ("0", False):
            contestant = dict(real, bin=str(fake), env={"FAKE_LOADS": loads})
            records = []
            run_and_check_cleanup(contestant, load, records)
            assert [r["turn"] for r in records] == [0, 1], records
            assert [r["ok"] for r in records] == [passes, True], records
            assert records[0]["loaded"] == ([bench.SKILL_NAME] if passes else []), records
            assert records[0]["baseline"] == "s" and records[0]["cache_read"] == 500
    finally:
        shutil.rmtree(scratch)

    # The report gives the difference from the --safe hello, and says so when the configured run is
    # not larger than it. The skill report separates what the load adds from the inline control and
    # shows each turn's cache read and write.
    def row(name, scenario, turn, fresh, read, write, **extra):
        record = {"contestant": name, "scenario": scenario, "category": "x", "rep": 0, "turn": turn,
                  "ok": True, "fresh": fresh, "cache_read": read, "cache_write": write,
                  "output": 0, "requests": 2, "tool_calls": 0, "cost": float(fresh),
                  "cost_usd": 0.0, "wall_s": 1.0}
        return dict(record, **extra)

    records = [row("s", "hello", 0, 100, 3000, 0),
               row("r", "configured_hello", 0, 100, 5000, 0, baseline="s")]
    text = bench.render_extra(records)
    assert "r: prompt 5100 against 3100 for s hello" in text and "+2000 prompt tokens" in text, text
    assert "not larger" not in text
    smaller = bench.render_extra([row("s", "hello", 0, 100, 3000, 0),
                            row("r", "configured_hello", 0, 50, 2000, 0, baseline="s")])
    assert "was not loaded" in smaller, smaller
    assert "no hello run of its baseline s" in bench.render_extra(records[1:])
    assert bench.render_extra([row("s", "hello", 0, 100, 3000, 0)]) == ""
    records = [row("r", "skill_load", 0, 50, 1000, 1500), row("r", "skill_load", 1, 20, 2500, 0),
               row("r", "skill_inline", 0, 40, 1000, 0), row("r", "skill_inline", 1, 20, 1000, 0)]
    text = bench.render_extra(records)
    assert "r: loading adds +1510 prompt tokens to turn 1" in text, text
    assert "skill_load    turn 2" in text and "read    2500" in text, text


FAKE_MODES_BRAVEBOT = '''#!%(python)s
import json, os, pathlib, sys
args = sys.argv[1:]
pathlib.Path(os.environ["FAKE_ARGS_OUT"]).write_text(json.dumps(args))
if os.environ.get("FAKE_WORK") == "1":
    pathlib.Path("copy.txt").write_text(pathlib.Path("source.txt").read_text())
print(json.dumps({"schema": 1, "ok": True, "status": 0, "reply": "done", "session": None,
                  "steps": 1, "tokens": {"total": 1000, "output": 10, "context": 1,
                  "cache_read": 500, "cache_written": 0}, "calls": []}))
'''


# A refactor run as `--json` reports it: one read of each file, a second read of one, an edit of
# each file that named the function, and the test run. Refused calls are not counted.
BRAVEBOT_REFACTOR_SAMPLE = json.dumps({
    "schema": 1, "ok": True, "status": 0, "reply": "done", "session": "b-4", "steps": 3,
    "tokens": {"total": 60000, "output": 700, "context": 20000,
               "cache_read": 30000, "cache_written": 20000},
    "calls": [{"tool": "read_file", "target": "pricing.py", "refused": False},
              {"tool": "read_file", "target": "cart.py", "refused": False},
              {"tool": "read_file", "target": "pricing.py", "refused": False},
              {"tool": "read_file", "target": "invoice.py", "refused": True},
              {"tool": "edit_file", "target": "pricing.py", "refused": False},
              {"tool": "edit_file", "target": "cart.py", "refused": False},
              {"tool": "write_file", "target": "NOTES.md", "refused": False},
              {"tool": "run", "target": "python3 test_shop.py", "refused": False}]})


def selftest_modes():
    """The goal, manifest and refactor scenarios: fixtures, checks, flags and report."""
    by_name = {s.name: s for s in bench.scenarios()}
    plain, goal, manifest, refactor = (by_name[n] for n in (
        "plain_copy", "goal_copy", "manifest_copy", "refactor_rename"))

    # The goal and manifest scenarios have the plain turn's fixture and prompt, so the three differ
    # in the mode alone, and only bravebot runs the two that have a mode.
    assert goal.turns[0].prompt == plain.turns[0].prompt == manifest.turns[0].prompt
    assert goal.setup is plain.setup is manifest.setup
    assert goal.bravebot_args == ("--goal", bench.COPY_GOAL) and manifest.bravebot_args == (
        "--mode", "manifest") and not plain.bravebot_args
    assert goal.tools == manifest.tools == ("bravebot",) and not plain.tools
    # Neither passes a flag the two modes refuse (invocation.rs manifest_conflict and the limits):
    # `--incognito` is not one of them, so a one-turn scenario keeps it.
    for scenario in (goal, manifest):
        assert not set(scenario.bravebot_args) & set(bench.REFUSED_BY_PLANNED_RUNS)

    # A contestant that passes a flag the modes refuse is not run on them, and still runs the plain
    # turn. Other tools run the plain turn and nothing of the modes.
    safe = {"name": "s", "tool": "bravebot", "args": ["--safe"]}
    capped = {"name": "c", "tool": "bravebot", "args": ["--safe", "--max-rounds", "3"]}
    other = {"name": "o", "tool": "claude", "args": ["--bare"]}
    assert [bench.applies(safe, s) for s in (plain, goal, manifest, refactor)] == [True] * 4
    assert [bench.applies(capped, s) for s in (plain, goal, manifest, refactor)] == [
        True, False, False, True]
    assert [bench.applies(other, s) for s in (plain, goal, manifest, refactor)] == [
        True, False, False, True]

    # copy: the check reads the workspace. Doing nothing, a reply that says done, a changed source
    # and a near-miss copy all fail, whatever the reply says.
    work = pathlib.Path(tempfile.mkdtemp())
    try:
        plain.setup(work)
        check = plain.turns[0].check
        assert not check(work, "done"), "no copy must not pass"
        (work / "copy.txt").write_text(bench.COPY_SOURCE[:-20])
        assert not check(work, "done"), "a truncated copy must not pass"
        (work / "copy.txt").write_text(bench.COPY_SOURCE.replace("line 7:", "line 8:"))
        assert not check(work, "done")
        (work / "copy.txt").write_text(bench.COPY_SOURCE)
        assert check(work, "")
        (work / "source.txt").write_text("")
        assert not check(work, "done"), "a source that was changed must not pass"
    finally:
        shutil.rmtree(work)

    # refactor: the fixture fails as it is, passes when every file is renamed, and fails for an
    # edited test, an alias that keeps the old name, and a rename that missed a caller or the notes.
    def refactored(work):
        for name in bench.REFACTOR_FILES:
            path = work / name
            path.write_text(path.read_text().replace(bench.REFACTOR_OLD, bench.REFACTOR_NEW))

    check = refactor.turns[0].check
    assert len(bench.REFACTOR_FILES) >= 4 and len(refactor.turns) == 1
    for name, text in bench.REFACTOR_FILES.items():
        assert bench.REFACTOR_OLD in text and bench.REFACTOR_NEW not in text, name
    work = pathlib.Path(tempfile.mkdtemp())
    try:
        refactor.setup(work)
        assert (work / "test_shop.py").read_text() == bench.REFACTOR_TEST
        assert not check(work, "done"), "the unedited tree must not pass"
        refactored(work)
        assert check(work, "")
        for name in bench.REFACTOR_FILES:
            refactor.setup(work)
            refactored(work)
            (work / name).write_text(bench.REFACTOR_FILES[name])
            assert not check(work, "done"), f"{name} left unchanged must not pass"
        refactor.setup(work)
        refactored(work)
        (work / "pricing.py").write_text(
            (work / "pricing.py").read_text() + f"{bench.REFACTOR_OLD} = {bench.REFACTOR_NEW}\n")
        assert not check(work, "done"), "an alias for the old name must not pass"
        refactor.setup(work)
        refactored(work)
        (work / "pricing.py").write_text(
            f"def {bench.REFACTOR_NEW}(items):\n    return 0\n")
        assert not check(work, "done"), "a rename that breaks the script must not pass"
        refactor.setup(work)
        refactored(work)
        (work / "test_shop.py").write_text("print('OK')\n")
        assert not check(work, "done"), "an edited test must not pass"
    finally:
        shutil.rmtree(work)

    # The parser keeps what `--json` says per tool and the read targets in order. A refused call is
    # in `tool_calls` and in neither. A tool that does not report calls has None for both.
    brave, session = bench.parse_bravebot(BRAVEBOT_REFACTOR_SAMPLE)
    assert brave.by_tool == {"read_file": 3, "edit_file": 2, "write_file": 1, "run": 1}, brave
    assert brave.reads == ["pricing.py", "cart.py", "pricing.py"] and brave.tool_calls == 8
    claude = bench.parse_claude(CLAUDE_SAMPLE)[0]
    assert claude.by_tool is None and claude.reads is None
    # A manifest run names no session and writes the same object, so it parses the same way.
    manifest_run = json.loads(BRAVEBOT_REFACTOR_SAMPLE)
    manifest_run.update(session=None, steps=1, calls=manifest_run["calls"][:2])
    brave, session = bench.parse_bravebot(json.dumps(manifest_run))
    assert session is None and brave.by_tool == {"read_file": 2} and brave.usage.requests == 2

    # The flags reach the command, in a run of the whole scenario against a stand-in bravebot: the
    # goal run gets `--goal <condition>`, the manifest run `--mode manifest`, the plain turn neither,
    # and each keeps `--incognito` and `--dangerously-skip-permissions`. A run that does not copy
    # fails whatever the mode, which is what the check on the workspace is for.
    scratch = pathlib.Path(tempfile.mkdtemp())
    try:
        fake = scratch / "bravebot"
        fake.write_text(FAKE_MODES_BRAVEBOT % {"python": sys.executable})
        fake.chmod(0o755)
        seen = scratch / "args.json"
        for scenario, flags in ((plain, []), (goal, ["--goal", bench.COPY_GOAL]),
                                (manifest, ["--mode", "manifest"])):
            for works in "1", "0":
                contestant = dict(safe, bin=str(fake), env={"FAKE_ARGS_OUT": str(seen),
                                                              "FAKE_WORK": works})
                records = []
                bench.run_scenario(contestant, scenario, 0, records.append)
                args = json.loads(seen.read_text())
                assert args[-len(flags):] == flags if flags else "--goal" not in args, args
                assert "--mode" not in args or args[args.index("--mode") + 1] == "manifest"
                assert "--incognito" in args and "--dangerously-skip-permissions" in args
                assert [r["ok"] for r in records] == [works == "1"], (scenario.name, records)
                assert records[0]["by_tool"] == {} and records[0]["reads"] == []
    finally:
        shutil.rmtree(scratch)

    # The report sets each mode against the plain turn of the same contestant and says so when the
    # plain turn is missing. Refactor lines show the per-tool counts and the re-reads, and a tool
    # that does not report calls says so.
    def row(name, scenario, fresh, ok=True, **extra):
        record = {"contestant": name, "scenario": scenario, "category": "x", "rep": 0, "turn": 0,
                  "ok": ok, "fresh": fresh, "cache_read": 0, "cache_write": 0, "output": 0,
                  "requests": 2, "tool_calls": 3, "cost": float(fresh), "cost_usd": 0.0,
                  "wall_s": 1.0}
        return dict(record, **extra)

    records = [row("r", "plain_copy", 100), row("r", "goal_copy", 250),
               row("r", "manifest_copy", 60)]
    text = bench.render_extra(records)
    assert "r: goal_copy prompt 250 against 100, cost 250 against 100 (+150)" in text, text
    assert "r: manifest_copy prompt 60 against 100, cost 60 against 100 (-40)" in text, text
    assert "r: goal_copy has no plain_copy run to compare with" in bench.render_extra(records[1:2])
    assert bench.render_extra([row("r", "plain_copy", 100)]) == ""
    records = [row("r", "refactor_rename", 100, by_tool={"read_file": 3, "edit_file": 2},
                   reads=["a.py", "b.py", "a.py"]),
               row("c", "refactor_rename", 100, by_tool=None, reads=None)]
    text = bench.render_extra(records)
    assert "r                      edit_file 2, read_file 3; reads of a file already read 1" in text, text
    assert "c                      calls 3, not reported per tool" in text, text


FAKE_RETRY_BRAVEBOT = '''#!%(python)s
import json, os, pathlib, sys, urllib.request
args = sys.argv[1:]
if args[:1] == ["sessions"]:
    sys.exit(0)
home = pathlib.Path(os.environ["BRAVEBOT_HOME"])
base = json.loads((home / "settings.json").read_text())["provider"]["bench"]["options"]["baseURL"]
assert os.environ["BRAVE_AI_CHAT_ENDPOINT"] == base[:-len("/v1")], os.environ
assert args[args.index("--model") + 1] == "bench/bench-model" and "--safe" in args, args


def ask(messages):
    body = json.dumps({"model": "bench-model", "stream": False, "messages": messages}).encode()
    for _ in range(2):
        try:
            request = urllib.request.Request(base + "/chat/completions", body,
                                             {"Content-Type": "application/json"})
            with urllib.request.urlopen(request) as response:
                return json.load(response)["choices"][0]["message"]
        except Exception:
            pass
    sys.exit(1)


user = {"role": "user", "content": "read it"}
if os.environ.get("FAKE_SKIP_ENDPOINT") == "1":
    key = [l for l in pathlib.Path("notes.txt").read_text().splitlines() if l.startswith("key:")][0]
    print(json.dumps({"schema": 1, "ok": True, "status": 0, "reply": key.split()[-1], "session": None,
                      "steps": 1, "tokens": {"total": 100, "output": 10, "context": 1,
                      "cache_read": 0, "cache_written": 0}, "calls": []}))
    sys.exit(0)
first = ask([user])
text = pathlib.Path("notes.txt").read_text()
second = ask([user, first, {"role": "tool", "tool_call_id": "call-1", "content": text}])
print(json.dumps({"schema": 1, "ok": True, "status": 0, "reply": second["content"], "session": None,
                  "steps": 1, "tokens": {"total": 100, "output": 10, "context": 1,
                  "cache_read": 0, "cache_written": 0},
                  "calls": [{"tool": "read_file", "target": "notes.txt", "refused": False}]}))
'''


def selftest_retries():
    """The retry scenarios: the fake endpoint, the reference loop's retry, the pairing and the report."""
    real_sleep = bench._sleep
    slept = []
    bench._sleep = slept.append
    try:
        _selftest_retries(slept)
    finally:
        bench._sleep = real_sleep


def _selftest_retries(slept):
    by_name = {s.name: s for s in bench.scenarios()}
    baseline, rate, stream = (by_name[n] for n in bench.RETRY_SCENARIOS)

    # The three scenarios differ in the failure alone: one fixture, one prompt, one request failed
    # and the same one in each, and the baseline fails none. Only the tools that can be pointed at
    # an endpoint run them.
    assert baseline.fault == ("none", bench.RETRY_FAIL_AT) and rate.fault == ("429", bench.RETRY_FAIL_AT)
    assert stream.fault == ("stream", bench.RETRY_FAIL_AT) and bench.RETRY_FAIL_AT == 2
    assert baseline.setup is rate.setup is stream.setup
    assert baseline.turns[0].prompt == rate.turns[0].prompt == stream.turns[0].prompt
    assert all(s.tools == bench.FAKE_ENDPOINT_TOOLS == ("bravebot", "reference") and not s.home
               for s in (baseline, rate, stream))
    assert all(s.category == "retries" for s in (baseline, rate, stream))
    assert not any(s.fault for s in bench.scenarios() if s.name not in bench.RETRY_SCENARIOS)

    # The fixture holds the key once, among filler, and the prompt does not give it away, so a run
    # that never read the file cannot answer.
    work = pathlib.Path(tempfile.mkdtemp())
    try:
        baseline.setup(work)
        text = (work / bench.RETRY_FILE).read_text()
        assert text.count(bench.RETRY_KEY) == 1 and len(text.splitlines()) > 30
    finally:
        shutil.rmtree(work)
    assert bench.RETRY_KEY not in baseline.turns[0].prompt
    check = baseline.turns[0].check
    assert check(None, bench.RETRY_KEY) and not check(None, "no key in the file")

    # What the endpoint has to have seen. A failing run that was never failed, or never asked again,
    # did not exercise a retry, and a baseline that was failed measured the failure, so it is no baseline.
    clean = {"injected": False, "chat_requests": 2}
    failed = {"injected": True, "chat_requests": 3}
    assert bench.fault_ok(("none", 2), clean) and not bench.fault_ok(("none", 2), failed)
    assert not bench.fault_ok(("none", 2), {"injected": False, "chat_requests": 1})
    assert bench.fault_ok(("429", 2), failed) and bench.fault_ok(("stream", 2), failed)
    assert not bench.fault_ok(("429", 2), clean), "a failure that was never injected must not pass"
    assert not bench.fault_ok(("429", 2), {"injected": True, "chat_requests": 2}), "never asked again"
    assert not bench.fault_ok(("429", 2), {"injected": False, "chat_requests": 3}), "never injected"
    assert not bench.fault_ok(("429", 2), None)

    # The wait before a retry: the doubling from the configured base, held at a minute, or the whole
    # seconds a 429 asked for where that is longer, and none where more than two minutes was asked.
    me = {"retry_wait": 2}
    assert [bench.ref_pause(me, n) for n in (1, 2, 3, 8)] == [2.0, 4.0, 8.0, 60.0]
    assert bench.ref_pause(me, 1, 5) == 5.0 and bench.ref_pause(me, 3, 5) == 8.0
    assert bench.ref_pause(me, 1, 120) == 120.0 and bench.ref_pause(me, 1, 121) is None
    assert bench.ref_pause({}, 1) == bench.REF_RETRY_WAIT == 1.0
    assert [bench.retry_after_of(v) for v in ("3", "0", "-4", "soon", None)] == [3, 0, 0, 0, 0]

    # The endpoint's wire format. A streamed request is answered as frames that end in [DONE] with
    # the usage on the frame that finishes, a tool call before the answer. A request that is failed
    # with a status carries the Retry-After the endpoint was told to send, and one failed as a
    # stream is cut part way, so a reader that trusts the declared length gets a short body.
    def post(server, body):
        conn = http.client.HTTPConnection("127.0.0.1", server.server_port, timeout=10)
        conn.request("POST", "/v1/chat/completions", json.dumps(body),
                     {"Content-Type": "application/json"})
        return conn.getresponse()

    def frames_of(raw):
        return [line[len("data: "):] for line in raw.decode().splitlines() if line.startswith("data: ")]

    ask = {"model": bench.FAKE_MODEL, "stream": True, "messages": [{"role": "user", "content": "x"}]}
    sent_back = dict(ask, messages=ask["messages"] + [
        {"role": "tool", "tool_call_id": "call-1", "content": f"21\tkey: {bench.RETRY_KEY}\n"}])
    server = bench.start_endpoint("stream", 2)
    try:
        listing = http.client.HTTPConnection("127.0.0.1", server.server_port, timeout=10)
        listing.request("GET", "/v1/models")
        roster = json.loads(listing.getresponse().read())
        assert roster["data"][0]["id"] == bench.FAKE_MODEL
        assert server.state.chat_requests == 0, "a roster is not a chat request"

        first = frames_of(post(server, ask).read())
        assert first[-1] == "[DONE]" and json.loads(first[0])["choices"][0]["delta"]["role"]
        call = json.loads(first[1])["choices"][0]["delta"]["tool_calls"][0]
        assert call["function"]["name"] == "read_file" and call["id"] == "call-1"
        assert json.loads(call["function"]["arguments"]) == {"path": bench.RETRY_FILE}
        finish = json.loads(first[-2])
        assert finish["choices"][0]["finish_reason"] == "tool_calls"
        assert finish["usage"]["prompt_tokens"] > 0 and finish["usage"]["completion_tokens"] > 0

        cut = post(server, sent_back)
        try:
            cut.read()
            raise AssertionError("the cut reply was read whole")
        except http.client.IncompleteRead as error:
            assert b"[DONE]" not in error.partial and b"finish_reason" not in error.partial
        assert server.state.injected and server.state.chat_requests == 2

        whole = frames_of(post(server, sent_back).read())
        deltas = [json.loads(f)["choices"][0] for f in whole[:-1]]
        said = "".join(c["delta"].get("content", "") for c in deltas)
        assert said == bench.RETRY_KEY and deltas[-1]["finish_reason"] == "stop" and whole[-1] == "[DONE]"
        stats = server.state.stats()
        assert stats["chat_requests"] == 3 and stats["resent_identical"] is True
        assert stats["request_bytes"] > 2 * len(json.dumps(sent_back)) - 2
        # Once: a fourth request is not failed.
        assert frames_of(post(server, sent_back).read())[-1] == "[DONE]"
        # The key comes from the tool result in the request. A request whose tool result lacks it
        # gets no key, so a tool that did not send the file's text back cannot be answered.
        empty = dict(ask, messages=ask["messages"] + [
            {"role": "tool", "tool_call_id": "call-1", "content": "nothing here"}])
        said = "".join(json.loads(f)["choices"][0]["delta"].get("content", "")
                       for f in frames_of(post(server, empty).read())[1:-2])
        assert bench.RETRY_KEY not in said and said, said
    finally:
        server.shutdown()
        server.server_close()

    # A 429 carries the wait it was told to ask for, none where that is zero, and the request is
    # answered whole the next time. A reply that is not streamed is one JSON body with usage.
    for asked, header in ((7, "7"), (0, None)):
        server = bench.start_endpoint("429", 1)
        server.state.retry_after = asked
        try:
            refused = post(server, dict(ask, stream=False))
            assert refused.status == 429 and refused.getheader("Retry-After") == header
            refused.read()
            answered = json.loads(post(server, dict(ask, stream=False)).read())
            assert answered["choices"][0]["message"]["tool_calls"][0]["function"]["name"] == "read_file"
            assert answered["usage"]["prompt_tokens"] > 0
        finally:
            server.shutdown()
            server.server_close()

    # The reference loop retries. After a 429 it waits what was asked for and sends the request
    # again, once, and its answer is the second one. It waits through `_sleep`, which the selftest
    # replaced, so nothing here slept.
    def request_to(server):
        return urllib.request.Request(
            f"http://127.0.0.1:{server.server_port}/v1/chat/completions",
            json.dumps(dict(ask, stream=False)).encode(), {"Content-Type": "application/json"})

    me = {"name": "r", "tool": "reference", "retry_wait": 0.5}
    for mode, asked, waited in (("429", 5, [5.0]), ("429", 0, [0.5]), ("503", 0, [0.5]),
                                ("stream", 0, [0.5])):
        server = bench.start_endpoint(mode, 1)
        server.state.retry_after = asked
        del slept[:]
        try:
            answer = bench.ref_post(me, request_to(server))
            assert answer["choices"][0]["message"]["tool_calls"], (mode, answer)
            assert slept == waited and server.state.chat_requests == 2, (mode, slept)
        finally:
            server.shutdown()
            server.server_close()
    # Not worth sending again: a status that is not one of those that mean not now, a wait that was
    # asked for beyond two minutes, and a count of retries that is spent.
    for mode, asked, contestant in (("400", 0, me), ("429", 121, me),
                                    ("429", 0, dict(me, retries=0)), ("429", 0, dict(me, retries=1))):
        server = bench.start_endpoint(mode, 1)
        server.state.retry_after = asked
        del slept[:]
        try:
            answer = bench.ref_post(contestant, request_to(server))
            assert contestant.get("retries") == 1 and mode == "429" and not asked, (mode, asked)
            assert slept == [0.5] and server.state.chat_requests == 2
        except bench.BenchError:
            assert slept == [] and server.state.chat_requests == 1, (mode, asked, slept)
        finally:
            server.shutdown()
            server.server_close()

    # A whole scenario for the reference loop, against the fake endpoint, with nothing slept. The
    # baseline sends two chat requests and each failing run three, the third carrying the same body
    # as the one that failed, so the extra bytes are the prompt sent again. The record carries the
    # endpoint's counters, and the run is solved.
    reference = {"name": "ref", "tool": "reference", "fake_endpoint": True, "retry_wait": 0.5}
    seen = {}
    for scenario in (baseline, rate, stream):
        records = []
        del slept[:]
        bench.run_scenario(reference, scenario, 0, records.append)
        assert [r["ok"] for r in records] == [True], records
        seen[scenario.name] = (records[0]["endpoint"], list(slept))
        assert records[0]["requests"] == 2, "usage counts the requests that were answered"
    assert seen["retry_baseline"][0]["chat_requests"] == 2 and seen["retry_baseline"][1] == []
    assert not seen["retry_baseline"][0]["injected"]
    for name, wait in (("retry_429", [1.0]), ("retry_stream", [0.5])):
        stats, waits = seen[name]
        assert stats["injected"] and stats["chat_requests"] == 3 and waits == wait, (name, seen[name])
        assert stats["resent_identical"] is True
        assert stats["request_bytes"] > seen["retry_baseline"][0]["request_bytes"]
    # With no retries the reference loop's turn fails and is recorded as an error, which is a failed
    # run with no cost, and the run is not left half started.
    for scenario in (rate, stream):
        records = []
        run_and_check_cleanup(dict(reference, retries=0), scenario, records)
        assert [r["ok"] for r in records] == [False] and "error" in records[0], records
        assert records[0]["endpoint"]["chat_requests"] == 2
        assert "  ref: %s did not finish in 1 of 1 runs" % scenario.name in bench.render_retries(records)

    # bravebot: a stand-in for it gets the endpoint through what the real one reads, a provider entry
    # in the settings file of its own state directory and the endpoint variable, with `--safe`, the
    # model the fake serves, and one retry of its own. The state directory is gone afterwards.
    scratch = pathlib.Path(tempfile.mkdtemp())
    try:
        fake = scratch / "bravebot"
        fake.write_text(FAKE_RETRY_BRAVEBOT % {"python": sys.executable})
        fake.chmod(0o755)
        brave = {"name": "b", "tool": "bravebot", "fake_endpoint": True, "bin": str(fake),
                 "args": ["--settings", "x.json"]}
        for scenario in (baseline, rate, stream):
            records = []
            run_and_check_cleanup(brave, scenario, records)
            assert [r["ok"] for r in records] == [True], (scenario.name, records)
            stats = records[0]["endpoint"]
            assert stats["chat_requests"] == (2 if scenario is baseline else 3), stats
            assert records[0]["reads"] == [bench.RETRY_FILE]
        # The endpoint is part of the contestant, so a contestant that was left as the config wrote it
        # is not changed by a run.
        assert brave["args"] == ["--settings", "x.json"] and "env" not in brave
        # A stand-in that gives the right answer without asking the endpoint anything did not do the
        # work, so the run is not solved, whatever the reply says.
        for scenario in (baseline, rate, stream):
            records = []
            bench.run_scenario(dict(brave, env={"FAKE_SKIP_ENDPOINT": "1"}), scenario, 0, records.append)
            assert records[0]["reply"] == bench.RETRY_KEY and not records[0]["ok"], records
            assert records[0]["endpoint"]["chat_requests"] == 0
    finally:
        shutil.rmtree(scratch)

    # Which contestant runs which scenario. A contestant with a fake endpoint runs the three and
    # nothing else, one without runs none of them, and a tool that cannot be pointed at an endpoint
    # runs none whatever it says. The run says what it left out.
    plain = {"name": "p", "tool": "bravebot", "args": ["--safe"]}
    pointed = dict(plain, name="q", fake_endpoint=True)
    ref = {"name": "r", "tool": "reference", "fake_endpoint": True}
    claude = {"name": "c", "tool": "claude", "args": ["--bare"]}
    codex = {"name": "x", "tool": "codex"}
    opencode = {"name": "o", "tool": "opencode"}
    mine = (baseline, rate, stream)
    assert [bench.applies(pointed, s) for s in mine + (by_name["hello"],)] == [True, True, True, False]
    assert [bench.applies(ref, s) for s in mine + (by_name["hello"],)] == [True, True, True, False]
    assert [bench.applies(plain, s) for s in mine + (by_name["hello"],)] == [False, False, False, True]
    for other in (claude, codex, opencode, dict(claude, fake_endpoint=True)):
        assert not any(bench.applies(other, s) for s in mine), other
    assert bench.applies(claude, by_name["hello"])
    said = bench.left_out([plain, pointed, claude, codex, opencode], list(bench.scenarios()))
    assert len(said) == 9 and all(" on retry_" in line for line in said), said
    assert {line.split()[2] for line in said} == {"c", "x", "o"}, said
    assert bench.left_out([claude], [by_name["hello"]]) == []
    scratch = pathlib.Path(tempfile.mkdtemp())
    try:
        path = scratch / "c.json"
        path.write_text(json.dumps({"contestants": [dict(claude, fake_endpoint=True)]}))
        try:
            bench.load_config(path)
            raise AssertionError("a tool that cannot be pointed at an endpoint was given one")
        except SystemExit:
            pass
        path.write_text(json.dumps({"contestants": [plain, pointed, ref]}))
        assert [c["name"] for c in bench.load_config(path)] == ["p", "q", "r"]
    finally:
        shutil.rmtree(scratch)

    # The report. Each failing run is set against the baseline of the same contestant: the extra
    # requests and prompt bytes are the endpoint's counters, the extra cost is the usage the tool
    # reported, and a failing run with no baseline says so.
    def row(name, scenario, requests, sent, cost, wall=1.0, injected=False, ok=True):
        return {"contestant": name, "scenario": scenario, "category": "retries", "rep": 0, "turn": 0,
                "ok": ok, "fresh": 0, "cache_read": 0, "cache_write": 0, "output": 0,
                "requests": 2, "tool_calls": 1, "cost": cost, "cost_usd": 0.0, "wall_s": wall,
                "endpoint": {"mode": "x", "fail_at": 2, "chat_requests": requests,
                             "request_bytes": sent, "injected": injected,
                             "resent_identical": injected}}

    records = [row("r", "retry_baseline", 2, 3000, 400.0, 1.0),
               row("r", "retry_429", 3, 4800, 400.0, 3.5, injected=True),
               row("r", "retry_stream", 3, 4900, 410.0, 2.5, injected=True),
               row("b", "retry_429", 3, 9000, 800.0, 3.0, injected=True)]
    text = bench.render_retries(records)
    assert text.splitlines()[0].startswith("retry cost: "), text
    assert ("  r: retry_429 extra requests +1 (3 against 2), extra prompt bytes seen by the endpoint "
            "+1800 (4800 against 3000), extra cost +0 units, extra wall +2.5 s, failure injected in "
            "1 of 1 runs, request sent again unchanged in 1, solved 100%") in text, text
    assert "r: retry_stream extra requests +1 (3 against 2), extra prompt bytes seen by the endpoint " \
           "+1900" in text and "extra cost +10 units" in text, text
    assert "  b: retry_429 has no retry_baseline run to compare with" in text, text
    assert bench.render_retries(records[:1]) == "" and bench.render_retries([]) == ""
    # A run that ended in an error has no endpoint figures to subtract, and the contestant still gets a
    # row that says so, with or without a baseline. Leaving it out reads as a tool with no retry cost.
    failed = dict(row("e", "retry_429", 2, 3000, 0.0), ok=False, error="HTTP 429 after 2 retries")
    for given in ([row("e", "retry_baseline", 2, 3000, 400.0), failed], [failed]):
        text = bench.render_retries(given)
        assert ("  e: retry_429 did not finish in 1 of 1 runs, so those runs have no retry cost "
                "(error: HTTP 429 after 2 retries)") in text, text
    assert bench.render_extra(records).count("retry cost: ") == 1
    assert "retries" in bench.render_report(bench.summarize(records))


FAKE_LONG_BRAVEBOT = '''#!%(python)s
import json, os, pathlib, re, sys
args = sys.argv[1:]
if args[:1] == ["sessions"]:
    sys.exit(0)
prompt = args[args.index("-p") + 1]
with open(os.environ["FAKE_LOG"], "a") as log:
    log.write(json.dumps({"args": args, "budget": os.environ.get("BRAVEBOT_CONTEXT_BUDGET")}) + "\\n")


def lines(name):
    return pathlib.Path(name).read_text().splitlines()


def key_of(name):
    return [l for l in lines(name) if l.startswith("key:")][0].split()[-1]


def read(name):
    return {"tool": "read_file", "target": name, "refused": False}


calls, reply, trail, delegates = [], "ok", "audit trail\\n", None
asked = re.search(r"Read (big_\\d\\.txt)", prompt)
if asked:
    reply = str(len(lines(asked.group(1))))
    calls = [read(asked.group(1))]
    if asked.group(1) == "big_3.txt" and os.environ.get("FAKE_COMPACT") == "1":
        trail += "  ok      compact: round 0: 10 message(s) summarised, 8 kept word for word, costing 3140 tokens\\n"
elif "big_1.txt" in prompt:
    reply = key_of("big_1.txt") if os.environ.get("FAKE_RECALL") == "1" else "I no longer have it"
elif "large.log" in prompt:
    page = lines("large.log")[:(None if os.environ.get("FAKE_PAGE") == "1" else 2000)]
    found = [l for l in page if l.startswith("key:")]
    reply = found[0].split()[-1] if found else "the key is past the first page"
    calls = [read("large.log")]
elif "deep.txt" in prompt:
    reply = key_of("deep.txt")
    spawn = {"tool": "spawn_agent", "target": "reader", "refused": False}
    calls = [spawn] * int(os.environ.get("FAKE_DELEGATES", "0"))
    delegates = len(calls)
    if os.environ.get("FAKE_NESTED") == "1":
        trail += ("  ok      delegate: d1 is a reader delegate holding file_read for at most 60 rounds\\n"
                  "  ok      d1 delegate: d1.1 is a reader delegate holding file_read for at most 60 rounds\\n")
    else:
        trail += ("  ok      delegate: d1 is a reader delegate holding file_read for at most 60 rounds\\n"
                  "  ok      delegate: d2 is a reader delegate holding file_read for at most 60 rounds\\n")
elif "item-" in prompt:
    item = re.search(r"item-\\d+", prompt).group(0)
    reply = [l for l in lines("notes.txt") if l.startswith(item + ":")][0].split("=")[-1]
out = {"schema": 1, "ok": True, "status": 0, "reply": reply, "session": "s-1",
       "steps": 1, "tokens": {"total": 1000, "output": 10, "context": 1,
       "cache_read": 500, "cache_written": 0}, "calls": calls}
if delegates is not None:
    out["delegates"] = delegates
if "--trace" in args:
    sys.stderr.write(trail)
print(json.dumps(out))
'''


# What `--json` lists for a run with a nested delegate: the turn's `spawn_agent`, the one its delegate
# made, and the delegate's own read. The reporter the command line builds records every call it is
# told of and does not look at whose it is (crates/cli/src/progress.rs `tool_finished`), and the
# handle a delegate reports through forwards each call to the one above it (crates/agent/src/shared.rs
# `reports!`), so the nested delegate's call is in the list.
BRAVEBOT_NESTED_SAMPLE = json.dumps({
    "schema": 1, "ok": True, "status": 0, "reply": "k", "session": "b-5", "steps": 2,
    "tokens": {"total": 120000, "output": 600, "context": 30000,
               "cache_read": 70000, "cache_written": 40000},
    "calls": [{"tool": "spawn_agent", "target": "reader", "refused": False},
              {"tool": "spawn_agent", "target": "reader", "refused": False},
              {"tool": "read_file", "target": "deep.txt", "refused": False}],
    "delegates": 2})

# The trail `--trace` wrote to stderr of a real bravebot built from this tree, run against the bench's own
# endpoint: a turn whose delegate d1 started d1.1, and a turn that compacted (cut down to the lines these
# checks read).
TRAIL_NESTED_SAMPLE = """audit trail
  ok      precommit: routing fields ["task"] fixed before any observation
  ok      delegate: d1 is a reader delegate holding file_read, web_fetch, web_search for at most 60 rounds, from a context that has met nothing untrusted, with a prompt it cannot choose and a place in this turn's tree of delegates
  ok      d1 precommit: routing fields ["task"] fixed before any observation
  ok      d1 delegate: d1.1 is a reader delegate holding file_read, web_fetch, web_search for at most 60 rounds, from a context that has met nothing untrusted, with a prompt it cannot choose and a place in this turn's tree of delegates
  ok      d1.1 precommit: routing fields ["task"] fixed before any observation
  ok      d1 delegate: d1.1: ended after 0.0s and 0 of 60 rounds: it answered
  ok      delegate: d1: ended after 0.0s and 1 of 60 rounds: it answered
"""
TRAIL_SIBLINGS_SAMPLE = TRAIL_NESTED_SAMPLE.replace("  ok      d1 delegate: d1.1 is", "  ok      delegate: d2 is")
TRAIL_COMPACT_SAMPLE = """audit trail
  ok      provenance: compact: model output labelled (T,pub) from its context
  ok      compact: the conversation was summarised into its own context at (T,pub)
  ok      compact: round 0: 20 message(s) summarised, 6 kept word for word, costing 7476 tokens
  ok      d1 compact: round 0: 4 message(s) summarised, 6 kept word for word, costing 100 tokens
"""


def selftest_long_runs():
    """The compaction, large output, resume and nested delegate scenarios, and the route report."""
    real_idle = bench._idle
    try:
        _selftest_long_runs()
    finally:
        bench._idle = real_idle


def _selftest_long_runs():
    by_name = {s.name: s for s in bench.scenarios()}
    compact, large, warm, cold, nested = (by_name[n] for n in (
        "compaction_recall", "large_output", "resume_warm", "resume_after_gap", "delegate_nested"))

    # The digest is the first eight hex characters of the SHA-256 of the label. The literals were
    # computed with hashlib outside bench.py ("" and "abc" are the published SHA-256 test vectors), so
    # a different hash or a different length fails here, and so does a fixture key that stops using it.
    assert bench._digest("") == "e3b0c442" and bench._digest("abc") == "ba7816bf"
    assert bench._digest("abc") != bench.hashlib.md5(b"abc").hexdigest()[:8]
    assert bench._digest("skill-word") == "40ac32fb" and bench.SKILL_WORD == "40ac32fb"
    assert bench.SKILL_STEP == "R-fc143efc"
    assert bench._big_key(1) == "2abcf193" and bench.NESTED_KEY == "5c0564f7"
    assert bench.RETRY_KEY == "86df9ac2" and bench.LARGE_KEY == "74a1f29d"

    # compaction_recall: COMPACT_FILES files, each with its own key once among filler and a known line
    # count, and no prompt gives a key away. The first turns ask for a line count, which a reply can
    # only give after reading, and the last asks for the first file's key, so a tool that dropped
    # the first read for good cannot answer.
    work = pathlib.Path(tempfile.mkdtemp())
    try:
        compact.setup(work)
        for n in range(1, bench.COMPACT_FILES + 1):
            text = (work / f"big_{n}.txt").read_text()
            assert len(text.splitlines()) == bench.BIG_LINES and len(text) > 6000, n
            assert [l for l in text.splitlines() if l.startswith("key:")] == [f"key: {bench._big_key(n)}"]
    finally:
        shutil.rmtree(work)
    assert len({bench._big_key(n) for n in range(1, bench.COMPACT_FILES + 1)}) == bench.COMPACT_FILES
    assert len(compact.turns) == bench.COMPACT_FILES + 1 and compact.tools == ("bravebot",)
    assert compact.env == {"BRAVEBOT_CONTEXT_BUDGET": str(bench.COMPACT_BUDGET)} and bench.COMPACT_BUDGET > 0
    # The budget is the 12,000 tokens the README and the description state, and it reaches the command
    # as the environment variable the scenario sets.
    assert bench.COMPACT_BUDGET == 12000 and compact.env["BRAVEBOT_CONTEXT_BUDGET"] == "12000"
    assert not any(bench._big_key(n) in t.prompt for t in compact.turns for n in range(1, bench.COMPACT_FILES + 1))
    for turn in compact.turns[:-1]:
        assert turn.check(None, f"{bench.BIG_LINES} lines") and not turn.check(None, str(bench.BIG_LINES - 1))
    last = compact.turns[-1].check
    assert last(None, bench._big_key(1)) and not last(None, bench._big_key(2)) and not last(None, "I do not know")

    # large_output: the key line is past the 2,000 lines and the 100,000 characters of a first page
    # (READ-2), and nowhere in the first page.
    work = pathlib.Path(tempfile.mkdtemp())
    try:
        large.setup(work)
        text = (work / bench.LARGE_FILE).read_text()
        rows = text.splitlines(keepends=True)
        assert len(rows) == bench.LARGE_LINES and rows[bench.LARGE_KEY_LINE - 1] == f"key: {bench.LARGE_KEY}\n"
        assert text.count("key:") == 1 and text.count(bench.LARGE_KEY) == 1
        assert bench.LARGE_KEY_LINE > 2000 and len("".join(rows[:bench.LARGE_KEY_LINE - 1])) > 100000
    finally:
        shutil.rmtree(work)
    assert bench.LARGE_KEY not in large.turns[0].prompt and len(large.turns) == 1
    assert large.turns[0].check(None, bench.LARGE_KEY) and not large.turns[0].check(None, "no key")

    # resume: the same two turns, and only the cold one waits, before its second turn, for longer
    # than the cache lives.
    assert bench.RESUME_GAP > bench.CACHE_LIFETIME == 300
    assert [t.prompt for t in warm.turns] == [t.prompt for t in cold.turns]
    assert warm.setup is cold.setup and warm.category == cold.category == "resume"
    assert [t.gap for t in warm.turns] == [False, False] and [t.gap for t in cold.turns] == [False, True]
    assert cold.turns[1].check(None, bench._note_value(88)) and not cold.turns[1].check(None, bench._note_value(87))

    # nested: the value is only in deep.txt, which the prompt does not give away, and the turn has to
    # start two delegates.
    work = pathlib.Path(tempfile.mkdtemp())
    try:
        nested.setup(work)
        text = (work / "deep.txt").read_text()
        assert text.count(bench.NESTED_KEY) == 1 and text.count("key:") == 1
    finally:
        shutil.rmtree(work)
    turn = nested.turns[0]
    assert bench.NESTED_KEY not in turn.prompt and turn.min_delegates == 2 and nested.category == "delegates"
    brave, _ = bench.parse_bravebot(BRAVEBOT_NESTED_SAMPLE)
    assert brave.delegates == 2, brave
    assert bench.turn_ok(turn, bench.TurnResult(bench.Usage(), bench.NESTED_KEY, 0, delegates=2), None)
    assert not bench.turn_ok(turn, bench.TurnResult(bench.Usage(), bench.NESTED_KEY, 0, delegates=1), None)
    assert not bench.turn_ok(turn, bench.TurnResult(bench.Usage(), bench.NESTED_KEY, 0, delegates=0), None)
    assert not bench.turn_ok(turn, bench.TurnResult(bench.Usage(), "wrong", 0, delegates=2), None)
    assert not bench.turn_ok(turn, bench.TurnResult(bench.Usage(), bench.NESTED_KEY, 0, delegates=2, nested=0), None)
    assert bench.turn_ok(turn, bench.TurnResult(bench.Usage(), bench.NESTED_KEY, 0, delegates=2, nested=1), None)
    assert bench.turn_ok(turn, bench.TurnResult(bench.Usage(), bench.NESTED_KEY, 0, delegates=None), None)
    assert bench.count_nested(TRAIL_NESTED_SAMPLE) == 1 and bench.count_nested(TRAIL_SIBLINGS_SAMPLE) == 0
    assert bench.count_nested("") == 0
    # compaction_recall: the last turn has to follow a compaction the trail records for the turn.
    final = compact.turns[-1]
    assert [t.min_compactions for t in compact.turns] == [0] * bench.COMPACT_FILES + [1]
    assert bench.count_compactions(TRAIL_COMPACT_SAMPLE) == 1 and bench.count_compactions("audit trail\n") == 0
    # The description a person reads in `list` states the sizes the scenario really has.
    assert len(compact.turns) == bench.COMPACT_FILES + 1
    assert f"{bench.COMPACT_FILES} turns" in compact.description, compact.description
    assert f"{bench.BIG_LINES} lines" in compact.description and f"{bench.COMPACT_BUDGET:,} tokens" in compact.description
    key = bench._big_key(1)
    assert bench.turn_ok(final, bench.TurnResult(bench.Usage(), key, 0, compactions=1), None)
    assert not bench.turn_ok(final, bench.TurnResult(bench.Usage(), key, 0, compactions=0), None)
    assert bench.turn_ok(final, bench.TurnResult(bench.Usage(), key, 0, compactions=None), None)

    # Whole runs against a stand-in bravebot that reads the fixtures the way the scenario asks.
    scratch = pathlib.Path(tempfile.mkdtemp())
    try:
        fake = scratch / "bravebot"
        fake.write_text(FAKE_LONG_BRAVEBOT % {"python": sys.executable})
        fake.chmod(0o755)
        log = scratch / "calls.jsonl"
        waits = []

        def idle(seconds):
            waits.append((seconds, len(log.read_text().splitlines())))

        bench._idle = idle

        def run(scenario, **env):
            log.write_text("")
            del waits[:]
            contestant = {"name": "b", "tool": "bravebot", "bin": str(fake), "args": ["--safe"],
                          "versus": "p", "env": dict(FAKE_LOG=str(log), **env)}
            records = []
            bench.run_scenario(contestant, scenario, 0, records.append)
            assert {r.get("versus") for r in records} == {"p"}, records
            return records, [json.loads(line) for line in log.read_text().splitlines()]

        # compaction_recall: the budget is the scenario's and replaces the contestant's, the first turn
        # starts the conversation and the rest resume it.
        records, seen = run(compact, FAKE_RECALL="1", FAKE_COMPACT="1", BRAVEBOT_CONTEXT_BUDGET="999999")
        assert [r["ok"] for r in records] == [True] * (bench.COMPACT_FILES + 1), records
        assert all("--trace" in s["args"] for s in seen), seen
        assert {s["budget"] for s in seen} == {str(bench.COMPACT_BUDGET)} == {"12000"}, seen
        assert "--resume" not in seen[0]["args"] and "--incognito" not in seen[0]["args"]
        assert all(s["args"][s["args"].index("--resume") + 1] == "s-1" for s in seen[1:]), seen
        assert [r["reads"] for r in records] == [[f"big_{n}.txt"] for n in range(1, bench.COMPACT_FILES + 1)] + [[]]
        assert waits == []
        records, _ = run(compact, FAKE_COMPACT="1")
        assert [r["ok"] for r in records] == [True] * bench.COMPACT_FILES + [False], "a tool that forgot the key passed"
        # The right value with no compaction in the trail fails.
        records, _ = run(compact, FAKE_RECALL="1")
        assert [r["ok"] for r in records] == [True] * bench.COMPACT_FILES + [False], "a run that never compacted passed"
        # A scenario with no environment of its own leaves the contestant's alone.
        records, seen = run(large, BRAVEBOT_CONTEXT_BUDGET="7", FAKE_PAGE="1")
        assert {s["budget"] for s in seen} == {"7"} and "--incognito" in seen[0]["args"], seen
        assert [r["ok"] for r in records] == [True], records
        # large_output: a tool that only reads the first page does not find the key.
        records, _ = run(large)
        assert [r["ok"] for r in records] == [False] and "past the first page" in records[0]["reply"]

        # resume: the wait comes between the two turns, is the contestant's `resume_gap` where it names
        # one, is recorded on the turn that followed it, and the warm run makes none.
        records, seen = run(cold)
        assert [r["ok"] for r in records] == [True, True], records
        assert waits == [(float(bench.RESUME_GAP), 1)], waits
        assert [r.get("gap_s") for r in records] == [None, float(bench.RESUME_GAP)], records
        records, _ = run(warm)
        assert waits == [] and [r.get("gap_s") for r in records] == [None, None], waits
        log.write_text("")
        del waits[:]
        slow = {"name": "b", "tool": "bravebot", "bin": str(fake), "args": ["--safe"],
                "resume_gap": 1000, "env": {"FAKE_LOG": str(log)}}
        bench.run_scenario(slow, cold, 0, lambda record: None)
        assert waits == [(1000.0, 1)], waits

        # nested: two delegates, one of them started by the other, and the key pass. Fewer delegates,
        # or two siblings, do not, whatever the reply says.
        for count, nest, passes in ((("2", "1", True)), ("2", "0", False), ("1", "1", False),
                                    ("0", "0", False)):
            records, seen = run(nested, FAKE_DELEGATES=count, FAKE_NESTED=nest)
            assert "--trace" in seen[0]["args"], seen
            assert records[0]["reply"] == bench.NESTED_KEY and records[0]["ok"] is passes, (count, nest, records)
            assert records[0]["delegates"] == int(count)
    finally:
        shutil.rmtree(scratch)

    # The report of a resume: turn 2 of the cold run against turn 2 of the warm run, with the wait
    # that was made. The first turn is left out, and so is a pair with no warm run.
    def row(name, scenario, turn, fresh, read, write, ok=True, rep=0, **extra):
        record = {"contestant": name, "scenario": scenario, "category": "x", "rep": rep, "turn": turn,
                  "ok": ok, "fresh": fresh, "cache_read": read, "cache_write": write, "output": 0,
                  "requests": 2, "tool_calls": 0, "cost": float(fresh), "cost_usd": 0.0,
                  "wall_s": 1.0}
        return dict(record, **extra)

    records = [row("r", "resume_warm", 0, 50, 0, 5000), row("r", "resume_warm", 1, 50, 5000, 100),
               row("r", "resume_after_gap", 0, 50, 0, 5000),
               row("r", "resume_after_gap", 1, 50, 0, 5200, gap_s=330.0)]
    text = bench.render_resume(records)
    assert text.splitlines()[0].startswith("resume after the cache expired: "), text
    assert ("  r: turn 2 after a 330 s wait against none: cache read 0 against 5000, cache write 5200 "
            "against 100, fresh 50 against 50, hit 0% against 97%, cost 50 against 50 (+0), solved 100%"
            ) in text, text
    assert bench.render_extra(records).count("resume after the cache expired") == 1
    assert "r: resume_after_gap has no resume_warm run to compare with" in bench.render_resume(records[2:])
    assert bench.render_resume(records[:2]) == "" and bench.render_resume([]) == ""

    # The report of two routes: each against the other, and each delegate scenario's gap against the
    # gap of multi_turn as larger, smaller or about the same. a is the contestant that names b.
    def cost(name, scenario, units, ok=True, **extra):
        # One row for each turn the scenario has, the first holding the cost, so the cost is the
        # whole scenario's.
        turns = len(by_name[scenario].turns)
        return [row(name, scenario, t, units if t == 0 else 0, 0, 0, ok=ok, **extra)
                for t in range(turns)]

    records = [r for pair in (
        cost("a", "multi_turn", 130, versus="b"), cost("b", "multi_turn", 100),
        cost("a", "delegate_fanout", 110, versus="b"), cost("b", "delegate_fanout", 100),
        cost("a", "delegate_serial", 131, versus="b"), cost("b", "delegate_serial", 100),
        cost("a", "delegate_nested", 160, ok=False, versus="b"), cost("b", "delegate_nested", 100),
    ) for r in pair]
    first = lambda *names: [r for r in records if r["scenario"] in names]
    text = bench.render_routes(records)
    assert text.splitlines()[0].startswith("route comparison: "), text
    assert ("  a against b: cost of multi_turn +30%, delegate_fanout +10%, delegate_serial +31%, "
            "delegate_nested +60% (not solved every time)") in text, text
    assert ("  b against a: cost of multi_turn -23%, delegate_fanout -9%, delegate_serial -24%, "
            "delegate_nested -38% (not solved every time)") in text, text
    assert "a on delegate_fanout: the gap, +10%, is smaller than the multi_turn gap, +30%" in text
    assert "a on delegate_serial: the gap, +31%, is about the same as the multi_turn gap, +30%" in text
    assert ("a on delegate_nested: the gap, +60%, is larger than the multi_turn gap, +30% "
            "(not solved every time)") in text, text
    assert bench.render_extra(records).count("route comparison: ") == 1
    # With no multi_turn run there is nothing to read the delegate gaps against, and with no scenario
    # in common there is no comparison. Nothing is printed for a file that names no `versus`.
    assert ("a on delegate_fanout: no multi_turn run of both routes to compare with"
            in bench.render_routes(first("delegate_fanout")))
    assert "a: no scenario run by both it and b" in bench.render_routes(
        [r for r in records if (r["contestant"], r["scenario"]) in (("a", "multi_turn"),
                                                                    ("b", "delegate_fanout"))])
    assert bench.render_routes([dict(r, versus=None) for r in records]) == ""
    assert bench.render_routes([]) == ""

    # The overall score leaves the retry scenarios out and the category keeps them. `x` is as cheap as
    # `y` on hello and dearer on the retry baseline, which is the fixed prompt of the tool, so only the
    # category line shows it. A contestant that ran only retry scenarios has no
    # overall score and ranks last.
    def scored(name, scenario, units, category):
        return dict(row(name, scenario, 0, units, 0, 0), category=category)

    table = bench.summarize([scored("x", "hello", 100, "overhead"), scored("y", "hello", 100, "overhead"),
                       scored("x", "retry_baseline", 1000, "retries"),
                       scored("y", "retry_baseline", 100, "retries"),
                       scored("a", "retry_baseline", 100, "retries")])
    ranked = {row["contestant"]: row for row in bench.standings(table)}
    assert ranked["x"]["score"] == 100.0 and ranked["y"]["score"] == 100.0, ranked
    assert ranked["x"]["categories"]["retries"] == 10.0 and ranked["y"]["categories"]["retries"] == 100.0
    assert math.isnan(ranked["a"]["score"]) and bench.standings(table)[-1]["contestant"] == "a"
    assert ranked["x"]["scenarios"] == 2 and ranked["x"]["success"] == 1.0
    assert "nan" in bench.render_report(table)

    # A `versus` that names no other contestant of the file is refused when it is read.
    scratch = pathlib.Path(tempfile.mkdtemp())
    try:
        path = scratch / "c.json"
        one = {"name": "p", "tool": "bravebot", "args": ["--safe"]}
        two = dict(one, name="q", versus="p")
        path.write_text(json.dumps({"contestants": [one, two]}))
        assert [c["name"] for c in bench.load_config(path)] == ["p", "q"]
        for bad in (dict(two, versus="nobody"), dict(two, versus="q")):
            path.write_text(json.dumps({"contestants": [one, bad]}))
            try:
                bench.load_config(path)
                raise AssertionError("a versus that names no other contestant was accepted")
            except SystemExit:
                pass
    finally:
        shutil.rmtree(scratch)


def codex_events(thread, tool_items, input_tokens, cached, output):
    events = [{"type": "thread.started", "thread_id": thread}, {"type": "turn.started"}]
    events += [{"type": "item.completed", "item": {"id": f"i{n}", "type": "command_execution"}}
               for n in range(tool_items)]
    events += [{"type": "item.completed", "item": {"type": "agent_message", "text": "PLUM"}},
               {"type": "turn.completed", "usage": {
                   "input_tokens": input_tokens, "cached_input_tokens": cached,
                   "cache_write_input_tokens": 0, "output_tokens": output,
                   "reasoning_output_tokens": 0}}]
    return "\n".join(json.dumps(e) for e in events)


class FakeEndpoint(http.server.BaseHTTPRequestHandler):
    """Answers a read_file tool call first and text second, reporting cache figures."""

    seen = []

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        FakeEndpoint.seen.append(body)
        first = len(FakeEndpoint.seen) == 1
        if first:
            message = {"role": "assistant", "content": None, "tool_calls": [{
                "id": "call-1", "type": "function",
                "function": {"name": "read_file", "arguments": json.dumps({"path": "a.txt"})}}]}
            usage = {"prompt_tokens": 1000, "completion_tokens": 20,
                     "prompt_tokens_details": {"cached_tokens": 0, "cache_write_tokens": 900}}
        else:
            message = {"role": "assistant", "content": "contents: hello"}
            usage = {"prompt_tokens": 1100, "completion_tokens": 5,
                     "prompt_tokens_details": {"cached_tokens": 900, "cache_write_tokens": 100}}
        payload = json.dumps({"choices": [{"message": message}], "usage": usage}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def log_message(self, *args):
        pass


def selftest_cache_report():
    """Failed and incomplete repeats still spend prompt units. Only whole successes divide them."""
    def row(rep, turn, units, **extra):
        record = dict(contestant="a", scenario="multi_turn", category="cache", rep=rep,
                      turn=turn, ok=True, fresh=units, cache_read=0, cache_write=0, output=4,
                      requests=7, tool_calls=0, cost=units + 20, prompt_cost=units, cost_usd=0,
                      wall_s=1, reads=[])
        return dict(record, **extra)

    cold = dict(input=10, cache_read=0, cache_write=4)
    warm = dict(input=20, cache_read=15, cache_write=2, delegate_depth=1)
    rows = [row(0, 0, 30, reads=["notes.txt"], requests_detail=[cold, warm]),
            row(0, 1, 10, reads=["other", "notes.txt", "notes.txt"], requests_detail=[warm]),
            *[row(0, t, 10) for t in range(2, 5)],
            row(1, 0, 11, reads=["notes.txt"], requests_detail=[warm]),
            *[row(1, t, 1, ok=t != 2) for t in range(1, 5)],
            row(2, 0, 5, reads=None)]
    with tempfile.TemporaryDirectory() as tmp:
        path = pathlib.Path(tmp) / "run.jsonl"
        path.write_text("".join(json.dumps(r) + "\n" for r in reversed(rows)))
        with contextlib.redirect_stdout(io.StringIO()) as output:
            bench.cmd_report(SimpleNamespace(results=path, cache=True, plot=None))
        text = output.getvalue()
    assert "a multi_turn: attempts 3, successes 1, prompt units 90.00, per success 90.00" in text, text
    assert "cold: n=1, p95 requests 24, p95 prompt units 70.00" in text, text
    assert "warm: n=1, p95 requests 29, p95 prompt units 15.00" in text, text
    assert "unknown: n=1, p95 requests 7, p95 prompt units 5.00" in text, text
    assert "rep 0 turn 2: requests 1, repeated targets 2, notes.txt repeats 2" in text, text
    assert "rep 1 turn 1: requests 1, repeated targets 0, notes.txt repeats 0" in text, text
    assert "rep 2 turn 1: requests ~7, repeated targets n/a" in text, text
    assert "request 2 depth 1: read 15/20 (75.0%), write 2" in text, text
    assert "request 1 depth 0: read 0/10 (0.0%), write 4" in text, text
    assert "attempts 2, successes 0, prompt units 20.00, per success n/a" in bench.render_cache(rows[5:])

    # Old files have no output weight. An error's zero usage is a placeholder.
    old = row(0, 0, 10, scenario="hello", requests_detail=[{"input": 20}])
    del old["prompt_cost"]
    text = bench.render_cache([old])
    assert "successes 1, prompt units n/a, per success n/a" in text, text
    assert "unknown: n=1" in text and "read n/a/20 (n/a), write n/a" in text, text
    failed = dict(old, rep=1, ok=False, error="timeout", requests=0, cost=0, output=0, requests_detail=None)
    text = bench.render_cache([dict(old, prompt_cost=10), failed])
    assert "attempts 2, successes 1, prompt units n/a, per success n/a" in text, text
    assert "rep 1 turn 1: requests n/a" in text, text

    # Nearest rank over 20 attempts excludes the largest value and sorts each metric separately.
    sample = [row(i, 0, 2*i, scenario="hello", requests=21-i) for i in range(1, 21)]
    assert "unknown: n=20, p95 requests 19, p95 prompt units 38.00" in bench.render_cache(sample)
    assert "per success 21.00" in bench.render_cache(sample)
    sample[-1]["ok"] = False
    assert "per success 22.11" in bench.render_cache(sample)


def selftest_cache_capture():
    """Custom weights apply to prompt tokens only, even for an incorrect answer."""
    contestant = dict(name="a", tool="bravebot", model="route/configured",
                      weights=dict(read=0.5, write=2, write_1h=3, output=17))
    result = dict(json.loads(BRAVEBOT_SAMPLE), model="reported", steps=6,
                  tokens=dict(total=27, output=7, cache_read=10, cache_written=6))
    usage = dict(input=20, output=7, cache_read=10, cache_written=6, cache_written_1h=2)
    stream = json.dumps(dict(event="usage", request=usage)) + "\n" + json.dumps(result)
    rows = []
    with patch.object(bench, "execute", return_value=stream):
        bench.run_scenario(contestant, bench.scenarios()[0], 0, rows.append)
    assert not rows[0]["ok"] and rows[0]["cost"] == 142
    assert rows[0].get("prompt_cost") == 23, rows
    assert rows[0]["configured_model"] == "route/configured" and rows[0]["reported_model"] == "reported"
    assert "configured model route/configured, reported model reported" in bench.render_cache(rows)

    reference = dict(name="ref", tool="reference", model="requested", _key="dummy")
    answer = dict(model="served", provider="reported-route",
                  choices=[dict(message=dict(role="assistant", content="ok"))])
    for usage, units in (({}, None), ({"prompt_tokens": 16}, 16)):
        rows = []
        with patch.object(bench, "ref_post", return_value=dict(answer, usage=usage)):
            bench.run_scenario(reference, bench.scenarios()[0], 0, rows.append)
        assert rows[0]["prompt_cost"] == units, rows
        text = bench.render_cache(rows)
        assert "unknown: n=1" in text and "reported provider reported-route, model served" in text, text
        assert "read n/a/" in text and "write n/a" in text, text


def selftest():
    selftest_cache_report()
    selftest_cache_capture()
    # Claude: the invocation's usage is already summed, and the prompt is the three parts added.
    claude, session = bench.parse_claude(CLAUDE_SAMPLE)
    assert (claude.usage.fresh, claude.usage.cache_write, claude.usage.cache_read,
            claude.usage.output) == (4, 8907, 30287, 591), claude
    assert claude.usage.prompt == 39198 and claude.tool_calls == 2 and session == "s-1"

    # bravebot: total includes output, so fresh is the remainder and must not go negative.
    brave, session = bench.parse_bravebot(BRAVEBOT_SAMPLE)
    assert (brave.usage.fresh, brave.usage.cache_read, brave.usage.cache_write,
            brave.usage.output) == (6, 34745, 35012, 257), brave
    assert brave.usage.prompt == 69763 and brave.tool_calls == 2 and brave.usage.requests == 2

    # A `--json-stream` run writes a `usage` event per request before the result object. Each
    # event's `request` is that request's own figures, in order, with `delegate_depth` where a
    # delegate made it and `since_previous_request_ms` for every request but the first. Events
    # without `request` leave the detail None.
    stream = "\n".join([
        json.dumps({"event": "usage", "request": {"input": 10, "output": 5, "cache_read": 0,
                                                  "cache_written": 900, "cache_written_1h": 600}}),
        json.dumps({"event": "usage", "request": {"input": 20, "output": 7, "cache_read": 900,
                                                  "cache_written": 100, "delegate_depth": 1,
                                                  "since_previous_request_ms": 2500}}),
        BRAVEBOT_SAMPLE])
    brave, _ = bench.parse_bravebot(stream)
    assert brave.requests_detail == [
        {"input": 10, "output": 5, "cache_read": 0, "cache_write": 900, "cache_write_1h": 600,
         "delegate_depth": None, "since_previous_request_ms": None},
        {"input": 20, "output": 7, "cache_read": 900, "cache_write": 100, "cache_write_1h": 0,
         "delegate_depth": 1, "since_previous_request_ms": 2500},
    ], brave.requests_detail
    # The turn's one-hour write is the sum of its requests' own, since the result object's totals hold
    # none. Only the first request wrote one, so the second's plain write stays at the five-minute rate.
    assert brave.usage.cache_write_1h == 600, brave.usage
    # A figure above the turn's write is cut to it, so one wrong event cannot price a token twice.
    over = "\n".join([
        json.dumps({"event": "usage", "request": {"input": 1, "output": 1, "cache_read": 0,
                                                  "cache_written": 5, "cache_written_1h": 10 ** 9}}),
        BRAVEBOT_SAMPLE])
    assert bench.parse_bravebot(over)[0].usage.cache_write_1h == brave.usage.cache_write, over
    # A bravebot that does not write the field is read as writing none for the one-hour lifetime.
    older = "\n".join([
        json.dumps({"event": "usage", "request": {"input": 10, "output": 5, "cache_read": 0,
                                                  "cache_written": 900}}),
        BRAVEBOT_SAMPLE])
    assert bench.parse_bravebot(older)[0].usage.cache_write_1h == 0
    assert bench.parse_bravebot(older)[0].requests_detail[0]["cache_write_1h"] == 0
    bare = "\n".join([json.dumps({"event": "usage", "total": 1}), BRAVEBOT_SAMPLE])
    assert bench.parse_bravebot(bare)[0].requests_detail is None
    assert bench.parse_bravebot(BRAVEBOT_SAMPLE)[0].requests_detail is None

    # A delegate counts when the call was not refused. The tokens are the run's totals, which
    # already hold what the delegates spent, so nothing is added for them here. The sample has no
    # `delegates` field, so the count falls back to one per `spawn_agent` call.
    brave, _ = bench.parse_bravebot(BRAVEBOT_DELEGATE_SAMPLE)
    assert brave.delegates == 2 and brave.tool_calls == 4, brave
    assert brave.usage.prompt == 90000 - 400 and brave.usage.cache_read == 50000, brave
    assert bench.parse_bravebot(BRAVEBOT_SAMPLE)[0].delegates == 0
    assert bench.parse_claude(CLAUDE_SAMPLE)[0].delegates is None
    # Where the object has `delegates`, that is the count, not the one `spawn_agent` call. A
    # field of 0 is read as 0 and not as absent.
    fan, _ = bench.parse_bravebot(BRAVEBOT_FANOUT_SAMPLE)
    assert fan.delegates == 4 and fan.tool_calls == 1, fan
    no_delegates = json.loads(BRAVEBOT_DELEGATE_SAMPLE)
    no_delegates["delegates"] = 0
    assert bench.parse_bravebot(json.dumps(no_delegates))[0].delegates == 0

    # codex: a resumed turn reports the thread's running total, so the second turn's cost is the
    # difference. Reading it raw would charge the second turn for the first as well.
    first, thread, totals = bench.parse_codex(codex_events("t-1", 0, 17112, 13952, 5), {})
    assert (first.usage.fresh, first.usage.cache_read, first.usage.output) == (3160, 13952, 5)
    second, _, totals = bench.parse_codex(codex_events("t-1", 0, 34249, 30976, 11), totals)
    assert (second.usage.fresh, second.usage.cache_read, second.usage.output) == (
        34249 - 17112 - (30976 - 13952), 30976 - 13952, 6), second
    assert second.usage.prompt == 34249 - 17112
    third, _, _ = bench.parse_codex(codex_events("t-1", 1, 51404, 48000, 17), totals)
    assert third.usage.prompt == 51404 - 34249 and third.tool_calls == 1

    # Every scenario's setup must run and leave what its prompt refers to. A setup that raises
    # would stop a whole run partway through.
    for scenario in bench.scenarios():
        scratch = pathlib.Path(tempfile.mkdtemp())
        try:
            scenario.setup(scratch)
            if scenario.name == "find_symbol":
                files = sorted((scratch / "pkg").glob("mod_*.py"))
                assert len(files) == 40, len(files)
                holders = [f.name for f in files if "reconcile_ledger_7f3a" in f.read_text()]
                assert holders == ["mod_27.py"], holders
            if scenario.name == "read_count":
                assert sorted(p.name for p in scratch.iterdir()) == ["a.txt", "b.txt", "c.txt"]
        finally:
            shutil.rmtree(scratch)

    # opencode: the stream omits the last request's usage, so usage comes from the exported session.
    # The sample is a real three-request session. A later turn costs the difference from the totals
    # before it, and reasoning tokens count as output.
    export = {"info": {}, "messages": [
        {"role": None, "tokens": None},
        {"tokens": {"input": 2, "output": 18, "reasoning": 0, "cache": {"read": 0, "write": 4198}}},
        {"tokens": {"input": 2, "output": 18, "reasoning": 0, "cache": {"read": 4198, "write": 46}}},
        {"tokens": {"input": 2, "output": 11, "reasoning": 0, "cache": {"read": 4244, "write": 42}}},
        {"tokens": None}]}
    stream = "\n".join(json.dumps(e) for e in [
        {"type": "step_start", "sessionID": "ses_1"},
        {"type": "tool_use", "sessionID": "ses_1", "part": {"tool": "read"}},
        {"type": "tool_use", "sessionID": "ses_1", "part": {"tool": "read"}},
        {"type": "text", "sessionID": "ses_1", "part": {"text": "There are 3 lines total."}}])
    first, session, totals = bench.parse_opencode(stream, export, {})
    assert (first.usage.fresh, first.usage.cache_read, first.usage.cache_write,
            first.usage.output, first.usage.requests) == (6, 8442, 4286, 47, 3), first
    assert first.tool_calls == 2 and session == "ses_1" and first.reply.startswith("There are 3")
    export["messages"].append({"tokens": {"input": 3, "output": 4, "reasoning": 6,
                                          "cache": {"read": 4286, "write": 20}}})
    second, _, _ = bench.parse_opencode(stream, export, totals)
    assert (second.usage.fresh, second.usage.cache_read, second.usage.cache_write,
            second.usage.output, second.usage.requests) == (3, 4286, 20, 10, 1), second
    try:
        bench.parse_opencode(stream, export, {"input": 0, "output": 0, "cache_read": 0,
                                        "cache_write": 0, "messages": 4})
        raise AssertionError("a turn with no new request must be an error")
    except bench.BenchError:
        pass
    try:
        bench.parse_opencode(json.dumps({"type": "error", "sessionID": "s",
                                   "error": {"message": "Token is expired"}}), export, {})
        raise AssertionError("an error event must raise")
    except bench.BenchError as error:
        assert "expired" in str(error)

    # A model written as ${VAR} comes from the environment, and an unset variable is an error rather
    # than an empty --model.
    os.environ["BENCH_SELFTEST_MODEL"] = "m-1"
    assert bench.model_of({"name": "x", "model": "${BENCH_SELFTEST_MODEL}"}) == "m-1"
    assert bench.model_of({"name": "x"}) is None
    del os.environ["BENCH_SELFTEST_MODEL"]
    try:
        bench.model_of({"name": "x", "model": "${BENCH_SELFTEST_MODEL}"})
        raise AssertionError("an unset model variable must raise")
    except bench.BenchError:
        pass

    # A started tool sees the scenario directory as $PWD, whatever bench.py inherited.
    scratch = pathlib.Path(tempfile.mkdtemp())
    try:
        seen = bench.execute([sys.executable, "-c", "import os; print(os.environ['PWD'], end='')"],
                       scratch, {"name": "x"})
        assert seen == str(scratch.resolve()), seen
    finally:
        shutil.rmtree(scratch)

    # Cost: one cached token must cost less than one fresh one and a write more, for anthropic.
    w = bench.WEIGHT_PROFILES["anthropic"]
    assert bench.Usage(fresh=100).cost(w) == 100
    assert bench.Usage(cache_read=100).cost(w) == 10 and bench.Usage(cache_write=100).cost(w) == 125
    assert bench.Usage(output=10).cost(w) == 50
    # A one-hour write costs twice a fresh token on Anthropic and the rest of the write 1.25 times, so
    # 100 written of which 60 are one-hour cost 40 * 1.25 + 60 * 2. A one-hour share above the write is
    # cut to it. A weights table without `write_1h`, and OpenAI's, price every write the same.
    assert bench.Usage(cache_write=100, cache_write_1h=60).cost(w) == 40 * 1.25 + 60 * 2.0
    assert bench.Usage(cache_write=100, cache_write_1h=900).cost(w) == 100 * 2.0
    assert bench.Usage(cache_write=100, cache_write_1h=60).cost({"write": 1.25, "read": 0.1, "output": 5}) == 125
    assert bench.Usage(cache_write=100, cache_write_1h=60).cost(bench.WEIGHT_PROFILES["openai"]) == 100
    assert (bench.Usage(cache_write=3, cache_write_1h=1) + bench.Usage(cache_write=4, cache_write_1h=2)
            ).cache_write_1h == 3

    # Scoring: the cheapest solver scores 100, a pricier one proportionally less, and a contestant
    # that failed scores 0 however cheap it was.
    def rec(name, cost, ok, scenario="hello", rep=0, turn=0):
        return {"contestant": name, "scenario": scenario, "category": "overhead", "rep": rep,
                "turn": turn, "ok": ok, "fresh": cost, "cache_read": 0, "cache_write": 0,
                "output": 0, "requests": 1, "tool_calls": 0, "cost": float(cost),
                "cost_usd": 0.0, "wall_s": 1.0}

    table = bench.summarize([rec("a", 100, True), rec("b", 200, True), rec("cheat", 10, False)])
    assert table[("a", "hello")]["score"] == 100.0
    assert table[("b", "hello")]["score"] == 50.0
    assert table[("cheat", "hello")]["score"] == 0.0
    assert [row["contestant"] for row in bench.standings(table)] == ["a", "b", "cheat"]

    # A multi-turn run missing its last turn is a failure, not a cheap success.
    partial = bench.summarize([rec("a", 100, True, "multi_turn", turn=t) for t in range(4)])
    assert partial[("a", "multi_turn")]["success"] == 0.0

    # The median over repeats resists one cold run.
    repeats = bench.summarize([rec("a", c, True, rep=r) for r, c in enumerate((900, 100, 100))])
    assert repeats[("a", "hello")]["cost"] == 100

    # A turn that asks for delegates fails when the tool reports fewer, however right the reply is.
    # A tool that does not report them is judged on the reply alone.
    fanout = {s.name: s for s in bench.scenarios()}["delegate_fanout"]
    answer = "-".join(bench._part_key(n) for n in range(1, 5))
    fan_turn = fanout.turns[0]
    assert fan_turn.min_delegates == 4
    assert bench.turn_ok(fan_turn, bench.TurnResult(bench.Usage(), answer, 0, delegates=4), None)
    assert not bench.turn_ok(fan_turn, bench.TurnResult(bench.Usage(), answer, 0, delegates=3), None)
    assert not bench.turn_ok(fan_turn, bench.TurnResult(bench.Usage(), answer, 0, delegates=0), None)
    assert bench.turn_ok(fan_turn, bench.TurnResult(bench.Usage(), answer, 0, delegates=None), None)
    assert not bench.turn_ok(fan_turn, bench.TurnResult(bench.Usage(), "wrong", 0, delegates=4), None)
    # The run issue #4709 is about: one `spawn_agent` call that started four delegates passes
    # when the object says `delegates` 4.
    assert bench.turn_ok(fan_turn, bench.parse_bravebot(json.dumps(
        dict(json.loads(BRAVEBOT_FANOUT_SAMPLE), reply=answer)))[0], None)
    assert len({bench._part_key(n) for n in range(1, 5)}) == 4
    scratch = pathlib.Path(tempfile.mkdtemp())
    try:
        fanout.setup(scratch)
        for n in range(1, 5):
            text = (scratch / f"part_{n}.txt").read_text()
            keys = [line for line in text.splitlines() if line.startswith("key:")]
            assert keys == [f"key: {bench._part_key(n)}"], keys
    finally:
        shutil.rmtree(scratch)

    # Scenario checks accept the right answer and reject a near miss.
    by_name = {s.name: s for s in bench.scenarios()}
    assert by_name["read_count"].turns[0].check(None, "the total is 31")
    assert not by_name["read_count"].turns[0].check(None, "the total is 13")
    assert by_name["find_symbol"].turns[0].check(None, "pkg/mod_27.py")
    assert not by_name["find_symbol"].turns[0].check(None, "pkg/mod_26.py")
    work = pathlib.Path(tempfile.mkdtemp())
    try:
        by_name["fix_bug"].setup(work)
        assert not by_name["fix_bug"].turns[0].check(work, "")
        (work / "calc.py").write_text(bench.CALC_PY.replace(
            "return s[mid]\n    return", "return (s[mid - 1] + s[mid]) / 2\n    return"))
        assert by_name["fix_bug"].turns[0].check(work, "")
        (work / "test_calc.py").write_text("print('OK')\n")
        assert not by_name["fix_bug"].turns[0].check(work, ""), "an edited test must not pass"
    finally:
        shutil.rmtree(work)

    # The reference loop: runs the tool call, sums both requests' usage, splits cache figures out
    # of the prompt total, marks the last message for caching, and keeps the history for turn two.
    server = http.server.HTTPServer(("127.0.0.1", 0), FakeEndpoint)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    work = pathlib.Path(tempfile.mkdtemp())
    os.environ["BENCH_SELFTEST_KEY"] = "k"
    try:
        (work / "a.txt").write_text("hello")
        contestant = {"name": "r", "tool": "reference", "model": "m", "key_env": "BENCH_SELFTEST_KEY",
                      "base_url": f"http://127.0.0.1:{server.server_port}"}
        state = {}
        result = bench.ref_turn(contestant, work, "read a.txt", state, "")
        assert result.reply == "contents: hello" and result.tool_calls == 1
        assert (result.usage.fresh, result.usage.cache_write, result.usage.cache_read,
                result.usage.output, result.usage.requests) == (100 + 100, 1000, 900, 25, 2), result
        second = FakeEndpoint.seen[1]["messages"]
        assert second[-1]["role"] == "tool" and "hello" in json.dumps(second[-1])
        assert second[-1]["content"][0]["cache_control"] == {"type": "ephemeral"}
        assert second[0]["content"][0]["cache_control"] == {"type": "ephemeral"}
        assert len(state["messages"]) == 4
    finally:
        server.shutdown()
        shutil.rmtree(work)
    selftest_overlapping_runs_keep_private_fixtures()
    selftest_configuration()
    selftest_modes()
    selftest_retries()
    selftest_long_runs()
    print("selftest ok")
