#!/usr/bin/env python3
# Copyright (c) 2026 The Brave Authors. All rights reserved.
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this file,
# You can obtain one at https://mozilla.org/MPL/2.0/.

"""Check the crates the phone apps link for each phone target this machine can build.

A crate that is pure Rust is checked for every target on any machine, since `cargo check` needs
only each target's standard library. A crate whose build compiles C, as `ring` does, needs the
target's C compiler: Apple's SDK for the iOS targets, which only macOS has, and the Android NDK's
clang for the Android targets, found from `ANDROID_NDK_HOME`, `ANDROID_NDK_ROOT` or
`ANDROID_NDK_LATEST_HOME`. Those crates are checked for the targets the machine has, and the
targets left out are named, so `make check-all-local` passes on a machine with neither.

`MOBILE_REQUIRED` names targets a run must check. A CI runner names the targets it is there for, so
a runner that lost its NDK or its SDK fails rather than passing on the targets it skipped.
"""

import os
from pathlib import Path
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import unittest

# The lowest Android the app runs on is 12, API level 31, and the NDK names its clang after it.
ANDROID_API = 31
NDK_VARIABLES = ("ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "ANDROID_NDK_LATEST_HOME")


def ndk_roots(environment):
    """The NDKs the environment names that exist, in the order of NDK_VARIABLES."""
    return [Path(value) for name in NDK_VARIABLES
            if (value := environment.get(name)) and Path(value).is_dir()]


def ios_sdk_present(sdk):
    """Whether Xcode's SDK named `sdk` is installed, which the Command Line Tools alone lack."""
    try:
        found = subprocess.run(["xcrun", "--sdk", sdk, "--show-sdk-path"],  # nosemgrep: gitlab.bandit.B603
                               capture_output=True, check=False)
    except OSError:
        return False
    return found.returncode == 0


def native_environment(target, platform, ndks, ios_sdk=ios_sdk_present):
    """The variables that point `target`'s C compiler at a tool this machine has, or None where it
    has none: Apple's SDK on macOS for an iOS target, the NDK's clang for an Android one."""
    if target.endswith(("-apple-ios", "-apple-ios-sim")):
        sdk = "iphonesimulator" if target.endswith("-sim") else "iphoneos"
        return {} if platform == "Darwin" and ios_sdk(sdk) else None
    if target.endswith("-linux-android"):
        host = "darwin-x86_64" if platform == "Darwin" else "linux-x86_64"
        # The first NDK that has the clang for the app's lowest Android, so an old one named first
        # does not hide a newer one named after it.
        for ndk in ndks:
            tools = ndk / "toolchains" / "llvm" / "prebuilt" / host / "bin"
            clang = tools / f"{target}{ANDROID_API}-clang"
            if clang.exists():
                underscored = target.replace("-", "_")
                return {f"CC_{underscored}": str(clang), f"AR_{underscored}": str(tools / "llvm-ar")}
        return None
    return None


def plan(targets, pure, native, platform, ndks, ios_sdk=ios_sdk_present):
    """The checks to run, as (environment, arguments), and the targets the native crates skip."""
    checks, skipped = [], []
    for target in targets:
        if pure:
            checks.append(({}, crates_check(pure, target)))
        if not native:
            continue
        environment = native_environment(target, platform, ndks, ios_sdk)
        if environment is None:
            skipped.append(target)
        else:
            checks.append((environment, crates_check(native, target)))
    return checks, skipped


def crates_check(crates, target):
    arguments = ["cargo", "check", "--locked"]
    for crate in crates:
        arguments += ["-p", crate]
    return arguments + ["--target", target]


def parse(arguments):
    """`TARGET... --pure CRATE... --native CRATE...`"""
    groups = {"targets": [], "--pure": [], "--native": []}
    current = "targets"
    for argument in arguments:
        if argument in groups:
            current = argument
        else:
            groups[current].append(argument)
    return groups["targets"], groups["--pure"], groups["--native"]


def main(arguments, environment, platform=None):
    targets, pure, native = parse(arguments)
    platform = platform or os.uname().sysname
    checks, skipped = plan(targets, pure, native, platform, ndk_roots(environment))
    for extra, command in checks:
        run = dict(environment, RUSTFLAGS="-D warnings", **extra)
        if subprocess.run(command, env=run, check=False).returncode != 0:  # nosemgrep: gitlab.bandit.B603
            return 1
    if skipped:
        print("check-mobile: no C compiler here for "
              + ", ".join(skipped) + f"; {', '.join(native)} not checked for them")
    required = environment.get("MOBILE_REQUIRED", "").split()
    missed = [target for target in required if target in skipped or target not in targets]
    if missed:
        print("check-mobile: this run must check " + ", ".join(missed)
              + " and has no C compiler for them, or is not given them to check",
              file=sys.stderr)
        return 1
    return 0


class Plan(unittest.TestCase):
    TARGETS = ["aarch64-linux-android", "x86_64-linux-android", "aarch64-apple-ios",
               "aarch64-apple-ios-sim"]

    def ndk(self, directory, platform):
        host = "darwin-x86_64" if platform == "Darwin" else "linux-x86_64"
        tools = directory / "toolchains" / "llvm" / "prebuilt" / host / "bin"
        tools.mkdir(parents=True)
        for target in ("aarch64-linux-android", "x86_64-linux-android"):
            (tools / f"{target}{ANDROID_API}-clang").touch()
        return directory

    def test_pure_crates_are_checked_for_every_target_on_a_machine_with_neither(self):
        checks, skipped = plan(self.TARGETS, ["pure"], ["native"], "Linux", [])
        self.assertEqual([command[-1] for _, command in checks], self.TARGETS)
        self.assertTrue(all("pure" in command for _, command in checks))
        self.assertEqual(skipped, self.TARGETS)

    def test_ios_is_checked_on_macos_and_android_where_the_ndk_is(self):
        import tempfile
        with tempfile.TemporaryDirectory() as temp:
            ndk = self.ndk(Path(temp), "Linux")
            checks, skipped = plan(self.TARGETS, [], ["native"], "Linux", [ndk])
            self.assertEqual(skipped, ["aarch64-apple-ios", "aarch64-apple-ios-sim"])
            environment, command = checks[0]
            self.assertEqual(command[-1], "aarch64-linux-android")
            self.assertTrue(environment["CC_aarch64_linux_android"].endswith(
                "linux-x86_64/bin/aarch64-linux-android31-clang"))
            self.assertTrue(environment["AR_aarch64_linux_android"].endswith("llvm-ar"))
        checks, skipped = plan(self.TARGETS, [], ["native"], "Darwin", [], lambda sdk: True)
        self.assertEqual(skipped, ["aarch64-linux-android", "x86_64-linux-android"])
        self.assertEqual([command[-1] for _, command in checks],
                         ["aarch64-apple-ios", "aarch64-apple-ios-sim"])

    def test_an_ndk_without_the_clang_for_the_app_s_android_gives_way_to_one_with_it(self):
        import tempfile
        with tempfile.TemporaryDirectory() as old, tempfile.TemporaryDirectory() as new:
            _, skipped = plan(["aarch64-linux-android"], [], ["native"], "Linux", [Path(old)])
            self.assertEqual(skipped, ["aarch64-linux-android"])
            ndk = self.ndk(Path(new), "Linux")
            checks, skipped = plan(["aarch64-linux-android"], [], ["native"], "Linux",
                                   [Path(old), ndk])
            self.assertEqual(skipped, [])
            self.assertTrue(checks[0][0]["CC_aarch64_linux_android"].startswith(str(ndk)))

    def test_a_mac_without_xcode_s_sdk_checks_no_ios_target(self):
        asked = []
        _, skipped = plan(self.TARGETS[2:], [], ["native"], "Darwin", [],
                          lambda sdk: asked.append(sdk) or False)
        self.assertEqual(skipped, ["aarch64-apple-ios", "aarch64-apple-ios-sim"])
        self.assertEqual(asked, ["iphoneos", "iphonesimulator"])

    def test_a_required_target_that_was_skipped_fails_the_run(self):
        for platform, target in (("Linux", "aarch64-apple-ios"), ("Darwin", "x86_64-linux-android")):
            with self.subTest(platform=platform):
                required = {"MOBILE_REQUIRED": target}
                self.assertEqual(main([target, "--native", "native"], required, platform), 1)
                self.assertEqual(main([target, "--native", "native"], {}, platform), 0)
        # A target the run must check that is not among the targets to check fails it too.
        self.assertEqual(main([], {"MOBILE_REQUIRED": "aarch64-apple-ios"}, "Darwin"), 1)

    def test_the_arguments_are_read_as_targets_then_pure_then_native_crates(self):
        self.assertEqual(parse(["a", "b", "--pure", "p", "--native", "n", "m"]),
                         (["a", "b"], ["p"], ["n", "m"]))


if __name__ == "__main__":
    if sys.argv[1:] == ["--selftest"]:
        sys.argv[1:] = []
        unittest.main()
    sys.exit(main(sys.argv[1:], os.environ))
