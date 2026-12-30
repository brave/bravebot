#!/usr/bin/env python3
# Copyright (c) 2026 The Brave Authors. All rights reserved.
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this file,
# You can obtain one at https://mozilla.org/MPL/2.0/.

"""Check that the WebAssembly generator is the release of `wasm-bindgen` the binding links.

The desktop's session client is the Rust client built for WebAssembly, and `wasm-bindgen`'s
generator under session-wasm-bindgen/ turns the `.wasm` the build writes into the module that loads
it. The two must be the same release: a `.wasm` built against one release's schema is refused by
another's generator. They are in different lockfiles, so this fails where the root Cargo.lock holds
a `wasm-bindgen` release the generator's Cargo.lock does not hold `wasm-bindgen-cli-support` at,
and where the generator's manifest does not pin that release exactly.

It also fails where a crate other than the binding turns on the session client's `raw` feature,
which sends a request of any method and is for the binding's tests alone.

Standard library only.
"""

import argparse
from pathlib import Path
import re
import sys
import tomllib

ROOT = Path(__file__).resolve().parent.parent
GENERATOR = "session-wasm-bindgen"

# The generator crate and the crates it shares a release with: each one both lockfiles hold is the
# same release, since wasm-bindgen's own crates are versioned together.
RELEASED_TOGETHER = (
    "wasm-bindgen", "wasm-bindgen-shared", "wasm-bindgen-macro", "wasm-bindgen-macro-support",
)


def versions(lock_text):
    """Each package of a lockfile with its versions."""
    found = {}
    for package in tomllib.loads(lock_text).get("package", []):
        found.setdefault(package.get("name", ""), set()).add(package.get("version"))
    return found


def mismatches(root_lock, generator_lock, manifest):
    """One line for each way the generator is not the release the root lockfile links."""
    root, generator = versions(root_lock), versions(generator_lock)
    if "wasm-bindgen" not in root:
        return ["Cargo.lock holds no wasm-bindgen, so no crate links the WebAssembly binding"]
    problems = []
    support = generator.get("wasm-bindgen-cli-support")
    if not support:
        problems.append(f"{GENERATOR}/Cargo.lock holds no wasm-bindgen-cli-support")
    elif support != root["wasm-bindgen"]:
        problems.append(
            f"wasm-bindgen is {sorted(root['wasm-bindgen'])} in Cargo.lock and "
            f"wasm-bindgen-cli-support is {sorted(support)} in {GENERATOR}/Cargo.lock"
        )
    for name in RELEASED_TOGETHER:
        if name in root and name in generator and root[name] != generator[name]:
            problems.append(
                f"{name} is {sorted(root[name])} in Cargo.lock and {sorted(generator[name])} in "
                f"{GENERATOR}/Cargo.lock"
            )
    pin = re.search(r'^wasm-bindgen-cli-support\s*=\s*"=([^"]+)"', manifest, re.MULTILINE)
    if not pin:
        problems.append(f"{GENERATOR}/Cargo.toml does not pin wasm-bindgen-cli-support exactly")
    elif support and {pin.group(1)} != support:
        problems.append(
            f"{GENERATOR}/Cargo.toml pins wasm-bindgen-cli-support {pin.group(1)} and its "
            f"lockfile holds {sorted(support)}"
        )
    return problems


def raw_users(manifests):
    """The crates, other than the WebAssembly binding, whose manifest turns on the session client's
    `raw` feature, which sends a request of any method. `manifests` maps a path to its text."""
    users = []
    for path, text in sorted(manifests.items()):
        if path == "crates/session-wasm/Cargo.toml":
            continue
        for line in text.splitlines():
            if "bravebot-session-client" in line and re.search(r'raw', line):
                users.append(path)
                break
    return users


def selftest():
    def lock(*packages):
        return "".join(
            f'[[package]]\nname = "{name}"\nversion = "{version}"\n\n' for name, version in packages
        )

    pinned = 'wasm-bindgen-cli-support = "=0.2.127"\n'
    root = lock(("wasm-bindgen", "0.2.127"), ("wasm-bindgen-shared", "0.2.127"))
    same = lock(
        ("wasm-bindgen-cli-support", "0.2.127"), ("wasm-bindgen-shared", "0.2.127"),
        ("wasm-bindgen", "0.2.127"),
    )
    cases = (
        ("one release in both", mismatches(root, same, pinned), []),
        ("the generator at another release", mismatches(
            root, lock(("wasm-bindgen-cli-support", "0.2.131")), pinned.replace("127", "131")),
         ["wasm-bindgen is ['0.2.127'] in Cargo.lock and wasm-bindgen-cli-support is "
          "['0.2.131'] in session-wasm-bindgen/Cargo.lock"]),
        ("a shared crate at another release", mismatches(
            root, lock(("wasm-bindgen-cli-support", "0.2.127"), ("wasm-bindgen-shared", "0.2.130")),
            pinned),
         ["wasm-bindgen-shared is ['0.2.127'] in Cargo.lock and ['0.2.130'] in "
          "session-wasm-bindgen/Cargo.lock"]),
        ("no wasm-bindgen in the root", mismatches(lock(("serde", "1.0.0")), same, pinned),
         ["Cargo.lock holds no wasm-bindgen, so no crate links the WebAssembly binding"]),
        ("no generator in its lockfile", mismatches(root, lock(("serde", "1.0.0")), pinned),
         ["session-wasm-bindgen/Cargo.lock holds no wasm-bindgen-cli-support"]),
        ("a manifest that does not pin", mismatches(
            root, same, 'wasm-bindgen-cli-support = "0.2"\n'),
         ["session-wasm-bindgen/Cargo.toml does not pin wasm-bindgen-cli-support exactly"]),
        ("a pin that differs from the lockfile", mismatches(
            root, same, 'wasm-bindgen-cli-support = "=0.2.126"\n'),
         ["session-wasm-bindgen/Cargo.toml pins wasm-bindgen-cli-support 0.2.126 and its "
          "lockfile holds ['0.2.127']"]),
    )
    plain = 'bravebot-session-client = { path = "../session-client" }\n'
    binding = 'bravebot-session-client = { path = "../session-client", default-features = false, features = ["raw"] }\n'
    cases += (
        ("the binding turns raw on", raw_users({"crates/session-wasm/Cargo.toml": binding}), []),
        ("a crate that does not", raw_users({"crates/session-bindings/Cargo.toml": plain}), []),
        ("a crate that does", raw_users({"crates/session-bindings/Cargo.toml": binding}),
         ["crates/session-bindings/Cargo.toml"]),
        ("a forwarding feature", raw_users({"crates/a/Cargo.toml": 'raw = ["bravebot-session-client/raw"]\n'}),
         ["crates/a/Cargo.toml"]),
        ("another crate's raw", raw_users({"crates/a/Cargo.toml": 'serde = { features = ["raw"] }\n'}), []),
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
    found = mismatches(
        (ROOT / "Cargo.lock").read_text(encoding="utf-8"),
        (ROOT / GENERATOR / "Cargo.lock").read_text(encoding="utf-8"),
        (ROOT / GENERATOR / "Cargo.toml").read_text(encoding="utf-8"),
    )
    manifests = {
        str(path.relative_to(ROOT)): path.read_text(encoding="utf-8")
        for path in (ROOT / "crates").glob("*/Cargo.toml")
    }
    for path in raw_users(manifests):
        found.append(f"{path} turns on the session client's raw feature, which only the WebAssembly binding may")
    for line in found:
        print(f"check-session-wasm: {line}", file=sys.stderr)
    if found:
        print(
            "check-session-wasm: the generator must be the release of wasm-bindgen the binding links",
            file=sys.stderr,
        )
        return 1
    print("check-session-wasm: the generator is the release of wasm-bindgen the root lockfile holds")
    return 0


if __name__ == "__main__":
    sys.exit(main())
