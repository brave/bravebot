"""Reading docs/specs: front matter, clauses, and the tests a clause names.

Shared by check-spec.py and collect-findings.py so that the mechanical pass and the
report agree on what a spec is. Standard library only, in keeping with the
repository's rule about dependencies.
"""

import re
from pathlib import Path

SPEC_DIR = Path("docs/specs")
README = SPEC_DIR / "README.md"

CLAUSE_HEADING = re.compile(r"^###\s+([A-Z]+)-(\d+)\s*:\s*(.*)$")
ANCHOR = re.compile(r'<a id="[^"]*"></a>')
VERIFIED_BY = re.compile(r"verified-by:\s*([^`\n]+)")
# A pin is the whole of a line, indented and optionally in backticks, or a mention anywhere in a
# table row, since a table row is the one position where a pin sits beside other text. A mention
# inside a sentence is neither: `docs/specs/README.md` states a pin is a line or a table cell.
PIN_LINE = re.compile(r"^[ \t]*`?verified-by:")
PIN_ROW = re.compile(r"^[ \t]*\|")
TEST_FN = re.compile(r"^\s*fn\s+([A-Za-z0-9_]+)\s*\(")
PROOF_FN = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?proof\s+fn\s+([A-Za-z0-9_]+)\s*[(<]")
# The crates `make check-verus` runs Verus on, which contrib/check-verus.py names in `CRATES`.
VERUS_CRATES = re.compile(r"^CRATES\s*=\s*\{([^}]*)\}", re.M)
VERUS_RUNNER = Path("contrib/check-verus.py")
EM_DASH = "—"


class Clause:
    def __init__(self, spec, prefix, number, title, line):
        self.spec = spec
        self.prefix = prefix
        self.number = number
        self.title = title
        self.line = line
        self.body = []
        self.verified_by = []

    @property
    def id(self):
        return f"{self.prefix}-{self.number}"

    @property
    def text(self):
        return "\n".join(self.body)

    @property
    def canonical(self):
        """The clause as its reader has it: heading and body, with no anchor line, no trailing
        space and no blank line at either end. An anchor in a body names the clause after this
        one, so a clause added after it would otherwise reword this one."""
        return "\n".join([f"{self.id}: {self.title}", *_readable(self.body)])

    @property
    def withdrawn(self):
        return "withdrawn" in self.title.lower()

    def as_dict(self):
        return {
            "id": self.id,
            "title": self.title,
            "line": self.line,
            "verified_by": self.verified_by,
            "withdrawn": self.withdrawn,
        }


class Spec:
    def __init__(self, path):
        self.path = path
        self.rel = str(path)
        self.name = path.name
        self.front = {}
        self.front_lines = {}
        self.clauses = []
        self.lines = []
        self.frame = []
        self.malformed_front_matter = False

    @property
    def id(self):
        return self.front.get("id", "")

    @property
    def governs(self):
        return self.front.get("governs", [])

    @property
    def documented_by(self):
        """The website pages describing this spec, or a single `none (why)`. One value reads better
        written inline than as a one-item list, so a scalar and a list mean the same thing here."""
        value = self.front.get("documented-by", [])
        return [value] if isinstance(value, str) else value

    @property
    def guards(self):
        return [
            entry["symbol"] if isinstance(entry, dict) else entry
            for entry in self.front.get("guards", [])
        ]

    @property
    def pinned_guards(self):
        """The guards entries that pin where they may be used. The one definition of what
        counts as pinned, since a caller that asks how many entries pin their sites and a
        caller that asks which sites a symbol pins have to agree."""
        return [
            entry
            for entry in self.front.get("guards", [])
            if isinstance(entry, dict) and "sites" in entry
        ]

    @property
    def allowlists(self):
        """Symbol to the `path: count` items it pins. A symbol absent from this mapping pins
        nothing, which is not the same as one that pins no sites at all. What was written under
        `sites:` is passed through as it was read, so a value that is not a list of those items
        is reported rather than quietly treated as pinning nothing."""
        return {entry["symbol"]: entry["sites"] for entry in self.pinned_guards}

    @property
    def every_spelling(self):
        """The pinned symbols whose entry says `every-spelling: yes`: for those, a use written in a
        form the count does not read is an error rather than a count that quietly misses it. Opt-in
        because it asks that the bare method name be written nowhere else in the tree, which is
        true of `declassify` and false of `present`."""
        return {
            entry["symbol"]
            for entry in self.pinned_guards
            if entry.get("every-spelling") == "yes"
        }

    @property
    def fields(self):
        """The pinned symbols whose entry says `field: yes`: a field of a struct rather than a
        method. A field has no `fn` for the count to find, so these are counted as `.name`
        accesses, and the struct has to declare the field for the entry to be present."""
        return {
            entry["symbol"] for entry in self.pinned_guards if entry.get("field") == "yes"
        }

    @property
    def commentary(self):
        """Everything outside a clause. Binds nobody, but still gets read."""
        clause_lines = {c.line for c in self.clauses}
        if not clause_lines:
            return "\n".join(self.lines)
        first = min(clause_lines)
        return "\n".join(self.lines[: first - 1])

    @property
    def frame_text(self):
        """What a reviewer reads in the spec besides the clause in front of them: the text before
        the first clause and the sections after the last, where a spec records the exceptions it
        admits. The front matter is left out, since `governs` is the one key a verdict depends on
        and a caller asks for it by name."""
        return "\n".join(_readable(self.frame))


def _readable(lines):
    """`lines` as a reader sees them: no anchor line, no trailing space, no blank line at the ends."""
    kept = [line.rstrip() for line in lines if not ANCHOR.fullmatch(line.strip())]
    while kept and not kept[-1]:
        kept.pop()
    while kept and not kept[0]:
        kept.pop(0)
    return kept


def _parse_front_matter(lines):
    """The small YAML subset the specs actually use: scalars, lists of plain strings, and a
    `symbol:` item that may carry keys of its own, one of which may be a further list. A real
    parser is not worth a dependency, and anything outside that subset is reported rather than
    guessed at.

    A `symbol:` item becomes a mapping so that the keys under it stay attached to it. Callers
    that only want the names read `Spec.guards`, which flattens either shape."""
    if not lines or lines[0].strip() != "---":
        return None, 0
    end = None
    for i in range(1, len(lines)):
        if lines[i].strip() == "---":
            end = i
            break
    if end is None:
        return None, 0

    front = {}
    key = None
    entry = None
    entry_indent = 0
    nested = None
    for raw in lines[1:end]:
        if not raw.strip() or raw.lstrip().startswith("#"):
            continue
        indent = len(raw) - len(raw.lstrip())
        stripped = raw.strip()

        if stripped.startswith("- "):
            item = stripped[2:].strip()
            if nested is not None and indent > entry_indent:
                nested.append(item)
                continue
            if key is None:
                return None, end + 1
            values = front.setdefault(key, [])
            if not isinstance(values, list):
                return None, end + 1
            entry, nested, entry_indent = None, None, indent
            if item.startswith("symbol:"):
                entry = {"symbol": item.split("symbol:", 1)[1].strip()}
                item = entry
            values.append(item)
            continue

        if ":" not in stripped:
            return None, end + 1
        name, value = stripped.split(":", 1)
        name, value = name.strip(), value.strip()
        if entry is not None and indent > entry_indent:
            entry[name] = value if value else []
            nested = entry[name] if not value else None
            continue
        key, entry, nested = name, None, None
        front[key] = value if value else []
    return front, end + 1


def clause_headings(lines):
    """Clause id to heading, for text that is not a loaded spec.

    A loaded `Spec` already carries its clauses, so this is for the other form the same file
    comes in: what `git show` prints for a committed revision, read against the working tree to
    say whether an id still names the clause it named. One parser for both, because a comparison
    between two readings of the same grammar is only a fact if one reading did them both."""
    found = {}
    for raw in lines:
        heading = CLAUSE_HEADING.match(raw)
        if heading:
            found[f"{heading.group(1)}-{heading.group(2)}"] = heading.group(3).strip()
    return found


def load_spec(path):
    spec = Spec(path)
    text = path.read_text(encoding="utf-8")
    spec.lines = text.split("\n")
    front, front_end = _parse_front_matter(spec.lines)
    if front is None:
        spec.malformed_front_matter = True
        front_end = 0
    else:
        spec.front = front

    current = None
    for number, raw in enumerate(spec.lines, start=1):
        heading = CLAUSE_HEADING.match(raw)
        if heading:
            current = Clause(spec, heading.group(1), int(heading.group(2)), heading.group(3), number)
            spec.clauses.append(current)
            continue
        if current is None:
            if number > front_end:
                spec.frame.append(raw)
            continue
        if raw.startswith("## ") or raw.startswith("### "):
            current = None
            spec.frame.append(raw)
            continue
        current.body.append(raw)
        if PIN_LINE.match(raw) or PIN_ROW.match(raw):
            found = VERIFIED_BY.search(raw)
            if found:
                current.verified_by.append(found.group(1).strip().rstrip("`").strip())
    return spec


def load_specs(root=SPEC_DIR):
    paths = sorted(p for p in root.rglob("*.md") if p.name != "README.md")
    return [load_spec(p) for p in paths]


def crate_directories():
    """Package name to crate directory, so `bravebot_core::label::x` finds crates/core."""
    mapping = {}
    for manifest in sorted(Path("crates").glob("*/Cargo.toml")):
        for line in manifest.read_text(encoding="utf-8").split("\n"):
            if line.startswith("name"):
                name = line.split("=", 1)[1].strip().strip('"')
                mapping[name.replace("-", "_")] = manifest.parent
                break
    return mapping


def verus_crates():
    """The crate directories Verus verifies, from `CRATES` in contrib/check-verus.py. A proof in any
    other crate is never run, so it pins nothing."""
    if not VERUS_RUNNER.is_file():
        return []
    found = VERUS_CRATES.search(VERUS_RUNNER.read_text(encoding="utf-8"))
    if not found:
        return []
    return [Path(one) for one in re.findall(r'"([^"]+)"\s*:', found.group(1))]


class TestIndex:
    """Every `#[test]` function in the workspace, and every Verus `proof fn` in a crate Verus
    verifies, by name and by file."""

    def __init__(self, crates=None):
        self.crates = crate_directories() if crates is None else crates
        self.by_name = {}
        for crate in verus_crates():
            for source in sorted((crate / "src").rglob("*.rs")):
                lines = source.read_text(encoding="utf-8", errors="replace").split("\n")
                for number, raw in enumerate(lines, start=1):
                    name = PROOF_FN.match(raw)
                    if name:
                        self.by_name.setdefault(name.group(1), []).append((source, number))
        for source in sorted(Path("crates").rglob("*.rs")):
            lines = source.read_text(encoding="utf-8", errors="replace").split("\n")
            attributed = False
            for number, raw in enumerate(lines, start=1):
                stripped = raw.strip()
                if stripped == "#[test]":
                    attributed = True
                    continue
                if not attributed:
                    continue
                name = TEST_FN.match(raw)
                if name:
                    self.by_name.setdefault(name.group(1), []).append((source, number))
                    attributed = False
                elif stripped and not stripped.startswith("#["):
                    attributed = False

    def candidates(self, crate_dir, module_path):
        """Where a `crate::module::test` reference says the test should live."""
        joined = "/".join(module_path)
        if not joined:
            return []
        return [
            crate_dir / "src" / f"{joined}.rs",
            crate_dir / "src" / joined / "mod.rs",
            crate_dir / "tests" / f"{joined}.rs",
        ]

    def resolve(self, reference):
        """Resolve one `verified-by` value.

        Returns (status, detail) where status is one of `ok`, `moved`, `missing`,
        `unknown-crate`, or `malformed`.
        """
        parts = reference.split("::")
        if len(parts) < 2:
            return "malformed", "expected crate::module::test_name"
        crate_dir = self.crates.get(parts[0])
        if crate_dir is None:
            return "unknown-crate", parts[0]
        name = parts[-1]
        sites = self.by_name.get(name)
        if not sites:
            return "missing", name
        expected = self.candidates(crate_dir, parts[1:-1])
        for path, line in sites:
            if path in expected:
                return "ok", f"{path}:{line}"
        found = ", ".join(f"{path}:{line}" for path, line in sites)
        return "moved", found
