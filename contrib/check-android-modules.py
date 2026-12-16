#!/usr/bin/env python3
# Copyright (c) 2026 The Brave Authors. All rights reserved.
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this file,
# You can obtain one at https://mozilla.org/MPL/2.0/.

"""Check the shape of the Android app's modules.

The app is split so that the code that calls Android is kept out of the code that does not:

- `:core` is plain Kotlin for the JVM, so no Android class is on its classpath and an `android.`
  import in it fails to compile. This also reads its sources for one and its build file for an
  Android plugin, so the rule is written down where a person looks for it.
- `:session` is an Android library that holds what comes from Rust.
- `:app` is the application, and it is the only module that applies the application plugin.
- No module depends on `:app`, and `:core` depends on no other module.

    check-android-modules.py
    check-android-modules.py --selftest

Standard library only.
"""

import argparse
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent.parent
ANDROID = ROOT / "apps" / "android"

APPLICATION = ("libs.plugins.android.application", "com.android.application")
ANDROID_PLUGINS = ("libs.plugins.android.", "com.android.")
PROJECT_DEPENDENCY = re.compile(r"""project\(\s*(?:path\s*=\s*)?["'](:[\w:-]+)["']""")
MODULE = re.compile(r"""["'](:[\w:-]+)["']""")
ANDROID_IMPORT = re.compile(r"^\s*import\s+(android|androidx)\.", re.M)


def modules(settings_text):
    """The modules `settings.gradle.kts` includes."""
    found = []
    for line in re.findall(r"include\(([^)]*)\)", settings_text):
        found += MODULE.findall(line)
    return found


def problems(settings_text, builds, sources):
    """What is wrong with the modules, one line each. `builds` maps a module to its build file's
    text and `sources` maps a module to the text of each of its Kotlin files, by path."""
    found = []
    names = modules(settings_text)
    for required in (":app", ":core"):
        if required not in names:
            found.append(f"{required} is not included, and the rules of this check are written about it")
    for name in names:
        if name not in builds:
            found.append(f"{name} is included and has no build file")
    for name, text in builds.items():
        dependencies = PROJECT_DEPENDENCY.findall(text)
        if ":app" in dependencies:
            found.append(f"{name} depends on :app, which only the build of the application may")
        if name == ":core":
            if dependencies:
                found.append(f":core depends on {', '.join(dependencies)}, and it may depend on no module")
            for plugin in ANDROID_PLUGINS:
                if plugin in text:
                    found.append(f":core applies an Android plugin ({plugin}...), and it is plain Kotlin")
        if any(plugin in text for plugin in APPLICATION) and name != ":app":
            found.append(f"{name} applies the application plugin, which only :app may")
    for path, text in sorted(sources.get(":core", {}).items()):
        if ANDROID_IMPORT.search(text):
            found.append(f"{path} imports Android, and :core is plain Kotlin")
    return found


def read(android=ANDROID):
    settings = (android / "settings.gradle.kts").read_text(encoding="utf-8")
    builds, sources = {}, {}
    for name in modules(settings):
        directory = android.joinpath(*name[1:].split(":"))
        build = directory / "build.gradle.kts"
        if build.exists():
            builds[name] = build.read_text(encoding="utf-8")
        sources[name] = {str(path.relative_to(android)): path.read_text(encoding="utf-8")
                         for path in directory.rglob("*.kt")
                         if path.relative_to(directory).parts[0] != "build"}
    return settings, builds, sources


def selftest():
    failures = []
    settings = 'include(":app", ":core", ":session")'
    builds = {
        ":app": "alias(libs.plugins.android.application)\nimplementation(project(\":core\"))",
        ":core": "alias(libs.plugins.kotlin.jvm)",
        ":session": "alias(libs.plugins.android.library)\nimplementation(project(\":core\"))",
    }
    clean = {":core": {"core/A.kt": "package x\nimport java.util.List\n"}}
    cases = (
        ("a clean layout", problems(settings, builds, clean), []),
        ("core importing android", problems(settings, builds, {":core": {"core/A.kt": "import android.os.Bundle\n"}}),
         ["core/A.kt imports Android, and :core is plain Kotlin"]),
        ("core importing androidx", problems(settings, builds, {":core": {"core/A.kt": "  import androidx.compose.ui.Modifier\n"}}),
         ["core/A.kt imports Android, and :core is plain Kotlin"]),
        ("a comment naming android is not an import",
         problems(settings, builds, {":core": {"core/A.kt": "// import android.os.Bundle is not allowed\n"}}), []),
        ("core with an Android plugin",
         problems(settings, {**builds, ":core": "alias(libs.plugins.android.library)"}, clean),
         [":core applies an Android plugin (libs.plugins.android....), and it is plain Kotlin"]),
        ("core depending on a module",
         problems(settings, {**builds, ":core": 'implementation(project(":session"))'}, clean),
         [":core depends on :session, and it may depend on no module"]),
        ("a module depending on the app",
         problems(settings, {**builds, ":session": 'implementation(project(":app"))'}, clean),
         [":session depends on :app, which only the build of the application may"]),
        ("a second application",
         problems(settings, {**builds, ":session": "alias(libs.plugins.android.application)"}, clean),
         [":session applies the application plugin, which only :app may"]),
        ("a second application by its id",
         problems(settings, {**builds, ":session": 'id("com.android.application")'}, clean),
         [":session applies the application plugin, which only :app may"]),
        ("a dependency on the app by named argument",
         problems(settings, {**builds, ":session": 'implementation(project(path = ":app"))'}, clean),
         [":session depends on :app, which only the build of the application may"]),
        ("a dependency on the app in single quotes",
         problems(settings, {**builds, ":session": "implementation(project(':app'))"}, clean),
         [":session depends on :app, which only the build of the application may"]),
        ("a nested module is read",
         problems('include(":app", ":core", ":session", ":feature:chat")', builds, clean),
         [":feature:chat is included and has no build file"]),
        ("core renamed", problems('include(":app", ":domain", ":session")', {**{k: v for k, v in builds.items() if k != ":core"}, ":domain": "alias(libs.plugins.android.library)"}, {}),
         [":core is not included, and the rules of this check are written about it"]),
        ("a module with no build file",
         problems('include(":app", ":core", ":session", ":ui")', builds, clean),
         [":ui is included and has no build file"]),
    )
    for claim, got, expected in cases:
        if got != expected:
            failures.append(f"{claim}: expected {expected!r}, got {got!r}")
    import tempfile
    with tempfile.TemporaryDirectory() as scratch:
        tree = Path(scratch)
        (tree / "settings.gradle.kts").write_text('include(":app", ":core", ":feature:chat")', encoding="utf-8")
        for module, text in ((":app", "x"), (":core", "x"), (":feature:chat", "x")):
            directory = tree.joinpath(*module[1:].split(":"))
            (directory / "src/main/kotlin/core/build").mkdir(parents=True)
            (directory / "build").mkdir()
            (directory / "build.gradle.kts").write_text(text, encoding="utf-8")
            (directory / "src/main/kotlin/core/build/Info.kt").write_text("import android.os.Build\n", encoding="utf-8")
            (directory / "build/Generated.kt").write_text("import android.os.Build\n", encoding="utf-8")
        read_settings, read_builds, read_sources = read(tree)
        found = sorted(read_sources[":core"])
        if found != ["core/src/main/kotlin/core/build/Info.kt"]:
            failures.append(f"a package named build was skipped, or the build directory was read: {found!r}")
        if sorted(read_builds) != [":app", ":core", ":feature:chat"]:
            failures.append(f"a nested module was not read: {sorted(read_builds)!r}")
    real = problems(*read())
    if real:
        failures.append(f"the app's own modules: {real!r}")
    for failure in failures:
        print(f"selftest: {failure}", file=sys.stderr)
    if failures:
        return 1
    print(f"selftest: {len(cases) + 1} checks passed")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--selftest", action="store_true")
    args = parser.parse_args()
    if args.selftest:
        return selftest()
    found = problems(*read())
    for line in found:
        print(f"check-android-modules: {line}", file=sys.stderr)
    if found:
        return 1
    print("check-android-modules: the modules keep to the shape: :core is plain Kotlin and nothing depends on :app")
    return 0


if __name__ == "__main__":
    sys.exit(main())
