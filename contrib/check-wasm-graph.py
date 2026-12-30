#!/usr/bin/env python3
# Copyright (c) 2026 The Brave Authors. All rights reserved.
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this file,
# You can obtain one at https://mozilla.org/MPL/2.0/.

"""Check that the WebAssembly build of the session client links none of the phone's link crates.

The desktop's session client is the Rust client built for `wasm32-unknown-unknown`. It pairs with
no one, so it is built without the client's `link` feature, and the build must not reach the
crates that feature brings in: `bravebot-listener`, `bravebot-core`, `ring`, `rustls` and the C
build tool `cc` that `ring` needs. It must not reach `getrandom` 0.2 either, which is kept in the
workspace only for another crate and whose glue needs a module loader that an ES module has not
got. `getrandom` 0.4 is the one the client uses.

The graph is read with `cargo tree` for the WebAssembly target, for the one package named, and
never together with another package: building two packages together turns on every feature
either of them names, which brings the link crates back.

Usage: check-wasm-graph.py PACKAGE [cargo tree options...]   or   check-wasm-graph.py --selftest

Standard library only, apart from the cargo it runs.
"""

import subprocess
import sys

TARGET = "wasm32-unknown-unknown"
FORBIDDEN = frozenset({"bravebot-listener", "bravebot-core", "ring", "rustls", "cc"})
OLD_GETRANDOM = "0.2"


def packages(tree):
    """The (name, version) of each line of `cargo tree --prefix none` output, which reads
    `name vX.Y.Z (source) [features]` and repeats a package it has shown with `(*)`."""
    found = set()
    for line in tree.splitlines():
        parts = line.split()
        if len(parts) >= 2 and parts[1].startswith("v"):
            found.add((parts[0], parts[1][1:]))
    return found


def violations(found):
    """What `found` holds that the WebAssembly build must not."""
    bad = [f"{name} {version}" for name, version in sorted(found) if name in FORBIDDEN]
    bad += [
        f"{name} {version}"
        for name, version in sorted(found)
        if name == "getrandom" and version.startswith(OLD_GETRANDOM + ".")
    ]
    return bad


def check(package, options):
    tree = subprocess.run(
        [
            "cargo", "tree", "--locked", "--package", package, "--target", TARGET,
            "--edges", "normal,build", "--prefix", "none", *options,
        ],
        check=True, capture_output=True, text=True,
    ).stdout
    found = packages(tree)
    if not found:
        print(f"check-wasm-graph: cargo tree gave no packages for {package}", file=sys.stderr)
        return 1
    bad = violations(found)
    if bad:
        print(
            f"check-wasm-graph: the {TARGET} build of {package} reaches " + ", ".join(bad),
            file=sys.stderr,
        )
        return 1
    print(f"check-wasm-graph: the {TARGET} build of {package} reaches none of the link crates")
    return 0


def selftest():
    clean = (
        "bravebot-session-client v0.26.0 (/work/crates/session-client)\n"
        "bravebot-view-wire v0.26.0 (/work/crates/view-wire)\n"
        "getrandom v0.4.3\njs-sys v0.3.104\nserde v1.0.228\nserde v1.0.228 (*)\n"
    )
    assert violations(packages(clean)) == [], "a clean graph reported a violation"
    for name, version in (
        ("ring", "0.17.14"), ("rustls", "0.23.46"), ("cc", "1.2.0"),
        ("bravebot-listener", "0.26.0"), ("bravebot-core", "0.26.0"), ("getrandom", "0.2.17"),
    ):
        found = packages(clean + f"{name} v{version}\n")
        assert violations(found) == [f"{name} {version}"], f"{name} {version} was not reported"
    assert packages("") == set(), "an empty tree gave packages"
    assert violations({("getrandom", "0.4.3")}) == [], "getrandom 0.4 was reported"
    print("check-wasm-graph: selftest ok")
    return 0


def main(argv):
    if argv == ["--selftest"]:
        return selftest()
    if not argv or argv[0].startswith("-"):
        print(__doc__, file=sys.stderr)
        return 2
    return check(argv[0], argv[1:])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
