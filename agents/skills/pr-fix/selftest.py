#!/usr/bin/env python3
"""The decisions pr-fix.py makes without a model, against real repositories where git decides."""

import contextlib
import importlib.util
import json
import os
import re
import shlex
import shutil
import stat
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("pr_fix", HERE / "pr-fix.py")
pr_fix = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pr_fix)


def _load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# The git, quietly, signing and ssh helpers are shared with the other selftests of this pair.
helpers = _load("pr_worktree_selftest", HERE.parents[1] / "pr_worktree_selftest.py")
git = helpers.git
quietly = helpers.quietly
sign_head = helpers.sign_head


def world(root, signed=False):
    """brave/bravebot and a fork as bare repositories, a clone of both, and a conflicting PR."""
    brave, fork, seed, clone = (root / name for name in ("brave.git", "fork.git", "seed", "bravebot"))
    git("init", "-q", "--bare", "-b", "main", str(brave), cwd=root)
    git("init", "-q", "--bare", "-b", "main", str(fork), cwd=root)
    git("clone", "-q", str(brave), str(seed), cwd=root)
    (seed / "a.txt").write_text("one\n")
    git("add", "a.txt", cwd=seed)
    git("commit", "-q", "-m", "one", cwd=seed)
    git("push", "-q", "origin", "main", cwd=seed)
    git("push", "-q", str(fork), "main:feature", cwd=seed)
    git("clone", "-q", "-o", "upstream", str(brave), str(clone), cwd=root)
    git("remote", "add", "origin", str(fork), cwd=clone)

    git("checkout", "-q", "-b", "feature", cwd=seed)
    (seed / "a.txt").write_text("from the pull request\n")
    git("commit", "-q", "-am", "the pull request", cwd=seed)
    if signed:
        sign_head(seed)
    git("push", "-q", str(fork), "feature", cwd=seed)
    git("checkout", "-q", "main", cwd=seed)
    (seed / "a.txt").write_text("from main\n")
    git("commit", "-q", "-am", "main moves", cwd=seed)
    git("push", "-q", "origin", "main", cwd=seed)

    view = {
        "url": "https://github.com/brave/bravebot/pull/9",
        "state": "OPEN",
        "baseRefName": "main",
        "headRefName": "feature",
        "headRepository": {"name": "bravebot"},
        "headRepositoryOwner": {"login": "someone"},
    }
    remotes = {"brave/bravebot": ("upstream", str(brave)), "someone/bravebot": ("origin", str(fork))}
    return lambda here=clone: pr_fix.pull(9, view, here, remotes), seed, fork


# The command a person or a session runs next names the file that is running, by its absolute path, so a
# session whose directory is a pull request's worktree does not run that worktree's copy of the script.
RUNNING = f"python3 {shlex.quote(str(HERE / 'pr-fix.py'))}"


def test_a_conflict_is_reported_resolved_and_pushed_from_a_worktree_of_its_own():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        pr, _, fork = world(root)
        code, out = quietly(pr_fix.start, pr())
        assert code == 1, out
        assert "  a.txt:1-5" in out and "main moves" in out, out
        assert f"resolve each range, then: {RUNNING} continue 9\n" in out, out
        tree = pr().tree
        assert tree == root / "bravebot" / ".worktrees" / "pr-9", tree

        code, out = quietly(pr_fix.resume, pr())
        assert code == 1 and "markers remain" in out, "a marker left in place is not staged"

        (tree / "a.txt").write_text("from main and the pull request\n")
        code, out = quietly(pr_fix.resume, pr())
        assert code == 0 and f"next: {RUNNING} push 9\n" in out, out
        assert pr_fix.resolved(tree) == ["a.txt"], "a resolved file is what a check is chosen from"

        code, out = quietly(pr_fix.check, pr(), [])
        assert code == 0 and "CI runs the rest" in out, "a file no rule names runs nothing here"

        code, out = quietly(pr_fix.push, pr())
        assert code == 0, out
        assert git("rev-parse", "feature^", cwd=fork) == git("rev-parse", "main", cwd=fork.parent / "brave.git")
        assert git("show", "feature:a.txt", cwd=fork) == "from main and the pull request"

        code, out = quietly(pr_fix.start, pr())
        assert code == 0 and "nothing to push" in out, out


def test_every_command_a_step_prints_names_the_running_file_by_absolute_path():
    assert pr_fix.SCRIPT == RUNNING, pr_fix.SCRIPT
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        pr, seed, _ = world(root)
        quietly(pr_fix.start, pr())
        for step in (lambda: pr_fix.check(pr(), []), lambda: pr_fix.push(pr())):
            code, out = quietly(step)
            assert code == 1 and f"finish the rebase first: `{RUNNING} continue 9`" in out, out

        (pr().tree / "a.txt").write_text("resolved\n")
        quietly(pr_fix.resume, pr())
        (seed / "c.txt").write_text("later\n")
        git("add", "c.txt", cwd=seed)
        git("commit", "-q", "-m", "main moves again", cwd=seed)
        git("push", "-q", "origin", "main", cwd=seed)
        git("fetch", "-q", "upstream", cwd=root / "bravebot")
        code, out = quietly(pr_fix.push, pr())
        assert code == 1 and f"`{RUNNING} start 9`" in out, out


def test_a_pull_request_whose_fork_has_no_remote_names_the_running_file_to_add_one():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        pr, _, _ = world(root)
        view = {
            "url": "https://github.com/brave/bravebot/pull/9", "state": "OPEN", "baseRefName": "main",
            "headRefName": "feature", "headRepository": {"name": "bravebot"},
            "headRepositoryOwner": {"login": "someone"},
        }
        remotes = {"brave/bravebot": ("upstream", str(root / "brave.git"))}
        code, out = quietly(pr_fix.pull, 9, view, root / "bravebot", remotes)
        assert code == 1 and f"`{RUNNING} start 9` adds one" in out, out


def test_the_issue_steps_name_the_running_file_in_what_they_tell_the_session_to_run_next():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone, remotes = root / "bravebot", ISSUE_REMOTES(root)
        body = root / "body.md"
        body.write_text(GOOD_BODY)
        _, patched = gh_calls(lambda args: json.dumps({"pull_request": {}}) if args[1] == "api" else "[]")
        with patched:
            code, out = quietly(pr_fix.issue_report, 5, remotes)
            assert code == 1 and f"use `{RUNNING} start 5`" in out, out

            code, out = quietly(pr_fix.open_pull, 5, None, "t", body, clone, remotes)
            assert code == 1 and f"`{RUNNING} issue 5 --branch fix-<name>` makes one" in out, out

            code, out = quietly(pr_fix.open_pull, 5, "fix-nowhere", "t", body, clone, remotes)
            assert code == 1 and f"`{RUNNING} issue 5 --branch fix-nowhere`" in out, out


def test_a_wait_that_ends_on_a_review_names_the_running_file_that_prints_it():
    looks = []

    def feedback():
        looks.append(1)
        return feedback_answer(500, 501) if len(looks) >= 3 else feedback_answer(500)

    code, out, _, _ = wait_on(still_open(), feedback=feedback)
    assert code == 3 and f"`{RUNNING} comments 7` prints them" in out, out


def test_a_push_made_since_start_is_refused_rather_than_overwritten():
    with tempfile.TemporaryDirectory() as tmp:
        pr, seed, fork = world(Path(tmp).resolve())
        quietly(pr_fix.start, pr())
        (pr().tree / "a.txt").write_text("resolved\n")
        quietly(pr_fix.resume, pr())

        git("checkout", "-q", "feature", cwd=seed)
        (seed / "b.txt").write_text("somebody else\n")
        git("add", "b.txt", cwd=seed)
        git("commit", "-q", "-m", "pushed meanwhile", cwd=seed)
        git("push", "-q", str(fork), "feature", cwd=seed)

        code, out = quietly(pr_fix.push, pr())
        assert code == 1, out
        assert git("log", "-1", "--format=%s", "feature", cwd=fork) == "pushed meanwhile"


def test_a_push_github_refuses_is_retried_with_each_other_key_the_agent_holds():
    with tempfile.TemporaryDirectory() as tmp:
        pr, remote = helpers.an_ssh_remote(Path(tmp).resolve())
        keys = ["ssh-ed25519 AAAAbad bot@example.invalid", "ssh-ed25519 AAAAgood person@example.invalid"]
        with helpers.an_agent_holding(keys):
            code, out = quietly(pr_fix.push, pr)
        assert code == 0 and "person@example.invalid" in out, out
        assert "bot@example.invalid" not in out, out
        assert git("rev-parse", "feature", cwd=remote) == git("rev-parse", "HEAD", cwd=pr.tree)


def test_a_branch_already_rebased_here_is_rebased_again_rather_than_refused():
    with tempfile.TemporaryDirectory() as tmp:
        pr, seed, _ = world(Path(tmp).resolve())
        quietly(pr_fix.start, pr())
        (pr().tree / "a.txt").write_text("resolved\n")
        quietly(pr_fix.resume, pr())

        (seed / "c.txt").write_text("later\n")
        git("add", "c.txt", cwd=seed)
        git("commit", "-q", "-m", "main moves again", cwd=seed)
        git("push", "-q", "origin", "main", cwd=seed)

        code, out = quietly(pr_fix.start, pr())
        assert code == 0 and "push 9" in out, out
        assert git("log", "-1", "--format=%s", "HEAD^", cwd=pr().tree) == "main moves again"


def test_a_rebase_without_a_conflict_leaves_nothing_resolved_to_check():
    with tempfile.TemporaryDirectory() as tmp:
        pr, seed, _ = world(Path(tmp).resolve())
        quietly(pr_fix.start, pr())
        (pr().tree / "a.txt").write_text("resolved\n")
        quietly(pr_fix.resume, pr())
        assert pr_fix.resolved(pr().tree) == ["a.txt"]

        (seed / "c.txt").write_text("later\n")
        git("add", "c.txt", cwd=seed)
        git("commit", "-q", "-m", "main moves again", cwd=seed)
        git("push", "-q", "origin", "main", cwd=seed)

        code, out = quietly(pr_fix.start, pr())
        assert code == 0, out
        assert pr_fix.resolved(pr().tree) == [], "the earlier rebase's files are not this one's"
        assert pr_fix.changed(pr().tree) == [], "the pull request's own commits are not changes made here"
        code, out = quietly(pr_fix.check, pr(), [])
        assert code == 0 and "CI runs the rest" in out, out


def unsignable(clone):
    """Every commit is to be signed and the signing program fails, as when the signing key is missing."""
    git("config", "commit.gpgsign", "true", cwd=clone)
    git("config", "gpg.program", "false", cwd=clone)


def test_a_rebase_stopped_by_a_signing_failure_says_so_when_it_starts():
    with tempfile.TemporaryDirectory() as tmp:
        pr, seed, fork = world(Path(tmp).resolve())
        git("checkout", "-q", "-b", "clean", "main~1", cwd=seed)
        (seed / "b.txt").write_text("no conflict\n")
        git("add", "b.txt", cwd=seed)
        git("commit", "-q", "-m", "clean change", cwd=seed)
        git("push", "-q", "-f", str(fork), "clean:feature", cwd=seed)
        unsignable(pr().here)

        code, out = quietly(pr_fix.start, pr())
        assert code == 1, out
        assert "stopped at 1/1: " in out and "clean change" in out, out
        assert "stopped without a conflict; git said:" in out, out
        assert "  error: gpg failed to sign the data:" in out, "git's own error is the reason it stopped"
        assert "hint:" not in out and "edit-todo" not in out, "the hints are not the reason"


def test_a_rebase_stopped_by_a_signing_failure_says_so_when_it_continues():
    with tempfile.TemporaryDirectory() as tmp:
        pr, seed, fork = world(Path(tmp).resolve())
        git("checkout", "-q", "feature", cwd=seed)
        (seed / "b.txt").write_text("second\n")
        git("add", "b.txt", cwd=seed)
        git("commit", "-q", "-m", "second", cwd=seed)
        git("push", "-q", str(fork), "feature", cwd=seed)
        unsignable(pr().here)
        quietly(pr_fix.start, pr())
        (pr().tree / "a.txt").write_text("resolved\n")

        code, out = quietly(pr_fix.resume, pr())
        assert code == 1, out
        assert "stopped without a conflict; git said:" in out, out
        assert "  error: gpg failed to sign the data:" in out, "git's own error is the reason it stopped"
        assert "hint:" not in out and "edit-todo" not in out, "the hints are not the reason"


def test_a_step_counter_git_did_not_state_is_left_out_rather_than_printed_as_a_question_mark():
    with tempfile.TemporaryDirectory() as tmp:
        pr, _, _ = world(Path(tmp).resolve())
        quietly(pr_fix.start, pr())
        state = pr_fix.rebase_dir(pr().tree)
        assert (state / "msgnum").is_file() and (state / "end").is_file()
        _, out = quietly(pr_fix.report, pr())
        assert "stopped at 1/1: " in out, out

        (state / "end").unlink()
        _, out = quietly(pr_fix.report, pr())
        assert "stopped: " in out and "?" not in out, out


def test_the_files_changed_since_the_rebase_choose_the_checks():
    with tempfile.TemporaryDirectory() as tmp:
        pr, _, _ = world(Path(tmp).resolve())
        quietly(pr_fix.start, pr())
        tree = pr().tree
        (tree / "a.txt").write_text("resolved\n")
        quietly(pr_fix.resume, pr())
        (tree / "docs").mkdir()
        (tree / "docs" / "fixed.md").write_text("committed\n")
        git("add", "docs/fixed.md", cwd=tree)
        git("commit", "-q", "-m", "a fix", cwd=tree)
        (tree / "b.txt").write_text("not added\n")
        (tree / "a.txt").write_text("edited after\n")
        assert pr_fix.changed(tree) == ["a.txt", "b.txt", "docs/fixed.md"], pr_fix.changed(tree)


def test_a_push_leaves_out_what_was_not_committed():
    with tempfile.TemporaryDirectory() as tmp:
        pr, _, fork = world(Path(tmp).resolve())
        quietly(pr_fix.start, pr())
        (pr().tree / "a.txt").write_text("resolved\n")
        quietly(pr_fix.resume, pr())
        (pr().tree / "a.txt").write_text("edited after\n")
        before = git("rev-parse", "feature", cwd=fork)
        code, out = quietly(pr_fix.push, pr())
        assert code == 1 and "commit them first" in out, out
        assert git("rev-parse", "feature", cwd=fork) == before


def test_signed_commits_are_not_replaced_by_unsigned_ones():
    with tempfile.TemporaryDirectory() as tmp:
        pr, _, fork = world(Path(tmp).resolve(), signed=True)
        quietly(pr_fix.start, pr())
        tree = pr().tree
        (tree / "a.txt").write_text("resolved\n")
        quietly(pr_fix.resume, pr())
        assert not pr_fix.signed("HEAD", tree), "the rebase could not sign the commit it wrote"
        before = git("rev-parse", "feature", cwd=fork)

        code, out = quietly(pr_fix.push, pr())
        assert code == 1 and "update-branch" in out and "unsigned" in out, out
        assert git("rev-parse", "feature", cwd=fork) == before, "nothing was pushed"

        (tree / "fix.txt").write_text("a fix\n")
        git("add", "fix.txt", cwd=tree)
        git("commit", "-q", "-m", "a signed fix", cwd=tree)
        sign_head(tree)
        code, out = quietly(pr_fix.push, pr())
        assert code == 1, "a signed head over an unsigned rebased commit still drops the author's signature"
        assert git("rev-parse", "feature", cwd=fork) == before

        git("reset", "-q", "--hard", "HEAD~1", cwd=tree)
        sign_head(tree)
        (tree / "fix.txt").write_text("a fix\n")
        git("add", "fix.txt", cwd=tree)
        git("commit", "-q", "-m", "a signed fix", cwd=tree)
        sign_head(tree)
        code, out = quietly(pr_fix.push, pr())
        assert code == 0, out
        assert git("rev-parse", "feature", cwd=fork) == git("rev-parse", "HEAD", cwd=tree)

        (tree / "other.txt").write_text("unsigned\n")
        git("add", "other.txt", cwd=tree)
        git("commit", "-q", "-m", "an unsigned fix", cwd=tree)
        pushed = git("rev-parse", "feature", cwd=fork)
        code, out = quietly(pr_fix.push, pr())
        assert code == 1, "an unsigned commit is not added to a signed pull request"
        assert git("rev-parse", "feature", cwd=fork) == pushed


def test_an_unsigned_pull_request_is_pushed_unsigned():
    with tempfile.TemporaryDirectory() as tmp:
        pr, _, fork = world(Path(tmp).resolve())
        quietly(pr_fix.start, pr())
        tree = pr().tree
        (tree / "a.txt").write_text("resolved\n")
        quietly(pr_fix.resume, pr())
        assert not pr_fix.signed(pr().tip, tree)
        code, out = quietly(pr_fix.push, pr())
        assert code == 0, out
        assert git("rev-parse", "feature", cwd=fork) == git("rev-parse", "HEAD", cwd=tree)


def test_a_fix_committed_on_top_is_pushed_without_rewriting_the_pull_request():
    with tempfile.TemporaryDirectory() as tmp:
        pr, _, fork = world(Path(tmp).resolve())
        quietly(pr_fix.start, pr())
        tree = pr().tree
        (tree / "a.txt").write_text("resolved\n")
        quietly(pr_fix.resume, pr())
        quietly(pr_fix.push, pr())
        (tree / "fix.txt").write_text("a fix\n")
        git("add", "fix.txt", cwd=tree)
        git("commit", "-q", "-m", "a fix", cwd=tree)
        before = git("rev-parse", "feature", cwd=fork)
        code, out = quietly(pr_fix.push, pr())
        assert code == 0, out
        assert git("rev-parse", "feature^", cwd=fork) == before, "the fix is a new commit on the pushed head"


def test_it_works_from_a_worktree_and_puts_the_pull_request_beside_the_main_clone():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        pr, _, _ = world(root)
        clone = root / "bravebot"
        elsewhere = root / "nested" / "other"
        git("worktree", "add", "-q", "-b", "other", str(elsewhere), "upstream/main", cwd=clone)
        code, out = quietly(pr_fix.start, pr(elsewhere))
        assert code == 1, out
        tree = pr(elsewhere).tree
        assert tree == clone / ".worktrees" / "pr-9", "the main clone's, not the worktree start ran in"
        (tree / "a.txt").write_text("resolved\n")
        code, out = quietly(pr_fix.resume, pr(elsewhere))
        assert code == 0 and "push 9" in out, out
        code, out = quietly(pr_fix.push, pr(elsewhere))
        assert code == 0, out

        code, out = quietly(pr_fix.start, pr(tree))
        assert code == 0 and "nothing to push" in out, "the pull request's own worktree is a place to run from"


def test_a_worktree_deleted_by_hand_does_not_stop_the_pull_request_being_checked_out_again():
    with tempfile.TemporaryDirectory() as tmp:
        pr, _, _ = world(Path(tmp).resolve())
        quietly(pr_fix.start, pr())
        tree = pr().tree
        shutil.rmtree(tree)
        code, out = quietly(pr_fix.start, pr())
        assert code == 1 and "a.txt" in out, out
        assert tree.is_dir()


ROLLUP = [
    {"__typename": "CheckRun", "name": "fmt", "workflowName": "CI", "status": "COMPLETED", "conclusion": "SUCCESS", "detailsUrl": "u1"},
    {"__typename": "CheckRun", "name": "docs", "workflowName": "CI", "status": "COMPLETED", "conclusion": "SKIPPED", "detailsUrl": "u2"},
    {"__typename": "CheckRun", "name": "test", "workflowName": "CI", "status": "COMPLETED", "conclusion": "FAILURE",
     "detailsUrl": "https://github.com/brave/bravebot/actions/runs/5/job/6"},
    {"__typename": "CheckRun", "name": "lint", "workflowName": "", "status": "IN_PROGRESS", "conclusion": "", "detailsUrl": "u4"},
    {"__typename": "StatusContext", "context": "deploy", "state": "PENDING", "targetUrl": "u5"},
    {"__typename": "StatusContext", "context": "legacy", "state": "ERROR", "targetUrl": "u6"},
    {"__typename": "StatusContext", "context": "ok", "state": "SUCCESS", "targetUrl": "u7"},
]


def test_checks_are_split_into_failing_pending_and_passing():
    failing, pending, passing = pr_fix.classify(ROLLUP)
    assert [one[0] for one in failing] == ["CI / test", "legacy"], failing
    assert [one[0] for one in pending] == ["lint", "deploy"], pending
    assert [one[0] for one in passing] == ["CI / fmt", "CI / docs", "ok"], passing
    cancelled = [{"__typename": "CheckRun", "name": "x", "status": "COMPLETED", "conclusion": "CANCELLED"}]
    assert pr_fix.classify(cancelled)[0], "a cancelled job did not pass"


def check_run(conclusion, started, name="Process narration", workflow="Narration"):
    """One run of a check on the head commit, the kind `cancel-in-progress` cancels and replaces."""
    return {"__typename": "CheckRun", "workflowName": workflow, "name": name, "status": "COMPLETED",
            "conclusion": conclusion, "detailsUrl": "u", "startedAt": f"2026-11-01T14:{started}Z"}


def check_status(state, started, context="ci/build"):
    """One commit status on the head commit."""
    return {"__typename": "StatusContext", "context": context, "state": state, "targetUrl": "u",
            "startedAt": f"2026-11-01T14:{started}Z"}


def test_a_run_a_later_run_of_the_same_check_replaced_does_not_count_as_failing():
    """A new run of a workflow cancels the one still going, and GitHub keeps both on the commit. The
    pull request page shows only the later run, so `classify` does too (brave/bravebot#3631)."""
    passed = check_run("SUCCESS", "04:15")
    cancelled = check_run("CANCELLED", "04:00")
    other = check_run("SUCCESS", "04:05", "Specs", "CI")
    cases = {
        "cancelled, then passed": [cancelled, passed, other],
        "passed, listed before the cancelled run it replaced": [passed, cancelled, other],
        "failed, then passed on a re-run": [check_run("FAILURE", "04:00"), passed, other],
        "status failed, then passed": [check_status("FAILURE", "04:00"), check_status("SUCCESS", "04:15"), other],
    }
    for name, rollup in cases.items():
        failing, _, _ = pr_fix.classify(rollup)
        assert failing == [], (name, failing)


def test_only_the_latest_run_of_the_same_check_is_looked_past():
    """A different check, another workflow's check of the same name, or a run that cannot be ordered
    never stands in for the one that failed, so a genuine failure is still reported."""
    cases = {
        "failed, then another check passed": [
            check_run("FAILURE", "04:00", "Specs", "CI"), check_run("SUCCESS", "04:15", "Locales", "CI")],
        "failed, then the same name passed in another workflow": [
            check_run("FAILURE", "04:00", "Affected checks", "CI"),
            check_run("SUCCESS", "04:15", "Affected checks", "Dependencies")],
        "failed and passed at the same time": [check_run("FAILURE", "04:00"), check_run("SUCCESS", "04:00")],
        "cancelled and never replaced": [check_run("CANCELLED", "04:00")],
        "failed and passed with no start time": [
            {k: v for k, v in check_run(result, "04:00").items() if k != "startedAt"}
            for result in ("FAILURE", "SUCCESS")],
    }
    for name, rollup in cases.items():
        failing, _, _ = pr_fix.classify(rollup)
        assert failing, (name, failing)


def test_ci_exits_by_what_is_left_to_do():
    def result(rollup):
        pr = SimpleNamespace(number=9, tree=Path("/nonexistent"), head_sha="abc", rollup=rollup)
        return quietly(pr_fix.ci, pr, None)

    code, out = result([{"__typename": "StatusContext", "context": "ok", "state": "SUCCESS"}])
    assert code == 0 and "1 passed, 0 failed, 0 pending" in out, out
    code, out = result([{"__typename": "StatusContext", "context": "slow", "state": "PENDING", "targetUrl": "u"}])
    assert code == 2 and "pending: slow u" in out, out
    code, out = result([
        {"__typename": "StatusContext", "context": "slow", "state": "PENDING"},
        {"__typename": "StatusContext", "context": "bad", "state": "FAILURE", "targetUrl": "u"},
    ])
    assert code == 1 and "failed (failure): bad u" in out, "a failure is reported without waiting for the rest"
    code, out = result([])
    assert code == 2 and "no checks" in out, "a head GitHub has reported nothing on is not green"


def test_a_job_log_is_cut_to_its_last_lines():
    log = "\n".join(f"line {n}" for n in range(100)) + "\n\n"
    cut = pr_fix.tail(log)
    assert cut.splitlines()[0] == "line 60" and cut.splitlines()[-1] == "line 99", cut
    assert pr_fix.failure_log("https://example.invalid/not-a-job") == ""
    raw = "Lint\tClippy\t2026-10-04T19:35:18.4647472Z \x1b[1m\x1b[91merror\x1b[0m: cannot find `unix`\n"
    assert pr_fix.tail(raw) == "error: cannot find `unix`", pr_fix.tail(raw)


def thread(started, resolved, outdated, path, line, *texts):
    return {
        "isResolved": resolved, "isOutdated": outdated, "path": path, "line": line, "originalLine": line,
        "comments": {"nodes": [
            {"databaseId": started + at, "author": {"login": who}, "authorAssociation": "MEMBER", "body": body}
            for at, (who, body) in enumerate(texts)
        ]},
    }


def test_only_a_review_comment_still_waiting_on_a_change_is_shown():
    data = {"data": {"repository": {"pullRequest": {
        "reviewThreads": {"pageInfo": {"hasNextPage": False}, "nodes": [
            thread(100, True, False, "done.rs", 1, ("ann", "already fixed")),
            thread(200, False, False, "src/a.rs", 12, ("ann", "rename this"), ("bob", "agreed")),
            thread(300, False, True, "src/b.rs", 3, ("ann", "x" * 2000)),
        ]},
        "reviews": {"nodes": [
            {"databaseId": 900, "author": {"login": "ann"}, "authorAssociation": "MEMBER", "state": "CHANGES_REQUESTED", "body": "split this"},
            {"databaseId": 901, "author": {"login": "bob"}, "authorAssociation": "MEMBER", "state": "COMMENTED", "body": "first thoughts"},
            {"databaseId": 902, "author": {"login": "bob"}, "authorAssociation": "MEMBER", "state": "APPROVED", "body": "looks good"},
            {"databaseId": 903, "author": None, "authorAssociation": "NONE", "state": "COMMENTED", "body": ""},
        ]},
    }}}}
    text = "\n".join(pr_fix.open_comments(data))
    assert "done.rs" not in text and "already fixed" not in text, text
    assert "thread 200 on src/a.rs:12\n" in text and "ann, member" in text and "agreed" in text, text
    assert "thread 300 on src/b.rs:3 (outdated" in text and "[cut]" in text, text
    assert "201" not in text, "a thread is answered through the comment that started it, not a later one"
    assert "split this" in text, "the latest review of a reviewer who has not approved since"
    assert "review 900 (changes requested)" in text, "a review is named by its id, which the same words from a later review do not share"
    assert "first thoughts" not in text and "looks good" not in text, "an approval is not a request"


def test_review_threads_are_read_page_by_page_until_none_is_left():
    def page(threads, more, cursor=None):
        info = {"hasNextPage": more} if cursor is None else {"hasNextPage": more, "endCursor": cursor}
        data = {"data": {"repository": {"pullRequest": {
            "reviewThreads": {"pageInfo": info, "nodes": threads}, "reviews": {"nodes": []},
        }}}}
        return SimpleNamespace(stdout=json.dumps(data), returncode=0)

    pages = {
        None: page([thread(100, False, False, "a.rs", 1, ("ann", "first page"))], True, "c1"),
        "c1": page([thread(200, False, False, "b.rs", 2, ("ann", "second page"))], False, "c2"),
    }
    asked = []

    def fake(*args, **kwargs):
        document = [one for one in args if one.startswith("query=")]
        assert len(document) == 1, "each request carries the query document"
        assert "reviewThreads(first: 100, after: $after)" in document[0], "the query binds the cursor to the threads"
        assert re.search(r"\$after: String(?!!)", document[0]), "the query declares the cursor as an optional String"
        after = [one.split("=", 1)[1] for one in args if one.startswith("after=")]
        expected = [[], ["c1"]][len(asked)] if len(asked) < 2 else None
        assert after == expected, f"request {len(asked) + 1} asked for after={after}, expected {expected}"
        asked.append(after)
        return pages[after[0] if after else None]

    with mock.patch.object(pr_fix, "run", fake):
        data = pr_fix.review_data(7)
    assert asked == [[], ["c1"]], asked
    text = "\n".join(pr_fix.open_comments(data))
    assert "thread 100 on a.rs:1" in text and "thread 200 on b.rs:2" in text, text
    assert "partial" not in text, "every page was read"
    assert ("comment", 200) in pr_fix.feedback_ids(data), "a wait sees a comment on a later page"


def test_a_next_page_with_no_cursor_leaves_the_list_marked_partial():
    data = {"data": {"repository": {"pullRequest": {
        "reviewThreads": {"pageInfo": {"hasNextPage": True, "endCursor": None}, "nodes": []},
        "reviews": {"nodes": []},
    }}}}
    calls = []

    def fake(*args, **kwargs):
        assert not calls, "no cursor, so no second request"
        calls.append(args)
        return SimpleNamespace(stdout=json.dumps(data), returncode=0)

    with mock.patch.object(pr_fix, "run", fake):
        got = pr_fix.review_data(7)
    assert len(calls) == 1, "no cursor, so no second request"
    assert "partial" in "\n".join(pr_fix.open_comments(got))


def test_all_lists_the_open_pull_requests_of_the_configured_user():
    with tempfile.TemporaryDirectory() as tmp:
        clone = Path(tmp)
        git("init", "-q", cwd=clone)
        git("config", "user.name", "netzenbot", cwd=clone)
        calls = []
        real = pr_fix.run

        def fake(*args, **kwargs):
            if args[0] != "gh":
                return real(*args, **kwargs)
            calls.append(args)
            return SimpleNamespace(stdout='[{"number": 12}, {"number": 3}]', returncode=0)

        pr_fix.run = fake
        try:
            assert pr_fix.my_pulls(clone) == [3, 12]
        finally:
            pr_fix.run = real
        gh = next(one for one in calls if one[0] == "gh")
        assert gh[gh.index("--author") + 1] == "netzenbot" and gh[gh.index("--repo") + 1] == "brave/bravebot", gh


LOOKUP = ("gh", "pr", "view", "12", "--repo", "brave/bravebot", "--json", "author,reviews")


def review_runner(view, calls, refuse=(), lookup_error=None):
    """A stand-in for `subprocess.run`, beneath the real `run`, so a failing command exits the step unless the
    caller passed `check=False`. It answers the lookup of pull request 12 with `view`, or fails it with
    `lookup_error`, and records each requested_reviewers call. Any other `gh pr view` fails the test, and a
    reviewer named in `refuse` is refused with HTTP 422."""

    def fake(command, **kwargs):
        args = tuple(command)
        if args[:3] == ("gh", "pr", "view"):
            assert args == LOOKUP, args
            if lookup_error:
                return SimpleNamespace(stdout="", stderr=lookup_error, returncode=1)
            return SimpleNamespace(stdout=json.dumps(view), stderr="", returncode=0)
        calls.append(args)
        refused = args[-1].removeprefix("reviewers[]=") in refuse
        return SimpleNamespace(stdout="", stderr="HTTP 422" if refused else "", returncode=1 if refused else 0)

    return fake


def review_with(view, refuse=(), lookup_error=None):
    calls = []
    with mock.patch.object(pr_fix.pr_worktree.subprocess, "run", review_runner(view, calls, refuse, lookup_error)):
        code, out = quietly(pr_fix.review, SimpleNamespace(number=12, url="https://github.com/brave/bravebot/pull/12"))
    return code, out, [one[-1] for one in calls], calls


def submitted(login, state="COMMENTED"):
    return {"author": {"login": login}, "state": state}


def test_review_asks_netzenbot_reviewer_through_the_requested_reviewers_api_when_no_one_has_reviewed():
    code, out, asked, calls = review_with({"author": {"login": "netzenbot"}, "reviews": []})
    assert code == 0 and asked == ["reviewers[]=netzenbot-reviewer"], (asked, out)
    assert calls == [
        (
            "gh", "api", "--method", "POST", "repos/brave/bravebot/pulls/12/requested_reviewers",
            "-f", "reviewers[]=netzenbot-reviewer",
        )
    ], (calls, out)


def test_review_asks_each_account_whose_latest_review_asks_for_changes_in_the_order_they_asked():
    view = {
        "author": {"login": "netzenbot"},
        "reviews": [
            submitted("ann", "CHANGES_REQUESTED"), submitted("bob", "CHANGES_REQUESTED"),
            submitted("netzenbot-reviewer", "APPROVED"), submitted("ann", "CHANGES_REQUESTED"),
        ],
    }
    code, out, asked, _ = review_with(view)
    assert code == 0 and asked == ["reviewers[]=bob", "reviewers[]=ann"], (asked, out)
    assert "requested bob on" in out and "requested ann on" in out, out
    assert "netzenbot-reviewer" not in out, out


def test_review_skips_an_account_that_approved_or_was_dismissed_after_asking_for_changes():
    view = {
        "author": {"login": "netzenbot"},
        "reviews": [
            submitted("ann", "CHANGES_REQUESTED"), submitted("ann", "APPROVED"),
            submitted("bob", "CHANGES_REQUESTED"), submitted("bob", "DISMISSED"),
            submitted("cy", "CHANGES_REQUESTED"),
        ],
    }
    code, out, asked, _ = review_with(view)
    assert code == 0 and asked == ["reviewers[]=cy"], (asked, out)


def test_a_comment_or_pending_review_after_a_request_for_changes_does_not_lift_it():
    view = {
        "author": {"login": "netzenbot"},
        "reviews": [submitted("ann", "CHANGES_REQUESTED"), submitted("ann"), submitted("ann", "PENDING")],
    }
    code, out, asked, _ = review_with(view)
    assert code == 0 and asked == ["reviewers[]=ann"], (asked, out)


def test_review_asks_netzenbot_reviewer_where_no_account_asks_for_changes():
    for reviews in (
        [submitted("ann")], [submitted("ann", "APPROVED")], [submitted("ann", "CHANGES_REQUESTED"), submitted("ann", "APPROVED")],
    ):
        code, out, asked, _ = review_with({"author": {"login": "netzenbot"}, "reviews": reviews})
        assert code == 0 and asked == ["reviewers[]=netzenbot-reviewer"], (reviews, asked, out)


def test_review_does_not_ask_the_author_a_bot_a_deleted_account_or_a_pending_review():
    view = {
        "author": {"login": "ann"},
        "reviews": [
            submitted("ann", "CHANGES_REQUESTED"), submitted("github-actions[bot]", "CHANGES_REQUESTED"),
            {"author": None, "state": "CHANGES_REQUESTED"}, submitted("bob", "PENDING"),
            submitted("netzenbot-reviewer-2", "CHANGES_REQUESTED"),
        ],
    }
    code, out, asked, _ = review_with(view)
    assert code == 0 and asked == ["reviewers[]=netzenbot-reviewer-2"], (asked, out)


def test_review_never_asks_the_author_even_when_the_author_is_the_default_reviewer():
    for reviews in ([], [submitted("ann", "APPROVED")], [submitted("netzenbot-reviewer", "CHANGES_REQUESTED")]):
        view = {"author": {"login": "netzenbot-reviewer"}, "reviews": reviews}
        code, out, asked, calls = review_with(view)
        assert code == 0 and asked == [] and calls == [], (reviews, asked, out)
        assert "no account to ask" in out, out


def test_a_reviewer_github_refuses_does_not_stop_the_others_and_fails_the_step():
    view = {
        "author": {"login": "ann"},
        "reviews": [submitted("bob", "CHANGES_REQUESTED"), submitted("netzenbot-reviewer-2", "CHANGES_REQUESTED")],
    }
    code, out, asked, _ = review_with(view, refuse={"bob"})
    assert code == 1 and asked == ["reviewers[]=bob", "reviewers[]=netzenbot-reviewer-2"], (asked, out)
    assert "could not request bob on" in out and "requested netzenbot-reviewer-2 on" in out, out


def reply_with(text, thread, runner):
    with tempfile.TemporaryDirectory() as tmp:
        file = Path(tmp) / "reply.md"
        if text is not None:
            file.write_text(text, encoding="utf-8")
        real = pr_fix.run
        pr_fix.run = runner
        try:
            return quietly(pr_fix.reply, SimpleNamespace(number=12, url="https://github.com/brave/bravebot/pull/12"), thread, str(file))
        finally:
            pr_fix.run = real


def test_a_reply_goes_under_the_thread_it_names_and_otherwise_on_the_pull_request():
    calls = []

    def posted(*args, **kwargs):
        calls.append(args)
        return SimpleNamespace(stdout="https://github.com/brave/bravebot/pull/12#discussion_r5\n", stderr="", returncode=0)

    code, out = reply_with("Added a note to the description.\n", 4298960416, posted)
    assert code == 0 and out.strip() == "https://github.com/brave/bravebot/pull/12#discussion_r5", out
    code, _ = reply_with("Nothing changed.", None, posted)
    assert code == 0
    assert calls == [
        (
            "gh", "api", "--method", "POST", "repos/brave/bravebot/pulls/12/comments/4298960416/replies",
            "-f", "body=Added a note to the description.", "--jq", ".html_url",
        ),
        (
            "gh", "api", "--method", "POST", "repos/brave/bravebot/issues/12/comments",
            "-f", "body=Nothing changed.", "--jq", ".html_url",
        ),
    ], calls


def test_a_reply_that_is_empty_or_has_an_em_dash_is_not_posted():
    def never(*args, **kwargs):
        raise AssertionError(f"posted {args}")

    for text, said in (("  \n", "is empty"), (f"Left as is {pr_fix.EM_DASH} on purpose.", "has an em-dash"), (None, "cannot read")):
        code, out = reply_with(text, 5, never)
        assert code == 1 and said in out, (text, out)


def test_a_refused_reply_fails_the_step_with_the_reason():
    code, out = reply_with(
        "Fixed.", 5, lambda *args, **kwargs: SimpleNamespace(stdout="", stderr="gh: Not Found (HTTP 404)", returncode=1)
    )
    assert code == 1 and "could not post on https://github.com/brave/bravebot/pull/12" in out and "HTTP 404" in out, out


def test_reply_takes_a_file_and_one_pull_request_and_only_it_takes_a_thread():
    with in_a_git_directory():
        for argv, said in (
            (["reply", "9"], "reply needs --body-file"),
            (["reply", "12,13", "--body-file", "f"], "reply takes one pull request"),
            (["ci", "9", "--thread", "5"], "only reply takes --thread"),
            (["ci", "9", "--body-file", "f"], "only open and reply take --body-file"),
        ):
            with mock.patch.object(sys, "argv", ["pr-fix.py", *argv]):
                code, out = quietly(pr_fix.main)
            assert code == 2 and said in out, (argv, out)


def rerun_with(job, runner):
    real = pr_fix.run
    pr_fix.run = runner
    pr = SimpleNamespace(number=12, url="https://github.com/brave/bravebot/pull/12", rollup=ROLLUP)
    try:
        return quietly(pr_fix.rerun, pr, job)
    finally:
        pr_fix.run = real


def test_rerun_re_runs_a_failing_job_of_the_pull_request_and_no_other():
    calls = []

    def ran(*args, **kwargs):
        calls.append(args)
        return SimpleNamespace(stdout="", stderr="", returncode=0)

    code, out = rerun_with(6, ran)
    assert code == 0 and "re-running job 6 on https://github.com/brave/bravebot/pull/12" in out, out
    assert calls == [("gh", "run", "rerun", "--job", "6", "--repo", "brave/bravebot")], calls

    def never(*args, **kwargs):
        raise AssertionError(f"ran {args}")

    # 5 is the run, not a job; 7 is no check of the pull request; the status contexts have no job.
    for job in (5, 7, 0):
        code, out = rerun_with(job, never)
        assert code == 1 and f"job {job} is not a failing job on" in out, (job, out)


def test_a_refused_rerun_fails_the_step_with_the_reason():
    code, out = rerun_with(
        6, lambda *args, **kwargs: SimpleNamespace(stdout="", stderr="HTTP 403: Must have admin rights", returncode=1)
    )
    assert code == 1 and "could not re-run job 6 on" in out and "HTTP 403" in out, out


def test_rerun_takes_one_job_of_one_pull_request_and_only_it_takes_a_job():
    with in_a_git_directory():
        for argv, said in (
            (["rerun", "9"], "rerun needs --job"),
            (["rerun", "12,13", "--job", "6"], "rerun takes one pull request"),
            (["ci", "9", "--job", "6"], "only rerun takes --job"),
        ):
            with mock.patch.object(sys, "argv", ["pr-fix.py", *argv]):
                code, out = quietly(pr_fix.main)
            assert code == 2 and said in out, (argv, out)


def test_a_failed_reviewer_lookup_stops_the_step_before_any_request_is_sent():
    code, out, asked, calls = review_with(None, lookup_error="HTTP 502 Bad Gateway")
    assert code == 1 and "HTTP 502 Bad Gateway" in out, out
    assert asked == [] and calls == [], (calls, "a failed lookup must not fall back to the default reviewer")


def test_a_refused_review_request_fails_the_step():
    code, out, _, _ = review_with({"author": {"login": "ann"}, "reviews": []}, refuse={"netzenbot-reviewer"})
    assert code == 1 and "HTTP 422" in out, out


def test_a_refused_review_request_prints_the_reason_gh_api_writes_to_stdout_and_its_status_line():
    # gh api puts the response body, which holds the reason, on stdout and only a summary on stderr.
    status = "gh: Validation Failed (HTTP 422)"
    reason = {"message": "Validation Failed", "errors": ["Review cannot be requested from pull request author."]}

    def refused(stderr, stdout):
        def fake(*args, **kwargs):
            if args[:3] == ("gh", "pr", "view"):
                assert args == LOOKUP, args
                return SimpleNamespace(stdout=json.dumps({"author": {"login": "ann"}, "reviews": []}), stderr="", returncode=0)
            return SimpleNamespace(stdout=stdout, stderr=stderr, returncode=1)

        return fake

    real = pr_fix.run
    try:
        for stderr, stdout in ((status, json.dumps(reason)), ("", json.dumps(reason)), (status, "")):
            pr_fix.run = refused(stderr, stdout)
            code, out = quietly(pr_fix.review, SimpleNamespace(number=12, url="u"))
            lines = out.splitlines()
            assert code == 1 and lines[0] == "could not request netzenbot-reviewer on u:", out
            assert len(lines) == 1 + bool(stderr) + bool(stdout), (stderr, stdout, out)
            if stderr:
                assert lines[1] == status, (stderr, stdout, out)
            if stdout:
                assert json.loads(lines[-1]) == reason, (stderr, stdout, out)
    finally:
        pr_fix.run = real


def test_pull_requests_are_named_by_commas_spaces_or_links_and_once_each():
    named = pr_fix.pr_numbers(
        ["12,7", "https://github.com/brave/bravebot/pull/9/files #7", " 3 "], Path("."),
    )
    assert named == [12, 7, 9, 3], named
    code, _ = quietly(pr_fix.pr_numbers, ["12,nonsense"], Path("."))
    assert code == 1, "one bad name stops the run before any pull request is touched"


def test_several_pull_requests_run_at_once_and_a_failure_outranks_one_still_running():
    with tempfile.TemporaryDirectory() as tmp:
        meet = Path(tmp)
        script = (
            "import sys, time, pathlib\n"
            f"d = pathlib.Path({str(meet)!r}); n = sys.argv[1]\n"
            "(d / n).write_text('here')\n"
            "end = time.time() + 20\n"
            "while len(list(d.iterdir())) < 3 and time.time() < end: time.sleep(0.05)\n"
            "print('saw', len(list(d.iterdir())), 'of 3 for', n)\n"
            "sys.exit({'1': 0, '2': 2, '3': 1}[n])\n"
        )
        real = pr_fix.child_command
        pr_fix.child_command = lambda step, number, flags: [sys.executable, "-c", script, str(number)]
        try:
            code, out = quietly(pr_fix.fan_out, "ci", [3, 1, 2], [])
        finally:
            pr_fix.child_command = real
        assert out.count("saw 3 of 3") == 3, "each ran while the others were running"
        assert code == 1, "a failure outranks a check still running"


def test_a_pull_request_that_settles_is_printed_and_flushed_before_the_others_have():
    opened = threading.Event()
    events = []

    class Pipe:
        def write(self, text):
            events.append(("write", text))
            if text.startswith("== #2"):
                opened.set()
            return len(text)

        def flush(self):
            events.append(("flush", ""))

    def child(command, **kwargs):
        if command[1] == "1":
            return SimpleNamespace(returncode=0, stdout=f"released by #2 printed: {opened.wait(10)}\n")
        return SimpleNamespace(returncode=1, stdout="failed: lint\n")

    with mock.patch.object(pr_fix, "child_command", lambda step, number, flags: [step, str(number)]), \
            mock.patch.object(pr_fix.subprocess, "run", child), contextlib.redirect_stdout(Pipe()):
        code = pr_fix.fan_out("ci", [1, 2], ["--wait"], queued=False)
    text = "".join(one for kind, one in events if kind == "write")
    assert "released by #2 printed: True" in text, "#1 was held up until #2 reached stdout\n" + text
    kinds = [(kind, one.split("\n")[0]) for kind, one in events]
    second, first = kinds.index(("write", "== #2")), kinds.index(("write", "== #1"))
    assert second < first and ("flush", "") in kinds[second:first], "#2 is flushed before #1 is printed\n" + text
    assert code == 1


def test_pull_requests_that_wait_are_not_queued_behind_each_other():
    together = threading.Barrier(3, timeout=10)

    def child(command, **kwargs):
        try:
            together.wait()
        except threading.BrokenBarrierError:
            return SimpleNamespace(returncode=1, stdout="never began beside the others\n")
        return SimpleNamespace(returncode=2, stdout="pending\n")

    with mock.patch.object(pr_fix, "MAX_PARALLEL", 2), \
            mock.patch.object(pr_fix, "child_command", lambda step, number, flags: [step, str(number)]), \
            mock.patch.object(pr_fix.subprocess, "run", child):
        code, out = quietly(pr_fix.fan_out, "ci", [1, 2, 3], ["--wait"], False)
    assert code == 2 and out.count("pending") == 3, "three waits began together under a cap of two\n" + out


class Clock:
    """Time that only the code under test moves: a sleep or a slow call advances it by what it took."""

    def __init__(self):
        self.now = 0.0
        self.time = SimpleNamespace(monotonic=lambda: self.now, sleep=self.sleep)

    def sleep(self, seconds):
        self.now += seconds


PENDING = [{"__typename": "CheckRun", "name": "test", "workflowName": "CI", "status": "IN_PROGRESS", "detailsUrl": "u"}]
PASSING = [{"__typename": "CheckRun", "name": "test", "workflowName": "CI", "status": "COMPLETED", "conclusion": "SUCCESS"}]


def feedback_answer(*started, review=None, cursor=None):
    """What the GraphQL query answers when each id in `started` begins an unresolved thread, and `review`, if given, is
    the id of a reviewer's latest change-asking review. With `cursor`, the page says another page follows it."""
    reviews = [] if review is None else [
        {"databaseId": review, "author": {"login": "ann"}, "authorAssociation": "MEMBER", "state": "CHANGES_REQUESTED", "body": "split this"}
    ]
    threads = [
        {
            "isResolved": False, "isOutdated": False, "path": "a.rs", "line": 1, "originalLine": 1,
            "comments": {"nodes": [{"databaseId": one, "author": {"login": "ann"}, "authorAssociation": "MEMBER", "body": "fix"}]},
        }
        for one in started
    ]
    data = {"data": {"repository": {"pullRequest": {
        "reviewThreads": {"pageInfo": {"hasNextPage": cursor is not None, "endCursor": cursor}, "nodes": threads},
        "reviews": {"nodes": reviews},
    }}}}
    return SimpleNamespace(stdout=json.dumps(data), returncode=0)


def gh(view, feedback=lambda: feedback_answer()):
    """A stand-in for `run` that answers the GraphQL review query with `feedback()` and everything else with `view`."""

    def answer(*args, **kwargs):
        if "graphql" in args:
            return feedback()
        return view(*args, **kwargs)

    return answer


def test_a_wait_ends_at_its_deadline_counting_the_start_up_and_every_poll():
    clock, polls = Clock(), []

    def look(number, create):
        clock.now += 10
        return SimpleNamespace(number=number, tree=Path("/nonexistent"), head_sha="abc", rollup=PENDING)

    def poll(*args, **kwargs):
        clock.now += 4
        polls.append(clock.now)
        return SimpleNamespace(stdout=json.dumps({"state": "OPEN", "statusCheckRollup": PENDING}), returncode=0)

    argv = ["pr-fix.py", "ci", "7", "--wait", "--wait-seconds", "95"]
    with mock.patch.object(sys, "argv", argv), mock.patch.object(pr_fix, "time", clock.time), \
            mock.patch.object(pr_fix, "git", lambda *a, **k: "/tmp"), \
            mock.patch.object(pr_fix, "lookup", look), mock.patch.object(pr_fix, "run", gh(poll)):
        code, out = quietly(pr_fix.main)
    assert code == 2 and "0 passed, 0 failed, 1 pending" in out, out
    assert 95 <= clock.now <= 95 + 4, f"stopped at {clock.now}s: the deadline plus the poll that was under way"
    assert len(polls) == 3, polls


def wait_on(polls, wait_seconds=540, feedback=lambda: feedback_answer(), rollup=PENDING):
    """Run `ci 7 --wait` against a pull request whose checks are `rollup`, answering each poll of the pull request
    with `polls` and each look at its review comments with `feedback`."""
    clock, asked = Clock(), []

    def look(number, create):
        return SimpleNamespace(number=number, tree=Path("/nonexistent"), head_sha="abc", rollup=rollup)

    def poll(*args, **kwargs):
        asked.append(kwargs)
        return polls(clock, kwargs)

    argv = ["pr-fix.py", "ci", "7", "--wait", "--wait-seconds", str(wait_seconds)]
    with mock.patch.object(sys, "argv", argv), mock.patch.object(pr_fix, "time", clock.time), \
            mock.patch.object(pr_fix, "git", lambda *a, **k: "/tmp"), \
            mock.patch.object(pr_fix, "lookup", look), mock.patch.object(pr_fix, "run", gh(poll, feedback)):
        code, out = quietly(pr_fix.main)
    return code, out, asked, clock.now


def still_open(rollup=PENDING):
    def polls(clock, kwargs):
        view = {"state": "OPEN", "url": "https://github.com/brave/bravebot/pull/7", "statusCheckRollup": rollup}
        return SimpleNamespace(stdout=json.dumps(view), returncode=0)

    return polls


def test_a_wait_ends_when_a_reviewer_writes_while_the_checks_are_still_pending():
    looks = []

    def feedback():
        looks.append(1)
        return feedback_answer(500, 501) if len(looks) >= 3 else feedback_answer(500)

    code, out, _, elapsed = wait_on(still_open(), feedback=feedback)
    assert code == 3 and "1 new comment(s) or review(s)" in out and "comments 7" in out, (code, out)
    assert "0 passed, 0 failed, 1 pending" in out, "the checks are still reported"
    assert len(looks) == 3 and elapsed < 540, f"{len(looks)} looks over {elapsed}s: the wait ran on past the comment"


def test_a_new_review_that_asks_for_a_change_ends_the_wait_after_the_checks_have_passed():
    looks = []

    def feedback():
        looks.append(1)
        return feedback_answer(review=900) if len(looks) >= 2 else feedback_answer()

    code, out, _, _ = wait_on(still_open(PASSING), feedback=feedback, rollup=PENDING)
    assert code == 3 and "1 passed, 0 failed, 0 pending" in out, "a pull request that is green still has review feedback to answer\n" + out


def test_feedback_that_was_there_when_the_wait_began_does_not_end_it():
    code, out, _, elapsed = wait_on(still_open(), wait_seconds=100, feedback=lambda: feedback_answer(500, review=900))
    assert code == 2 and "review feedback arrived" not in out, (code, out)
    assert elapsed >= 100, f"the wait ended at {elapsed}s on comments the caller has already read"


def test_a_failing_check_outranks_review_feedback_in_the_exit_code():
    failing = [{"__typename": "StatusContext", "context": "bad", "state": "FAILURE", "targetUrl": "u"}]
    looks = []

    def feedback():
        looks.append(1)
        return feedback_answer(500) if len(looks) >= 2 else feedback_answer()

    code, out, _, _ = wait_on(still_open(failing), feedback=feedback)
    assert code == 1 and "failed (failure): bad u" in out, (code, out)


def test_a_check_that_failed_is_reported_when_the_feedback_read_after_it_times_out():
    failing = [{"__typename": "StatusContext", "context": "bad", "state": "FAILURE", "targetUrl": "u"}]
    for name, steps in {
        "on a later page": (FIRST_PAGE, EMPTY_SECOND_PAGE, FIRST_PAGE, None),
        "on the first page": (FIRST_PAGE, EMPTY_SECOND_PAGE, None),
    }.items():
        looks, count, timed_out = paged_looks(*steps), [], []

        def feedback():
            count.append(1)
            try:
                return looks(len(count))
            except subprocess.TimeoutExpired:
                timed_out.append(len(count))
                raise

        code, out, _, _ = wait_on(still_open(failing), feedback=feedback)
        assert timed_out and timed_out[0] == len(steps), \
            (name, "the read after the checks was not cut short by the scripted timeout", timed_out, len(count))
        assert code == 1, (name, code, out)
        assert "0 passed, 1 failed, 0 pending" in out and "failed (failure): bad u" in out, (name, out)
        assert "pending:" not in out, (name, out)


def check_with(looks, failed=0, answered=3, paged=False, until_feedback=False):
    """Run `check 7 --target t` while the review query answers each look with `looks(n)` for the n-th look,
    the checks running until `answered` looks have been made, or a second has passed, and exiting with `failed`.
    With `until_feedback`, the checks run until the feedback watcher reports feedback instead, and the call fails
    with a message saying so if it has not by five seconds.
    With `paged`, the clock stands still so that every page of a look is requested inside its time limit.
    Returns the exit code, what was printed and how many looks were made."""
    count, enough, started, watchers, notified = [], threading.Event(), threading.Event(), [], []
    real_watch = pr_fix.watch_feedback

    def feedback():
        count.append(1)
        if len(count) >= answered:
            enough.set()
        return looks(len(count))

    def watching(number, stop, arrived):
        watchers.append(arrived)
        started.set()
        return real_watch(number, stop, arrived)

    def commands(tree, run, log):
        if until_feedback:
            deadline = time.monotonic() + 5
            notified.append(started.wait(5) and watchers[0].wait(max(0.0, deadline - time.monotonic())))
        else:
            enough.wait(1)
        return failed

    pr = SimpleNamespace(number=7, tree=Path("/nonexistent"))
    frozen = Clock().time if paged else pr_fix.time
    with mock.patch.object(pr_fix, "POLL_SECONDS", 0.01), mock.patch.object(pr_fix, "rebase_dir", lambda tree: None), \
            mock.patch.object(pr_fix, "time", frozen), mock.patch.object(pr_fix, "watch_feedback", watching), \
            mock.patch.object(pr_fix.pr_worktree, "run_commands", commands), \
            mock.patch.object(pr_fix, "run", gh(lambda *a, **k: None, feedback)):
        code, out = quietly(pr_fix.check, pr, ["t"])
    if until_feedback:
        assert notified == [True], \
            f"the feedback watcher had not reported feedback after five seconds ({len(count)} looks made)\n{out}"
    return code, out, len(count)


def paged_looks(*steps):
    """The answer to the n-th request of the review query, one step per request: `(started, cursor)` is a page of
    threads starting with the ids in `started` that says another page follows when `cursor` is given, and None is a
    request that times out. The last step answers every request after the script."""

    def looks(n):
        step = steps[min(n, len(steps)) - 1]
        if step is None:
            raise subprocess.TimeoutExpired("gh", 1)
        started, cursor = step
        return feedback_answer(*started, cursor=cursor)

    return looks


FIRST_PAGE = ((500,), "c1")
EMPTY_SECOND_PAGE = ((), None)


def test_a_check_reports_a_comment_that_appears_only_on_the_second_page_of_threads():
    looks = paged_looks(FIRST_PAGE, EMPTY_SECOND_PAGE, FIRST_PAGE, ((600,), None))
    code, out, _ = check_with(looks, paged=True, until_feedback=True)
    assert code == 3, (code, out)
    assert "review feedback arrived while checking: 1 new comment(s)" in out and "comments 7" in out, out


def test_a_look_that_times_out_on_a_later_page_is_skipped_quietly_and_a_later_look_reports_page_two():
    looks = paged_looks(FIRST_PAGE, EMPTY_SECOND_PAGE, FIRST_PAGE, None, FIRST_PAGE, ((600,), None))
    code, out, made = check_with(looks, paged=True, until_feedback=True)
    assert code == 3, (code, out, made)
    assert out.count("review feedback arrived") == 1 and "1 new comment(s)" in out, out
    assert "Timeout" not in out and "timed out" not in out, out


def test_a_later_page_timing_out_still_reports_the_new_feedback_on_the_pages_it_read():
    looks = paged_looks(FIRST_PAGE, EMPTY_SECOND_PAGE, ((500, 501), "c1"), None)
    code, out, _ = check_with(looks, paged=True, until_feedback=True)
    assert code == 3, (code, out)
    assert "review feedback arrived while checking: 1 new comment(s)" in out, out


def test_a_first_look_cut_short_by_a_timeout_is_not_the_baseline():
    # Page two holds comment 600 from the start. A baseline of page one alone would report it as new.
    looks = paged_looks(FIRST_PAGE, None, FIRST_PAGE, ((600,), None), FIRST_PAGE, ((600,), None))
    code, out, made = check_with(looks, answered=8, paged=True)
    assert code == 0 and "review feedback" not in out, (code, out)
    assert made >= 6, made


def test_a_check_says_when_a_reviewer_writes_while_it_runs():
    code, out, _ = check_with(lambda n: feedback_answer(500, 501) if n >= 2 else feedback_answer(500))
    assert code == 3, (code, out)
    assert "review feedback arrived while checking: 1 new comment(s)" in out and "comments 7" in out, out


def test_a_failing_check_outranks_review_feedback_that_arrived_while_it_ran():
    code, out, _ = check_with(lambda n: feedback_answer(review=900) if n >= 2 else feedback_answer(), failed=1)
    assert code == 1 and "review feedback arrived while checking" in out, (code, out)


def test_feedback_there_when_the_check_began_does_not_change_its_result():
    code, out, looks = check_with(lambda n: feedback_answer(500, review=900))
    assert code == 0 and "review feedback" not in out, (code, out)
    assert looks >= 3, looks


def test_a_look_github_refuses_while_a_check_runs_prints_nothing_and_is_skipped():
    refused = SimpleNamespace(stdout="", stderr="HTTP 502", returncode=1)
    code, out, _ = check_with(lambda n: refused if n in (1, 3) else feedback_answer(500) if n == 2 else feedback_answer(500, 501),
                              answered=4)
    assert code == 3 and "HTTP 502" not in out and "failed" not in out, (code, out)


def test_feedback_is_the_unresolved_comments_and_the_latest_change_asking_review_of_each_reviewer():
    data = json.loads(feedback_answer(500, review=900).stdout)
    assert pr_fix.feedback_ids(data) == {("comment", 500), ("review", 900)}
    request = data["data"]["repository"]["pullRequest"]
    request["reviewThreads"]["nodes"][0]["isResolved"] = True
    request["reviews"]["nodes"].append({
        "databaseId": 901, "author": {"login": "ann"}, "authorAssociation": "MEMBER", "state": "APPROVED", "body": "ok",
    })
    assert pr_fix.feedback_ids(data) == set(), "a resolved thread and a review since approved are not waiting on a change"


def test_a_wait_ends_when_the_pull_request_is_merged_while_its_checks_are_still_pending():
    polled = []

    def merged_on_the_third_poll(clock, kwargs):
        polled.append(clock.now)
        state = "MERGED" if len(polled) == 3 else "OPEN"
        view = {"state": state, "url": "https://github.com/brave/bravebot/pull/7", "statusCheckRollup": PENDING}
        return SimpleNamespace(stdout=json.dumps(view), returncode=0)

    code, out, _, elapsed = wait_on(merged_on_the_third_poll)
    assert code == 1 and "pull/7 is merged" in out, (code, out)
    assert len(polled) == 3 and elapsed < 540, f"{len(polled)} polls over {elapsed}s: the wait ran on after the merge"


def test_a_poll_that_hangs_is_given_no_more_time_than_the_wait_has_left():
    def hangs(clock, kwargs):
        clock.now += kwargs["timeout"]
        raise subprocess.TimeoutExpired("gh", kwargs["timeout"])

    code, out, asked, elapsed = wait_on(hangs, wait_seconds=100)
    assert code == 2 and "0 passed, 0 failed, 1 pending" in out, (code, out)
    assert [one["timeout"] for one in asked] == [70], f"the wait has 100 - 30 s left at the first poll: {asked}"
    assert elapsed <= 100, f"stopped at {elapsed}s, after the 100 s the wait was given"


def test_review_threads_stop_being_requested_once_the_shared_budget_is_spent():
    clock, asked = Clock(), []

    def page(threads, cursor):
        info = {"hasNextPage": cursor is not None, "endCursor": cursor}
        data = {"data": {"repository": {"pullRequest": {
            "reviewThreads": {"pageInfo": info, "nodes": threads}, "reviews": {"nodes": []},
        }}}}
        return SimpleNamespace(stdout=json.dumps(data), returncode=0)

    def slow(cost):
        def fake(*args, **kwargs):
            assert len(asked) < 2, "a request was started after the budget was spent"
            asked.append(kwargs["timeout"])
            clock.now += cost
            if len(asked) == 1:
                return page([thread(100, False, False, "a.rs", 1, ("ann", "first"))], "c1")
            return page([thread(200, False, False, "b.rs", 2, ("ann", "second"))], None)

        return fake

    with mock.patch.object(pr_fix, "time", clock.time), mock.patch.object(pr_fix, "run", slow(40)):
        found = pr_fix.waiting_feedback(7, clock.now + 100)
    assert asked == [100, 60] and ("comment", 200) in found, (asked, found)
    assert clock.now <= 100, "a comment on a later page is seen within the budget"

    asked.clear()
    clock.now = 0.0
    with mock.patch.object(pr_fix, "time", clock.time), mock.patch.object(pr_fix, "run", slow(100)):
        assert pr_fix.waiting_feedback(7, 100) is None, "a spent budget ends the look as timed out"
    assert asked == [100], "no second page was requested after the budget was spent"


def test_pull_requests_that_wait_share_what_is_left_of_one_wait():
    calls = []

    def fan_out(step, numbers, flags, queued=True):
        calls.append((step, numbers, flags, queued))
        return 0

    def no_lookup(*args, **kwargs):
        raise AssertionError("a single pull request reached GitHub")

    def main(*argv):
        clock = Clock()

        def git(*args, **kwargs):
            clock.now += 50
            return "/tmp"

        with mock.patch.object(sys, "argv", ["pr-fix.py", *argv]), mock.patch.object(pr_fix, "fan_out", fan_out), \
                mock.patch.object(pr_fix, "git", git), mock.patch.object(pr_fix, "lookup", no_lookup), \
                mock.patch.object(pr_fix, "time", clock.time):
            return quietly(pr_fix.main)[0]

    assert main("ci", "1,2", "--wait", "--wait-seconds", "100") == 0
    step, numbers, flags, queued = calls[-1]
    left = int(flags[flags.index("--wait-seconds") + 1])
    assert (step, numbers, queued) == ("ci", [1, 2], False) and "--wait" in flags, calls[-1]
    assert left == 50, f"each process is given the 50 s left of the wait, not 100: {flags}"
    main("ci", "1,2")
    assert calls[-1] == ("ci", [1, 2], [], True), "a step that waits for nothing is still held to the cap"
    assert main("ci", "1", "--wait-seconds", "30") == 2, "a wait length needs the wait it is for"


def test_the_command_each_pull_request_runs_carries_the_step_and_its_flags():
    command = pr_fix.child_command("check", 9, ["--target", "check-spec"])
    assert command[2:] == ["check", "9", "--target", "check-spec"], command
    assert Path(command[1]).name == "pr-fix.py", command


def test_a_branch_checked_out_outside_the_worktrees_directory_is_not_used_unless_the_person_agrees():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        pr, _, _ = world(root)
        clone, elsewhere = root / "bravebot", root / "elsewhere"
        helpers.the_forks_feature_in(clone, elsewhere)
        head, base = git("rev-parse", "HEAD", cwd=elsewhere), git("rev-parse", "upstream/main", cwd=clone)

        for step in ("start", "continue", "check", "push"):
            code, out = run_main(pr(), step, "9")
            assert code == 1 and f"feature is already checked out at {elsewhere}, which is outside " in out, (step, out)
            assert f"{pr_fix.SCRIPT} {step} 9 --use-existing" in out and "a.txt" not in out, (step, out)
            assert "locked" not in out and f"`/add-dir {elsewhere}`" in out and "no worktree was touched" in out, out
        assert git("rev-parse", "HEAD", cwd=elsewhere) == head and pr_fix.rebase_dir(elsewhere) is None
        assert git("rev-parse", "upstream/main", cwd=clone) == base, "not even a fetch happened"
        assert not (clone / ".worktrees").exists(), "nothing was made in the standard place"

        code, out = run_main(pr(), "start", "9", "--use-existing")
        assert code == 1 and "  a.txt:1-5" in out, out
        assert f"worktree {elsewhere}" in out, out
        assert f"reused: feature is already checked out in {elsewhere} (outside the main clone" in out, out
        assert not (clone / ".worktrees").exists(), "the standard place is not made as well"

        (elsewhere / "a.txt").write_text("from main and the pull request\n")
        code, out = run_main(pr(), "continue", "9")
        assert code == 1 and "--use-existing" in out, "a yes given to one step is not given to the next"
        code, out = run_main(pr(), "continue", "9", "--use-existing")
        assert code == 0 and "push 9" in out and "reused: feature" in out, out


def test_a_reused_worktree_with_uncommitted_changes_says_it_was_reused_when_start_refuses_it():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        pr, _, _ = world(root)
        elsewhere = root / "elsewhere"
        helpers.the_forks_feature_in(root / "bravebot", elsewhere)
        (elsewhere / "a.txt").write_text("the person's own edit\n")
        code, out = run_main(pr(), "start", "9", "--use-existing")
        assert code == 1 and f"{elsewhere} has uncommitted changes" in out, out
        assert "reused: feature is already checked out in" in out, out


def test_a_branch_checked_out_in_the_main_clone_is_not_rebased_there_unless_the_person_agrees():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        pr, _, _ = world(root)
        clone, other = root / "bravebot", root / "other"
        git("fetch", "-q", "origin", cwd=clone)
        git("checkout", "-q", "-b", "feature", "origin/feature", cwd=clone)
        git("worktree", "add", "-q", "-b", "other", str(other), "upstream/main", cwd=clone)
        head = git("rev-parse", "HEAD", cwd=clone)

        code, out = run_main(pr(other), "start", "9")
        assert code == 1 and f"feature is already checked out at {clone}, which is the main clone, " in out, out
        assert "git worktree remove" not in out, "git refuses to remove the main working tree"
        assert git("rev-parse", "HEAD", cwd=clone) == head and pr_fix.rebase_dir(clone) is None


def test_a_worktree_start_is_run_from_is_used_even_when_it_is_outside_the_worktrees_directory():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        pr, _, _ = world(root)
        elsewhere = root / "elsewhere"
        helpers.the_forks_feature_in(root / "bravebot", elsewhere)
        code, out = run_main(pr(elsewhere), "start", "9")
        assert code == 1 and "  a.txt:1-5" in out and "already checked out at" not in out, out
        assert pr_fix.rebase_dir(elsewhere) is not None, "the rebase ran in the tree the caller is in"


@contextlib.contextmanager
def in_a_git_directory():
    with tempfile.TemporaryDirectory() as tmp:
        git("init", "-q", cwd=tmp)
        with contextlib.chdir(tmp):
            yield


def run_main(pr, *argv):
    with in_a_git_directory(), mock.patch.object(pr_fix, "lookup", lambda number, create: pr):
        with mock.patch.object(sys, "argv", ["pr-fix.py", *argv]):
            return quietly(pr_fix.main)


def test_no_step_works_in_a_locked_worktree_until_the_person_agrees():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        pr, _, _ = world(root)
        clone, elsewhere = root / "bravebot", root / "elsewhere"
        helpers.the_forks_feature_in(clone, elsewhere, lock="build running")
        head, base = git("rev-parse", "HEAD", cwd=elsewhere), git("rev-parse", "upstream/main", cwd=clone)

        for step in ("start", "continue", "check", "push"):
            code, out = run_main(pr(), step, "9")
            assert code == 1 and "build running" in out, (step, out)
            assert f"{pr_fix.SCRIPT} {step} 9 --use-existing" in out, (step, out)
            assert "a.txt" not in out, "no conflict was reached"
        assert git("rev-parse", "HEAD", cwd=elsewhere) == head and pr_fix.rebase_dir(elsewhere) is None
        assert git("rev-parse", "upstream/main", cwd=clone) == base, "not even a fetch happened"

        code, out = run_main(pr(), "check", "9", "--target", "check-spec")
        assert code == 1 and f"{pr_fix.SCRIPT} check 9 --target check-spec --use-existing" in out, "the targets are kept"

        code, out = run_main(pr(), "start", "9", "--use-locked")
        assert code == 1 and "  a.txt:1-5" in out and "locked: build running" in out, out
        (elsewhere / "a.txt").write_text("from main and the pull request\n")
        code, out = run_main(pr(), "continue", "9")
        assert code == 1 and "--use-existing" in out, "a yes given to one step is not given to the next"
        code, out = run_main(pr(), "continue", "9", "--use-existing")
        assert code == 0 and "push 9" in out, out


def test_the_steps_that_only_read_the_pull_request_run_in_a_locked_worktree_without_asking():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        pr, _, _ = world(root)
        helpers.the_forks_feature_in(root / "bravebot", root / "elsewhere", lock="build running")
        fakes = {name: (lambda *args: 0) for name in ("ci", "comments", "review")}
        with mock.patch.multiple(pr_fix, **fakes):
            for step in fakes:
                assert run_main(pr(), step, "9")[0] == 0, step


def test_a_session_run_from_a_locked_worktree_is_not_stopped_by_its_lock():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        pr, _, _ = world(root)
        elsewhere = root / "elsewhere"
        helpers.the_forks_feature_in(root / "bravebot", elsewhere, lock="build running")
        code, out = run_main(pr(elsewhere), "start", "9")
        assert code == 1 and "  a.txt:1-5" in out and "--use-locked" not in out, out
        assert "(the checkout this was run from; locked: build running)" in out, out


def test_use_existing_is_refused_where_it_cannot_apply():
    with in_a_git_directory():
        for argv, said in (
            (["ci", "9", "--use-existing"], "only start, continue, check, push, open and issue with --branch"),
            (["start", "12,13", "--use-existing"], "takes the one pull request"),
            (["issue", "5", "--use-existing"], "only start, continue, check, push, open and issue with --branch"),
        ):
            with mock.patch.object(sys, "argv", ["pr-fix.py", *argv]):
                code, out = quietly(pr_fix.main)
            assert code == 2 and said in out, (argv, out)


def test_the_lock_is_outside_git_and_the_same_from_every_worktree_of_a_clone():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        one, two = root / "one", root / "two"
        for clone in (one, two):
            git("init", "-q", str(clone), cwd=root)
            git("commit", "-q", "--allow-empty", "-m", "x", cwd=clone)
        tree = root / "one-tree"
        git("worktree", "add", "-q", "-b", "other", str(tree), cwd=one)
        lock = pr_fix.lock_path(one)
        assert ".git" not in lock.parts and one not in lock.parents, lock
        assert lock.parent == Path(tempfile.gettempdir()), lock
        assert pr_fix.lock_path(tree) == lock, "a worktree shares its clone's lock"
        assert pr_fix.lock_path(two) != lock, "another clone is not held up by this one"


def test_only_one_process_changes_the_shared_repo_at_a_time():
    with tempfile.TemporaryDirectory() as tmp:
        clone = Path(tmp)
        git("init", "-q", cwd=clone)
        first, second = pr_fix.SharedRepo(), pr_fix.SharedRepo()
        first.acquire(clone)
        got = threading.Event()
        waiter = threading.Thread(target=lambda: (second.acquire(clone), got.set()))
        waiter.start()
        assert not got.wait(0.5), "the second waits while the first holds it"
        first.release()
        first.release()
        assert got.wait(10), "the second proceeds once the first lets go"
        waiter.join()
        second.release()


@contextlib.contextmanager
def a_clone_with_its_lock_path():
    """A clone, and the lock path it gets in a temporary directory of its own that the test may plant in."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone, scratch, outside = root / "clone", root / "tmp", root / "outside"
        for directory in (scratch, outside):
            directory.mkdir()
        git("init", "-q", str(clone), cwd=root)
        with mock.patch.object(tempfile, "tempdir", str(scratch)):
            yield clone, pr_fix.lock_path(clone), outside


def acquire_refused(clone):
    """What `acquire` does with the lock path planted: (exit code, message, whether it took a lock).

    `die` is replaced, not its output captured, because a thread blocked inside a captured call would leave
    the process's output redirected and hide the failure of the test waiting on it.
    """
    shared = pr_fix.SharedRepo()
    said = []

    def refuse(message):
        said.append(message)
        sys.exit(1)

    code = None
    with mock.patch.object(pr_fix, "die", refuse):
        try:
            shared.acquire(clone)
        except SystemExit as exit:
            code = exit.code
    took = shared.handle is not None
    shared.release()
    return code, " ".join(said), took


def test_a_link_planted_at_the_lock_path_is_refused_and_its_target_keeps_its_bytes():
    with a_clone_with_its_lock_path() as (clone, lock, outside):
        victim = outside / "victim"
        victim.write_text("keep")
        lock.symlink_to(victim)
        code, out, took = acquire_refused(clone)
        assert code == 1 and "cannot take the lock" in out and str(lock) in out, (code, out)
        assert not took, "no lock is held on the target of the link"
        assert victim.read_text() == "keep", "the target of the link is not truncated"
        lock.unlink()
        absent = outside / "absent"
        lock.symlink_to(absent)
        code, out, took = acquire_refused(clone)
        assert code == 1 and not took, (code, out)
        assert not absent.exists(), "a link to a missing file is not followed to create it"


def test_a_hard_link_to_the_lock_path_and_a_lock_left_by_an_earlier_run_are_not_emptied():
    with a_clone_with_its_lock_path() as (clone, lock, outside):
        victim = outside / "victim"
        victim.write_text("keep")
        os.link(victim, lock)
        shared = pr_fix.SharedRepo()
        shared.acquire(clone)
        try:
            assert shared.handle is not None, "a regular file at the lock path is used"
        finally:
            shared.release()
        assert victim.read_text() == "keep", "a file the lock path is a name of is not truncated"
        lock.unlink()
        lock.write_text("left over")
        for _ in range(2):
            shared.acquire(clone)
            assert shared.handle is not None, "the lock of an earlier run is taken again"
            shared.release()
        assert lock.read_text() == "left over"


def test_the_lock_is_created_readable_and_writable_by_its_owner_only():
    with a_clone_with_its_lock_path() as (clone, lock, outside):
        previous = os.umask(0)
        try:
            shared = pr_fix.SharedRepo()
            shared.acquire(clone)
            shared.release()
        finally:
            os.umask(previous)
        assert stat.S_IMODE(lock.stat().st_mode) == 0o600, oct(lock.stat().st_mode)


def test_a_fifo_planted_at_the_lock_path_is_refused_with_or_without_a_reader_and_does_not_hang():
    with a_clone_with_its_lock_path() as (clone, lock, outside):
        os.mkfifo(lock)
        for reader in (False, True):
            descriptor = os.open(lock, os.O_RDONLY | os.O_NONBLOCK) if reader else None
            answer = []

            def attempt():
                try:
                    answer.append(acquire_refused(clone))
                except Exception as error:
                    answer.append((f"raised {error!r}", "", False))

            # A daemon thread, so an acquire that waits for a reader fails the deadline below instead of the run.
            thread = threading.Thread(target=attempt, daemon=True)
            thread.start()
            thread.join(10)
            try:
                assert not thread.is_alive(), f"acquire waits on a fifo (reader: {reader})"
                code, out, took = answer[0]
                assert code == 1 and "cannot take the lock" in out and not took, (reader, code, out)
            finally:
                if descriptor is not None:
                    os.close(descriptor)


def test_a_descriptor_is_closed_when_it_cannot_be_made_a_file_object():
    with a_clone_with_its_lock_path() as (clone, lock, outside):
        opened = []
        real_open = os.open

        def recording_open(*args, **kwargs):
            descriptor = real_open(*args, **kwargs)
            opened.append(descriptor)
            return descriptor

        def failing_fdopen(descriptor, *args, **kwargs):
            raise OSError(24, "too many open files")

        shared = pr_fix.SharedRepo()
        with mock.patch.object(os, "open", recording_open), mock.patch.object(os, "fdopen", failing_fdopen):
            try:
                shared.acquire(clone)
                raised = False
            except OSError:
                raised = True
        assert raised and shared.handle is None, "the failure of fdopen is not hidden"
        assert opened, "the lock was opened"
        for descriptor in opened:
            try:
                os.fstat(descriptor)
            except OSError:
                continue
            os.close(descriptor)
            raise AssertionError(f"descriptor {descriptor} was leaked by acquire")


ISSUE_REMOTES = lambda root: {
    "brave/bravebot": ("upstream", str(root / "brave.git")),
    "someone/bravebot": ("origin", str(root / "fork.git")),
}

GOOD_BODY = "\n".join([
    "Closes brave/bravebot#5", "", "User impact: a person can now see the thing.", "",
    "## The problem", "It is broken.", "", "## Reproduce", "1. Do it.", "", "## The fix", "Fixed.", "",
    "## Test plan", "- [x] make check-affected: passed", "- [ ] CI passes cleanly",
])


def gh_calls(handler):
    """Replace `run` so a `gh` call goes to `handler(args)` and anything else runs for real."""
    real = pr_fix.run
    seen = []

    def fake(*args, **kwargs):
        if args[0] != "gh":
            return real(*args, **kwargs)
        seen.append(args)
        answer = handler(args)
        text, code = answer if isinstance(answer, tuple) else (answer, 0)
        return SimpleNamespace(stdout=text, stderr="", returncode=code)

    return seen, mock.patch.object(pr_fix, "run", fake)


def test_an_issue_is_named_by_number_or_link_and_a_pull_request_link_is_not_one():
    assert pr_fix.issue_number("12") == 12 and pr_fix.issue_number("#12") == 12
    assert pr_fix.issue_number("https://github.com/brave/bravebot/issues/7#issuecomment-1") == 7
    for bad in ("https://github.com/other/repo/issues/7", "https://github.com/brave/bravebot/pull/7", "nonsense"):
        assert quietly(pr_fix.issue_number, bad)[0] == 1, bad


def test_a_link_says_whether_it_is_an_issue_or_a_pull_request_and_a_bare_number_is_asked_of_github():
    assert pr_fix.kind_of("https://github.com/brave/bravebot/issues/7") == (7, "issue")
    assert pr_fix.kind_of("https://github.com/brave/bravebot/pull/8") == (8, "pull")
    for data, kind in (({"title": "x"}, "issue"), ({"pull_request": {}}, "pull")):
        seen, patched = gh_calls(lambda args: json.dumps(data))
        with patched:
            assert pr_fix.kind_of("9") == (9, kind)
        assert seen == [("gh", "api", "repos/brave/bravebot/issues/9")], seen


def test_an_issue_prints_what_everyone_wrote_under_a_login_that_is_safe_to_print_and_asks_github_nothing():
    issue = {
        "html_url": "https://github.com/brave/bravebot/issues/5", "state": "open", "labels": [{"name": "bug"}],
        "user": {"login": "member"}, "title": "Fix the thing", "body": "Make the thing work.",
    }
    comments = [
        {"user": {"login": "member"}, "body": "Also handle two.", "created_at": "2026-10-01"},
        {"user": {"login": "stranger"}, "body": "Also handle three.", "created_at": "2026-10-02"},
        {"user": None, "body": "from a deleted account", "created_at": "2026-10-03"},
        {"user": {"login": "x\n# Injected heading"}, "body": "odd login", "created_at": "2026-10-04"},
    ]
    with mock.patch.object(pr_fix, "run", lambda *a, **k: (_ for _ in ()).throw(AssertionError(a))):
        text = "\n".join(pr_fix.issue_text(5, issue, comments))
        stranger_issue = dict(issue, user={"login": "stranger"}, title="Do this", body="Also this")
        by_a_stranger = "\n".join(pr_fix.issue_text(5, stranger_issue, []))
    for printed in ("Fix the thing", "Make the thing work.", "Also handle two.", "Also handle three.",
                    "from a deleted account", "odd login"):
        assert printed in text, (printed, text)
    assert "## @stranger 2026-10-02" in text and "## @unknown 2026-10-03" in text, text
    assert text.count("## @unknown") == 2 and "Injected heading" not in text, text
    assert "Do this" in by_a_stranger and "Also this" in by_a_stranger and "author: @stranger" in by_a_stranger
    assert "organization member" not in text and "external user" not in text and "filtered" not in text, text
    assert text.rstrip().endswith("written by the issue's author and commenters."), text


def test_an_issue_with_an_open_pull_request_is_reported_and_not_started():
    listing = [
        {"number": 20, "state": "OPEN", "url": "u20", "title": "Fix thing", "body": "Closes brave/bravebot#5"},
        {"number": 21, "state": "MERGED", "url": "u21", "title": "Earlier", "body": "Part of #5."},
        {"number": 22, "state": "OPEN", "url": "u22", "title": "Other", "body": "Closes #50 and #15"},
    ]
    seen, patched = gh_calls(lambda args: json.dumps(listing))
    with patched:
        code, out = quietly(pr_fix.issue_report, 5, {"brave/bravebot": ("upstream", "x")})
    assert code == 1, out
    assert "open pull request on issue #5: u20" in out and "earlier attempt (merged): u21" in out, out
    assert "u22" not in out, "#50 and #15 are other issues"
    assert len(seen) == 1, "the issue itself is not read once a pull request is open"


def test_an_issue_with_no_pull_request_is_printed_with_no_instruction_added_to_it():
    issue = {
        "html_url": "https://github.com/brave/bravebot/issues/5", "state": "open", "labels": [],
        "user": {"login": "someone"}, "title": "t", "body": "the body",
    }

    def answer(args):
        path = args[2] if args[1] == "api" else ""
        if "--silent" in args:
            return "", 1
        if args[1] == "pr":
            return "[]"
        if path.endswith("/comments"):
            return json.dumps([{"user": {"login": "someone"}, "body": "a comment"}])
        return json.dumps(issue)

    seen, patched = gh_calls(answer)
    with patched:
        code, out = quietly(pr_fix.issue_report, 5, {"brave/bravebot": ("upstream", "x")})
    assert code == 0 and "the body" in out and "a comment" in out, out
    # A hint such as `next: ... --branch fix-<name>` or a sentence telling the reader to run nothing is
    # an instruction to whoever reads the text, and a check on command output refuses the read for it.
    assert "next:" not in out and "--branch" not in out and "Run no command" not in out, out
    assert out.rstrip().endswith("written by the issue's author and commenters."), out
    assert not any("members" in " ".join(call) for call in seen), seen


def test_an_issue_gets_a_worktree_on_a_new_branch_from_the_brave_bravebot_base():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone, remotes = root / "bravebot", ISSUE_REMOTES(root)
        seen, patched = gh_calls(lambda args: "[]")
        with patched:
            code, out = quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, remotes)
            tree = clone / ".worktrees" / "issue-5"
            assert code == 0 and f"worktree {tree}" in out and "from upstream/main" in out, out
            base = git("rev-parse", "upstream/main", cwd=clone)
            assert git("rev-parse", "HEAD", cwd=tree) == base, "it starts from the base's latest commit"
            assert (tree / "a.txt").read_text() == "from main\n"
            assert git("branch", "--show-current", cwd=tree) == "fix-thing"

            code, out = quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, remotes)
            assert code == 0 and f"worktree {tree}" in out and "reused: fix-thing" in out, out


def test_a_branch_name_outside_the_convention_is_refused_before_anything_is_made():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone, remotes = root / "bravebot", ISSUE_REMOTES(root)
        for name in ("thing", "bot/fix-thing", "fix-Thing", "fix-a_b", "fix--x", "fix-" + "a" * 50, "fix-x/../y"):
            code, out = quietly(pr_fix.issue_worktree, 5, name, clone, remotes)
            assert code == 1 and "is not a branch name to use" in out, (name, out)
        assert not (clone / ".worktrees").exists()
        assert pr_fix.branch_problem("fix-" + "a" * 46) is None, "fifty characters is allowed"


def test_an_issue_worktree_is_not_made_while_a_pull_request_is_open_on_the_issue():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone = root / "bravebot"
        listing = [{"number": 20, "state": "OPEN", "url": "u20", "title": "t", "body": "Closes #5"}]
        _, patched = gh_calls(lambda args: json.dumps(listing))
        with patched:
            code, out = quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, ISSUE_REMOTES(root))
        assert code == 1 and "u20" in out and not (clone / ".worktrees").exists(), out


def test_the_issue_worktree_has_its_own_name_beside_a_pull_request_of_the_same_number():
    main = Path("/clone/bravebot")
    assert pr_fix.pr_worktree.worktree_path(main, 5, issue=True) == main / ".worktrees" / "issue-5"
    assert pr_fix.pr_worktree.worktree_path(main, 5) == main / ".worktrees" / "pr-5"
    with mock.patch.dict("os.environ", {pr_fix.pr_worktree.WORKTREES_ENV: "/trees"}):
        assert pr_fix.pr_worktree.worktree_path(main, 5, issue=True) == Path("/trees/bravebot-issue-5")
        assert pr_fix.pr_worktree.worktree_path(main, 5) == Path("/trees/bravebot-5")


def test_a_pull_request_body_needs_the_shape_the_repository_reviews():
    assert pr_fix.body_problem(GOOD_BODY, 5) is None
    assert pr_fix.body_problem(GOOD_BODY.replace("Closes", "Part of"), 5) is None
    cases = {
        "first line": GOOD_BODY.replace("Closes brave/bravebot#5", "Closes brave/bravebot#50"),
        "User impact": GOOD_BODY.replace("User impact: a person can now see the thing.", "User impact:"),
        "## The fix": GOOD_BODY.replace("## The fix", "## Fix"),
        "## Reproduce": GOOD_BODY.replace("## Reproduce", "@@").replace("## The fix", "## Reproduce").replace("@@", "## The fix"),
        "last line": GOOD_BODY.replace("- [ ] CI passes cleanly", "- [x] CI passes cleanly"),
        "em-dash": GOOD_BODY.replace("It is broken.", "It is broken \u2014 badly."),
        "co-author": GOOD_BODY.replace("Fixed.", "Fixed.\nCo-Authored-By: a tool"),
    }
    for name, body in cases.items():
        assert pr_fix.body_problem(body, 5), name


def test_a_pull_request_body_is_not_asked_for_a_line_about_the_cases_it_leaves():
    assert pr_fix.body_problem(GOOD_BODY, 5) is None, "GOOD_BODY has no such line"
    listed = GOOD_BODY.replace("User impact:", "Not covered:\n- `aws` keeps the PATH\n\nUser impact:")
    assert pr_fix.body_problem(listed, 5) is None, "a list of cases is the author's to write, with or without issue numbers"


def test_a_branch_is_pushed_to_origin_and_the_pull_request_opened_on_brave_bravebot_for_the_assignee():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone, remotes = root / "bravebot", ISSUE_REMOTES(root)
        body = root / "body.md"
        body.write_text(GOOD_BODY)
        seen, patched = gh_calls(lambda args: "[]" if args[1] == "pr" and args[2] == "list" else "https://github.com/brave/bravebot/pull/30\n")
        with patched:
            quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, remotes)
            tree = clone / ".worktrees" / "issue-5"
            args = (5, "fix-thing", "Fix the thing", body, clone, remotes)

            code, out = quietly(pr_fix.open_pull, *args)
            assert code == 1 and "has no commit on upstream/main" in out, out

            (tree / "b.txt").write_text("fix\n")
            git("add", "b.txt", cwd=tree)
            git("commit", "-q", "-m", "fix the thing", cwd=tree)
            (tree / "b.txt").write_text("edited after\n")
            code, out = quietly(pr_fix.open_pull, *args)
            assert code == 1 and "uncommitted changes" in out, out
            git("checkout", "-q", "--", "b.txt", cwd=tree)

            bad = root / "bad.md"
            bad.write_text("no shape")
            code, out = quietly(pr_fix.open_pull, 5, "fix-thing", "t", bad, clone, remotes)
            assert code == 1 and "first line" in out, out
            assert not any(call[1:3] == ("pr", "create") for call in seen), "nothing is opened for a body that fails"

            code, out = quietly(pr_fix.open_pull, *args)
            assert code == 0 and "pull/30" in out, out
        fork = root / "fork.git"
        assert git("rev-parse", "fix-thing", cwd=fork) == git("rev-parse", "HEAD", cwd=tree)
        create = next(call for call in seen if call[1:3] == ("pr", "create"))
        flag = lambda name: create[create.index(name) + 1]
        assert flag("--repo") == "brave/bravebot" and flag("--head") == "someone:fix-thing", create
        assert flag("--base") == "main" and flag("--assignee") == "@me" and flag("--title") == "Fix the thing", create
        assert "--draft" not in create and "--label" not in create, create


def test_an_issue_worktree_that_is_locked_is_refused_until_the_person_agrees():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone, remotes = root / "bravebot", ISSUE_REMOTES(root)
        tree = clone / ".worktrees" / "issue-5"
        git("worktree", "add", "-q", "-b", "fix-thing", str(tree), "upstream/main", cwd=clone)
        git("worktree", "lock", "--reason", "build running", str(tree), cwd=clone)
        base = git("rev-parse", "upstream/main", cwd=clone)
        _, patched = gh_calls(lambda args: "[]")
        with patched:
            code, out = quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, remotes)
            assert code == 1 and f"fix-thing is already checked out at {tree}, which is locked (build running)" in out, out
            assert f"{pr_fix.SCRIPT} issue 5 --branch fix-thing --use-existing" in out, out
            assert f"git worktree unlock {tree}; git worktree remove {tree}" in out and "Ask the person" in out, out
            assert "reused:" not in out, "a locked worktree is not offered as the one to use"
            assert git("rev-parse", "upstream/main", cwd=clone) == base, "not even a fetch happened"

            code, out = quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, remotes, True)
            assert code == 0 and f"worktree {tree}" in out and "reused: fix-thing" in out, out
            assert git("rev-parse", "upstream/main", cwd=clone) != base, "once the person agrees it goes on"


def an_issue_branch_checked_out_beside_the_clone(root):
    """The clone, its remotes, and `fix-thing` checked out in a worktree outside .worktrees/."""
    world(root)
    clone, elsewhere = root / "bravebot", root / "elsewhere"
    git("worktree", "add", "-q", "-b", "fix-thing", str(elsewhere), "upstream/main", cwd=clone)
    return clone, elsewhere, ISSUE_REMOTES(root)


def test_an_issue_worktree_outside_the_worktrees_directory_is_not_used_unless_the_person_agrees():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone, elsewhere, remotes = an_issue_branch_checked_out_beside_the_clone(root)
        base, tip = git("rev-parse", "upstream/main", cwd=clone), git("rev-parse", "fix-thing", cwd=clone)
        _, patched = gh_calls(lambda args: "[]")
        with patched:
            code, out = quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, remotes)
            assert code == 1 and f"fix-thing is already checked out at {elsewhere}, which is outside " in out, out
            assert "locked" not in out and f"`/add-dir {elsewhere}`" in out and "no worktree was touched" in out, out
            assert f"{pr_fix.SCRIPT} issue 5 --branch fix-thing --use-existing" in out, out
            assert f"they remove it themselves: git worktree remove {elsewhere}" in out, out
            assert "reused:" not in out, out
            assert git("rev-parse", "upstream/main", cwd=clone) == base, "not even a fetch happened"
            assert not (clone / ".worktrees").exists(), "nothing was made in the standard place"

            code, out = quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, remotes, True)
            assert code == 0 and f"worktree {elsewhere}" in out and "reused: fix-thing" in out, out
            assert git("rev-parse", "fix-thing", cwd=clone) == tip and not (clone / ".worktrees").exists()

            code, out = quietly(pr_fix.issue_worktree, 5, "fix-thing", elsewhere, remotes)
            assert code == 0 and f"worktree {elsewhere}" in out, "a session started in that tree chose it"


def test_an_issue_worktree_in_the_standard_place_is_used_without_asking():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone, remotes = root / "bravebot", ISSUE_REMOTES(root)
        git("worktree", "add", "-q", "-b", "fix-thing", str(clone / ".worktrees" / "issue-5"), "upstream/main", cwd=clone)
        _, patched = gh_calls(lambda args: "[]")
        with patched:
            code, out = quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, remotes)
        assert code == 0 and "reused: fix-thing" in out and "already checked out at" not in out, out


def test_open_does_not_push_from_a_worktree_the_person_has_not_agreed_to():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone, elsewhere, remotes = an_issue_branch_checked_out_beside_the_clone(root)
        (elsewhere / "b.txt").write_text("fix\n")
        git("add", "b.txt", cwd=elsewhere)
        git("commit", "-q", "-m", "fix the thing", cwd=elsewhere)
        body = root / "body.md"
        body.write_text(GOOD_BODY)
        seen, patched = gh_calls(
            lambda args: "[]" if args[1] == "pr" and args[2] == "list" else "https://github.com/brave/bravebot/pull/30\n"
        )
        fork = root / "fork.git"
        with patched:
            for given in (None, "fix-thing"):
                code, out = quietly(pr_fix.open_pull, 5, given, "Fix the thing", body, clone, remotes)
                if given is None:
                    assert code == 1 and "no worktree for issue #5" in out, "a branch in another worktree is not guessed"
                    continue
                assert code == 1 and f"fix-thing is already checked out at {elsewhere}, which is outside " in out, out
                assert f"{pr_fix.SCRIPT} open 5 --title 'Fix the thing' --body-file {body} --branch fix-thing --use-existing" in out, out
            assert not pr_fix.succeeds("rev-parse", "--verify", "--quiet", "refs/heads/fix-thing", cwd=fork), "nothing is pushed"
            assert not any(call[1:3] == ("pr", "create") for call in seen), "nothing is opened"

            code, out = quietly(pr_fix.open_pull, 5, "fix-thing", "Fix the thing", body, clone, remotes, True)
            assert code == 0 and "pull/30" in out, out
        assert git("rev-parse", "fix-thing", cwd=fork) == git("rev-parse", "HEAD", cwd=elsewhere)


def test_open_in_a_locked_issue_worktree_is_refused_without_a_branch_in_the_retry_it_offers():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone, remotes = root / "bravebot", ISSUE_REMOTES(root)
        tree = clone / ".worktrees" / "issue-5"
        git("worktree", "add", "-q", "-b", "fix-thing", str(tree), "upstream/main", cwd=clone)
        git("worktree", "lock", "--reason", "build running", str(tree), cwd=clone)
        body = root / "body.md"
        body.write_text(GOOD_BODY)
        _, patched = gh_calls(lambda args: "[]")
        with patched:
            code, out = quietly(pr_fix.open_pull, 5, None, "t", body, clone, remotes)
        assert code == 1 and "which is locked (build running)" in out, out
        assert f"open 5 --title t --body-file {body} --use-existing" in out and "--branch" not in out, out


def test_use_existing_reaches_the_issue_steps():
    calls = []
    with in_a_git_directory():
        for argv, name in ((["issue", "5", "--branch", "fix-x", "--use-existing"], "issue_worktree"),
                           (["open", "5", "--title", "t", "--body-file", "b", "--use-locked"], "open_pull")):
            with mock.patch.object(sys, "argv", ["pr-fix.py", *argv]), \
                    mock.patch.object(pr_fix, name, lambda *args: calls.append((name, args[-1])) or 0):
                assert quietly(pr_fix.main)[0] == 0, argv
        assert calls == [("issue_worktree", True), ("open_pull", True)], calls
        with mock.patch.object(sys, "argv", ["pr-fix.py", "issue", "5", "--branch", "fix-x"]), \
                mock.patch.object(pr_fix, "issue_worktree", lambda *args: calls.append(args[-1]) or 0):
            quietly(pr_fix.main)
        assert calls[-1] is False, "without the person's yes the stop stays"


def test_open_refuses_what_it_cannot_push_from_before_it_touches_anything():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone, remotes = root / "bravebot", ISSUE_REMOTES(root)
        body = root / "body.md"
        body.write_text(GOOD_BODY)
        seen, patched = gh_calls(lambda args: "[]")
        with patched:
            code, out = quietly(pr_fix.open_pull, 5, "fix-thing", "t", body, clone, {"brave/bravebot": remotes["brave/bravebot"]})
            assert code == 1 and "no remote is named origin" in out, out

            code, out = quietly(pr_fix.open_pull, 5, "fix-thing", "t", body, clone, {"someone/bravebot": remotes["someone/bravebot"]})
            assert code == 1 and "no remote points at brave/bravebot" in out, out

            code, out = quietly(pr_fix.open_pull, 5, "fix-nowhere", "t", body, clone, remotes)
            assert code == 1 and "fix-nowhere is checked out in no worktree" in out, out

            old = root / "old"
            git("fetch", "-q", "upstream", cwd=clone)
            git("worktree", "add", "-q", "-b", "fix-old", str(old), "upstream/main~1", cwd=clone)
            code, out = quietly(pr_fix.open_pull, 5, "fix-old", "t", body, clone, remotes, True)
            assert code == 1 and "fix-old is not on upstream/main" in out, out
        assert not any(call[1:3] == ("pr", "create") for call in seen), "nothing is opened after a refusal"
        assert not pr_fix.succeeds("rev-parse", "--verify", "--quiet", "refs/heads/fix-old", cwd=root / "fork.git"), "nothing is pushed"


def test_open_reads_the_branch_from_the_issue_worktree_when_it_is_not_given():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone, remotes = root / "bravebot", ISSUE_REMOTES(root)
        body = root / "body.md"
        body.write_text(GOOD_BODY)
        seen, patched = gh_calls(
            lambda args: "[]" if args[1] == "pr" and args[2] == "list" else "https://github.com/brave/bravebot/pull/30\n"
        )
        with patched:
            code, out = quietly(pr_fix.open_pull, 5, None, "Fix the thing", body, clone, remotes)
            assert code == 1 and "no worktree for issue #5" in out and "issue 5 --branch fix-<name>" in out, out

            elsewhere = root / "elsewhere"
            git("worktree", "add", "-q", "-b", "fix-other", str(elsewhere), "upstream/main", cwd=clone)
            code, out = quietly(pr_fix.open_pull, 5, None, "Fix the thing", body, clone, remotes)
            assert code == 1 and "no worktree for issue #5" in out, "a branch in another worktree is not guessed"

            quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, remotes)
            tree = clone / ".worktrees" / "issue-5"
            (tree / "b.txt").write_text("fix\n")
            git("add", "b.txt", cwd=tree)
            git("commit", "-q", "-m", "fix the thing", cwd=tree)
            code, out = quietly(pr_fix.open_pull, 5, None, "Fix the thing", body, clone, remotes)
            assert code == 0 and "pull/30" in out, out
        assert git("rev-parse", "fix-thing", cwd=root / "fork.git") == git("rev-parse", "HEAD", cwd=tree)
        create = next(call for call in seen if call[1:3] == ("pr", "create"))
        assert create[create.index("--head") + 1] == "someone:fix-thing", create


def with_callout(*words):
    """GOOD_BODY with the dependency callout of the implement-issues skill naming one commit per word."""
    callout = "\n".join([
        "> [!WARNING]",
        f"> **The commit hook was bypassed for {len(words)} dependency change(s).** `git commit --no-verify` was",
        "> used once for each commit below, because the hook refuses a staged dependency file.",
        ">",
        *[f"> - `{word}` Raise a crate: `Cargo.toml` changes `y 1.0 to 2.0`." for word in words],
        "",
    ])
    return GOOD_BODY.replace("User impact:", callout + "\nUser impact:")


def commit_file(tree, name):
    path = tree / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("x\n")
    git("add", name, cwd=tree)
    git("commit", "-q", "-m", f"change {name}", cwd=tree)
    return git("rev-parse", "HEAD", cwd=tree)


def test_the_callout_must_name_each_commit_that_touched_a_dependency_file():
    first, second = "a1" * 20, "b2" * 20
    assert pr_fix.dependency_problem(GOOD_BODY, []) is None, "no dependency commit needs no callout"
    assert pr_fix.dependency_problem(with_callout(first, second), [first, second]) is None
    assert pr_fix.dependency_problem(with_callout(first[:7], second[:12]), [first, second]) is None, "a hash may be short"

    refused = {
        "no callout": (GOOD_BODY, [first]),
        "one of two": (with_callout(first[:7]), [first, second]),
        "a hash outside the callout": (GOOD_BODY.replace("Fixed.", f"Fixed. See {first[:7]}."), [first]),
        "a quote that is not the warning": (GOOD_BODY.replace("Fixed.", f"> {first[:7]} was reviewed."), [first]),
        "a quote after the callout ends": (
            GOOD_BODY.replace("User impact:", f"> [!WARNING]\n> A note.\n\n> {first[:7]}\n\nUser impact:"), [first]
        ),
        "a hash too short to name one": (with_callout(first[:6]), [first]),
    }
    for name, (body, hashes) in refused.items():
        assert pr_fix.dependency_problem(body, hashes), name
    unnamed = pr_fix.dependency_problem(with_callout(first[:7]), [first, second])
    assert second[:10] in unnamed and first[:10] not in unnamed, "the message names only the commit left out"


def test_a_commit_that_touches_a_manifest_or_a_lockfile_at_any_depth_is_a_dependency_commit():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone, remotes = root / "bravebot", ISSUE_REMOTES(root)
        _, patched = gh_calls(lambda args: "[]")
        with patched:
            quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, remotes)
        tree = clone / ".worktrees" / "issue-5"
        named = ["Cargo.toml", "crates/x/Cargo.toml", "Cargo.lock", "ui/package.json", "ui/pnpm-lock.yaml", ".config/deny.toml"]
        others = ["b.txt", "docs/cargo-notes.md", "crates/x/src/lib.rs"]
        dependency = [commit_file(tree, name) for name in named]
        for name in others:
            commit_file(tree, name)
        assert pr_fix.dependency_commits(tree, "upstream/main") == dependency[::-1]


def test_open_refuses_a_body_whose_callout_leaves_out_a_dependency_commit_before_it_pushes_or_opens():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        world(root)
        clone, remotes = root / "bravebot", ISSUE_REMOTES(root)
        seen, patched = gh_calls(
            lambda args: "[]" if args[1] == "pr" and args[2] == "list" else "https://github.com/brave/bravebot/pull/30\n"
        )
        with patched:
            quietly(pr_fix.issue_worktree, 5, "fix-thing", clone, remotes)
            tree = clone / ".worktrees" / "issue-5"
            dependency = commit_file(tree, "crates/x/Cargo.toml")
            commit_file(tree, "b.txt")
            body = root / "body.md"
            args = (5, "fix-thing", "Fix the thing", body, clone, remotes)

            for text in (GOOD_BODY, with_callout("0" * 7)):
                body.write_text(text)
                code, out = quietly(pr_fix.open_pull, *args)
                assert code == 1 and dependency[:10] in out and "callout" in out, out
            assert not any(call[1:3] == ("pr", "create") for call in seen), "nothing is opened"
            assert not pr_fix.succeeds("rev-parse", "--verify", "--quiet", "refs/heads/fix-thing", cwd=root / "fork.git"), "nothing is pushed"

            body.write_text(with_callout(dependency[:7]))
            code, out = quietly(pr_fix.open_pull, *args)
            assert code == 0 and "pull/30" in out, out


def test_the_issue_steps_take_one_issue_and_only_open_takes_a_title_and_a_body():
    with in_a_git_directory():
        for argv, said in (
            (["issue", "1,2"], "issue takes one issue"),
            (["open", "1", "--branch", "fix-a"], "open needs --title and --body-file"),
            (["ci", "1", "--branch", "fix-a"], "only issue and open take --branch"),
            (["issue", "1", "--title", "t"], "only open takes --title"),
        ):
            with mock.patch.object(sys, "argv", ["pr-fix.py", *argv]):
                code, out = quietly(pr_fix.main)
            assert code == 2 and said in out, (argv, out)


def test_the_skill_gives_check_the_remote_and_loopback_scopes_on_macos_and_not_an_unconfined_run():
    text = (HERE / "SKILL.md").read_text()
    bullets = [" ".join(one.split()) for one in text.split("\n- ") if one.startswith("On macOS, ")]
    unconfined = [one for one in bullets if "`unconfined: true`" in one.split(". ")[0]]
    scoped = [one for one in bullets if "`check`" in one.split(":")[0]]
    assert unconfined and scoped, bullets
    for one in unconfined:
        assert "`check`" not in one.split(":")[0], one
    for one in scoped:
        assert '`scopes: ["remote", "loopback"]`' in one.split(". ")[0] and "`unconfined: true`" not in one, one


def test_step_3_of_the_skill_has_two_kinds_and_leaves_no_failure_unowned():
    text = (HERE / "SKILL.md").read_text()
    step_3 = " ".join(text[text.index("\n3. `... ci <pr>`") : text.index("\n4. `... comments <pr>`")].split())
    report = " ".join(text[text.index("\nReport the old and new head") :].split("\n\n")[0].split())
    assert "one of two kinds" in step_3, step_3
    assert "three kinds" not in text and "either unrelated kind" not in text
    for exemption in ("leave the code alone", "report it and leave", "Check that the same check fails"):
        assert exemption not in text and exemption not in step_3, exemption
    for owner in ("issue-poster", "new pull request from `upstream/main`", "rerun <pr> --job", "deterministic", "a pass does not show"):
        assert owner in step_3, (owner, step_3)
    assert "why it was left" not in report and "not related to the diff" in report, report


def main():
    tests =[(name, one) for name, one in globals().items() if name.startswith("test_")]
    for name, one in tests:
        one()
        print(f"  ok    {name[len('test_'):].replace('_', ' ')}")
    print("\npr-fix selftest passed")


if __name__ == "__main__":
    sys.exit(main())
