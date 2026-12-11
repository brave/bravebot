#!/usr/bin/env python3
"""Enumerate the surface the rule is held on, and write one prompt file per audit lane.

`make check-spec` pins how many times untrusted bytes are released. It cannot pin what is decided
afterwards, it cannot fault a clause, and it does not reach code no spec governs. This prepares the
audit that covers those three, and it spends no model tokens doing it: every lane starts from a list
of places rather than from an instruction to go and look at things.

    python3 agents/skills/security-audit/security-audit.py [lane ...] [--mechanical-only]
    python3 agents/skills/security-audit/security-audit.py --before-pr BASE

Stdout is `{"work_dir": ..., "manifest": ...}`. The mechanical report goes to stderr, because those
findings are already decided and a reader should see them before any lane runs.

A run that has lanes also writes `tracker.txt` in the work directory: the titles of the issues labelled
`security`, read with `gh issue list`, for the lanes to compare a candidate with before they report it.
`--tracker FILE` supplies them instead, and a `--mechanical-only` run never asks.

The mechanical half checks what a tool can check and the specs do not yet: that the three documents
naming the admitted exceptions agree on how many there are, that every crate keeping a network
client of its own is one the egress register admits and no comment claims a dependency a manifest
beside it declares, that the register admitting them leaves
as many prompts out of a verdict's reach as the clause deciding that does, that a field documented
as read in one place is read in one place, that nothing has been implemented on
`Labelled` that would let a caller read a label's content without asking, that the constructor which
is how a value gets a better label than its inputs had is pinned somewhere, that every gate handing
released content to a closure the driver wrote is counted rather than merely named, and so is every
function forwarding its caller's closure to one, that every workflow step
names a commit rather than a tag its owner can move, that every container image this tree runs names a
digest rather than a tag its publisher can move, that no job holding a credential installs or runs a
dependency beside it, that a checkout of this tree names a kind of ref rather than a bare name a
branch and a tag can share, that the contexts a merge is held to are written down, name jobs
that exist, and cover every job that runs a check, that clippy still refuses a program start by any
name and every allow of that refusal says who chose the program, that every question and
remembered answer has a row in the register of kept answers, and that no function keying a name
trims it, folds its case or decodes it lossily unless the trust spec says which files that joins. A
rule that can be written as one of these belongs here rather than in a reviewer's head.
"""

import argparse
import importlib.util
import json
import os
import re
import subprocess  # nosemgrep: gitlab.bandit.B404
import sys
import tempfile
import tomllib
import unicodedata
from functools import partial
from itertools import zip_longest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "check-spec"))

from findings import ERROR, WARNING, finding  # noqa: E402
from specs import load_specs  # noqa: E402
from workflow_checks import (  # noqa: E402
    WORKFLOWS,
    check_checkout_ref_is_qualified,
    check_downloads_verified,
    check_grant_is_behind_an_environment,
    check_pinned_actions,
    check_pinned_images,
    check_privileged_job_runs_only_its_own_code,
    check_python_runs_isolated,
    check_required_checks_are_the_gates,
    check_run_files_have_owners,
)

_spec = importlib.util.spec_from_file_location(
    "check_spec", Path(__file__).resolve().parent.parent / "check-spec" / "check-spec.py"
)
mechanics = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(mechanics)

_shared = importlib.util.spec_from_file_location(
    "work_dir", Path(__file__).resolve().parents[2] / "work_dir.py"
)
workdir = importlib.util.module_from_spec(_shared)
_shared.loader.exec_module(workdir)

REVIEW_DOC = Path("docs/development/reviewing-for-the-rule.md")
LABELS_SPEC = Path("docs/specs/labels.md")
# The page a person reads to learn where the rule has exceptions. It counts them in its heading and
# again in the sentence under it.
SECURITY_PAGE = Path("docs/website/docs/security/security.md")
NET_EGRESS_SPEC = Path("docs/specs/network-egress.md")

# The crate holding the policy gate, which is permitted its client by being the gate.
GATE_CRATE = "bravebot-net"

# The libraries a crate takes on to open a socket of its own. The manifest is read rather than the
# code because the manifest is where the decision is made: a crate that has one of these can open a
# socket with it, and whether today's code happens to is not what a reviewer a year from now holds.
# This is the list a reviewer would recognise rather than everything that could ever be a client, so
# a client outside it is the bound on this check and the lane that reads code is what covers it.
NETWORK_CLIENTS = frozenset(
    {
        "attohttpc",
        "curl",
        "hyper",
        "isahc",
        "reqwest",
        "surf",
        "tokio-tungstenite",
        "tungstenite",
        "ureq",
    }
)

# `[dependencies]`, `[dependencies.ureq]`, `[target.'cfg(windows)'.dependencies]` and the same with a
# named subtable. Development and build dependencies are deliberately not matched: neither is in the
# process this guarantee is about.
DEPENDENCY_TABLE = re.compile(r"^\[(?:target\.[^\]]+\.)?dependencies(?:\.([A-Za-z0-9_-]+))?\]$")
PACKAGE_NAME = re.compile(r'^name\s*=\s*"([^"]+)"')
RENAMED = re.compile(r'\bpackage\s*=\s*"([A-Za-z0-9_-]+)"')

# The `## Known costs` bullet that admits a second egress, and the crates it names. Only a bullet
# about opening a socket is read, which keeps a crate named elsewhere in that section for some other
# reason out of the permitted set. It is prose either way: a bullet saying a crate does *not* open
# one reads the same to this, so what the register is held to is drift rather than an author working
# around it, and the stale direction below is a warning for the same reason.
KNOWN_COSTS = "## Known costs"
OPENS_A_SOCKET = re.compile(r"\bsockets?\b|\bHTTP client\b")
WORKSPACE_CRATE = re.compile(r"`(bravebot-[a-z0-9-]+)`")

# A claim in the source that names a crate nothing else may depend on. The crate has to be named for
# this to match: NET-1 states the same property of "it" with the exception recorded in Known costs
# beside it, and issue #87 settled that the clause body stays that way. A sentence in the code that
# names the library has no Known costs beside it, and a reader who checks it against a manifest
# finds it either true or false.
EXCLUSIVE_DEPENDENCY = re.compile(r"no other crate (?:depends on|uses|links|takes) `([a-z0-9_-]+)`")

# The carrier, and the two ways a value gets one. `declassify` is pinned by `labels.md`; these are
# not, and they are the other end of the same guarantee.
CONSTRUCTORS = ("Labelled::new", "Labelled::trusted")
UNWITNESSED_READ = "into_trusted"
RELEASE = "Labelled::declassify"

# What `Labelled` is allowed to implement. Everything else would hand a caller a way to read or
# compare content without a witness, which is the guarantee the absent implementations are.
# `labels.md` states this as holding by construction, and `check_labelled_impls` fails an
# implementation outside this list, an inherent function outside the next one or one of them with
# another visibility or signature, and an implementation for another type that takes a `Labelled`
# as an argument of its trait.
ALLOWED_IMPLS = {"fmt::Debug"}
# The functions `Labelled` has of its own, each with the visibility and the signature it has. One of
# any other name is an accessor, or a conversion to the content, that a caller could use without a
# witness. One of these names with another visibility or signature is the same thing under a name
# the list allows: `shape` returning the bytes, or `pub(crate)` widened to `pub`. A parameter's name
# is part of the signature, so renaming one is an edit to this table too. Generics of the `impl`
# are not part of it.
ALLOWED_FUNCTIONS = {
    "new": ("pub", "fn new(value: T, label: Label) -> Self"),
    "trusted": ("pub", "fn trusted(value: T) -> Self"),
    "label": ("pub", "fn label(&self) -> Label"),
    "declassify": ("pub", "fn declassify(self, _proof: &Declassification) -> T"),
    "into_trusted": ("pub", "fn into_trusted(self) -> Result<T, Self>"),
    "relabel": ("pub", "fn relabel(self, to: Label) -> Option<Self>"),
    "shape": ("pub(crate)", "fn shape(&self) -> Shape"),
}
IMPL_START = re.compile(r"^\s*impl\b")
# What a scan of an `impl` block stops at, on text `_mask` has already emptied of comments and
# literals: the name of a function, a brace, and the semicolon that ends an item with no block.
IMPL_TOKEN = re.compile(r"\bfn\s+(?P<fn>\w+)|(?P<brace>[{}])|(?P<semi>;)")
# What `_mask` blanks: line and block comments, raw strings with any number of `#`, strings and
# character literals. A lifetime is not one, because a character literal closes after one
# character or one escape.
LITERALS = re.compile(
    r"//[^\n]*"
    r"|/\*.*?\*/"
    r'|(?<!\w)b?r(?P<hashes>#*)".*?"(?P=hashes)'
    r'|"(?:\\.|[^"\\])*"'
    r"|'(?:\\.[^'\n]*|[^'\\\n])'",
    re.S,
)
# A `type` item at the margin, or one with a visibility. An associated type of an impl has neither.
TYPE_ALIAS = re.compile(
    r"^(?:[ \t]*pub(?:\([^)]*\))?[ \t]+|)type[ \t]+(\w+)[^=;{]*=([^;]+);", re.M
)
TYPE_DECLARATION = re.compile(r"\b(?:struct|enum)\s+(\w+)")
STRUCT_LABELLED = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?struct\s+Labelled\b")
# A derive writes the same implementation an `impl` does, inside the module that can see the
# private fields, so it is held to the same list. `Clone` is the one the type derives.
ALLOWED_DERIVES = {"Clone"}
# The types that hold a slot's address, by the file that declares them, which may not derive
# `Debug`: a derive prints every field, and the address is a filename out of a quarantined listing.
# `check_slot_address_debug` reads these; each has a hand-written `Debug` that leaves the address out.
SLOT_ADDRESS_TYPES = {
    "crates/core/src/slot.rs": ("SlotStore", "Entry", "Deferred", "Home"),
    "crates/core/src/vetting.rs": ("VettingSpec", "Origin"),
}

# The gates. A witness may be minted nowhere else, and reaching content through anything but one of
# these is shape 3. `Policy::read_a_number` releases a processor's answer to a function the caller
# names and takes one byte back, so it is counted like the gates that release to a closure.
# `Policy::before_advice`, `Policy::before_processor`, `Policy::before_chooser` and
# `Policy::before_vetting` release a planner-supplied string of any label as a bare `String` and
# refuse nothing about the label, so each is counted per file. `Policy::promote_confined_read` gives
# a public planner argument the trusted label and `Policy::accept_reference` turns one into a slot
# id. Both refuse by label and context, never by what the bytes say, so each is counted per file.
GATES = (
    "Policy::present",
    "Policy::render_in_place",
    "Policy::render_pair_in_place",
    "Policy::read_trusted_content",
    "Policy::read_planner_argument",
    "Policy::read_a_number",
    "Policy::before_advice",
    "Policy::before_peer_review",
    "Policy::before_processor",
    "Policy::before_chooser",
    "Policy::before_vetting",
    "Policy::promote_confined_read",
    "Policy::accept_reference",
)
WITNESS = "Declassification::authorise"

# What a gate calls to turn untrusted content away before it releases anything. A gate that never
# reaches it releases content the driver may not read, which is the difference between one a spec
# can name and one whose call sites have to be counted.
REFUSAL = "refuse_untrusted"
# The release itself. A refusal after one says nothing: the bytes are already out.
RELEASED = ".declassify("

# The specs the guarantee rests on. A clause of one of these that nothing pins is worth reporting
# even though `check-spec` already counts it, because there it is one warning among many and here it
# is the list of what a change could break while staying green.
# Spelled relative to `docs/specs`, so a spec in a subdirectory can be named. `tools/run.md` is
# here because the standing answers a run prompt records are what four of this repository's reported
# findings turned on, and a clause governing them is as able to permit a violation as one about a
# label.
GUARANTEE_SPECS = (
    "labels.md",
    "routing.md",
    "layering.md",
    "trust-map.md",
    "processors.md",
    "vetting.md",
    "permissions.md",
    "tools/run.md",
)

NUMBERS = {
    "one": 1,
    "two": 2,
    "three": 3,
    "four": 4,
    "five": 5,
    "six": 6,
    "seven": 7,
    "eight": 8,
    "nine": 9,
    "ten": 10,
    "eleven": 11,
    "twelve": 12,
}
PLACES = re.compile(
    r"\b(" + "|".join(NUMBERS) + r")\s+places?\s+(?:in|do|that)", re.IGNORECASE
)
# How the public page counts them: `## Twelve deliberate exceptions`, and a sentence saying that
# bytes nobody vouched for decide something "in twelve places".
EXCEPTIONS_HEADING = re.compile(
    r"^#{1,6}\s+(" + "|".join(NUMBERS) + r")\s+deliberate\s+exceptions\b", re.IGNORECASE
)
PLACES_SENTENCE = re.compile(r"\b(" + "|".join(NUMBERS) + r")\s+places\b", re.IGNORECASE)
FUNCTION = re.compile(r"\bfn\s+([A-Za-z0-9_]+)")
# A name bound to one of the `Fn` traits, which is a parameter whose value is code the caller wrote
# or a generic the parameter is declared with. The name is what a call has to pass on for the
# function holding it to be a way into a gate rather than a function that takes a callback.
CLOSURE_BOUND = re.compile(r"\b([A-Za-z0-9_]+)\s*:\s*[^,;()]*\bFn(?:Once|Mut)?\s*\(")
STRING_LITERAL = re.compile(r'"(?:[^"\\]|\\.)*"')
# A raw string such as r#"{"a":1}"#, whose quotes and braces are not the item's.
RAW_STRING_LITERAL = re.compile(r'\br(#*)".*?"\1')
# How far a call may run before this stops reading. A call written over more lines than this is
# not one of these, and reading to the end of the file would balance on an unrelated parenthesis.
CALL_LINES = 40

# The clause that decides which of the prompts a check runs for a safe verdict may answer, the cell
# in its table that says one of them is answered, and the sentence in `labels.md` counting the rest.
# `other` falls on either side of the number depending on how the sentence is phrased, and the
# sentence wraps, so both orders are read and the search is over a paragraph rather than a line.
VETTING_SPEC = Path("docs/specs/vetting.md")
PROMPT_SPLIT = "CHECK-12"
ANSWERED = "a safe verdict answers"
OUT_OF_REACH = re.compile(
    r"\b(" + "|".join(NUMBERS) + r")\s+(?:other\s+)?prompts?\s+a\s+check\s+runs\s+for",
    re.IGNORECASE,
)

# A field whose doc names the functions that read it and says those are all of them. The claim is
# what a reviewer meeting one of those functions reads instead of grepping for the others, and it
# is read as the span it occupies rather than as the doc it sits in: a name below it is prose.
CLAIM = re.compile(r"Read by (.*?)\band by nothing else\b")
DOC_LINE = re.compile(r"^\s*///(.*)$")
FIELD_DECLARATION = re.compile(r"^\s*pub(?:\([^)]*\))?\s+([a-z_][a-z0-9_]*)\s*:")
ATTRIBUTE = re.compile(r"^\s*#\[")
NAMED = re.compile(r"`([A-Za-z_][A-Za-z0-9_]*)`")

# The struct a standing answer is keyed on, and where its fields are declared. A key built out of
# fewer of them than the prompt displayed covers a line nobody read, which is the defect RUN-8's
# environment, tree and path-bytes paragraphs were each written after.
STEP_STRUCT = Path("crates/core/src/command.rs")
STEP_DECLARATION = re.compile(r"^\s*pub\s+struct\s+Step\s*\{")
STEP_FIELD = re.compile(r"^\s*pub\s+([a-z_][a-z0-9_]*)\s*:")
STEP_READ = re.compile(r"\bstep\.([a-z_][a-z0-9_]*)\b")
STEP_DESTRUCTURE = re.compile(r"\blet\s+(?:Remembered|Written)?Step\s*\{")
RUN_SPEC = Path("docs/specs/tools/run.md")
# A function may read a `Step` field by field for something that is not a key: the lines a deny rule
# is matched against, or the read set a pure plan is proven by. Those are named in the spec rather
# than here, so admitting one is an edit somebody reviews.
NOT_A_KEY = "reads_a_step_without_keying"

# The functions that turn a name into the key a decision is filed under, and the helpers that fold or
# decompose it (TRUST-2). A step in one of them that trims, folds case or decodes lossily gives two
# files the volume holds apart one key, and the table of names asks only whether one file's names
# share a rule, so nothing else asks about it. `normalise` and the two `key` methods build the key
# every trust rule, writer reservation and prompt answer is filed under, and `key_of` is the key a
# permission rule is matched under. The rest are the steps those call that fold or decompose a name,
# and the ones `normalise` reads a path and writes its key through. Only these are read: a step added
# somewhere else is the reviewer's, which is what PATH-007 asks.
KEY_FUNCTIONS = (
    ("crates/core/src/trust.rs", "normalise"),
    ("crates/core/src/trust.rs", "names_something"),
    ("crates/core/src/trust.rs", "push_segment"),
    ("crates/core/src/trust.rs", "chars_of"),
    ("crates/core/src/trust.rs", "string_of"),
    ("crates/core/src/trust.rs", "key"),
    ("crates/core/src/trust.rs", "fold_case"),
    ("crates/core/src/trust.rs", "fold_simple"),
    ("crates/core/src/trust.rs", "canonical_form"),
    ("crates/core/src/file_authority.rs", "key"),
    ("crates/core/src/permissions.rs", "key_of"),
    ("crates/core/src/permissions.rs", "fold"),
    ("crates/core/src/permissions.rs", "drive_in_upper_case"),
)
# A trim, a case fold, a lossy decode or a Unicode normalisation, written as a method, as a path
# (`.map(str::trim)`, `char::to_lowercase`) or, for the helpers, as a call. `.fold(` on an iterator
# is none of them, so a bare `fold(` counts only where nothing is called on the left of it. What is
# recognised is these names. A step spelled another way is the reviewer's, which PATH-007 asks of
# them.
JOINING_NAMES = (
    "trim|trim_start|trim_end|trim_left|trim_right|trim_matches|trim_start_matches"
    "|trim_end_matches|to_lowercase|to_uppercase|to_ascii_lowercase|to_ascii_uppercase"
    "|make_ascii_lowercase|make_ascii_uppercase|eq_ignore_ascii_case|to_string_lossy"
    "|from_utf8_lossy|fold_case|fold_simple|decompose|canonical_form|nfc|nfd|nfkc|nfkd"
)
JOINING_CONSTRUCT = re.compile(
    rf"(?:\.|::)({JOINING_NAMES})\b"
    r"|(?<![.\w:])(?<!fn )(fold_case|fold_simple|fold|from_utf8_lossy|decompose|canonical_form)\s*\("
)
CHAR_LITERAL = re.compile(r"'(?:[^'\\]|\\.)'")
# A construct a key function is allowed to keep, each with the reason a reader checks: a `path::fn
# construct: reason` line under this key in the trust spec, so admitting one is an edit somebody
# reviews, as for `declassify`. It allows one call. `path::fn construct xN: reason` allows N, so a
# second call is a change the spec has to say yes to as well.
KEY_STEP_ALLOWED = "key_step_allowed"
KEY_STEP_SPEC = "TRUST"
KEY_STEP_ENTRY = re.compile(r"^(\S+::\w+ \w+)(?: x(\d+))?:\s*(.*)$")


LANES = (
    "laundering",
    "decisions-after-release",
    "gates",
    "known-costs",
    "entry-to-planner",
    "clause-permits-violation",
    "unpinned-guarantee",
    "supply-chain",
    "shown-before-answered",
    "approval-binding",
    "identity",
    "checkout-controls",
    "output-sinks",
    "tooling",
    "inherited-environment",
)

# The calls that turn a name into a thing, or ask what a name is: the places a decision made on a
# spelling and a use of the thing by that spelling can be separated by a stage or a clone.
IDENTITY_CALLS = re.compile(
    r"\b(?:canonicalize|hard_links|read_link|symlink_metadata)\b|\bPathFd::new\b|\blibc::O_PATH\b"
)
# A deny rule asked about a path as it is spelled. A call that names one file is judged under every
# name the file has, and a walk that asks the same question of each entry it meets judges the name
# it met the entry under, which is where a second name of a covered file is read.
DENY_JUDGEMENTS = re.compile(r"(?<!fn )\bread_is_denied\b")
# Where a session's rows are put together. A row granted here is a path the sandbox then holds a
# stage to, so each one is a name something decided was safe.
CONFINEMENT = Path("crates/agent/src/confine.rs")
CONFINEMENT_ROWS = re.compile(
    r"\b(?:allow_read|allow_write|allow_write_listed|allow_loopback)\(|\.grant\("
    r"|\b(?:egress_through|socket_path)\b"
)

# Every start of a program, which is where the environment bravebot inherited is handed on. A start is
# written `programs::start(` under any prefix, or as a bare `start(` in a file that imports it from
# `programs`. The selectors argument is the one of the two names the start passes, read from the lines
# of the call.
PROGRAMS_FILE = Path("crates/sandbox/src/programs.rs")
START_QUALIFIED = re.compile(r"\bprograms::start(?:_against)?\(")
START_BARE = re.compile(r"(?<![\w:.])(?<!fn )start\(")
START_IMPORT = re.compile(r"\buse\b[^;]*\bprograms::(?:start\b|\{[^}]*\bstart\b)")
START_SELECTORS = re.compile(r"\bCodeSelectors::(Kept|Checked)\b")
START_CALL_LINES = 12
# Every lookup of a program by name outside the tests. A command that opens no session (`auth`,
# `schedule`, `doctor`) records one directory, the one `main` was run in, before it chooses a command
# (SANDBOX-30). A lookup is written one of two ways, and a call counts the same as a use as a value
# (`.map(programs::find)`). Qualified: `programs::find`, `find_on`, `find_in`, `find_in_with` or
# `resolve` under any prefix (`resolve` is `find` keeping only the resolved path), or `Resolved::find`
# or `Resolved::find_on`. Bare: `find`, `find_on`, `find_in`, `find_in_with` or `resolve` in a file that
# imports that name from `programs`. Each bare name is gated by its own import, so a file importing
# `find_in` does not make its own `resolve` a lookup. A `use` line is never a lookup. An import of
# `programs` that renames it or takes every name (`as`, `*`) is an error, since a lookup written
# through the new name is not matched.
LOOKUP_NAMES = ("find", "find_on", "find_in", "find_in_with", "resolve")
LOOKUP_QUALIFIED = re.compile(r"\b(?:programs::(?:find\w*|resolve)|Resolved::find\w*)\b")
LOOKUP_BARE = {name: re.compile(rf"(?<![\w:.])(?<!fn ){name}\b") for name in LOOKUP_NAMES}
LOOKUP_IMPORT = {
    name: re.compile(rf"\buse\b[^;]*\bprograms::(?:{name}\b|\{{[^}}]*\b{name}\b)") for name in LOOKUP_NAMES
}
LOOKUP_ALIAS = re.compile(r"\buse\b[^;]*\bprograms\b[^;]*(?:\bas\b|\*)")
USE_STATEMENT = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?use\b")
# A private walk of a `PATH`-shaped list, which finds a program without `programs::find`.
WALK = re.compile(r"\bsplit_paths\(")
RECORD_IN = Path("crates/cli/src/main.rs")
RECORD_CALL = re.compile(r"(?<!fn )(?<![\w:])keep_out_where_this_ran\(\)")
RECORD_BEFORE = re.compile(r"\bmatch\s+args\.first\(\)")
RECORD_MAIN = re.compile(r"^\s*(?:pub\s+)?fn\s+main\s*\(")
# A call written as `name(`, `path::name(` or `name!(`. A method call (`.name(`) is not read: it needs a
# value, and the calls that make one are read.
RECORD_CALLED = re.compile(r"(?<![\w.])([A-Za-z_][\w]*(?:::[A-Za-z_]\w*)*)!?\(")
# Words that look like a call before a parenthesis and are not.
RECORD_SYNTAX = {"if", "while", "match", "for", "let", "Some", "Ok", "Err", "None", "return", "fn"}
# The calls `fn main` of `RECORD_IN` makes before `keep_out_where_this_ran()`, each with why it looks no
# program up. They are matched by their last path segment. A call not named here is an error, so a helper
# added ahead of the record is read by a reviewer.
PRE_RECORD_CALLS = {
    "refuse_same_user_inspection": "marks the process non-dumpable; starts nothing",
    "eprintln": "writes one line to standard error",
    "disable_core_dumps": "sets the core size limit to zero; starts nothing",
    "withhold_inherited_descriptors": "marks open descriptors close-on-exec; starts nothing",
}
# The production files that look a program up by name, with how many lookups each holds and why.
# A command with no session records the directory it ran in (`record_findings`), and a session
# records the directories it opens, so each lookup here is read for which of the two it runs after.
LOOKUPS_LISTED = {
    "crates/agent/src/cmdline.rs": (1, "the program of a command-line stage, in a session"),
    "crates/agent/src/gcloud.rs": (1, "`gcloud`, for a session and for `auth` and `doctor`"),
    "crates/agent/src/hooks.rs": (1, "a hook's program, in a session"),
    "crates/agent/src/lsp.rs": (1, "a language server, in a session"),
    "crates/agent/src/plugin_git.rs": (
        1,
        "the `git` that fetches a plugin source for `/plugin add`, in a session: found among the entries "
        "outside every recorded directory, and not started until the person answered the host question",
    ),
    "crates/agent/src/shell.rs": (
        1,
        "the shell a line typed at the `!` prompt runs through when `$SHELL` is a bare name, in a session",
    ),
    "crates/agent/src/preamble.rs": (
        2,
        "the `gh` and `jk` probes through `programs::resolve`, once per turn of a session, after the "
        "workspace recorded its directory with `keep_out_with_checkout`; they decide a sentence of the "
        "system prompt and start nothing. `agent::programs::find` searches `$PATH` without the recorded-"
        "directory exclusion, so a `gh` or `jk` planted in a directory a stage can write changes only a "
        "sentence of the system prompt",
    ),
    "crates/agent/src/usability.rs": (1, "the probe of whether a program is usable, in a session"),
    "crates/bedrock/src/credentials.rs": (1, "`aws`, for a session and for `auth` and `doctor`"),
    "crates/cli/src/push_identity.rs": (1, "`doctor --push-identity`, which has no session"),
    "crates/sandbox/src/openshell.rs": (1, "`openshell`, for a session"),
    "crates/schedule/src/schedule.rs": (1, "the programs `schedule` registers, which has no session"),
    "crates/tui/src/caffeinate.rs": (
        2,
        "the sleep inhibitor, in a session: `programs::find` handed as a value to the function that reads "
        "the inhibitor's arguments on Linux, and the call that looks the inhibitor up to start it",
    ),
    "crates/tui/src/clipboard.rs": (
        5,
        "the clipboard tools, in a session: `programs::find` passed as a value to `pipe_into`, `image`, "
        "`has_image`, `files` and `run_bytes`",
    ),
    "crates/tui/src/editor.rs": (
        2,
        "the editor, in a session: a bare name through `programs::find`, and a name written as a path "
        "through `programs::resolve`, which does not search `PATH`",
    ),
    "crates/tui/src/opener.rs": (1, "the browser opener, in a session"),
}
SELECTOR_CLAUSES = ("SANDBOX-30",)
SELECTOR_DOCS = ("docs/specs/sandboxing.md", "docs/best-practices/paths.md")
# The production files that walk a `PATH`-shaped list themselves (`split_paths(`), outside `programs.rs`,
# with how many walks each holds and what each does. A walk counts when its answer can decide which
# program a start runs or whether one is started (SANDBOX-30, "Nothing found is not installed"), so each
# is read for the directories it leaves out: either it finds no program to start, or it leaves out every
# directory a stage may write through the record (`outside_stage_writable`). A caller that hands `PATH`
# to `programs::find_on` is already counted in `LOOKUPS_LISTED` and holds no walk.
WALKS_LISTED = {
    "crates/agent/src/confine.rs": (
        1,
        "this process's own `PATH`, to choose the read rows of a step; it finds no program and starts none",
    ),
    "crates/agent/src/programs.rs": (
        1,
        "the planner-side `find_in`, which the preamble's `gh` and `jk` probes read (counted in "
        "`LOOKUPS_LISTED` through `programs::resolve`); it starts nothing",
    ),
    "crates/agent/src/servers.rs": (
        1,
        "the `PATH` a server's declaration names, kept to absolute entries, for `resolve` in this file: it "
        "chooses the program a server starts, and leaves out every directory a stage may write through "
        "`outside_stage_writable`, which reads the record; the entries are also what the sandbox records as "
        "searched for that server. It runs when a declaration is planned, in a session or by `mcp`, after "
        "`main` recorded",
    ),
    "crates/browser/src/profile.rs": (
        1,
        "`find_brave`, in the `bravebot-browser` binary, which builds a shell line for the person to run "
        "and starts nothing in this process",
    ),
    "crates/cli/src/doctor.rs": (
        1,
        "`direnv_available`, which reads file metadata on `PATH` \"without executing a tool\"",
    ),
    "crates/sandbox/src/scope.rs": (
        1,
        "splits the value of a scope variable that names files; it finds no program",
    ),
}

# What a checkout's own files can reach, which is the settings layers and the clauses that say which
# layers answer for which name.
LAYERED_CALLS = re.compile(r"\b(?:fn layered|unread_keys|rule_texts)\b")
SETTINGS_FILE = Path("crates/config/src/settings.rs")
SETTINGS_STRUCT = re.compile(r"^pub struct Settings\s*\{")
SETTINGS_FIELD = re.compile(r"^\s{4}([a-z_][a-z0-9_]*)\s*:")
SETTINGS_NAMES = re.compile(r"^\s*pub fn names\(&self\)")
SETTINGS_RECORDS = ("_ignored", "_unreadable", "_misshapen", "_unread", "_by")
LAYER_CLAUSES = ("BACKEND-24", "BACKEND-33")

# Where text lands on a person's terminal, in a window or in a file another program reads. A macro
# whose arguments are all literals cannot carry anything somebody else chose, so only the others are
# listed.
OUTPUT_MACROS = ("println", "eprintln", "print", "eprint", "writeln", "write")
OUTPUT_CRATES = ("crates/cli/", "crates/tui/", "crates/approval/")
OUTPUT_START = re.compile(
    r"\b(" + "|".join(OUTPUT_MACROS) + r")!\s*\(|\bt!\s*\(|\.say\("
)
WINDOW_SINKS = re.compile(r"<pre\b|\binnerHTML\b|\bdangerouslySetInnerHTML\b")
WINDOW_COMPONENT = re.compile(r"^(?:export\s+)?(?:default\s+)?(?:function|const)\s+([A-Za-z_]\w*)")
WINDOW_SOURCE_SUFFIXES = (".ts", ".tsx", ".js", ".jsx", ".mjs")
WINDOW_ROOT = Path("ui/src")
FORMAT_HOLE = re.compile(r"(?<!\{)\{(?!\{)[^{}]*\}")

# What a maintainer's own tools run: the scripts the skills and the checks are, the hooks git runs
# on a commit, and the Makefile lines that decide which of them git is told to use.
TOOL_FILES = ("agents/*.py", "agents/skills/*/*.py", "contrib/*.py", "contrib/*.sh", ".githooks/*")
TOOL_DEFINITIONS = ("agents/agents/*.md", "agents/skills/*/SKILL.md", "agents/settings.json")
STARTS_A_PROCESS = re.compile(
    r"\bsubprocess\.(?:run|Popen|check_output|check_call|call)\b|\bos\.(?:system|popen|exec\w*)\b"
    r"|\bshell\s*=\s*True\b|^\s*from\s+(?:subprocess|os)\s+import\b"
    r"|\bimport\s+(?:subprocess|os)\s+as\b"
)
MAKE_RECIPE_GIT = re.compile(r"\bgit\b[^#\n]*\bconfig\b|\bgit\s+-c\b|\bhooksPath\b")
MAKE_TARGET = re.compile(r"^([A-Za-z0-9_.-]+)\s*:(?!=)")
PYTHON_DEF = re.compile(r"^(\s*)(?:async\s+)?def\s+(\w+)")

# The tracker the lanes compare a candidate with before they report it. The security issues are the
# ones a lane would otherwise spend its run rediscovering.
TRACKER_REPO = "brave/bravebot"
TRACKER_FILE = "tracker.txt"
TRACKER_LIMIT = 1000
TRACKER_TIMEOUT = 60
# Control, format, surrogate, private-use and unassigned characters: a title is written into a file
# a model reads, and none of these shows on a screen.
INVISIBLE = {"Cc", "Cf", "Cs", "Co", "Cn"}

# The spec whose `governs` list is the terminal's prompts, and the function each of them asks with.
PROMPT_SPEC = "PROMPT"
ASKS = re.compile(r"^\s*pub(?:\([^)]*\))?\s+fn (ask(?:_\w+)?)\s*[<(]")
# A desktop card is the `case` arm of the transcript's entry switch that draws one of these.
CARD_CASE = re.compile(r"^\s*case '([\w-]+)':")
CARD_DRAWS = re.compile(r"<(?:DecisionCard|YesOrNo|ThreeAnswers)\b")

# The questions the line interface, the editor protocol and the background host put with a layout of
# their own, by the file and the functions in it that write a question's lines, put it or replay it.
OTHER_PROMPTS = {
    Path("crates/cli/src/plain.rs"): re.compile(
        r"^\s*(?:pub(?:\([^)]*\))?\s+)?fn (confirm_\w+|ask_\w+|ask|put)\b"
    ),
    Path("crates/approval/src/lib.rs"): re.compile(r"^\s*pub fn (\w+_lines)\b"),
    Path("crates/ui-bridge/src/acp.rs"): re.compile(
        r"^\s*(?:pub(?:\([^)]*\))?\s+)?fn (ask|pictured)\b"
    ),
    Path("crates/cli/src/host.rs"): re.compile(
        r"^\s*(?:pub(?:\([^)]*\))?\s+)?fn (emit|attach)\b"
    ),
}

# The register of answers kept past the effect they were given for: a table in one clause of the
# prompting spec, and a front matter list saying which row each question and remembered set lands in.
REGISTER = "PROMPT-11"
KEPT_IN = "kept_in"
KEEPS_NOTHING = "nothing"
KEPT_ENTRY = re.compile(r"^([A-Za-z_]+)::([a-z_][a-z0-9_]*):\s*(\S.*)$")
# Each declaration whose members have to be listed, and the shape of a member at its margin. A
# module's questions have no declaration around them, so the whole file is read.
REGISTERED = {
    "Confirmer": (
        Path("crates/agent/src/confirm.rs"),
        re.compile(r"^pub trait Confirmer\s*\{"),
        re.compile(r"^    fn ([a-z_][a-z0-9_]*)\s*[<(]"),
    ),
    "Answers": (
        Path("crates/agent/src/answers.rs"),
        re.compile(r"^pub struct Answers\b[^{]*\{"),
        re.compile(r"^    (?:pub(?:\([a-z:]+\))? )?([a-z_][a-z0-9_]*)\s*:"),
    ),
    "trust_prompt": (
        Path("crates/tui/src/trust_prompt.rs"),
        None,
        ASKS,
    ),
    "Asker": (
        Path("crates/agent/src/servers.rs"),
        re.compile(r"^pub trait Asker\s*\{"),
        re.compile(r"^    fn ([a-z_][a-z0-9_]*)\s*[<(]"),
    ),
}
# Where a kept answer is filed, looked up, or carried across `/cd`, `/clear` and a resume, beside the
# declarations above.
REMEMBERED_SETS = (
    "crates/tui/src/app.rs",
    "crates/tui/src/app/actions.rs",
    "crates/tui/src/state.rs",
    "crates/tui/src/sandbox_command.rs",
    "crates/cli/src/plain.rs",
    "crates/ui-bridge/src/bridge.rs",
    "crates/ui-bridge/src/running.rs",
    "crates/session/src/sessions.rs",
    "crates/agent/src/tools.rs",
    "crates/core/src/policy.rs",
    "crates/core/src/trust.rs",
    "crates/core/src/programs.rs",
    "crates/core/src/remembered.rs",
    "crates/core/src/credentials.rs",
    "crates/core/src/ask.rs",
    "crates/agent/src/remembered.rs",
    "crates/agent/src/granted.rs",
    "crates/agent/src/trusted.rs",
    "crates/agent/src/reach.rs",
    "crates/agent/src/workspace.rs",
    "crates/agent/src/mcp.rs",
    "crates/config/src/mcp.rs",
    "crates/lsp/src/server.rs",
)
EVIDENCE = "Evidence"
CITED_TEST = re.compile(r"verified-by:\s*([^`\s|]+)")
# Only where the cell says it, at its start or after a `;`, so "not accepted: [...]" admits nothing.
ACCEPTED = re.compile(r"(?:^|;\s*)accepted: \[[^\]]*\]\(([^)#\s]+)#known-costs\)")
# A cell that holds a mark rather than a statement.
PLACEHOLDER = re.compile(r"^(?:[-?.\s]*|n/?a|tbd|todo|none)$", re.IGNORECASE)

# The second table of the register: a row for each row above it and a column for each way the world
# changes under a yes. Each cell is statements joined by `;`, and a statement opens with what
# happens and says why.
CHANGES = (
    "Moved",
    "New session",
    "Subject replaced",
    "Other directory",
    "Invocation changed",
    "Declaration changed",
    "More than shown",
)
CHANGE_LEADERS = ("asked again", "not reached", "by design", "accepted")
CHANGE_STATEMENT = re.compile(r"^(" + "|".join(CHANGE_LEADERS) + r"):\s*(.*)$", re.DOTALL)
# A reason shorter than this is a mark, however it is spelled.
CHANGE_REASON_WORDS = 3
# The one test that applies a change to an answer for each cell citing it, and the file whose table
# of cases is read for the row and change each case applies.
CHANGES_TABLE_TEST = "bravebot_agent::kept_answers::changing_the_world_under_a_yes_asks_again"
CHANGES_TABLE_FILE = Path("crates/agent/src/kept_answers.rs")
CHANGES_TABLE_CASE = re.compile(r'Case\s*\{\s*row:\s*"([^"]+)",\s*change:\s*"([^"]+)"', re.DOTALL)


def enclosing(lines, number):
    """The function a line is inside, by walking back to the nearest `fn`.

    A release site says nothing on its own. What matters is whether the function holding it goes on
    to decide something, so every enumerated site carries the name of the function to read.
    """
    for index in range(number - 1, -1, -1):
        found = FUNCTION.search(lines[index])
        if found:
            return found.group(1)
    return "(top level)"


def construction_hits(symbol, sources):
    """Every call of an associated function, matched on the qualified name and nothing else.

    Not `mechanics.guard_sites`, which counts the same symbol to answer a different question. A
    pin has to cover every way a symbol can be reached, so that counts the definition and a bare
    `Labelled::new` handed to `map` as well as the calls. This list is read by a person deciding
    whether each site should exist, and neither of those is a site to decide about.

    An associated function cannot be called on a receiver, so the qualified name with its paren is
    the only way to write a call. The qualifier may carry its generics, `Labelled::<String>::new(`
    and `<Labelled<String>>::new(`, which `check-spec` counts with the plain form, so the list of
    construction sites reads them too.
    """
    literal = f"{symbol}("
    qualifier, _, bare = symbol.rpartition("::")
    hits = []
    for path, lines in sources.items():
        code = mechanics.strip_comments(lines)
        through = (
            mechanics.qualifier_spellings(code, qualifier, re.escape(bare) + r"\s*\(")
            if qualifier and any(qualifier in line for line in code)
            else {}
        )
        for number, raw in enumerate(code, start=1):
            count = raw.count(literal) + through.get(number, 0)
            if count:
                hits.append((str(path), number, raw.strip(), count))
    return hits


def sites_for(symbol, sources):
    """Every use of a symbol, as dicts, with the function each one is in."""
    found = []
    hits = construction_hits(symbol, sources) if symbol in CONSTRUCTORS else mechanics.guard_sites(
        symbol, sources
    )
    for path, number, text, count in hits:
        found.append(
            {
                "path": path,
                "line": number,
                "text": text.strip()[:200],
                "count": count,
                "function": enclosing(sources[Path(path)], number),
                "test_file": is_test_path(path),
                "core": path.startswith("crates/core/"),
            }
        )
    return found


def check_exception_counts():
    """The three documents naming the admitted exceptions have to agree on how many there are.

    `labels.md` is where an exception is recorded, `reviewing-for-the-rule.md` is what a reviewer
    reads before reviewing a label diff, and the security page is what a person reads to learn where
    the rule has exceptions. Where one of them names a different number, a reader meeting an
    exception has to decide between calling a recorded one a violation and assuming the counts
    already vetted it. Both are wrong, and the review document says why: an unlisted exception is
    indistinguishable from a violation. The page counts them twice, in its heading and in the
    sentence under it, and each is compared.
    """
    if not REVIEW_DOC.is_file() or not LABELS_SPEC.is_file():
        return

    def lines_of(path):
        return path.read_text(encoding="utf-8").split("\n") if path.is_file() else []

    counted = {}
    for path in (REVIEW_DOC, LABELS_SPEC):
        for number, raw in enumerate(lines_of(path), start=1):
            found = PLACES.search(raw)
            if found and "untrusted" in raw.lower():
                counted[path] = [(NUMBERS[found.group(1).lower()], number, raw.strip())]
                break
    for number, raw in enumerate(lines_of(SECURITY_PAGE), start=1):
        found = EXCEPTIONS_HEADING.search(raw)
        if not found and "untrusted" in raw.lower():
            found = PLACES_SENTENCE.search(raw)
        if found:
            counted.setdefault(SECURITY_PAGE, []).append(
                (NUMBERS[found.group(1).lower()], number, raw.strip())
            )

    named = (REVIEW_DOC, LABELS_SPEC, SECURITY_PAGE)
    missing = [str(path) for path in named if path not in counted]
    if missing:
        yield finding(
            WARNING,
            "exception-count-unstated",
            "the admitted exceptions are counted nowhere, so a reviewer has nothing to check a "
            "diff against",
            "no sentence counting the admitted exceptions was found in "
            + ", ".join(f"`{one}`" for one in missing),
            "trust",
            "low",
            fix="the count is what a reviewer checks a diff against, so it has to be findable",
        )
        return

    spec = counted[LABELS_SPEC][0]
    for path in (REVIEW_DOC, SECURITY_PAGE):
        stale = [one for one in counted[path] if one[0] != spec[0]]
        if not stale:
            continue
        yield finding(
            ERROR,
            "exception-count-disagreement",
            f"`{path}` counts the admitted exceptions differently from the spec, so a reader checks "
            "a diff against the wrong number and an unnamed one reads as a violation",
            f"`{path}` says {stale[0][0]} places branch on untrusted bytes and "
            f"`{LABELS_SPEC}` names {spec[0]}",
            "trust",
            "low",
            evidence=[f"{path}:{one[1]} {one[2][:120]}" for one in stale]
            + [f"{LABELS_SPEC}:{spec[1]} {spec[2][:120]}"],
            fix="bring the document to the number the spec records, since the spec is where "
            "an exception is written down and the others are what is read before a diff",
        )


def workspace_crates():
    """Each crate under `crates/`: its package name and the dependencies its manifest declares.

    A workspace member is read from its own manifest rather than from the lockfile, because what is
    being held here is what a crate asked for. A transitive copy of a client is somebody else's
    dependency arriving through a crate that never names it, which is not a second egress and not a
    line anyone could have reviewed.
    """
    crates = {}
    for manifest in sorted(Path("crates").glob("*/Cargo.toml")):
        name, deps = manifest.parent.name, set()
        in_package, in_dependencies, in_one_dependency = False, False, False
        for raw in manifest.read_text(encoding="utf-8", errors="replace").split("\n"):
            line = raw.strip()
            if line.startswith("["):
                # A comment may follow a table header, and reading the whole line as the header
                # leaves the parse inside the table before it, which is a dependency table hidden
                # or a development one counted as runtime.
                header = line.split("]", 1)[0] + "]"
                table = DEPENDENCY_TABLE.match(header)
                in_package = header == "[package]"
                # `[dependencies.ureq]` names the dependency in the header, and its body is that
                # one crate's own keys rather than more dependencies.
                in_dependencies = bool(table) and not table.group(1)
                in_one_dependency = bool(table) and bool(table.group(1))
                if in_one_dependency:
                    deps.add(table.group(1))
                continue
            if line.startswith("#"):
                continue
            if in_package:
                stated = PACKAGE_NAME.match(line)
                if stated:
                    name = stated.group(1)
                continue
            if not (in_dependencies or in_one_dependency) or "=" not in line:
                continue
            # `package = "ureq"` is the real crate behind a renamed dependency, whether the rename
            # is an inline table or a table of its own.
            renamed = RENAMED.search(line)
            if renamed:
                deps.add(renamed.group(1))
            if in_dependencies:
                # `ureq.workspace = true` is the same declaration as `ureq = { workspace = true }`,
                # and this tree writes its `[package]` keys that way throughout.
                deps.add(line.split("=", 1)[0].strip().split(".", 1)[0].strip())
        crates[manifest.parent.name] = {"name": name, "deps": deps, "manifest": str(manifest)}
    return crates


def recorded_network_clients():
    """The crates `network-egress.md` admits under `## Known costs` as opening their own socket.

    The spec is the register: NET-1 states the property and the Known costs beside it state the
    exceptions, which is the editorial split this repository already uses. So the permitted set is
    read out of the register rather than written down a second time here, where it would be one
    more list to keep in step.
    """
    if not NET_EGRESS_SPEC.is_file():
        return set()
    named, inside, bullet = set(), False, []
    lines = NET_EGRESS_SPEC.read_text(encoding="utf-8").split("\n") + [""]
    for raw in lines:
        if raw.startswith("## "):
            inside = raw.strip() == KNOWN_COSTS
            continue
        if not inside:
            continue
        if raw.startswith("- ") or not raw.strip():
            joined = " ".join(bullet)
            if OPENS_A_SOCKET.search(joined):
                named.update(WORKSPACE_CRATE.findall(joined))
            bullet = []
        if raw.strip():
            bullet.append(raw.strip())
    joined = " ".join(bullet)
    if OPENS_A_SOCKET.search(joined):
        named.update(WORKSPACE_CRATE.findall(joined))
    return named


def comment_blocks(lines):
    """Every run of comment lines joined into one, with where each piece of it came from.

    A sentence in a doc comment wraps wherever the margin falls, so where a claim breaks is an
    accident of the sentence before it, and a regex over single lines reads half of one. Adding a
    word three paragraphs up is enough to move a claim out of reach of a scan that reads one line.

    Yields the joined text and the offset each source line starts at within it, so a match can be
    reported at the line it is on rather than at the top of the block. A finding at the head of a
    module comment is one a reader has to search for, and it is the excerpt that gets filed.
    """
    block, spans, offset = [], [], 0
    for number, raw in enumerate(lines, start=1):
        stripped = raw.strip()
        if stripped.startswith("//"):
            text = stripped.lstrip("/").lstrip("!").strip()
            if text:
                spans.append((offset, number))
                block.append(text)
                offset += len(text) + 1
            continue
        if block:
            yield " ".join(block), spans
        block, spans, offset = [], [], 0
    if block:
        yield " ".join(block), spans


def line_at(spans, offset):
    """The source line an offset into a joined comment block came from."""
    found = spans[0][1]
    for start, number in spans:
        if start > offset:
            break
        found = number
    return found


def check_network_clients_are_recorded(sources):
    """Which crates may open a socket of their own is the register's to say, not a comment's.

    `bravebot-net` is the policy gate and `network-egress.md`'s Known costs admit the one crate that
    keeps a client beside it. Nothing held that: `.config/deny.toml` asks what a crate is licensed under and
    not whether it may be depended on, `check-spec` reads no manifest, and the only enumeration of a
    second client greps one library's name into a lane prompt. So a third client would arrive with
    every check green, and the first paragraph of the gate crate told a reviewer in advance that it
    could not exist, which is the state `reviewing-for-the-rule.md` says an unlisted exception
    produces: meeting one means choosing between calling it a violation and assuming somebody
    already vetted it.

    The stale direction is a warning rather than an error because it is read out of prose: a bullet
    reworded until it no longer names a crate is drift worth reporting and not worth failing a build
    over, where a manifest naming a client nothing admits is decided.
    """
    crates = workspace_crates()
    by_name = {crate["name"]: crate for crate in crates.values()}
    declaring = {
        crate["name"]: sorted(crate["deps"] & NETWORK_CLIENTS)
        for crate in crates.values()
        if crate["deps"] & NETWORK_CLIENTS
    }
    permitted = recorded_network_clients() | {GATE_CRATE}

    for name in sorted(set(declaring) - permitted):
        clients = ", ".join(f"`{one}`" for one in declaring[name])
        yield finding(
            ERROR,
            "unrecorded-network-client",
            "a crate keeps a network client that the egress register does not admit, so a second "
            "way out of this process arrives unremarked",
            f"`{name}` declares {clients} and `{NET_EGRESS_SPEC}` names it nowhere under "
            f"`{KNOWN_COSTS}`, so nothing says what that traffic carries or what it does not get",
            "trust",
            "low",
            evidence=[
                f"{by_name[name]['manifest']} declares {clients}",
                f"the gate is `{GATE_CRATE}` and {NET_EGRESS_SPEC} admits "
                + (
                    ", ".join(f"`{one}`" for one in sorted(permitted - {GATE_CRATE}))
                    or "no crate beside it"
                ),
            ],
            fix=f"record it under `{KNOWN_COSTS}` in `{NET_EGRESS_SPEC}` with what its traffic "
            "carries and which clauses do not reach it, the way `bravebot-skus` is recorded, or "
            "route it through the gate and drop the dependency",
            gain="a second egress that the gate never sees, reviewed by nobody because the register "
            "a reviewer checks it against does not mention it",
        )

    for name in sorted(permitted - set(declaring) - {GATE_CRATE}):
        yield finding(
            WARNING,
            "network-client-record-is-stale",
            "the egress register admits a second client that no manifest declares, so the standing "
            "exception is for whatever is next given that name",
            f"`{NET_EGRESS_SPEC}` names `{name}` under `{KNOWN_COSTS}` as keeping a client of its "
            "own, and no manifest under `crates/` declares one for it",
            "trust",
            "low",
            fix=f"drop `{name}` from `{KNOWN_COSTS}` in `{NET_EGRESS_SPEC}`, since an admission "
            "nothing uses is a grant decided by nobody",
        )

    declarers = {}
    for crate in crates.values():
        for dependency in crate["deps"]:
            declarers.setdefault(dependency, set()).add(crate["name"])

    for path in sorted(sources):
        if "/tests/" in str(path):
            continue
        owner = crates.get(path.parts[1], {}).get("name", "") if len(path.parts) > 1 else ""
        for text, spans in comment_blocks(sources[path]):
            for match in EXCLUSIVE_DEPENDENCY.finditer(text):
                dependency = match.group(1)
                others = sorted(declarers.get(dependency, set()) - {owner})
                if not others:
                    continue
                number = line_at(spans, match.start())
                excerpt = text[max(0, match.start() - 60) : match.end() + 60]
                yield finding(
                    ERROR,
                    "exclusive-dependency-claim-is-false",
                    "the source claims a dependency is this crate's alone and a manifest in the "
                    "same workspace declares it, so a reviewer is told the exception cannot exist",
                    f"`{path}:{number}` says no other crate depends on `{dependency}`, and "
                    + ", ".join(f"`{one}`" for one in others)
                    + " declares it",
                    "trust",
                    "low",
                    evidence=[f"{path}:{number} {excerpt}"]
                    + [
                        f"{by_name[one]['manifest']} declares `{dependency}`"
                        for one in others
                        if one in by_name
                    ],
                    fix="state the property that holds and point at where the exception is "
                    "recorded, rather than an absolute a reader can check against a manifest and "
                    "find wrong",
                    gain="a reviewer who reads the claim and stops looking, which is what an "
                    "unlisted exception costs",
                )


# The calls `clippy.toml` refuses, which are the ones this tree starts a program with. A path that
# does not resolve in a crate that has the dependency is itself a warning, so a call is listed once
# the tree uses it. `windows_sys` is silent in a crate that does not depend on it.
START_CALLS = (
    "std::process::Command::new",
    "windows_sys::Win32::System::Threading::CreateProcessW",
)
START_LINT = "clippy::disallowed_methods"
# The production files that hold a mark, with how many each holds and why. A program is started with
# `bravebot_sandbox::programs::start`, which takes a `Resolved` that only a lookup or a named
# constructor builds, and the `PATH` and variables the program is given, so a mark anywhere else is
# a start that skipped all three. What stays marked is `start` itself, `CreateProcessW`, which `start`
# does not wrap, and a build script, which cannot depend on `bravebot-sandbox`. A file holds the
# number written here and no more, so a second start beside one of these is a change to this list
# that a reviewer reads.
START_MARKS_ALLOWED = {
    "crates/sandbox/src/programs.rs": (1, "`start`, the one `Command::new` of a program"),
    "crates/sandbox/src/windows/appcontainer.rs": (
        1,
        "the command line a caller asked to run, created inside an AppContainer",
    ),
    "crates/stamp/build.rs": (1, "a build script, run once by the person building"),
}
# Allowing a group that holds the lint, or every warning, refuses nothing either.
WIDE_ALLOW = re.compile(r"\b(?:allow|expect)\s*\([^()]*\b(?:clippy::style|clippy::all|warnings)\b")
REASON = re.compile(r'\breason\s*=\s*"((?:[^"\\]|\\.)*)"', re.DOTALL)
TEST_ONLY = re.compile(r"#!\[\s*cfg_attr\(\s*test\s*,")
HOLDS_ITEMS = re.compile(r"(?:pub(?:\([^)]*\))?\s+)?(?:mod|impl|trait|extern)\b")
LINT_ALLOWED_BY_CONFIG = re.compile(r'disallowed_methods\s*=\s*(?:"allow"|\{[^}]*level\s*=\s*"allow")')


def attribute_around(text, offset):
    """The attribute holding `offset`, as `(start, end)`, or `None` where none does.

    Brackets are matched with strings skipped, since a reason may hold a `]`.
    """
    start = max(text.rfind("#[", 0, offset), text.rfind("#![", 0, offset))
    if start < 0:
        return None
    depth, index, in_string = 0, text.index("[", start), False
    while index < len(text):
        char = text[index]
        if in_string:
            if char == "\\":
                index += 1
            elif char == '"':
                in_string = False
        elif char == '"':
            in_string = True
        elif char == "[":
            depth += 1
        elif char == "]":
            depth -= 1
            if depth == 0:
                return (start, index + 1) if index >= offset else None
        index += 1
    return None


def refused_calls():
    """The calls `clippy.toml` lists under `disallowed-methods`, none where it cannot be read."""
    try:
        config = tomllib.loads(Path("clippy.toml").read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError):
        return set()
    listed = config.get("disallowed-methods", [])
    return {one if isinstance(one, str) else one.get("path") for one in listed}


def hiding_the_refusal():
    """What makes clippy read something other than `clippy.toml`, or turns the lint off beside it.

    Clippy reads the nearest configuration file at or above a crate's manifest and does not merge a
    second one into it. A file deeper than a manifest's directory is read for nothing.
    """
    manifests = sorted(Path("crates").rglob("Cargo.toml"))
    for directory in [Path("crates"), *(one.parent for one in manifests)]:
        for name in ("clippy.toml", ".clippy.toml"):
            if (directory / name).is_file():
                yield (
                    directory / name,
                    "is read by clippy for the crates beneath it, and the root `clippy.toml` is not",
                )
    if Path(".clippy.toml").is_file():
        yield Path(".clippy.toml"), "is read by clippy before the root `clippy.toml`"
    for one in [Path("Cargo.toml"), *manifests, Path(".cargo/config.toml"), Path(".cargo/config")]:
        if not one.is_file():
            continue
        text = one.read_text(encoding="utf-8", errors="replace")
        if "CLIPPY_CONF_DIR" in text or LINT_ALLOWED_BY_CONFIG.search(text):
            yield one, "moves the configuration clippy reads or allows the lint"


def check_process_starts_are_marked(sources):
    """A program bravebot starts itself is refused by clippy, whatever names it, unless marked.

    SANDBOX-30 keeps the programs bravebot starts unconfined from being a file a confined stage
    wrote into a `PATH` directory. It was applied one report at a time (`aws`, the clipboard tools,
    hooks, language servers, the editor, the inhibitor's `cat`, `doctor --push-identity`, the
    workflow stages), because nothing asked of a new spawn whether it was resolved first. A check
    that read `Command::new("name")` saw a string literal and nothing else, so a name held in a
    variable and a start through a helper shipped. `clippy.toml` refuses the call itself, and
    `make check` runs clippy over every target, so a start names who chose its program in a mark
    beside it and a reviewer reads each one in the diff.

    What this decides is what clippy cannot: that the ban is still configured, that nothing makes
    a crate read another configuration, that a mark carries a reason, that a mark covers a
    start and not a crate or a module, and that a mark in production code is in a file that
    `START_MARKS_ALLOWED` lists. Every other start goes through
    `bravebot_sandbox::programs::start`, which takes a `Resolved` that a lookup or a named
    constructor builds, so a new spawn is that call and no mark.
    """
    marked = {}
    yield from start_refusal_findings()
    yield from start_mark_findings(sources, marked)
    yield from start_allowance_findings(sources, marked)


def start_refusal_findings():
    """The clippy configuration that refuses a program start is still in place."""
    missing = [call for call in START_CALLS if call not in refused_calls()]
    if missing:
        yield finding(
            ERROR,
            "process-start-not-refused",
            "nothing refuses a program started by a variable or through a helper, so the next "
            "spawn is found by a report",
            "`clippy.toml` does not list "
            + ", ".join(f"`{call}`" for call in missing)
            + " under `disallowed-methods`",
            "sandbox",
            "high",
            evidence=["clippy.toml"],
            fix="list each in `disallowed-methods` in `clippy.toml` "
            "([SANDBOX-30](docs/specs/sandboxing.md#SANDBOX-30))",
            gain="a stage-written program run with the person's access to `~/.ssh` and `~/.aws`",
        )
    for one, what in hiding_the_refusal():
        yield finding(
            ERROR,
            "process-start-refusal-hidden",
            "clippy is made to read a configuration other than the one refusing program starts",
            f"`{one}` {what}",
            "sandbox",
            "high",
            evidence=[str(one)],
            fix="move its settings into the `clippy.toml` at the root and remove it",
            gain="a crate whose spawns no lint reads",
        )


def start_mark_findings(sources, marked):
    """Each mark beside a start: what it covers, where it is, whether it says why.

    Counts the marks in production code per file into `marked`.
    """
    for path in sorted(sources):
        raw = "\n".join(sources[path])
        if START_LINT not in raw and not WIDE_ALLOW.search(raw):
            continue
        text = "\n".join(mechanics.strip_comments(sources[path]))
        seen = set()
        for found in [*re.finditer(re.escape(START_LINT), text), *WIDE_ALLOW.finditer(text)]:
            around = attribute_around(text, found.start())
            if around is None or around in seen:
                continue
            seen.add(around)
            attribute = text[around[0] : around[1]]
            if not re.search(r"\b(?:allow|expect)\s*\(", attribute):
                continue
            number = text.count("\n", 0, around[0]) + 1
            shown = [f"{path}:{number} {' '.join(attribute.split())[:160]}"]
            inner = attribute.startswith("#![")
            test_only = (
                bool(TEST_ONLY.match(attribute))
                or "tests" in path.parts
                or "test-support" in path.parts
            )
            rest = text[around[1] :]
            while following := re.match(r"\s*#\[[^\]]*\]", rest):
                rest = rest[following.end() :]
            if not test_only and (
                inner or WIDE_ALLOW.search(attribute) or HOLDS_ITEMS.match(rest.lstrip())
            ):
                yield finding(
                    ERROR,
                    "process-start-mark-too-wide",
                    "an allow covering a crate, a module, an impl or a whole lint group lifts the "
                    "refusal from every start inside it, so none of them is read in a diff",
                    f"`{path}:{number}` allows the refusal for more than one start",
                    "sandbox",
                    "high",
                    evidence=shown,
                    fix="put `allow(clippy::disallowed_methods, reason = \"...\")` on the statement or "
                    "function that starts the program; only `#![cfg_attr(test, allow(...))]` and a "
                    "file under `tests` may allow more ([SANDBOX-30](docs/specs/sandboxing.md#SANDBOX-30))",
                    gain="a crate whose spawns are all unreviewed",
                )
            if START_LINT not in attribute:
                continue
            if not test_only:
                marked[path.as_posix()] = marked.get(path.as_posix(), 0) + 1
            if not test_only and path.as_posix() not in START_MARKS_ALLOWED:
                yield finding(
                    ERROR,
                    "process-start-mark-outside-start",
                    "a program started with a mark and not through `programs::start` skips the "
                    "lookup and the environment rules every start is given",
                    f"`{path}:{number}` marks a start in a file that `START_MARKS_ALLOWED` does not "
                    "list",
                    "sandbox",
                    "high",
                    evidence=shown,
                    fix="resolve the program with `bravebot_sandbox::programs` (`Resolved::find`, or "
                    "`Resolved::own_executable`, `named_by_person`, `found_earlier`, "
                    "`written_in_source` or `to_confine` where no lookup is involved) and start it "
                    "with `programs::start`, which takes the environment and the `PATH` the program "
                    "is given as arguments, or for a test allow the lint at the crate root with "
                    "`#![cfg_attr(test, allow(...))]` "
                    "([SANDBOX-30](docs/specs/sandboxing.md#SANDBOX-30))",
                    gain="a start whose program and environment nobody had to choose",
                )
            reason = REASON.search(attribute)
            if reason and re.sub(r"\\\n\s*", "", reason.group(1)).strip():
                continue
            yield finding(
                ERROR,
                "process-start-mark-without-reason",
                "a start allowed without saying who chose the program leaves a reviewer nothing "
                "to read",
                f"`{path}:{number}` allows `{START_LINT}` with no reason",
                "sandbox",
                "high",
                evidence=shown,
                fix="add `reason = \"...\"` saying who chose the program, for a start that cannot "
                "call `bravebot_sandbox::programs::start` "
                "([SANDBOX-30](docs/specs/sandboxing.md#SANDBOX-30))",
                gain="a mark nobody has to justify, which is how a spawn goes unreviewed",
            )


def start_allowance_findings(sources, marked):
    """Each file `START_MARKS_ALLOWED` lists holds as many marks as it admits."""
    for allowed, (expected, why) in START_MARKS_ALLOWED.items():
        if Path(allowed) not in sources:
            continue
        held = marked.get(allowed, 0)
        if held < expected:
            yield finding(
                ERROR,
                "process-start-allowance-unused",
                "a file listed as holding marks holds fewer, so the list admits a mark nobody has "
                "written",
                f"`{allowed}` is in `START_MARKS_ALLOWED` for {why} with {expected} "
                f"mark{'s' if expected != 1 else ''} and holds {held}",
                "sandbox",
                "medium",
                evidence=[allowed],
                fix="lower the count, or remove the file, in `START_MARKS_ALLOWED` in "
                "`agents/skills/security-audit/security-audit.py`",
                gain="a start marked in a file the list still admits, unread",
            )
        elif held > expected:
            yield finding(
                ERROR,
                "process-start-mark-count",
                "a second start marked in a file the list admits skips the lookup and the "
                "environment rules, and no start outside `start` is read in the diff",
                f"`{allowed}` is in `START_MARKS_ALLOWED` for {why} with {expected} "
                f"mark{'s' if expected != 1 else ''} and holds {held}",
                "sandbox",
                "high",
                evidence=[allowed],
                fix="start the program with `bravebot_sandbox::programs::start`, or raise the "
                "count in `START_MARKS_ALLOWED` in `agents/skills/security-audit/security-audit.py` "
                "and say why in the pull request "
                "([SANDBOX-30](docs/specs/sandboxing.md#SANDBOX-30))",
                gain="a start whose program and environment nobody had to choose",
            )


def use_lines(lines):
    """The numbers of the lines that are part of a `use` statement, which names a lookup without making one."""
    inside, open_use = set(), False
    for number, raw in enumerate(mechanics.strip_comments(lines), start=1):
        if open_use or USE_STATEMENT.match(raw):
            inside.add(number)
            open_use = ";" not in raw
    return inside


def program_lookups(sources):
    """Every lookup of a program by name outside the tests, with the function it is in.

    A lookup is `programs::find`, `find_on`, `find_in`, `find_in_with` or `resolve` under any prefix,
    `Resolved::find` or `Resolved::find_on`, or the bare name of one of those in a file that imports
    that name from `programs`, written as a call or as a value (`.map(programs::find)`). A `use` line
    is not a lookup. The definitions in `programs.rs` are not lookups.
    """
    found = []
    for path, lines in sources.items():
        if is_test_path(path) or path == PROGRAMS_FILE:
            continue
        text = "\n".join(mechanics.strip_comments(lines))
        bare = [LOOKUP_BARE[name] for name in LOOKUP_NAMES if LOOKUP_IMPORT[name].search(text)]
        imports = use_lines(lines)
        for number, raw in code_lines(lines):
            if number in imports:
                continue
            if LOOKUP_QUALIFIED.search(raw) or any(pattern.search(raw) for pattern in bare):
                found.append(site_at(path, lines, number, raw))
    return found


def program_import_aliases(sources):
    """Every `use` outside the tests that renames a name from `programs` or imports all of it.

    The statement is read whole, so a `use` that wraps over lines is read the same as one that does not.
    """
    found = []
    for path, lines in sources.items():
        if is_test_path(path) or path == PROGRAMS_FILE:
            continue
        kept = dict(code_lines(lines))
        statement = []
        for number in sorted(use_lines(lines) & set(kept)):
            statement.append(kept[number])
            if ";" in kept[number]:
                if LOOKUP_ALIAS.search(" ".join(statement)):
                    found.append(site_at(path, lines, number, kept[number]))
                statement = []
    return found


def lookup_findings(sources):
    """A lookup in a file `LOOKUPS_LISTED` does not name, or beyond its count, is an error.

    A lookup in a command that opens no session searches `PATH` with whatever directories the
    process recorded, and `main` records the one it was run in before it chooses a command. A new
    lookup is a new place that has to be read for which directory was recorded when it runs
    (SANDBOX-30), so a file holds the number written here and a reviewer reads a change to it.
    """
    held = {}
    for site in program_lookups(sources):
        held[site["path"]] = held.get(site["path"], 0) + 1
    for path, count in sorted(held.items()):
        expected = LOOKUPS_LISTED.get(path)
        if expected is None or count != expected[0]:
            yield finding(
                ERROR,
                "program-lookup-unlisted",
                "a lookup of a program by name that `LOOKUPS_LISTED` does not count is a place "
                "nobody read for the directories recorded when it runs",
                f"`{path}` holds {count} lookup{'s' if count != 1 else ''} and "
                + ("is not in `LOOKUPS_LISTED`" if expected is None else f"`LOOKUPS_LISTED` counts {expected[0]}"),
                "sandbox",
                "high",
                evidence=[path],
                fix="read what is recorded before the lookup runs (`keep_out_with_checkout` for a "
                "session, `main` for a command with none), then add the file or change its count "
                "in `LOOKUPS_LISTED` in `agents/skills/security-audit/security-audit.py` and say "
                "why in the pull request ([SANDBOX-30](docs/specs/sandboxing.md#SANDBOX-30))",
                gain="a program found in a checkout's `bin` by a command that recorded no directory",
            )
    for path in sorted(set(LOOKUPS_LISTED) - set(held)):
        if Path(path) in sources:
            yield finding(
                ERROR,
                "program-lookup-allowance-unused",
                "a file listed as holding lookups holds none, so the list admits one nobody wrote",
                f"`{path}` is in `LOOKUPS_LISTED` for {LOOKUPS_LISTED[path][1]} and holds none",
                "sandbox",
                "medium",
                evidence=[path],
                fix="remove the file from `LOOKUPS_LISTED` in "
                "`agents/skills/security-audit/security-audit.py`",
                gain="a lookup added to a file the list still admits, unread",
            )
    for site in program_import_aliases(sources):
        yield finding(
            ERROR,
            "program-lookup-alias",
            "an import of `programs` that renames it or takes every name hides a lookup written "
            "through the new name from the count",
            f"`{site['path']}:{site['line']}` imports `programs` with `as` or `*`: {site['text']}",
            "sandbox",
            "high",
            evidence=[f"{site['path']}:{site['line']}"],
            fix="import each name from `programs` by its own name, so the lookups of the file are "
            "counted ([SANDBOX-30](docs/specs/sandboxing.md#SANDBOX-30))",
            gain="a lookup the count cannot see",
        )


def private_walks(sources):
    """Every walk of a `PATH`-shaped list outside the tests and outside `programs.rs`."""
    return [
        site_at(path, lines, number, raw)
        for path, lines in sources.items()
        if not is_test_path(path) and path != PROGRAMS_FILE
        for number, raw in code_lines(lines)
        if WALK.search(raw)
    ]


def walk_findings(sources):
    """A private walk of `PATH` in a file `WALKS_LISTED` does not name, or beyond its count, is an error.

    A walk counts when its answer can decide which program a start runs or whether one is started, so
    the code that finds a program without `programs::find` is read for which directories were
    recorded when it runs, as a lookup is (SANDBOX-30).
    """
    held = {}
    for site in private_walks(sources):
        held[site["path"]] = held.get(site["path"], 0) + 1
    for path, count in sorted(held.items()):
        expected = WALKS_LISTED.get(path)
        if expected is None or count != expected[0]:
            yield finding(
                ERROR,
                "program-walk-unlisted",
                "a walk of `PATH` that `WALKS_LISTED` does not count is a place nobody read for "
                "whether its answer chooses a program",
                f"`{path}` holds {count} walk{'s' if count != 1 else ''} and "
                + ("is not in `WALKS_LISTED`" if expected is None else f"`WALKS_LISTED` counts {expected[0]}"),
                "sandbox",
                "high",
                evidence=[path],
                fix="read whether the walk chooses a program or decides that one is started: if it does, "
                "use `programs::find` or list the file in `LOOKUPS_LISTED`; if not, add the file or "
                "change its count in `WALKS_LISTED` in "
                "`agents/skills/security-audit/security-audit.py` and say why in the pull request "
                "([SANDBOX-30](docs/specs/sandboxing.md#SANDBOX-30))",
                gain="a program found in a checkout's `bin` by a walk nobody read",
            )
    for path in sorted(set(WALKS_LISTED) - set(held)):
        if Path(path) in sources:
            yield finding(
                ERROR,
                "program-walk-allowance-unused",
                "a file listed as holding a walk holds none, so the list admits one nobody wrote",
                f"`{path}` is in `WALKS_LISTED` for {WALKS_LISTED[path][1]} and holds none",
                "sandbox",
                "medium",
                evidence=[path],
                fix="remove the file from `WALKS_LISTED` in "
                "`agents/skills/security-audit/security-audit.py`",
                gain="a walk added to a file the list still admits, unread",
            )


def record_findings(sources):
    """`main` records the directory it was run in before it looks anything up or chooses a command.

    Every command that looks a program up and opens no session (`auth`, `schedule`, `doctor`)
    relies on that one call. Three things are read, in `fn main` of `RECORD_IN`: the call is there,
    it is before `match args.first()`, and every call written before it is one of
    `PRE_RECORD_CALLS`, none of which looks a program up. A helper `main` calls first, or a lookup
    written there, is an error until a reviewer adds it to the list with the reason it is safe.

    The second call, in the deep link path after the process moved to the directory the link names,
    is not read by this check.
    """
    lines = sources.get(RECORD_IN)
    if lines is None:
        return
    code = list(code_lines(lines))
    opened = next((n for n, raw in code if RECORD_MAIN.search(raw)), None)
    after, depth, begun = [], 0, False
    for n, raw in code:
        if opened is None or n < opened:
            continue
        text = STRING_LITERAL.sub('""', raw)
        if n > opened:
            after.append((n, raw))
        depth += text.count("{") - text.count("}")
        begun = begun or "{" in text
        if begun and depth <= 0:
            break
    recorded = next((n for n, raw in after if RECORD_CALL.search(raw)), None)
    choosing = next((n for n, raw in after if RECORD_BEFORE.search(raw)), None)
    if recorded is None or choosing is None or recorded > choosing:
        yield finding(
            ERROR,
            "program-lookup-record-missing",
            "a command that opens no session looks a program up without the directory it was run "
            "in having been recorded",
            f"`fn main` in `{RECORD_IN}` does not call `keep_out_where_this_ran()` before it "
            "matches the command",
            "sandbox",
            "high",
            evidence=[str(RECORD_IN)],
            fix="call `keep_out_where_this_ran()` before `match args.first()` in `main` "
            "([SANDBOX-30](docs/specs/sandboxing.md#SANDBOX-30))",
            gain="a program found in the checkout a command was run in",
        )
        return
    for number, raw in after:
        if number >= recorded:
            break
        text = STRING_LITERAL.sub('""', raw)
        called = [
            name
            for name in RECORD_CALLED.findall(text)
            if name.rsplit("::", 1)[-1] not in PRE_RECORD_CALLS and name not in RECORD_SYNTAX
        ]
        if "programs::" in text or called:
            yield finding(
                ERROR,
                "program-lookup-before-record",
                "a call that runs before `main` records the directory it was run in can look a "
                "program up without that directory excluded",
                f"`{RECORD_IN}:{number}` calls {', '.join(f'`{name}`' for name in called) or 'into `programs`'} "
                "before `keep_out_where_this_ran()`",
                "sandbox",
                "high",
                evidence=[f"{RECORD_IN}:{number}"],
                fix="move the call after `keep_out_where_this_ran()` in `main`, or add its name to "
                "`PRE_RECORD_CALLS` in `agents/skills/security-audit/security-audit.py` with the "
                "reason it looks no program up ([SANDBOX-30](docs/specs/sandboxing.md#SANDBOX-30))",
                gain="a program found in the checkout a command was run in",
            )


def check_program_lookups_follow_the_record(sources):
    """A lookup of a program is in a file whose count is listed, nothing that can look one up runs
    before `main` records, and a walk of `PATH` is in a file whose count is listed."""
    yield from record_findings(sources)
    yield from lookup_findings(sources)
    yield from walk_findings(sources)


def paragraphs(lines):
    """Every block between blank lines, joined into one line, with the line it starts at.

    A sentence in a document wraps wherever the margin falls, so a regex over single lines reads
    half of one and a count written either side of a break is invisible.
    """
    start, held = 0, []
    for number, raw in enumerate(lines, start=1):
        if raw.strip():
            if not held:
                start = number
            held.append(raw.strip())
            continue
        if held:
            yield start, " ".join(held)
            held = []
    if held:
        yield start, " ".join(held)


def clause_body(lines, clause):
    """The lines of one clause, from its anchor to the next clause or heading."""
    anchor = f'<a id="{clause}">'
    body = []
    for raw in lines:
        # Past the clause's own title, since that follows the anchor it belongs to.
        if len(body) > 1 and (raw.lstrip().startswith("<a id=") or raw.startswith("#")):
            break
        if body or anchor in raw:
            body.append(raw)
    return body


def tables(lines):
    """Every table in `lines`, each one its rows, header first, each row its cells.

    The dashes under a header are dropped, so what comes back is what a table says rather than how
    it is drawn.
    """
    found = []
    rows = []
    for raw in lines:
        stripped = raw.strip()
        if not stripped.startswith("|"):
            if rows:
                found.append(rows)
                rows = []
            continue
        cells = [cell.strip() for cell in stripped.strip("|").split("|")]
        if all(set(cell) <= set("-: ") for cell in cells) and any("-" in cell for cell in cells):
            continue
        rows.append(cells)
    if rows:
        found.append(rows)
    return found


def table(lines):
    """The rows of the first table in `lines`, header first, each one its cells."""
    found = tables(lines)
    return found[0] if found else []


def table_rows(lines):
    """The data rows of the first table in `lines`: what the table asserts, without its header."""
    return table(lines)[1:]


def check_prompt_split():
    """The clause and the register leave the same number of prompts out of a verdict's reach.

    `CHECK-12` is where the split is decided: its table names every prompt a check runs for and says
    of each whether a safe verdict answers it. The third Known cost in `labels.md` is what a
    reviewer meeting a branch on a verdict reads instead, and it counts the prompts the mode does
    not reach.
    Either way the two disagree is a finding. A register short of the clause leaves a live branch
    site unlisted, and `reviewing-for-the-rule.md` makes an unlisted exception indistinguishable
    from a violation, which is how a genuinely new branch passes a review as already admitted. A
    register past the clause is the other half: it admits a prompt the clause says still asks.
    """
    if not VETTING_SPEC.is_file() or not LABELS_SPEC.is_file():
        return

    clause = clause_body(VETTING_SPEC.read_text(encoding="utf-8").split("\n"), PROMPT_SPLIT)
    rows = table_rows(clause)
    answered = [row for row in rows if any(ANSWERED in cell for cell in row)]

    # The first such sentence in the document, as the exception count above is read: there is one,
    # and a second would be making the same claim about the same three prompts.
    counted = None
    for number, paragraph in paragraphs(LABELS_SPEC.read_text(encoding="utf-8").split("\n")):
        found = OUT_OF_REACH.search(paragraph)
        if found:
            counted = (NUMBERS[found.group(1).lower()], number, found.group(0))
            break

    if not rows or not answered or counted is None:
        missing = []
        if not rows:
            missing.append(f"`{VETTING_SPEC}` has no table under {PROMPT_SPLIT}")
        elif not answered:
            missing.append(
                f"no row of {PROMPT_SPLIT}'s table says `{ANSWERED}`, so the cell this reads no "
                "longer says which prompts the mode reaches"
            )
        if counted is None:
            missing.append(f"`{LABELS_SPEC}` counts no prompts a check runs for")
        yield finding(
            WARNING,
            "prompt-split-unstated",
            "the prompts a verdict may answer are counted in only one of the two documents, so "
            "nothing holds them to one split",
            " and ".join(missing),
            "trust",
            "low",
            fix=f"state the split in both: {PROMPT_SPLIT}'s table is where it is decided and the "
            f"third Known cost in `{LABELS_SPEC}` is what a reviewer reads",
        )
        return

    reach = len(rows) - len(answered)
    if counted[0] != reach:
        yield finding(
            ERROR,
            "prompt-split-disagreement",
            "the register and the clause count a different number of prompts out of a verdict's "
            "reach, so an admitted branch and an unlisted one read alike",
            f"{PROMPT_SPLIT} gives a safe verdict {len(answered)} of the {len(rows)} prompts a "
            f"check runs for, leaving {reach} out of reach, and `{LABELS_SPEC}` says {counted[0]}",
            "trust",
            "low",
            evidence=[
                f"{VETTING_SPEC} {PROMPT_SPLIT}: "
                + "; ".join(f"{row[0][:60]} -> {row[-1][:40]}" for row in rows),
                f"{LABELS_SPEC}:{counted[1]} {counted[2][:120]}",
            ],
            fix=f"bring the Known cost to {PROMPT_SPLIT}'s split, which is where it is decided and "
            "which the code follows",
            gain="a branch on a verdict is read against a list that does not describe the code: "
            "short of the clause, it makes a live site look unadmitted and the next unadmitted one "
            "look live; past it, it admits a prompt the clause says still asks",
        )


def check_exhaustive_reader_docs(sources):
    """A field doc claiming to name every reader of the field has to name every reader of it.

    `Read by ... and by nothing else` is the claim, and a reviewer meeting a branch on the field
    reads it rather than grepping for the other sites. A second reader landing without touching the
    doc turns it into a reason to believe the site in front of them is the only one, which is worse
    than no claim at all.

    Read within the file that declares the field, since a field name is not unique in a tree and a
    match on `.name` elsewhere is as likely to be another struct's. Two bounds come with that: a
    reader in another file is out of reach, and two structs in one file sharing a field name are
    read as one. The doc is still where a reader is recorded, in either case.

    Only the claim is checked, not its converse. A name in it that reads nothing here reads
    something in another file as readily as it reads nothing at all, and this cannot tell those
    apart.
    """
    for path, lines in sources.items():
        stripped = None
        for number, raw in enumerate(lines, start=1):
            field = FIELD_DECLARATION.match(raw)
            if not field:
                continue
            doc = []
            index = number - 2
            while index >= 0 and ATTRIBUTE.match(lines[index]):
                index -= 1
            while index >= 0 and DOC_LINE.match(lines[index]):
                doc.append(DOC_LINE.match(lines[index]).group(1).strip())
                index -= 1
            claim = CLAIM.search(" ".join(reversed(doc)))
            if claim is None:
                continue

            named = set(NAMED.findall(claim.group(1)))
            if stripped is None:
                stripped = mechanics.strip_comments(lines)
            reads = re.compile(r"\.\s*" + field.group(1) + r"\b(?!\s*\()")
            unnamed = {}
            for other, text in enumerate(stripped, start=1):
                if other == number or not reads.search(text):
                    continue
                if other in test_lines(sources[path]):
                    continue
                inside = enclosing(stripped, other)
                if inside not in named:
                    unnamed.setdefault(inside, other)
            if not unnamed:
                continue

            yield finding(
                ERROR,
                "reader-doc-incomplete",
                f"the doc on {field.group(1)} says it names every reader of it and does not, so a "
                "second branch on the field reads as the only one",
                f"`{field.group(1)}` in `{path}` is documented as read by "
                + ", ".join(f"`{one}`" for one in sorted(named))
                + " and by nothing else, and is read by "
                + ", ".join(f"`{one}`" for one in sorted(unnamed))
                + " as well",
                "trust",
                "low",
                evidence=[
                    f"{path}:{line} {lines[line - 1].strip()[:120]}"
                    for line in sorted(unnamed.values())
                ],
                fix="name every reader in the doc, or drop the claim that it names them all",
                gain="a reviewer checking one branch against the field's own documentation is told "
                "the other branches do not exist",
            )


def _mask(text):
    """`text` with every comment, string, raw string and character literal blanked, newlines kept.

    A brace or the word `fn` inside one is not code, and the blanked text has the same line
    numbers as the original, so a position found in it is a position in the file.
    """
    return LITERALS.sub(lambda found: re.sub(r"[^\n]", " ", found.group(0)), text)


def _item_extent(text, start):
    """The end of the item whose name ends at `start`: the `;` of a unit or tuple item, or the
    bracket that closes its first body, with every bracket kind counted."""
    depth = 0
    for at in range(start, len(text)):
        char = text[at]
        if char in "{([":
            depth += 1
        elif char in "})]":
            depth -= 1
            if depth <= 0:
                return at
        elif char == ";" and depth == 0:
            return at
    return len(text)


def _labelled_names(sources):
    """Every name that stands for a `Labelled`: the type itself, each `type` alias that names one
    (found again for an alias of an alias), and each struct or enum declared in a file that
    declares `Labelled` whose body names one.

    A wrapper is read only beside the declaration because the fields are private: a type in another
    file can hold a `Labelled` and has no way to reach its content, so an implementation for it
    reaches nothing. An alias is read wherever it is, since it is the same type.
    """
    masked = {path: _mask("\n".join(lines)) for path, lines in sources.items()}
    names = {"Labelled"}
    aliases = [
        (found.group(1), found.group(2))
        for text in masked.values()
        if "type" in text
        for found in TYPE_ALIAS.finditer(text)
    ]
    wrappers = []
    for text in masked.values():
        if not any(STRUCT_LABELLED.match(line) for line in text.split("\n")):
            continue
        for found in TYPE_DECLARATION.finditer(text):
            if found.group(1) != "Labelled":
                wrappers.append((found.group(1), text[found.end():_item_extent(text, found.end())]))
    grew = True
    while grew:
        grew = False
        for name, body in aliases + wrappers:
            if name not in names and any(word in names for word in re.findall(r"\w+", body)):
                names.add(name)
                grew = True
    return names


def _generic_parameters(generics):
    """The names an `impl`'s own generic list declares: `T` and `a` in `<'a, T: Clone, U = u8>`."""
    inner = generics[1:-1] if generics.startswith("<") else ""
    parts, depth, current = [], 0, ""
    for char in inner:
        depth += char in "<([" 
        depth -= char in ">)]"
        if char == "," and depth == 0:
            parts.append(current)
            current = ""
        else:
            current += char
    parts.append(current)
    names = []
    for part in parts:
        found = re.match(r"\s*(?:const\s+)?'?(\w+)", part)
        if found:
            names.append(found.group(1))
    return names


def _impl_header(text, names, declares):
    """What an `impl` header makes of `Labelled`, as `(kind, name)`, or None when it is not about it.

    `kind` is "trait" for a trait implemented for a type that names `Labelled` or one of `names`,
    whatever reference, `Box` or path it is written behind, with the trait as `name`. It is
    "inherent" for the type's own block, which has no name. It is "argument" for an implementation
    for another type whose trait takes a `Labelled`, such as `From<Labelled<String>> for String`,
    with the trait and its arguments as `name`. It is "unresolved" for an implementation whose
    subject is one of its own generic parameters or a projection such as `<A as B>::C`, in the file
    that declares `Labelled` only, since only there are its private fields in reach: the check
    cannot tell it from an implementation for `Labelled`, and says so rather than passing it.
    A `Labelled` in the generics or the `where` clause is a bound on the implementation and is not
    read.

    `text` starts at the `impl` keyword, with comments and literals already blanked. Generics are
    skipped by counting angle brackets, so a bound such as `T: AsRef<str>` does not end them
    early, and the header runs to the first `{` or `where` at the top level, which lets it wrap
    over any number of lines.
    """
    rest = text[len("impl"):].lstrip()
    generics = ""
    if rest.startswith("<"):
        depth = 0
        for at, char in enumerate(rest):
            depth += char == "<"
            depth -= char == ">" and rest[at - 1] != "-"
            if depth == 0:
                generics, rest = rest[: at + 1], rest[at + 1:]
                break
    header = re.split(r"\{|\bwhere\b", rest, maxsplit=1)[0]
    header = " ".join(header.split())
    mentions = re.compile(r"\b(?:" + "|".join(sorted(map(re.escape, names))) + r")\b")
    found = re.match(r"(.+?)\s+for\s+(.+)", header)
    subject = found.group(2).strip() if found else header
    if mentions.search(subject):
        return ("trait", found.group(1).strip()) if found else ("inherent", None)
    if found and mentions.search(found.group(1)):
        return ("argument", found.group(1).strip())
    if declares:
        bare = re.sub(r"^&\s*(?:'\w+\s+)?(?:mut\s+)?", "", subject)
        if bare.startswith("<") or "$" in bare or bare in _generic_parameters(generics):
            return ("unresolved", header)
    return None


QUALIFIERS = re.compile(
    r"(?P<visibility>pub(?:\s*\([^)]*\))?\s+)?(?P<qualifiers>(?:(?:const|async|unsafe|extern)\s+)*)\Z"
)


def _tidy(text):
    """A signature with its whitespace made one space and none beside a bracket or before a comma,
    so a wrapped signature, one with a trailing comma and one on a single line read the same."""
    text = " ".join(text.split())
    text = re.sub(r"\s*([(),:<>])\s*", r"\1", text)
    text = re.sub(r",\)", ")", text)
    return re.sub(r"([,:])(?=\S)", r"\1 ", text).replace("->", " -> ").replace("  ", " ").strip()


def _inherent_functions(text, start):
    """The `(line index, name, visibility, signature)` of each function declared directly in the
    block that the `impl` at character `start` of `text` opens, found by brace depth.

    `text` has had its comments and literals blanked by `_mask`, so a brace in a raw string, a
    string or a character literal does not count and neither does `fn` in one. A function nested in
    another function's body is not one the type has. The signature runs from the qualifiers in
    front of `fn` to the `{` or `;` that ends it, and the visibility is what stands in front of
    those (`pub`, `pub(crate)`, or nothing).
    """
    opened = text.find("{", start)
    if opened < 0:
        return
    depth = 0
    for token in IMPL_TOKEN.finditer(text, opened):
        if token.group("brace"):
            depth += 1 if token.group("brace") == "{" else -1
            if depth == 0:
                return
        elif token.group("fn") and depth == 1:
            front = QUALIFIERS.search(text[: token.start()])
            visibility = _tidy(front.group("visibility") or "") if front else ""
            qualifiers = (front.group("qualifiers") if front else "") or ""
            ends, nest = token.end(), 0
            for at in range(token.end(), len(text)):
                if text[at] in "([":
                    nest += 1
                elif text[at] in ")]":
                    nest -= 1
                elif nest == 0 and text[at] in "{;":
                    ends = at
                    break
            signature = _tidy(qualifiers + text[token.start():ends])
            yield text.count("\n", 0, token.start()), token.group("fn"), visibility, signature


ATTRIBUTES_AT_END = re.compile(r"(?:#!?\[(?:[^\[\]]|\[[^\]]*\])*\]\s*)+\Z")


def _derives_above(lines, struct_at):
    """The traits derived by the attributes sitting directly above line `struct_at`, wherever
    they wrap, whether bare or inside `cfg_attr`."""
    above = "\n".join(lines[:struct_at])
    run = ATTRIBUTES_AT_END.search(above)
    names = []
    for derive in re.finditer(r"\bderive\s*\(([^)]*)\)", run.group(0) if run else ""):
        names += [n.rsplit("::", 1)[-1] for n in re.findall(r"[\w:]+", derive.group(1))]
    return names


def check_labelled_impls(sources):
    """Nothing may be implemented on `Labelled` that reads or compares its content.

    The guarantee is partly the implementations that are absent: no `Deref`, no `PartialEq`, no
    `Display`, so a caller cannot reach the value without a witness. `labels.md` records that as
    holding by construction, so the doctests on `Labelled` pin the common ones and this reads
    what they cannot: an implementation written with nested generics or a header wrapped over
    several lines, a `#[derive(...)]` above the struct, which expands inside the module that
    sees the private fields, a function of the type's own block that is not one of
    `ALLOWED_FUNCTIONS`, and an implementation for another type whose trait takes a `Labelled`,
    which converts it to something readable. A function with an allowed name is held to the
    visibility and signature `ALLOWED_FUNCTIONS` records for it. The subject of an `impl` is read
    through `Box`, a `type` alias and a wrapper type declared beside `Labelled`, and an `impl`
    there whose subject is one of its own generic parameters or a projection is reported, because
    it cannot be told from one for `Labelled`. Comments, strings, raw strings and character
    literals are blanked first, so a brace in one moves nothing.
    """
    names = _labelled_names(sources)
    for path, lines in sources.items():
        text = _mask("\n".join(lines))
        stripped = text.split("\n")
        offsets = [0]
        for line in stripped:
            offsets.append(offsets[-1] + len(line) + 1)
        declares = any(STRUCT_LABELLED.match(line) for line in stripped)
        candidates = []
        for index, raw in enumerate(stripped):
            if IMPL_START.match(raw):
                held = " ".join(stripped[index:index + 8])
                about = _impl_header(held.lstrip(), names, declares)
                if about is None:
                    continue
                kind, trait = about
                if kind == "inherent":
                    for at, name, visibility, signature in _inherent_functions(
                        text, offsets[index]
                    ):
                        allowed = ALLOWED_FUNCTIONS.get(name)
                        if allowed is None:
                            candidates.append((at, "function", name, lines[at], None))
                        elif visibility != allowed[0]:
                            candidates.append(
                                (at, "visibility", name, lines[at], (visibility or "private", allowed[0]))
                            )
                        elif signature != _tidy(allowed[1]):
                            candidates.append((at, "signature", name, lines[at], signature))
                else:
                    candidates.append((index, kind, trait, lines[index], None))
            elif STRUCT_LABELLED.match(raw):
                for name in _derives_above(stripped, index):
                    if name in ALLOWED_DERIVES:
                        continue
                    candidates.append(
                        (index, "trait", name, f"#[derive({name})] on {lines[index].strip()}", None)
                    )
        for index, kind, trait, raw, detail in candidates:
            if kind == "trait" and trait in ALLOWED_IMPLS:
                continue
            if kind == "function":
                title = f"{trait} is a function of Labelled, so content may be read without a witness"
                summary = (
                    f"`{trait}` is declared in an inherent `impl` of `Labelled` and is not one of "
                    "the functions the type has, so it may hand a caller a way to reach a label's "
                    "content without a witness"
                )
                fix = f"remove it, or add it to `ALLOWED_FUNCTIONS` and record it in `{LABELS_SPEC}`"
            elif kind == "visibility":
                title = f"{trait} of Labelled has another visibility than the one recorded, so a caller may reach it"
                summary = (
                    f"`{trait}` is one of the functions `Labelled` has, declared `{detail[0]}` where "
                    f"`ALLOWED_FUNCTIONS` records `{detail[1]}`, so a crate that could not call it "
                    "may now"
                )
                fix = f"restore the visibility, or change `ALLOWED_FUNCTIONS` and `{LABELS_SPEC}` together"
            elif kind == "signature":
                title = f"{trait} of Labelled has another signature than the one recorded, so it may return content"
                summary = (
                    f"`{trait}` is one of the functions `Labelled` has, and is declared `{detail}`, "
                    "which is not the signature `ALLOWED_FUNCTIONS` records for it, so what it "
                    "takes or returns may now be the content"
                )
                fix = f"restore the signature, or change `ALLOWED_FUNCTIONS` and `{LABELS_SPEC}` together"
            elif kind == "unresolved":
                title = "an impl in the file that declares Labelled has a subject the check cannot resolve"
                summary = (
                    f"`impl {trait}` is for a generic parameter or a projection, which may be "
                    "`Labelled` itself, and the check cannot tell, so the trait it implements is "
                    "not read"
                )
                fix = "write the subject as a named type, or move the implementation out of this file"
            elif kind == "argument":
                title = f"{trait} is implemented with a Labelled as its argument, so content can be converted without a witness"
                summary = (
                    f"`{trait}` is implemented for another type with a `Labelled` as an argument, "
                    "which converts a label's content into that type without a witness"
                )
                fix = f"remove it, or record it in `{LABELS_SPEC}` as an exception with what it costs"
            else:
                title = f"{trait} is implemented for Labelled, so content can be read without a witness"
                summary = (
                    f"`{trait}` is implemented for `Labelled`, which hands a caller a way to reach a "
                    "label's content without a witness"
                )
                fix = f"remove it, or record it in `{LABELS_SPEC}` as an exception with what it costs"
            yield finding(
                ERROR,
                "labelled-impl",
                title,
                summary,
                "trust",
                "high",
                evidence=[f"{path}:{index + 1} {raw.strip()[:120]}"],
                fix=fix,
                gain="content the planner may not read can be compared against a guess, one guess at "
                "a time, which is how a quarantined secret is read out of a program that never "
                "shows it",
            )


def check_slot_address_debug(sources):
    """No type that holds a slot's address may derive `Debug`.

    A slot out of a quarantined listing keeps a filename chosen by whoever can create a file in
    the listed directory, as its path, its verbatim path, the path of a `Home::Only` and its
    origin, and a spec for a check keeps the origin. `Debug` prints every field, so a derive on
    one of `SLOT_ADDRESS_TYPES` writes the address into any log line or failed assertion that
    formats the type, with no witness. `labels.md` LABEL-4 and `layering.md` LAYER-2 hold that only
    the accessors named there return an address, and a derived `Debug` is one more. The types are
    found by the file that declares them, since `Origin` and `Entry` are also declared elsewhere
    in the tree with no address in them. A type the file no longer declares is reported too,
    because a renamed type would otherwise leave the check reading nothing.

    A hand-written `Debug` is not read for the fields it prints: that is a review question, and
    `labels.md` records it as one.
    """
    for path, lines in sources.items():
        types = SLOT_ADDRESS_TYPES.get(path.as_posix())
        if types is None:
            continue
        stripped = _mask("\n".join(lines)).split("\n")
        for name in types:
            declaration = re.compile(
                r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:struct|enum)\s+" + re.escape(name) + r"\b"
            )
            at = next((i for i, line in enumerate(stripped) if declaration.match(line)), None)
            if at is None:
                yield finding(
                    ERROR,
                    "labelled-impl",
                    f"{name} is not declared in {path}, so the check for a derived Debug reads nothing",
                    f"`{name}` holds a slot's address and `SLOT_ADDRESS_TYPES` expects `{path}` to "
                    "declare it, so a derived `Debug` on it would not be found",
                    "trust",
                    "high",
                    evidence=[str(path)],
                    fix="update `SLOT_ADDRESS_TYPES` to where the type is declared now",
                    gain="a filename out of a quarantined listing is not printed by a log line or a "
                    "failed assertion that formats the type",
                )
                continue
            if "Debug" in _derives_above(stripped, at):
                yield finding(
                    ERROR,
                    "labelled-impl",
                    f"{name} derives Debug, so a slot's address is printed with no witness",
                    f"`{name}` holds a slot's path or origin, which is a filename out of a "
                    "quarantined listing, and a derived `Debug` prints every field of it",
                    "trust",
                    "high",
                    evidence=[f"{path}:{at + 1} {lines[at].strip()[:120]}"],
                    fix=f"write `impl fmt::Debug for {name}` to print ids, labels and kinds, never an "
                    f"address, and record it in `{LABELS_SPEC}`",
                    gain="a filename out of a quarantined listing is not printed by a log line or a "
                    "failed assertion that formats the type",
                )


def check_construction_pinned(specs, sources):
    """A constructor that can give a value a better label than its inputs had, pinned nowhere.

    `labels.md` pins `Labelled::declassify` to a count per file, so a new release cannot land
    quietly. A constructor with no such entry leaves the other half of the same guarantee open: a
    value built trusted out of untrusted bytes is read through `into_trusted` with no witness at
    all, because by then the label says it is allowed.
    """
    pinned = set()
    for spec in specs:
        pinned.update(spec.allowlists)

    for constructor in CONSTRUCTORS:
        if constructor in pinned:
            continue
        outside = outside_the_kernel(sites_for(constructor, sources), sources)
        if not outside:
            continue
        by_file = {}
        for site in outside:
            by_file[site["path"]] = by_file.get(site["path"], 0) + site["count"]
        worst = sorted(by_file.items(), key=lambda item: -item[1])[:6]
        yield finding(
            ERROR,
            "construction-unpinned",
            f"no spec pins {constructor}, so a new site labelling untrusted bytes trusted lands green",
            f"no spec pins `{constructor}`, so a new site that labels untrusted bytes trusted "
            f"lands green; there are {sum(by_file.values())} outside `crates/core` in non-test code",
            "trust",
            "medium",
            evidence=[f"{path} {count} uses" for path, count in worst],
            fix=f"add a `guards` entry for `{constructor}` to `{LABELS_SPEC}` with a `sites:` count "
            f"per file, the way `{RELEASE}` already has one. The counts above are the calls "
            f"outside `crates/core` in non-test code, and a `sites:` list pins the whole tree, so "
            f"read the counts to pin out of `check-spec` rather than off this finding",
            gain="nothing on its own. What it buys is the next change: a call that hands this "
            "constructor bytes from a page or a process, with a label saying a person typed them, "
            "puts untrusted content in the planner's context and passes every check in the tree",
        )


def outside_the_kernel(sites, sources):
    """The sites of a symbol that driver code outside `crates/core` writes.

    The kernel is where reading content belongs, and the tests hold the largest concentration of
    every primitive because a test that proves something about a label has to build one. What a
    pin is for is the next site somebody writes in the driver.
    """
    return [
        site
        for site in sites
        if not site["core"]
        and not site["test_file"]
        and site["line"] not in test_lines(sources[Path(site["path"])])
    ]


def function_body(lines, start):
    """The lines of the function beginning at `start`, by brace depth."""
    depth = 0
    body = []
    for raw in lines[start:]:
        body.append(raw)
        depth += raw.count("{") - raw.count("}")
        if "{" in raw and depth <= 0:
            break
    return body


def refuses_before_releasing(body):
    """Whether a body turns untrusted content away before it releases any.

    A refusal below the release is not one: by the time it runs the bytes are already in the
    caller's hands, and reading only whether the name appears anywhere would let a gate be
    exempted from being counted by a line that does nothing.
    """
    refusal = next((number for number, raw in enumerate(body) if REFUSAL in raw), None)
    release = next((number for number, raw in enumerate(body) if RELEASED in raw), None)
    return refusal is not None and (release is None or refusal < release)


def gate_refuses_untrusted(gate, sources):
    """Whether every definition of a gate turns untrusted content away before releasing any.

    `Policy::read_trusted_content` refuses untrusted content before it releases a byte, so every
    closure it can reach runs on bytes the driver was already allowed to read and a spec naming it
    catches the only thing left, a rename. `Policy::render_in_place` has no refusal on the label at
    all, because releasing untrusted content to a closure is what it is for, so for that one a name
    is not enough.

    Every definition rather than any, since a second function of the name in another module is a
    second way in, and a gate is only as refusing as the one a caller reaches.
    """
    bare = gate.split("::")[-1]
    opens = re.compile(rf"\bfn\s+{re.escape(bare)}\b")
    bodies = []
    for path, lines in sources.items():
        if not str(path).startswith("crates/core/"):
            continue
        code = mechanics.strip_comments(lines)
        for number, raw in enumerate(code):
            if opens.search(raw):
                bodies.append(function_body(code, number))
    return bool(bodies) and all(refuses_before_releasing(body) for body in bodies)


def generic_names(signature):
    """The names inside a function's angle brackets, which are types rather than parameters."""
    found = re.search(r"\bfn\s+[A-Za-z0-9_]+\s*<", signature)
    if not found:
        return set()
    # `->` inside a bound closes nothing, and reading it as a bracket ends the list at the first
    # `FnOnce(T) -> R`, which is the one signature this has to get right.
    text = signature[found.end() - 1 :].replace("->", "  ")
    depth = 0
    held = []
    for char in text:
        if char == "<":
            depth += 1
        elif char == ">":
            depth -= 1
            if depth == 0:
                break
        if depth:
            held.append(char)
    return set(re.findall(r"\b([A-Za-z0-9_]+)\b", "".join(held)))


def closure_parameters(signature):
    """The parameters of a signature whose value is code the caller wrote.

    Three spellings reach the same place: an `impl FnOnce(..)` in the parameter list, a `dyn` one
    behind a pointer, and a generic bound to `Fn` in the brackets or a `where` clause and spelled
    by name where the parameter is declared. Reading only the first would be answered by the
    rewrite anybody would make.
    """
    generics = generic_names(signature)
    names = set()
    for one in CLOSURE_BOUND.findall(signature):
        if one not in generics:
            names.add(one)
            continue
        carries = rf"\b([A-Za-z0-9_]+)\s*:\s*(?:&\s*)?(?:mut\s+)?{re.escape(one)}\s*[,)]"
        names.update(found.group(1) for found in re.finditer(carries, signature))
    return names - generics


def enclosing_signature(lines, index):
    """The function a line sits in, as its name and the closures its caller hands it.

    `enclosing` answers the first half for a list a person reads. This answers the second, which
    takes the parameter list rather than the name: a parameter of closure type is the one way a
    caller's own code runs inside a function it does not own.
    """
    for start in range(index, -1, -1):
        found = FUNCTION.search(lines[start])
        if not found:
            continue
        signature = []
        for raw in lines[start:]:
            signature.append(raw)
            if "{" in raw:
                break
        return found.group(1), closure_parameters(" ".join(signature))
    return None, set()


def call_text(lines, index, gate):
    """A call beginning on this line, to the parenthesis that closes it.

    An argument list is what says which of the function's own parameters the call passes on, and a
    call here is as often written over five lines as over one. String literals are blanked first,
    because a `(` inside one balances nothing and a scan that ran past the call would read the
    rest of the file as its arguments. Nothing comes back for a call this cannot find the end of.
    """
    bare = gate.split("::")[-1]
    blanked = [STRING_LITERAL.sub('""', raw) for raw in lines[index : index + CALL_LINES]]
    column = -1
    for form in (f".{bare}(", f"{gate}("):
        column = blanked[0].find(form)
        if column >= 0:
            break
    if column < 0:
        return ""
    text = []
    depth = 0
    for raw in blanked:
        piece = raw[column:] if not text else raw
        text.append(piece)
        depth += piece.count("(") - piece.count(")")
        if depth <= 0:
            return " ".join(text)
    return ""


def gate_forwarders(gate, sources):
    """Driver-side functions that hand a closure of their own caller's to a gate.

    The count on a gate reaches the line that calls it. It does not reach the closure, and a
    function that takes one from its caller and forwards it is a second front door: every caller
    of it writes code that runs on released content, and none of them moves the gate's count.
    Matching the parameter by name inside the call is what separates such a wrapper from a
    function that happens to take a callback for something else.
    """
    found = []
    seen = set()
    for site in outside_the_kernel(sites_for(gate, sources), sources):
        code = mechanics.strip_comments(sources[Path(site["path"])])
        index = site["line"] - 1
        name, closures = enclosing_signature(code, index)
        if not closures or (site["path"], name) in seen:
            continue
        passed = call_text(code, index, gate)
        if any(re.search(rf"\b{re.escape(one)}\b", passed) for one in closures):
            seen.add((site["path"], name))
            found.append((name, site["path"], site["line"]))
    return found


def counted_files(specs):
    """Each pinned symbol and the files a spec counts its uses in.

    A `guards` entry for a bare name is satisfied by any symbol of that name anywhere, so
    clearing a wrapper on the name alone would let one be exempted by an unrelated entry that
    happens to share it. The file the wrapper is in has to be one the entry counts.
    """
    where = {}
    for spec in specs:
        for symbol, sites in spec.allowlists.items():
            if not isinstance(sites, list):
                continue
            for item in sites:
                head, separator, _ = str(item).rpartition(":")
                where.setdefault(symbol, set()).add(head.strip() if separator else str(item).strip())
    return where


def check_gates_pinned(specs, sources):
    """A release gate no spec counts, and the driver-side wrappers that forward a closure to one.

    `labels.md` pins how many times `Labelled::declassify` is called, per file, so a new release
    cannot land quietly. A gate with no such entry leaves the same hole one level up.
    `Policy::render_in_place` hands raw content to a closure compiled outside the kernel and gives
    back a value that is still labelled, so a new call site needs no release of its own and moves
    no count anywhere: the one gate whose contract only a reader can check is then the one gate
    nothing asks anybody to read. A gate that refuses untrusted content before releasing any is
    the exception, and a spec naming it is enough, because its callers' closures only ever see
    bytes the driver could have read for itself.

    Counting the gate is necessary and not sufficient. A function in the driver that takes a
    closure from its own caller and passes it to a gate hides every later caller from that count,
    so it is counted beside the gate it forwards to.
    """
    pinned = set()
    named = set()
    for spec in specs:
        pinned.update(spec.allowlists)
        named.update(spec.guards)
    counted = counted_files(specs)

    for gate in GATES:
        sites = outside_the_kernel(sites_for(gate, sources), sources)
        if not sites:
            continue
        by_file = {}
        for site in sites:
            by_file[site["path"]] = by_file.get(site["path"], 0) + site["count"]
        if gate not in pinned and not (gate in named and gate_refuses_untrusted(gate, sources)):
            yield finding(
                ERROR,
                "gate-unpinned",
                f"no spec counts {gate}, so a new closure over released content lands green",
                f"no spec pins `{gate}` to a count per file, so a new call site handing released "
                f"content to a closure compiled outside the kernel lands green; there are "
                f"{sum(by_file.values())} outside `crates/core` in non-test code",
                "trust",
                "low",
                evidence=[f"{path} {count} uses" for path, count in sorted(by_file.items())],
                fix=f"add a `guards` entry for `{gate}` to `{LABELS_SPEC}` with a `sites:` count "
                f"per file, the way `Policy::present` already has one. A `sites:` list pins the "
                f"whole tree, so read the counts to pin out of `check-spec` rather than off this "
                f"finding",
                gain="nothing on its own. What it buys is the next closure: one that drops an "
                "entry from a listing, blanks an excerpt, or picks one string over another out of "
                "what the bytes say. Its result reaches the planner's context or a file still "
                "labelled, so nothing downstream reads it again either",
            )
        for name, path, line in gate_forwarders(gate, sources):
            if path in counted.get(name, set()):
                continue
            yield finding(
                ERROR,
                "gate-forwarder-unpinned",
                f"{name} forwards a caller's own closure to {gate}, and no spec counts it",
                f"`{name}` at `{path}:{line}` takes a closure from its caller and hands it to "
                f"`{gate}`, so another caller of it writes a new closure over released content "
                f"while moving no count at all",
                "trust",
                "low",
                evidence=[f"{path}:{line} {name} forwards to {gate}"],
                fix=f"add a `guards` entry for `{name}` to `{LABELS_SPEC}` with a `sites:` count "
                f"per file, or inline it into its callers so that the gate's own count reaches "
                f"them",
                gain="the same as the unpinned gate, reached through a helper the count does not "
                "see: the closure is written by the caller and runs on content the gate released",
            )


POLICY_SOURCE = Path("crates/core/src/policy.rs")
FUNCTION_START = re.compile(r"^([ \t]*)(pub(?:\([^)]*\))?[ \t]+)?(?:(?:const|async|unsafe)[ \t]+)*fn[ \t]+(\w+)", re.M)
TRUSTED_LABEL = re.compile(r"Label::(?:trusted_public|trusted_private)\(\)|Labelled::trusted\(")
LABEL_NEW = re.compile(r"Label::new\(")
# Functions that build a trusted or a public label and that no spec counts the calls of, each with
# the reason it is not a way for bytes to improve their label. Every other function that builds one
# has to be counted by some spec, so a new one is a decision somebody writes down here or in a
# `guards` entry rather than a function nothing reads.
LABEL_BUILDERS_NOT_GATES = {
    "label_kept_fact": "the first label of a fact the person kept, read from their own memory file",
    "record_note": "the first label of a note the person typed, which no earlier label preceded",
    "output_label": "the label of what a run printed, decided by the steps the person vouched for",
    "declassify_into_place": "returns a witness and records the label the release would have; "
    "the release goes only to a destination the plan named",
    "declassify": "returns a witness and records the label the release would have; "
    "only a slot the plan precommitted is released",
    "record_answers": "refuses a series that is not trusted, and labels the reply from what the "
    "person typed in answer to it",
    "label_user_command_output": "labels what a command printed from a line a person typed, "
    "and takes no value that already had a label",
    "label_user_configuration": "labels the text of a file in the person's own configuration "
    "directory, and takes no value that already had a label",
    "read_output": "takes a slot that holds what a program printed and only on a single-use "
    "endorsement for that slot, which an approval mints",
    "before_event_question": "labels the driver's own fixed words for one of a closed set of "
    "questions about an event, taken from a `&'static str` of `EventQuestion`; no byte from "
    "outside reaches the label, and it builds the spec through `before_chooser`",
}


def label_builders(sources):
    """The non-test `pub fn`s of `crates/core/src/policy.rs` that build a label no worse than
    trusted or no more private than public, as `{name: line}`.

    A function that lowers a label's confidentiality or gives bytes a trusted one writes
    `Label::trusted_public()`, `Label::trusted_private()`, `Labelled::trusted(..)` or a
    `Label::new(..)` naming `Integrity::Trusted` or `Confidentiality::Public`. A comparison against
    one of the named constructors is not building a label and is left out, and so are the lines
    under `#[cfg(test)]`.
    The extent of a function is from its `fn` to the next one at the same indentation or less, so a
    nested function belongs to its parent.
    """
    lines = sources.get(POLICY_SOURCE)
    if not lines:
        return {}
    covered = test_lines(lines)
    masked = _mask("\n".join(lines)).split("\n")
    text = "\n".join("" if number in covered else line for number, line in enumerate(masked, start=1))
    starts = list(FUNCTION_START.finditer(text))
    found = {}
    for position, start in enumerate(starts):
        if not start.group(2):
            continue
        indent = len(start.group(1))
        end = len(text)
        for later in starts[position + 1:]:
            if len(later.group(1)) <= indent:
                end = later.start()
                break
        body = text[start.end():end]
        builds = False
        for constructor in TRUSTED_LABEL.finditer(body):
            line_start = body.rfind("\n", 0, constructor.start()) + 1
            before = body[line_start:constructor.start()]
            if not re.search(r"[=!]=\s*$", before) and not re.match(r"\s*(?:debug_)?assert\w*!\(", before):
                builds = True
        for constructor in LABEL_NEW.finditer(body):
            depth, at = 1, constructor.end()
            while depth and at < len(body):
                depth += body[at] == "("
                depth -= body[at] == ")"
                at += 1
            arguments = body[constructor.end():at]
            if "Integrity::Trusted" in arguments or "Confidentiality::Public" in arguments:
                builds = True
        if builds:
            found[start.group(3)] = text.count("\n", 0, start.start()) + 1
    return found


def check_label_builders_accounted(specs, sources):
    """A function in the policy layer that builds a trusted or public label and that nothing counts.

    `labels.md` pins the gates that lower confidentiality or promote bytes to a trusted label by
    call site, and the self-test of `check-spec` lists them by hand. A ninth function written
    the same way is in neither, so no count moves and no finding appears. This finds the functions
    from the code and requires each to have a `sites:` count in some spec's `guards` or to be named
    in `LABEL_BUILDERS_NOT_GATES` with a reason. A `guards` entry with no `sites:` is not a count:
    it passes while a new caller of the function lands anywhere, so it does not account for one.
    """
    counted = set()
    for spec in specs:
        counted.update(symbol.rpartition("::")[2] for symbol in spec.allowlists)
    for name, line in sorted(label_builders(sources).items(), key=lambda item: item[1]):
        if name in counted or name in LABEL_BUILDERS_NOT_GATES:
            continue
        yield finding(
            ERROR,
            "label-builder-unaccounted",
            f"{name} builds a trusted or public label and no spec counts its calls",
            f"`{name}` in `{POLICY_SOURCE}` builds a label that is trusted or public, which is how "
            "a gate promotes bytes or lowers their confidentiality, and no `guards` entry in any "
            "spec counts its call sites and `LABEL_BUILDERS_NOT_GATES` does not name it",
            "trust",
            "low",
            evidence=[f"{POLICY_SOURCE}:{line} {name}"],
            fix=f"add a `guards` entry for `Policy::{name}` with a `sites:` count per file to "
            f"`{LABELS_SPEC}` and add it to `LABEL_GATES` in `agents/skills/check-spec/selftest.py`, "
            "or name it in `LABEL_BUILDERS_NOT_GATES` with the reason it is not a gate",
            gain="nothing on its own. What it buys is the next caller: a function that lowers "
            "confidentiality or labels bytes trusted, called from anywhere, moves no count and "
            "raises no finding",
        )


def carries_the_guarantee(spec):
    """Whether a spec is one the guarantee rests on, by its path under `docs/specs`.

    One predicate because the two callers have to agree. Comparing base names answers `False` for
    every spec in a subdirectory whatever `GUARANTEE_SPECS` says, so the list and the check would
    disagree quietly, which is how `tools/run.md` went unread while appearing to be named.
    """
    try:
        return Path(spec.rel).relative_to("docs/specs").as_posix() in GUARANTEE_SPECS
    except ValueError:
        return False


def step_fields(sources):
    """The fields of `Step`, read from the declaration rather than listed here.

    Read rather than hardcoded so that adding a field widens this check instead of leaving it
    describing the struct as it used to be.
    """
    lines = sources.get(STEP_STRUCT)
    if not lines:
        return []
    found = []
    inside = False
    for raw in lines:
        if not inside:
            if STEP_DECLARATION.match(raw):
                inside = True
            continue
        if raw.startswith("}"):
            break
        field = STEP_FIELD.match(raw)
        if field:
            found.append(field.group(1))
    return found


def check_key_sites_exhaustive(specs, sources):
    """A function that builds a standing answer's key out of a `Step`, field by field.

    Three of the reports this repository has had were one defect: a key holding less than the prompt
    displayed, so an entry covered a line nobody answered for. The environment was missing, then the
    tree, then the path's own bytes. Each was fixed where it was found, and each could have been
    written again in the next function, because reading `step.resolved` and `step.args` and stopping
    there is not an error a compiler has any reason to report.

    An exhaustive `let Step { .. }` is what makes it one. A field added to the struct then stops the
    build at every site that has to decide about it, which is the difference between a rule somebody
    remembers and a rule something enforces. So this faults a function that reads two or more fields
    without destructuring, and a function reading a `Step` for something other than a key says so in
    `run.md` instead.
    """
    fields = set(step_fields(sources))
    if not fields:
        yield finding(
            ERROR,
            "key-sites-unreadable",
            "the Step declaration could not be read, so nothing checks what a key holds",
            f"`{STEP_STRUCT}` has no `pub struct Step {{` this check can read, so it cannot tell "
            "which fields a key is built from and is silently passing",
            "trust",
            "medium",
            fix=f"restore the declaration in `{STEP_STRUCT}`, or update `STEP_DECLARATION` here to "
            "match where it moved to",
            gain="nothing directly. It removes the check that would report the next key built out "
            "of fewer fields than the prompt showed",
        )
        return

    admitted = set()
    for spec in specs:
        for entry in spec.front.get(NOT_A_KEY, []):
            admitted.add(entry.strip() if isinstance(entry, str) else str(entry))

    reads = {}
    destructures = set()
    for path, lines in sources.items():
        if is_test_path(path):
            continue
        inside = test_lines(lines)
        stripped = mechanics.strip_comments(lines)
        for number, raw in enumerate(stripped, start=1):
            if number in inside:
                continue
            if STEP_DESTRUCTURE.search(raw):
                destructures.add(f"{path}::{enclosing(lines, number)}")
            for field in STEP_READ.findall(raw):
                if field not in fields:
                    continue
                where = f"{path}::{enclosing(lines, number)}"
                reads.setdefault(where, {}).setdefault(field, number)

    # An admission outlives the function it was written about. Left in place it is a standing grant
    # for whatever is next given that name, decided by nobody, which is what this check exists to
    # stop.
    for where in sorted(admitted - set(reads)):
        yield finding(
            WARNING,
            "key-site-admission-stale",
            f"{RUN_SPEC.name} still admits {where}, which reads no Step field",
            f"`{where}` is named under `{NOT_A_KEY}:` in `{RUN_SPEC}` and does not read a `Step` "
            "field by field, so the admission now covers whatever is next written under that name "
            "rather than the function somebody reviewed",
            "trust",
            "low",
            evidence=[f"{RUN_SPEC}: {NOT_A_KEY}: {where}"],
            fix=f"drop the entry from `{NOT_A_KEY}:` in `{RUN_SPEC}`, or correct it to where the "
            "function moved to",
        )

    loose = {
        where: found
        for where, found in reads.items()
        if len(found) >= 2 and where not in destructures and where not in admitted
    }
    if not loose:
        return

    worst = sorted(loose.items(), key=lambda item: -len(item[1]))
    for where, found in worst:
        missing = sorted(fields - set(found))
        yield finding(
            ERROR,
            "key-site-not-exhaustive",
            f"{where.split('::')[-1]} reads a Step field by field, so a new field lands outside it",
            f"`{where}` reads {len(found)} of the {len(fields)} fields of `Step` individually and "
            "does not destructure it, so a field added to the struct is left out of whatever this "
            "function builds and nothing fails",
            "trust",
            "medium" if missing else "low",
            evidence=[f"{where} reads {', '.join(sorted(found))}"]
            + ([f"does not read {', '.join(missing)}"] if missing else []),
            fix=f"open with `let Step {{ {', '.join(sorted(fields))} }} = step;`, naming a field "
            f"`_` where it is deliberately not part of the key, so that a sixth field stops the "
            f"build here. Where this function is not building a key, add `{where}` under "
            f"`{NOT_A_KEY}:` in `{RUN_SPEC}` with the reason",
            gain="a field the next change adds to a command — another way a step differs from the "
            "one a person was shown — is absent from this key, so one answer covers both. That is "
            "the defect RUN-8's environment, tree and path-bytes paragraphs were each written "
            "after, arriving a fourth time in a function nobody thought to re-read",
        )


def blanked(lines):
    """The lines with their comments cut and the inside of every string and character literal
    emptied, so that a brace or a construct named in one is not read as code.

    Character literals first: `'"'` is one, and read after the strings it would pair its quote with
    the next string's and move the brace depth."""
    return [
        STRING_LITERAL.sub('""', CHAR_LITERAL.sub("''", raw))
        for raw in mechanics.strip_comments(lines)
    ]


def braced_spans(lines, name):
    """The 1-based line ranges of each `fn name` outside a test module, from its signature to the
    line closing its body.

    The signature is found as the rest of the tree finds one (`definition_of`), generics included.
    """
    code = blanked(lines)
    tests = test_lines(lines)
    declaration = mechanics.definition_of(name)
    spans = []
    for index, raw in enumerate(code):
        number = index + 1
        if not declaration.search(raw) or number in tests:
            continue
        depth = 0
        opened = False
        end = None
        for at in range(index, len(code)):
            if not opened and ";" in code[at] and "{" not in code[at]:
                break
            depth += code[at].count("{") - code[at].count("}")
            opened = opened or "{" in code[at]
            if opened and depth <= 0:
                end = at
                break
        if end is not None:
            spans.append((number, end + 1))
    return spans


def key_step_allowances(specs):
    """What the trust spec allows, as `path::fn construct` to the number of calls and the reason,
    and a finding for each other spec that lists any.

    Read from the trust spec alone. The list is the one place that says which files a key function
    joins, and an entry in another spec would silence the check without being read where the table
    of names is.
    """
    allowed = {}
    misplaced = []
    for spec in specs:
        if KEY_STEP_ALLOWED not in spec.front:
            continue
        if spec.front.get("id") != KEY_STEP_SPEC:
            misplaced.append(spec)
            continue
        listed = spec.front[KEY_STEP_ALLOWED]
        for entry in [listed] if isinstance(listed, str) else listed:
            parsed = KEY_STEP_ENTRY.match(str(entry).strip())
            if parsed:
                where, calls, reason = parsed.groups()
                allowed[where] = (int(calls or 1), reason.strip())
            else:
                allowed[str(entry).strip()] = (1, "")
    return allowed, misplaced


def check_key_steps_join_no_names(specs, sources):
    """A construct inside a key function that makes two different names one key.

    The table of names in TRUST-2 and the tests over it ask whether the names of one file share a
    rule. A step that joins two different files has no row there and no test, which is how
    `normalise` kept its `trim()` from the first commit until a file named only whitespace was keyed
    as the working directory and a vouch for it trusted the whole workspace. A tool can find the
    construct, so this does, and a reviewer reads what is left: the allowed entries and the reason
    each gives.

    A construct that stays is listed in the trust spec with the files it joins and why, which is also
    where PATH-007 asks the description to say it. It is allowed for the number of calls the spec
    gives, so a second call is read again. An entry that no longer matches is reported, since it
    would otherwise be a standing allowance for whatever is written there next.
    """
    allowed, misplaced = key_step_allowances(specs)
    for spec in misplaced:
        yield finding(
            ERROR,
            "key-step-allowance-misplaced",
            f"{spec.front.get('id', 'a spec')} lists `{KEY_STEP_ALLOWED}`, which only the trust spec reads",
            f"`{KEY_STEP_ALLOWED}` is listed in a spec other than `docs/specs/trust-map.md`, so "
            "the constructs it allows are not where the table of names is read, and they would "
            "silence this check there",
            "trust",
            "low",
            fix=f"move the entries to `{KEY_STEP_ALLOWED}:` in `docs/specs/trust-map.md`",
        )

    hits = {}
    for path, name in KEY_FUNCTIONS:
        lines = sources.get(Path(path))
        spans = braced_spans(lines, name) if lines else []
        if not spans:
            yield finding(
                ERROR,
                "key-function-missing",
                f"`{name}` in {path} is not where the key check reads it, so nothing checks it",
                f"`{path}` has no `fn {name}` outside a test module, so the check that keeps a "
                "trim, a case fold or a lossy decode out of the functions that key a name is "
                "silently passing for it",
                "trust",
                "medium",
                fix=f"point `KEY_FUNCTIONS` in this script at where `{name}` is now, or remove "
                "its entry in the same change that removes the function",
                gain="nothing directly. It removes the check that would report the next step "
                "that gives two different files one key",
            )
            continue
        code = blanked(lines)
        for start, end in spans:
            for number in range(start, end + 1):
                for found in JOINING_CONSTRUCT.finditer(code[number - 1]):
                    construct = next(group for group in found.groups() if group)
                    where = f"{path}::{name} {construct}"
                    hits.setdefault(where, []).append((number, lines[number - 1].strip()))

    for where, found in sorted(hits.items()):
        permitted = allowed.get(where, (0, ""))[0]
        if len(found) <= permitted:
            continue
        path, _, rest = where.partition("::")
        name, _, construct = rest.partition(" ")
        said = f", and the spec allows {permitted}" if permitted else ""
        yield finding(
            ERROR,
            "key-step-joins-names",
            f"{name} calls {construct}, which can make two different files one key",
            f"`{name}` in `{path}` turns a name into a key and calls `{construct}` {len(found)} "
            f"time{'s' * (len(found) != 1)}{said}, so two names a volume holds apart can have one "
            "key, and a trust rule, a writer reservation, a prompt answer or a permission rule "
            "about one decides the other",
            "trust",
            "medium",
            evidence=[f"{path}:{number}: {text}" for number, text in found],
            fix=f"remove the call. Where the join is deliberate, add `{where}: <the files it "
            f"joins and why>` under `{KEY_STEP_ALLOWED}:` in `docs/specs/trust-map.md` (`x<N>` "
            "after the construct for N calls), add the row to the TRUST-2 table, and add a test in "
            "which two names that must stay different do (PATH-007)",
            gain="a step that trims, folds or decodes a name joins two files the table of names "
            "does not list. That is the defect #2752 was, and each earlier report in this family "
            "found one join after the one before it",
        )

    for where, (permitted, reason) in sorted(allowed.items()):
        if not reason:
            yield finding(
                ERROR,
                "key-step-allowance-unexplained",
                f"{where} is allowed with no reason",
                f"`{where}` is listed under `{KEY_STEP_ALLOWED}:` with nothing after the colon, so "
                "a reader of the spec cannot tell which files the construct joins or why",
                "trust",
                "low",
                fix=f"write the files it joins and why after `{where}:`",
            )
        if len(hits.get(where, ())) < permitted:
            yield finding(
                WARNING,
                "key-step-allowance-stale",
                f"{where} is allowed {permitted} time{'s' * (permitted != 1)} and the function "
                "has fewer such calls",
                f"`{where}` is listed under `{KEY_STEP_ALLOWED}:` for {permitted} call"
                f"{'s' * (permitted != 1)} and the key function has "
                f"{len(hits.get(where, ()))}, so the entry would admit whatever is next written "
                "there under that name rather than the call somebody reviewed",
                "trust",
                "low",
                evidence=[f"{KEY_STEP_ALLOWED}: {where}"],
                fix=f"drop the entry from `{KEY_STEP_ALLOWED}:`, or correct it to where the call "
                "moved to",
            )


def check_guarantee_specs_exist():
    """A named guarantee spec that no file answers to.

    Every use of the list skips what it cannot resolve, so a renamed or misspelled spec leaves the
    list looking complete while nothing reads the file. That is the shape of the gap this list was
    widened to close, and a rename is the ordinary way it comes back.
    """
    for one in GUARANTEE_SPECS:
        if not (Path("docs/specs") / one).is_file():
            yield finding(
                ERROR,
                "unpinned-guarantee",
                f"`GUARANTEE_SPECS` names `{one}`, which is not a file, so no pass reads it",
                "the lanes are given the specs the guarantee rests on, and each use of the list "
                f"skips an entry it cannot resolve, so `{one}` is named and unread",
                "trust",
                "high",
                evidence=[f"agents/skills/security-audit/security-audit.py: {one}"],
                fix="point the entry at where the spec moved to, or drop it if the spec is gone",
            )


def check_unpinned_guarantee_clauses(specs):
    """Clauses of the guarantee specs that no test pins.

    `check-spec` already reports these, one warning among many across every spec. Gathered here they
    are a different thing: the list of guarantees a change can break while every check stays green.
    """
    for spec in specs:
        if not carries_the_guarantee(spec):
            continue
        loose = [
            clause
            for clause in spec.clauses
            if not clause.withdrawn and any(one == "none" for one in clause.verified_by)
        ]
        if not loose:
            continue
        yield finding(
            WARNING,
            "unpinned-guarantee",
            f"nothing pins {len(loose)} clause"
            + ("" if len(loose) == 1 else "s")
            + f" of {spec.name}, so a change that breaks one passes every check",
            f"`{spec.rel}` has {len(loose)} clause"
            + ("" if len(loose) == 1 else "s")
            + " at `verified-by: none`, so nothing fails when one stops holding",
            "trust",
            "low",
            evidence=[f"{spec.rel}:{clause.line} {clause.id}: {clause.title}" for clause in loose],
            fix="a clause of one of these specs is what the guarantee is; each wants a test that "
            "fails against the behaviour it forbids",
        )


def bracket_clauses(specs):
    """The clauses of the guarantee specs answered by a bracket rather than by a test.

    A clause at `verified-by: none` is counted by the mechanical pass, and the moment somebody
    answers one the debt moves here, where nothing mechanical can decide whether what the bracket
    names is what holds the clause. So the lane is handed the list rather than asked to find it.
    """
    return [
        (spec, clause)
        for spec in specs
        if carries_the_guarantee(spec)
        for clause in spec.clauses
        if not clause.withdrawn
        and any(one.startswith("by-construction") for one in clause.verified_by)
    ]


def prompt_files(specs):
    """The files the prompting spec governs."""
    return sorted({path for spec in specs if spec.id == PROMPT_SPEC for path in spec.governs})


def prompt_spec_files(specs):
    """The prompting spec itself."""
    return sorted(spec.rel for spec in specs if spec.id == PROMPT_SPEC)


def prompt_sites(sources, specs):
    """Every function in the prompting spec's files that puts a question to the person, and every
    desktop card by the `case` arm that draws it.

    The sources are the Rust tree, so a governed file outside it is read from disk.
    """
    found = []
    for path in prompt_files(specs):
        lines = sources.get(Path(path))
        if lines is None and Path(path).is_file():
            lines = Path(path).read_text(encoding="utf-8", errors="replace").split("\n")
        arm = None
        for number, line in enumerate(lines or [], start=1):
            match = ASKS.match(line)
            case = CARD_CASE.match(line)
            if match:
                found.append({"path": path, "line": number, "function": match.group(1)})
            elif case:
                arm = (number, case.group(1))
            elif arm and CARD_DRAWS.search(line):
                found.append({"path": path, "line": arm[0], "function": f"case '{arm[1]}'"})
                arm = None
    return found


def other_prompt_sites(sources):
    """Each function in the line interface, the editor protocol and the background host that writes a
    question's lines, puts the question or replays what was written."""
    found = []
    for path, pattern in OTHER_PROMPTS.items():
        for number, raw in code_lines(sources.get(path) or []):
            named = pattern.match(raw)
            if named:
                found.append({"path": str(path), "line": number, "function": named.group(1)})
    return found


def declared_members(sources, declaration):
    """The names declared at the margin of one trait or struct, or `None` where it is not found.

    Read from the source rather than listed here, so a method or a field added later is one this
    check has to be told about.
    """
    path, opening, member = declaration
    lines = sources.get(path)
    if lines is None:
        return None
    inside = opening is None
    found = []
    for raw in lines:
        if not inside:
            inside = bool(opening.match(raw))
            continue
        if opening is not None and raw.startswith("}"):
            break
        named = member.match(raw)
        if named:
            found.append(named.group(1))
    return found if inside else None


def register_of(specs):
    """The prompting spec, the register's header and rows, and its `kept_in` list."""
    spec = next((one for one in specs if one.id == PROMPT_SPEC), None)
    if spec is None:
        return None, [], [], []
    rows = table(clause_body(spec.lines, REGISTER))
    entries = [str(one).strip() for one in spec.front.get(KEPT_IN, [])]
    return spec, rows[:1], rows[1:], entries


def check_answers_registered(specs, sources):
    """A question or a remembered set with no row in the register, and a row that pins nothing.

    A yes is kept under a key, and the defect this repository keeps being sent is a key that later
    matches something the person was never shown. Each was fixed where it was found, and none left
    anything that would make the next prompt, or the next set a session keeps, say what its answer
    is kept under. So every method of the confirmer, every field of the remembered answers and every
    question the terminal's trust prompts ask is listed against the row it lands in, or as keeping
    nothing, and every row names the tests that pin it or the Known cost that accepts it.
    """
    inputs = yield from register_inputs(specs, sources)
    if inputs is None:
        return
    spec, columns, rows, declared, entries = inputs
    yield from register_row_findings(spec, columns, rows)
    yield from register_evidence_findings(spec, columns, rows)
    listed = yield from kept_in_findings(spec, entries, declared, [row[0] for row in rows])
    yield from unlisted_member_findings(spec, declared, listed)


def unreadable_finding(kind, title, summary, fix, gain=None):
    """A table a check reads could not be read, so what it holds to is no longer held."""
    return finding(ERROR, kind, title, summary, "trust", "medium", fix=fix, gain=gain)


register_unreadable = partial(
    unreadable_finding,
    "register-unreadable",
    "the register of kept answers could not be read, so nothing checks what one is kept under",
    gain="nothing directly. It removes the check that makes a new prompt or a new "
    "remembered set say what its answer is kept under before it lands",
)


def known_costs_section_exists(spec, target):
    """Whether the file a spec links for an accepted cost has a Known costs section."""
    linked = spec.path.parent / target
    return linked.is_file() and any(
        line.strip() == KNOWN_COSTS for line in linked.read_text(encoding="utf-8").split("\n")
    )


def resolve_cited(index, reference):
    """The (status, detail) a cited test resolves to, or None where it is a test there."""
    status, detail = index.resolve(reference)
    return None if status == "ok" else (status, detail)


def register_inputs(specs, sources):
    """The register's spec, columns, rows, what each kept answer's name declares, and the entries.

    Returns None after yielding the finding that says what could not be read.
    """
    spec, header, rows, entries = register_of(specs)
    if spec is None:
        yield register_unreadable(
            f"no spec under `docs/specs` has the id `{PROMPT_SPEC}`, which is where the register is",
            f"restore the id, or update `PROMPT_SPEC` here to the spec the register moved to",
        )
        return None
    for other in specs:
        if other is not spec and KEPT_IN in other.front:
            yield finding(
                ERROR,
                "kept-in-misplaced",
                f"{other.name} has a `{KEPT_IN}:` list, and only {spec.name}'s is read",
                f"`{other.rel}` lists where answers are kept, and the check reads that list from "
                f"`{spec.rel}` alone, so what it was written to account for is accounted for by "
                "nothing",
                "trust",
                "low",
                evidence=[f"{other.rel}: {KEPT_IN}"],
                fix=f"move the entries into `{KEPT_IN}:` in `{spec.rel}`",
            )
    if not header or not rows:
        yield register_unreadable(
            f"`{spec.rel}` has no table under {REGISTER}",
            f"restore the table under {REGISTER}, or update `REGISTER` here to the clause it moved to",
        )
        return None
    declared = {}
    for name, declaration in REGISTERED.items():
        members = declared_members(sources, declaration)
        if not members:
            yield register_unreadable(
                f"`{declaration[0]}` has no `{name}` member this check can read",
                f"update `REGISTERED` here to where `{name}` moved to",
            )
            return None
        declared[name] = members
    return spec, header[0], rows, declared, entries


def register_row_findings(spec, columns, rows):
    """A row of the register whose cells do not fill its columns."""
    for row in rows:
        unsaid = [
            column or "(no column)"
            for column, cell in zip_longest(columns, row)
            if not cell or PLACEHOLDER.match(cell)
        ]
        if unsaid or len(row) > len(columns):
            yield finding(
                ERROR,
                "register-cell-empty",
                f"the register's row for {row[0] or 'an unnamed answer'} does not fill its columns"
                + (f": {', '.join(unsaid)} unsaid" if unsaid else ""),
                f"`{spec.rel}` {REGISTER} has a row whose cells do not fill its {len(columns)} "
                "columns, so a remembered answer is in the register without saying everything a row "
                "has to",
                "trust",
                "low",
                evidence=[f"{spec.rel} {REGISTER}: " + " | ".join(row)[:160]],
                fix="say it in the cell; an empty cell reads as decided when nobody decided it",
            )


def register_evidence_findings(spec, columns, rows):
    """A row that cites no test and no Known cost, or one that does not resolve."""
    evidence_at = columns.index(EVIDENCE) if EVIDENCE in columns else None
    if evidence_at is None:
        yield register_unreadable(
            f"`{spec.rel}` {REGISTER}'s table has no `{EVIDENCE}` column",
            f"restore the `{EVIDENCE}` column, or update `EVIDENCE` here to what it is called now",
        )
        return
    index = mechanics.TestIndex()
    for row in rows:
        cell = row[evidence_at] if evidence_at < len(row) else ""
        cited = CITED_TEST.findall(cell)
        accepted = ACCEPTED.findall(cell)
        if not cited and not accepted:
            yield finding(
                ERROR,
                "register-unpinned",
                f"the register's row for {row[0]} names no test and no Known cost",
                f"`{spec.rel}` {REGISTER}'s row for {row[0]} says what its answer is kept under and "
                "cites neither a test showing the key telling cases apart nor a Known cost accepting "
                "what it does not",
                "trust",
                "low",
                evidence=[f"{spec.rel} {REGISTER}: {row[0]}: {cell[:120]}"],
                fix="cite the test as `verified-by: crate::module::test_name`, or write "
                "`accepted` with a link to the Known costs entry that admits it",
            )
        for reference in cited:
            unresolved = resolve_cited(index, reference)
            if unresolved:
                status, detail = unresolved
                yield finding(
                    ERROR,
                    "register-test-missing",
                    f"the register's row for {row[0]} names `{reference}`, which is not a test there",
                    f"`{spec.rel}` {REGISTER} cites `{reference}` for {row[0]}, and resolving it "
                    f"against the tree's tests gives `{status}`"
                    + (f" ({detail})" if detail else ""),
                    "trust",
                    "low",
                    evidence=[f"{spec.rel} {REGISTER}: {row[0]}"],
                    fix="correct the name to the test as it is now, or cite the test that replaced it",
                )
        for target in accepted:
            if not known_costs_section_exists(spec, target):
                yield finding(
                    ERROR,
                    "register-cost-missing",
                    f"the register's row for {row[0]} accepts a cost in `{target}`, which has none",
                    f"`{spec.rel}` {REGISTER} links `{target}#known-costs` for {row[0]}, and that "
                    f"file is missing or has no `{KNOWN_COSTS}` section",
                    "trust",
                    "low",
                    evidence=[f"{spec.rel} {REGISTER}: {row[0]}"],
                    fix="link the spec whose Known costs admit it, or write the entry there",
                )


def kept_in_findings(spec, entries, declared, named_rows):
    """Each `kept-in` entry is readable, unique, declared and lands in a row. Returns what is listed."""
    listed = {}
    for entry in entries:
        parsed = KEPT_ENTRY.match(entry)
        if not parsed or parsed.group(1) not in REGISTERED:
            yield finding(
                ERROR,
                "kept-in-malformed",
                f"`{KEPT_IN}:` in {spec.name} has an entry this check cannot read",
                f"`{entry}` is not `<{'|'.join(REGISTERED)}>::<member>: <row>; <row>`, so whatever "
                "it was written to account for is accounted for by nothing",
                "trust",
                "low",
                evidence=[f"{spec.rel}: {KEPT_IN}: {entry}"],
            )
            continue
        name, member, kept = parsed.groups()
        if (name, member) in listed:
            yield finding(
                ERROR,
                "kept-in-duplicate",
                f"{spec.name} lists {name}::{member} twice",
                f"`{listed[(name, member)]}` and `{entry}` are both under `{KEPT_IN}:` in "
                f"`{spec.rel}`, so the register says two things about where one answer is kept",
                "trust",
                "low",
                evidence=[f"{spec.rel}: {KEPT_IN}: {entry}"],
                fix="keep one entry naming every row the answer lands in, separated by `;`",
            )
        listed[(name, member)] = entry
        parts = [part.strip() for part in kept.split(";")]
        if KEEPS_NOTHING in parts and len(parts) > 1:
            yield finding(
                ERROR,
                "kept-in-malformed",
                f"{spec.name} says {name}::{member} keeps nothing and names rows it is kept in",
                f"`{entry}` under `{KEPT_IN}:` in `{spec.rel}` both says the answer is kept nowhere "
                "and names a row it lands in",
                "trust",
                "low",
                evidence=[f"{spec.rel}: {KEPT_IN}: {entry}"],
                fix=f"name the rows, or write `{KEEPS_NOTHING}` alone",
            )
        if member not in declared[name]:
            yield finding(
                WARNING,
                "kept-in-stale",
                f"{spec.name} lists {name}::{member}, which is no longer declared",
                f"`{name}::{member}` is under `{KEPT_IN}:` in `{spec.rel}` and `{REGISTERED[name][0]}` "
                "declares no such member, so the entry will account for whatever is next given that "
                "name without anybody deciding it",
                "trust",
                "low",
                evidence=[f"{spec.rel}: {KEPT_IN}: {entry}"],
                fix=f"drop the entry, or correct it to what `{member}` was renamed to",
            )
        for one in parts:
            if one != KEEPS_NOTHING and one not in named_rows:
                yield finding(
                    ERROR,
                    "register-row-unknown",
                    f"{name}::{member} lands in `{one}`, which is not a row of the register",
                    f"`{KEPT_IN}:` in `{spec.rel}` says `{name}::{member}` is kept in `{one}`, and "
                    f"no row of {REGISTER}'s table is called that",
                    "trust",
                    "low",
                    evidence=[f"{spec.rel}: {KEPT_IN}: {entry}"],
                    fix=f"name a row as its first cell spells it, add the row, or write "
                    f"`{KEEPS_NOTHING}` if the answer is kept nowhere",
                )
    return listed


def unlisted_member_findings(spec, declared, listed):
    """A declared member that no entry lists."""
    for name, members in declared.items():
        path = REGISTERED[name][0]
        for member in members:
            if (name, member) in listed:
                continue
            yield finding(
                ERROR,
                "answer-unregistered",
                f"{name}::{member} is in no row of the register, so what its answer is kept under "
                "is decided nowhere",
                f"`{path}` declares `{member}` in `{name}`, and `{KEPT_IN}:` in `{spec.rel}` does "
                "not list it, so a question or a remembered set has landed without anybody saying "
                "what its answer is kept under, what that does not tell apart, or how long it lasts",
                "trust",
                "medium",
                evidence=[f"{path}: {name}::{member}"],
                fix=f"add `{name}::{member}: <row>` under `{KEPT_IN}:` in `{spec.rel}`, adding the "
                f"row to {REGISTER}'s table if the answer is kept somewhere new, or "
                f"`{KEEPS_NOTHING}` where it covers one effect and is kept nowhere",
                gain="an answer kept under a key nobody wrote down is how a yes about one thing "
                "comes to cover another the person was never shown",
            )


def check_changes_under_a_yes(specs, sources):
    """A kept answer with no statement of what each change to the world does to it, and one whose
    statement is a mark.

    A yes is kept under a key, and the defect this repository keeps being sent is a key that matches
    something else after the world changed under it: a second checkout laid out like the first, a
    file replaced, an argument added. The register says what each answer is kept under; this holds
    it to saying, for every answer and every such change, that the person is asked again, that the
    key cannot be reached by it, that the design keeps the answer, or that the cost is accepted.
    """
    spec, _, rows, _ = register_of(specs)
    if spec is None or not rows:
        return
    body = yield from changes_table(spec, rows)
    if body is None:
        return
    yield from change_row_findings(spec, rows, body)
    cited_cases, cases = yield from change_cell_findings(spec, body, sources)
    yield from unlisted_case_findings(spec, cases, cited_cases)


changes_unreadable = partial(
    unreadable_finding,
    "changes-unreadable",
    "the register's table of what changes do to a kept answer could not be read, so nothing "
    "checks that each answer says what a change to the world does to it",
)


def changes_table(spec, rows):
    """The rows of the second table after the register, or None after yielding why not."""
    found = tables(clause_body(spec.lines, REGISTER))
    matrix = found[1] if len(found) > 1 else None

    if not matrix or len(matrix) < 2:
        yield changes_unreadable(
            f"`{spec.rel}` {REGISTER} has no second table after the register",
            "restore the table, one row for each row of the register",
        )
        return None
    header, body = matrix[0], matrix[1:]
    if tuple(header[1:]) != CHANGES:
        yield changes_unreadable(
            f"the columns of that table are {header[1:]}, and the check reads {list(CHANGES)}",
            "restore the columns, or update `CHANGES` here to the ones the table has now",
        )
        return None
    return body


def change_row_findings(spec, rows, body):
    """A row of the changes table that is duplicated or unknown, and a register row it lacks."""
    named_rows = [row[0] for row in rows]
    seen = set()
    for row in body:
        name = row[0]
        if name in seen:
            yield finding(
                ERROR,
                "changes-row-duplicate",
                f"the table of what changes do has two rows for {name}",
                f"`{spec.rel}` {REGISTER} says twice what a change to the world does to {name}",
                "trust",
                "low",
                evidence=[f"{spec.rel} {REGISTER}: {name}"],
                fix="keep one row",
            )
        seen.add(name)
        if name not in named_rows:
            yield finding(
                ERROR,
                "changes-row-unknown",
                f"the table of what changes do has a row for {name}, which is not a row of the register",
                f"`{spec.rel}` {REGISTER} says what changes do to {name}, and no row of the register "
                "above it is called that",
                "trust",
                "low",
                evidence=[f"{spec.rel} {REGISTER}: {name}"],
                fix="name a row as its first cell spells it, or add the row to the register",
            )
    for name in named_rows:
        if name not in seen:
            yield finding(
                ERROR,
                "changes-row-missing",
                f"the table of what changes do has no row for {name}",
                f"`{spec.rel}` {REGISTER} puts {name} in the register and says nothing of what a "
                "change to the world does to it",
                "trust",
                "medium",
                evidence=[f"{spec.rel} {REGISTER}: {name}"],
                fix="add the row, with a statement in every column",
                gain="an answer whose key nobody has held against a moved checkout or a replaced file "
                "is how a yes comes to cover something the person was never shown",
            )


def change_cell_findings(spec, body, sources):
    """Each cell of the changes table says what happens and cites what pins it.

    Returns the (row, change) pairs cited as the table test and the cases that test runs.
    """
    index = mechanics.TestIndex()
    cases = set()
    table_source = sources.get(CHANGES_TABLE_FILE)
    if table_source is not None:
        cases = set(CHANGES_TABLE_CASE.findall("\n".join(table_source)))
    cited_cases = set()

    def cell_finding(kind, name, change, summary, fix, severity=ERROR):
        return finding(
            severity,
            kind,
            f"the register says nothing usable of {name} when {change.lower()}",
            f"`{spec.rel}` {REGISTER}, {name} under '{change}': {summary}",
            "trust",
            "low",
            evidence=[f"{spec.rel} {REGISTER}: {name} / {change}"],
            fix=fix,
        )

    for row in body:
        name = row[0]
        for change, cell in zip_longest(CHANGES, row[1:]):
            if change is None:
                yield cell_finding(
                    "changes-cell-unsaid",
                    name,
                    "a column is added",
                    "the row has a cell past the last column",
                    "drop the extra cell",
                )
                break
            statements = [one.strip() for one in (cell or "").split(";") if one.strip()]
            if not statements or PLACEHOLDER.match(cell or ""):
                yield cell_finding(
                    "changes-cell-unsaid",
                    name,
                    change,
                    "the cell is empty or a mark",
                    "say what happens: asked again, not reached, by design or accepted, and why",
                )
                continue
            for statement in statements:
                led = CHANGE_STATEMENT.match(statement)
                if not led:
                    yield cell_finding(
                        "changes-cell-unsaid",
                        name,
                        change,
                        f"`{statement[:60]}` does not open with one of {', '.join(CHANGE_LEADERS)}",
                        "open the statement with what happens, then a colon",
                    )
                    continue
                leader, rest = led.groups()
                cited = CITED_TEST.findall(statement)
                if leader == "accepted":
                    for target in ACCEPTED.findall(statement):
                        if not known_costs_section_exists(spec, target):
                            yield cell_finding(
                                "changes-cost-missing",
                                name,
                                change,
                                f"it accepts a cost in `{target}`, which has none",
                                "link the spec whose Known costs admit it, or write the entry there",
                            )
                    if not ACCEPTED.findall(statement):
                        yield cell_finding(
                            "changes-cost-missing",
                            name,
                            change,
                            "it says accepted without linking the Known costs entry that admits it",
                            "write `accepted: [spec.md](spec.md#known-costs)`",
                        )
                    continue
                reason = CITED_TEST.sub("", rest)
                if len(reason.split()) < CHANGE_REASON_WORDS or PLACEHOLDER.match(reason.strip()):
                    yield cell_finding(
                        "changes-cell-unsaid",
                        name,
                        change,
                        f"`{leader}` is not followed by a reason",
                        "say why in the cell",
                    )
                if leader == "asked again" and not cited:
                    yield cell_finding(
                        "changes-unpinned",
                        name,
                        change,
                        "it says the person is asked again and cites no test",
                        "cite the test as `verified-by: crate::module::test_name`",
                    )
                for reference in cited:
                    if reference == CHANGES_TABLE_TEST:
                        cited_cases.add((name, change))
                        if (name, change) not in cases:
                            yield cell_finding(
                                "changes-case-missing",
                                name,
                                change,
                                f"it cites the table test, and `{CHANGES_TABLE_FILE}` has no case "
                                "for that row and change",
                                "add the case, or cite the test that pins it",
                            )
                    unresolved = resolve_cited(index, reference)
                    if unresolved:
                        status, detail = unresolved
                        yield cell_finding(
                            "changes-test-missing",
                            name,
                            change,
                            f"it names `{reference}`, which is not a test there ({status}"
                            + (f": {detail}" if detail else "")
                            + ")",
                            "correct the name to the test as it is now",
                        )
    return cited_cases, cases


def unlisted_case_findings(spec, cases, cited_cases):
    """A case the table test runs that no cell cites."""
    for name, change in sorted(cases - cited_cases):
        yield finding(
            ERROR,
            "changes-case-unlisted",
            f"a case in `{CHANGES_TABLE_FILE}` applies '{change}' to {name}, and no cell cites the table test",
            f"`{CHANGES_TABLE_FILE}` runs a case for {name} under '{change}', which `{spec.rel}` "
            f"{REGISTER} does not say is pinned by it",
            "trust",
            "low",
            evidence=[f"{CHANGES_TABLE_FILE}: {name} / {change}"],
            fix=f"cite `verified-by: {CHANGES_TABLE_TEST}` in that cell, or drop the case",
        )


def is_test_path(path):
    """Whether a source file is a test, a test helper or a fixture, by where it sits and what it is
    called, so a lane's start list holds the code that ships."""
    text = str(path)
    return (
        "/tests/" in text
        or "/test-support/" in text
        or Path(text).name in {"tests.rs", "test_support.rs", "testutil.rs"}
        or text.endswith(("_test.rs", "_tests.rs"))
    )


_TEST_LINES = {}


def test_lines(lines):
    """The numbers of the lines a `#[cfg(test)]` covers, whatever it is attached to.

    A module, function, impl or trait runs to its closing brace, and anything else (a field, a
    `use`, a statement) to the end of its own statement or field, so the attribute never covers the
    next block in the file. This is the one answer to which lines are test code: a caller that
    needs a function's extent or a site's line asks it rather than walking the file itself.

    The result is computed once per file. It is kept against the list object, which the entry holds
    alive, so a second file with the same path and other content is not answered from the first.
    """
    cached = _TEST_LINES.get(id(lines))
    if cached is not None and cached[0] is lines:
        return cached[1]
    covered = _test_lines(lines)
    _TEST_LINES[id(lines)] = (lines, covered)
    return covered


def _test_lines(lines):
    covered = set()
    lines = mechanics.strip_comments(lines)
    block = re.compile(r"\s*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+|async\s+|const\s+)*(?:mod|fn|impl|trait)\b")
    index = 0
    while index < len(lines):
        if not lines[index].strip().startswith(("#[cfg(test)]", "#[cfg(all(test")):
            index += 1
            continue
        start = index
        item = index + 1
        while item < len(lines) and lines[item].strip().startswith("#["):
            item += 1
        if item >= len(lines):
            break
        braced = bool(block.match(lines[item]))
        depth, opened, end = 0, False, item
        for end in range(item, len(lines)):
            text = lines[end]
            # Braces in a string or a character literal are not the item's.
            code = CHAR_LITERAL.sub("", STRING_LITERAL.sub("", RAW_STRING_LITERAL.sub("", text)))
            depth += code.count("{") - code.count("}")
            opened = opened or "{" in code
            stripped = text.rstrip()
            if opened and depth <= 0:
                break
            if not opened and stripped.endswith(";" if braced else (";", ",")):
                break
        covered.update(range(start + 1, end + 2))
        index = end + 1
    return covered


def code_lines(lines):
    """`(number, text)` for each line of a Rust file that is neither comment nor test-only, with the
    comments blanked as `strip_comments` does."""
    inside = test_lines(lines)
    for number, raw in enumerate(mechanics.strip_comments(lines), start=1):
        if number not in inside:
            yield number, raw


def site_at(path, lines, number, raw, **more):
    return {
        "path": str(path),
        "line": number,
        "text": raw.strip()[:200],
        "function": enclosing(lines, number),
        **more,
    }


def sites_matching(sources, pattern):
    """Every line of code that ships which `pattern` finds, with the function it is in."""
    return [
        site_at(path, lines, number, raw)
        for path, lines in sources.items()
        if not is_test_path(path)
        for number, raw in code_lines(lines)
        if pattern.search(raw)
    ]


def identity_sites(sources):
    """Every call outside the tests that turns a name into a thing or asks what a name is."""
    return sites_matching(sources, IDENTITY_CALLS)


def deny_judgements(sources):
    """Every place outside the tests that asks a deny rule about a path by its spelling."""
    return sites_matching(sources, DENY_JUDGEMENTS)


def confinement_rows(sources):
    """Each line of the file that assembles a session's sandbox rows which grants a row or names the
    proxy's socket."""
    lines = sources.get(CONFINEMENT)
    return [
        site_at(CONFINEMENT, lines, number, raw)
        for number, raw in code_lines(lines or [])
        if CONFINEMENT_ROWS.search(raw)
    ]


def layered_sites(sources):
    """Where the settings layers are merged, the unread keys and the permission texts are read, and
    where the names a file set are listed."""
    found = []
    for path, lines in sources.items():
        if is_test_path(path):
            continue
        for number, raw in code_lines(lines):
            if LAYERED_CALLS.search(raw) or (
                path == SETTINGS_FILE and SETTINGS_NAMES.match(raw)
            ):
                found.append(site_at(path, lines, number, raw))
    return found


def program_starts(sources):
    """Every start of a program outside the tests, with the selectors argument the start passes.

    A start is `programs::start(` under any prefix, or a bare `start(` in a file that imports it from
    `programs`. `selectors` is `Kept`, `Checked` or `(not found)` for the first `CodeSelectors::`
    within the lines of the call. The definition in `programs.rs` is not a start.
    """
    found = []
    for path, lines in sources.items():
        if is_test_path(path):
            continue
        stripped = mechanics.strip_comments(lines)
        imports = bool(START_IMPORT.search("\n".join(stripped)))
        for number, raw in code_lines(lines):
            if not (START_QUALIFIED.search(raw) or (imports and START_BARE.search(raw))):
                continue
            call = "\n".join(stripped[number - 1 : number - 1 + START_CALL_LINES])
            chosen = START_SELECTORS.search(call)
            found.append(
                site_at(path, lines, number, raw, selectors=chosen.group(1) if chosen else "(not found)")
            )
    return found


def as_starts(sites, limit=90):
    """Starts as one line each, with the selectors argument each passes."""
    lines = [
        f"- `{site['path']}:{site['line']}` in `{site['function']}`: `{site['selectors']}`"
        for site in sites[:limit]
    ]
    if len(sites) > limit:
        lines.append(f"- ... and {len(sites) - limit} more; `surface.json` lists every start")
    return "\n".join(lines) or "- (none)"


def selector_lines():
    """Where the selector table and its prefixes are declared."""
    text = PROGRAMS_FILE.read_text(encoding="utf-8").split("\n") if PROGRAMS_FILE.is_file() else []
    return [
        f"{PROGRAMS_FILE}:{number} {name}"
        for name in ("CODE_SELECTORS", "CODE_SELECTOR_PREFIXES")
        for number, raw in enumerate(text, start=1)
        if re.match(rf"pub const {name}\b", raw)
    ]


def settings_fields(sources):
    """The fields of `Settings` that hold what a settings file set, read from the declaration.

    The ones that record what was ignored, unreadable or misshapen, and which file said what, are
    left out: they say what happened to a value and are not one a file can set.
    """
    lines = sources.get(SETTINGS_FILE)
    inside, fields = False, []
    for raw in lines or []:
        if not inside:
            inside = bool(SETTINGS_STRUCT.match(raw))
            continue
        if raw.startswith("}"):
            break
        named = SETTINGS_FIELD.match(raw)
        if named and not named.group(1).endswith(SETTINGS_RECORDS) and named.group(1) not in (
            "layers",
            "contested",
            "unread",
            "misshapen",
            "not_obeyed",
        ):
            fields.append(named.group(1))
    return fields


def clause_lines(specs, ids):
    """Where the named clauses are, as `docs/specs/x.md:12 ID: title`."""
    return [
        f"{spec.rel}:{clause.line} {clause.id}: {clause.title}"
        for spec in specs
        for clause in spec.clauses
        if clause.id in ids and not clause.withdrawn
    ]


def call_arguments(lines, index, start):
    """The arguments of the call whose opening parenthesis is `lines[index][start]`, each as the text
    written, or `None` where the call does not close within `CALL_LINES` lines.

    Strings and character literals are skipped over, so a comma or a bracket inside a format string
    divides nothing.
    """
    depth = 0
    arguments, current = [], []
    in_string = escaped = False
    row, column = index, start
    while row < min(len(lines), index + CALL_LINES):
        text = lines[row]
        while column < len(text):
            char = text[column]
            if in_string:
                current.append(char)
                column += 1
                if escaped:
                    escaped = False
                elif char == "\\":
                    escaped = True
                elif char == '"':
                    in_string = False
                continue
            literal = CHAR_LITERAL.match(text, column) if char == "'" else None
            if literal:
                current.append(literal.group(0))
                column = literal.end()
                continue
            column += 1
            if char == '"':
                in_string = True
            elif char in "([{":
                depth += 1
                if depth == 1:
                    continue
            elif char in ")]}":
                depth -= 1
                if depth == 0:
                    arguments.append("".join(current).strip())
                    return [one for one in arguments if one]
            elif char == "," and depth == 1:
                arguments.append("".join(current).strip())
                current = []
                continue
            current.append(char)
        current.append("\n")
        row, column = row + 1, 0
    return None


def is_literal(argument):
    """Whether an argument is one string literal with nothing to fill in."""
    return STRING_LITERAL.fullmatch(argument) is not None and not FORMAT_HOLE.search(argument)


def carries_a_value(kind, arguments):
    """Whether a macro call or a `say` can write something its source text does not spell out.

    A call that never closes in view is listed, since leaving one out is the mistake a list exists to
    avoid.
    """
    if arguments is None:
        return True
    if kind in ("write", "writeln"):
        arguments = arguments[1:]
    if kind == "t":
        # The first argument names the message. What follows is `name = value`, and a value that is
        # not a literal is somebody's text.
        return any(
            not is_literal(argument.partition("=")[2].strip()) for argument in arguments[1:]
        )
    if kind == "say":
        return not (
            arguments and (is_literal(arguments[0]) or re.fullmatch(r"&?t!\(\w+\)", arguments[0]))
        )
    return len(arguments) > 1 or any(not is_literal(one) for one in arguments)


def output_sites(sources):
    """Every `println!`-family macro, `t!` and `say` call in the crates that talk to a person whose
    arguments are not all literals, one entry per line with the kinds found on it."""
    found = {}
    for path, lines in sources.items():
        if is_test_path(path) or not str(path).startswith(OUTPUT_CRATES):
            continue
        written = mechanics.strip_comments(lines)
        for number, raw in code_lines(lines):
            for start in OUTPUT_START.finditer(raw):
                kind = start.group(1) or ("say" if raw[start.start()] == "." else "t")
                arguments = call_arguments(written, number - 1, raw.index("(", start.start()))
                if carries_a_value(kind, arguments):
                    site = found.setdefault(
                        (str(path), number), site_at(path, lines, number, raw, kinds=[])
                    )
                    if kind not in site["kinds"]:
                        site["kinds"].append(kind)
    return [found[key] for key in sorted(found)]


def window_sinks():
    """Where the desktop window's source puts text into the page as markup or preformatted text."""
    found = []
    for path in sorted(WINDOW_ROOT.rglob("*")):
        if (
            path.suffix not in WINDOW_SOURCE_SUFFIXES
            or "node_modules" in path.parts
            or ".test." in path.name
        ):
            continue
        lines = path.read_text(encoding="utf-8", errors="replace").split("\n")
        component = "(top level)"
        for number, raw in enumerate(lines, start=1):
            named = WINDOW_COMPONENT.match(raw)
            if named:
                component = named.group(1)
            if WINDOW_SINKS.search(raw) and not raw.lstrip().startswith(("*", "//", "/*")):
                found.append(
                    {
                        "path": str(path),
                        "line": number,
                        "text": raw.strip()[:200],
                        "function": component,
                    }
                )
    return found


def tool_files():
    """The scripts and hooks a maintainer's tools run, as paths from the repository root."""
    return sorted(
        {
            str(path)
            for pattern in TOOL_FILES
            for path in Path().glob(pattern)
            if path.is_file()
        }
    )


def tool_definitions():
    """The files that tell a tool what it may run: the agent and skill definitions and the settings."""
    return sorted(
        {
            str(path)
            for pattern in TOOL_DEFINITIONS
            for path in Path().glob(pattern)
            if path.is_file()
        }
    )


def process_starts(files):
    """The places the scripts start a process, with the function each is in."""
    found = []
    for name in files:
        if not name.endswith(".py"):
            continue
        lines = Path(name).read_text(encoding="utf-8", errors="replace").split("\n")
        for number, raw in enumerate(lines, start=1):
            if STARTS_A_PROCESS.search(raw) and not raw.lstrip().startswith("#"):
                found.append(
                    {
                        "path": name,
                        "line": number,
                        "text": raw.strip()[:200],
                        "function": python_function(lines, number),
                    }
                )
    return found


def python_function(lines, number):
    """The `def` a line of Python is inside, by walking back to the nearest one at a smaller indent."""
    indent = len(lines[number - 1]) - len(lines[number - 1].lstrip())
    for index in range(number - 2, -1, -1):
        raw = lines[index]
        named = PYTHON_DEF.match(raw)
        if named and len(named.group(1)) < indent:
            return named.group(2)
    return "(top level)"


def make_recipes():
    """The Makefile's recipe lines that set git configuration, with the target each belongs to."""
    path = Path("Makefile")
    if not path.is_file():
        return []
    found, target = [], None
    held, first = "", 0
    for number, raw in enumerate(path.read_text(encoding="utf-8").split("\n"), start=1):
        if held:
            held += " " + raw.strip()
        elif raw.startswith("\t"):
            held, first = raw, number
        named = None if held else MAKE_TARGET.match(raw)
        if named:
            target = named.group(1)
        if held and not held.endswith("\\"):
            # A recipe line written over several lines is one command, read from its first line.
            matched = MAKE_RECIPE_GIT.search(held)
            if matched:
                # The text runs to a little past the end of the match, so a long recipe still shows the
                # configuration it sets.
                text = held.strip()
                found.append(
                    {
                        "path": "Makefile",
                        "line": first,
                        "text": text[: max(200, matched.end() + 100)],
                        "function": target,
                    }
                )
            held = ""
        elif held:
            held = held[:-1].rstrip()
    return found


def plain(text, limit=200):
    """One line of visible text: no control or invisible characters, runs of spaces collapsed, cut at
    `limit`. A title is somebody else's text, and a lane reads the file it goes into."""
    kept = "".join(
        " " if one.isspace() else one
        for one in text
        if one.isspace() or unicodedata.category(one) not in INVISIBLE
    )
    return " ".join(kept.split())[:limit]


def tracker_entries(repo, since=None):
    """The security issues the tracker holds, as `(number, state, title)`, or why they could not be read.

    Read only. Nothing in this skill posts, and a run that cannot reach the tracker still audits: the
    verifiers search it themselves.
    """
    if since is not None:
        try:
            listed = json.loads(Path(since).read_text(encoding="utf-8"))
        except (OSError, ValueError) as problem:
            return [], f"{since} could not be read: {problem}"
    else:
        try:
            done = subprocess.run(  # nosemgrep: gitlab.bandit.B603
                [
                    "gh", "issue", "list", "--repo", repo, "--label", "security",
                    "--state", "all", "--limit", str(TRACKER_LIMIT),
                    "--json", "number,title,state",
                ],
                capture_output=True,
                text=True,
                check=False,
                timeout=TRACKER_TIMEOUT,
            )
        except (OSError, subprocess.SubprocessError) as problem:
            return [], f"gh could not be run: {problem}"
        if done.returncode != 0:
            return [], f"gh exited {done.returncode}: {plain(done.stderr, 300)}"
        try:
            listed = json.loads(done.stdout)
        except ValueError as problem:
            return [], f"gh printed no list: {problem}"
    entries = []
    for one in listed if isinstance(listed, list) else []:
        if isinstance(one, dict) and isinstance(one.get("number"), int):
            state, title = plain(str(one.get("state", ""))).lower(), plain(str(one.get("title", "")))
            entries.append((one["number"], state, title))
    return sorted(entries), None


def write_tracker(work_dir, entries, problem):
    """The tracker's titles as one file for the lanes to compare a candidate with."""
    path = work_dir / TRACKER_FILE
    if problem:
        body = f"(the tracker could not be read: {problem})\n"
    else:
        body = "".join(f"#{number} {state}: {title}\n" for number, state, title in entries)
        body = body or "(the tracker holds no security issue)\n"
        if len(entries) >= TRACKER_LIMIT:
            body = f"(only the newest {TRACKER_LIMIT} security issues were listed, so older ones are missing)\n" + body
    path.write_text(body, encoding="utf-8")
    return path


def surface(sources, specs):
    """Everything the lanes are given, gathered once."""
    construction = []
    for constructor in CONSTRUCTORS:
        construction.extend(sites_for(constructor, sources))
    governed = {path for spec in specs for path in spec.governs}
    tools = tool_files()
    label_touching = sorted(
        {
            site["path"]
            for site in construction
            if not site["test_file"] and site["path"] not in governed
        }
    )
    return {
        "construction": construction,
        "unwitnessed_reads": sites_for(UNWITNESSED_READ, sources),
        "releases": sites_for(RELEASE, sources),
        "witness": sites_for(WITNESS, sources),
        "gates": {gate: sites_for(gate, sources) for gate in GATES},
        "ungoverned_label_files": label_touching,
        "workflows": sorted(str(one) for one in WORKFLOWS.glob("*.y*ml")),
        "dependency_files": sorted(
            str(one) for one in (Path(".config/deny.toml"), Path("Cargo.lock")) if one.is_file()
        ),
        "second_client": sorted(
            str(path)
            for path in sources
            if not path.is_relative_to(Path("crates/net"))
            and "/tests/" not in str(path)
            and any("ureq::" in line for line in sources[path])
        ),
        "prompt_files": prompt_files(specs),
        "prompts": prompt_sites(sources, specs),
        "other_prompts": other_prompt_sites(sources),
        "identity": identity_sites(sources),
        "deny_judgements": deny_judgements(sources),
        "confinement_rows": confinement_rows(sources),
        "layered": layered_sites(sources),
        "settings_fields": settings_fields(sources),
        "layer_clauses": clause_lines(specs, LAYER_CLAUSES),
        "outputs": output_sites(sources),
        "window_sinks": window_sinks(),
        "tool_files": tools,
        "tool_definitions": tool_definitions(),
        "process_starts": process_starts(tools),
        "make_recipes": make_recipes(),
        "program_starts": program_starts(sources),
        "selector_lines": selector_lines(),
        "selector_clauses": clause_lines(specs, SELECTOR_CLAUSES),
    }


def as_paths(paths):
    return "\n".join(f"- `{one}`" for one in paths) or "- (none)"


def as_files(sites, limit=80):
    """Sites as one line per file, the busiest first, with the functions to open.

    A list cut after sixty sites is the first few files in the alphabet, which is not where the
    sites are. A count per file says where to read, and `surface.json` has every site.
    """
    by_file = {}
    for site in sites:
        by_file.setdefault(site["path"], []).append(site)
    ranked = sorted(by_file.items(), key=lambda item: (-len(item[1]), item[0]))
    lines = []
    for path, group in ranked[:limit]:
        functions = list(dict.fromkeys(f"`{site['function']}`" for site in group))
        shown = ", ".join(functions[:6])
        more = f" and {len(functions) - 6} more" if len(functions) > 6 else ""
        count = f"{len(group)} site" + ("" if len(group) == 1 else "s")
        lines.append(f"- `{path}`: {count}, in {shown}{more}")
    if len(ranked) > limit:
        lines.append(
            f"- ... and {len(ranked) - limit} more files; `surface.json` lists every site"
        )
    return "\n".join(lines) or "- (none)"


def as_list(sites, limit=60):
    lines = []
    for site in sites[:limit]:
        lines.append(f"- `{site['path']}:{site['line']}` in `{site['function']}`")
    if len(sites) > limit:
        lines.append(f"- ... and {len(sites) - limit} more; the enumerator wrote them all to the "
                     "manifest, read it rather than guessing")
    return "\n".join(lines) or "- (none)"


def read_prompt(name):
    """One lane's prompt: what every lane is told, then the lane, then what every lane returns.

    The rule an auditor works to and the shape of the answer are the same for all of them, and a
    lane file that restated either would be a second place for them to drift.
    """
    lanes = Path(__file__).resolve().parent / "lanes"
    return "\n".join(
        (lanes / part).read_text(encoding="utf-8").rstrip()
        for part in ("_preamble.md", f"{name}.md", "_output.md")
    )


def build_lane(name, found, specs, results_file, surface_file=None, tracker_file=None):
    """One lane's instructions, with the places it starts from filled in."""
    interesting = [
        site
        for site in found["construction"]
        if not site["core"] and not site["test_file"]
    ]
    releases = [site for site in found["releases"] if not site["test_file"]]
    _, header, rows, entries = register_of(specs)
    drawn = header + [["---"] * len(header[0])] + rows if header else []
    filling = {
        "results_file": results_file,
        # Absolute, because a lane is read by a subagent whose working directory is its own business,
        # and every other path in here is relative to this one.
        "repo_root": str(Path.cwd()),
        "surface_file": str(surface_file) if surface_file else "(not written)",
        "construction_count": len(interesting),
        "construction_sites": as_list(interesting),
        "unwitnessed_reads": as_list(
            [s for s in found["unwitnessed_reads"] if not s["test_file"]]
        ),
        "release_count": len(releases),
        "release_sites": as_list(releases, limit=90),
        "witness_sites": as_list(found["witness"], limit=50),
        "gate_sites": "\n".join(
            f"- `{gate}`: {len(sites)} uses" for gate, sites in found["gates"].items()
        ),
        "ungoverned": "\n".join(f"- `{one}`" for one in found["ungoverned_label_files"])
        or "- (none)",
        "bracket_clauses": "\n".join(
            f"- `{spec.rel}:{clause.line}` {clause.id}: {clause.title}"
            for spec, clause in bracket_clauses(specs)
        )
        or "- (none)",
        "guarantee_specs": "\n".join(
            f"- `docs/specs/{one}`" for one in GUARANTEE_SPECS if Path(f"docs/specs/{one}").is_file()
        ),
        "labels_spec": str(LABELS_SPEC),
        "review_doc": str(REVIEW_DOC),
        "workflow_files": as_paths(found["workflows"]),
        "dependency_files": as_paths(found["dependency_files"]),
        "second_client": as_paths(found["second_client"]),
        "prompt_files": as_paths(found["prompt_files"]),
        "prompt_sites": as_list(found["prompts"]),
        "other_prompt_sites": as_list(found["other_prompts"]),
        "register_rows": "\n".join("| " + " | ".join(cells) + " |" for cells in drawn)
        or "- (none)",
        "kept_in": "\n".join(f"- `{one}`" for one in entries) or "- (none)",
        "tracker_file": str(tracker_file) if tracker_file else "(not written)",
        "identity_count": len(found["identity"]),
        "identity_files": as_files(found["identity"]),
        "deny_count": len(found["deny_judgements"]),
        "deny_files": as_files(found["deny_judgements"]),
        "confinement_rows": as_list(found["confinement_rows"]),
        "layer_clauses": "\n".join(f"- `{one}`" for one in found["layer_clauses"]) or "- (none)",
        "layered_sites": as_list(found["layered"]),
        "settings_fields": ", ".join(f"`{one}`" for one in found["settings_fields"]) or "(none)",
        "output_count": len(found["outputs"]),
        "output_files": as_files(found["outputs"]),
        "window_sinks": as_list(found["window_sinks"]),
        "tool_files": as_paths(found["tool_files"]),
        "tool_definitions": as_paths(found["tool_definitions"]),
        "process_starts": as_files(found["process_starts"]),
        "make_recipes": as_list(found["make_recipes"]),
        "start_count": len(found["program_starts"]),
        "start_sites": as_starts(found["program_starts"]),
        "selector_sites": "\n".join(f"- `{one}`" for one in found["selector_lines"]) or "- (none)",
        "selector_clauses": "\n".join(f"- `{one}`" for one in found["selector_clauses"]) or "- (none)",
        "selector_docs": "\n".join(f"- `{one}`" for one in SELECTOR_DOCS if Path(one).is_file()) or "- (none)",
    }
    return read_prompt(name).format(**filling)


def changed_lanes(base, specs, found=None):
    """The lanes worth running for what a branch touched.

    A branch that edits no Rust still wants the two documentation lanes, and one that touches
    `policy.rs` wants everything. `found` is the surface, so the identity lane runs for a file that
    makes a decision on a name, and for any Rust file where there is no surface to ask.
    """
    touched = set(mechanics.changed_files(base))
    if not touched:
        return list(LANES)
    rust = {one for one in touched if one.endswith(".rs")}
    lanes = set()
    if rust:
        lanes.update({"laundering", "gates", "entry-to-planner"})
    if any("policy.rs" in one or "value.rs" in one or "label.rs" in one for one in rust):
        lanes.update({"decisions-after-release", "known-costs"})
    if any(one.startswith("docs/specs/") for one in touched):
        lanes.update({"clause-permits-violation", "unpinned-guarantee"})
    if any(
        one.startswith(".github/")
        or Path(one).name.startswith("Dockerfile")
        or one.endswith(("Makefile", "Cargo.toml", "Cargo.lock", ".config/deny.toml"))
        for one in touched
    ):
        lanes.add("supply-chain")
    if touched & set(prompt_files(specs) + prompt_spec_files(specs)):
        lanes.add("shown-before-answered")
    if touches_kept_answers(touched, specs):
        lanes.add("approval-binding")
    names = {str(CONFINEMENT)}
    if found is not None:
        names.update(site["path"] for site in found["identity"] + found["deny_judgements"])
    if rust and (found is None or rust & names):
        lanes.add("identity")
    if any(
        one.startswith("crates/config/") or one in ("docs/specs/backends.md", str(SETTINGS_FILE))
        for one in touched
    ):
        lanes.add("checkout-controls")
    if any(one.startswith(OUTPUT_CRATES + (str(WINDOW_ROOT) + "/",)) for one in touched):
        lanes.add("output-sinks")
    if any(one.startswith(("agents/", "contrib/", ".githooks/")) or one == "Makefile" for one in touched):
        lanes.add("tooling")
    starts = {str(PROGRAMS_FILE), *SELECTOR_DOCS}
    if found is not None:
        starts.update(site["path"] for site in found.get("program_starts", []))
    if touched & starts or (found is None and rust):
        lanes.add("inherited-environment")
    return sorted(lanes) or list(LANES)


def touches_kept_answers(touched, specs):
    """Whether any of these paths is where an answer is kept, asked for or registered."""
    binding = (
        set(REMEMBERED_SETS)
        | {str(one[0]) for one in REGISTERED.values()}
        | {str(CHANGES_TABLE_FILE)}
    )
    return bool(touched & (binding | set(prompt_files(specs) + prompt_spec_files(specs))))


def uncommitted_files():
    """Every path the working tree differs from `HEAD` in: staged, unstaged and untracked.

    A rename names both paths, since the one it left is as much a change as the one it arrived at.
    """
    done = subprocess.run(
        ["git", "status", "--porcelain", "-z", "--untracked-files=all"],
        capture_output=True,
        text=True,
        check=True,
    )
    entries = done.stdout.split("\0")
    paths = []
    index = 0
    while index < len(entries):
        entry = entries[index]
        index += 1
        if len(entry) < 4:
            continue
        paths.append(entry[3:])
        if entry[0] in "RC" or entry[1] in "RC":
            paths.append(entries[index])
            index += 1
    return paths


def branch_files():
    """Every path this branch has changed since it left the default branch, committed or not.

    A session that commits before it stops leaves a clean working tree, so the uncommitted files
    alone would say it touched nothing. The default branch is `upstream/main` where the checkout
    has one and `origin/main` otherwise, as `make check-affected` measures from.
    """
    paths = set(uncommitted_files())
    for base in ("upstream/main", "origin/main"):
        done = subprocess.run(
            ["git", "diff", "--name-only", f"{base}...HEAD"],
            capture_output=True,
            text=True,
            check=False,
        )
        if done.returncode == 0:
            paths.update(line for line in done.stdout.split("\n") if line)
            break
    return paths


def stop_response(payload, findings):
    """What the `Stop` hook tells Claude Code about a tree the mechanical pass found fault with.

    The first stop is blocked and given the findings, so the session fixes them before it ends. A
    stop that follows a block is let through with the findings shown to the person, because a session
    that cannot fix one would otherwise never end. CI runs the same pass and is the backstop.
    """
    errors = [one for one in findings if one["severity"] == ERROR]
    if not errors:
        return None
    report = render(errors)
    if payload.get("stop_hook_active"):
        return {"systemMessage": f"make check-security still fails:\n{report}"}
    return {
        "decision": "block",
        "reason": f"make check-security fails on this working tree. Fix these, then stop again.\n{report}",
    }


def stop_hook():
    """Run for Claude Code's `Stop` event, from `agents/settings.json`.

    Reads the event on standard input and writes the response on standard output. A branch that
    touches none of the paths that bind an answer to a key is not checked, so a task that never went
    near them stops as quickly as it would without the hook. Where git cannot say what changed the
    hook says so on standard error and lets the stop through, since a hook that fails on every stop
    in a checkout git will not read teaches its reader to ignore it.
    """
    os.chdir(Path(__file__).resolve().parents[3])
    try:
        payload = json.loads(sys.stdin.read() or "{}")
    except ValueError:
        payload = {}
    if not isinstance(payload, dict):
        payload = {}
    try:
        touched = branch_files()
    except (OSError, subprocess.CalledProcessError) as problem:
        print(f"the Stop hook could not ask git what changed: {problem}", file=sys.stderr)
        return 0
    findings = kept_answer_findings(touched, load_specs())
    if findings is None:
        return 0
    response = stop_response(payload, findings)
    if response:
        print(json.dumps(response))
    return 0


def kept_answer_findings(touched, specs):
    """The mechanical findings for a change to the paths that keep answers, or None for any other.

    The paths are the ones `touches_kept_answers` names. The `Stop` hook and `--before-pr` both ask
    this, so the two cannot disagree about which changes are checked.
    """
    if not touches_kept_answers(touched, specs):
        return None
    return mechanical_findings(specs, mechanics.load_sources())


def before_pull_request(base):
    """Check a branch before its pull request is opened.

    The files are the ones `--changed` measures: those the branch's commits change since `base`,
    and the staged and unstaged changes to tracked files. Untracked files are not counted, since a
    pull request carries only what is committed. Where the files reach no path that keeps answers
    (`touches_kept_answers`) nothing is checked and the exit status is 0. Where they do, the
    mechanical half runs and the exit status is 1 on any error. An empty base, or one git cannot
    resolve, is bad use, exit status 2, since measuring from it would find nothing and let the pull
    request open unchecked.
    """
    if not base.strip():
        print("--before-pr needs a base to measure the branch from", file=sys.stderr)
        return 2
    known = subprocess.run(
        ["git", "rev-parse", "--verify", "--quiet", f"{base}^{{commit}}"],
        capture_output=True,
        text=True,
        check=False,
    )
    if known.returncode != 0:
        print(f"git cannot resolve {base} to a commit", file=sys.stderr)
        return 2
    findings = kept_answer_findings(set(mechanics.changed_files(base)), load_specs())
    if findings is None:
        print(f"the diff against {base} reaches no path that keeps answers, nothing was checked")
        return 0
    print(render(findings), file=sys.stderr)
    errors = sum(1 for one in findings if one["severity"] == ERROR)
    print(f"the diff against {base} reaches a path that keeps answers: {errors} findings at error")
    return 1 if errors else 0


def render(findings):
    lines = []
    for item in sorted(findings, key=lambda f: 0 if f["severity"] == ERROR else 1):
        mark = "error" if item["severity"] == ERROR else "warn "
        lines.append(f"  {mark}  {item['summary']}")
        for one in item.get("evidence") or []:
            lines.append(f"         at {one}")
        if item.get("fix"):
            lines.append(f"         fix: {item['fix']}")
    errors = sum(1 for f in findings if f["severity"] == ERROR)
    lines.append("")
    lines.append(f"{len(findings)} mechanical findings, {errors} at error")
    if not findings:
        lines.append("the mechanical pass found nothing")
    return "\n".join(lines)


def mechanical_findings(specs, sources):
    """Everything a tool can decide about the tree, which is what `make check-security` runs."""
    findings = list(check_exception_counts())
    findings += list(check_network_clients_are_recorded(sources))
    findings += list(check_prompt_split())
    findings += list(check_process_starts_are_marked(sources))
    findings += list(check_program_lookups_follow_the_record(sources))
    findings += list(check_labelled_impls(sources))
    findings += list(check_slot_address_debug(sources))
    findings += list(check_exhaustive_reader_docs(sources))
    findings += list(check_construction_pinned(specs, sources))
    findings += list(check_gates_pinned(specs, sources))
    findings += list(check_label_builders_accounted(specs, sources))
    findings += list(check_key_sites_exhaustive(specs, sources))
    findings += list(check_key_steps_join_no_names(specs, sources))
    findings += list(check_pinned_actions())
    findings += list(check_pinned_images())
    findings += list(check_downloads_verified())
    findings += list(check_privileged_job_runs_only_its_own_code())
    findings += list(check_checkout_ref_is_qualified())
    findings += list(check_grant_is_behind_an_environment())
    findings += list(check_required_checks_are_the_gates())
    findings += list(check_run_files_have_owners())
    findings += list(check_python_runs_isolated())
    findings += list(check_guarantee_specs_exist())
    findings += list(check_unpinned_guarantee_clauses(specs))
    findings += list(check_answers_registered(specs, sources))
    findings += list(check_changes_under_a_yes(specs, sources))
    return findings


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lanes", nargs="*", help=f"default: every lane. One of: {', '.join(LANES)}")
    parser.add_argument("--work-dir", default=None)
    parser.add_argument("--mechanical-only", action="store_true", help="no lanes, no model")
    parser.add_argument("--changed", metavar="BASE", default=None, help="lanes for a branch's diff")
    parser.add_argument("--json", action="store_true")
    parser.add_argument(
        "--tracker",
        metavar="FILE",
        default=None,
        help="read the security issues from this file, the JSON `gh issue list --json "
        "number,title,state` prints, instead of asking GitHub",
    )
    parser.add_argument(
        "--stop-hook",
        action="store_true",
        help="answer Claude Code's Stop event: check a branch touching the paths that keep answers",
    )
    parser.add_argument(
        "--before-pr",
        metavar="BASE",
        default=None,
        help="run the mechanical half where the diff against BASE reaches a path that keeps answers",
    )
    args = parser.parse_args()

    if args.stop_hook:
        return stop_hook()

    if not Path("docs/specs").is_dir():
        print("run this from the repository root", file=sys.stderr)
        return 2

    if args.before_pr is not None and args.lanes:
        parser.error("--before-pr takes no lane names")
    if args.before_pr is not None:
        return before_pull_request(args.before_pr)

    specs = load_specs()
    sources = mechanics.load_sources()

    findings = mechanical_findings(specs, sources)

    unknown = [one for one in args.lanes if one not in LANES]
    if unknown:
        print(f"no such lane: {', '.join(unknown)}", file=sys.stderr)
        return 2
    found = surface(sources, specs)
    chosen = args.lanes or (
        changed_lanes(args.changed, specs, found) if args.changed else list(LANES)
    )
    if args.mechanical_only:
        chosen = []

    work_dir = Path(args.work_dir or tempfile.mkdtemp(prefix="security-audit-"))
    work_dir.mkdir(parents=True, exist_ok=True)

    # The surface is every site in the tree and it is already baked into the lane prompts, but a lane
    # prompt lists at most ninety of anything: past that it is a wall nobody reads and the lane spends
    # its run on the first page. So the whole of it goes to a file the prompts name.
    surface_file = work_dir / "surface.json"
    surface_file.write_text(json.dumps(found, indent=2), encoding="utf-8")

    # The tracker is read once, and only for a run that has lanes to give it to: `make check-security`
    # runs the mechanical half in CI and has no use for the network.
    tracker_file, tracker_line = None, None
    if chosen:
        entries, problem = tracker_entries(TRACKER_REPO, args.tracker)
        tracker_file = write_tracker(work_dir, entries, problem)
        tracker_line = (
            f"the tracker could not be read, so the lanes compare with nothing: {problem}"
            if problem
            else f"{len(entries)} security issues written to {tracker_file} for the lanes"
        )

    lanes = []
    for name in chosen:
        results_file = work_dir / f"{name}_results.json"
        prompt_file = work_dir / f"{name}_prompt.md"
        prompt_file.write_text(
            build_lane(name, found, specs, results_file, surface_file, tracker_file),
            encoding="utf-8",
        )
        lanes.append(
            {
                "lane": name,
                "prompt_file": str(prompt_file),
                "results_file": str(results_file),
            }
        )

    # The manifest holds a pointer to it rather than the surface itself, because the manifest is the
    # one thing the session orchestrating a run reads, and a session that reads two hundred kilobytes
    # of call sites is the session this pipeline exists to avoid.
    manifest = {
        "work_dir": str(work_dir),
        "lanes": lanes,
        "mechanical_findings": findings,
        "surface_file": str(surface_file),
        "progress_lines": [
            f"{len(found['construction'])} construction sites, "
            f"{len(found['releases'])} releases, {len(lanes)} lanes",
        ]
        + ([tracker_line] if tracker_line else []),
    }
    manifest_path = workdir.write_manifest(work_dir, manifest)

    print(render(findings), file=sys.stderr)
    if args.json:
        print(json.dumps(manifest, indent=2))
    else:
        print(json.dumps({"work_dir": str(work_dir), "manifest": str(manifest_path)}))
    return 1 if any(f["severity"] == ERROR for f in findings) else 0


if __name__ == "__main__":
    sys.exit(main())
