#!/usr/bin/env python3
# Copyright (c) 2026 The Brave Authors. All rights reserved.
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this file,
# You can obtain one at https://mozilla.org/MPL/2.0/.

"""The Rust half of the Android app's Gradle build.

Gradle runs one subcommand for each thing it needs from the workspace, so the build holds no Rust
logic of its own and each step can be run and tested without Gradle:

    bindings --build-type T --out DIR   the Kotlin the session client is called through, written
                                        from a host build with that build type's features
    library --abi ABI --build-type T --out DIR
                                        the client's shared library for one Android ABI
    resources --out DIR                 the phone's words as Android string resources
    messages --out DIR                  the Kotlin that names the resource of each phone message

The library is built with the linker of NDK NDK_VERSION, found in the SDK at ANDROID_HOME or
ANDROID_SDK_ROOT, or at ANDROID_NDK_ROOT or ANDROID_NDK_HOME when that is the same version, and no
other NDK is used. A debug library carries the replay transport, which plays a recorded session
with no host; a release library cannot, because the crate refuses to compile with it outside a
debug build. The Kotlin is written from a host build with the same features as the library the app
carries, so a debug app can call what only a debug library exports, and a release app's Kotlin names
nothing its library lacks.

Standard library only, apart from the cargo it runs.
"""

import argparse
import os
from pathlib import Path
import platform
import shutil
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
CRATE = "bravebot-session-bindings"
LIBRARY = "bravebot_session_bindings"
# The NDK the app is built with, which the Gradle build of the app and of the library pins too.
NDK_VERSION = "27.1.12297006"
# The lowest Android release the app runs on (Android 12), which the NDK's linker is told.
MIN_SDK = 31
# The Rust target each Android ABI is built for.
TARGETS = {"arm64-v8a": "aarch64-linux-android", "x86_64": "x86_64-linux-android"}


def library_name(platform_name):
    """The file `cargo build` makes of the bindings crate on a host platform."""
    return {"darwin": f"lib{LIBRARY}.dylib", "win32": f"{LIBRARY}.dll"}.get(
        platform_name, f"lib{LIBRARY}.so")


def ndk_revision(directory):
    """The version an NDK directory says it is, or None."""
    try:
        text = (directory / "source.properties").read_text(encoding="utf-8")
    except OSError:
        return None
    for line in text.splitlines():
        key, _, value = line.partition("=")
        if key.strip() == "Pkg.Revision":
            return value.strip()
    return None


def ndk_root(environ):
    """The directory of NDK `NDK_VERSION`, or why there is none. An NDK of another version is not
    used, since the linker would then differ between machines with no change in this tree."""
    candidates = [Path(environ[name]) / "ndk" / NDK_VERSION
                  for name in ("ANDROID_HOME", "ANDROID_SDK_ROOT") if environ.get(name)]
    candidates += [Path(environ[name]) for name in ("ANDROID_NDK_ROOT", "ANDROID_NDK_HOME")
                   if environ.get(name)]
    for candidate in candidates:
        if ndk_revision(candidate) == NDK_VERSION:
            return candidate
    raise SystemExit(
        f"android-rust: NDK {NDK_VERSION} not found, in the SDK or in ANDROID_NDK_ROOT. Install "
        "it with the SDK manager.")


def host_tag(system, machine):
    """The directory of the NDK's prebuilt toolchain for this machine."""
    if system == "Darwin":
        return "darwin-x86_64"
    if system == "Linux" and machine in ("x86_64", "AMD64"):
        return "linux-x86_64"
    raise SystemExit(f"android-rust: the NDK has no toolchain for {system} on {machine}")


def cargo_environment(abi, ndk, tag):
    """What cargo needs to link `abi`'s target with the NDK, as environment variables."""
    target = TARGETS[abi]
    bin_dir = ndk / "toolchains" / "llvm" / "prebuilt" / tag / "bin"
    clang = bin_dir / f"{target}{MIN_SDK}-clang"
    upper = target.upper().replace("-", "_")
    return {
        # The page size Android 15 devices may use; a library linked for 4 KB pages does not load
        # on one that uses 16 KB.
        f"CARGO_TARGET_{upper}_RUSTFLAGS": "-C link-arg=-Wl,-z,max-page-size=16384",
        f"CARGO_TARGET_{upper}_LINKER": str(clang),
        f"CC_{target.replace('-', '_')}": str(clang),
        f"AR_{target.replace('-', '_')}": str(bin_dir / "llvm-ar"),
    }


def run(command, **kwargs):
    print("android-rust:", " ".join(str(part) for part in command), file=sys.stderr)
    subprocess.run(command, cwd=ROOT, check=True, **kwargs)  # nosemgrep: gitlab.bandit.B603


def target_directory():
    """Where cargo writes, as an absolute path. A relative CARGO_TARGET_DIR is cargo's to resolve
    against the directory it runs in, which is ROOT here and not Gradle's."""
    return (ROOT / os.environ.get("CARGO_TARGET_DIR", "target")).resolve()


def bindings(profile, out):
    """Builds the bindings crate for this machine, with the replay feature for a debug app, and
    has UniFFI's generator write its Kotlin. Each profile builds in a target directory of its own,
    so the two can run at once without one reading the library the other has just written."""
    command = ["cargo", "build", "--locked", "-p", CRATE]
    if profile == "debug":
        command += ["--features", "replay"]
    host_target = target_directory() / f"android-bindings-{profile}"
    run(command, env=dict(os.environ, CARGO_TARGET_DIR=str(host_target)))
    library_file = host_target / "debug" / library_name(sys.platform)
    # The generator is built with the network, since it depends on crates the root workspace does
    # not, and run without, so that the `cargo metadata` it starts reads only this workspace.
    generator = ["cargo", "run", "--quiet", "--manifest-path", "uniffi-bindgen/Cargo.toml",
                 "--locked"]
    run(["cargo", "build", "--quiet", "--manifest-path", "uniffi-bindgen/Cargo.toml", "--locked"])
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    run(generator + ["--", "generate", "--library", str(library_file), "--language", "kotlin",
                     "--out-dir", str(out), "--no-format", "--metadata-no-deps"],
        env=dict(os.environ, CARGO_NET_OFFLINE="true"))


def library(abi, profile, out):
    """Builds the client's shared library for `abi` and copies it to OUT/ABI/."""
    if "RUSTFLAGS" in os.environ or "CARGO_ENCODED_RUSTFLAGS" in os.environ:
        raise SystemExit(
            "android-rust: RUSTFLAGS is set, and cargo would use it in place of the flags this "
            "build gives each Android target, including the 16 KB page size. Unset it.")
    ndk = ndk_root(os.environ)
    environment = dict(os.environ, CARGO_TARGET_DIR=str(target_directory()), **cargo_environment(
        abi, ndk, host_tag(platform.system(), platform.machine())))
    command = ["cargo", "build", "--locked", "-p", CRATE, "--target", TARGETS[abi]]
    if profile == "release":
        command.append("--release")
    else:
        command += ["--features", "replay"]
    run(command, env=environment)
    built = target_directory() / TARGETS[abi] / profile / f"lib{LIBRARY}.so"
    destination = out / abi
    destination.mkdir(parents=True, exist_ok=True)
    shutil.copy2(built, destination / built.name)


def resources(what, out):
    """Writes the phone's messages under OUT: as Android string resources, or as the Kotlin that
    names the resource of each."""
    out.mkdir(parents=True, exist_ok=True)
    run(["cargo", "run", "--quiet", "--locked", "-p", "bravebot-i18n", "--bin",
         "write_phone_resources", "--", "res" if what == "resources" else "kotlin", str(out)])


def selftest():
    failures = []

    def expect(claim, got, expected):
        if got != expected:
            failures.append(f"{claim}: expected {expected!r}, got {got!r}")

    ndk = Path("/ndk")
    arm = cargo_environment("arm64-v8a", ndk, "darwin-x86_64")
    expect("arm linker", arm["CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"],
           "/ndk/toolchains/llvm/prebuilt/darwin-x86_64/bin/aarch64-linux-android31-clang")
    expect("arm cc", arm["CC_aarch64_linux_android"], arm["CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"])
    expect("arm ar", arm["AR_aarch64_linux_android"],
           "/ndk/toolchains/llvm/prebuilt/darwin-x86_64/bin/llvm-ar")
    x86 = cargo_environment("x86_64", ndk, "linux-x86_64")
    expect("x86 linker", x86["CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER"],
           "/ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/x86_64-linux-android31-clang")
    expect("arm page size", arm["CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS"],
           "-C link-arg=-Wl,-z,max-page-size=16384")
    expect("macOS tag", host_tag("Darwin", "arm64"), "darwin-x86_64")
    expect("Linux tag", host_tag("Linux", "x86_64"), "linux-x86_64")
    expect("macOS library", library_name("darwin"), f"lib{LIBRARY}.dylib")
    expect("Linux library", library_name("linux"), f"lib{LIBRARY}.so")
    with tempfile.TemporaryDirectory() as scratch:
        sdk = Path(scratch)
        pinned = sdk / "ndk" / NDK_VERSION
        newer = sdk / "newer"
        for directory, revision in ((pinned, NDK_VERSION), (newer, "28.0.1")):
            directory.mkdir(parents=True)
            (directory / "source.properties").write_text(f"Pkg.Revision = {revision}\n")
        expect("the SDK's pinned NDK", ndk_root({"ANDROID_HOME": str(sdk)}), pinned)
        expect("an environment NDK of the same version",
               ndk_root({"ANDROID_NDK_ROOT": str(pinned)}), pinned)
        expect("the pinned NDK beats an environment one",
               ndk_root({"ANDROID_HOME": str(sdk), "ANDROID_NDK_ROOT": str(newer)}), pinned)
        for claim, environment in (("only a newer NDK", {"ANDROID_NDK_ROOT": str(newer)}),
                                   ("no NDK", {})):
            try:
                ndk_root(environment)
                failures.append(f"{claim} was accepted")
            except SystemExit:
                pass
    try:
        host_tag("Linux", "aarch64")
        failures.append("an unsupported host was accepted")
    except SystemExit:
        pass
    for failure in failures:
        print(f"selftest: {failure}", file=sys.stderr)
    if failures:
        return 1
    print("selftest: passed")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--selftest", action="store_true", help="check the pure functions")
    commands = parser.add_subparsers(dest="command")
    generated = commands.add_parser("bindings")
    generated.add_argument("--build-type", dest="profile", choices=("debug", "release"), required=True)
    generated.add_argument("--out", type=Path, required=True)
    built = commands.add_parser("library")
    built.add_argument("--abi", choices=sorted(TARGETS), required=True)
    built.add_argument("--build-type", dest="profile", choices=("debug", "release"), required=True)
    built.add_argument("--out", type=Path, required=True)
    commands.add_parser("resources").add_argument("--out", type=Path, required=True)
    commands.add_parser("messages").add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.selftest:
        return selftest()
    if args.command == "bindings":
        bindings(args.profile, args.out)
    elif args.command == "library":
        library(args.abi, args.profile, args.out)
    elif args.command in ("resources", "messages"):
        resources(args.command, args.out)
    else:
        parser.print_help()
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
