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
  only the `:app` manifest asks for the INTERNET permission, and the app ships no library that
  loads an image or makes a request from content.
- Sockets are opened in one class, `TlsConnector` in `:session`, which connects to the one host the
  person paired the app with. No other source of any module opens a socket or a connection, and
  `:ui` and `:app` still use none of the words above, so nothing a screen draws makes the app fetch.
  The INTERNET permission is asked for in the manifest of `:app` only, and no manifest registers a
  URL scheme or a browsable intent filter, so a link cannot start a pairing.
- The same two modules hold none of the listed uses of what keeps content after it is drawn: a file
  written, shared preferences, a database, work handed to WorkManager, a content provider, a
  notification, the clipboard, a classic view, a log line, or state the system saves and restores.
  The one use of saved state allowed is the activity's `super.onCreate(null)`, which drops it. The
  release app ships no library by the name of one that stores data or writes crash reports. The
  manifest that has an `<application>` element turns backup off and names a data extraction rules
  file.

  `:session` is read for the same listed uses, except in the one file that keeps the pairing and
  the pending sends (`EncryptedBlobStore.kt`), which may write a file, and in the connector, whose
  socket streams are not files. Nothing else in `:session` may write a file, keep preferences or log.
- The option of keeping a key the platform reports as held in software exists in a debug build only:
  no source that a release build compiles names it, and the release build's own key policy names the
  hardware-only one. `contrib/check-android-apk.py` reads both APKs for the same.

  This reads the source text of those modules, so it is a tripwire for the listed uses and not a
  runtime proof. It does not read the contents of the data extraction rules
  file, or what a shipped library does that its name does not show. It does not show what the Rust
  library writes, what native code puts in the process log, or content put in an exception message.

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
# Libraries that keep what they are given or write crash reports. Some set themselves up through
# the manifest merge and need no source line, and some keep data outside the sources of the two
# modules, so the lockfile is read for their names.
PERSISTING_LIBRARIES = re.compile(
    r"^(io\.sentry|ch\.acra|com\.bugsnag|com\.google\.firebase:firebase-crashlytics|org\.acra"
    r"|androidx\.(room|datastore|work))[.:]",
    re.M,
)
# What would keep content after the screen that drew it is gone: a file written, preferences, a
# database, a log line, or state the system saves and restores.
PERSISTING = re.compile(
    # a file written
    # the app's own folders, which every file it writes lies under, and the atomic writer
    r"(\bfilesDir\b|\bcacheDir\b|\bnoBackupFilesDir\b|\bcodeCacheDir\b|\bexternalCacheDir\b|\bdataDir\b"
    r"|\bgetDir\(|\bgetExternalFilesDir\b|\bAtomicFile\b|\bstartWrite\b|\btryWrite\b"
    r"|\bopenFileOutput\b|\bFileOutputStream\b|\bFileWriter\b|\bwriteText\b|\bwriteBytes\b"
    r"|\bappendText\b|\bappendBytes\b|\bPrintWriter\b|\bprintWriter\b|\bbufferedWriter\b"
    r"|\bcreateTempFile\b|\boutputStream\b|\.writer\(|\bFiles\.(?:write\w*|newOutputStream|newBufferedWriter|copy)\b"
    r"|\bopenOutputStream\b|\bRandomAccessFile\b|\bObjectOutputStream\b|\bOutputStreamWriter\b"
    r"|\bBufferedWriter\b|\.writeLines\(|\.appendLines\(|\.copyTo\(|\bPrintStream\b|\bFileChannel\b|\bFiles\.newByteChannel\b|\bopenFileDescriptor\b|\w*OutputStream\b"
    # preferences and databases
    r"|\bSharedPreferences\b|\bgetSharedPreferences\b|\bPreferenceManager\b"
    r"|\bgetPreferences\b|\bopenOrCreateDatabase\b|\bSQLiteDatabase\b|\bSQLiteOpenHelper\b|\bandroidx\.room\b|\bDataStore\b|\bandroidx\.datastore\b"
    # work, content providers, notifications and the clipboard, which hand content to the system
    r"|\bWorkManager\b|\bworkDataOf\b|\bsetInputData\b|\bandroidx\.work\b"
    r"|\bContentValues\b|\b[cC]ontentResolver\b|\bNotification\w*\b|\w*Clipboard\w*\b|\bClipData\b"
    # a classic view, which saves its own state, and a log line
    r"|\bAndroidView\b|\bsetContentView\b|\b\w*(?:EditText|TextView)\b|\bLayoutInflater\b|\bR\.layout\b|\bShareCompat\b|\bACTION_SEND\b|\bEXTRA_TEXT\b|\bimport android\.util\.\*|\bandroid\.util\.Log\b|\bLog\b|\bprintln\b|\bprint\(|\bSystem\.out\b|\bSystem\.err\b"
    r"|\bprintStackTrace\b|\bTimber\b|\bjava\.util\.logging\b|\bLogger\b"
    # state the system saves and restores, which includes what Compose saves by itself, such as
    # the text of a field made with rememberTextFieldState
    r"|\bonSaveInstanceState\b|\bonRestoreInstanceState\b|\w*[Ss]aveable\w*|\w*SavedState\w*"
    r"|\bsavedStateRegistry\b|\brememberTextFieldState\b|\brememberNavController\b"
    r"|\bmapSaver\b|\blistSaver\b|\bautoSaver\b|\bPersistableBundle\b|\bBundle\b|\bsavedInstanceState\b"
    r"|\brememberSerializable\b|\brememberNavBackStack\b|\bandroidx\.savedstate\b"
    r"|\bsuper\.onCreate(?=\((?!\s*\)|\s*null\s*\))))"
)
# The one use of saved state that is allowed: the activity names the parameter and passes null to
# its parent, so nothing the system saved is restored. The call is `super.onCreate(null)`, which
# PERSISTING does not match. Any other argument to it, and any other mention of a Bundle or of the
# parameter, is matched, so a state read under another name or by another callback is reported.
DROPS_SAVED_STATE = re.compile(r"override fun onCreate\(savedInstanceState: Bundle\?\)\s*\{")
# The `<application>` element of a manifest, and its switch for backup, which is on unless it is
# set to false.
APPLICATION_ELEMENT = re.compile(r"<application\b[^>]*>")
ALLOW_BACKUP_OFF = re.compile(r'android:allowBackup\s*=\s*"false"')
# For an app that targets Android 12 or later, allowBackup=false stops the cloud backup and the
# rules file is what governs the transfer to another device. The file is not read here.
EXTRACTION_RULES = re.compile(r'android:dataExtractionRules\s*=\s*"@xml/\w+"')
# The one file of each module that may do what the others may not.
CONNECTOR = "session/src/main/kotlin/com/brave/bravebot/session/TlsConnector.kt"
STORE = "session/src/main/kotlin/com/brave/bravebot/session/EncryptedBlobStore.kt"
# The files that may keep a file, by module. The pairing, the pending sends and the host's folder
# are kept in `EncryptedBlobStore` of `:session`, and no file of `:ui`, `:app` or `:core` is named,
# so a listed use in any of those is reported. The application only builds the store
# (`EncryptedBlobStore.inApp`) and gives it to the code that keeps the records, which names it
# without calling a listed API. Naming a file here is how a place that keeps one is added.
MAY_KEEP_A_FILE = {":session": (STORE,)}
# What opens a socket or a connection of the app's own. The connector is the one class that may.
SOCKETS = re.compile(
    r"(\bSocket\(|\bcreateSocket\(|\bServerSocket\b|\w*SocketChannel\b|\w*DatagramChannel\b|\bDatagramSocket\b"
    r"|\bHttpsURLConnection\b|\bHttpURLConnection\b|\bopenConnection\b|\bopenStream\b|\bURLConnection\b|\bURL\("
    r"|\.toURL\(|\bandroid\.net\.http\b|\bHttpEngine\b|\bOkHttpClient\b|\bHttpClient\b|\bokhttp3\b|\bRetrofit\b)"
)
# The socket's own streams, which the connector reads and writes and which are not files.
SOCKET_STREAMS = ("outputStream",)
# The option of a key the platform holds in software, which only a debug build has.
SOFTWARE_KEYS = re.compile(r"(\ballowingSoftware\b|\bSoftwareKeys\b|bravebot-debug-software-keys)")
CORE_KEYS = "core/src/main/kotlin/com/brave/bravebot/core/Keys.kt"
RELEASE_KEYS = "app/src/release/kotlin/com/brave/bravebot/Keys.kt"
# A manifest that lets a link or another app start the app at a screen.
URL_SCHEME = re.compile(r'(android:scheme\s*=|<data\b|android\.intent\.category\.BROWSABLE)')
# The tests may name what the app must not use, to say it is not there.
TESTS = re.compile(r"/src/(test|androidTest)(Debug|Release)?/")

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


def problems(settings_text, builds, sources, lockfile="", release_policy=False):
    """What is wrong with the modules, one line each. `builds` maps a module to its build file's
    text, `sources` maps a module to the text of each of its Kotlin files, by path, and `lockfile`
    is the application's. `release_policy` also requires the release build's key policy, which the real tree has and
    most layouts the tests make do not."""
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
            kept = next((hit for hit in (PERSISTING.search(line) for line in code_lines(text)
                                          if not (DROPS_SAVED_STATE.fullmatch(line) or line == "import android.os.Bundle")) if hit), None)
            if kept:
                found.append(f"{path} uses {kept.group(1)}, which keeps content or writes it to a log")
    for module, files in sources.items():
        for path, text in sorted(files.items()):
            if module in CONTENT_SURFACE and "/res/layout" in path and not TESTS.search(path):
                found.append(f"{path} is a classic layout, whose views save their own state")
            if path.endswith("AndroidManifest.xml") and not TESTS.search(path):
                if module != ":app" and "android.permission.INTERNET" in text:
                    found.append(f"{path} asks for the INTERNET permission, which only the manifest of :app may")
                scheme = URL_SCHEME.search(text)
                if scheme:
                    found.append(f"{path} registers {scheme.group(1)}, so a link could start the app: an invitation is typed into it")
            if module in CONTENT_SURFACE and path.endswith("AndroidManifest.xml") and not TESTS.search(path):
                for application in APPLICATION_ELEMENT.findall(text):
                    if not ALLOW_BACKUP_OFF.search(application):
                        found.append(f"{path} does not set android:allowBackup to false, and Android backs the app's files up by default")
                    if not EXTRACTION_RULES.search(application):
                        found.append(f"{path} names no android:dataExtractionRules file, which governs the transfer of the app's files to another device")
    for module, files in sources.items():
        for path, text in sorted(files.items()):
            if TESTS.search(path) or not path.endswith((".kt", ".java")):
                continue
            if path != CONNECTOR:
                # In the two modules that draw content, a word the reach-out list already names is reported once, there.
                hit = next((h for line in code_lines(text) if (h := SOCKETS.search(line))
                            and not (module in CONTENT_SURFACE and REACHING_OUT.search(line))), None)
                if hit:
                    found.append(f"{path} uses {hit.group(1)}, and only TlsConnector may open a socket or a connection")
            if module == ":session":
                for line in code_lines(text):
                    for hit in PERSISTING.finditer(line):
                        allowed = path in MAY_KEEP_A_FILE.get(module, ()) or (path == CONNECTOR and hit.group(1) in SOCKET_STREAMS)
                        if not allowed:
                            found.append(f"{path} uses {hit.group(1)}, which keeps content or writes it to a log, and only EncryptedBlobStore may keep a file")
                            break
                    else:
                        continue
                    break
            named = SOFTWARE_KEYS.search(text)
            if named and "/src/debug/" not in path and not path.endswith(CORE_KEYS):
                found.append(f"{path} names {named.group(1)}, an option that only a debug build may have")
    release = sources.get(":app", {}).get(RELEASE_KEYS)
    if release_policy and (release is None or "KeyPolicy.HARDWARE_ONLY" not in release):
        found.append(f"{RELEASE_KEYS} does not name KeyPolicy.HARDWARE_ONLY, so the release build's key policy is not the hardware-only one")
    if lockfile is None:
        found.append("apps/android/app/gradle.lockfile is missing, so the libraries the release app ships were not checked")
    for line in (lockfile or "").splitlines():
        if "releaseRuntimeClasspath" in line and REACHING_LIBRARIES.search(line):
            found.append(f"the release app ships {line.split('=')[0]}, which loads an image or makes a request")
        if "releaseRuntimeClasspath" in line and PERSISTING_LIBRARIES.search(line):
            found.append(f"the release app ships {line.split('=')[0]}, which keeps what it is given or writes crash reports")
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
                         for pattern in ("*.kt", "*.java", "AndroidManifest.xml", "res/layout*/*.xml")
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
    # The release build's key policy, which every layout this check reads must have.
    RELEASE = {":app": {RELEASE_KEYS: "fun keyPolicy() = KeyPolicy.HARDWARE_ONLY\n"}}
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
        ("the app's manifest may ask for the internet",
         problems(settings, builds, {**clean, **RELEASE, ":app": {**RELEASE[":app"], "app/src/main/AndroidManifest.xml": '<uses-permission android:name="android.permission.INTERNET" />'}}), []),
        ("a library's manifest that asks for the internet",
         problems(settings, builds, {**clean, **RELEASE, ":session": {"session/src/main/AndroidManifest.xml": '<uses-permission android:name="android.permission.INTERNET" />'}}),
         ["session/src/main/AndroidManifest.xml asks for the INTERNET permission, which only the manifest of :app may"]),
        ("a manifest that registers a scheme",
         problems(settings, builds, {**clean, **RELEASE, ":app": {**RELEASE[":app"], "app/src/main/AndroidManifest.xml": '<data android:scheme="bravebot" />'}}),
         ["app/src/main/AndroidManifest.xml registers <data, so a link could start the app: an invitation is typed into it"]),
        ("a browsable intent filter",
         problems(settings, builds, {**clean, **RELEASE, ":app": {**RELEASE[":app"], "app/src/main/AndroidManifest.xml": '<category android:name="android.intent.category.BROWSABLE" />'}}),
         ["app/src/main/AndroidManifest.xml registers android.intent.category.BROWSABLE, so a link could start the app: an invitation is typed into it"]),
        ("the connector may open a socket",
         problems(settings, builds, {**clean, **RELEASE, ":session": {CONNECTOR: "val raw = Socket()\nval t = context.socketFactory.createSocket(raw, h, 1, true)\nval o = socket.outputStream\n"}}), []),
        ("another class in the session may not open a socket",
         problems(settings, builds, {**clean, **RELEASE, ":session": {"session/src/main/kotlin/Other.kt": "val raw = Socket()\n"}}),
         ["session/src/main/kotlin/Other.kt uses Socket(, and only TlsConnector may open a socket or a connection"]),
        ("a connection opened from a screen's module is reported once, as a reach",
         problems(settings, builds, {**clean, **RELEASE, ":ui": {"ui/A.kt": "val c = url.openConnection()\n"}}),
         ["ui/A.kt uses openConnection, which lets content reach out or be read as markup"]),
        ("a socket in core",
         problems(settings, builds, {**clean, **RELEASE, ":core": {"core/A.kt": "val s = ServerSocket(0)\n"}}),
         ["core/A.kt uses ServerSocket, and only TlsConnector may open a socket or a connection"]),
        ("the connector may not write a file",
         problems(settings, builds, {**clean, **RELEASE, ":session": {CONNECTOR: "file.writeBytes(x)\n"}}),
         [f"{CONNECTOR} uses writeBytes, which keeps content or writes it to a log, and only EncryptedBlobStore may keep a file"]),
        ("the composition root names the store and writes nothing itself",
         problems(settings, builds, {**clean, **RELEASE, ":app": {**RELEASE[":app"], "app/src/main/kotlin/Phone.kt": "val store = EncryptedBlobStore.inApp(context)\n"}}), []),
        ("the composition root may not write a file",
         problems(settings, builds, {**clean, **RELEASE, ":app": {**RELEASE[":app"], "app/src/main/kotlin/Phone.kt": "File(dir, \"pairing\").writeBytes(x)\n"}}),
         ["app/src/main/kotlin/Phone.kt uses writeBytes, which keeps content or writes it to a log"]),
        ("a screen module may not write a file",
         problems(settings, builds, {**clean, **RELEASE, ":ui": {"ui/A.kt": "File(dir, \"folder\").writeText(x)\n"}}),
         ["ui/A.kt uses writeText, which keeps content or writes it to a log"]),
        ("the store may write a file",
         problems(settings, builds, {**clean, **RELEASE, ":session": {STORE: "file.writeBytes(x)\nFiles.move(a, b)\n"}}), []),
        ("another class in the session may not write a file",
         problems(settings, builds, {**clean, **RELEASE, ":session": {"session/src/main/kotlin/Other.kt": "File(d, n).writeText(x)\n"}}),
         ["session/src/main/kotlin/Other.kt uses writeText, which keeps content or writes it to a log, and only EncryptedBlobStore may keep a file"]),
        ("a log line in the session",
         problems(settings, builds, {**clean, **RELEASE, ":session": {"session/src/main/kotlin/Other.kt": "Log.d(t, m)\n"}}),
         ["session/src/main/kotlin/Other.kt uses Log, which keeps content or writes it to a log, and only EncryptedBlobStore may keep a file"]),
        ("the software key option in a source a release build compiles",
         problems(settings, builds, {**clean, **RELEASE, ":app": {**RELEASE[":app"], "app/src/main/kotlin/Phone.kt": "val p = KeyPolicy.allowingSoftware()\n"}}),
         ["app/src/main/kotlin/Phone.kt names allowingSoftware, an option that only a debug build may have"]),
        ("the software key holder in the release source set",
         problems(settings, builds, {**clean, **RELEASE, ":app": {RELEASE_KEYS: "KeyPolicy.HARDWARE_ONLY\nSoftwareKeys.policy()\n"}}),
         [f"{RELEASE_KEYS} names SoftwareKeys, an option that only a debug build may have"]),
        ("the software key option in a debug source set and in the core's own definition",
         problems(settings, builds, {**clean, **RELEASE, ":app": {**RELEASE[":app"], "app/src/debug/kotlin/Keys.kt": "SoftwareKeys.policy()\n"},
                                     ":core": {CORE_KEYS: "fun allowingSoftware() = KeyPolicy(true)\n"}}), []),
        ("a release key policy that is not the hardware-only one",
         problems(settings, builds, {**clean, ":app": {RELEASE_KEYS: "fun keyPolicy() = other\n"}}, release_policy=True),
         [f"{RELEASE_KEYS} does not name KeyPolicy.HARDWARE_ONLY, so the release build's key policy is not the hardware-only one"]),
        ("a missing release key policy",
         problems(settings, builds, {**clean, ":app": {"app/A.kt": "x\n"}}, release_policy=True),
         [f"{RELEASE_KEYS} does not name KeyPolicy.HARDWARE_ONLY, so the release build's key policy is not the hardware-only one"]),
        ("a missing lockfile is a problem",
         problems(settings, builds, clean, None),
         ["apps/android/app/gradle.lockfile is missing, so the libraries the release app ships were not checked"]),
        ("a comment that names a link is reported, since a comment is not skipped",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "// never Linkify content\n"}}),
         ["ui/A.kt uses Linkify, which lets content reach out or be read as markup"]),
        ("the session's generated code is not read for links",
         problems(settings, builds, {**clean, ":session": {"session/G.kt": "val c = Linkify.addLinks(v, 1)\n"}}), []),
        ("a url opened in the session",
         problems(settings, builds, {**clean, ":session": {"session/G.kt": 'val c = URL("https://x").openStream()\n'}}),
         ["session/G.kt uses URL(, and only TlsConnector may open a socket or a connection"]),
        ("a client library in the session",
         problems(settings, builds, {**clean, ":session": {"session/G.kt": "val c = OkHttpClient()\n"}}),
         ["session/G.kt uses OkHttpClient, and only TlsConnector may open a socket or a connection"]),
        ("an asynchronous socket channel",
         problems(settings, builds, {**clean, ":core": {"core/A.kt": "val c = AsynchronousSocketChannel.open()\n"}}),
         ["core/A.kt uses AsynchronousSocketChannel, and only TlsConnector may open a socket or a connection"]),
        ("a file named like the connector elsewhere is not the connector",
         problems(settings, builds, {**clean, ":session": {"session/src/other/TlsConnector.kt": "val raw = Socket()\n"}}),
         ["session/src/other/TlsConnector.kt uses Socket(, and only TlsConnector may open a socket or a connection"]),
        ("an image loader in the release app",
         problems(settings, builds, clean, "io.coil-kt:coil:2.0.0=releaseRuntimeClasspath\nnet.java.dev.jna:jna:5.19.1=releaseRuntimeClasspath\n"),
         ["the release app ships io.coil-kt:coil:2.0.0, which loads an image or makes a request"]),
        ("an image loader only a test uses",
         problems(settings, builds, clean, "io.coil-kt:coil:2.0.0=debugAndroidTestRuntimeClasspath\n"), []),
        ('a file opened for output in the app',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'val out = openFileOutput("x", 0)\n'}}),
         ['app/A.kt uses openFileOutput, which keeps content or writes it to a log']),
        ('a file output stream',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'FileOutputStream(file).use { it.write(1) }\n'}}),
         ['ui/A.kt uses FileOutputStream, which keeps content or writes it to a log']),
        ('a file writer',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val w = FileWriter(file)\n'}}),
         ['ui/A.kt uses FileWriter, which keeps content or writes it to a log']),
        ('text written to a file',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'file.writeText(row)\n'}}),
         ['ui/A.kt uses writeText, which keeps content or writes it to a log']),
        ('bytes written to a file',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'file.writeBytes(bytes)\n'}}),
         ['ui/A.kt uses writeBytes, which keeps content or writes it to a log']),
        ('text appended to a file',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'file.appendText(row)\n'}}),
         ['ui/A.kt uses appendText, which keeps content or writes it to a log']),
        ('a print writer',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'PrintWriter(file).println(row)\n'}}),
         ['ui/A.kt uses PrintWriter, which keeps content or writes it to a log']),
        ('a temporary file',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'val f = File.createTempFile("a", "b")\n'}}),
         ['app/A.kt uses createTempFile, which keeps content or writes it to a log']),
        ('shared preferences by type',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val p: SharedPreferences = x\n'}}),
         ['ui/A.kt uses SharedPreferences, which keeps content or writes it to a log']),
        ('shared preferences by call',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'getSharedPreferences("x", 0)\n'}}),
         ['app/A.kt uses getSharedPreferences, which keeps content or writes it to a log']),
        ('the preference manager',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'PreferenceManager.getDefaultSharedPreferences(this)\n'}}),
         ['app/A.kt uses PreferenceManager, which keeps content or writes it to a log']),
        ('a sqlite database',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val db: SQLiteDatabase = helper.writableDatabase\n'}}),
         ['ui/A.kt uses SQLiteDatabase, which keeps content or writes it to a log']),
        ('a sqlite helper',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'class H : SQLiteOpenHelper(c, "n", null, 1)\n'}}),
         ['app/A.kt uses SQLiteOpenHelper, which keeps content or writes it to a log']),
        ('room',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'import androidx.room.Dao\n'}}),
         ['ui/A.kt uses androidx.room, which keeps content or writes it to a log']),
        ('a data store',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'val s = context.dataStore\nval d: DataStore<Preferences>\n'}}),
         ['app/A.kt uses DataStore, which keeps content or writes it to a log']),
        ('the android log by import',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'import android.util.Log\n'}}),
         ['ui/A.kt uses android.util.Log, which keeps content or writes it to a log']),
        ('a log call',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'Log.d("tag", row)\n'}}),
         ['ui/A.kt uses Log, which keeps content or writes it to a log']),
        ('println',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'println(row)\n'}}),
         ['ui/A.kt uses println, which keeps content or writes it to a log']),
        ('standard output',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'System.out.write(1)\n'}}),
         ['app/A.kt uses System.out, which keeps content or writes it to a log']),
        ('standard error',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'System.err.write(1)\n'}}),
         ['app/A.kt uses System.err, which keeps content or writes it to a log']),
        ('a stack trace printed',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'e.printStackTrace()\n'}}),
         ['app/A.kt uses printStackTrace, which keeps content or writes it to a log']),
        ('timber',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'Timber.d(row)\n'}}),
         ['ui/A.kt uses Timber, which keeps content or writes it to a log']),
        ('a java logger',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val l = Logger.getLogger("x")\n'}}),
         ['ui/A.kt uses Logger, which keeps content or writes it to a log']),
        ('state the system saves',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'override fun onSaveInstanceState(out: Bundle) {\n'}}),
         ['app/A.kt uses onSaveInstanceState, which keeps content or writes it to a log']),
        ('state the system restores',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'override fun onRestoreInstanceState(b: Bundle) {\n'}}),
         ['app/A.kt uses onRestoreInstanceState, which keeps content or writes it to a log']),
        ('saved state in Compose',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'var text by rememberSaveable { mutableStateOf("") }\n'}}),
         ['ui/A.kt uses rememberSaveable, which keeps content or writes it to a log']),
        ('a saved state handle',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'class M(val h: SavedStateHandle)\n'}}),
         ['ui/A.kt uses SavedStateHandle, which keeps content or writes it to a log']),
        ('the saved state passed on',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'override fun onCreate(savedInstanceState: Bundle?) {\n    super.onCreate(savedInstanceState)\n'}}),
         ['app/A.kt uses super.onCreate, which keeps content or writes it to a log']),
        ('the saved state passed on under another name',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'override fun onCreate(savedInstanceState: Bundle?) {\n    super.onCreate(restored)\n'}}),
         ['app/A.kt uses super.onCreate, which keeps content or writes it to a log']),
        ('work handed to WorkManager',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'WorkManager.getInstance(c).enqueue(r)\n'}}),
         ['app/A.kt uses WorkManager, which keeps content or writes it to a log']),
        ('content put in a content provider',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'val v = ContentValues()\n'}}),
         ['app/A.kt uses ContentValues, which keeps content or writes it to a log']),
        ('content posted in a notification',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'NotificationCompat.Builder(c, id)\n'}}),
         ['app/A.kt uses NotificationCompat, which keeps content or writes it to a log']),
        ('content put on the clipboard',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'LocalClipboardManager.current.setText(t)\n'}}),
         ['ui/A.kt uses LocalClipboardManager, which keeps content or writes it to a log']),
        ('a classic view in a composable',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'AndroidView(factory = { EditText(it) })\n'}}),
         ['ui/A.kt uses AndroidView, which keeps content or writes it to a log']),
        ('a log through a star import',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'import android.util.*\n'}}),
         ['ui/A.kt uses import android.util.*, which keeps content or writes it to a log']),
        ('a log method reference',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val w = Log::w\n'}}),
         ['ui/A.kt uses Log, which keeps content or writes it to a log']),
        ('a main source under a folder that only starts like a test one',
         problems(settings, builds, {**clean, ':ui': {'ui/src/testing/A.kt': 'println(x)\n'}}),
         ['ui/src/testing/A.kt uses println, which keeps content or writes it to a log']),
        ('a source of the test source set of a build type',
         problems(settings, builds, {**clean, ':ui': {'ui/src/testDebug/A.kt': 'println(x)\n'}}),
         []),
        ('the Bundle import alone',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'import android.os.Bundle\n'}}),
         []),
        ('the Bundle import under another name',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'import android.os.Bundle as B\n'}}),
         ['app/A.kt uses Bundle, which keeps content or writes it to a log']),
        ('the release app ships a crash reporter',
         problems(settings, builds, clean, "io.sentry:sentry-android:7.0.0=releaseRuntimeClasspath\n"),
         ['the release app ships io.sentry:sentry-android:7.0.0, which keeps what it is given or writes crash reports']),
        ('the release app ships a database library',
         problems(settings, builds, clean, "androidx.room:room-runtime:2.6.0=releaseRuntimeClasspath\n"),
         ['the release app ships androidx.room:room-runtime:2.6.0, which keeps what it is given or writes crash reports']),
        ('a draft saved by serialization',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'var d by rememberSerializable { mutableStateOf("") }\n'}}),
         ['ui/A.kt uses rememberSerializable, which keeps content or writes it to a log']),
        ('a back stack Compose saves',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val s = rememberNavBackStack(Home)\n'}}),
         ['ui/A.kt uses rememberNavBackStack, which keeps content or writes it to a log']),
        ('the saved state package imported',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'import androidx.savedstate.compose.x\n'}}),
         ['ui/A.kt uses androidx.savedstate, which keeps content or writes it to a log']),
        ('work data set on a request',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'b.setInputData(d)\n'}}),
         ['app/A.kt uses setInputData, which keeps content or writes it to a log']),
        ('work data built',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'val d = workDataOf("r" to t)\n'}}),
         ['app/A.kt uses workDataOf, which keeps content or writes it to a log']),
        ('the work package imported',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'import androidx.work.Data\n'}}),
         ['app/A.kt uses androidx.work, which keeps content or writes it to a log']),
        ('clip data put on the clipboard',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val c = ClipData.newPlainText("l", t)\n'}}),
         ['ui/A.kt uses ClipData, which keeps content or writes it to a log']),
        ('a log call split across two lines',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'Log\n    .d("t", m)\n'}}),
         ['ui/A.kt uses Log, which keeps content or writes it to a log']),
        ('the release app ships a work library',
         problems(settings, builds, clean, "androidx.work:work-runtime:2.9.0=releaseRuntimeClasspath\n"),
         ['the release app ships androidx.work:work-runtime:2.9.0, which keeps what it is given or writes crash reports']),
        ('the release app ships a data store library',
         problems(settings, builds, clean, "androidx.datastore:datastore:1.1.0=releaseRuntimeClasspath\n"),
         ['the release app ships androidx.datastore:datastore:1.1.0, which keeps what it is given or writes crash reports']),
        ('a storage library only a debug classpath has',
         problems(settings, builds, clean, "androidx.room:room-runtime:2.6.0=debugRuntimeClasspath\n"),
         []),
        ('the platform atomic writer',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'val f = AtomicFile(target)\n'}}),
         ['app/A.kt uses AtomicFile, which keeps content or writes it to a log']),
        ('a file made under the files folder',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'val f = File(filesDir, "pending")\n'}}),
         ['app/A.kt uses filesDir, which keeps content or writes it to a log']),
        ('a file made under the cache folder',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val f = File(context.cacheDir, "x")\n'}}),
         ['ui/A.kt uses cacheDir, which keeps content or writes it to a log']),
        ('the no backup folder',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'val d = noBackupFilesDir\n'}}),
         ['app/A.kt uses noBackupFilesDir, which keeps content or writes it to a log']),
        ('a folder made by name',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'val d = getDir("x", 0)\n'}}),
         ['app/A.kt uses getDir(, which keeps content or writes it to a log']),
        ('a classic view in code',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'setContentView(EditText(this))\n'}}),
         ['app/A.kt uses setContentView, which keeps content or writes it to a log']),
        ('an edit text on its own',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val e = EditText(c)\n'}}),
         ['ui/A.kt uses EditText, which keeps content or writes it to a log']),
        ('a layout inflated',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val v = LayoutInflater.from(c)\n'}}),
         ['ui/A.kt uses LayoutInflater, which keeps content or writes it to a log']),
        ('a share intent',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'ShareCompat.IntentBuilder(a)\n'}}),
         ['app/A.kt uses ShareCompat, which keeps content or writes it to a log']),
        ('text put in a send intent',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'i.putExtra(Intent.EXTRA_TEXT, t)\n'}}),
         ['app/A.kt uses EXTRA_TEXT, which keeps content or writes it to a log']),
        ('a classic layout file',
         problems(settings, builds, {**clean, ':app': {'app/src/main/res/layout/main.xml': '<EditText/>\n'}}),
         ['app/src/main/res/layout/main.xml uses EditText, which keeps content or writes it to a log',
          'app/src/main/res/layout/main.xml is a classic layout, whose views save their own state']),
        ('a java source writes a file',
         problems(settings, builds, {**clean, ':ui': {'ui/src/main/java/W.java': 'new FileOutputStream(f);\n'}}),
         ['ui/src/main/java/W.java uses FileOutputStream, which keeps content or writes it to a log']),
        ('a word in a comment is reported',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': '// never Log.d the row\n'}}),
         ['ui/A.kt uses Log, which keeps content or writes it to a log']),
        ("the saved state read after being dropped",
         problems(settings, builds, {**clean, ":app": {"app/A.kt": "val old = savedInstanceState?.getString(\"k\")\n"}}),
         ["app/A.kt uses savedInstanceState, which keeps content or writes it to a log"]),
        ('text saved by the field state helper',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val t = rememberTextFieldState("")\n'}}),
         ['ui/A.kt uses rememberTextFieldState, which keeps content or writes it to a log']),
        ('a saveable state holder',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val h = rememberSaveableStateHolder()\n'}}),
         ['ui/A.kt uses rememberSaveableStateHolder, which keeps content or writes it to a log']),
        ('a handle made from the saved state',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'val h = createSavedStateHandle()\n'}}),
         ['app/A.kt uses createSavedStateHandle, which keeps content or writes it to a log']),
        ('the saved state registry',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'val r = savedStateRegistry\n'}}),
         ['app/A.kt uses savedStateRegistry, which keeps content or writes it to a log']),
        ('a navigation controller',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val c = rememberNavController()\n'}}),
         ['ui/A.kt uses rememberNavController, which keeps content or writes it to a log']),
        ('a saver',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'val s = mapSaver(save = { it }, restore = { it })\n'}}),
         ['ui/A.kt uses mapSaver, which keeps content or writes it to a log']),
        ('a persistable bundle',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'fun f(b: PersistableBundle?) {}\n'}}),
         ['app/A.kt uses PersistableBundle, which keeps content or writes it to a log']),
        ('the saved state under another parameter name',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'override fun onCreate(state: Bundle?) {\n    super.onCreate(null)\n    draft = state?.getString("d")\n'}}),
         ['app/A.kt uses Bundle, which keeps content or writes it to a log']),
        ('a kotlin output stream',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'File(dir, "d").outputStream().use { it.write(1) }\n'}}),
         ['ui/A.kt uses outputStream, which keeps content or writes it to a log']),
        ('a kotlin writer',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'File(dir, "d").writer().use { it.write(row) }\n'}}),
         ['ui/A.kt uses .writer(, which keeps content or writes it to a log']),
        ('a nio write',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'Files.write(path, bytes)\n'}}),
         ['ui/A.kt uses Files.write, which keeps content or writes it to a log']),
        ('an output stream from a resolver',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'contentResolver.openOutputStream(uri)\n'}}),
         ['app/A.kt uses contentResolver, which keeps content or writes it to a log']),
        ('a random access file',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'RandomAccessFile(f, "rw")\n'}}),
         ['ui/A.kt uses RandomAccessFile, which keeps content or writes it to a log']),
        ('an object output stream',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'ObjectOutputStream(s).writeObject(row)\n'}}),
         ['ui/A.kt uses ObjectOutputStream, which keeps content or writes it to a log']),
        ('an output stream writer',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'OutputStreamWriter(s)\n'}}),
         ['ui/A.kt uses OutputStreamWriter, which keeps content or writes it to a log']),
        ('a buffered writer',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'BufferedWriter(w)\n'}}),
         ['ui/A.kt uses BufferedWriter, which keeps content or writes it to a log']),
        ('bytes appended to a file',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'file.appendBytes(b)\n'}}),
         ['ui/A.kt uses appendBytes, which keeps content or writes it to a log']),
        ('a kotlin print writer',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'file.printWriter().use { }\n'}}),
         ['ui/A.kt uses printWriter, which keeps content or writes it to a log']),
        ('a kotlin buffered writer',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'file.bufferedWriter().use { }\n'}}),
         ['ui/A.kt uses bufferedWriter, which keeps content or writes it to a log']),
        ('the data store package',
         problems(settings, builds, {**clean, ':app': {'app/A.kt': 'import androidx.datastore.preferences.core.edit\n'}}),
         ['app/A.kt uses androidx.datastore, which keeps content or writes it to a log']),
        ('java logging',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'import java.util.logging.Level\n'}}),
         ['ui/A.kt uses java.util.logging, which keeps content or writes it to a log']),
        ('print',
         problems(settings, builds, {**clean, ':ui': {'ui/A.kt': 'print(row)\n'}}),
         ['ui/A.kt uses print(, which keeps content or writes it to a log']),
        ("a nio write of a string",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "Files.writeString(path, row)\n"}}),
         ["ui/A.kt uses Files.writeString, which keeps content or writes it to a log"]),
        ("a nio copy",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "Files.copy(source, target)\n"}}),
         ["ui/A.kt uses Files.copy, which keeps content or writes it to a log"]),
        ("lines written to a path",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "path.writeLines(rows)\n"}}),
         ["ui/A.kt uses .writeLines(, which keeps content or writes it to a log"]),
        ("a print stream",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "val s = PrintStream(file)\n"}}),
         ["ui/A.kt uses PrintStream, which keeps content or writes it to a log"]),
        ('preferences of the activity',
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'getPreferences(MODE_PRIVATE).edit().putString("d", row).apply()\n'}}),
         ['ui/A.kt uses getPreferences, which keeps content or writes it to a log']),
        ('a database opened by the context',
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'openOrCreateDatabase("c", 0, null)\n'}}),
         ['ui/A.kt uses openOrCreateDatabase, which keeps content or writes it to a log']),
        ('lines appended to a path',
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'path.appendLines(rows)\n'}}),
         ['ui/A.kt uses .appendLines(, which keeps content or writes it to a log']),
        ('a file copied',
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'tmp.copyTo(File(dir, "d"))\n'}}),
         ['ui/A.kt uses .copyTo(, which keeps content or writes it to a log']),
        ('a file channel',
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'FileChannel.open(path, WRITE)\n'}}),
         ['ui/A.kt uses FileChannel, which keeps content or writes it to a log']),
        ('a byte channel',
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'Files.newByteChannel(path, WRITE)\n'}}),
         ['ui/A.kt uses Files.newByteChannel, which keeps content or writes it to a log']),
        ('a file descriptor opened for writing',
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'contentResolver.openFileDescriptor(uri, "w")\n'}}),
         ['ui/A.kt uses contentResolver, which keeps content or writes it to a log']),
        ('an auto close output stream',
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'ParcelFileDescriptor.AutoCloseOutputStream(fd)\n'}}),
         ['ui/A.kt uses AutoCloseOutputStream, which keeps content or writes it to a log']),
        ('a bundle read by another callback',
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'override fun onPostCreate(state: Bundle?) { draft = state?.getString("d") }\n'}}),
         ['ui/A.kt uses Bundle, which keeps content or writes it to a log']),
        ('a bundle under a wrapped parameter list',
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'override fun onCreate(\n    state: android.os.Bundle?,\n) {\n'}}),
         ['ui/A.kt uses Bundle, which keeps content or writes it to a log']),
        ('an in memory output stream',
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": 'val b = ByteArrayOutputStream()\n'}}),
         ['ui/A.kt uses ByteArrayOutputStream, which keeps content or writes it to a log']),
        ("the activity drops the saved state",
         problems(settings, builds, {**clean, ":app": {"app/A.kt": "    override fun onCreate(savedInstanceState: Bundle?) {\n        super.onCreate(null)\n    }\n"}}), []),
        ("a parent called with no state",
         problems(settings, builds, {**clean, ":app": {"app/A.kt": "super.onCreate()\n"}}), []),
        ("clean code that draws and lays out",
         problems(settings, builds, {**clean, ":ui": {"ui/A.kt": "val logo = Logo()\nTextField(value = text, onValueChange = { text = it })\nval s = remember { mutableStateOf(1) }\n"}}), []),
        ("a test may write a file and log",
         problems(settings, builds, {**clean, ":ui": {"ui/src/test/kotlin/A.kt": "File.createTempFile(\"a\", \"b\").writeText(\"x\")\nLog.i(\"t\", \"m\")\n",
                                                       "ui/src/androidTest/kotlin/B.kt": "println(1)\n"}}), []),
        ("a manifest that turns backup off",
         problems(settings, builds, {**clean, ":app": {"app/src/main/AndroidManifest.xml": '<manifest>\n<application\n    android:allowBackup="false"\n    android:dataExtractionRules="@xml/rules"\n    android:label="x">\n</application></manifest>'}}), []),
        ("a manifest that leaves backup on",
         problems(settings, builds, {**clean, ":app": {"app/src/main/AndroidManifest.xml": '<manifest><application android:allowBackup="true" android:dataExtractionRules="@xml/rules"></application></manifest>'}}),
         ["app/src/main/AndroidManifest.xml does not set android:allowBackup to false, and Android backs the app's files up by default"]),
        ("a manifest that does not say",
         problems(settings, builds, {**clean, ":app": {"app/src/main/AndroidManifest.xml": '<manifest><application android:label="x" android:dataExtractionRules="@xml/rules"></application></manifest>'}}),
         ["app/src/main/AndroidManifest.xml does not set android:allowBackup to false, and Android backs the app's files up by default"]),
        ("a manifest that names no extraction rules",
         problems(settings, builds, {**clean, ":app": {"app/src/main/AndroidManifest.xml": '<manifest><application android:allowBackup="false"></application></manifest>'}}),
         ["app/src/main/AndroidManifest.xml names no android:dataExtractionRules file, which governs the transfer of the app's files to another device"]),
        ("a library manifest with no application element",
         problems(settings, builds, {**clean, ":ui": {"ui/src/main/AndroidManifest.xml": '<manifest package="x"></manifest>'}}), []),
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
    real = problems(*read(), release_policy=True)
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
    found = problems(*read(), release_policy=True)
    for line in found:
        print(f"check-android-modules: {line}", file=sys.stderr)
    if found:
        return 1
    print("check-android-modules: the modules keep to the shape: :core is plain Kotlin, nothing depends on :app, "
          "and the sources of :ui and :app use none of the listed APIs that write a file, a log or saved state")
    return 0


if __name__ == "__main__":
    sys.exit(main())
