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
- The two modules that draw released content, `:ui` and `:app`, hold no use of what makes content
  reach out: a link, markup or an image that is fetched ([LAYER-5](docs/specs/layering.md#LAYER-5)),
  neither asks for the INTERNET permission in a manifest, and the app ships no library that loads
  an image or makes a request from content.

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
# The modules that draw what the agent or the outside world wrote.
CONTENT_SURFACE = (":ui", ":app")
# What would let content reach out or be read as markup.
REACHING_OUT = re.compile(
    r"(Linkify|autoLink|LinkAnnotation|ClickableText|UrlAnnotation|\bfromHtml\b|WebView|AsyncImage"
    r"|\bImageRequest|HttpURLConnection|\bopenConnection|\bopenStream|OkHttpClient|LocalUriHandler"
    r"|\bopenUri|\bURL\b|\bURI\b|java\.net|ACTION_VIEW|\bstartActivity|Uri\.parse)"
)
# Libraries that load an image or make a request, which the app must not ship.
REACHING_LIBRARIES = re.compile(
    r"^(io\.coil-kt|com\.github\.bumptech|com\.squareup\.(okhttp|okhttp3|retrofit2?|picasso)|io\.ktor)[.:]",
    re.M,
)
# The tests may name what the app must not use, to say it is not there.
TESTS = re.compile(r"/src/(test|androidTest)\w*/")

def code_lines(text):
    """The lines of `text` to read: every one that is not blank. Nothing is skipped, not a comment
    and not a string, because each rule for what to skip left a way to put a use where the scan
    did not look. So this can report a word that is only text, such as a comment that names a
    link, which is reworded, and cannot hide a use. It is a tripwire for a person to look at, and
    not a parser of Kotlin."""
    for line in text.splitlines():
        stripped = line.strip()
        if stripped:
            yield stripped


def modules(settings_text):
    """The modules `settings.gradle.kts` includes."""
    found = []
    for line in re.findall(r"include\(([^)]*)\)", settings_text):
        found += MODULE.findall(line)
    return found


def problems(settings_text, builds, sources, lockfile=""):
    """What is wrong with the modules, one line each. `builds` maps a module to its build file's
    text, `sources` maps a module to the text of each of its Kotlin files, by path, and `lockfile`
    is the application's."""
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
    for module in CONTENT_SURFACE:
        for path, text in sorted(sources.get(module, {}).items()):
            if TESTS.search(path):
                continue
            seen = next((hit for hit in map(REACHING_OUT.search, code_lines(text)) if hit), None)
            if seen:
                found.append(f"{path} uses {seen.group(1)}, which lets content reach out or be read as markup")
    for module, files in sources.items():
        for path, text in sorted(files.items()):
            if path.endswith("AndroidManifest.xml") and "android.permission.INTERNET" in text:
                found.append(f"{path} asks for the INTERNET permission, and the app makes no connection of its own yet")
    if lockfile is None:
        found.append("apps/android/app/gradle.lockfile is missing, so the libraries the release app ships were not checked")
    for line in (lockfile or "").splitlines():
        if "releaseRuntimeClasspath" in line and REACHING_LIBRARIES.search(line):
            found.append(f"the release app ships {line.split('=')[0]}, which loads an image or makes a request")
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
                         for pattern in ("*.kt", "*.java", "AndroidManifest.xml")
                         for path in directory.rglob(pattern)
                         if path.relative_to(directory).parts[0] != "build"}
    lockfile = android / "app" / "gradle.lockfile"
    return settings, builds, sources, lockfile.read_text(encoding="utf-8") if lockfile.exists() else None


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
        ("content reaching out through a link",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "val text = Linkify.addLinks(view, 1)\n"}}),
         ["ui/A.kt uses Linkify, which lets content reach out or be read as markup"]),
        ("content read as markup in the app",
         problems(settings, builds, {**clean, ":app": {"app/B.kt": "val s = Html.fromHtml(text)\n"}}),
         ["app/B.kt uses fromHtml, which lets content reach out or be read as markup"]),
        ("markup read by the Compose parser",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "val s = AnnotatedString.fromHtml(text)\n"}}),
         ["ui/A.kt uses fromHtml, which lets content reach out or be read as markup"]),
        ("markup read by the compatibility parser",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "val s = HtmlCompat.fromHtml(text, 0)\n"}}),
         ["ui/A.kt uses fromHtml, which lets content reach out or be read as markup"]),
        ("an image loaded by a longer name",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "SubcomposeAsyncImage(model = url)\n"}}),
         ["ui/A.kt uses AsyncImage, which lets content reach out or be read as markup"]),
        ("a use after a url in a string",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'val u = "https://x"; val c = OkHttpClient()\n'}}),
         ["ui/A.kt uses OkHttpClient, which lets content reach out or be read as markup"]),
        ("a word in a string is reported, since a string is not skipped",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'val s = "WebView and Linkify"\n'}}),
         ["ui/A.kt uses WebView, which lets content reach out or be read as markup"]),
        ("a use on the line after a comment mark in a template",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'Text("${p.removeSuffix("/*")}")\nval t = URL(link).readText()\n/** Draws the card. */\n'}}),
         ["ui/A.kt uses URL, which lets content reach out or be read as markup"]),
        ("a use after a block comment on the same line",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "/* x */ val c = OkHttpClient()\n"}}),
         ["ui/A.kt uses OkHttpClient, which lets content reach out or be read as markup"]),
        ("code between two block comments",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "/* a */ val c = OkHttpClient() /* b */\n"}}),
         ["ui/A.kt uses OkHttpClient, which lets content reach out or be read as markup"]),
        ("a use before a close mark in a string after a block comment",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": '/* a */ val t = URL(link).readText().removeSuffix("*/")\n'}}),
         ["ui/A.kt uses URL, which lets content reach out or be read as markup"]),
        ("a spread on a continuation line is code",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "listOf(\n    *arrayOf(URL(link).readText())\n)\n"}}),
         ["ui/A.kt uses URL, which lets content reach out or be read as markup"]),
        ("a bullet in a raw string with a template is code",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'val md = """\n* ${URL(link).readText()}\n"""\n'}}),
         ["ui/A.kt uses URL, which lets content reach out or be read as markup"]),
        ("a test may name a link",
         problems(settings, builds, {**clean, ":ui": {"ui/src/test/kotlin/A.kt": "assertTrue(text.getLinkAnnotations(0, 1).isEmpty())\n"}}), []),
        ("code inside a string template runs",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'Text("${URL(link).readText()}")\n'}}),
         ["ui/A.kt uses URL, which lets content reach out or be read as markup"]),
        ("a string and a call inside a template",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'Text("${URL("https://x").readText()}")\n'}}),
         ["ui/A.kt uses URL, which lets content reach out or be read as markup"]),
        ("a lambda inside a template",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'Text("${link.let { URL(it).readText() }}")\n'}}),
         ["ui/A.kt uses URL, which lets content reach out or be read as markup"]),
        ("a use after a string in a template",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'Text("${a("https://x")}"); val c = OkHttpClient()\n'}}),
         ["ui/A.kt uses OkHttpClient, which lets content reach out or be read as markup"]),
        ("a use after a comment mark in a template",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'Text("${f("/*")}"); val c = OkHttpClient()\n/* x */\n'}}),
         ["ui/A.kt uses OkHttpClient, which lets content reach out or be read as markup"]),
        ("a quote in a character literal hides nothing",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "val q = '\"'; val c = OkHttpClient(); val s = \"x\"\n"}}),
         ["ui/A.kt uses OkHttpClient, which lets content reach out or be read as markup"]),
        ("a link handed to the browser",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(link)))\n"}}),
         ["ui/A.kt uses startActivity, which lets content reach out or be read as markup"]),
        ("a url under an import alias",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "import java.net.URL as Address\n"}}),
         ["ui/A.kt uses java.net, which lets content reach out or be read as markup"]),
        ("a constructor reference to a url",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "val open = ::URL\n"}}),
         ["ui/A.kt uses URL, which lets content reach out or be read as markup"]),
        ("a java source is read",
         problems(settings, builds, {**clean, ":ui": {"ui/src/main/java/Fetch.java": "new OkHttpClient();\n"}}),
         ["ui/src/main/java/Fetch.java uses OkHttpClient, which lets content reach out or be read as markup"]),
        ("a manifest that asks for the internet",
         problems(settings, builds, {**clean, ":app": {"app/src/main/AndroidManifest.xml": '<uses-permission android:name="android.permission.INTERNET" />'}}),
         ["app/src/main/AndroidManifest.xml asks for the INTERNET permission, and the app makes no connection of its own yet"]),
        ("a missing lockfile is a problem",
         problems(settings, builds, clean, None),
         ["apps/android/app/gradle.lockfile is missing, so the libraries the release app ships were not checked"]),
        ("a comment that names a link is reported, since a comment is not skipped",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "// never Linkify content\n"}}),
         ["ui/A.kt uses Linkify, which lets content reach out or be read as markup"]),
        ("the session's generated code is not read for links",
         problems(settings, builds, {**clean, ":session": {"session/G.kt": "val c = OkHttpClient()\n"}}), []),
        ("an image loader in the release app",
         problems(settings, builds, clean, "io.coil-kt:coil:2.0.0=releaseRuntimeClasspath\nnet.java.dev.jna:jna:5.19.1=releaseRuntimeClasspath\n"),
         ["the release app ships io.coil-kt:coil:2.0.0, which loads an image or makes a request"]),
        ("an image loader only a test uses",
         problems(settings, builds, clean, "io.coil-kt:coil:2.0.0=debugAndroidTestRuntimeClasspath\n"), []),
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
        read_settings, read_builds, read_sources, _lock = read(tree)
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
