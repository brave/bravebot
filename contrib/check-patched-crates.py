#!/usr/bin/env python3
"""Checks the crates in `[patch.crates-io]` as the crates.io crates they are copies of.

A `[patch.crates-io]` entry that points at a path makes Cargo read the crate as a path crate:
Cargo.lock records no source for it, and cargo-deny reads a crate with no registry source as a
workspace crate, so it looks up no advisory, unmaintained notice or yank for it. The crates in
`third_party/` are copies of published releases, and the advisories and yanks of the release are
what apply to them.

This script reads the patched crates from the root Cargo.toml, runs `cargo metadata` with the
flags cargo-deny uses, gives each patched crate in that graph the crates.io source it has upstream
and runs `cargo-deny check advisories` over the result with the same policy file as the root run.
The metadata is rewritten in a scratch directory; Cargo.toml, Cargo.lock and the tree are not
touched.

Standard library only, like the other checks CI runs without a toolchain.
"""

import argparse
import fnmatch
import hashlib
import io
import json
import os
import re
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import tarfile
import tempfile
import tomllib
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"


def patched_paths(manifest_text):
    """The `[patch.crates-io]` crates that are paths, as {name: relative path}."""
    patch = tomllib.loads(manifest_text).get("patch", {}).get("crates-io", {})
    return {name: entry["path"] for name, entry in patch.items() if isinstance(entry, dict) and "path" in entry}


def as_published(metadata, patched, root):
    """`metadata` (parsed `cargo metadata` output) with each patched crate given its crates.io
    source and id, and the crates in `patched` that the graph has no package for."""
    wanted = {(name, (root / path).resolve()): name for name, path in patched.items()}
    renamed, found = {}, set()
    for package in metadata["packages"]:
        key = (package["name"], Path(package["manifest_path"]).resolve().parent)
        if package.get("source") is None and key in wanted:
            new_id = f"{CRATES_IO}#{package['name']}@{package['version']}"
            renamed[package["id"]] = new_id
            package["source"] = CRATES_IO
            found.add(package["name"])
    text = json.dumps(metadata)
    for old, new in renamed.items():
        text = text.replace(json.dumps(old), json.dumps(new))
    return json.loads(text), sorted(set(patched) - found)


def graph_of(root, offline):
    """`cargo metadata` as cargo-deny reads it: the feature set of [graph] in deny.toml, and the
    versions Cargo.lock pins."""
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--all-features"]
    if offline:
        command.append("--offline")
    done = subprocess.run(command, cwd=root, capture_output=True, text=True, check=False)
    if done.returncode != 0:
        raise RuntimeError(f"{' '.join(command)} failed:\n{done.stderr}")
    return json.loads(done.stdout)


def cargo_home():
    return Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")


COLOUR = re.compile(r"\x1b\[[0-9;]*m")


def strip_colour(text):
    """cargo-deny colours its output on a CI runner whatever `--color` says, which splits a word such
    as `advisories ok` with escape codes, so the text is read and printed without them."""
    return COLOUR.sub("", text)


def check(root, config, deny, offline, fetch=None):
    """Compare each patched crate with the published one, then run the advisories check over the
    root graph with each patched crate read as the crates.io crate it is a copy of. Both run, so
    one failure does not hide the other. Returns the lines to print and the exit status."""
    patched = patched_paths((root / "Cargo.toml").read_text(encoding="utf-8"))
    if not patched:
        return [], 0
    lines = check_published(root, patched, offline, cargo_home(), fetch or fetch_crate)
    metadata, missing = as_published(graph_of(root, offline), patched, root)
    if missing:
        names = ", ".join(missing)
        return lines + [f"Cargo.toml: [patch.crates-io] names {names}, which the build graph has no copy of, so no advisory is looked up"], 1
    with tempfile.TemporaryDirectory(prefix="patched-crates-") as scratch:
        path = Path(scratch) / "metadata.json"
        path.write_text(json.dumps(metadata), encoding="utf-8")
        command = [str(deny), "--metadata-path", str(path), "--config", str(config), "--locked", "--color", "never"]
        if offline:
            command.append("--offline")
        command += ["check", "advisories"]
        done = subprocess.run(command, cwd=root, check=False, capture_output=True, text=True)
    output = strip_colour(done.stdout + done.stderr)
    if done.returncode != 0:
        names = ", ".join(sorted(patched))
        lines.append(f"cargo-deny found a problem with the published {names} that Cargo.toml patches with copies")
    return ([output.rstrip()] if output.strip() else []) + lines, 1 if lines or done.returncode != 0 else 0


DIFFERENCES = Path("third_party") / "published-differences.toml"
README = Path("third_party") / "README.md"


def readme_entry(text, name):
    """The version, sha256 and section text third_party/README.md gives for crate `name`:
    `## name`, then a line `name X.Y.Z from crates.io ...` and ``checksum `<64 hex>` ``."""
    section = re.search(rf"^## {re.escape(name)}\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not section:
        return None, None, ""
    body = section.group(1)
    version = re.search(rf"{re.escape(name)} (\d[^\s,]*) from crates\.io", body)
    checksum = re.search(r"checksum\s+`([0-9a-f]{64})`", body)
    return (version and version.group(1)), (checksum and checksum.group(1)), body


def covers(entry, path):
    """Whether a list entry (a path, a directory or a glob) covers `path`."""
    return path == entry or path.startswith(entry.rstrip("/") + "/") or fnmatch.fnmatchcase(path, entry)


def published_files(crate, name, version):
    """{path: bytes} of the regular files in a .crate, with the `name-version/` prefix removed."""
    files, prefix = {}, f"{name}-{version}/"
    with tarfile.open(fileobj=io.BytesIO(crate), mode="r:gz") as tar:
        for member in tar:
            if member.isfile() and member.name.startswith(prefix):
                files[member.name[len(prefix):]] = tar.extractfile(member).read()
    return files


def vendored_files(directory):
    return {p.relative_to(directory).as_posix(): p.read_bytes() for p in sorted(directory.rglob("*")) if p.is_file()}


def differences(name, version, crate, directory, lists, checksum):
    """One line for each way third_party/`name` is not the published crate that the list allows."""
    if hashlib.sha256(crate).hexdigest() != checksum:
        return [f"{name} {version}: the published .crate does not have the sha256 {README} records"]
    published, vendored = published_files(crate, name, version), vendored_files(directory)
    changed, not_copied = lists.get("changed", []), lists.get("not_copied", [])
    found, used = [], set()
    for path in sorted(published.keys() | vendored.keys()):
        if path in published and path in vendored:
            if published[path] == vendored[path]:
                continue
            kind, allowed, what = "changed", changed, "differs from the published crate"
        elif path in vendored:
            kind, allowed, what = "changed", changed, "is not in the published crate"
        else:
            kind, allowed, what = "not_copied", not_copied, "is in the published crate and not copied"
        hits = [e for e in allowed if covers(e, path)]
        used.update((kind, e) for e in hits)
        if not hits:
            found.append(f"{name}: {path} {what} and {DIFFERENCES} does not list it as `{kind}`")
    for kind, entries in (("changed", changed), ("not_copied", not_copied)):
        found += [f"{name}: {DIFFERENCES} lists `{kind}` {e!r}, which matches no difference" for e in entries if (kind, e) not in used]
    return found


def undocumented(name, lists, body):
    """Entries of the list that the README section for `name` does not name in backticks, and the
    source files and Cargo.toml the README names in backticks that no entry covers."""
    entries = lists.get("changed", []) + lists.get("not_copied", [])
    found = [f"{name}: {DIFFERENCES} lists {e!r}, which {README} does not name in backticks" for e in entries if f"`{e}`" not in body]
    for token in re.findall(r"`((?:src/[\w/*.-]+\.rs)|Cargo\.toml)`", body):
        if not any(covers(e, token) for e in entries):
            found.append(f"{name}: {README} names `{token}`, which {DIFFERENCES} does not list")
    return found


def fetch_crate(name, version, offline, cargo_home):
    """The bytes of the published .crate: from Cargo's registry cache where it is there, else from
    static.crates.io unless `offline`."""
    for cached in sorted((cargo_home / "registry" / "cache").glob(f"*/{name}-{version}.crate")):
        return cached.read_bytes()
    if offline:
        raise RuntimeError(f"{name}-{version}.crate is not in {cargo_home}/registry/cache and --offline is set")
    url = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
    # The URL starts with a fixed https host; only the crate name and version, which come from this
    # repository's [patch.crates-io] and README, are filled in. Its bytes are then held to the
    # sha256 the README records before anything reads them.
    with urllib.request.urlopen(url, timeout=60) as response:  # nosemgrep: python.lang.security.audit.dynamic-urllib-use-detected.dynamic-urllib-use-detected, gitlab.bandit.B310-1
        return response.read()


def check_published(root, patched, offline, cargo_home, fetch=fetch_crate):
    """One line for each patched crate that is not the published crate its README entry names with
    the differences its list allows."""
    readme = (root / README).read_text(encoding="utf-8")
    allowed = tomllib.loads((root / DIFFERENCES).read_text(encoding="utf-8"))
    found = []
    for name, path in sorted(patched.items()):
        version, checksum, body = readme_entry(readme, name)
        if not version or not checksum:
            found.append(f"{name}: {README} has no `## {name}` section with its version and checksum")
            continue
        manifest = tomllib.loads((root / path / "Cargo.toml").read_text(encoding="utf-8"))
        if manifest.get("package", {}).get("version") != version:
            found.append(f"{name}: {path}/Cargo.toml is not version {version}, which {README} records")
            continue
        if name not in allowed:
            found.append(f"{name}: {DIFFERENCES} has no [{name}] table")
            continue
        found += undocumented(name, allowed[name], body)
        found += differences(name, version, fetch(name, version, offline, cargo_home), root / path, allowed[name], checksum)
    return found


PUBLISHED = {"crossterm": "0.29.0", "ratatui-image": "11.1.0"}
# The name Cargo gives its crates.io index directory in the registry, which depends on the Cargo
# version. `registry_dir()` takes it from the directory this Cargo made in the real CARGO_HOME, and
# falls back to this one where there is none.
CRATES_IO_HASH = "index.crates.io-1949cf8c6b5b557f"


def registry_dir():
    """The name of the crates.io index directory under `registry/index` in the real CARGO_HOME: the
    most recently used one, or `CRATES_IO_HASH` where there is none."""
    found = sorted((cargo_home() / "registry" / "index").glob("index.crates.io-*"), key=lambda p: p.stat().st_mtime)
    return found[-1].name if found else CRATES_IO_HASH


def make_crate(name, version, files):
    """The bytes of a .crate holding `files` ({path: text}) under `name-version/`."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as tar:
        for path, text in sorted(files.items()):
            data = text.encode()
            info = tarfile.TarInfo(f"{name}-{version}/{path}")
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
    return buffer.getvalue()


def manifest(name, version, extra=""):
    return f'[package]\nname = "{name}"\nversion = "{version}"\nedition = "2021"\n{extra}'


def fixture(root):
    """Write a root package that patches crossterm and ratatui-image with copies of fixture
    crates and depends on a registry crate `tinydep`, then return {name: published .crate bytes}.
    Each copy differs from its published crate in `Cargo.toml` and `src/event.rs`, and lacks
    `examples/demo.rs`; the README and the list say so. Cargo.lock is made by the caller."""
    (root / "src").mkdir(parents=True)
    (root / "src" / "main.rs").write_text("fn main() {}\n")
    deps = "".join(f'{name} = "{version}"\n' for name, version in PUBLISHED.items())
    patch = "".join(f'{name} = {{ path = "third_party/{name}" }}\n' for name in PUBLISHED)
    (root / "Cargo.toml").write_text(
        manifest("fixture-root", "0.1.0", f'[dependencies]\n{deps}tinydep = "1.0.0"\n[patch.crates-io]\n{patch}')
    )
    crates, lists, readme = {}, "", "# third_party\n"
    for name, version in PUBLISHED.items():
        common = {"src/lib.rs": "pub fn a() {}\n"}
        published = {**common, "Cargo.toml": manifest(name, version, "# published\n"), "src/event.rs": "published\n", "examples/demo.rs": ""}
        copy = {**common, "Cargo.toml": manifest(name, version), "src/event.rs": "vendored\n"}
        for path, text in copy.items():
            (root / "third_party" / name / path).parent.mkdir(parents=True, exist_ok=True)
            (root / "third_party" / name / path).write_text(text)
        crates[name] = make_crate(name, version, published)
        sha = hashlib.sha256(crates[name]).hexdigest()
        readme += f"\n## {name}\n\n{name} {version} from crates.io (MIT), checksum\n`{sha}`.\n\nDifferences from the published crate:\n\n"
        readme += "- `Cargo.toml` and `src/event.rs` differ. `examples` is not copied.\n"
        lists += f'[{name}]\nchanged = ["Cargo.toml", "src/event.rs"]\nnot_copied = ["examples"]\n'
    (root / "third_party" / "README.md").write_text(readme)
    (root / "third_party" / "published-differences.toml").write_text(lists)
    return crates


def advisory(identifier, package, patched=(), informational=None):
    kind = f'informational = "{informational}"\n' if informational else ""
    versions = ", ".join(f'"{p}"' for p in patched)
    return (
        f'```toml\n[advisory]\nid = "{identifier}"\npackage = "{package}"\ndate = "2024-01-01"\n'
        f'url = "https://example.invalid/{identifier}"\n{kind}\n[versions]\npatched = [{versions}]\n```\n\n# {identifier}\n\nFixture.\n'
    )


def cargo_home_with(home, advisories, yanked):
    """A CARGO_HOME holding what cargo-deny reads with --offline: an advisory database (a git
    repository of `advisories`, a list of advisory texts with their package) and a crates.io index
    cache that lists each crate at its fixture version, `yanked` being the names flagged yanked."""
    db = home / "advisory-dbs" / "advisory-db-3157b0e258782691"
    # cargo-deny refuses a database with no advisory, so one against a crate nothing uses is always there.
    advisories = [("RUSTSEC-2099-0001", "unrelated", advisory("RUSTSEC-2099-0001", "unrelated", [">= 1.0.0"])), *advisories]
    for identifier, package, text in advisories:
        (db / "crates" / package).mkdir(parents=True, exist_ok=True)
        (db / "crates" / package / f"{identifier}.md").write_text(text)
    (db / "crates").mkdir(parents=True, exist_ok=True)
    git = ["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"]
    for command in (["init", "-q", "-b", "main"], ["add", "-A"], ["commit", "-q", "--allow-empty", "-m", "db"]):
        subprocess.run(git + command, cwd=db, check=True, capture_output=True)
    registry = registry_dir()
    cache = home / "registry" / "index" / registry / ".cache"
    (cache.parent / "config.json").parent.mkdir(parents=True, exist_ok=True)
    (cache.parent / "config.json").write_text('{"dl": "https://static.crates.io/crates", "api": "https://crates.io"}\n')
    tiny = make_crate("tinydep", "1.0.0", {"Cargo.toml": manifest("tinydep", "1.0.0"), "src/lib.rs": ""})
    downloaded = home / "registry" / "cache" / registry
    downloaded.mkdir(parents=True, exist_ok=True)
    (downloaded / "tinydep-1.0.0.crate").write_bytes(tiny)
    for name, version in {**PUBLISHED, "tinydep": "1.0.0"}.items():
        checksum = hashlib.sha256(tiny).hexdigest() if name == "tinydep" else "0" * 64
        record = {"name": name, "vers": version, "deps": [], "features": {}, "yanked": name in yanked, "cksum": checksum}
        entry = b"\x03\x02\0\0\0" + b'etag: "fixture"\0' + f"{version}\0{json.dumps(record)}\0".encode()
        target = cache / name[:2] / name[2:4] / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(entry)
    return home


def run_check(tmp, label, deny, advisories=(), yanked=(), edit=None):
    """`check()` over a fresh fixture, with the fixture CARGO_HOME. `edit(root)` changes the fixture
    first. Returns (status, printed text)."""
    root, home = tmp / label / "root", tmp / label / "home"
    crates = fixture(root)
    cargo_home_with(home, advisories, set(yanked))
    previous = os.environ.get("CARGO_HOME")
    os.environ["CARGO_HOME"] = str(home)
    try:
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True, capture_output=True)
        if edit:
            edit(root)
        lines, status = check(root, ROOT / ".config" / "deny.toml", deny, True, lambda name, *_: crates[name])
    finally:
        if previous is None:
            del os.environ["CARGO_HOME"]
        else:
            os.environ["CARGO_HOME"] = previous
    return status, "\n".join(lines)


def selftest(deny):
    """Each case builds a fixture, runs `check()` with the real cargo-deny offline over a scratch
    CARGO_HOME and a fixture crates.io registry, and compares the status and what it names. No
    network and nothing outside the scratch directory is read."""

    def vendored(name, path, text):
        return lambda root: (root / "third_party" / name / path).write_text(text)

    def readme_edit(old, new):
        def edit(root):
            file = root / "third_party" / "README.md"
            file.write_text(file.read_text().replace(old, new))
        return edit

    def wrong_checksum(root):
        file = root / "third_party" / "README.md"
        # The fixture .crate is gzip and carries the time it was made, so its first hex digit
        # changes between runs; swap it for a different digit so the checksum is always wrong.
        flip = lambda m: m.group(1) + ("1" if m.group(2) == "0" else "0")
        file.write_text(re.sub(r"(checksum\n`)([0-9a-f])", flip, file.read_text(), count=1))

    ct = advisory("RUSTSEC-2099-9001", "crossterm", [">= 0.29.1"])
    ri = advisory("RUSTSEC-2099-9002", "ratatui-image", [">= 11.1.1"])
    td = advisory("RUSTSEC-2099-9003", "tinydep", [">= 1.0.1"])
    unmaintained = advisory("RUSTSEC-2099-9004", "crossterm", informational="unmaintained")
    yank_note = "yanked"

    def third_patch(root):
        (root / "third_party" / "ghost" / "src").mkdir(parents=True)
        (root / "third_party" / "ghost" / "Cargo.toml").write_text(manifest("ghost", "0.1.0"))
        (root / "third_party" / "ghost" / "src" / "lib.rs").write_text("")
        file = root / "Cargo.toml"
        file.write_text(file.read_text() + 'ghost = { path = "third_party/ghost" }\n')
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True, capture_output=True)
    cases = (
        ("no advisory and no difference passes", {}, 0, ["advisories ok"]),
        ("an advisory against crossterm names its id", {"advisories": [("RUSTSEC-2099-9001", "crossterm", ct)]}, 1, ["RUSTSEC-2099-9001"]),
        ("an advisory against ratatui-image names its id", {"advisories": [("RUSTSEC-2099-9002", "ratatui-image", ri)]}, 1, ["RUSTSEC-2099-9002"]),
        ("an advisory against a registry crate still fails", {"advisories": [("RUSTSEC-2099-9003", "tinydep", td)]}, 1, ["RUSTSEC-2099-9003"]),
        ("an unmaintained notice against crossterm fails", {"advisories": [("RUSTSEC-2099-9004", "crossterm", unmaintained)]}, 1, ["unmaintained"]),
        ("a yanked ratatui-image fails", {"yanked": ["ratatui-image"]}, 1, [yank_note, "ratatui-image"]),
        ("an unlisted changed file fails and names crate and file", {"edit": vendored("crossterm", "src/lib.rs", "pub fn changed() {}\n")}, 1, ["crossterm: src/lib.rs differs"]),
        ("a listed changed file passes", {"edit": vendored("crossterm", "src/event.rs", "vendored again\n")}, 0, []),
        ("an unlisted file only the copy has fails", {"edit": vendored("ratatui-image", "src/extra.rs", "")}, 1, ["ratatui-image: src/extra.rs is not in the published crate"]),
        ("a checksum the .crate does not have fails", {"edit": wrong_checksum}, 1, ["sha256"]),
        ("a list entry the README does not name fails", {"edit": readme_edit("`examples`", "examples")}, 1, ["does not name in backticks"]),
        ("a README file the list does not cover fails", {"edit": readme_edit("`src/event.rs` differ", "`src/event.rs` and `src/more.rs` differ")}, 1, ["names `src/more.rs`"]),
        ("a list entry that matches no difference fails", {"edit": vendored("crossterm", "src/event.rs", "published\n")}, 1, ["matches no difference"]),
        ("a patched crate no package of the graph is a copy of fails", {"edit": third_patch}, 1, ["ghost, which the build graph has no copy of"]),
    )
    failed = 0
    coloured = "advisories \x1b[32mok\x1b[0m\n\x1b[0m\x1b[1m\x1b[38;5;11mwarning\x1b[0m"
    if strip_colour(coloured) != "advisories ok\nwarning":
        failed += 1
        print(f"selftest: colour codes are not stripped from cargo-deny output, got {strip_colour(coloured)!r}", file=sys.stderr)
    with tempfile.TemporaryDirectory(prefix="patched-crates-selftest-") as scratch:
        for number, (claim, options, want_status, want_text) in enumerate(cases):
            status, text = run_check(Path(scratch), f"case{number}", deny, **options)
            if status != want_status or any(piece not in text for piece in want_text):
                failed += 1
                print(f"selftest: {claim}, expected status {want_status} naming {want_text!r}, got {status} {text!r}", file=sys.stderr)
    if failed:
        return 1
    print(f"selftest: {len(cases) + 1} checks passed")
    return 0


def main():
    ap = argparse.ArgumentParser(description="Check [patch.crates-io] crates against RustSec and the published crates they copy.")
    ap.add_argument("--selftest", action="store_true", help="check the verdict on fixture crates, advisories and a fake yanked index")
    ap.add_argument("--root", type=Path, default=ROOT, help="the checkout to read")
    ap.add_argument("--config", type=Path, default=None, help="the cargo-deny policy (default .config/deny.toml)")
    ap.add_argument("--deny", type=Path, required=True, help="the cargo-deny binary")
    ap.add_argument("--offline", action="store_true", help="do not use the network")
    args = ap.parse_args()
    if args.selftest:
        return selftest(args.deny)
    config = args.config or args.root / ".config" / "deny.toml"
    try:
        lines, status = check(args.root, config, args.deny, args.offline)
    except (OSError, RuntimeError, tomllib.TOMLDecodeError) as error:
        print(f"check-patched-crates: {error}", file=sys.stderr)
        return 1
    for line in lines:
        print(line, file=sys.stderr)
    return status


if __name__ == "__main__":
    sys.exit(main())
