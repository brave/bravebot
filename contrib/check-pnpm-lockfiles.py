#!/usr/bin/env python3
"""Lints the pnpm lockfiles of the five JavaScript projects that are not the Rust workspace.

A lockfile is the whole of what an install fetches, so a hand-edited or tool-edited entry that
points a package at a different host, a local directory or a git repository changes what runs on
a developer's machine and in CI without touching package.json. lockfile-lint did this for the
npm lockfiles and cannot read pnpm's, so this holds the same rules for pnpm-lock.yaml:

- every registry package resolves by an sha512 integrity hash and nothing else, which leaves the
  registry as the only source (pnpm records no URL for it);
- no entry resolves to a directory or a link, and no version is a file, link, workspace or URL
  reference, except that a project's own package.json may name a link to a package in this tree
  listed in ALLOWED_LINKS under the same name, and that link may then appear as that dependency's
  version;
- the file has packages, so a lockfile that lost its entries fails instead of passing empty.

The file is machine-written and regular, so it is read line by line. Standard library only, like
the other checks CI runs without a toolchain.
"""

import argparse
import json
import re
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

LOCKFILES = (
    "ui/pnpm-lock.yaml",
    "docs/website/pnpm-lock.yaml",
    "packages/agent-client/pnpm-lock.yaml",
    "packages/sdk/pnpm-lock.yaml",
)

# Packages in this tree a project may link to rather than install, by the name it depends on them
# under and the specifier its manifest spells.
ALLOWED_LINKS = {"@brave/agent-client": "link:../packages/agent-client"}

INTEGRITY = re.compile(r"sha512-[A-Za-z0-9+/]{86}==")
REGISTRY_RESOLUTION = re.compile(r"\{integrity: (" + INTEGRITY.pattern + r")\}")
SEMVER = r"\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.+-]+)?"
REGISTRY_KEY = re.compile(r"^(?:@[^/@]+/)?[^/@]+@" + SEMVER + r"$")
FOREIGN_VERSION = re.compile(r"^(?:link|file|workspace|portal|http|https|git|git\+[a-z]+|github):")


def unquote(text):
    return re.sub(r"""^(['"])(.*)\1$""", r"\2", text)


def sections(text):
    """The top-level sections of the file as {name: [lines]}."""
    found = {}
    name = None
    for line in text.splitlines():
        if line and not line.startswith((" ", "#")):
            name = line.split(":", 1)[0]
            found[name] = []
        elif name is not None:
            found[name].append(line)
    return found


def entries(lines):
    """The two-space-indented keys of a section, each with the lines under it."""
    found = {}
    key = None
    for line in lines:
        match = re.match(r"^  (\S.*):(?: .*)?$", line)
        if match and not line.startswith("   "):
            key = unquote(match.group(1))
            found[key] = []
        elif key is not None:
            found[key].append(line)
    return found


def allowed_links(manifest):
    """The dependency names whose link the manifest spells as this tree allows."""
    names = {**manifest.get("dependencies", {}), **manifest.get("devDependencies", {})}
    return {name: spec for name, spec in names.items() if ALLOWED_LINKS.get(name) == spec}


def lint(text, manifest):
    """Every rule the lockfile text breaks, as a list of messages."""
    problems = []
    top = sections(text)
    if not re.search(r"^lockfileVersion: '9\.0'$", text, re.MULTILINE):
        problems.append("lockfileVersion is not '9.0'; this lint reads that format only")
    packages = entries(top.get("packages", []))
    if not packages:
        problems.append("no entries under packages:")
    links = allowed_links(manifest)
    for key, body in packages.items():
        resolutions = [line.strip() for line in body if line.startswith("    resolution:")]
        if len(resolutions) != 1:
            problems.append(f"{key}: expected one resolution line, found {len(resolutions)}")
            continue
        resolution = resolutions[0][len("resolution:"):].strip()
        if REGISTRY_KEY.match(key):
            if not REGISTRY_RESOLUTION.fullmatch(resolution):
                problems.append(f"{key}: resolution is not an sha512 integrity alone: {resolution}")
        else:
            problems.append(f"{key}: not a registry version")
    dependency = None
    for line in top.get("importers", []):
        named = re.match(r"^      (\S.*):$", line)
        if named:
            dependency = named.group(1).strip("'\"")
        match = re.match(r"^\s+version: (\S+)$", line)
        if match and FOREIGN_VERSION.match(match.group(1)):
            if links.get(dependency) != match.group(1):
                problems.append(f"importers: version {match.group(1)} is not a registry version")
    for line in top.get("snapshots", []):
        match = re.match(r"^      \S.*: (.+)$", line)
        if match and FOREIGN_VERSION.match(unquote(match.group(1))):
            problems.append(f"snapshots: dependency on {match.group(1)} is not a registry version")
    return problems


def lint_file(path):
    manifest = json.loads((path.parent / "package.json").read_text())
    return lint(path.read_text(), manifest)


def main(paths):
    failed = False
    for relative in paths:
        path = ROOT / relative
        if not path.is_file():
            print(f"{relative}: missing")
            failed = True
            continue
        problems = lint_file(path)
        for problem in problems:
            print(f"{relative}: {problem}")
        failed = failed or bool(problems)
        if not problems:
            print(f"{relative}: ok")
    return 1 if failed else 0


INTEGRITY_A = "sha512-" + "A" * 86 + "=="
MANIFEST = {"dependencies": {"react": "^19.0.0", "react-dom": "^19.0.0"}}

CLEAN = f"""lockfileVersion: '9.0'

importers:

  .:
    dependencies:
      react:
        specifier: ^19.0.0
        version: 19.1.0
      react-dom:
        specifier: ^19.0.0
        version: 19.1.0(react@19.1.0)

packages:

  react-dom@19.1.0:
    resolution: {{integrity: {INTEGRITY_A}}}

  react@19.1.0:
    resolution: {{integrity: {INTEGRITY_A}}}

snapshots:

  react-dom@19.1.0(react@19.1.0):
    dependencies:
      react: 19.1.0

  react@19.1.0: {{}}
"""


def selftest():
    failures = []

    def expect(name, text, manifest, needle):
        problems = lint(text, manifest)
        joined = "\n".join(problems)
        if needle is None and problems:
            failures.append(f"{name}: expected a clean lockfile, got {joined}")
        elif needle is not None and needle not in joined:
            failures.append(f"{name}: expected a problem naming {needle!r}, got {joined or 'none'}")

    expect("clean lockfile", CLEAN, MANIFEST, None)
    expect(
        "registry package from another host",
        CLEAN.replace(
            f"resolution: {{integrity: {INTEGRITY_A}}}",
            f"resolution: {{integrity: {INTEGRITY_A}, tarball: https://evil.example/react.tgz}}",
        ),
        MANIFEST,
        "react@19.1.0",
    )
    expect(
        "registry package without integrity",
        CLEAN.replace(f"resolution: {{integrity: {INTEGRITY_A}}}", "resolution: {}"),
        MANIFEST,
        "react@19.1.0",
    )
    expect(
        "registry package with a weak hash",
        CLEAN.replace(f"resolution: {{integrity: {INTEGRITY_A}}}", "resolution: {integrity: sha1-AAAA}"),
        MANIFEST,
        "react@19.1.0",
    )
    expect(
        "directory resolution",
        CLEAN.replace(
            f"resolution: {{integrity: {INTEGRITY_A}}}", "resolution: {directory: ../react, type: directory}"
        ),
        MANIFEST,
        "react@19.1.0",
    )
    commit = "a" * 40
    url = f"https://codeload.github.com/someone/lib/tar.gz/{commit}"
    expect(
        "git package, even one the manifest names",
        CLEAN.replace(
            "packages:\n\n",
            f"packages:\n\n  lib@{url}:\n"
            f"    resolution: {{gitHosted: true, integrity: {INTEGRITY_A}, tarball: {url}}}\n\n",
        ),
        {"dependencies": {**MANIFEST["dependencies"], "lib": f"github:someone/lib#{commit}"}},
        f"lib@{url}: not a registry version",
    )
    expect(
        "package keyed by a URL",
        CLEAN.replace("  react@19.1.0:\n    resolution", "  react@https://evil.example/react.tgz:\n    resolution"),
        MANIFEST,
        "not a registry version",
    )
    expect(
        "link version in an importer",
        CLEAN.replace("version: 19.1.0\n      react-dom:", "version: link:../react\n      react-dom:"),
        MANIFEST,
        "importers: version link:../react",
    )
    linked = CLEAN.replace(
        "      react:\n        specifier: ^19.0.0\n        version: 19.1.0\n",
        "      react:\n        specifier: ^19.0.0\n        version: 19.1.0\n"
        "      '@brave/agent-client':\n        specifier: link:../packages/agent-client\n"
        "        version: link:../packages/agent-client\n",
    )
    expect(
        "link to a package this tree allows, named in the manifest",
        linked,
        {**MANIFEST, "dependencies": {**MANIFEST["dependencies"], "@brave/agent-client": "link:../packages/agent-client"}},
        None,
    )
    expect(
        "link to an allowed package that the manifest does not name",
        linked,
        MANIFEST,
        "importers: version link:../packages/agent-client",
    )
    expect(
        "link to an allowed directory under a name this tree does not allow",
        linked.replace("'@brave/agent-client'", "other"),
        {**MANIFEST, "dependencies": {**MANIFEST["dependencies"], "other": "link:../packages/agent-client"}},
        "importers: version link:../packages/agent-client",
    )
    expect(
        "link to a directory this tree does not allow, named in the manifest",
        linked.replace("../packages/agent-client", "../elsewhere"),
        {**MANIFEST, "dependencies": {**MANIFEST["dependencies"], "@brave/agent-client": "link:../elsewhere"}},
        "importers: version link:../elsewhere",
    )
    expect(
        "file dependency in a snapshot",
        CLEAN.replace("      react: 19.1.0\n", "      react: file:../react\n"),
        MANIFEST,
        "snapshots: dependency on file:../react",
    )
    expect(
        "other lockfile format",
        CLEAN.replace("lockfileVersion: '9.0'", "lockfileVersion: '10.0'"),
        MANIFEST,
        "lockfileVersion",
    )
    expect(
        "lockfile with no packages",
        "lockfileVersion: '9.0'\n\nimporters:\n\n  .: {}\n",
        {},
        "no entries",
    )

    with tempfile.TemporaryDirectory() as tmp:
        project = Path(tmp)
        (project / "package.json").write_text(json.dumps(MANIFEST))
        (project / "pnpm-lock.yaml").write_text(CLEAN)
        if lint_file(project / "pnpm-lock.yaml"):
            failures.append("lint_file: a clean project reported problems")
        (project / "pnpm-lock.yaml").write_text(linked)
        if not lint_file(project / "pnpm-lock.yaml"):
            failures.append("lint_file: a link the manifest beside the lockfile does not name passed")
        link = {"@brave/agent-client": ALLOWED_LINKS["@brave/agent-client"]}
        (project / "package.json").write_text(json.dumps({"dependencies": {**MANIFEST["dependencies"], **link}}))
        if lint_file(project / "pnpm-lock.yaml"):
            failures.append("lint_file: a link the manifest beside the lockfile names reported problems")

    for failure in failures:
        print(f"FAIL {failure}")
    if failures:
        return 1
    print("check-pnpm-lockfiles selftest: ok")
    return 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--selftest", action="store_true", help="run the built-in cases and exit")
    parser.add_argument("paths", nargs="*", help="lockfiles to lint, relative to the repository root")
    args = parser.parse_args()
    sys.exit(selftest() if args.selftest else main(args.paths or LOCKFILES))
