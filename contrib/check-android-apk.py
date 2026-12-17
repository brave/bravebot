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
library has nothing to search. It fails where a release library is not stripped, since the release
build packages the library the Rust build wrote and the module that strips it must be the one that
packages it. It fails where either APK asks for the INTERNET permission, since the app makes no
connection of its own yet and the content it draws must not be able to cause one. It reads for the
recording's first prompt and not for the transport, whose absence is the client's compile guard.

    check-android-apk.py --debug DEBUG.apk --release RELEASE.apk

Standard library only.
"""

import argparse
import os
import subprocess  # nosemgrep: gitlab.bandit.B404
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


def has_symbol_table(library):
    """Whether an ELF64 little-endian library has a section named `.symtab`, which a stripped one does
    not. Anything else is read as having one, so a library this cannot read is reported."""
    if library[:4] != b"\x7fELF" or library[4:6] != b"\x02\x01" or len(library) < 64:
        return True
    start = int.from_bytes(library[0x28:0x30], "little")
    size = int.from_bytes(library[0x3A:0x3C], "little")
    count = int.from_bytes(library[0x3C:0x3E], "little")
    names = int.from_bytes(library[0x3E:0x40], "little")
    if size < 64 or names >= count or start + count * size > len(library):
        return True

    def header(number):
        return library[start + number * size:start + (number + 1) * size]

    table = header(names)
    begin = int.from_bytes(table[0x18:0x20], "little")
    length = int.from_bytes(table[0x20:0x28], "little")
    if begin + length > len(library):
        return True
    table = library[begin:begin + length]
    for number in range(count):
        at = int.from_bytes(header(number)[0:4], "little")
        end = table.find(b"\0", at)
        if at >= len(table) or end < 0:
            return True
        if table[at:end] == b".symtab":
            return True
    return False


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
    for abi in ABIS:
        name = f"lib/{abi}/{LIBRARY}"
        if name in release and has_symbol_table(release[name]):
            found.append(f"the release APK's {name} is not stripped, so it carries its symbols")
    return found


def elf(sections, names_size=None, bad_name=False, entry_size=64):
    """A minimal ELF64 little-endian file whose section names are `sections`, the first of which is
    taken as the names' own table."""
    import struct
    table = b"\0" + b"\0".join(name.encode() for name in sections) + b"\0"
    offsets, at = [], 1
    for name in sections:
        offsets.append(at)
        at += len(name) + 1
    count = len(sections) + 1
    names = 1 + sections.index(".shstrtab")
    body = bytes(64)
    start = 64 + len(table)
    header = bytearray(body)
    header[0:4] = b"\x7fELF"
    header[4:6] = b"\x02\x01"
    header[0x28:0x30] = struct.pack("<Q", start)
    header[0x3A:0x3C] = struct.pack("<H", entry_size)
    header[0x3C:0x3E] = struct.pack("<H", count)
    header[0x3E:0x40] = struct.pack("<H", names)
    out = bytes(header) + table + bytes(entry_size)
    for number, name in enumerate(sections, 1):
        entry = bytearray(entry_size)
        entry[0:4] = struct.pack("<I", len(table) + 50 if bad_name and number == 1 else offsets[number - 1])
        if name == ".shstrtab":
            entry[0x18:0x20] = struct.pack("<Q", 64)
            entry[0x20:0x28] = struct.pack("<Q", len(table) if names_size is None else names_size)
        out += bytes(entry)
    return out


def patched(data, offset, value):
    """`data` with the two bytes at `offset` set to `value`, little-endian."""
    return data[:offset] + value.to_bytes(2, "little") + data[offset + 2:]


def selftest():
    failures = []
    stripped = elf([".text", ".shstrtab"])
    complete = {f"lib/{abi}/{LIBRARY}": stripped + MARKER for abi in ABIS}
    bare = {f"lib/{abi}/{LIBRARY}": stripped for abi in ABIS}
    cases = (
        ("debug with the recording, release without", problems(complete, bare), []),
        ("release with the recording", problems(complete, complete),
         [f"the release APK's lib/{abi}/{LIBRARY} holds the recorded session" for abi in ABIS]),
        ("debug without the recording", problems(bare, bare),
         [f"the debug APK's lib/{abi}/{LIBRARY} does not hold the recording, so this check could "
          "not tell if the release one did" for abi in ABIS]),
        ("a stripped library", has_symbol_table(elf([".text", ".shstrtab"])), False),
        ("a library with a symbol table", has_symbol_table(elf([".text", ".symtab", ".shstrtab"])), True),
        ("a name in the data is not a section", has_symbol_table(elf([".text", ".shstrtab"]) + b".symtab"), False),
        ("a file that is not an ELF is not shown stripped", has_symbol_table(b"nope"), True),
        ("section headers that run past the file are not shown stripped",
         has_symbol_table(elf([".text", ".shstrtab"])[:-100]), True),
        ("a names table that runs past the file is not shown stripped",
         has_symbol_table(elf([".text", ".shstrtab"], names_size=10**6)), True),
        ("a section named past the names table is not shown stripped",
         has_symbol_table(elf([".text", ".shstrtab"], bad_name=True)), True),
        ("a section header size under 64 is not shown stripped",
         has_symbol_table(elf([".text", ".shstrtab"], entry_size=48)), True),
        ("a names section past the section count is not shown stripped",
         has_symbol_table(patched(patched(elf([".text", ".shstrtab"]), 0x3C, 0), 0x3E, 0)), True),
        ("a name with no end is not shown stripped",
         has_symbol_table(elf([".text", ".shstrtab"], names_size=len(b"\0.text\0.shstrtab\0") - 1)), True),
        ("a release library that is not stripped",
         problems(complete, {**bare, f"lib/{ABIS[0]}/{LIBRARY}": elf([".text", ".symtab", ".shstrtab"])}),
         [f"the release APK's lib/{ABIS[0]}/{LIBRARY} is not stripped, so it carries its symbols"]),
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
    permissions = (
        ("an app with no permission of its own", "package: x\nuses-permission: name='x.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION'\n", False),
        ("an app that asks for the internet", "package: x\nuses-permission: name='android.permission.INTERNET'\n", True),
        ("a permission it only declares in a name", "package: x\npermission: android.permission.INTERNET.x\n", False),
    )
    for claim, dumped, expected in permissions:
        if asks_for_internet(dumped) != expected:
            failures.append(f"{claim}: expected {expected!r}")
    if MARKER.decode() not in RECORDING.read_text(encoding="utf-8"):
        failures.append("the recording no longer holds the marker this check searches for")
    for failure in failures:
        print(f"selftest: {failure}", file=sys.stderr)
    if failures:
        return 1
    print(f"selftest: {len(cases) + 1} checks passed")
    return 0


def asks_for_internet(permissions):
    """Whether the output of `aapt2 dump permissions` holds the INTERNET permission, which lets an
    app make a connection of its own. The app makes none yet, and content it draws must not be able
    to cause one (LAYER-5)."""
    return any(
        line.strip().startswith("uses-permission") and "android.permission.INTERNET" in line
        for line in permissions.splitlines()
    )


def aapt2():
    """The newest aapt2 of the Android SDK's build tools, or None."""
    home = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT") or ""
    found = sorted(
        Path(home).glob("build-tools/*/aapt2") if home else [],
        key=lambda tool: [int(part) if part.isdigit() else 0 for part in tool.parent.name.split(".")],
    )
    return found[-1] if found else None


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
    tool = aapt2()
    for build, apk in (("debug", args.debug), ("release", args.release)):
        if tool is None:
            found.append("aapt2 is not in the Android SDK's build tools, so the permissions of the APKs were not read")
            break
        read = subprocess.run([str(tool), "dump", "permissions", str(apk)], capture_output=True,  # nosemgrep: gitlab.bandit.B603
                              text=True, check=False)
        if read.returncode != 0 or not read.stdout.strip():
            found.append(f"aapt2 could not read the permissions of the {build} APK: {read.stderr.strip()[:120]}")
        elif asks_for_internet(read.stdout):
            found.append(f"the {build} APK asks for the INTERNET permission, and the app makes no connection of its own yet")
    for line in found:
        print(f"check-android-apk: {line}", file=sys.stderr)
    if found:
        return 1
    print("check-android-apk: the release APK holds no recorded session")
    return 0


if __name__ == "__main__":
    sys.exit(main())
