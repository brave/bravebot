#!/usr/bin/env python3
# Copyright (c) 2026 The Brave Authors. All rights reserved.
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this file,
# You can obtain one at https://mozilla.org/MPL/2.0/.

"""Check the libraries the Android app ships against known advisories and a licence list.

The application's Gradle lockfile names every library a build resolves for it, and the
configurations each is resolved for. The libraries the release app ships are the ones its `releaseRuntimeClasspath`
holds in the app's lockfile, which includes the libraries of the modules it depends on, and this
checks those and no others:

- each has a line in apps/android/licences.txt, with a licence in ALLOWED, and that file lists no
  library the app does not ship;
- OSV-Scanner, at the release named here and checked against the checksum named here, finds no
  advisory against any of them.

The rest of the lockfile is the Android Gradle plugin's own tools, whose versions the plugin
chooses and which never reach the app. They are scanned too and fail the check the same way, since
a scanner of the lockfile reports them whether or not they ship. Where the plugin's choice has
an advisory, the root `build.gradle.kts` names the fixed version for that tool.

    check-android-deps.py [--osv-scanner PATH]
    check-android-deps.py --selftest

Standard library only, apart from the scanner it runs and downloads.
"""

import argparse
import hashlib
import os
from pathlib import Path
import platform
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import tempfile
import urllib.request

ROOT = Path(__file__).resolve().parent.parent
ANDROID = ROOT / "apps" / "android"
# The application's lockfile, whose release runtime classpath holds every library the app ships,
# those of the modules it depends on included, and whose lint-tool entries are the same in both
# Android modules. It is the only lockfile, so the Kotlin plugin's own tool libraries that only :core
# resolves are pinned by checksum and not scanned; they never ship.
LOCKFILE = ANDROID / "app" / "gradle.lockfile"
LOCKFILES = [LOCKFILE]
LICENCES = ANDROID / "licences.txt"
# The configuration that holds what the release app ships.
SHIPPED = "releaseRuntimeClasspath"
# The licences a shipped library may be under, as SPDX identifiers.
ALLOWED = frozenset({"Apache-2.0", "MIT", "BSD-2-Clause", "BSD-3-Clause"})

SCANNER_VERSION = "v2.7.1"
# The checksum of each scanner binary of that release, from its published SHA256SUMS.
SCANNER_SHA256 = {
    "darwin_amd64": "b8420d5485ba792626315f1bf9a5a2046e971d38eea75bf9090c38852dbc3b1b",
    "darwin_arm64": "b22c02877a811c8f78956e8643efa554932b7378f590d13f8e97d4e9448a29f3",
    "linux_amd64": "fb7dab19a8bd9bbe5c3189f09d4b7ee1820c9553a23bac202648a56efd2f6ee8",
    "linux_arm64": "983d22fbad9724514e3fcc6acc83b5fa64c5ffa6b0d9f510028f22c1b223ff81",
}
SCANNER_DIRECTORY = Path.home() / ".cache" / "bravebot-osv"


def parse_lockfile(text):
    """Each locked library as `(group:artifact, version, configurations)`."""
    found = []
    for line in text.splitlines():
        line = line.strip()
        if not line or line.startswith("#") or line.startswith("empty="):
            continue
        coordinate, _, configurations = line.partition("=")
        group, artifact, version = coordinate.split(":")
        found.append((f"{group}:{artifact}", version, set(configurations.split(","))))
    return found


def shipped(libraries):
    """The libraries the release app ships, as `(name, version)`."""
    return sorted((name, version) for name, version, configurations in libraries
                  if SHIPPED in configurations)


def parse_licences(text):
    """`group:artifact` to licence, and the lines that are not one of those."""
    licences, bad = {}, []
    for number, line in enumerate(text.splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split()
        if len(parts) != 2 or parts[0].count(":") != 1:
            bad.append(f"licences.txt:{number}: `{line}` is not `group:artifact licence`")
        else:
            licences[parts[0]] = parts[1]
    return licences, bad


def licence_problems(libraries, licences):
    """What is wrong with the licence list for what the app ships."""
    names = {name for name, _ in libraries}
    found = [f"{name} ships and has no line in licences.txt" for name in sorted(names - set(licences))]
    found += [f"licences.txt lists {name}, which the release app does not ship"
              for name in sorted(set(licences) - names)]
    found += [f"{name} is under {licence}, which is not an allowed licence"
              for name, licence in sorted(licences.items())
              if name in names and licence not in ALLOWED]
    return found


def shipped_lockfile(libraries):
    """A lockfile of the shipped libraries alone, for the scanner."""
    return "".join(f"{name}:{version}={SHIPPED}\n" for name, version in libraries)


def scanner_platform(system, machine):
    arch = {"x86_64": "amd64", "AMD64": "amd64", "arm64": "arm64", "aarch64": "arm64"}.get(machine)
    kind = {"Darwin": "darwin", "Linux": "linux"}.get(system)
    if not arch or not kind or f"{kind}_{arch}" not in SCANNER_SHA256:
        raise SystemExit(f"check-android-deps: no scanner is pinned for {system} on {machine}")
    return f"{kind}_{arch}"


def ensure_scanner():
    """The pinned scanner binary, downloaded once and checked against its checksum."""
    which = scanner_platform(platform.system(), platform.machine())
    binary = SCANNER_DIRECTORY / f"osv-scanner-{SCANNER_VERSION}-{which}"
    if binary.exists() and hashlib.sha256(binary.read_bytes()).hexdigest() == SCANNER_SHA256[which]:
        return binary
    url = ("https://github.com/google/osv-scanner/releases/download/"
           f"{SCANNER_VERSION}/osv-scanner_{which}")
    print(f"check-android-deps: downloading {url}", file=sys.stderr)
    with urllib.request.urlopen(url, timeout=120) as response:  # nosemgrep: dynamic-urllib-use-detected
        content = response.read()
    if hashlib.sha256(content).hexdigest() != SCANNER_SHA256[which]:
        raise SystemExit(f"check-android-deps: the scanner downloaded from {url} does not match its checksum")
    SCANNER_DIRECTORY.mkdir(parents=True, exist_ok=True)
    binary.write_bytes(content)
    binary.chmod(0o755)
    return binary


def scan(scanner, lockfile_text, name):
    """Runs the scanner over `lockfile_text`, which it reads as a Gradle lockfile; its exit
    status and what it printed."""
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "gradle.lockfile"
        path.write_text(lockfile_text, encoding="utf-8")
        done = subprocess.run(  # nosemgrep: gitlab.bandit.B603
            [str(scanner), "scan", "source", "-L", str(path)], capture_output=True, text=True,
            check=False)
    output = done.stdout + done.stderr
    return done.returncode, output.replace(str(path), name).replace(str(path).lstrip("/"), name)


def selftest():
    failures = []
    lock = ("# header\n"
            "a.b:one:1.0=releaseRuntimeClasspath,debugRuntimeClasspath\n"
            "c.d:tool:2.0=androidLintTool\n"
            "empty=androidApis\n")
    libraries = parse_lockfile(lock)
    cases = (
        ("shipped is the release runtime", shipped(libraries), [("a.b:one", "1.0")]),
        ("a library with no licence line", licence_problems(shipped(libraries), {}),
         ["a.b:one ships and has no line in licences.txt"]),
        ("a licence line for a library not shipped",
         licence_problems(shipped(libraries), {"a.b:one": "MIT", "x:y": "MIT"}),
         ["licences.txt lists x:y, which the release app does not ship"]),
        ("a licence not allowed", licence_problems(shipped(libraries), {"a.b:one": "GPL-3.0-only"}),
         ["a.b:one is under GPL-3.0-only, which is not an allowed licence"]),
        ("an allowed licence", licence_problems(shipped(libraries), {"a.b:one": "Apache-2.0"}), []),
        ("a bad licence line", parse_licences("a.b:one\n")[1],
         ["licences.txt:1: `a.b:one` is not `group:artifact licence`"]),
        ("the lockfile for the scanner", shipped_lockfile(shipped(libraries)),
         "a.b:one:1.0=releaseRuntimeClasspath\n"),
        ("macOS on ARM", scanner_platform("Darwin", "arm64"), "darwin_arm64"),
        ("Linux on x86", scanner_platform("Linux", "x86_64"), "linux_amd64"),
    )
    for claim, got, expected in cases:
        if got != expected:
            failures.append(f"{claim}: expected {expected!r}, got {got!r}")
    held = sorted(path.relative_to(ANDROID).as_posix() for path in ANDROID.rglob("gradle.lockfile")
                  if not {"build", ".gradle"} & set(path.relative_to(ANDROID).parts))
    if held != ["app/gradle.lockfile"]:
        failures.append(f"a lockfile is not the application's, which is the only one read: {held!r}")
    real = shipped(parse_lockfile(LOCKFILE.read_text(encoding="utf-8")))
    if not real:
        failures.append("the app's lockfile has no shipped library")
    for failure in failures:
        print(f"selftest: {failure}", file=sys.stderr)
    if failures:
        return 1
    print(f"selftest: {len(cases) + 1} checks passed")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--selftest", action="store_true")
    parser.add_argument("--osv-scanner", type=Path, help="a scanner to use, in place of the pinned one")
    args = parser.parse_args()
    if args.selftest:
        return selftest()
    libraries = parse_lockfile(LOCKFILE.read_text(encoding="utf-8"))
    ships = shipped(libraries)
    licences, bad = parse_licences(LICENCES.read_text(encoding="utf-8"))
    found = bad + licence_problems(ships, licences)
    for line in found:
        print(f"check-android-deps: {line}", file=sys.stderr)
    scanner = args.osv_scanner or ensure_scanner()
    status, output = scan(scanner, shipped_lockfile(ships), "the shipped libraries")
    if status != 0:
        found.append("the scanner found an advisory against a library the app ships, or failed")
        print(output, file=sys.stderr)
    every = "".join(path.read_text(encoding="utf-8") for path in LOCKFILES)
    status, output = scan(scanner, every, "apps/android/app/gradle.lockfile")
    if status != 0:
        found.append("the scanner found an advisory against a library the application resolves, or failed")
        print(output, file=sys.stderr)
    if found:
        return 1
    print(f"check-android-deps: the {len(ships)} libraries the release app ships are listed, "
          "allowed, and nothing the build resolves has an advisory")
    return 0


if __name__ == "__main__":
    sys.exit(main())
