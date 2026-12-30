#!/usr/bin/env python3
"""Check that the aggregate reaches its gates and preserves their failures."""

import io
import os
from pathlib import Path
import shutil
import sys
import tarfile
# These tests run fixed local commands with argument lists.
import subprocess  # nosemgrep: gitlab.bandit.B404
import tempfile
import unittest


ROOT = Path(__file__).resolve().parent.parent
GATES = (
    "check-scripts", "check", "check-spec", "check-security", "check-locales", "check-versions",
    "check-narration", "check-docs", "check-npm", "check-deps", "check-msrv", "check-windows",
    "check-linux", "check-ui", "check-agent-client", "check-session-wasm", "check-sdk", "check-mobile",
    "check-reviewdog",
)


class CheckTargets(unittest.TestCase):
    """Replace expensive tools, but execute the repository's actual Make recipes."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        shutil.copy(ROOT / "Makefile", self.root)
        shutil.copy(ROOT / "Cargo.toml", self.root)
        (self.root / "ui/scripts").mkdir(parents=True)
        shutil.copy(ROOT / "ui/scripts/build-session-wasm.sh", self.root / "ui/scripts")
        (self.root / "ui/scripts/fixture.test.mjs").touch()
        (self.root / "extension/tests").mkdir(parents=True)
        (self.root / "extension/tests/fixture.test.mjs").touch()
        (self.root / "extension-trusted/tests").mkdir(parents=True)
        (self.root / "extension-trusted/tests/fixture.test.mjs").touch()
        (self.root / "packages/agent-client/test-fixtures/scenarios").mkdir(parents=True)
        (self.root / "packages/agent-client/test-fixtures/scenarios/fixture.json").touch()
        (self.root / "packages/sdk/tests").mkdir(parents=True)
        (self.root / "packages/sdk/tests/fixture.test.ts").touch()
        (self.root / "packages/sdk-python/tests").mkdir(parents=True)
        (self.root / "packages/sdk-python/tests/test_fixture.py").touch()
        (self.root / "npm/tests").mkdir(parents=True)
        (self.root / "npm/tests/fixture.test.mjs").touch()
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.log = self.root / "calls"
        # Where the build of the WebAssembly client writes is the machine's own when these are set,
        # and the tests expect the paths of the temporary tree.
        self.env = dict({name: value for name, value in os.environ.items()
                         if name not in ("CARGO_TARGET_DIR", "SESSION_WASM_OUT")},
                        PATH=str(self.bin) + os.pathsep + os.environ["PATH"],
                        CALL_LOG=str(self.log), CWD_LOG=str(self.root / "cwds"), FAIL_COMMAND="", TEST_PLATFORM="Darwin")
        for name in ("pnpm", "node", "xvfb-run", "python3", "cargo", "rustup"):
            tool = self.bin / name
            tool.write_text('#!/bin/sh\ncommand="$(basename "$0") $*"\n'
                            'printf "%s\\n" "$command" >> "$CALL_LOG"\n'
                            '[ "$(basename "$0")" != xvfb-run ] || printf "%s\\n" "$(basename "$PWD")" >> "$CWD_LOG"\n'
                            'if [ "$command" = "pnpm --dir ui run build" ]; then\n'
                            '  [ "$BRAVEBOT_BUILD_UNCONFIGURED" = 1 ] || exit 9\nfi\n'
                            '[ "$command" != "$FAIL_COMMAND" ]\n')
            tool.chmod(0o755)
        platform = self.bin / "uname"
        platform.write_text('#!/bin/sh\nprintf "%s\\n" "$TEST_PLATFORM"\n')
        platform.chmod(0o755)

    def run_make(self, *args, **env):
        self.log.write_text("")
        (self.root / "cwds").write_text("")
        return subprocess.run(["make", "--no-print-directory", *args], cwd=self.root,
                              env=dict(self.env, **env), capture_output=True, text=True, timeout=20)

    def test_check_profiles_run_only_their_promised_gates_and_preserve_failures(self):
        """The local suite must cover host checks without invoking Docker."""
        gates = set(GATES)
        local = gates - {"check-msrv", "check-windows", "check-linux"}
        overrides = self.root / "profiles.mk"
        # Empty these inherited prerequisites so only the selected gates are recorded.
        overrides.write_text("\n".join(
            f'{gate}:\n\t@echo {gate} >> "$$CALL_LOG"\n\t@test "$$FAIL_COMMAND" != {gate}\n'
            for gate in sorted(gates)
        ) + '\ncheck-ui-build check-extension check-all-selftest check-reviewdog-selftest'
          ' check-rebase-selftest'
          ' check-affected-selftest check-peer-advisories-selftest check-peer-features-selftest check-pr-fix-selftest check-pr-worktree-selftest check-release-preflight-selftest check-package-manifests-selftest'
          ' check-maintenance-selftest check-profile-selftest check-session-review-selftest check-log-review-selftest check-lint-increase-selftest'
          ' check-implement-issues-selftest check-review-ready-selftest check-clean-branches-selftest'
          ' check-verus-contracts-selftest check-verus-contracts-ledger'
          ' check-token-bench-selftest check-stale-eval-selftest check-verus-weakened-selftest check-drive-tui-selftest check-sign-mac-app-selftest'
          ' check-sign-windows-app-selftest:\n\t@true\n')
        for target, expected in (("check-all-local", local), ("check-all", gates)):
            for failing in ("", *sorted(expected)):
                with self.subTest(target=target, failing=failing):
                    result = self.run_make("-k", "-f", "Makefile", "-f", "profiles.mk", target,
                                           FAIL_COMMAND=failing)
                    self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                    self.assertCountEqual(self.log.read_text().splitlines(), expected)

    def test_script_checks_run_every_selftest_and_preserve_failures(self):
        """The CI entry point must cover every suite and fail when any fails."""
        commands = ["python3 contrib/check-all-selftest.py",
                    "python3 contrib/check-reviewdog-selftest.py",
                    "python3 agents/skills/rebase/selftest.py",
                    "python3 contrib/affected-checks.py --selftest",
                    "python3 agents/skills/peer-advisories/selftest.py",
                    "python3 agents/skills/peer-features/selftest.py",
                    "python3 agents/skills/pr-fix/selftest.py",
                    "python3 agents/pr_worktree_selftest.py",
                    "python3 contrib/release-preflight.py --selftest",
                    "python3 contrib/package-manifests.py --selftest",
                    "python3 agents/skills/maintenance/selftest.py",
                    "python3 agents/skills/profile/selftest.py",
                    "python3 agents/skills/session-review/selftest.py",
                    "python3 agents/skills/log-review/selftest.py",
                    "python3 contrib/check-lint-increase.py --selftest",
                    "python3 agents/skills/implement-issues/selftest.py",
                    "python3 contrib/review-ready-selftest.py",
                    "python3 agents/skills/clean-branches-and-worktrees/selftest.py",
                    "python3 contrib/check-verus-contracts.py --selftest",
                    "python3 contrib/check-verus-contracts.py",
                    "python3 contrib/check-verus-weakened.py --selftest",
                    "python3 contrib/drive-tui-selftest.py",
                    "python3 contrib/sign-mac-app-selftest.py",
                    "python3 contrib/sign-windows-app-selftest.py",
                    "python3 contrib/token-bench/bench.py --selftest",
                    "python3 contrib/stale-agents-md-eval-selftest.py"]
        for failing in ("", *commands):
            with self.subTest(failing=failing):
                result = self.run_make("-k", "check-scripts", FAIL_COMMAND=failing)
                self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                self.assertCountEqual(self.log.read_text().splitlines(), commands)

    def affected_classifier(self):
        """A python3 that answers for the classifier with $AFFECTED and logs like the others."""
        python = self.bin / "python3"
        python.write_text('#!/bin/sh\ncommand="python3 $*"\n'
                          'printf "%s\\n" "$command" >> "$CALL_LOG"\n'
                          'case "$1 $2" in "contrib/affected-checks.py --containers") '
                          'printf "%s\\n" "$AFFECTED_CONTAINERS";;\n'
                          '  contrib/affected-checks.py*) printf "%s\\n" "$AFFECTED";; esac\n'
                          '[ "$command" != "$FAIL_COMMAND" ]\n')
        python.chmod(0o755)

    def test_affected_runs_only_what_the_classifier_names_and_fails_with_it(self):
        """A classifier that fails or names nothing must fail the gate, not run make's default
        goal, and a gate it names must fail the target when it fails, without stopping the rest."""
        self.affected_classifier()
        classify = "python3 contrib/affected-checks.py"
        locales = ["python3 contrib/check-locales.py --selftest", "python3 contrib/check-locales.py"]
        versions = ["python3 contrib/check-versions.py --selftest", "python3 contrib/check-versions.py"]
        for affected, failing, expected in (
            ("check-locales", "", [classify, *locales]),
            ("check-locales", locales[0], [classify, locales[0]]),
            ("check-locales check-versions", locales[0], [classify, locales[0], *versions]),
            ("check-locales", classify, [classify]),
            ("", "", [classify]),
        ):
            with self.subTest(affected=affected, failing=failing):
                result = self.run_make("check-affected", AFFECTED=affected, FAIL_COMMAND=failing)
                self.assertEqual(result.returncode != 0, bool(failing) or not affected,
                                 result.stdout + result.stderr)
                self.assertEqual(self.log.read_text().splitlines(), expected)

    def test_affected_containers_run_none_when_none_are_named(self):
        """No container gate needed is a pass, and a failed classifier is not."""
        self.affected_classifier()
        classify = "python3 contrib/affected-checks.py --containers"
        for failing in ("", classify):
            with self.subTest(failing=failing):
                result = self.run_make("check-affected-containers", AFFECTED_CONTAINERS="",
                                       FAIL_COMMAND=failing)
                self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                self.assertEqual(self.log.read_text().splitlines(), [classify])

    def test_scan_targets_run_only_the_scanner_selftest_and_stop_if_it_fails(self):
        """A scan needs its own selftest, and must not run after that selftest fails."""
        scanner = self.root / "contrib/check-reviewdog.sh"
        scanner.parent.mkdir()
        scanner.write_text('#!/bin/sh\nprintf "scan %s\\n" "$*" >> "$CALL_LOG"\n')
        scanner.chmod(0o755)
        command = "python3 contrib/check-reviewdog-selftest.py"
        for target, arguments, base in (("check-reviewdog", "", ""),
                                        ("check-reviewdog", "--base v1.0", "v1.0"),
                                        ("check-reviewdog-full", "--full", "")):
            for failing in ("", command):
                with self.subTest(target=target, base=base, failing=failing):
                    result = self.run_make(target, FAIL_COMMAND=failing, BASE=base)
                    self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                    expected = [command] if failing else [command, f"scan {arguments}"]
                    self.assertEqual(self.log.read_text().splitlines(), expected)

    def test_ui_stops_at_each_failed_build_stage_and_reports_walkthrough_failures(self):
        """An app that cannot build or complete its walkthrough must fail the UI gate, and so must
        the extension's tests, which the UI gate runs first."""
        root = self.root.resolve()
        wasm = ["rustup target add wasm32-unknown-unknown",
                "cargo build --release --locked -p bravebot-session-wasm --target wasm32-unknown-unknown",
                "cargo run --quiet --manifest-path session-wasm-bindgen/Cargo.toml --locked -- "
                f"{root}/target/wasm32-unknown-unknown/release/bravebot_session_wasm.wasm {root}/dist/session-wasm"]
        commands = ["node --test --test-timeout=120000 extension/tests/fixture.test.mjs "
                    "extension-trusted/tests/fixture.test.mjs",
                    "pnpm --dir ui install --frozen-lockfile", *wasm, "pnpm --dir ui run typecheck",
                    "pnpm --dir ui run build", "node --test scripts/fixture.test.mjs",
                    "node scripts/drive-manual-walkthrough.mjs", "node scripts/drive-reports.mjs"]
        for failing in ("", *commands):
            with self.subTest(failing=failing):
                result = self.run_make("check-ui", FAIL_COMMAND=failing)
                self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                expected = commands[:commands.index(failing) + 1] if failing else commands
                self.assertEqual(self.log.read_text().splitlines(), expected)

    def test_the_client_gate_builds_the_bridge_before_its_tests_and_preserves_each_failure(self):
        """The client's tests drive a built bravebot-rpc and bravebot-host and never build them, so
        a bridge that fails to build must stop the gate before they run. The client calls the Rust
        client through its WebAssembly build, which is built first and which they load."""
        root = self.root.resolve()
        commands = ["rustup target add wasm32-unknown-unknown",
                    "cargo build --release --locked -p bravebot-session-wasm --target wasm32-unknown-unknown",
                    "cargo run --quiet --manifest-path session-wasm-bindgen/Cargo.toml --locked -- "
                    f"{root}/target/wasm32-unknown-unknown/release/bravebot_session_wasm.wasm {root}/dist/session-wasm",
                    "cargo build -p bravebot-ui-bridge --bin bravebot-rpc --bin bravebot-host",
                    "pnpm --dir packages/agent-client install --frozen-lockfile --ignore-scripts",
                    "pnpm --dir packages/agent-client run check"]
        for failing in ("", *commands):
            with self.subTest(failing=failing):
                result = self.run_make("check-agent-client", FAIL_COMMAND=failing)
                self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                expected = commands[:commands.index(failing) + 1] if failing else commands
                self.assertEqual(self.log.read_text().splitlines(), expected)

    def test_the_sdk_gate_builds_the_binary_before_its_tests_and_preserves_each_failure(self):
        """The SDK's tests run a built bravebot and never build it, so a binary that fails to build
        must stop the gate before they run, and the tests are given the path Cargo reports for the
        binary it built, whatever target directory Cargo is configured to use."""
        commands = ["cargo build -p bravebot-cli --bin bravebot",
                    "pnpm --dir packages/sdk install --frozen-lockfile --ignore-scripts",
                    "node packages/sdk/scripts/built-binary.mjs",
                    "pnpm --dir packages/sdk run check",
                    "python3 -B -m unittest discover -t packages/sdk-python -s packages/sdk-python/tests"]
        python = self.bin / "python3"
        python.write_text('#!/bin/sh\ncommand="$(basename "$0") $*"\n'
                          'printf "%s\\n" "$command" >> "$CALL_LOG"\n'
                          'printf "%s\\n" "$BRAVEBOT_BIN" > "$HANDED_PYTHON"\n'
                          '[ "$command" != "$FAIL_COMMAND" ]\n')
        python.chmod(0o755)
        node = self.bin / "node"
        node.write_text('#!/bin/sh\ncommand="$(basename "$0") $*"\n'
                        'printf "%s\\n" "$command" >> "$CALL_LOG"\n'
                        '[ "$command" = "node packages/sdk/scripts/built-binary.mjs" ] && '
                        'printf "%s\\n" "$REPORTED_BINARY"\n'
                        '[ "$command" != "$FAIL_COMMAND" ]\n')
        pnpm = self.bin / "pnpm"
        pnpm.write_text('#!/bin/sh\ncommand="$(basename "$0") $*"\n'
                        'printf "%s\\n" "$command" >> "$CALL_LOG"\n'
                        'if [ "$command" = "pnpm --dir packages/sdk run check" ]; then\n'
                        '  printf "%s\\n" "$BRAVEBOT_BIN" > "$HANDED_BINARY"\nfi\n'
                        '[ "$command" != "$FAIL_COMMAND" ]\n')
        node.chmod(0o755)
        pnpm.chmod(0o755)
        handed = self.root / "handed"
        handed_python = self.root / "handed-python"
        for failing in ("", *commands):
            with self.subTest(failing=failing):
                handed.write_text("")
                handed_python.write_text("")
                result = self.run_make("check-sdk", FAIL_COMMAND=failing,
                                       REPORTED_BINARY="/elsewhere/target/debug/bravebot",
                                       HANDED_BINARY=str(handed), HANDED_PYTHON=str(handed_python))
                self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                expected = commands[:commands.index(failing) + 1] if failing else commands
                self.assertEqual(self.log.read_text().splitlines(), expected)
                if not failing:
                    self.assertEqual(handed.read_text().strip(), "/elsewhere/target/debug/bravebot")
                    self.assertEqual(handed_python.read_text().strip(), "/elsewhere/target/debug/bravebot")

    def test_an_sdk_binary_path_that_cannot_be_found_stops_the_gate_before_its_tests(self):
        """A failure to report the built binary must not run the tests against a default path."""
        failing = "node packages/sdk/scripts/built-binary.mjs"
        node = self.bin / "node"
        node.write_text('#!/bin/sh\nprintf "%s\\n" "node $*" >> "$CALL_LOG"\nexit 1\n')
        node.chmod(0o755)
        result = self.run_make("check-sdk")
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn("pnpm --dir packages/sdk run check", self.log.read_text().splitlines())
        self.assertIn(failing, self.log.read_text().splitlines())

    def test_sdk_tests_that_are_no_longer_there_fail_the_gate(self):
        """A tests directory emptied or renamed must not leave the gate green on nothing."""
        for tests in ("packages/sdk/tests/fixture.test.ts", "packages/sdk-python/tests/test_fixture.py"):
            with self.subTest(missing=tests):
                (self.root / tests).unlink()
                result = self.run_make("check-sdk")
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(self.log.read_text().splitlines(), [])
                (self.root / tests).touch()

    def test_the_mobile_gate_tests_its_script_then_checks_every_phone_target_and_stops_at_a_failure(self):
        """The script that decides which targets this machine can check is tested before it runs,
        UniFFI's generator is formatted, linted and run after it, and a step that fails must fail
        the gate and stop the steps after it."""
        targets = ["aarch64-linux-android", "x86_64-linux-android", "aarch64-apple-ios",
                   "aarch64-apple-ios-sim"]
        commands = ["python3 contrib/check-mobile.py --selftest",
                    "rustup target add " + " ".join(targets),
                    "python3 contrib/check-mobile.py " + " ".join(targets)
                    + " --pure bravebot-view-wire bravebot-session-presenter"
                    + " --native bravebot-session-client"
                    + " bravebot-session-bindings",
                    "python3 contrib/check-fuzz-lints.py --fuzz uniffi-bindgen/Cargo.toml",
                    "cargo fmt --manifest-path uniffi-bindgen/Cargo.toml -- --check",
                    "cargo clippy --manifest-path uniffi-bindgen/Cargo.toml --locked -- -D warnings",
                    "cargo run --quiet --manifest-path uniffi-bindgen/Cargo.toml --locked -- --help",
                    "python3 contrib/check-bindings.py --selftest",
                    "python3 contrib/check-bindings.py"]
        for failing in ("", *commands):
            with self.subTest(failing=failing):
                result = self.run_make("check-mobile", FAIL_COMMAND=failing)
                self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                expected = commands[:commands.index(failing) + 1] if failing else commands
                self.assertEqual(self.log.read_text().splitlines(), expected)

    def test_client_scenarios_that_are_no_longer_there_fail_the_gate(self):
        """A scenario directory emptied or renamed must not leave the gate green on nothing."""
        (self.root / "packages/agent-client/test-fixtures/scenarios/fixture.json").unlink()
        result = self.run_make("check-agent-client")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.log.read_text().splitlines(), [])

    def test_extension_tests_that_are_no_longer_there_fail_the_gate(self):
        """`node --test` given a pattern matching nothing passes having run nothing, for either
        extension's directory."""
        for directory in ("extension", "extension-trusted"):
            with self.subTest(directory=directory):
                (self.root / directory / "tests/fixture.test.mjs").unlink()
                result = self.run_make("check-extension")
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(self.log.read_text().splitlines(), [])
                (self.root / directory / "tests/fixture.test.mjs").touch()

    def test_linux_walkthrough_uses_a_virtual_display_and_preserves_its_failure(self):
        """The headless CI route must not hide an Electron failure, and a failed walkthrough stops
        it before the reports drive."""
        commands = ["xvfb-run -a node scripts/drive-manual-walkthrough.mjs",
                    "xvfb-run -a node scripts/drive-reports.mjs"]
        for failing in ("", *commands):
            with self.subTest(failing=failing):
                result = self.run_make("check-ui-walkthrough", TEST_PLATFORM="Linux", FAIL_COMMAND=failing)
                self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                expected = commands[:commands.index(failing) + 1] if failing else commands
                self.assertEqual(self.log.read_text().splitlines(), expected)

    def test_the_packaged_app_check_packages_the_app_and_runs_under_a_display_only_on_linux(self):
        """The packaged app is started by a script that needs a display on Linux and nothing more
        on the other systems, after the app is packaged from the build the install made."""
        commands = ["pnpm --dir ui install --frozen-lockfile", "pnpm run package"]
        for platform, check in (("Linux", "xvfb-run -a node scripts/check-packaged-host-client.mjs"),
                                ("Darwin", "node scripts/check-packaged-host-client.mjs")):
            for failing in ("", *commands, check):
                with self.subTest(platform=platform, failing=failing):
                    result = self.run_make("check-ui-packaged", TEST_PLATFORM=platform, FAIL_COMMAND=failing)
                    self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                    expected = [*commands, check]
                    expected = expected[:expected.index(failing) + 1] if failing else expected
                    self.assertEqual(self.log.read_text().splitlines(), expected)

    def test_a_release_refuses_module_copies_that_differ_between_architectures_before_it_builds(self):
        """The desktop of each platform ships one WebAssembly session client. Copies made for the two
        architectures that are not the same bytes are refused before the app is built, whichever of
        the module and its loader differs, and identical copies go on to the build."""
        names = ("bravebot_session_wasm_bg.wasm", "bravebot_session_wasm.js",
                 "bravebot_session_wasm.d.ts", "bravebot_session_wasm_bg.wasm.d.ts")
        for differing in (None, *names):
            with self.subTest(differing=differing):
                dist = self.root / "dist"
                shutil.rmtree(dist, ignore_errors=True)
                dist.mkdir()
                for arch in ("arm64", "amd64"):
                    for tool in ("bravebot-rpc", "bravebot-ui-files", "bravebot-acp"):
                        (dist / f"{tool}-linux-{arch}").write_text("tool")
                    copy = dist / f"session-wasm-linux-{arch}"
                    copy.mkdir()
                    for name in names:
                        (copy / name).write_text("same" if name != differing or arch == "arm64" else "other")
                result = self.run_make("app-bundles-linux")
                calls = self.log.read_text().splitlines()
                if differing is None:
                    self.assertTrue(any(call.startswith("pnpm install") for call in calls), result.stderr)
                    self.assertTrue((dist / "session-wasm" / names[0]).exists())
                else:
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(f"{differing} in dist/session-wasm-linux-amd64 is not the one in dist/session-wasm-linux-arm64", result.stderr)
                    self.assertEqual(calls, [], "nothing was built after the refusal")

    def test_linux_drivers_run_under_a_virtual_display_in_order_and_preserve_their_failure(self):
        """CI has no desktop display, so the two drivers that seed the bridge run under a virtual
        display, from `ui/` where their scripts are. A failed project-actions driver must be reported
        as that failure, which the open-loops driver would hide by running after it and passing."""
        commands = ["xvfb-run -a node scripts/drive-project-actions.mjs",
                    "xvfb-run -a node scripts/drive-open-loops.mjs"]
        for failing in ("", *commands):
            with self.subTest(failing=failing):
                result = self.run_make("check-ui-linux-drivers", FAIL_COMMAND=failing)
                self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                expected = commands[:commands.index(failing) + 1] if failing else commands
                self.assertEqual(self.log.read_text().splitlines(), expected)
                self.assertEqual((self.root / "cwds").read_text().splitlines(), ["ui"] * len(expected))

    def test_the_installer_test_precedes_the_lockfile_checks_and_each_failure_stops_the_gate(self):
        """Every project's lockfile gets the same gate, and the installer test and the lint's own
        cases must run before a lockfile is read."""
        commands = ["node --test npm/tests/fixture.test.mjs",
                    "python3 contrib/check-pnpm-lockfiles.py --selftest",
                    "pnpm --dir ui install --frozen-lockfile --lockfile-only",
                    "pnpm --dir docs/website install --frozen-lockfile --lockfile-only",
                    "pnpm --dir packages/agent-client install --frozen-lockfile --lockfile-only",
                    "pnpm --dir packages/sdk install --frozen-lockfile --lockfile-only",
                    "python3 contrib/check-pnpm-lockfiles.py"]
        for failing in ("", *commands):
            with self.subTest(failing=failing):
                result = self.run_make("check-npm", FAIL_COMMAND=failing)
                self.assertEqual(result.returncode != 0, bool(failing), result.stderr)
                expected = commands[:commands.index(failing) + 1] if failing else commands
                self.assertEqual(self.log.read_text().splitlines(), expected)

    def test_an_installer_test_that_is_no_longer_there_fails_the_gate(self):
        """`node --test` given a pattern matching nothing exits 0 having run nothing, so a pin
        renamed out of npm/tests would leave the gate green with the clause unheld."""
        (self.root / "npm/tests/fixture.test.mjs").unlink()
        result = self.run_make("check-npm")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(self.log.read_text().splitlines(), [])

    def test_check_build_discards_baked_credentials_without_changing_development_builds(self):
        """The walkthrough's unconfigured-service case must not call a developer's account."""
        script = self.root / "ui/scripts/build-bridge.sh"
        shutil.copy(ROOT / "ui/scripts/build-bridge.sh", script)
        (self.root / ".envrc").touch()
        cargo = self.bin / "cargo"
        cargo.write_text('#!/bin/sh\n'
                         'if [ "$BRAVEBOT_BUILD_UNCONFIGURED" = 1 ]; then\n'
                         '  [ -z "$SERVICES_KEY_AICHAT$BRAVE_SERVICES_KEY_ID$BRAVE_AI_CHAT_ENDPOINT$BRAVE_AI_CHAT_PREMIUM_ENDPOINT$BRAVEBOT_DEFAULT_MODEL$BACKTRACE_SUBMIT_URL" ] || exit 7\n'
                         '  [ "$BRAVEBOT_ALLOW_UNCONFIGURED_BUILD" = 1 ]\n'
                         'else\n  [ "$SERVICES_KEY_AICHAT" = fixture-key ]\nfi\n')
        cargo.chmod(0o755)
        direnv = self.bin / "direnv"
        direnv.write_text('#!/bin/sh\nexit 8\n')
        direnv.chmod(0o755)
        for unconfigured in ("0", "1"):
            with self.subTest(unconfigured=unconfigured):
                result = subprocess.run(["bash", str(script)], cwd=self.root,
                    env=dict(self.env, BRAVEBOT_BUILD_UNCONFIGURED=unconfigured,
                             SERVICES_KEY_AICHAT="fixture-key", BRAVE_SERVICES_KEY_ID="fixture-id",
                             BRAVE_AI_CHAT_ENDPOINT="https://example.invalid",
                             BRAVE_AI_CHAT_PREMIUM_ENDPOINT="https://example.invalid",
                             BRAVEBOT_DEFAULT_MODEL="fixture-model",
                             BACKTRACE_SUBMIT_URL="https://fixture.invalid/universe/token/json"),
                    capture_output=True, text=True, timeout=20)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_container_source_includes_edits_but_excludes_ignored_local_state(self):
        """Containers need current source, not build output, credentials or other worktrees."""
        source = self.root / "source"
        source.mkdir()
        subprocess.run(["git", "init", "-q", str(source)], check=True)
        (source / ".gitignore").write_text("target/\n.worktrees/\n.envrc\n")
        (source / "edited.rs").write_text("old\n")
        (source / "deleted.rs").touch()
        subprocess.run(["git", "-C", str(source), "add", "."], check=True)
        (source / "edited.rs").write_text("current\n")
        (source / "deleted.rs").unlink()
        (source / "new.rs").write_text("new\n")
        (source / "staged.rs").write_text("staged\n")
        subprocess.run(["git", "-C", str(source), "add", "staged.rs"], check=True)
        for name in ("target/output", ".worktrees/other/Makefile", ".envrc"):
            path = source / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("excluded\n")
        result = subprocess.run([sys.executable, str(ROOT / "contrib/check-source.py")],
                                cwd=source, capture_output=True, check=True)
        with tarfile.open(fileobj=io.BytesIO(result.stdout)) as archive:
            self.assertEqual(set(archive.getnames()), {".gitignore", "edited.rs", "new.rs", "staged.rs"})
            self.assertEqual(archive.extractfile("edited.rs").read(), b"current\n")

    def test_container_checks_preserve_source_archive_failures(self):
        """A container must not pass when its source could not be copied."""
        docker = self.bin / "docker"
        docker.write_text('#!/bin/sh\ncat >/dev/null\nexit 0\n')
        docker.chmod(0o755)
        for target in ("check-msrv", "check-windows", "check-linux"):
            for failing in ("", "python3 contrib/check-source.py"):
                with self.subTest(target=target, failing=failing):
                    result = self.run_make(target, FAIL_COMMAND=failing)
                    self.assertEqual(result.returncode != 0, bool(failing), result.stderr)


if __name__ == "__main__":
    unittest.main()
