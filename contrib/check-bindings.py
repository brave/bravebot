#!/usr/bin/env python3
# Copyright (c) 2026 The Brave Authors. All rights reserved.
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this file,
# You can obtain one at https://mozilla.org/MPL/2.0/.

"""Generate the Kotlin bindings of the phone's session client and check them.

The bindings crate, `bravebot-session-bindings`, links UniFFI's runtime, and UniFFI's generator
under uniffi-bindgen/ reads what that runtime's macros wrote into the built library. The two are in
different lockfiles, so this fails first where they hold different releases of a UniFFI crate. It
then builds the library for this machine, and runs the generator on it with `--metadata-no-deps`
and Cargo offline, so the `cargo metadata` it starts reads only the workspace's own crates and
downloads nothing, as on a runner whose cache lacks another platform's crates. It fails where the
Kotlin it wrote does not declare each object and interface the crate exports, or holds a pattern
known not to compile. Compiling that Kotlin needs a Kotlin compiler and the bindings' JVM
dependencies, which come with the Android app's Gradle build.

Standard library only, apart from the cargo it runs.
"""

import argparse
import os
from pathlib import Path
import re
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parent.parent
CRATE = "bravebot-session-bindings"
LIBRARY = "bravebot_session_bindings"

# What the Kotlin must declare: each object the crate exports as a class, and each interface the
# platform implements.
DECLARED = (
    "class Link", "class Connection", "class SessionHandle", "class Attempt", "class QueuedTask",
    "class PairingFlow", "class Invitation", "interface Transport", "interface Storage",
    "interface Connector", "interface ReadQueue", "interface Signer", "interface LinkListener",
    "interface ViewListener",
)


def uniffi_versions(lock_text):
    """Each UniFFI crate a lockfile holds, with its versions."""
    found = {}
    for package in tomllib.loads(lock_text).get("package", []):
        name = package.get("name", "")
        if name == "uniffi" or name.startswith("uniffi_"):
            found.setdefault(name, set()).add(package.get("version"))
    return found


def mismatches(root_lock, generator_lock):
    """One line for each UniFFI crate both lockfiles hold at different versions, or for a root
    lockfile that holds no `uniffi` at all."""
    root, generator = uniffi_versions(root_lock), uniffi_versions(generator_lock)
    if "uniffi" not in root:
        return ["Cargo.lock holds no uniffi, so the bindings crate does not link UniFFI"]
    return [f"{name} is {sorted(root[name])} in Cargo.lock and {sorted(generator[name])} in "
            "uniffi-bindgen/Cargo.lock"
            for name in sorted(set(root) & set(generator)) if root[name] != generator[name]]


def library_path(target_dir, platform):
    """Where `cargo build` puts the crate's shared library on `platform`."""
    name = {"darwin": f"lib{LIBRARY}.dylib", "win32": f"{LIBRARY}.dll"}.get(
        platform, f"lib{LIBRARY}.so")
    return Path(target_dir) / "debug" / name


# Generated Kotlin that does not compile, each with why. Every class UniFFI generates already has
# `close()`, which frees the Rust object, so an exported method of that name conflicts with it; and
# a field named `message` in an error clashes with the `message` of Kotlin's exceptions, which
# UniFFI overrides for each error.
UNCOMPILABLE = (
    (r"fun `close`\(", "a method named close, which every generated class already has"),
    (r"val `message`", "a field named message, which Kotlin's exceptions already have"),
)


def uncompilable(kotlin):
    """Why each known pattern the Kotlin holds does not compile."""
    return [why for pattern, why in UNCOMPILABLE if re.search(pattern, kotlin)]


def undeclared(kotlin):
    """What `DECLARED` names that the Kotlin does not declare, each matched as a whole name, so
    `class LinkEvent` is not taken for `class Link`."""
    return [name for name in DECLARED if not re.search(rf"\b{re.escape(name)}\b", kotlin)]


def selftest():
    def lock(*packages):
        return "".join(f'[[package]]\nname = "{name}"\nversion = "{version}"\n\n'
                       for name, version in packages)
    cases = (
        ("one release in both", mismatches(
            lock(("uniffi", "0.33.0"), ("uniffi_core", "0.33.0")),
            lock(("uniffi", "0.33.0"), ("uniffi_core", "0.33.0"), ("uniffi_bindgen", "0.33.0"))),
         []),
        ("a crate at another release", mismatches(
            lock(("uniffi", "0.33.0"), ("uniffi_core", "0.33.1")),
            lock(("uniffi", "0.33.0"), ("uniffi_core", "0.33.0"))),
         ["uniffi_core is ['0.33.1'] in Cargo.lock and ['0.33.0'] in uniffi-bindgen/Cargo.lock"]),
        ("no uniffi in the root", mismatches(lock(("serde", "1.0.0")), lock(("uniffi", "0.33.0"))),
         ["Cargo.lock holds no uniffi, so the bindings crate does not link UniFFI"]),
        ("a crate only the generator has", mismatches(
            lock(("uniffi", "0.33.0")), lock(("uniffi", "0.33.0"), ("uniffi_udl", "0.33.0"))), []),
        ("macOS", library_path("t", "darwin"), Path("t/debug/libbravebot_session_bindings.dylib")),
        ("Linux", library_path("t", "linux"), Path("t/debug/libbravebot_session_bindings.so")),
        ("Windows", library_path("t", "win32"), Path("t/debug/bravebot_session_bindings.dll")),
        ("everything declared", undeclared("\n".join(DECLARED)), []),
        ("an interface missing", undeclared("\n".join(DECLARED[:-1])), ["interface ViewListener"]),
        ("clean Kotlin", uncompilable("class Link {\n  override fun close() {}\n}"), []),
        ("an exported close", uncompilable("suspend fun `close`(): kotlin.Boolean"),
         ["a method named close, which every generated class already has"]),
        ("an error's message field", uncompilable("class Rpc(\n  val `message`: kotlin.String"),
         ["a field named message, which Kotlin's exceptions already have"]),
        ("a longer name is not the name", undeclared(
            "\n".join(name for name in DECLARED if name != "class Link") + "\nclass LinkEvent"),
         ["class Link"]),
    )
    failed = 0
    for claim, got, expected in cases:
        if got != expected:
            failed += 1
            print(f"selftest: {claim}, expected {expected!r}, got {got!r}", file=sys.stderr)
    if failed:
        return 1
    print(f"selftest: {len(cases)} checks passed")
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--selftest", action="store_true", help="check the verdicts on known inputs")
    args = ap.parse_args()
    if args.selftest:
        return selftest()
    found = mismatches((ROOT / "Cargo.lock").read_text(encoding="utf-8"),
                       (ROOT / "uniffi-bindgen" / "Cargo.lock").read_text(encoding="utf-8"))
    for line in found:
        print(f"check-bindings: {line}", file=sys.stderr)
    if found:
        print("check-bindings: the generator must be the release of UniFFI the bindings link",
              file=sys.stderr)
        return 1
    subprocess.run(["cargo", "build", "--locked", "-p", CRATE],  # nosemgrep: gitlab.bandit.B603
                   cwd=ROOT, check=True)
    library = library_path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"), sys.platform)
    with tempfile.TemporaryDirectory() as out:
        subprocess.run(  # nosemgrep: gitlab.bandit.B603
            ["cargo", "run", "--quiet", "--manifest-path", "uniffi-bindgen/Cargo.toml", "--locked",
             "--", "generate", "--library", str(library), "--language", "kotlin", "--out-dir", out,
             "--no-format", "--metadata-no-deps"],
            cwd=ROOT, check=True, env=dict(os.environ, CARGO_NET_OFFLINE="true"))
        kotlin = "\n".join(path.read_text(encoding="utf-8") for path in Path(out).rglob("*.kt"))
    missing = undeclared(kotlin)
    for name in missing:
        print(f"check-bindings: the Kotlin does not declare {name}", file=sys.stderr)
    broken = uncompilable(kotlin)
    for why in broken:
        print(f"check-bindings: the Kotlin would not compile: it has {why}", file=sys.stderr)
    if missing or broken:
        return 1
    print(f"check-bindings: the Kotlin declares every object and interface of {CRATE}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
