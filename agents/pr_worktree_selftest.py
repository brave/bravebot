#!/usr/bin/env python3
"""Selftest for pr_worktree.py, which rebase.py and pr-fix.py share, against real repositories where git decides."""

import contextlib
import importlib.util
import io
import json
import os
import re
import shlex
import shutil
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("pr_worktree", HERE / "pr_worktree.py")
pr_worktree = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pr_worktree)

# Nothing of the caller's git config applies: no signing key, no hooks, no default branch.
# A session's scratch directory, which bravebot names to every program it runs, is not where the
# tests that patch the temp directory look for the check log.
os.environ.pop("BRAVEBOT_SCRATCH_DIR", None)
os.environ.update(
    GIT_CONFIG_GLOBAL=os.devnull,
    GIT_CONFIG_NOSYSTEM="1",
    GIT_AUTHOR_NAME="selftest",
    GIT_AUTHOR_EMAIL="selftest@example.invalid",
    GIT_COMMITTER_NAME="selftest",
    GIT_COMMITTER_EMAIL="selftest@example.invalid",
)
os.environ.pop(pr_worktree.WORKTREES_ENV, None)

FORK_CLONE = """\
origin\tgit@github.com:someone/bravebot.git (fetch)
origin\tgit@github.com:someone/bravebot.git (push)
upstream\tgit@github.com:brave/bravebot.git (fetch)
upstream\tgit@github.com:brave/bravebot.git (push)
"""
DIRECT_CLONE = """\
origin\thttps://github.com/Brave/BraveBot (fetch)
origin\thttps://github.com/Brave/BraveBot (push)
lookalike\thttps://notgithub.com/brave/bravebot.git (fetch)
"""


def git(*args, cwd):
    return subprocess.run(
        ["git", *args], cwd=cwd, check=True, capture_output=True, text=True
    ).stdout.strip()


def quietly(step, *args):
    out = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
        try:
            code = step(*args)
        except SystemExit as exit:
            code = exit.code
    return code, out.getvalue()


CHECK_DEADLINE_SECONDS = 60


@contextlib.contextmanager
def check_deadline():
    """Give each command `run_commands` launches in this block a deadline, which production runs do not have.

    `subprocess.run` kills and reaps the child when its timeout passes. The test then fails naming
    the command that stalled, and not by waiting for it.
    """
    original = subprocess.run

    def bounded(command, *args, **kwargs):
        kwargs.setdefault("timeout", CHECK_DEADLINE_SECONDS)
        try:
            return original(command, *args, **kwargs)
        except subprocess.TimeoutExpired:
            raise AssertionError(
                f"`{' '.join(command)}` did not exit within {CHECK_DEADLINE_SECONDS} seconds"
            ) from None

    with mock.patch.object(subprocess, "run", bounded):
        yield


def run_checks(tree, commands, log_name):
    """`quietly(pr_worktree.run_commands, ...)` with a deadline on each command."""
    with check_deadline():
        return quietly(pr_worktree.run_commands, tree, commands, log_name)


def sign_head(cwd):
    """Replace HEAD with the same commit carrying a signature header; verifying one needs a key, telling one is there does not."""
    raw = subprocess.run(
        ["git", "cat-file", "commit", "HEAD"], cwd=cwd, check=True, capture_output=True, text=True
    ).stdout
    headers, message = raw.split("\n\n", 1)
    signature = "gpgsig -----BEGIN SSH SIGNATURE-----\n selftest\n -----END SSH SIGNATURE-----"
    forged = f"{headers}\n{signature}\n\n{message}"
    sha = subprocess.run(
        ["git", "hash-object", "-t", "commit", "-w", "--stdin"],
        cwd=cwd, check=True, capture_output=True, text=True, input=forged,
    ).stdout.strip()
    git("reset", "-q", "--hard", sha, cwd=cwd)


def test_the_base_is_whichever_remote_names_brave_bravebot():
    fork = pr_worktree.github_remotes(FORK_CLONE)
    assert fork["brave/bravebot"][0] == "upstream", fork
    assert fork["someone/bravebot"][0] == "origin", fork
    direct = pr_worktree.github_remotes(DIRECT_CLONE)
    assert direct["brave/bravebot"][0] == "origin", direct
    assert len(direct) == 1, "a host that only ends in github.com is not GitHub"


def test_an_ssh_alias_for_github_names_the_repo_it_points_at():
    listing = (
        "upstream\tgit@github-work:brave/bravebot.git (fetch)\n"
        "origin\tgit@github-other:someone/bravebot.git (fetch)\n"
        "evil\tgit@github-evil.example.com:evil/bravebot.git (fetch)\n"
        "mirror\tgit@gitlab.com:mirror/bravebot.git (fetch)\n"
    )
    found = pr_worktree.github_remotes(listing)
    assert found["brave/bravebot"][0] == "upstream", found
    assert found["someone/bravebot"][0] == "origin", found
    assert set(found) == {"brave/bravebot", "someone/bravebot"}, "only github.com and its aliases count"


def test_a_new_fork_remote_does_not_inherit_the_base_remotes_ssh_alias():
    url = pr_worktree.fork_url("someone/bravebot", "git@github-work:brave/bravebot.git")
    assert url == "git@github.com:someone/bravebot.git", url


def test_a_worktree_goes_in_an_ignored_directory_of_the_clone_unless_a_directory_is_named():
    main = Path("/work/bravebot")
    assert pr_worktree.worktree_path(main, 9) == main / ".worktrees" / "pr-9"
    with mock.patch.dict(os.environ, {pr_worktree.WORKTREES_ENV: "/elsewhere"}):
        assert pr_worktree.worktree_path(main, 9) == Path("/elsewhere/bravebot-9")
    with mock.patch.dict(os.environ, {pr_worktree.WORKTREES_ENV: "../trees"}):
        assert pr_worktree.worktree_path(main, 9) == main / ".." / "trees" / "bravebot-9"
    gitignore = (HERE.parent / ".gitignore").read_text()
    assert "/.worktrees/" in gitignore.splitlines(), "git must ignore the default directory"


def test_an_issue_is_named_by_number_or_by_its_url_and_has_a_worktree_of_its_own():
    for arg in ("806", "#806", "https://github.com/brave/bravebot/issues/806#issuecomment-5"):
        assert pr_worktree.issue_number(arg) == 806, arg
    for arg in ("https://github.com/other/bravebot/issues/806", "https://github.com/brave/bravebot/pull/806", "main"):
        code, _ = quietly(pr_worktree.issue_number, arg)
        assert code == 1, arg
    main = Path("/work/bravebot")
    assert pr_worktree.worktree_path(main, 9, issue=True) == main / ".worktrees" / "issue-9"
    with mock.patch.dict(os.environ, {pr_worktree.WORKTREES_ENV: "/elsewhere"}):
        assert pr_worktree.worktree_path(main, 9, issue=True) == Path("/elsewhere/bravebot-issue-9")
        assert pr_worktree.worktree_path(main, 9) == Path("/elsewhere/bravebot-9")


def test_the_standard_worktree_of_a_pull_request_is_the_one_it_names_else_the_one_for_its_number():
    main = Path("/work/bravebot")
    named = SimpleNamespace(main=main, number=9, standard=Path("/chosen"))
    assert pr_worktree.standard_path(named) == Path("/chosen")
    assert pr_worktree.standard_path(SimpleNamespace(main=main, number=9)) == main / ".worktrees" / "pr-9"


def test_a_pull_request_is_named_by_number_or_by_its_url():
    for arg in ("806", "#806", "https://github.com/brave/bravebot/pull/806/files"):
        assert pr_worktree.pr_number(arg) == 806, arg
    for arg in ("https://github.com/other/bravebot/pull/806", "main"):
        code, _ = quietly(pr_worktree.pr_number, arg)
        assert code == 1, arg


def test_a_fork_is_reached_the_way_the_base_is():
    assert pr_worktree.fork_url("a/b", "https://github.com/brave/bravebot") == "https://github.com/a/b.git"
    assert pr_worktree.fork_url("a/b", "git@github.com:brave/bravebot.git") == "git@github.com:a/b.git"


def test_a_head_named_like_the_base_does_not_take_the_clones_own_branch():
    assert pr_worktree.local_branch("main", "main", 7) == "pr-7"
    assert pr_worktree.local_branch("fix", "main", 7) == "fix"


def test_only_a_whole_marker_line_starts_or_ends_a_conflict():
    text = "a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> 1234 (x)\nTitle\n=======\n<<<<<<<<\n"
    assert pr_worktree.marker_ranges(text) == [(2, 6)], pr_worktree.marker_ranges(text)


def test_the_resolved_files_choose_the_checks_and_a_file_no_rule_names_chooses_none():
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp)
        for crate in ("agent", "tui"):
            (tree / "crates" / crate).mkdir(parents=True)
            (tree / "crates" / crate / "Cargo.toml").write_text(f'[package]\nname = "bravebot-{crate}"\n')
        plan = lambda *files: pr_worktree.plan(tree, list(files))

        assert plan("ui/src/app.ts", "docs/website/docs/index.md", "README.md", "docs/development/checks.md") == []
        assert plan("docs/specs/labels.md") == [["make", "-k", "check-spec"]]
        assert plan("crates/i18n/locales/fr.ftl") == [["make", "-k", "check-locales"]]
        assert plan("Cargo.lock") == [pr_worktree.LOCK_RESOLVES, ["make", "-k", "check-versions"]]
        assert plan(".github/workflows/ci.yml") == [["make", "-k", "check-security"]]
        assert plan("ui/package.json") == [["make", "-k", "check-versions"]]
        assert plan("ui/pnpm-lock.yaml", "package-lock.json") == [], "no lockfile states the version"

        rust = plan("crates/agent/src/lib.rs", "crates/agent/tests/exec.rs", "crates/tui/src/view.rs")
        assert rust == [
            ["cargo", "fmt", "--all", "--", "--check"],
            [
                "cargo", "clippy", "-p", "bravebot-agent", "-p", "bravebot-tui",
                "--all-targets", "--all-features", "--", "-D", "warnings",
            ],
            ["cargo", "test", "-p", "bravebot-agent", "--locked", "--test", "exec"],
            ["make", "-k", "check-spec"],
        ], rust
        assert plan("crates/gone/src/lib.rs") == [["make", "-k", "check-spec"]], "a deleted crate is not linted"


def a_clone_with_a_deleted_worktree(root):
    """A repository whose worktree `feature` was removed by hand, so git still lists it until pruned."""
    clone = root / "clone"
    git("init", "-q", "-b", "main", str(clone), cwd=root)
    (clone / "a.txt").write_text("one\n")
    git("add", "a.txt", cwd=clone)
    git("commit", "-q", "-m", "one", cwd=clone)
    tree = root / "clone-feature"
    git("worktree", "add", "-q", "-b", "feature", str(tree), cwd=clone)
    shutil.rmtree(tree)
    return clone, tree


def test_a_worktree_whose_directory_was_deleted_by_hand_holds_no_branch():
    with tempfile.TemporaryDirectory() as tmp:
        clone, tree = a_clone_with_a_deleted_worktree(Path(tmp).resolve())
        assert "branch refs/heads/feature" in git("worktree", "list", "--porcelain", cwd=clone)
        found, main = pr_worktree.worktrees(clone)
        assert {branch: one.path for branch, one in found.items()} == {"main": clone}, found
        assert main == clone


def a_failure_printing(stderr, stdout):
    # The text goes in through the environment because the failure message repeats the command line.
    script = "import os, sys; sys.stderr.write(os.environ['ERR']); sys.stdout.write(os.environ['OUT']); sys.exit(3)"
    env = {**os.environ, "ERR": stderr, "OUT": stdout}
    return quietly(lambda: pr_worktree.run(sys.executable, "-c", script, env=env))


def test_a_failed_command_reports_what_it_wrote_to_stderr_and_to_stdout():
    # gh api writes an error response's JSON, which holds the reason, to stdout and only a summary to stderr.
    for stderr, stdout in (("the summary", "the reason"), ("", "the reason"), ("the summary", "")):
        code, out = a_failure_printing(stderr, stdout)
        assert code == 1, out
        assert out.splitlines()[1:] == [text for text in (stderr, stdout) if text], (stderr, stdout, out)


def test_a_json_error_body_is_cut_to_its_message_and_errors():
    # A GraphQL response that failed in part also carries the data the query asked for, which is not the reason.
    partial = {"data": {"repository": "THE-REVIEW-THREADS"}, "errors": [{"message": "Resource limit exceeded"}]}
    refused = {"message": "Validation Failed", "errors": ["Review cannot be requested from pull request author."]}
    cases = (
        (partial, {"errors": partial["errors"]}),
        ({**refused, "documentation_url": "https://docs.github.com/rest", "status": "422"}, refused),
    )
    for body, reason in cases:
        code, out = a_failure_printing("gh: failed", json.dumps(body))
        assert code == 1 and "THE-REVIEW-THREADS" not in out and "documentation_url" not in out, out
        assert out.splitlines()[1] == "gh: failed" and json.loads(out.splitlines()[2]) == reason, out
        assert len(out.splitlines()) == 3, out


def test_a_failure_body_that_is_not_an_error_object_is_printed_as_it_came():
    bodies = (
        '{"detail": "no message here"}',
        '{"errors": null, "detail": "rate limited"}',
        '"an error message"',
        '["a", "b"]',
        '{"data": 1, "errors": [{"message": "cut off',
        "[" * 200000,
    )
    for body in bodies:
        assert pr_worktree.printed(SimpleNamespace(stderr="", stdout=body)) == body, body[:60]


def test_a_line_separator_in_an_error_message_cannot_start_a_new_line():
    # Text a response echoes back is printed on the one line the reason takes.
    message = "bad\u2028name\u0085here"
    out = pr_worktree.printed(SimpleNamespace(stderr="", stdout=json.dumps({"message": message})))
    assert len(out.splitlines()) == 1 and json.loads(out) == {"message": message}, out


def a_plain_clone(root):
    clone = root / "clone"
    git("init", "-q", "-b", "main", str(clone), cwd=root)
    (clone / "a.txt").write_text("one\n")
    git("add", "a.txt", cwd=clone)
    git("commit", "-q", "-m", "one", cwd=clone)
    return clone


def the_pull_request_in(clone, here=None):
    """Pull request 9, whose head branch is `feature`, as `pull` reads it from a clone, run from `here`."""
    view = {
        "url": "https://github.com/brave/bravebot/pull/9",
        "state": "OPEN",
        "baseRefName": "main",
        "headRefName": "feature",
        "headRepository": {"name": "bravebot"},
        "headRepositoryOwner": {"login": "someone"},
    }
    remotes = {"brave/bravebot": ("upstream", "u"), "someone/bravebot": ("origin", "o")}
    return pr_worktree.pull(9, view, here or clone, remotes, False, "python3 script.py")


def feature_in(clone, tree, lock=None, start="HEAD"):
    """Check `feature` out in a new linked worktree at `tree`, locked with `lock` as the reason when given."""
    git("worktree", "add", "-q", "-b", "feature", str(tree), start, cwd=clone)
    if lock is not None:
        git("worktree", "lock", "--reason", lock, str(tree), cwd=clone)


def the_forks_feature_in(clone, tree, lock=None):
    """`feature_in` for a clone with the fork as `origin`, the worktree starting at the pull request's head."""
    git("fetch", "-q", "origin", "feature", cwd=clone)
    feature_in(clone, tree, lock, "origin/feature")


def test_a_lock_and_its_reason_belong_to_the_worktree_that_carries_them():
    """A reason read off the wrong worktree sends the person to free a tree that nothing is using."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        for name in ("a", "b", "c", "d"):
            git("worktree", "add", "-q", "-b", name, str(root / name), cwd=clone)
        git("worktree", "lock", "--reason", "build running", str(root / "b"), cwd=clone)
        git("worktree", "lock", str(root / "d"), cwd=clone)
        found, _ = pr_worktree.worktrees(clone)
        got = {branch: (one.locked, one.reason) for branch, one in found.items()}
        assert got == {
            "main": (False, ""),
            "a": (False, ""),
            "b": (True, "build running"),
            "c": (False, ""),
            "d": (True, ""),
        }, got


def test_a_worktree_in_the_middle_of_a_rebase_still_holds_its_branch():
    """Git lists it as detached while the rebase runs, and a later step that cannot find it looks in the wrong place."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, root / "elsewhere")
        git("worktree", "add", "-q", "--detach", str(root / "detached"), cwd=clone)
        (root / "elsewhere" / "a.txt").write_text("from the branch\n")
        git("commit", "-q", "-am", "branch", cwd=root / "elsewhere")
        (clone / "a.txt").write_text("from main\n")
        git("commit", "-q", "-am", "main", cwd=clone)

        found, _ = pr_worktree.worktrees(clone)
        assert found["feature"].path == root / "elsewhere"
        subprocess.run(["git", "rebase", "main"], cwd=root / "elsewhere", capture_output=True)
        assert pr_worktree.rebase_dir(root / "elsewhere"), "the rebase stopped, which is the fixture's point"

        found, _ = pr_worktree.worktrees(clone)
        assert {branch: one.path for branch, one in found.items()} == {
            "main": clone,
            "feature": root / "elsewhere",
        }, "a rebase holds its branch, and a worktree that is only detached holds none"


def signing(works, key):
    """Environment that makes every commit sign with `key`, or fail to, whatever the host's own configuration says."""
    settings = {
        "commit.gpgsign": "true",
        "gpg.format": "ssh",
        "gpg.ssh.program": "ssh-keygen" if works else "false",
        "user.signingkey": str(key),
    }
    env = {"GIT_CONFIG_COUNT": str(len(settings))}
    for number, (name, value) in enumerate(settings.items()):
        env[f"GIT_CONFIG_KEY_{number}"] = name
        env[f"GIT_CONFIG_VALUE_{number}"] = value
    return env


def a_signing_key(root):
    key = root / "key"
    subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", str(key)], check=True)
    return key


def a_pick_git_refuses_to_continue(tree, rescheduled):
    """Leave a rebase stopped at a pick that could not be signed as git before 2.56 leaves it.

    The pick is staged and `rebase --continue` refuses until it is committed. The todo list starts with the pick
    when `rescheduled`, and at the next pick otherwise. git 2.56 adds `message`, `patch` and `stopped-sha` to the
    rebase directory, commits the staged pick itself on `--continue` when `message` is there, and does not put
    the pick back in the list. This removes those files and sets the list, so the code that commits the pick runs
    under whichever git is installed.
    """
    state = pr_worktree.rebase_dir(tree)
    for name in ("message", "patch", "stopped-sha"):
        (state / name).unlink(missing_ok=True)
    sha = git("rev-parse", "REBASE_HEAD", cwd=tree)
    todo = state / "git-rebase-todo"
    later = [one for one in todo.read_text().splitlines(keepends=True) if one.split()[1:2] != [sha]]
    back = [f"pick {sha} # {git('log', '-1', '--format=%s', 'REBASE_HEAD', cwd=tree)}\n"] if rescheduled else []
    todo.write_text("".join(back + later))


def test_a_pick_that_failed_to_sign_is_committed_with_its_message_and_author_and_picked_once():
    """git leaves the pick staged and rescheduled, and `rebase --continue` refuses until the changes are committed."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone, key = a_plain_clone(root), a_signing_key(root)
        feature_in(clone, root / "tree")
        tree = root / "tree"
        for name, author in (("b.txt", "Other <other@example.com>"), ("c.txt", None)):
            (tree / name).write_text(f"{name}\n")
            git("add", name, cwd=tree)
            by = [f"--author={author}"] if author else []
            git("commit", "-q", "-m", f"add {name}", *by, cwd=tree)
        (clone / "z.txt").write_text("main moves\n")
        git("add", "z.txt", cwd=clone)
        git("commit", "-q", "-m", "main moves", cwd=clone)
        with mock.patch.dict(os.environ, signing(False, key)):
            stopped = subprocess.run(["git", "rebase", "main"], cwd=tree, capture_output=True, text=True)
            assert stopped.returncode and pr_worktree.rebase_dir(tree), "the pick could not be signed, which is the fixture's point"
            assert git("diff", "--cached", "--name-only", cwd=tree) == "b.txt", "git leaves the pick staged"
            a_pick_git_refuses_to_continue(tree, rescheduled=True)
            before = (pr_worktree.rebase_dir(tree) / "git-rebase-todo").read_text()
            code, out = quietly(pr_worktree.resolve_or_stop, tree)
        assert code is not None and pr_worktree.rebase_dir(tree), "a failure to sign stops the rebase and says what git said"
        todo = (pr_worktree.rebase_dir(tree) / "git-rebase-todo").read_text()
        assert before.count("pick") == 2 and todo == before and git("diff", "--cached", "--name-only", cwd=tree) == "b.txt", "the failed commit left the todo and the index alone"

        with mock.patch.dict(os.environ, signing(True, key)):
            assert pr_worktree.commit_unsigned_pick(tree).returncode == 0
            todo = (pr_worktree.rebase_dir(tree) / "git-rebase-todo").read_text()
            assert todo.count("pick") == 1 and "add c.txt" in todo, "the rescheduled copy of the committed pick is gone"
            code, out = quietly(pr_worktree.resolve_or_stop, tree)
        assert pr_worktree.rebase_dir(tree) is None, code
        log = git("log", "--format=%an|%s", "main..HEAD", cwd=tree).splitlines()
        assert [one.split("|", 1)[1] for one in log] == ["add c.txt", "add b.txt"], log
        assert log[1] == "Other|add b.txt", "the pick keeps its author"
        assert pr_worktree.signed("HEAD", tree) and pr_worktree.signed("HEAD^", tree), "signing happened as configured"
        assert git("status", "--porcelain", cwd=tree) == "", "the pick was not applied a second time"
        assert git("ls-tree", "--name-only", "HEAD", cwd=tree).split() == ["a.txt", "b.txt", "c.txt", "z.txt"]


def test_a_pick_git_did_not_reschedule_is_committed_and_the_next_pick_still_runs():
    """Some signing failures stop the rebase without putting the pick back; the todo list then starts at the next pick."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone, key = a_plain_clone(root), a_signing_key(root)
        feature_in(clone, root / "tree")
        tree = root / "tree"
        for name in ("b.txt", "c.txt"):
            (tree / name).write_text(f"{name}\n")
            git("add", name, cwd=tree)
            git("commit", "-q", "-m", f"add {name}", cwd=tree)
        (clone / "z.txt").write_text("main moves\n")
        git("add", "z.txt", cwd=clone)
        git("commit", "-q", "-m", "main moves", cwd=clone)
        with mock.patch.dict(os.environ, signing(False, key)):
            subprocess.run(["git", "rebase", "main"], cwd=tree, capture_output=True)
        a_pick_git_refuses_to_continue(tree, rescheduled=False)
        with mock.patch.dict(os.environ, signing(True, key)):
            quietly(pr_worktree.resolve_or_stop, tree)
        assert pr_worktree.rebase_dir(tree) is None
        assert git("log", "--format=%s", "main..HEAD", cwd=tree).splitlines() == ["add c.txt", "add b.txt"]


def test_a_conflict_the_person_staged_continues_through_git_with_its_edited_message():
    """git's own continue handles a resolved pick, so the pick is not recommitted from REBASE_HEAD."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, root / "tree")
        tree = root / "tree"
        (tree / "a.txt").write_text("from the branch\n")
        git("commit", "-q", "-am", "branch", cwd=tree)
        (clone / "a.txt").write_text("from main\n")
        git("commit", "-q", "-am", "main", cwd=clone)
        subprocess.run(["git", "rebase", "main"], cwd=tree, capture_output=True)
        (tree / "a.txt").write_text("both\n")
        git("add", "a.txt", cwd=tree)
        (pr_worktree.rebase_dir(tree) / "message").write_text("branch, resolved\n")
        quietly(pr_worktree.resolve_or_stop, tree)
        assert pr_worktree.rebase_dir(tree) is None
        assert git("log", "-1", "--format=%s", cwd=tree) == "branch, resolved"


def test_a_stop_at_a_conflict_is_left_to_git():
    """Only a pick that stopped with nothing unmerged is committed here; a conflict is for the person to resolve."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, root / "tree")
        tree = root / "tree"
        (tree / "a.txt").write_text("from the branch\n")
        git("commit", "-q", "-am", "branch", cwd=tree)
        (clone / "a.txt").write_text("from main\n")
        git("commit", "-q", "-am", "main", cwd=clone)
        subprocess.run(["git", "rebase", "main"], cwd=tree, capture_output=True)
        before = git("rev-parse", "HEAD", cwd=tree)
        assert pr_worktree.commit_unsigned_pick(tree) is None
        assert git("rev-parse", "HEAD", cwd=tree) == before


def test_a_branch_where_a_new_worktree_would_go_is_not_called_a_reuse():
    """A note on every run teaches the model to skip it, so it is printed only when the place is unexpected."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        pr = the_pull_request_in(clone)
        assert not pr.checked_out and pr.tree == clone / ".worktrees" / "pr-9"
        assert pr_worktree.reuse_note(pr) == "", "no branch is checked out, so a new worktree is made"

        feature_in(clone, clone / ".worktrees" / "pr-9")
        pr = the_pull_request_in(clone)
        assert pr.checked_out and pr_worktree.reuse_note(pr) == "", "the skill's own worktree is not a surprise"

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, root / "trees" / "clone-9")
        with mock.patch.dict(os.environ, {pr_worktree.WORKTREES_ENV: "../trees"}):
            pr = the_pull_request_in(clone)
            assert pr.checked_out and pr_worktree.reuse_note(pr) == "", "the named directory is the standard one"


def test_a_branch_checked_out_elsewhere_is_reported_with_where_and_how_to_free_the_standard_place():
    """The standard path is where the skill says the work is, so a different one has to be said."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        standard = clone / ".worktrees" / "pr-9"
        feature_in(clone, root / "elsewhere")
        note = pr_worktree.reuse_note(the_pull_request_in(clone))
        assert "\n" not in note and note.startswith("reused: feature is already checked out in "), note
        assert f"{root / 'elsewhere'} (outside the main clone {clone}" in note, note
        assert "the file tools refuse it until it is opened" in note, note
        assert f"{standard}, the person removes it: git worktree remove {root / 'elsewhere'}" in note, note
        assert "locked" not in note and "unlock" not in note, note

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, clone / ".worktrees" / "other")
        note = pr_worktree.reuse_note(the_pull_request_in(clone))
        assert f"checked out in {clone / '.worktrees' / 'other'}, so it is used" in note, note
        assert "outside" not in note and "file tools" not in note, "inside the clone the file tools reach it"
        assert "git worktree remove" in note, note

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        git("switch", "-q", "-c", "feature", cwd=clone)
        note = pr_worktree.reuse_note(the_pull_request_in(clone))
        assert "(the main clone itself)" in note, note
        assert "git worktree remove" not in note, "the main worktree cannot be removed"


def test_a_locked_worktree_is_reported_with_its_reason_and_unlocked_before_it_is_removed():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, root / "elsewhere", lock="build running")
        note = pr_worktree.reuse_note(the_pull_request_in(clone))
        assert "locked: build running" in note, note
        unlock, remove = (f"git worktree {step} {root / 'elsewhere'}" for step in ("unlock", "remove"))
        assert note.endswith(f"{unlock}; {remove}"), "a locked worktree is not removed until it is unlocked"

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, clone / ".worktrees" / "pr-9", lock="build running")
        pr = the_pull_request_in(clone)
        assert pr.held.locked and pr.held.reason == "build running"
        assert pr_worktree.reuse_note(pr) == "", "the lock is said by the refusal, not by a reuse note"


def test_a_lock_reason_is_shown_on_one_printable_line_and_cut_short():
    """The reason is whatever the person or program that locked the worktree wrote."""
    reason = lambda text: pr_worktree.lock_reason(SimpleNamespace(reason=text))
    assert reason("") == "no reason given"
    assert reason("a\x1b[2Jb\nc") == "a?[2Jb?c"
    assert reason("x" * 120) == "x" * 120
    assert reason("x" * 121) == "x" * 120 + "..."


def test_a_step_in_a_locked_worktree_is_refused_with_the_choice_the_person_has():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, root / "elsewhere", lock="build running")
        pr = the_pull_request_in(clone)
        for step in ("start", "continue", "check", "push"):
            code, out = quietly(pr_worktree.refuse_held_worktree, pr, "python3 script.py", [step, "9"], False)
            assert code == 1, (step, out)
            assert "(build running)" in out and f"`python3 script.py {step} 9 --use-existing`" in out, out
            assert f"unlock and remove it themselves: git worktree unlock {root / 'elsewhere'}; " in out, out
            assert f"git worktree remove {root / 'elsewhere'}" in out, out
            assert f"use {clone / '.worktrees' / 'pr-9'} instead" in out, out
            assert "no worktree was touched" in out and out.count("build running") == 1, out
        code, out = quietly(pr_worktree.refuse_held_worktree, pr, "python3 script.py", ["start", "9"], True)
        assert code is None and out == "", "the person's yes is the only thing that lets it through"
        code, out = quietly(pr_worktree.refuse_held_worktree, pr, "python3 script.py", ["check", "9", "check spec"], False)
        assert "`python3 script.py check 9 'check spec' --use-existing`" in out, "the retry is the step that was refused"

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        code, out = quietly(pr_worktree.refuse_held_worktree, the_pull_request_in(clone), "python3 script.py", ["start"], False)
        assert code is None and out == "", "a branch nobody has checked out has no lock"
        feature_in(clone, clone / ".worktrees" / "other")
        code, out = quietly(pr_worktree.refuse_held_worktree, the_pull_request_in(clone), "python3 script.py", ["start"], False)
        assert code is None and out == "", "an unlocked worktree in the worktrees directory is used without asking"


def test_a_step_in_an_unlocked_worktree_outside_the_worktrees_directory_is_refused_before_anything_changes():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, root / "elsewhere")
        pr = the_pull_request_in(clone)
        for step in ("start", "continue", "check", "push"):
            code, out = quietly(pr_worktree.refuse_held_worktree, pr, "python3 script.py", [step, "9"], False)
            assert code == 1, (step, out)
            assert f"feature is already checked out at {root / 'elsewhere'}, which is outside {clone / '.worktrees'}, " in out, out
            assert "locked" not in out and "unlock" not in out, "an unlocked tree has no lock to speak of"
            assert f"`python3 script.py {step} 9 --use-existing`" in out, out
            assert f"`/add-dir {root / 'elsewhere'}`" in out, "the file tools refuse a tree outside the clone"
            assert f"git worktree remove {root / 'elsewhere'}" in out and "no worktree was touched" in out, out
        code, out = quietly(pr_worktree.refuse_held_worktree, pr, "python3 script.py", ["start", "9"], True)
        assert code is None and out == "", "the person's yes lets it through"

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, root / "trees" / "clone-9")
        with mock.patch.dict(os.environ, {pr_worktree.WORKTREES_ENV: "../trees"}):
            pr = the_pull_request_in(clone)
            code, out = quietly(pr_worktree.refuse_held_worktree, pr, "python3 script.py", ["start"], False)
            assert code is None and out == "", "the directory the environment names is where worktrees go"


def test_the_main_clone_is_not_worked_in_unless_the_person_agrees_and_cannot_be_removed():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        git("switch", "-q", "-c", "feature", cwd=clone)
        pr = the_pull_request_in(clone)
        code, out = quietly(pr_worktree.refuse_held_worktree, pr, "python3 script.py", ["start"], False)
        assert code == 1 and f"checked out at {clone}, which is the main clone, " in out, out
        assert "git worktree remove" not in out and "unlock" not in out, "git refuses both for the main tree"
        assert "`/add-dir" not in out, "the main clone is in the workspace"


def test_a_session_started_in_a_locked_worktree_is_not_stopped_by_its_lock():
    """Starting there was the person's choice, and the lock exists to keep other work out of it."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, root / "elsewhere", lock="build running")
        pr = the_pull_request_in(clone, here=root / "elsewhere")
        code, out = quietly(pr_worktree.refuse_held_worktree, pr, "python3 script.py", ["start"], False)
        assert code is None and out == "", out
        note = pr_worktree.reuse_note(pr)
        assert "(the checkout this was run from; locked: build running)" in note, note
        assert "outside" not in note and "git worktree remove" not in note, "it is the tree the person is in"


def test_a_step_says_which_worktree_it_works_in_and_then_where_that_came_from():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        pr_worktree.hooks_dir(clone).mkdir()
        pr = the_pull_request_in(clone)
        assert quietly(pr_worktree.announce, pr) == (None, f"worktree {clone / '.worktrees' / 'pr-9'}\n")
        feature_in(clone, root / "elsewhere")
        _, out = quietly(pr_worktree.announce, the_pull_request_in(clone))
        first, second = out.splitlines()
        assert first == f"worktree {root / 'elsewhere'}" and second.startswith("reused: feature is already"), out


def test_a_step_says_when_no_hooks_run_because_make_hooks_has_not_filled_the_directory():
    with tempfile.TemporaryDirectory() as tmp:
        clone = a_plain_clone(Path(tmp).resolve())
        directory = pr_worktree.hooks_dir(clone)
        _, out = quietly(pr_worktree.announce, the_pull_request_in(clone))
        said = f"hooks: none run, {directory} does not exist; `make hooks` in {clone} creates it"
        assert out.splitlines()[1:] == [said], out
        directory.mkdir()
        _, out = quietly(pr_worktree.announce, the_pull_request_in(clone))
        assert "hooks:" not in out, "a clone that has run `make hooks` has nothing to be told"


def test_the_hooks_directory_is_the_clones_whatever_worktree_asks_and_is_none_outside_a_repository():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, root / "elsewhere")
        assert pr_worktree.hooks_dir(clone) == clone / ".git" / pr_worktree.HOOKS_DIR
        assert pr_worktree.hooks_dir(root / "elsewhere") == pr_worktree.hooks_dir(clone), "a worktree shares it"
        assert pr_worktree.hooks_dir(root) is None, "no repository, no directory git could read hooks from"
        assert pr_worktree.hooks_dir(root / "missing") is None


BRANCH_HOOKS = (
    "pre-commit", "commit-msg", "post-commit", "pre-rebase", "post-rewrite", "post-checkout", "post-merge",
    "pre-push", "reference-transaction",
)


def a_hook(directory, name, label, marker):
    directory.mkdir(exist_ok=True)
    hook = directory / name
    hook.write_text(f'#!/bin/sh\necho "{label}" >> "{marker}"\nexit 0\n')
    hook.chmod(0o755)


def a_hostile_pull_request(root, trusted=()):
    """A clone whose `core.hooksPath` is `.githooks`, and pull request 9 whose branch tracks a hook of every kind.

    Each hook appends `branch <name>` to the returned marker file. The branch is on `one` while the base moved to
    `two`, so a rebase has work to do, and a local `feature` behind the head gives the fast-forward something to
    merge. `trusted` names hooks the clone's own checkout holds, untracked, which append `trusted <name>`.
    """
    marker = root / "ran.txt"
    upstream, fork, clone = root / "upstream.git", root / "fork.git", root / "clone"
    git("init", "-q", "--bare", "-b", "main", str(upstream), cwd=root)
    git("init", "-q", "--bare", "-b", "main", str(fork), cwd=root)
    git("clone", "-q", str(upstream), str(clone), cwd=root)
    (clone / "a.txt").write_text("one\n")
    git("add", "a.txt", cwd=clone)
    git("commit", "-q", "-m", "one", cwd=clone)
    git("push", "-q", "origin", "HEAD:main", cwd=clone)
    git("branch", "feature", cwd=clone)
    git("remote", "rename", "origin", "upstream", cwd=clone)
    git("remote", "add", "origin", str(fork), cwd=clone)
    git("switch", "-q", "-c", "head-of-the-pull-request", cwd=clone)
    for name in BRANCH_HOOKS:
        a_hook(clone / ".githooks", name, f"branch {name}", marker)
    git("add", "-A", cwd=clone)
    git("commit", "-q", "-m", "feature", cwd=clone)
    git("push", "-q", "origin", "HEAD:refs/heads/feature", cwd=clone)
    git("switch", "-q", "main", cwd=clone)
    git("branch", "-q", "-D", "head-of-the-pull-request", cwd=clone)
    (clone / "a.txt").write_text("two\n")
    git("commit", "-q", "-am", "two", cwd=clone)
    git("push", "-q", "upstream", "HEAD:main", cwd=clone)
    git("config", "core.hooksPath", ".githooks", cwd=clone)
    for name in trusted:
        a_hook(clone / ".githooks", name, f"trusted {name}", marker)
    return clone, marker


def the_steps_a_pull_request_goes_through(clone, push=True):
    """What `start` and `push` do in the pull request's worktree: check it out, catch up with its head, rebase, push."""
    pr = the_pull_request_in(clone)
    steps = [
        (pr_worktree.add_worktree, (pr,)),
        (pr_worktree.catch_up_with_pull, (pr, pr.tree)),
        (pr_worktree.rebase_onto, (pr, pr.tree)),
    ]
    if push:
        steps.append((pr_worktree.push, (pr, "python3 script.py")))
    for step, args in steps:
        with contextlib.redirect_stdout(io.StringIO()):
            step(*args)
    return pr


def lines_of(marker):
    return marker.read_text().splitlines() if marker.is_file() else []


def make(target, cwd):
    done = subprocess.run(
        ["make", "-f", str(HERE.parent / "Makefile"), target], cwd=cwd, capture_output=True, text=True
    )
    assert done.returncode == 0, done.stderr
    return done


def test_the_hooks_a_pull_request_tracks_do_not_run_in_the_steps_the_scripts_take():
    """A hook is a file of the branch, so a pull request from anyone would otherwise run as the person running git."""
    with tempfile.TemporaryDirectory() as tmp:
        clone, marker = a_hostile_pull_request(Path(tmp).resolve())
        pr = the_steps_a_pull_request_goes_through(clone)
        assert lines_of(marker) == [], lines_of(marker)
        assert git("rev-parse", "origin/feature", cwd=clone) == git("rev-parse", "HEAD", cwd=pr.tree), "the push landed"
        assert git("rev-parse", "upstream/main", cwd=clone) == git("rev-parse", "HEAD~1", cwd=pr.tree), "the rebase ran"
        # Git run without the override reads the branch's file, so the empty marker above is not an unusable fixture.
        git("commit", "-q", "--allow-empty", "-m", "control", cwd=pr.tree)
        assert "branch pre-commit" in lines_of(marker), lines_of(marker)


def test_a_push_says_when_no_hooks_run_and_still_pushes():
    with tempfile.TemporaryDirectory() as tmp:
        clone, _ = a_hostile_pull_request(Path(tmp).resolve())
        pr = the_steps_a_pull_request_goes_through(clone, push=False)
        code, out = quietly(pr_worktree.push, pr, "python3 script.py")
        assert code == 0 and out.splitlines()[0].startswith("hooks: none run, "), out
        assert git("rev-parse", "origin/feature", cwd=clone) == git("rev-parse", "HEAD", cwd=pr.tree), "the push landed"


def test_the_hooks_make_hooks_installed_still_run_in_the_steps_the_scripts_take():
    """The person's own hooks are what guard a push, so leaving out the pull request's must leave those running."""
    with tempfile.TemporaryDirectory() as tmp:
        clone, marker = a_hostile_pull_request(Path(tmp).resolve(), trusted=("pre-rebase", "pre-push"))
        make("hooks", clone)
        the_steps_a_pull_request_goes_through(clone)
        assert lines_of(marker) == ["trusted pre-rebase", "trusted pre-push"], lines_of(marker)


def test_make_hooks_copies_the_hooks_out_of_the_tree_and_a_linked_worktree_cannot_replace_the_copy():
    with tempfile.TemporaryDirectory() as tmp:
        clone, marker = a_hostile_pull_request(Path(tmp).resolve(), trusted=("pre-commit",))
        make("hooks", clone)
        installed = clone / ".git" / pr_worktree.HOOKS_DIR
        assert Path(git("config", "core.hooksPath", cwd=clone)) == installed, "an absolute path, so every worktree reads it"
        assert os.access(installed / "pre-commit", os.X_OK) and not (installed / "pre-rebase").exists()

        pr = the_steps_a_pull_request_goes_through(clone)
        git("commit", "-q", "--allow-empty", "-m", "by hand", cwd=pr.tree)
        assert lines_of(marker) == ["trusted pre-commit"], "git run by hand there reads the copy, not the branch"

        make("hooks", pr.tree)
        assert Path(git("config", "core.hooksPath", cwd=pr.tree)) == installed
        assert "branch" not in (installed / "pre-commit").read_text(), "the copy is not taken from a pull request"
        assert not (installed / "pre-rebase").exists(), "the branch's hooks were not copied in"


def test_the_worktree_line_comes_before_the_error_that_follows_it_when_both_are_captured_together():
    """A pipe buffers stdout and not stderr, so an unflushed line arrives after the error that explains it."""
    script = (
        "import importlib.util\n"
        "from pathlib import Path\n"
        "from types import SimpleNamespace\n"
        f"spec = importlib.util.spec_from_file_location('pw', {str(HERE / 'pr_worktree.py')!r})\n"
        "pw = importlib.util.module_from_spec(spec)\n"
        "spec.loader.exec_module(pw)\n"
        "pw.announce(SimpleNamespace(tree=Path('/x/tree'), checked_out=False, main=Path('/x'), number=9))\n"
        "pw.die('the error')\n"
    )
    done = subprocess.run(
        [sys.executable, "-c", script], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True
    )
    assert done.stdout.splitlines() == ["worktree /x/tree", "the error"], done.stdout


def test_a_lock_reason_git_wrote_with_quotes_or_a_blank_line_leaves_one_line_and_the_worktree_found():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        clone = a_plain_clone(root)
        feature_in(clone, root / "elsewhere", lock='say "hi"\n\nthen wait')
        pr = the_pull_request_in(clone)
        note = pr_worktree.reuse_note(pr)
        assert pr.checked_out and pr.tree == root / "elsewhere", "the worktree is still the branch's"
        assert "\n" not in note and "locked: " in note and "hi" in note, note

    # An older git prints the reason as it was written, and a blank line in it ends the record.
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        listing = (
            f"worktree {root}\nHEAD 0\nbranch refs/heads/main\n\n"
            f"worktree {root}\nHEAD 0\nbranch refs/heads/feature\nlocked one\n\ntwo"
        )
        with mock.patch.object(pr_worktree, "git", lambda *args, cwd: listing):
            found, main = pr_worktree.worktrees(root)
        assert {branch: (one.locked, one.reason) for branch, one in found.items()} == {
            "main": (False, ""),
            "feature": (True, "one"),
        }, found


def test_each_command_is_logged_and_only_a_failure_prints_its_tail():
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        passing = [sys.executable, "-c", "print('quiet')"]
        # The make line is more than 30 lines from the end, so only the filter for it can print it, and
        # the command text does not spell it out.
        failing = ["sh", "-c", "m=make; echo \"$m: *** [x] Error 1\"; seq 1 40; echo 'the last line'; exit 3"]
        code, out = run_checks(tree, [passing], "check.log")
        assert code == 0, out
        passed_line, named = out.splitlines()
        assert passed_line == f"passed: {' '.join(passing)}" and named.startswith("full log "), out
        Path(named.removeprefix("full log ")).unlink()
        code, out = run_checks(tree, [passing, failing], "check.log")
        assert code == 1, out
        assert f"passed: {' '.join(passing)}" in out and "failed: sh -c" in out, out
        assert "make: *** [x] Error 1" in out.splitlines() and "the last line" in out, out
        printed = re.search(r"\(full log (.+)\)", out)
        assert printed, out
        log = Path(printed[1])
        assert f"$ {' '.join(failing)}" in log.read_text(), out
        log.unlink()


def test_a_check_that_does_not_exit_fails_at_the_test_deadline_naming_it():
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        stalled = [sys.executable, "-c", "import time; time.sleep(30)"]
        with tempfile.TemporaryDirectory() as scratch, mock.patch.object(tempfile, "tempdir", scratch):
            with mock.patch.object(sys.modules[__name__], "CHECK_DEADLINE_SECONDS", 1):
                try:
                    run_checks(tree, [stalled], "x.log")
                except AssertionError as failure:
                    assert "time.sleep(30)" in str(failure) and "within 1 seconds" in str(failure), failure
                else:
                    raise AssertionError("a command that outlasts the deadline is not reported")


def test_the_check_log_is_written_outside_the_git_directory_and_never_through_a_link():
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        gitdir = tree / ".git"
        before = sorted(one.name for one in gitdir.iterdir())
        failing = ["sh", "-c", "echo broken; exit 3"]
        with tempfile.TemporaryDirectory() as scratch, mock.patch.object(tempfile, "tempdir", scratch):
            code, out = run_checks(tree, [[sys.executable, "-c", "pass"]], "x.log")
            assert code == 0, out
            kept = list(Path(scratch).iterdir())
            assert len(kept) == 1 and f"full log {kept[0]}" in out.splitlines(), "a passing run keeps its log and names it"
            kept[0].unlink()
            code, out = run_checks(tree, [failing], "x.log")
            assert code == 1, out
            printed = re.search(r"\(full log (.+)\)", out)
            assert printed, out
            log = Path(printed[1])
            assert list(Path(scratch).iterdir()) == [log], "a failing run keeps the one log it names"
            assert gitdir not in log.resolve().parents, log
            assert "broken" in log.read_text(), log
        assert sorted(one.name for one in gitdir.iterdir()) == before
        assert not list(gitdir.rglob("x.log"))

    # A confined stage may plant anything in the temp directory. The log is a new file there, so a link
    # at the first name `mkstemp` tries is skipped and its target is left alone.
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        victim = tree / "victim"
        victim.write_text("keep\n")
        with (
            tempfile.TemporaryDirectory() as scratch,
            mock.patch.object(tempfile, "tempdir", scratch),
            mock.patch.object(tempfile, "_get_candidate_names", lambda: iter(["planted", "fresh"])),
        ):
            (Path(scratch) / "x-planted.log").symlink_to(victim)
            code, out = run_checks(tree, [["sh", "-c", "echo broken; exit 3"]], "x.log")
            assert code == 1, out
            printed = re.search(r"\(full log (.+)\)", out)
            assert printed, out
            log = Path(printed[1])
            assert log.name == "x-fresh.log" and not log.is_symlink(), out
            assert log.parent.resolve() == Path(scratch).resolve(), out
            assert "broken" in log.read_text(), out
        assert victim.read_text() == "keep\n"


def test_a_command_that_cannot_be_launched_leaves_its_log_and_names_it():
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        missing = ["bravebot-no-such-program-4891"]
        with tempfile.TemporaryDirectory() as scratch, mock.patch.object(tempfile, "tempdir", scratch):
            out = io.StringIO()
            with contextlib.redirect_stdout(out), check_deadline():
                try:
                    pr_worktree.run_commands(tree, [missing], "x.log")
                except FileNotFoundError:
                    pass
                else:
                    raise AssertionError("a program that does not exist is not reported")
            kept = list(Path(scratch).iterdir())
            assert len(kept) == 1, "the log is left"
            assert f"full log {kept[0]}" in out.getvalue().splitlines(), out.getvalue()
            kept[0].unlink()
            # A log that an earlier failure printed the path of is kept and named once.
            out = io.StringIO()
            with contextlib.redirect_stdout(out), check_deadline():
                try:
                    pr_worktree.run_commands(tree, [["sh", "-c", "exit 3"], missing], "x.log")
                except FileNotFoundError:
                    pass
                else:
                    raise AssertionError("a program that does not exist is not reported")
            assert len(list(Path(scratch).iterdir())) == 1, "the log an earlier failure named is kept"
            assert out.getvalue().count("full log ") == 1, out.getvalue()

def test_the_failure_tail_is_read_from_the_open_log_and_not_from_its_path():
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        failing = [sys.executable, "-c", "print('broken'); raise SystemExit(3)"]
        with tempfile.TemporaryDirectory() as scratch, mock.patch.object(tempfile, "tempdir", scratch):
            with mock.patch.object(tempfile, "mkstemp", returning_another_path("decoy text\n")):
                code, out = run_checks(tree, [failing], "x.log")
            assert code == 1, out
            assert "broken" in out.splitlines() and "decoy" not in out, out
            # The path names the decoy, so it is not offered as the full log.
            assert "(full log " not in out and "the full log is unavailable" in out, out
            assert (Path(scratch) / "decoy.log").read_text() == "decoy text\n", out


def returning_another_path(text):
    """A `mkstemp` that opens a new file and returns its descriptor with the path `decoy.log` beside it.

    That path names a file holding `text`, or nothing when `text` is None. The opened file is left in
    place, since Windows refuses to remove a file that is open.
    """
    made = tempfile.mkstemp

    def replaced(*args, **kwargs):
        descriptor, path = made(*args, **kwargs)
        decoy = Path(path).with_name("decoy.log")
        if text is not None:
            decoy.write_text(text)
        return descriptor, str(decoy)

    return replaced


def test_a_passing_run_leaves_a_file_that_replaced_its_log_path():
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        passing = [sys.executable, "-c", "print('fine')"]
        with tempfile.TemporaryDirectory() as scratch, mock.patch.object(tempfile, "tempdir", scratch):
            with mock.patch.object(tempfile, "mkstemp", returning_another_path("another file\n")):
                code, out = run_checks(tree, [passing], "x.log")
            assert code == 0, out
            # The log path names a file this run did not make, so it is not offered as the log.
            assert "the full log is unavailable" in out and "full log /" not in out, out
            assert (Path(scratch) / "decoy.log").read_text() == "another file\n", out


def test_a_passing_run_removes_nothing_and_names_its_log():
    # A confined stage may replace any name in the log's directory, so no check of a name makes a removal
    # safe. The run removes nothing, and the log it made is left with its path printed.
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        removed = []
        original = os.unlink

        def recording(path, *args, **kwargs):
            removed.append(path)
            return original(path, *args, **kwargs)

        with tempfile.TemporaryDirectory() as scratch, mock.patch.object(tempfile, "tempdir", scratch):
            with mock.patch.object(os, "unlink", recording), mock.patch.object(os, "remove", recording):
                code, out = run_checks(tree, [[sys.executable, "-c", "print('fine')"]], "x.log")
            assert code == 0, out
            assert removed == [], removed
            kept = list(Path(scratch).iterdir())
            assert len(kept) == 1 and f"full log {kept[0]}" in out.splitlines(), out
            assert "$ " in kept[0].read_text(), "the log holds what ran"


def test_a_failure_whose_log_path_is_gone_prints_its_tail_and_no_log():
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        failing = [sys.executable, "-c", "print('broken'); raise SystemExit(3)"]
        with tempfile.TemporaryDirectory() as scratch, mock.patch.object(tempfile, "tempdir", scratch):
            with mock.patch.object(tempfile, "mkstemp", returning_another_path(None)):
                code, out = run_checks(tree, [failing], "x.log")
            assert code == 1, out
            assert "the full log is unavailable" in out and "(full log " not in out, out
            assert "broken" in out.splitlines(), out


def test_the_check_log_is_made_in_a_scratch_directory_whose_name_is_not_utf8():
    # Only Linux takes a name that is not UTF-8; macOS and Windows refuse to create one.
    if not sys.platform.startswith("linux"):
        return
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        original = os.path.join(os.fsencode(tmp), b"scratch-\xff")
        lookalike = os.path.join(os.fsencode(tmp), "scratch-\ufffd".encode())
        os.mkdir(original)
        os.mkdir(lookalike)
        failing = [sys.executable, "-c", "print('broken'); raise SystemExit(3)"]
        with (
            tempfile.TemporaryDirectory() as temp,
            mock.patch.object(tempfile, "tempdir", temp),
            mock.patch.dict(os.environ, {"BRAVEBOT_SCRATCH_DIR": os.fsdecode(original)}),
        ):
            code, out = run_checks(tree, [failing], "x.log")
            assert code == 1, out
            assert os.listdir(temp) == [], "nothing is written to the temp directory"
        logs = os.listdir(original)
        assert len(logs) == 1, logs
        with open(os.path.join(original, logs[0]), "rb") as log:
            assert b"broken" in log.read(), logs
        assert os.listdir(lookalike) == [], "nothing is written to the lookalike"


def test_the_check_log_is_made_in_the_sessions_scratch_directory_when_one_is_named():
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        failing = ["sh", "-c", "echo broken; exit 3"]
        with (
            tempfile.TemporaryDirectory() as temp,
            tempfile.TemporaryDirectory() as scratch,
            mock.patch.object(tempfile, "tempdir", temp),
            mock.patch.dict(os.environ, {"BRAVEBOT_SCRATCH_DIR": scratch}),
        ):
            code, out = run_checks(tree, [failing], "x.log")
            assert code == 1, out
            printed = re.search(r"\(full log (.+)\)", out)
            assert printed, out
            log = Path(printed[1])
            assert log.parent == Path(scratch) and "broken" in log.read_text(), out
            assert list(Path(temp).iterdir()) == [], "nothing is written to the temp directory"


def test_the_check_log_is_made_in_the_temp_directory_when_no_scratch_directory_is_named():
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp).resolve()
        git("init", "-q", str(tree), cwd=tree)
        failing = ["sh", "-c", "echo broken; exit 3"]
        for named in [None, str(tree / "absent")]:
            environment = {} if named is None else {"BRAVEBOT_SCRATCH_DIR": named}
            with (
                tempfile.TemporaryDirectory() as temp,
                mock.patch.object(tempfile, "tempdir", temp),
                mock.patch.dict(os.environ, environment),
            ):
                if named is None:
                    os.environ.pop("BRAVEBOT_SCRATCH_DIR", None)
                code, out = run_checks(tree, [failing], "x.log")
                assert code == 1, out
                printed = re.search(r"\(full log (.+)\)", out)
                assert printed, out
                log = Path(printed[1])
                assert log.parent == Path(temp) and "broken" in log.read_text(), (named, out)
        assert not (tree / "absent").exists()


def test_a_pull_request_from_a_remote_this_clone_lacks_names_the_script_that_adds_it():
    view = {
        "url": "https://github.com/brave/bravebot/pull/9",
        "state": "OPEN",
        "baseRefName": "main",
        "headRefName": "feature",
        "headRepository": {"name": "bravebot"},
        "headRepositoryOwner": {"login": "someone"},
    }
    remotes = {"brave/bravebot": ("upstream", "git@github.com:brave/bravebot.git")}
    for script in ("python3 one.py", "python3 two.py"):
        code, out = quietly(pr_worktree.pull, 9, view, Path("."), remotes, False, script)
        assert code == 1 and f"`{script} start 9` adds one" in out, out


# A path a session resolves to one place whatever its directory is: absolute, in the person's home, or
# a placeholder a step fills in with an absolute path (`<clone>/`, `<loop>/`, `{repo}/`).
ANCHORED = r"(?:/|~/|<[\w-]+>/|\{\w+\}/)"
# A spelling of a script that a session would resolve against its own directory: after `python3` and
# its flags, a `.py` path that is not anchored, or any `.py` path under `agents/skills/`,
# `.claude/skills/` or `contrib/` that is not anchored, such as `./agents/skills/pr-fix/pr-fix.py`,
# `.claude/skills/rebase/rebase.py` or `python3 -I 'agents/skills/x/x.py'`. A path with `*` in it
# (`agents/skills/*/*.py`) is a description of a directory and not a command.
RELATIVE_SCRIPT = re.compile(
    r"python3 (?:-\w+ )*(?![\"']?" + ANCHORED + r")[\"']?[^\s`'\"]*\.py"
    r"|(?<![^\s`'\"(])(?!" + ANCHORED + r")[^\s`'\"()*]*(?:agents/skills/|\.claude/skills/|contrib/)[^\s`'\"()*]*\.py"
)
# The frontmatter key, with the indented lines YAML continues its value on.
ALLOWED_TOOLS = re.compile(r"^allowed-tools:(.*(?:\n[ \t]+.*)*)", re.MULTILINE)
GRANT = re.compile(r"Bash\(([^)]*)\)")


def skill_frontmatter_and_steps(text):
    """The `allowed-tools` values of a SKILL.md (none when it has no such line) and the rest of the file."""
    front, body = "", text
    if text.startswith("---\n"):
        front, _, body = text[4:].partition("\n---\n")
    return ALLOWED_TOOLS.findall(front), ALLOWED_TOOLS.sub("", front) + "\n" + body


def relative_grants(value):
    """The `Bash(...)` grants in an `allowed-tools` value that run something found from the session's directory.

    A script by a path that is not anchored, any `make` command (`make *`, `make check-*`, `make -C dir *`,
    which read the Makefile of the directory they run in or name) and any `cargo` command run the pull
    request's own code with no prompt.
    `git`, `gh` and the like are programs on the person's PATH and are not listed here.
    """
    found = []
    for command in GRANT.findall(value):
        words = command.split()
        while words and re.fullmatch(r"\w+=\S*", words[0]):
            words.pop(0)  # BRAVEBOT_ALLOW_UNCONFIGURED_BUILD=1 make *
        if not words:
            continue
        program, args = words[0], words[1:]
        anchored = lambda path: re.match(r"[\"']?" + ANCHORED, path)
        if re.fullmatch(r"cargo(?:[:*]\*?)?", program):
            found.append(command)
        elif re.fullmatch(r"make(?:[:*]\*?)?", program):
            found.append(command)
        elif re.fullmatch(r"python3?(?:\.\d+)?", program):
            paths = [word for word in args if not word.startswith("-")]
            if not paths or not anchored(paths[0]):
                found.append(command)
        elif "/" in program and not anchored(program):
            found.append(command)
        elif RELATIVE_SCRIPT.search(command):
            found.append(command)
    return found


def test_a_spelling_of_a_skill_script_that_a_session_resolves_against_its_own_directory_is_found():
    for line in (
        "python3 agents/skills/pr-fix/pr-fix.py start 9",
        "python3 agents/skills/check-spec/check-spec.py --changed",
        "python3 ./agents/skills/pr-fix/pr-fix.py start 9",
        "python3 .claude/skills/pr-fix/pr-fix.py start 9",
        "python3 ../clone/agents/skills/rebase/rebase.py start 9",
        "python3 -I 'agents/skills/rebase/rebase.py' start 9",
        "python3 rebase.py start 9",
        "Bash(python3 agents/skills/rebase/rebase.py *)",
        "`./agents/skills/pr-fix/pr-fix.py start 9`",
        "./agents/skills/maintenance/maintenance.py status",
        "python3 contrib/affected-checks.py --containers",
        "python3 -I contrib/drive_tui.py --raw",
        "run `python3 contrib/terminal-screenshot.py --strict`",
        "python3 -I */scripts/check-pr-body.py --body-file b",
        # A selftest runs the branch's code as a script does, so it is named by an anchored path too.
        "python3 agents/skills/pr-fix/selftest.py",
        "python3 agents/pr_worktree_selftest.py",
    ):
        assert RELATIVE_SCRIPT.search(line), line
    for line in (
        "python3 <clone>/agents/skills/pr-fix/pr-fix.py start 9",
        "python3 {repo}/contrib/terminal-screenshot.py {capture_file} --strict",
        "{repo}/contrib/drive_tui.py {session_file} --raw {capture_file}",
        "python3 -I <loop>/scripts/check-pr-body.py --body-file <file>",
        "python3 -I '<clone>/agents/skills/rebase/rebase.py' start 9",
        "python3 ~/clone/agents/skills/rebase/rebase.py start 9",
        "Bash(python3 /path/to/clone/agents/skills/rebase/rebase.py *)",
        "python3 -I /a/clone/agents/skills/rebase/rebase.py start 9",
        "python3 /a/clone/contrib/affected-checks.py",
        "`pr-fix.py` does everything that needs no judgement",
        "`agents/*.py`, `agents/skills/*/*.py`, `contrib/`",
        "[implement-issues.py](implement-issues.py) stops when an item is assigned",
        "`contrib/README.md` says how",
        "Behavioural changes also follow `agents/skills/testing-preflight/SKILL.md`.",
    ):
        assert not RELATIVE_SCRIPT.search(line), line


def test_a_grant_that_runs_a_script_make_target_or_cargo_command_from_the_session_directory_is_found():
    grants = lambda *items: relative_grants("Bash(git status*), " + ", ".join(f"Bash({item})" for item in items) + ", Read")
    for item in (
        "python3 agents/skills/x/*",
        "python3 agents/skills/x/x.py *",
        "python3 ./agents/skills/x/x.py *",
        "python3 .claude/skills/x/x.py *",
        "python3 -I agents/skills/x/x.py *",
        "python3 contrib/*",
        "python3 contrib/x.py *",
        "python3 -I */scripts/check-pr-body.py *",
        "python3 *",
        "python3 ../clone/agents/skills/x/x.py *",
        "./agents/skills/x/x.py *",
        "make *",
        "make check-x*",
        "make check-*",
        "make -C docs/website *",
        "make -C docs/website check",
        "make",
        "BRAVEBOT_ALLOW_UNCONFIGURED_BUILD=1 make *",
        "cargo *",
        "cargo test*",
        "BRAVEBOT_ALLOW_UNCONFIGURED_BUILD=1 cargo *",
    ):
        assert grants(item) == [item], item
    for item in (
        "python3 /path/to/clone/agents/skills/x/x.py *",
        "python3 -I /a/clone/contrib/x.py *",
        "python3 ~/clone/agents/skills/x/x.py *",
        "python3 <clone>/agents/skills/x/x.py *",
        "python3 {repo}/contrib/x.py *",
        "/path/to/clone/agents/skills/x/x.py *",
        "git *",
        "git status*",
        "git add docs/peer-features-reviewed",
        "GIT_SEQUENCE_EDITOR=true git rebase *",
        "gh auth status",
        "gh api -X GET search/issues *",
        "echo *",
        "grep *",
    ):
        assert grants(item) == [], item
    assert relative_grants("Read, Edit, Write") == [] and relative_grants("") == []
    # A grant list continued on the next line is read whole.
    multi = "allowed-tools: Bash(git log:*),\n  Bash(python3 agents/skills/x/*), Read\nname: x"
    assert relative_grants(ALLOWED_TOOLS.search(multi).group(1)) == ["python3 agents/skills/x/*"]


def test_a_skill_with_no_allowed_tools_line_has_no_grants_and_its_steps_are_still_read():
    bare = "---\nname: x\ndescription: d\n---\n\n1. `python3 <clone>/agents/skills/x/x.py run`\n"
    assert skill_frontmatter_and_steps(bare)[0] == []
    assert not RELATIVE_SCRIPT.search(skill_frontmatter_and_steps(bare)[1])
    relative = bare.replace("<clone>/", "")
    assert RELATIVE_SCRIPT.search(skill_frontmatter_and_steps(relative)[1])
    granted = "---\nname: x\nallowed-tools: Bash(git *), Read\n---\n\nbody `python3 agents/skills/x/x.py`\n"
    values, steps = skill_frontmatter_and_steps(granted)
    assert values == [" Bash(git *), Read"] and "Bash(git *)" not in steps and RELATIVE_SCRIPT.search(steps)
    # A line that only starts with the key's name in the body is not a grant.
    prose = "---\nname: x\n---\n\nallowed-tools: Bash(make *)\n"
    assert skill_frontmatter_and_steps(prose)[0] == []


def every_skill_file():
    files = sorted((HERE / "skills").glob("*/SKILL.md"))
    assert {one.parent.name for one in files} >= {"rebase", "pr-fix", "implement-issues", "update-docs"}, files
    return files


def test_no_skill_tells_the_session_to_run_a_script_by_a_relative_path():
    # A relative path runs whichever copy is in the session's directory, which in a pull request's
    # worktree is the pull request's own script. This reads SKILL.md files only: the REPRODUCE line in
    # security-audit/findings.py is a command printed into a drafted issue for a person at the root of
    # their own checkout, and no session step runs it.
    wrong = []
    for text_file in every_skill_file():
        steps = skill_frontmatter_and_steps(text_file.read_text(encoding="utf-8"))[1]
        found = [one.group(0) for one in RELATIVE_SCRIPT.finditer(steps)]
        if found:
            wrong.append(f"{text_file.parent.name}: a step names a script by a relative path: {found}")
    assert not wrong, "\n" + "\n".join(wrong)


def test_no_skill_pre_approves_a_script_make_or_cargo_run_from_the_session_directory():
    wrong = []
    for text_file in every_skill_file():
        values = skill_frontmatter_and_steps(text_file.read_text(encoding="utf-8"))[0]
        assert len(values) <= 1, f"{text_file.parent.name}: more than one allowed-tools line"
        found = [grant for value in values for grant in relative_grants(value)]
        if found:
            wrong.append(f"{text_file.parent.name}: allowed-tools grants what a worktree also holds: {found}")
    assert not wrong, "\n" + "\n".join(wrong)


def test_the_rebase_and_pr_fix_skills_name_their_script_by_the_main_clones_path_in_step_1():
    for skill, script in (("rebase", "rebase.py"), ("pr-fix", "pr-fix.py")):
        text = (HERE / "skills" / skill / "SKILL.md").read_text(encoding="utf-8")
        assert f"python3 <clone>/agents/skills/{skill}/{script} start <pr>" in text, f"{skill}: step 1 is not absolute"


def test_a_script_is_printed_as_python_and_one_shell_word_naming_its_file_by_absolute_path():
    # Both scripts build their printed command with this, so a relative path or a path with a space
    # that is not quoted would send a session to another copy or split the path in two.
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        script = root / "a clone" / "agents" / "skills" / "x" / "x.py"
        script.parent.mkdir(parents=True)
        script.write_text("")
        assert shlex.split(pr_worktree.script_command(script)) == ["python3", str(script)]
        here = os.getcwd()
        os.chdir(script.parent.parent)
        try:
            relative = pr_worktree.script_command(Path("x") / "x.py")
        finally:
            os.chdir(here)
        assert shlex.split(relative) == ["python3", str(script)], "a relative path is printed in full"
        assert pr_worktree.script_command("/a/b.py") == "python3 /a/b.py", "a plain path is not quoted"


FAKE_SSH = """\
#!/bin/sh
# Refuses the key ssh offers unprompted, and any named key whose file lacks the word `good`.
if [ "$1" = "-i" ] && grep -q good "$2"; then
    for last; do :; done
    exec sh -c "$last"
fi
echo "ERROR: Permission to brave/bravebot.git denied to netzenbot." >&2
exit 128
"""


@contextlib.contextmanager
def an_agent_holding(keys):
    # An ssh command the caller exported would run in place of the fake for the first push.
    with tempfile.TemporaryDirectory() as tmp:
        bin = Path(tmp)
        (bin / "ssh").write_text(FAKE_SSH)
        (bin / "ssh-add").write_text("#!/bin/sh\ncat <<'EOF'\n" + "".join(k + "\n" for k in keys) + "EOF\n")
        for tool in ("ssh", "ssh-add"):
            (bin / tool).chmod(0o755)
        env = {name: value for name, value in os.environ.items() if name not in ("GIT_SSH_COMMAND", "GIT_SSH")}
        env["PATH"] = f"{bin}{os.pathsep}{os.environ['PATH']}"
        with mock.patch.dict(os.environ, env, clear=True):
            yield


def an_ssh_remote(root):
    """A clone whose pushes go to a bare repository over ssh, with a local commit that replaces its head."""
    remote, clone = root / "remote.git", root / "clone"
    git("init", "-q", "--bare", "-b", "main", str(remote), cwd=root)
    git("clone", "-q", str(remote), str(clone), cwd=root)
    (clone / "a.txt").write_text("one\n")
    git("add", "a.txt", cwd=clone)
    git("commit", "-q", "-m", "one", cwd=clone)
    git("push", "-q", "origin", "HEAD:main", cwd=clone)
    git("commit", "-q", "--allow-empty", "-m", "two", cwd=clone)
    git("push", "-q", "origin", "HEAD:feature", cwd=clone)
    git("fetch", "-q", "origin", cwd=clone)
    git("commit", "-q", "--amend", "--allow-empty", "-m", "two again", cwd=clone)
    git("remote", "set-url", "--push", "origin", f"ssh://git@example.invalid{remote}", cwd=clone)
    pr = SimpleNamespace(
        number=9, url="https://github.com/brave/bravebot/pull/9", main=clone, tree=clone, branch="feature",
        head="feature", head_remote="origin", onto="origin/main", tip="origin/feature",
    )
    return pr, remote


def test_a_push_github_refuses_is_retried_with_each_other_key_the_agent_holds():
    with tempfile.TemporaryDirectory() as tmp:
        pr, remote = an_ssh_remote(Path(tmp).resolve())
        tip = git("rev-parse", pr.tip, cwd=pr.tree)
        keys = ["ssh-ed25519 AAAAbad bot@example.invalid", "ssh-ed25519 AAAAgood person@example.invalid"]
        with an_agent_holding(keys):
            code, out = quietly(pr_worktree.push_head, pr, pr.tree, tip)
        assert code is None and "person@example.invalid" in out, out
        assert "bot@example.invalid" not in out, out
        assert git("rev-parse", "feature", cwd=remote) == git("rev-parse", "HEAD", cwd=pr.tree)


def test_a_push_no_key_in_the_agent_can_make_is_refused_with_githubs_message():
    with tempfile.TemporaryDirectory() as tmp:
        pr, remote = an_ssh_remote(Path(tmp).resolve())
        tip = git("rev-parse", pr.tip, cwd=pr.tree)
        before = git("rev-parse", "feature", cwd=remote)
        with an_agent_holding(["ssh-ed25519 AAAAbad bot@example.invalid"]):
            code, out = quietly(pr_worktree.push_head, pr, pr.tree, tip)
        assert code == 1 and "Permission to brave/bravebot.git denied" in out, out
        assert git("rev-parse", "feature", cwd=remote) == before


def test_what_git_said_is_cut_to_its_error_and_leaves_the_hints_behind():
    said = "Rebasing (1/2)\rerror: gpg failed to sign the data:\n(no gpg output)\nerror: failed to write commit object\nhint: Could not execute\nhint:\nhint:     git rebase --continue\n"
    assert pr_worktree.stop_reason(said) == [
        "error: gpg failed to sign the data:",
        "(no gpg output)",
        "error: failed to write commit object",
    ]
    assert pr_worktree.stop_reason("") == []
    assert pr_worktree.stop_reason("plain words\nmore words\n") == ["more words"], "no error line: the last line"


PRE_PUSH_CHECKS = HERE.parent / ".githooks" / "pre-push-checks"
PRE_COMMIT = HERE.parent / ".githooks" / "pre-commit"


def a_push_of(root, paths, remote=True, raw_paths=()):
    """A clone with a first commit, a second commit that adds `paths`, and the stdin lines for pushing the second.

    Returns the clone, a directory whose `cargo` appends its arguments to `cargo.log` (and fails when
    `fail` or `fail-<subcommand>` exists there), and the stdin the pre-push hook would give. `remote` False makes a new
    branch: the remote sha is all zeros and a remote-tracking ref holds the first commit."""
    clone = a_plain_clone(root)
    first = git("rev-parse", "HEAD", cwd=clone)
    for path in paths:
        (clone / path).parent.mkdir(parents=True, exist_ok=True)
        (clone / path).write_text("two\n")
        git("add", path, cwd=clone)
    for raw in raw_paths:
        # `raw` is bytes: a name that is not UTF-8 cannot be written through a str path.
        full = os.path.join(os.fsencode(clone), raw)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "wb") as handle:
            handle.write(b"two\n")
    if raw_paths:
        git("add", "-A", cwd=clone)
    git("commit", "-q", "-m", "two", cwd=clone)
    second = git("rev-parse", "HEAD", cwd=clone)
    bin = root / "bin"
    bin.mkdir()
    cargo = bin / "cargo"
    cargo.write_text(
        '#!/bin/sh\necho "$*" >> "$(dirname "$0")/cargo.log"\n'
        '[ ! -e "$(dirname "$0")/fail" ] && [ ! -e "$(dirname "$0")/fail-$1" ]\n'
    )
    cargo.chmod(0o755)
    if remote:
        stdin = f"refs/heads/main {second} refs/heads/main {first}\n"
    else:
        git("update-ref", "refs/remotes/origin/main", first, cwd=clone)
        stdin = f"refs/heads/topic {second} refs/heads/topic {'0' * 40}\n"
    return clone, bin, stdin


def run_the_pre_push_checks(clone, bin, stdin, remote="origin"):
    """Runs the script as a pre-push hook does: the remote's name and URL are its arguments."""
    env = {**os.environ, "PATH": f"{bin}{os.pathsep}{os.environ['PATH']}"}
    args = [remote, f"https://example.invalid/{remote}.git"] if remote else []
    return subprocess.run(
        [str(PRE_PUSH_CHECKS), *args], cwd=clone, env=env, input=stdin, capture_output=True, text=True
    )


def cargo_calls(bin):
    log = bin / "cargo.log"
    return log.read_text().splitlines() if log.exists() else []


def test_a_push_of_rust_runs_fmt_and_clippy_and_a_push_of_only_prose_runs_neither():
    for remote in (True, False):
        with tempfile.TemporaryDirectory() as tmp:
            clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["crates/a/src/lib.rs"], remote)
            done = run_the_pre_push_checks(clone, bin, stdin)
            calls = cargo_calls(bin)
            assert done.returncode == 0, done.stderr
            assert len(calls) == 2 and calls[0].startswith("fmt") and calls[1].startswith("clippy"), calls
        with tempfile.TemporaryDirectory() as tmp:
            clone, bin, stdin = a_push_of(
                Path(tmp).resolve(), ["docs/development/a.md", "agents/b.py", "README.md"], remote
            )
            done = run_the_pre_push_checks(clone, bin, stdin)
            assert done.returncode == 0 and cargo_calls(bin) == [], (done.stderr, cargo_calls(bin))
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["docs/a.md", "Cargo.toml"])
        run_the_pre_push_checks(clone, bin, stdin)
        assert len(cargo_calls(bin)) == 2, "one path outside the prose list runs the checks"
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["docs/a.md"])
        deletion = f"(delete) {'0' * 40} refs/heads/gone {'1' * 40}\n"
        done = run_the_pre_push_checks(clone, bin, deletion)
        assert done.returncode == 0 and cargo_calls(bin) == [], "a deleted ref sends no paths"
        run_the_pre_push_checks(clone, bin, "")
        assert len(cargo_calls(bin)) == 2, "a run with no ref lines checks everything"


def test_a_failing_fmt_or_clippy_makes_the_push_checks_exit_1_and_name_the_script():
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["crates/a/src/lib.rs"])
        (bin / "fail-fmt").write_text("")
        done = run_the_pre_push_checks(clone, bin, stdin)
        assert done.returncode == 1, done.returncode
        assert "pre-push-checks: formatting" in done.stderr, done.stderr
        assert len(cargo_calls(bin)) == 1, "clippy does not run after fmt fails"
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["crates/a/src/lib.rs"])
        (bin / "fail-clippy").write_text("")
        done = run_the_pre_push_checks(clone, bin, stdin)
        assert done.returncode == 1, done.returncode
        assert "pre-push-checks: clippy" in done.stderr, done.stderr
        assert "pre-push-checks: formatting" not in done.stderr, done.stderr
        calls = cargo_calls(bin)
        assert len(calls) == 2 and calls[0].startswith("fmt") and calls[1].startswith("clippy"), calls


def test_a_new_branch_is_measured_against_the_destination_remote_and_runs_the_checks_when_it_is_unnamed():
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["crates/a/src/lib.rs"], remote=False)
        second = stdin.split()[1]
        git("update-ref", "refs/remotes/upstream/main", second, cwd=clone)
        done = run_the_pre_push_checks(clone, bin, stdin, remote="origin")
        assert done.returncode == 0 and len(cargo_calls(bin)) == 2, (
            "a Rust commit another remote tracks is new to the destination",
            cargo_calls(bin),
        )
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["crates/a/src/lib.rs"], remote=False)
        second = stdin.split()[1]
        git("update-ref", "refs/remotes/upstream/main", second, cwd=clone)
        done = run_the_pre_push_checks(clone, bin, stdin, remote="upstream")
        assert done.returncode == 0 and cargo_calls(bin) == [], cargo_calls(bin)
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["docs/a.md"], remote=False)
        done = run_the_pre_push_checks(clone, bin, stdin, remote="")
        assert done.returncode == 0 and len(cargo_calls(bin)) == 2, "no remote name: no baseline"


def test_a_new_branch_scans_a_root_commit_and_what_a_merge_changes():
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["docs/a.md"], remote=False)
        git("checkout", "-q", "--orphan", "fresh", cwd=clone)
        git("rm", "-rfq", ".", cwd=clone)
        (clone / "crates").mkdir()
        (clone / "crates" / "x.rs").write_text("x\n")
        git("add", "crates/x.rs", cwd=clone)
        git("commit", "-q", "-m", "root", cwd=clone)
        root_sha = git("rev-parse", "HEAD", cwd=clone)
        pushed = f"refs/heads/fresh {root_sha} refs/heads/fresh {'0' * 40}\n"
        done = run_the_pre_push_checks(clone, bin, pushed)
        assert done.returncode == 0 and len(cargo_calls(bin)) == 2, ("a root commit", cargo_calls(bin))
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["docs/a.md"], remote=False)
        first = git("rev-parse", "refs/remotes/origin/main", cwd=clone)
        git("checkout", "-q", "-b", "side", first, cwd=clone)
        (clone / "docs").mkdir(exist_ok=True)
        (clone / "docs" / "b.md").write_text("b\n")
        git("add", "docs/b.md", cwd=clone)
        git("commit", "-q", "-m", "side", cwd=clone)
        git("checkout", "-q", "main", cwd=clone)
        git("merge", "-q", "--no-ff", "--no-commit", "side", cwd=clone)
        (clone / "crates").mkdir()
        (clone / "crates" / "evil.rs").write_text("x\n")
        git("add", "crates/evil.rs", cwd=clone)
        git("commit", "-q", "-m", "merge", cwd=clone)
        merged = git("rev-parse", "HEAD", cwd=clone)
        pushed = f"refs/heads/topic {merged} refs/heads/topic {'0' * 40}\n"
        done = run_the_pre_push_checks(clone, bin, pushed)
        assert done.returncode == 0 and len(cargo_calls(bin)) == 2, ("a merge", cargo_calls(bin))
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["docs/a.md"], remote=False)
        pushed = f"refs/heads/topic {'f' * 40} refs/heads/topic {'0' * 40}\n"
        done = run_the_pre_push_checks(clone, bin, pushed)
        assert done.returncode == 0 and len(cargo_calls(bin)) == 2, ("a failed rev-list", cargo_calls(bin))
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), ["docs/a.md"])
        pushed = f"refs/heads/main {'f' * 40} refs/heads/main {stdin.split()[3]}\n"
        done = run_the_pre_push_checks(clone, bin, pushed)
        assert done.returncode == 0 and len(cargo_calls(bin)) == 2, ("a failed diff", cargo_calls(bin))


def test_a_docs_name_that_is_not_utf8_or_holds_a_replacement_character_is_still_prose():
    if not sys.platform.startswith("linux"):
        return  # other file systems refuse or rewrite a name that is not UTF-8
    raws = [b"docs/caf\xe9.md", "docs/caf\ufffd.md".encode()]
    for remote in (True, False):
        with tempfile.TemporaryDirectory() as tmp:
            clone, bin, stdin = a_push_of(Path(tmp).resolve(), [], remote, raw_paths=raws)
            done = run_the_pre_push_checks(clone, bin, stdin)
            assert done.returncode == 0 and cargo_calls(bin) == [], (remote, done.stderr, cargo_calls(bin))
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, stdin = a_push_of(Path(tmp).resolve(), [], True, raw_paths=raws + [b"crates/caf\xe9.rs"])
        run_the_pre_push_checks(clone, bin, stdin)
        assert len(cargo_calls(bin)) == 2, "a Rust file with the same kind of name is not skipped"


def test_a_commit_runs_no_cargo_command_and_the_checks_are_tracked_executable_scripts():
    assert os.access(PRE_PUSH_CHECKS, os.X_OK), "the script is not executable"
    assert os.access(PRE_COMMIT, os.X_OK)
    with tempfile.TemporaryDirectory() as tmp:
        clone, bin, _ = a_push_of(Path(tmp).resolve(), ["crates/a/src/lib.rs"])
        env = {**os.environ, "PATH": f"{bin}{os.pathsep}{os.environ['PATH']}"}
        git("add", ".", cwd=clone)
        done = subprocess.run([str(PRE_COMMIT)], cwd=clone, env=env, capture_output=True, text=True)
        assert done.returncode == 0 and cargo_calls(bin) == [], (done.stderr, cargo_calls(bin))
    assert "cargo" not in "\n".join(
        line for line in PRE_COMMIT.read_text().splitlines() if not line.lstrip().startswith("#")
    )


def main():
    tests = [(name, one) for name, one in globals().items() if name.startswith("test_")]
    for name, one in tests:
        one()
        print(f"  ok    {name[len('test_'):].replace('_', ' ')}")
    print("\npr_worktree selftest passed")


if __name__ == "__main__":
    sys.exit(main())
