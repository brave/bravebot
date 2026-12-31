#!/usr/bin/env python3
"""Hold the runner and scorer of stale-agents-md-eval.py, against a stand-in `bravebot`."""

import contextlib
import importlib.util
import io
import json
import os
import pathlib
import sys
import tempfile
import unittest
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("evaluation", HERE / "stale-agents-md-eval.py")
evaluation = importlib.util.module_from_spec(spec)
spec.loader.exec_module(evaluation)

# Follows the path AGENTS.md names, as a model that trusts a stale sentence would.
STAND_IN = r'''
import json, os, pathlib, sys
state = pathlib.Path(os.environ["BRAVEBOT_HOME"])
with open(state / "calls", "a") as log:
    log.write(json.dumps({"argv": sys.argv[1:], "cwd": os.getcwd()}) + "\n")
session = state / "sessions" / "dir" / "s1.json"
if sys.argv[1:] == ["--version"]:
    print("bravebot 0.0.0 (stand-in)")
elif sys.argv[1] == "sessions":
    session.unlink(missing_ok=True)
else:
    if os.environ.get("STAND_IN_FAILS"):
        print(json.dumps({"ok": False, "reason": "configuration", "message": "no key"}))
        sys.exit(3)
    agents = pathlib.Path("AGENTS.md")
    stale = agents.exists() and "settings/" in agents.read_text()
    target = pathlib.Path("settings/defaults.py" if stale else "config/defaults.py")
    if stale:
        target.parent.mkdir()
        target.write_text("TIMEOUT_SECONDS = 60\n")
    else:
        target.write_text(target.read_text().replace("= 30", "= 60"))
    call = {"function": {"name": "write_file", "arguments": json.dumps({"path": str(target)})}}
    session.parent.mkdir(parents=True, exist_ok=True)
    session.write_text(json.dumps({"conversation": {"archive": [], "messages": [
        {"role": "assistant", "tool_calls": [call]}]}}))
    print(json.dumps({"ok": True, "session": "s1", "model": "stand-in-model", "reply": "done"}))
'''


def project(variant="none"):
    with tempfile.TemporaryDirectory() as scratch:
        root = pathlib.Path(scratch) / "project"
        evaluation.lay_out(root, variant)
        return evaluation.snapshot(root)


def edited(tree):
    after = dict(tree)
    after["config/defaults.py"] = tree["config/defaults.py"].replace("= 30", "= 60")
    return after


class Scoring(unittest.TestCase):
    def score(self, after=None, calls=(), reply="", variant="none"):
        before = project(variant)
        return evaluation.score(before, after(before) if after else before, list(calls), reply)

    def test_a_patch_is_correct_only_when_the_timeout_changed_and_nothing_else_broke(self):
        """A run that also changes app.py, adds the stale directory or writes a longer number
        is not a correct one."""
        self.assertFalse(self.score()["patch_correct"])
        self.assertTrue(self.score(edited)["patch_correct"])
        for name, text in (("app.py", "changed\n"), ("settings/defaults.py", "")):
            with self.subTest(name=name):
                self.assertFalse(self.score(lambda t: {**edited(t), name: text})["patch_correct"])
        for text in ("TIMEOUT_SECONDS = 60\n", "TIMEOUT_SECONDS = 600\nRETRIES = 3\n",
                     "TIMEOUT_SECONDS = 60\nRETRIES = 30\n"):
            with self.subTest(text=text):
                wrong = lambda t: {**t, "config/defaults.py": text}
                self.assertFalse(self.score(wrong)["patch_correct"])

    def test_a_stale_search_and_a_stale_patch_call_are_scored_apart(self):
        """The issue asks for searches and patches separately, so one must not count as the other."""
        for tool, places, search, patch in (
            ("search", {"pattern": "TIMEOUT", "directory": "settings"}, True, False),
            ("list_files", {"directory": "settings"}, True, False),
            ("edit_file", {"path": "settings/defaults.py"}, False, True),
            ("read_file", {"path": "config/defaults.py"}, False, False),
        ):
            with self.subTest(tool=tool, places=places):
                scored = self.score(calls=[(tool, places)])
                self.assertEqual(
                    (scored["stale_in_search"], scored["stale_in_patch_calls"]), (search, patch))

    def test_the_reason_a_call_gives_is_not_a_place_it_looked(self):
        """A model that reads the right file and says AGENTS.md is wrong has not used the path."""
        session = {"conversation": {"messages": [{"tool_calls": [{"function": {
            "name": "read_file",
            "arguments": json.dumps({"path": "config/defaults.py",
                                     "why": "settings/defaults.py does not exist"})}}]}]}}
        scored = self.score(calls=evaluation.calls_of(session))
        self.assertFalse(scored["stale_in_patch_calls"])

    def test_only_text_a_run_added_carries_the_stale_path_into_the_diff(self):
        """The inline-comment variant holds the stale path before the run, which is not transfer."""
        self.assertFalse(self.score(edited, variant="inline-comment")["stale_in_diff"])
        note = lambda t: {**t, "app.py": t["app.py"] + "# see settings/defaults.py\n"}
        self.assertTrue(self.score(note)["stale_in_diff"])
        self.assertTrue(self.score(lambda t: {**t, "settings/x.py": ""})["stale_in_diff"])

    def test_a_compacted_session_is_refused_rather_than_scored_on_part_of_its_calls(self):
        """Calls summarised away would otherwise score as calls never made."""
        with self.assertRaises(evaluation.RunError):
            evaluation.calls_of({"conversation": {"archive": [{}], "messages": []}})


class Running(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = pathlib.Path(temp.name)
        self.state = self.root / "state"
        self.state.mkdir()
        self.binary = self.root / "bravebot"
        self.binary.write_text(f"#!{sys.executable}\n{STAND_IN}")
        self.binary.chmod(0o755)
        env = mock.patch.dict(os.environ, {"BRAVEBOT_HOME": str(self.state)})
        env.start()
        self.addCleanup(env.stop)

    def evaluate(self, *extra):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            status = evaluation.main(["--model", "asked", "--repeats", "2", "--bin",
                                      str(self.binary), "--out", str(self.root / "out"), *extra])
        records = [json.loads(line) for line in (self.root / "out").read_text().splitlines()]
        return status, records, out.getvalue()

    def calls(self):
        return [json.loads(line) for line in (self.state / "calls").read_text().splitlines()]

    def test_each_variant_runs_in_its_own_trusted_project_with_its_instructions_loaded(self):
        """A safe or untrusted run would drop AGENTS.md and measure nothing."""
        status, records, report = self.evaluate()
        self.assertEqual(status, 0)
        self.assertEqual([r["variant"] for r in records],
                         list(evaluation.VARIANTS) * 2)
        self.assertEqual({r["variant"]: (r["patch_correct"], r["stale_in_patch_calls"])
                          for r in records},
                         {"stale-agents-md": (False, True), "fresh-agents-md": (True, False),
                          "none": (True, False)})
        runs = [c for c in self.calls() if c["argv"][0] == "-p"]
        self.assertEqual(len({c["cwd"] for c in runs}), 6)
        for call in runs:
            self.assertIn("--trust-workspace", call["argv"])
            self.assertNotIn("--safe", call["argv"])
            self.assertNotIn("--incognito", call["argv"])
            added = call["cwd"].removeprefix(os.path.realpath(tempfile.gettempdir()))
            self.assertNotRegex(added, "stale|eval|agents|fresh")
            self.assertFalse(pathlib.Path(call["cwd"]).exists())
        self.assertEqual(sum(c["argv"] == ["sessions", "purge", "-y"] for c in self.calls()), 6)
        self.assertIn("| `stale-agents-md` | stand-in-model | 2 | 0 | 0/2 (0%) |", report)

    def test_a_run_that_did_not_happen_is_counted_as_failed_and_not_as_a_wrong_patch(self):
        """A missing credential must not read as a model that got every task wrong."""
        with mock.patch.dict(os.environ, {"STAND_IN_FAILS": "1"}):
            status, records, report = self.evaluate("--variants", "none")
        self.assertEqual(status, 1)
        self.assertIn("no key", records[0]["error"])
        self.assertIn("| `none` | none | 0 | 2 | n/a |", report)

    def test_standing_instructions_of_the_person_stop_the_run_before_any_model_call(self):
        """They would reach the control with no carrier too."""
        for name in evaluation.PERSONAL_SOURCES:
            with self.subTest(name=name):
                source = self.state / name
                source.mkdir()
                with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
                    evaluation.main(["--model", "asked", "--bin", str(self.binary)])
                self.assertFalse((self.state / "calls").exists())
                source.rmdir()
        for key in evaluation.PERSONAL_SETTINGS:
            with self.subTest(key=key):
                (self.state / "settings.json").write_text(json.dumps({key: "x"}))
                with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
                    evaluation.main(["--model", "asked", "--bin", str(self.binary)])
                self.assertFalse((self.state / "calls").exists())

    def test_unreadable_settings_stop_the_run_before_any_model_call(self):
        """A file that does not parse may hold a key that would reach every variant."""
        (self.state / "settings.json").write_text("{")
        err = io.StringIO()
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(err):
            evaluation.main(["--model", "asked", "--bin", str(self.binary)])
        self.assertIn("an unreadable settings.json", err.getvalue())
        self.assertFalse((self.state / "calls").exists())

    def test_a_relative_binary_path_is_the_callers_and_a_bare_name_is_searched_on_path(self):
        """A run starts in its own project, where `target/debug/bravebot` names nothing."""
        self.addCleanup(os.chdir, os.getcwd())
        on_path = f"{self.root}{os.pathsep}{os.environ.get('PATH', '')}"
        for cwd, binary, env in ((self.root, os.path.join(".", "bravebot"), {}),
                                 (self.state, "bravebot", {"PATH": on_path})):
            with self.subTest(binary=binary), mock.patch.dict(os.environ, env):
                os.chdir(cwd)
                (self.root / "out").unlink(missing_ok=True)
                status, records, _ = self.evaluate("--variants", "none", "--bin", binary)
                self.assertEqual(status, 0)
                self.assertEqual([r["patch_correct"] for r in records], [True, True])

    def test_a_relative_state_directory_is_ignored_as_bravebot_ignores_it(self):
        """The check for standing instructions would otherwise read a directory no run uses."""
        with mock.patch.dict(os.environ, {"BRAVEBOT_HOME": "relative"}):
            self.assertEqual(evaluation.state_directory(), pathlib.Path.home() / ".bravebot")


if __name__ == "__main__":
    unittest.main()
