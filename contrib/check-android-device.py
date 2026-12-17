#!/usr/bin/env python3
# Copyright (c) 2026 The Brave Authors. All rights reserved.
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this file,
# You can obtain one at https://mozilla.org/MPL/2.0/.

"""Install a build of the Android app on one device or emulator and check how its window looks.

With `--build debug`, the default, it installs the debug APK the app's Gradle build made, starts the
app, and fails where the screen does not show the phone's words from the catalogs (read
from the screen's own accessibility tree, in whichever language the device is set to) or where the
part of a screenshot under those words is one colour, which is how a window kept out of screenshots
looks. With `--build release` it installs the release APK and fails where that part of a screenshot
shows the words, since the release build sets FLAG_SECURE. This is the only check that the
activity applies the flag: the JVM tests cover the policy that decides it.

Only the window is drawn black: the status bar around it is still in the picture, so the check
looks at the words' own area and not at the whole screenshot. A screen that is off or locked fails
it too.

It changes the device it runs on: it installs the app and starts it. It does nothing unless a
device is named with --serial or exactly one is attached, and it asks for no other.

    check-android-device.py [--build debug|release] [--serial SERIAL] [--apk APK]
    check-android-device.py --selftest

Standard library only, apart from the adb it runs.
"""

import argparse
from pathlib import Path
import re
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import time
import zlib

ROOT = Path(__file__).resolve().parent.parent
APKS = {
    "debug": ROOT / "apps/android/app/build/outputs/apk/debug/app-debug.apk",
    "release": ROOT / "apps/android/app/build/outputs/apk/release/app-release.apk",
}
CATALOGS = ROOT / "crates/i18n/locales"
ACTIVITIES = {
    "debug": "com.brave.bravebot.debug/com.brave.bravebot.MainActivity",
    "release": "com.brave.bravebot/com.brave.bravebot.MainActivity",
}
# What each build's screen shows. The release build has no session to show, so it says it is not
# paired, a message of the catalogs. The debug build plays the recorded session, whose first prompt
# is drawn as a row of the transcript.
MESSAGE = "phone-link-not-paired"
RECORDING = ROOT / "crates/session-client/recordings/one-turn.json"
RECORDING_PROMPT = "Summarise the release notes page into notes.md"


def attached(adb_output):
    """The serials of the devices `adb devices` lists as ready."""
    return [line.split("\t")[0] for line in adb_output.splitlines()[1:]
            if line.endswith("\tdevice")]


def words(catalog_texts, message=MESSAGE):
    """What `message` says in each catalog that says it on one line."""
    found = []
    for text in catalog_texts:
        match = re.search(rf"^{re.escape(message)} = (.+)$", text, re.MULTILINE)
        if match:
            found.append(match.group(1).strip())
    return found


def screen_words(build):
    """The words the screen of `build` shows, in each language it may be shown in."""
    if build == "debug":
        return [RECORDING_PROMPT]
    return words([path.read_text(encoding="utf-8") for path in sorted(CATALOGS.glob("*.ftl"))])


def shows(hierarchy, accepted):
    """Whether the accessibility tree holds one of the accepted words in a text. A text may hold
    more than the words: content from outside is drawn between direction isolates."""
    return any(re.search(rf'text="[^"]*{re.escape(word)}', hierarchy) for word in accepted)


def bounds_of(hierarchy, accepted):
    """Where the screen draws the first of the accepted words, as (left, top, right, bottom)."""
    for word in accepted:
        found = re.search(rf'text="[^"]*{re.escape(word)}[^"]*"[^>]*?bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"',
                          hierarchy)
        if found:
            return tuple(int(part) for part in found.groups())
    return None


def paeth(left, above, corner):
    estimate = left + above - corner
    nearest = min((abs(estimate - left), 0), (abs(estimate - above), 1), (abs(estimate - corner), 2))
    return (left, above, corner)[nearest[1]]


def pixels(data, upto):
    """The first `upto` rows of an 8-bit RGB or RGBA PNG that is not interlaced, each as the bytes of
    its pixels, with the number of bytes of a pixel, or None for any other kind of picture."""
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        return None
    header, chunks, position = None, [], 8
    while position + 8 <= len(data):
        length = int.from_bytes(data[position:position + 4], "big")
        kind = data[position + 4:position + 8]
        body = data[position + 8:position + 8 + length]
        if kind == b"IHDR":
            header = body
        elif kind == b"IDAT":
            chunks.append(body)
        position += 12 + length
    if header is None or len(header) < 13:
        return None
    width, height = int.from_bytes(header[0:4], "big"), int.from_bytes(header[4:8], "big")
    depth, colour, interlace = header[8], header[9], header[12]
    if depth != 8 or colour not in (2, 6) or interlace != 0:
        return None
    size = 3 if colour == 2 else 4
    try:
        raw = zlib.decompress(b"".join(chunks))
    except zlib.error:
        return None
    stride = width * size
    if len(raw) < height * (stride + 1):
        return None
    rows, previous = [], bytearray(stride)
    for row in range(min(height, upto)):
        start = row * (stride + 1)
        kind, line = raw[start], bytearray(raw[start + 1:start + 1 + stride])
        for index in range(stride):
            left = line[index - size] if index >= size else 0
            above = previous[index]
            corner = previous[index - size] if index >= size else 0
            if kind == 1:
                line[index] = (line[index] + left) & 255
            elif kind == 2:
                line[index] = (line[index] + above) & 255
            elif kind == 3:
                line[index] = (line[index] + (left + above) // 2) & 255
            elif kind == 4:
                line[index] = (line[index] + paeth(left, above, corner)) & 255
        rows.append(line)
        previous = line
    return rows, size


def region_state(data, bounds):
    """What the area `bounds` of a PNG shows: "blank" where it holds one colour, which is what a
    window kept out of screenshots is drawn as, "shown" where it holds more, and "unreadable"
    where there are no bounds or the picture is not one this can read, so nothing is known."""
    if bounds is None:
        return "unreadable"
    left, top, right, bottom = bounds
    decoded = pixels(data, bottom)
    if decoded is None:
        return "unreadable"
    rows, size = decoded
    colours = {bytes(row[column * size:(column + 1) * size])
               for row in rows[top:bottom] for column in range(left, min(right, len(row) // size))}
    if not colours:
        return "unreadable"
    return "blank" if len(colours) == 1 else "shown"


def window_problems(build, accepted, hierarchy, screenshot):
    """What is wrong with how `build`'s window looks: the debug build's must show its words in a
    screenshot, and the release build's must not, since it sets FLAG_SECURE. Both must show the
    words in the accessibility tree, which a secure window does not hide."""
    if not shows(hierarchy, accepted):
        return [f"the screen does not show any of {accepted}, or the screen is off or locked"]
    state = region_state(screenshot, bounds_of(hierarchy, accepted))
    if state == "unreadable":
        return ["the screenshot could not be read where the words are, so nothing is known about "
                "the window"]
    if build == "debug" and state == "blank":
        return ["a screenshot of the window is one colour where the words are, so the debug build "
                "cannot be screenshotted"]
    if build == "release" and state == "shown":
        return ["a screenshot of the window shows the words, so the release build can be "
                "screenshotted"]
    return []


def adb(serial, *arguments, binary=False):
    done = subprocess.run(["adb", "-s", serial, *arguments], capture_output=True,  # nosemgrep: gitlab.bandit.B603
                          check=False)
    if done.returncode != 0:
        raise SystemExit(f"check-android-device: adb {' '.join(arguments)}: "
                         f"{done.stderr.decode(errors='replace').strip()}")
    return done.stdout if binary else done.stdout.decode(errors="replace")


def selftest():
    failures = []
    import struct

    def png(rows, kinds=None):
        """An RGBA PNG of `rows`, each a list of 4-byte pixels, each row filtered as `kinds` says
        (None for each: no filter; 2: the row minus the one above)."""
        raw, previous = b"", [bytes(4)] * len(rows[0])
        for number, row in enumerate(rows):
            line = b"".join(row)
            if kinds and kinds[number] == 2:
                above = b"".join(previous)
                line = bytes((value - other) & 255 for value, other in zip(line, above))
            raw += bytes([kinds[number] if kinds else 0]) + line
            previous = row

        def chunk(kind, body):
            return struct.pack(">I", len(body)) + kind + body + b"\x00\x00\x00\x00"
        return (b"\x89PNG\r\n\x1a\n"
                + chunk(b"IHDR", struct.pack(">IIBBBBB", len(rows[0]), len(rows), 8, 6, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
    black, white, grey = bytes([0, 0, 0, 255]), bytes([255, 255, 255, 255]), bytes([90, 90, 90, 255])
    # A status bar of varied pixels above a window that is black.
    secure = png([[white, grey, white, grey], [black] * 4, [black] * 4, [black] * 4])
    shown = png([[white, grey, white, grey], [white, grey, black, white], [white] * 4, [white] * 4])
    filtered = png([[white, grey, white, grey], [white, grey, black, white], [white] * 4,
                    [white] * 4], kinds=[0, 2, 2, 2])
    tree = '<node text="No sessions yet." class="x" bounds="[0,1][4,3]" />'
    cases = (
        ("one device", attached("List of devices attached\nemulator-5554\tdevice\n"), ["emulator-5554"]),
        ("an unauthorised device", attached("List of devices attached\nabc\tunauthorized\n"), []),
        ("two devices", attached("List of devices attached\na\tdevice\nb\tdevice\n"), ["a", "b"]),
        ("words in two languages", words(["other = x\nphone-link-not-paired = No sessions yet.\n",
                                          "phone-link-not-paired = Aucune session.\n"]),
         ["No sessions yet.", "Aucune session."]),
        ("an apostrophe", words(["phone-link-not-paired = Don't\n"]), ["Don't"]),
        ("a catalog without the message", words(["phone-other = No\n"]), []),
        ("the screen shows the words", shows(tree, ["No sessions yet."]), True),
        ("the screen shows other words", shows('<node text="Other" />', ["No sessions yet."]), False),
        ("words between direction isolates", shows('<node text="\u2068Summarise it\u2069" />', ["Summarise it"]), True),
        ("where words between direction isolates are",
         bounds_of('<node text="\u2068Summarise it\u2069" bounds="[1,2][3,4]" />', ["Summarise it"]), (1, 2, 3, 4)),
        ("the debug screen shows the recording's prompt", screen_words("debug"), [RECORDING_PROMPT]),
        ("the release screen says the phone is not paired", "Not paired with a host." in screen_words("release"), True),
        ("where the words are", bounds_of(tree, ["Aucune", "No sessions yet."]), (0, 1, 4, 3)),
        ("no words, no place", bounds_of(tree, ["Aucune"]), None),
        ("a secure window under a busy status bar", region_state(secure, (0, 1, 4, 4)), "blank"),
        ("a window that is shown", region_state(shown, (0, 1, 4, 3)), "shown"),
        ("a window that is shown, in a filtered PNG", region_state(filtered, (0, 1, 4, 3)), "shown"),
        ("a picture that cannot be read", region_state(b"nope", (0, 0, 1, 1)), "unreadable"),
        ("words with no place", region_state(shown, None), "unreadable"),
        ("a debug window that is shown", window_problems("debug", ["No sessions yet."], tree, shown), []),
        ("a debug window that is blank", window_problems("debug", ["No sessions yet."], tree, secure),
         ["a screenshot of the window is one colour where the words are, so the debug build cannot be "
          "screenshotted"]),
        ("a release window that is blank", window_problems("release", ["No sessions yet."], tree, secure),
         []),
        ("a release window that is shown", window_problems("release", ["No sessions yet."], tree, shown),
         ["a screenshot of the window shows the words, so the release build can be screenshotted"]),
        ("a release window with a picture that cannot be read",
         window_problems("release", ["No sessions yet."], tree, b"nope"),
         ["the screenshot could not be read where the words are, so nothing is known about the window"]),
        ("a release window with an empty screenshot",
         window_problems("release", ["No sessions yet."], tree, b""),
         ["the screenshot could not be read where the words are, so nothing is known about the window"]),
        ("a debug window with a picture that cannot be read",
         window_problems("debug", ["No sessions yet."], tree, b"nope"),
         ["the screenshot could not be read where the words are, so nothing is known about the window"]),
        ("a release window whose words have no place",
         window_problems("release", ["No sessions yet."], '<node text="No sessions yet." />', secure),
         ["the screenshot could not be read where the words are, so nothing is known about the window"]),
        ("a release screen with no words", window_problems("release", ["Other"], tree, secure),
         ["the screen does not show any of ['Other'], or the screen is off or locked"]),
    )
    for claim, got, expected in cases:
        if got != expected:
            failures.append(f"{claim}: expected {expected!r}, got {got!r}")
    if RECORDING_PROMPT not in RECORDING.read_text(encoding="utf-8"):
        failures.append("the recording no longer holds the prompt this check looks for on the debug screen")
    for failure in failures:
        print(f"selftest: {failure}", file=sys.stderr)
    if failures:
        return 1
    print(f"selftest: {len(cases)} checks passed")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--selftest", action="store_true")
    parser.add_argument("--serial")
    parser.add_argument("--build", choices=sorted(APKS), default="debug")
    parser.add_argument("--apk", type=Path, help="an APK to install, in place of the build's own")
    args = parser.parse_args()
    if args.selftest:
        return selftest()
    devices = subprocess.run(["adb", "devices"], capture_output=True, text=True,  # nosemgrep: gitlab.bandit.B603
                             check=False).stdout
    ready = attached(devices)
    serial = args.serial or (ready[0] if len(ready) == 1 else None)
    if serial is None or serial not in ready:
        print(f"check-android-device: name one of the {len(ready)} ready devices with --serial: {ready}",
              file=sys.stderr)
        return 2
    accepted = screen_words(args.build)
    if not accepted:
        print(f"check-android-device: no catalog in {CATALOGS} says the words the {args.build} screen shows",
              file=sys.stderr)
        return 2
    adb(serial, "install", "-r", str(args.apk or APKS[args.build]))
    adb(serial, "shell", "am", "start", "-W", "-n", ACTIVITIES[args.build])
    time.sleep(2)
    try:
        adb(serial, "shell", "uiautomator", "dump", "/sdcard/bravebot-window.xml")
        hierarchy = adb(serial, "shell", "cat", "/sdcard/bravebot-window.xml")
    finally:
        subprocess.run(["adb", "-s", serial, "shell", "rm", "-f", "/sdcard/bravebot-window.xml"],  # nosemgrep: gitlab.bandit.B603
                       capture_output=True, check=False)
    screenshot = adb(serial, "exec-out", "screencap", "-p", binary=True)
    problems = window_problems(args.build, accepted, hierarchy, screenshot)
    for line in problems:
        print(f"check-android-device: {line}", file=sys.stderr)
    if problems:
        return 1
    print(f"check-android-device: the {args.build} build on {serial} shows the app, and its window is "
          + ("open to" if args.build == "debug" else "kept out of") + " screenshots")
    return 0


if __name__ == "__main__":
    sys.exit(main())
