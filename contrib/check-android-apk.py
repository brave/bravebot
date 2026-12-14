#!/usr/bin/env python3
# Copyright (c) 2026 The Brave Authors. All rights reserved.
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this file,
# You can obtain one at https://mozilla.org/MPL/2.0/.

"""Check that a release APK of the Android app holds no recorded session.

The debug build of the app plays a recorded session through the real client with no host (the
`replay` feature of `bravebot-session-client`), and the release build must have no way to. The
client refuses to compile the feature outside a debug build, and this reads the two APKs the
build made to show it held: the debug APK's native library holds the recording, so the check can
find it, and nothing in the release APK does, whether in a library, the code or an asset. It also
fails where either APK lacks the library of an ABI the app is built for, since an APK with no
library has nothing to search. It reads for the recording's first prompt and not for the
transport, whose absence is the client's compile guard.

    check-android-apk.py --debug DEBUG.apk --release RELEASE.apk

Standard library only.
"""

import argparse
from pathlib import Path
import sys
import zipfile

ROOT = Path(__file__).resolve().parent.parent
RECORDING = ROOT / "crates" / "session-client" / "recordings" / "one-turn.json"
LIBRARY = "libbravebot_session_bindings.so"
ABIS = ("arm64-v8a", "x86_64")
# What the recording's first prompt says, which only the recording holds.
MARKER = b"Summarise the release notes page into notes.md"


def contents(apk):
    """The bytes of each file in `apk`, by the path it has there."""
    with zipfile.ZipFile(apk) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def problems(debug, release, marker=MARKER):
    """What is wrong with the two builds, one line each: `debug` and `release` are the files of
    each APK."""
    found = []
    for build, held in (("debug", debug), ("release", release)):
        for abi in ABIS:
            if f"lib/{abi}/{LIBRARY}" not in held:
                found.append(f"the {build} APK has no {LIBRARY} for {abi}")
    for abi in ABIS:
        name = f"lib/{abi}/{LIBRARY}"
        if name in debug and marker not in debug[name]:
            found.append(f"the debug APK's {name} does not hold the recording, so this check "
                         "could not tell if the release one did")
    for name, content in sorted(release.items()):
        if marker in content:
            found.append(f"the release APK's {name} holds the recorded session")
    return found


def selftest():
    failures = []
    complete = {f"lib/{abi}/{LIBRARY}": b"x" + MARKER for abi in ABIS}
    bare = {f"lib/{abi}/{LIBRARY}": b"x" for abi in ABIS}
    cases = (
        ("debug with the recording, release without", problems(complete, bare), []),
        ("release with the recording", problems(complete, complete),
         [f"the release APK's lib/{abi}/{LIBRARY} holds the recorded session" for abi in ABIS]),
        ("debug without the recording", problems(bare, bare),
         [f"the debug APK's lib/{abi}/{LIBRARY} does not hold the recording, so this check could "
          "not tell if the release one did" for abi in ABIS]),
        ("no libraries in release", problems(complete, {}),
         [f"the release APK has no {LIBRARY} for {abi}" for abi in ABIS]),
        ("the recording in an asset of the release APK",
         problems(complete, {**bare, "assets/recording.json": MARKER}),
         ["the release APK's assets/recording.json holds the recorded session"]),
        ("the recording in the code of the release APK",
         problems(complete, {**bare, "classes.dex": b"..." + MARKER}),
         ["the release APK's classes.dex holds the recorded session"]),
    )
    for claim, got, expected in cases:
        if got != expected:
            failures.append(f"{claim}: expected {expected!r}, got {got!r}")
    if MARKER.decode() not in RECORDING.read_text(encoding="utf-8"):
        failures.append("the recording no longer holds the marker this check searches for")
    for failure in failures:
        print(f"selftest: {failure}", file=sys.stderr)
    if failures:
        return 1
    print(f"selftest: {len(cases) + 1} checks passed")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--selftest", action="store_true")
    parser.add_argument("--debug", type=Path)
    parser.add_argument("--release", type=Path)
    args = parser.parse_args()
    if args.selftest:
        return selftest()
    if not (args.debug and args.release):
        parser.error("--debug and --release are both required")
    found = problems(contents(args.debug), contents(args.release))
    for line in found:
        print(f"check-android-apk: {line}", file=sys.stderr)
    if found:
        return 1
    print("check-android-apk: the release APK holds no recorded session")
    return 0


if __name__ == "__main__":
    sys.exit(main())
