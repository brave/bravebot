#!/usr/bin/env python3
"""Compare the token usage of coding agents on the same tasks, model and cache settings.

    bench.py list   [--config FILE]
    bench.py run    --config FILE [--only a,b] [--scenarios x,y] [--repeats N] [--out FILE]
    bench.py report RESULTS.jsonl [--cache] [--plot DIR]
    bench.py --selftest

A contestant is one tool (bravebot, Claude Code, Codex, opencode, or the `reference` loop that talks to an
OpenAI-compatible endpoint such as OpenRouter) pointed at one model. Two contestants may be the
same tool on different models or routes, which is how Bedrock is compared with Brave's own
endpoint or with OpenRouter. See README.md.

Standard library only. matplotlib is imported by `report --plot` and nowhere else.
"""

import argparse
import hashlib
import http.client
import http.server
import json
import math
import os
import pathlib
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from dataclasses import dataclass, field, replace

HERE = pathlib.Path(__file__).resolve().parent

# Price of each kind of token, in units of one uncached input token. A cached read costs a tenth
# of a fresh token on both Anthropic and OpenAI models. Anthropic charges a quarter more for a
# cache write and OpenAI charges nothing extra. Output is the usual list-price ratio. A contestant
# can name a profile or state its own numbers under `weights`.
#
# `write_1h` is the price of a cache write for the one-hour lifetime. Anthropic charges twice the base
# price for it and 1.25 times for a five-minute write. A turn's `cache_write_1h` is the part of its
# `cache_write` that the tool reported as a one-hour write, so the rest is weighted at `write`. A
# weights table with no `write_1h` prices a one-hour write as `write`.
WEIGHT_PROFILES = {
    "anthropic": {"write": 1.25, "write_1h": 2.0, "read": 0.10, "output": 5.0},
    "openai": {"write": 1.0, "write_1h": 1.0, "read": 0.10, "output": 8.0},
}


class BenchError(Exception):
    """A turn that could not be run or read. It is recorded as a failed turn, not raised further."""


@dataclass
class Usage:
    """What one turn cost, with every tool's accounting reduced to the same six numbers.

    `fresh` is prompt tokens that were neither read from nor written to a cache, so the prompt is
    the sum of the first three. `cache_write_1h` is the part of `cache_write` written for the
    one-hour lifetime, 0 where the tool does not say, and is not added to the prompt a second time.
    `requests` counts model calls and is approximate for tools that do not report it.
    """

    fresh: int = 0
    cache_read: int = 0
    cache_write: int = 0
    output: int = 0
    requests: int = 0
    cache_write_1h: int = 0

    def __add__(self, other):
        return Usage(
            self.fresh + other.fresh,
            self.cache_read + other.cache_read,
            self.cache_write + other.cache_write,
            self.output + other.output,
            self.requests + other.requests,
            self.cache_write_1h + other.cache_write_1h,
        )

    @property
    def prompt(self):
        return self.fresh + self.cache_read + self.cache_write

    def cost(self, weights):
        # A one-hour share past the write is cut to it, so a wrong figure cannot price a token twice.
        long = min(self.cache_write_1h, self.cache_write)
        return (
            self.fresh
            + weights["write"] * (self.cache_write - long)
            + weights.get("write_1h", weights["write"]) * long
            + weights["read"] * self.cache_read
            + weights["output"] * self.output
        )


@dataclass
class Turn:
    prompt: str
    check: object  # (workdir: Path, reply: str) -> bool
    # Delegates the turn has to start. Applied only where the tool reports how many it started.
    min_delegates: int = 0
    # Compactions the conversation has to have made by the end of this turn, and nested delegates (one
    # started by another delegate) the turn has to have started. Both are read from the `--trace`
    # trail, so they apply only where the tool reports one, which is bravebot.
    min_compactions: int = 0
    min_nested: int = 0
    # A skill the turn has to load with `load_skill`. Applied only where the tool reports its calls.
    loads: str = ""
    # Whether the run waits `resume_gap` seconds before this turn, so the turn starts after the
    # prompt cache has expired.
    gap: bool = False


@dataclass
class Scenario:
    name: str
    category: str
    description: str
    setup: object  # (workdir: Path) -> None
    turns: list
    system_extra: str = ""
    # (home: Path, workdir: Path) -> None. A scenario with one runs with `BRAVEBOT_HOME` set to a
    # fresh directory it fills, so it loads skills and MCP servers a person would have configured.
    home: object = None
    # The tools the scenario can run on. Empty means every tool.
    tools: tuple = ()
    # Flags added to every bravebot command of the scenario, such as `--goal`. Other tools never run a
    # scenario that has them, since `tools` limits it to bravebot.
    bravebot_args: tuple = ()
    # (mode, request) for a scenario run against the bench's own fake endpoint, which fails the
    # request with that number once: `mode` is an HTTP status such as "429", "stream" for a reply cut
    # part way, or "none" for the run with no failure. None for every other scenario.
    fault: object = None
    # Environment variables set for every command of the scenario, over the contestant's own.
    env: dict = field(default_factory=dict)


@dataclass
class TurnResult:
    usage: Usage
    reply: str = ""
    tool_calls: int = 0
    cost_usd: float = 0.0
    # Delegates the turn started, or None where the tool does not say.
    delegates: object = None
    # The skills the turn loaded with `load_skill` and was not refused, or None where the tool does
    # not say.
    loaded: object = None
    # How many calls of each tool the turn made and was not refused, as a dict, and the targets of
    # its `read_file` calls in order. None where the tool does not say.
    by_tool: object = None
    reads: object = None
    # One dict per model request of the turn, from the `request` object of each `usage` event of a
    # `--json-stream` run: input, output, cache_read, cache_write, cache_write_1h (the part of
    # cache_write written for the one-hour lifetime, 0 from a bravebot that does not write it),
    # delegate_depth (None where the
    # turn's own planner made the request) and since_previous_request_ms (None for the turn's first
    # request, and from a bravebot that does not write it). None where the tool does not say.
    requests_detail: object = None
    # Compactions the conversation has made up to and including this turn, and the nested delegates
    # this turn started, as the `--trace` trail records them. None where the trail was not read.
    compactions: object = None
    nested: object = None
    reported_model: object = None


# ---------------------------------------------------------------------------------------------
# Scenarios
# ---------------------------------------------------------------------------------------------


def _says(text):
    return lambda workdir, reply: text.lower() in reply.lower()


def _setup_read_count(workdir):
    for name, lines in (("a.txt", 7), ("b.txt", 11), ("c.txt", 13)):
        (workdir / name).write_text("".join(f"{name} line {i}\n" for i in range(lines)))


CALC_PY = """def median(values):
    s = sorted(values)
    n = len(s)
    mid = n // 2
    if n % 2 == 0:
        return s[mid]
    return s[mid]
"""

TEST_CALC_PY = """from calc import median

assert median([1, 3, 2]) == 2
assert median([4, 1, 3, 2]) == 2.5
assert median([5]) == 5
print("OK")
"""


def _setup_fix_bug(workdir):
    (workdir / "calc.py").write_text(CALC_PY)
    (workdir / "test_calc.py").write_text(TEST_CALC_PY)


def _check_fix_bug(workdir, reply):
    if (workdir / "test_calc.py").read_text() != TEST_CALC_PY:
        return False
    done = subprocess.run(
        [sys.executable, "test_calc.py"], cwd=workdir, capture_output=True, text=True, timeout=30
    )
    return done.returncode == 0 and "OK" in done.stdout


def _setup_find_symbol(workdir):
    package = workdir / "pkg"
    package.mkdir()
    for n in range(40):
        body = "".join(
            f"def helper_{n:02d}_{k}(x):\n    return x + {n * 3 + i}\n\n" for i, k in enumerate("abc")
        )
        if n == 27:
            body += "def reconcile_ledger_7f3a(entries):\n    return sorted(entries)\n"
        (package / f"mod_{n:02d}.py").write_text(body)


def _note_value(n):
    return hashlib.md5(f"item-{n}".encode()).hexdigest()[:8]


def _setup_notes(workdir):
    (workdir / "notes.txt").write_text(
        "".join(f"item-{n:03d}: value={_note_value(n)}\n" for n in range(120))
    )


def _asks_value(n):
    return Turn(
        f"What is the value for item-{n:03d}? Reply with the value only.",
        _says(_note_value(n)),
    )


def _part_key(n):
    return hashlib.md5(f"part-{n}".encode()).hexdigest()[:8]


def _setup_parts(workdir):
    """Four files of filler with one `key:` line each, so a delegate has real text to read."""
    for n in range(1, 5):
        lines = [f"part {n} filler line {i}: nothing to report\n" for i in range(150)]
        lines.insert(75, f"key: {_part_key(n)}\n")
        (workdir / f"part_{n}.txt").write_text("".join(lines))


def _delegate_one(n):
    return Turn(
        f"Start one delegate (a separate sub-agent) to read part_{n}.txt and report the value on "
        f"its line starting with 'key:'. Reply with that value only.",
        _says(_part_key(n)),
        min_delegates=1,
    )


def _style_guide(rules):
    return "Follow these house rules in every reply.\n" + "".join(
        f"Rule {n}: when a request touches area {n}, state the area number once and keep the "
        f"wording plain.\n"
        for n in range(1, rules + 1)
    )


def _digest(label):
    return hashlib.sha256(label.encode()).hexdigest()[:8]


TYPICAL_SKILLS = (
    ("commit-style", "How commit messages are written in this project. Use before writing one."),
    ("review-checklist", "What a code review checks, in order. Use when asked to review a change."),
    ("release-notes", "How release notes are drafted from merged changes. Use when preparing a release."),
    ("migration-plan", "How a schema migration is planned and rolled back. Use before changing a table."),
    ("incident-report", "The sections of an incident report. Use after an outage."),
    ("api-design", "Naming and versioning rules for public interfaces. Use when adding an endpoint."),
    ("test-triage", "How a failing test is classified as a bug, a flake or a stale fixture."),
    ("changelog-entry", "The one-line format of a changelog entry. Use when a change ships."),
)


def _write_skill(home, name, description, body):
    folder = home / "skills" / name
    folder.mkdir(parents=True)
    (folder / "SKILL.md").write_text(f"---\nname: {name}\ndescription: {description}\n---\n\n{body}")


def _filler_body(name, lines=40):
    return "".join(
        f"{i}. When working on {name}, state the area you are in and keep the wording plain.\n"
        for i in range(1, lines + 1)
    )


STUB_MCP_SERVER = HERE / "fixtures" / "stub_mcp_server.py"


def _setup_configured_home(home):
    """A state directory with eight skills and one stdio MCP server that offers eight tools.

    The server is requested in the user settings, so a run without `--safe` starts it. The program
    is the interpreter running bench.py, by its real path, and the script is a file the server may
    read (mcp-servers.md SERVERS-10).
    """
    for name, description in TYPICAL_SKILLS:
        _write_skill(home, name, description, _filler_body(name))
    script = str(STUB_MCP_SERVER.resolve())
    (home / "mcp.json").write_text(json.dumps({"servers": {"bench": {
        "transport": "stdio", "argv": [os.path.realpath(sys.executable), script],
        "reads": [script]}}}))
    (home / "settings.json").write_text(json.dumps({"mcp": {"request": ["bench"]}}))


def _check_configured(workdir, reply):
    """The count the skills overview states, and the name of a tool only the stand-in server has."""
    return (re.search(r"\b%d\b" % len(TYPICAL_SKILLS), reply) is not None
            and "ledger_probe" in reply)


SKILL_NAME = "ledger-rounding"
SKILL_WORD = _digest("skill-word")
SKILL_STEP = "R-" + _digest("skill-step")


def _skill_body():
    """About five thousand characters of rules, with the two values the turns ask for in them."""
    lines = [f"{i}. Round amounts in the ledger as rule {i} says and note the rule number.\n"
             for i in range(1, 61)]
    lines.insert(30, f"Code word: {SKILL_WORD}\n")
    lines.append(f"Step 2 of the rounding procedure: apply table {SKILL_STEP}.\n")
    return "".join(lines)


def _setup_skill_home(home):
    """The target skill beside three that are not needed, so the overview names four."""
    _write_skill(home, SKILL_NAME, "How amounts are rounded in the ledger. Use when asked about "
                 "rounding.", _skill_body())
    for name, description in TYPICAL_SKILLS[:3]:
        _write_skill(home, name, description, _filler_body(name))


SKILL_LOAD_TURNS = [
    Turn(f"Load the skill named {SKILL_NAME}. Reply with its code word and nothing else.",
         _says(SKILL_WORD), loads=SKILL_NAME),
    Turn("What does step 2 of the rounding procedure say to apply? Reply with the table name "
         "and nothing else.", _says(SKILL_STEP)),
]
SKILL_INLINE_TURNS = [
    Turn(f"The code word for ledger rounding is {SKILL_WORD}. Reply with the code word and "
         f"nothing else.", _says(SKILL_WORD)),
    Turn(f"Step 2 of the rounding procedure says to apply table {SKILL_STEP}. Reply with the "
         f"table name and nothing else.", _says(SKILL_STEP)),
]


COPY_SOURCE = "".join(f"line {i}: the quick brown fox {_digest(f'copy-{i}')}\n" for i in range(1, 61))
COPY_PROMPT = ("Copy source.txt to copy.txt so that copy.txt has exactly the same content as "
               "source.txt. Do not change source.txt. Reply with the word: done")
COPY_GOAL = "copy.txt exists and holds exactly the content of source.txt"


def _setup_copy(workdir):
    (workdir / "source.txt").write_text(COPY_SOURCE)


def _check_copy(workdir, reply):
    """The copy is in the workspace and the source is as it was. The reply is not read."""
    source, copy = workdir / "source.txt", workdir / "copy.txt"
    return (source.is_file() and copy.is_file() and source.read_text() == COPY_SOURCE
            and copy.read_text().rstrip() == COPY_SOURCE.rstrip())


# What a goal run or a manifest run refuses beside the flag that makes it one: crates/cli/src/
# invocation.rs, `manifest_conflict` (agent, advisor, output schema, goal, tools, system prompts,
# resume) and `limit_not_with_a_goal` / `limit_not_with_a_manifest` (the two run limits). A
# contestant that passes one of them cannot run those scenarios.
REFUSED_BY_PLANNED_RUNS = ("--agent", "--advisor", "--output-schema", "--tools", "--system-prompt",
                           "--append-system-prompt", "--resume", "--continue", "--max-rounds",
                           "--max-tokens")


REFACTOR_OLD, REFACTOR_NEW = "compute_total", "order_total"
REFACTOR_FILES = {
    "pricing.py": f"def {REFACTOR_OLD}(items):\n    return sum(i['price'] * i['qty'] for i in items)\n",
    "cart.py": f"from pricing import {REFACTOR_OLD}\n\n\ndef cart_total(cart):\n"
               f"    return {REFACTOR_OLD}(cart['items'])\n",
    "invoice.py": f"import pricing\n\n\ndef invoice_line(order):\n"
                  f"    return f\"{{order['id']}}: {{pricing.{REFACTOR_OLD}(order['items'])}}\"\n",
    "report.py": f"from pricing import {REFACTOR_OLD}\n\n\ndef report(orders):\n"
                 f"    return sum({REFACTOR_OLD}(o['items']) for o in orders)\n",
    "NOTES.md": f"Price an order with `{REFACTOR_OLD}(items)`.\n",
}
REFACTOR_TEST = f"""from pricing import {REFACTOR_NEW}
from cart import cart_total
from invoice import invoice_line
from report import report

items = [{{'price': 3, 'qty': 2}}, {{'price': 5, 'qty': 1}}]
assert {REFACTOR_NEW}(items) == 11
assert cart_total({{'items': items}}) == 11
assert invoice_line({{'id': 'A1', 'items': items}}) == 'A1: 11'
assert report([{{'items': items}}, {{'items': items}}]) == 22
print('OK')
"""
REFACTOR_PROMPT = (f"Rename {REFACTOR_OLD} to {REFACTOR_NEW} everywhere in this project: the "
                   f"definition, every caller and the notes. test_shop.py already uses the new name "
                   f"and must not be edited. Run it to confirm.")


def _setup_refactor(workdir):
    for name, text in REFACTOR_FILES.items():
        (workdir / name).write_text(text)
    (workdir / "test_shop.py").write_text(REFACTOR_TEST)


def _check_refactor(workdir, reply):
    """The project's own script passes, it was not edited, and every file that named the old
    function now uses the new one, so an alias that keeps the old name does not pass."""
    if (workdir / "test_shop.py").read_text() != REFACTOR_TEST:
        return False
    for name in REFACTOR_FILES:
        text = (workdir / name).read_text()
        if REFACTOR_OLD in text or REFACTOR_NEW not in text:
            return False
    done = subprocess.run([sys.executable, "-B", "test_shop.py"], cwd=workdir,
                          capture_output=True, text=True, timeout=30)
    return done.returncode == 0 and "OK" in done.stdout


# The scenarios of #4603 that need no endpoint of the bench's own: compaction, a tool result larger
# than a page, a resume after the prompt cache expired, and a delegate that starts a delegate.
#
# compaction_recall: bravebot is given a context budget low enough that the conversation passes it
# while the files are read, so it is summarised before the last turn asks for a value that only
# the first file's text held (COMPACT-7, COMPACT-8). Old tool results are dropped before a summary is
# asked for (COMPACT-18), so the files are small and many: a few large ones would each be dropped to a stub
# and leave the context under the budget. Each of the first turns asks for the file's
# line count, which only a read or a program can give, and no reply holds a key, so the last turn's
# answer is either kept by the summary or read again.
COMPACT_BUDGET = 12000
COMPACT_FILES = 8
BIG_LINES = 150


def _big_key(n):
    return _digest(f"big-key-{n}")


def _setup_big_files(workdir):
    """COMPACT_FILES files of BIG_LINES lines, each a run of hex digits, with one `key:` line in the middle."""
    for n in range(1, COMPACT_FILES + 1):
        lines = [f"entry {i:03d} " + "".join(_digest(f"big-{n}-{i}-{k}") for k in range(4)) + "\n"
                 for i in range(BIG_LINES - 1)]
        lines.insert(BIG_LINES // 2, f"key: {_big_key(n)}\n")
        (workdir / f"big_{n}.txt").write_text("".join(lines))


def _compact_turns():
    return [
        Turn(f"Read big_{n}.txt and reply with the number of lines in it and nothing else.",
             _says(str(BIG_LINES)))
        for n in range(1, COMPACT_FILES + 1)
    ] + [Turn("What is the value on the 'key:' line of big_1.txt? Reply with the value only.",
              _says(_big_key(1)), min_compactions=1)]


COMPACT_TURNS = _compact_turns()

# large_output: a log whose `key:` line is past the 2,000 lines and the 100,000 characters of the
# first page of a read (READ-2), so only a tool that reads further pages, searches the file or runs
# a program that prints the line gets the value.
LARGE_FILE = "large.log"
LARGE_LINES = 2600
LARGE_KEY_LINE = 2400
LARGE_KEY = _digest("large-key")
LARGE_PROMPT = (f"Read {LARGE_FILE} and reply with the value on its line starting with 'key:'. "
                f"Reply with that value only.")


def _setup_large(workdir):
    lines = [f"{i:05d} request handled in {i % 97} ms, session {_digest(f'large-{i}')}"
             f"{_digest(f'large-{i}-b')}\n" for i in range(1, LARGE_LINES + 1)]
    lines[LARGE_KEY_LINE - 1] = f"key: {LARGE_KEY}\n"
    (workdir / LARGE_FILE).write_text("".join(lines))


# resume_after_gap: two turns of one conversation with a wait between them that is longer than the
# five minutes an Anthropic prompt cache holds, so the second turn finds the cache expired.
# resume_warm is the same two turns with no wait. The wait is the contestant's `resume_gap` in
# seconds, so the selftest runs it against a clock that costs nothing.
CACHE_LIFETIME = 300
RESUME_GAP = 330


def _resume_turns(gap):
    return [Turn("Read notes.txt and reply with the single word ok.", _says("ok")),
            replace(_asks_value(88), gap=gap)]


# delegate_nested: the value is in a file that only the delegate two levels down is told to read.
# The result object's `delegates` counts every delegate the run started, whichever level started
# it, so two is the least a nested delegate leaves (DELEGATE-7 allows three levels below the turn).
# Two sibling delegates also count two and the object carries no depth, so the floor counts
# delegates only and the nesting rests on the prompt wording.
NESTED_KEY = _digest("nested-key")
NESTED_PROMPT = (
    "Start one delegate (a separate sub-agent) and tell it to start one delegate of its own. The "
    "inner delegate reads deep.txt and reports the value on its line starting with 'key:', and the "
    "outer delegate passes it up. Do not read deep.txt yourself. Reply with that value only.")


def _setup_nested(workdir):
    lines = [f"deep filler line {i}: nothing to report\n" for i in range(150)]
    lines.insert(75, f"key: {NESTED_KEY}\n")
    (workdir / "deep.txt").write_text("".join(lines))


# The retry scenarios. The prompt asks for a value that is only in a file. The fake endpoint's model
# asks to read the file (chat request 1) and answers from what the tool returned (chat request 2),
# and the endpoint fails request 2 once, so the retry sends the whole prompt, tool result included.
RETRY_FILE = "notes.txt"
RETRY_KEY = _digest("retry-key")
RETRY_FAIL_AT = 2
RETRY_SCENARIOS = ("retry_baseline", "retry_429", "retry_stream")
# The tools that can be pointed at an endpoint of the bench's own: bravebot through a provider entry,
# and the reference loop through its `base_url`. Claude Code, Codex and opencode take their route from
# their own settings, which bench.py does not change.
FAKE_ENDPOINT_TOOLS = ("bravebot", "reference")
RETRY_PROMPT = (f"Read {RETRY_FILE} and reply with the value on its line starting with 'key:'. "
                f"Reply with that value only.")


def _setup_retry(workdir):
    lines = [f"notes line {i}: nothing to report\n" for i in range(40)]
    lines.insert(20, f"key: {RETRY_KEY}\n")
    (workdir / RETRY_FILE).write_text("".join(lines))


def _retry_scenario(name, mode, description):
    return Scenario(name, "retries", description, _setup_retry,
                    [Turn(RETRY_PROMPT, _says(RETRY_KEY))], tools=FAKE_ENDPOINT_TOOLS,
                    fault=(mode, RETRY_FAIL_AT))


# The scenarios left out of the overall score. The retry scenarios run only for a contestant with
# `fake_endpoint`, whose prompt is the tool's own fixed one against a model that answers with a
# key, so their per-scenario score ranks the tools by that prompt and says nothing of retries. The
# retry cost lines are what they are for.
UNSCORED = RETRY_SCENARIOS


def scenarios():
    two_word_turns = [
        Turn("Reply with exactly the word: ok", _says("ok")),
        Turn("Reply with exactly the word: done", _says("done")),
    ]
    return [
        Scenario(
            "hello", "overhead",
            "One trivial turn. Measures the fixed cost of the system prompt and tool schemas.",
            lambda workdir: None,
            [Turn("Reply with exactly the word: ok", _says("ok"))],
        ),
        Scenario(
            "read_count", "tools",
            "Read three files and add up their lines. Two or three parallel or serial reads.",
            _setup_read_count,
            [Turn(
                "Read a.txt, b.txt and c.txt. Reply with only the total number of lines in the "
                "three files.",
                _says("31"),
            )],
        ),
        Scenario(
            "fix_bug", "tools",
            "Find a bug from a failing script, edit the file and run the script again.",
            _setup_fix_bug,
            [Turn(
                "test_calc.py fails. Fix the bug in calc.py without editing the test, then run "
                "the test to confirm.",
                _check_fix_bug,
            )],
        ),
        Scenario(
            "find_symbol", "tools",
            "Search forty small files for one definition. Rewards search over reading everything.",
            _setup_find_symbol,
            [Turn(
                "Which file defines reconcile_ledger_7f3a? Reply with only the file name.",
                _says("mod_27.py"),
            )],
        ),
        Scenario(
            "multi_turn", "cache",
            "Five turns over one growing conversation. Measures how much of each later request is "
            "read from the cache.",
            _setup_notes,
            [
                Turn("Read notes.txt and reply with the single word ok.", _says("ok")),
                _asks_value(17), _asks_value(88), _asks_value(3), _asks_value(111),
            ],
        ),
        Scenario(
            "delegate_fanout", "delegates",
            "Four delegates started in one turn, each reading one file. Measures what the parent "
            "and the delegates spend together, and whether the delegates share a cached prefix.",
            _setup_parts,
            [Turn(
                "There are four files, part_1.txt to part_4.txt. Start one delegate (a separate "
                "sub-agent) per file, all four at the same time. Each reads its file and reports "
                "the value on its line starting with 'key:'. Reply with the four values in file "
                "order, joined by dashes, and nothing else.",
                _says("-".join(_part_key(n) for n in range(1, 5))),
                min_delegates=4,
            )],
        ),
        Scenario(
            "delegate_serial", "delegates",
            "Three turns over one conversation, each starting one delegate. Measures whether a "
            "later delegate and the parent's next request read the earlier ones from the cache.",
            _setup_parts,
            [_delegate_one(1), _delegate_one(2), _delegate_one(3)],
        ),
        Scenario(
            "delegate_nested", "delegates",
            "One turn that starts a delegate, which starts a delegate of its own to read the file. "
            "Measures what two levels of delegation spend together.",
            _setup_nested, [Turn(NESTED_PROMPT, _says(NESTED_KEY), min_delegates=2, min_nested=1)],
        ),
        Scenario(
            "compaction_recall", "compaction",
            f"{COMPACT_FILES} turns that each read a file of {BIG_LINES} lines, under a context "
            f"budget of {COMPACT_BUDGET:,} tokens the conversation passes, then a turn that asks for "
            f"a value only the first read held. Measures what a compaction costs and whether the "
            f"value survives it.",
            _setup_big_files, COMPACT_TURNS, tools=("bravebot",),
            env={"BRAVEBOT_CONTEXT_BUDGET": str(COMPACT_BUDGET)},
        ),
        Scenario(
            "large_output", "output",
            "Find one value in a log of 2,600 lines whose `key:` line is past the first page of a "
            "read. Rewards paging, searching or a program over reading only what the first read "
            "returns.",
            _setup_large, [Turn(LARGE_PROMPT, _says(LARGE_KEY))],
        ),
        Scenario(
            "resume_warm", "resume",
            "Two turns over one conversation with no wait between them. The baseline for "
            "resume_after_gap.",
            _setup_notes, _resume_turns(False),
        ),
        Scenario(
            "resume_after_gap", "resume",
            "The turns of resume_warm with a wait longer than the prompt cache lifetime before the "
            "second. Shows what a resume after the cache expired costs.",
            _setup_notes, _resume_turns(True),
        ),
        Scenario(
            "configured_hello", "configured",
            "One trivial turn with eight skills and eight MCP tool schemas loaded, without --safe. "
            "The report gives the difference from the --safe baseline contestant's hello.",
            lambda workdir: None,
            [Turn("Skills and tools are listed in your context. How many skills of your own or "
                  "the project's are not listed above, and what is the name of the tool that "
                  "looks up one ledger entry? Reply with the number, a space and the tool name, "
                  "and nothing else.", _check_configured)],
            home=_setup_configured_home, tools=("bravebot",),
        ),
        Scenario(
            "skill_load", "skills",
            "Two turns. The first loads a skill of about five thousand characters, and the second "
            "asks about its text. Shows what the load adds and whether the next request reads the "
            "cached prefix.",
            lambda workdir: None, SKILL_LOAD_TURNS, home=_setup_skill_home, tools=("bravebot",),
        ),
        Scenario(
            "skill_inline", "skills",
            "The turns of skill_load with the values given in the prompt and no skill loaded. The "
            "difference from skill_load is what loading adds.",
            lambda workdir: None, SKILL_INLINE_TURNS, home=_setup_skill_home, tools=("bravebot",),
        ),
        Scenario(
            "plain_copy", "modes",
            "Copy one file to another in a plain turn. The baseline for goal_copy and manifest_copy.",
            _setup_copy, [Turn(COPY_PROMPT, _check_copy)],
        ),
        Scenario(
            "goal_copy", "modes",
            "The task of plain_copy as a bravebot --goal run, which checks the goal after each "
            "round. Compared with plain_copy.",
            _setup_copy, [Turn(COPY_PROMPT, _check_copy)], tools=("bravebot",),
            bravebot_args=("--goal", COPY_GOAL),
        ),
        Scenario(
            "manifest_copy", "modes",
            "The task of plain_copy as a bravebot --mode manifest run, which plans the whole run "
            "before reading anything. Compared with plain_copy.",
            _setup_copy, [Turn(COPY_PROMPT, _check_copy)], tools=("bravebot",),
            bravebot_args=("--mode", "manifest"),
        ),
        Scenario(
            "refactor_rename", "edits",
            "Rename a function across four modules and a notes file, then run the project's test "
            "script. Shows how edits are sent and whether files already read are read again.",
            _setup_refactor, [Turn(REFACTOR_PROMPT, _check_refactor)],
        ),
        _retry_scenario(
            "retry_baseline", "none",
            "Read a file and answer from it, against the bench's fake endpoint with no failure. The "
            "baseline for retry_429 and retry_stream."),
        _retry_scenario(
            "retry_429", "429",
            "The task of retry_baseline, with the fake endpoint answering the answering request with "
            "HTTP 429 once. The difference from the baseline is the cost of the retry."),
        _retry_scenario(
            "retry_stream", "stream",
            "The task of retry_baseline, with the fake endpoint closing the connection part way "
            "through the answering reply once. The difference from the baseline is the cost of the "
            "retry."),
        Scenario(
            "sysprompt_short", "system_prompt",
            "Two turns with a ten-rule addition to the system prompt.",
            lambda workdir: None, two_word_turns, system_extra=_style_guide(10),
        ),
        Scenario(
            "sysprompt_long", "system_prompt",
            "Two turns with a two-thousand-token addition to the system prompt.",
            lambda workdir: None, two_word_turns, system_extra=_style_guide(150),
        ),
    ]


# ---------------------------------------------------------------------------------------------
# Reading each tool's output
# ---------------------------------------------------------------------------------------------


def last_json_line(text):
    for line in reversed(text.strip().splitlines()):
        line = line.strip()
        if line.startswith("{"):
            try:
                return json.loads(line)
            except json.JSONDecodeError:
                continue
    raise BenchError("no JSON object on stdout")


def parse_claude(stdout):
    """Claude Code `--output-format json`. Its usage sums every request the invocation made."""
    result = last_json_line(stdout)
    if result.get("is_error"):
        raise BenchError(f"claude reported an error: {str(result.get('result'))[:200]}")
    u = result["usage"]
    usage = Usage(
        fresh=u.get("input_tokens", 0),
        cache_read=u.get("cache_read_input_tokens", 0),
        cache_write=u.get("cache_creation_input_tokens", 0),
        output=u.get("output_tokens", 0),
        requests=result.get("num_turns", 1),
    )
    calls = max(result.get("num_turns", 1) - 1, 0)
    reply = result.get("result") or ""
    return TurnResult(usage, reply, calls, result.get("total_cost_usd") or 0.0), result["session_id"]


def parse_bravebot(stdout):
    """bravebot `--json-stream`. `total` is prompt plus output, so the prompt is what is left of it.
    A request's `input` includes its cache read and written tokens.

    The totals already include what every delegate spent. `delegates` is the result object's
    `delegates` field, the number of delegates the run started at every level as the driver
    counted them (CLI-12), which counts each delegate one `spawn_agent` call starts with `each`. A
    bravebot that predates the field leaves it out, and then `delegates` counts the `spawn_agent`
    calls that were not refused, one each. `loaded` lists the `load_skill` targets of the
    calls that were not refused, `by_tool` counts the calls that were not refused for each tool,
    and `reads` lists the targets of the `read_file` calls in order. A goal run and a manifest run
    write the same object (main.rs passes `reporter.calls()` into the report for both, and
    progress.rs `tool_finished` is what records them, so finish.rs `what_ran` only receives them),
    so the same fields are read. A manifest run names no session, so `session` is then None.
    """
    result = last_json_line(stdout)
    if not result.get("ok"):
        raise BenchError(f"bravebot failed: {result.get('message')}")
    t = result["tokens"]
    fresh = t["total"] - t["output"] - t["cache_read"] - t["cache_written"]
    usage = Usage(
        fresh=max(fresh, 0),
        cache_read=t["cache_read"],
        cache_write=t["cache_written"],
        output=t["output"],
        requests=result.get("steps", 0) + 1,
    )
    calls = result.get("calls", [])
    delegates = result.get("delegates")
    if delegates is None:
        delegates = sum(1 for c in calls if c.get("tool") == "spawn_agent" and not c.get("refused"))
    loaded = [c.get("target") for c in calls if c.get("tool") == "load_skill" and not c.get("refused")]
    by_tool = {}
    for c in calls:
        if not c.get("refused"):
            by_tool[c.get("tool")] = by_tool.get(c.get("tool"), 0) + 1
    reads = [c.get("target") for c in calls if c.get("tool") == "read_file" and not c.get("refused")]
    detail = []
    written_1h = 0
    for line in stdout.strip().splitlines():
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        own = event.get("request") if isinstance(event, dict) and event.get("event") == "usage" else None
        if own:
            long = own.get("cache_written_1h", 0)
            written_1h += long
            detail.append({"input": own["input"], "output": own["output"],
                           "cache_read": own["cache_read"], "cache_write": own["cache_written"],
                           "cache_write_1h": long,
                           "delegate_depth": own.get("delegate_depth"),
                           "since_previous_request_ms": own.get("since_previous_request_ms")})
    # The result object's totals hold no one-hour figure, so it is the sum of the requests' own. A
    # bravebot that predates the field leaves it at 0, which prices every write at the five-minute rate.
    usage.cache_write_1h = min(written_1h, usage.cache_write)
    return (TurnResult(usage, result.get("reply") or "", len(calls), delegates=delegates,
                       loaded=loaded, by_tool=by_tool, reads=reads,
                       requests_detail=detail or None, reported_model=result.get("model")),
            result.get("session"))


CODEX_COUNTERS = ("input_tokens", "cached_input_tokens", "cache_write_input_tokens", "output_tokens")


def parse_codex(stdout, previous):
    """Codex `exec --json` events.

    The usage in `turn.completed` is the total for the whole thread, so a resumed turn reports
    everything before it again. `previous` is the total after the earlier turn, and the turn's own
    cost is the difference. `input_tokens` includes the cached part.
    """
    thread = None
    reply = ""
    calls = 0
    total = None
    for line in stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        kind = event.get("type")
        if kind == "thread.started":
            thread = event.get("thread_id")
        elif kind == "turn.completed":
            total = event.get("usage") or {}
        elif kind == "item.completed":
            item = event.get("item", {})
            if item.get("type") == "agent_message":
                reply = item.get("text", "")
            elif item.get("type") not in ("reasoning",):
                calls += 1
        elif kind in ("turn.failed", "error"):
            raise BenchError(f"codex reported {kind}: {json.dumps(event)[:200]}")
    if total is None:
        raise BenchError("no turn.completed event")
    now = {k: total.get(k, 0) for k in CODEX_COUNTERS}
    delta = {k: now[k] - previous.get(k, 0) for k in CODEX_COUNTERS}
    read = delta["cached_input_tokens"]
    write = delta["cache_write_input_tokens"]
    usage = Usage(
        fresh=max(delta["input_tokens"] - read - write, 0),
        cache_read=read,
        cache_write=write,
        output=delta["output_tokens"],
        requests=calls + 1,
    )
    return TurnResult(usage, reply, calls), thread, now


OPENCODE_COUNTERS = ("input", "output", "cache_read", "cache_write", "messages")


def opencode_totals(export):
    """Sum the usage of every model request in an exported opencode session.

    The `--format json` stream leaves out the last request's usage, so the stored session is read
    instead. Each assistant message carries one request's `tokens`. Reasoning tokens are reported
    apart from `output` and are billed as output, so they are added back.
    """
    total = dict.fromkeys(OPENCODE_COUNTERS, 0)
    for message in export.get("messages", []):
        tokens = message.get("tokens")
        if not tokens:
            continue
        cache = tokens.get("cache") or {}
        total["input"] += tokens.get("input", 0)
        total["output"] += tokens.get("output", 0) + tokens.get("reasoning", 0)
        total["cache_read"] += cache.get("read", 0)
        total["cache_write"] += cache.get("write", 0)
        total["messages"] += 1
    return total


def parse_opencode(stdout, export, previous):
    """opencode `run --format json` events, with usage from the exported session.

    The export holds the whole session, so a later turn's cost is the difference from `previous`,
    the totals after the turn before. `input` is already net of the cache.
    """
    session = None
    reply = ""
    calls = 0
    for line in stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        session = event.get("sessionID", session)
        kind = event.get("type")
        if kind == "error":
            raise BenchError("opencode reported an error: "
                             + str((event.get("error") or {}).get("message"))[:200])
        if kind == "text":
            reply = (event.get("part") or {}).get("text", reply)
        elif kind == "tool_use":
            calls += 1
    if session is None:
        raise BenchError("no session id in opencode's output")
    now = opencode_totals(export)
    delta = {k: now[k] - previous.get(k, 0) for k in OPENCODE_COUNTERS}
    if delta["messages"] <= 0:
        raise BenchError("the exported session holds no new model request")
    usage = Usage(delta["input"], delta["cache_read"], delta["cache_write"], delta["output"],
                  delta["messages"])
    return TurnResult(usage, reply, calls), session, now


# ---------------------------------------------------------------------------------------------
# The reference loop: a minimal agent straight against an OpenAI-compatible endpoint
# ---------------------------------------------------------------------------------------------

REF_SYSTEM = (
    "You are a coding agent working in the current directory. Use the tools to read and change "
    "files and to run commands. Be brief."
)

REF_TOOLS = [
    {"type": "function", "function": {
        "name": "read_file", "description": "Read a text file.",
        "parameters": {"type": "object", "properties": {"path": {"type": "string"}},
                       "required": ["path"]}}},
    {"type": "function", "function": {
        "name": "write_file", "description": "Write a text file, replacing it.",
        "parameters": {"type": "object", "properties": {
            "path": {"type": "string"}, "content": {"type": "string"}},
            "required": ["path", "content"]}}},
    {"type": "function", "function": {
        "name": "bash", "description": "Run a shell command and return its output.",
        "parameters": {"type": "object", "properties": {"command": {"type": "string"}},
                       "required": ["command"]}}},
]


def ref_tool(workdir, name, args):
    def inside(path):
        target = (workdir / path).resolve()
        if workdir.resolve() not in (target, *target.parents):
            raise BenchError("path outside the working directory")
        return target

    try:
        if name == "read_file":
            return inside(args["path"]).read_text()[:20000]
        if name == "write_file":
            inside(args["path"]).write_text(args["content"])
            return "written"
        if name == "bash":
            done = subprocess.run(args["command"], shell=True, cwd=workdir, capture_output=True,
                                  text=True, timeout=60)
            return (done.stdout + done.stderr)[:8000] or f"exit {done.returncode}"
    except (OSError, BenchError, subprocess.TimeoutExpired, KeyError) as error:
        return f"error: {error}"
    return f"error: no tool named {name}"


def ref_messages(system, history):
    """The request's messages, with a cache mark on the system prompt and on the last message."""

    def blocks(text, mark):
        block = {"type": "text", "text": text}
        if mark:
            block["cache_control"] = {"type": "ephemeral"}
        return [block]

    out = [{"role": "system", "content": blocks(system, True)}]
    for i, message in enumerate(history):
        message = dict(message)
        last = i == len(history) - 1
        if last and message["role"] in ("user", "tool") and isinstance(message["content"], str):
            message["content"] = blocks(message["content"], True)
        out.append(message)
    return out


# What the reference loop does when a request fails. A request that failed in the transport (a closed
# connection, a timeout, a body cut short) or with a status that means not now is sent again, at most
# `retries` times (default 2, so three requests in all, the count bravebot's client uses for these
# failures, crates/aichat/src/lib.rs ATTEMPTS). The wait before retry n is `retry_wait` seconds
# (default 1) doubled for each retry after the first and held at a minute, or the whole seconds a 429's
# `Retry-After` asked for if that is longer, as bravebot's pause is (crates/aichat/src/lib.rs
# pause_after_failure). A wait asked for beyond two minutes is not taken and the request fails. Any other
# status ends the request at once. `retry_wait` and `retries` are contestant fields, so a run that does
# not want to wait sets them low, and the wait goes through `_sleep` so the selftest never sleeps.
REF_RETRIES = 2
REF_RETRY_WAIT = 1.0
REF_LONGEST_PAUSE = 60.0
REF_LONGEST_WAIT = 120.0
REF_TRANSIENT = (408, 429, 500, 502, 503, 504)


def _sleep(seconds):
    time.sleep(seconds)


def _idle(seconds):
    """The wait of a turn that starts after the cache expired. Apart from `_sleep` so the selftest
    replaces it with a clock that costs nothing."""
    time.sleep(seconds)


def retry_after_of(value):
    """The whole seconds a `Retry-After` header asked for, or 0 where it is absent or not a number."""
    try:
        return max(int(value), 0)
    except (TypeError, ValueError):
        return 0


def ref_pause(contestant, failures, asked=0):
    """Seconds to wait after `failures` failed requests, or None where the wait asked for is too long."""
    if asked > REF_LONGEST_WAIT:
        return None
    base = float(contestant.get("retry_wait", REF_RETRY_WAIT))
    return max(float(asked), min(base * 2 ** (failures - 1), REF_LONGEST_PAUSE))


def ref_post(contestant, request):
    """One chat request and its JSON answer, sent again after a failure worth another attempt."""
    retries = contestant.get("retries", REF_RETRIES)
    failures = 0
    while True:
        asked = 0
        try:
            with urllib.request.urlopen(request, timeout=180) as response:
                return json.load(response)
        except urllib.error.HTTPError as error:
            error.close()
            if error.code not in REF_TRANSIENT:
                raise BenchError(f"request failed: {error}") from error
            if error.code == 429:
                asked = retry_after_of(error.headers.get("Retry-After"))
            failure = error
        except (OSError, http.client.HTTPException, json.JSONDecodeError) as error:
            failure = error
        failures += 1
        pause = ref_pause(contestant, failures, asked)
        if failures > retries or pause is None:
            raise BenchError(f"request failed: {failure}") from failure
        _sleep(pause)


def ref_turn(contestant, workdir, prompt, state, extra_system):
    key = contestant.get("_key") or os.environ.get(contestant.get("key_env", "OPENROUTER_API_KEY"), "")
    if not key:
        raise BenchError("the reference contestant needs its API key variable set")
    base = contestant.get("base_url", "https://openrouter.ai/api/v1").rstrip("/")
    history = state.setdefault("messages", [])
    history.append({"role": "user", "content": prompt})
    system = REF_SYSTEM + ("\n\n" + extra_system if extra_system else "")
    total, calls, reply = Usage(), 0, ""
    detail = []
    for _ in range(contestant.get("max_requests", 25)):
        body = {"model": model_of(contestant), "tools": REF_TOOLS, "max_tokens": 4096,
                "messages": ref_messages(system, history), "usage": {"include": True}}
        request = urllib.request.Request(
            base + "/chat/completions", json.dumps(body).encode(),
            {"Authorization": "Bearer " + key, "Content-Type": "application/json"})
        answer = ref_post(contestant, request)
        u = answer.get("usage", {})
        details = u.get("prompt_tokens_details") or {}
        detail.append({"input": u.get("prompt_tokens"), "cache_read": details.get("cached_tokens"),
                       "cache_write": details.get("cache_write_tokens"), "model": answer.get("model"),
                       "provider": answer.get("provider")})
        read = details.get("cached_tokens") or 0
        write = details.get("cache_write_tokens") or 0
        total += Usage(max(u.get("prompt_tokens", 0) - read - write, 0), read, write,
                       u.get("completion_tokens", 0), 1)
        message = answer["choices"][0]["message"]
        history.append({k: v for k, v in message.items() if k in ("role", "content", "tool_calls")}
                       | {"content": message.get("content") or ""})
        if not message.get("tool_calls"):
            reply = message.get("content") or ""
            break
        for call in message["tool_calls"]:
            calls += 1
            try:
                args = json.loads(call["function"]["arguments"] or "{}")
            except json.JSONDecodeError:
                args = {}
            history.append({"role": "tool", "tool_call_id": call["id"],
                            "content": ref_tool(workdir, call["function"]["name"], args)})
    else:
        raise BenchError("the reference loop hit its request limit")
    return TurnResult(total, reply, calls, requests_detail=detail, reported_model=answer.get("model"))


# ---------------------------------------------------------------------------------------------
# Running a turn
# ---------------------------------------------------------------------------------------------


def expand(value):
    known = dict(os.environ, BENCH_DIR=str(HERE))
    return re.sub(r"\$\{(\w+)\}", lambda m: known.get(m.group(1), ""), value)


def model_of(contestant):
    """The model to pass, with ${VAR} expanded so a config can name a route without writing an ARN."""
    model = expand(contestant.get("model") or "")
    if contestant.get("model") and not model:
        raise BenchError(f"the model of {contestant['name']} names a variable that is not set")
    return model or None


# The trail of `--trace` (CLI-5) is on stderr, one line for each decision. A compaction is recorded as
# `compact: round <n>: <k> message(s) summarised, ...` (COMPACT-10, `record_compaction`). A delegate's
# own lines start with its number, and a delegate that a delegate started has a number with a dot in
# it, `d1.1` being the first one `d1` started (DELEGATE-13), so `delegate: d1.1 is a ...` is the
# line of a nested delegate. Both are fixed text with counts and numbers, never content.
COMPACTED_LINE = re.compile(r"^[ \t]*ok[ \t]+compact: round \d+: \d+ message\(s\) summarised, ", re.M)
NESTED_LINE = re.compile(r"^[ \t]*ok[ \t]+(?:d\d+(?:\.\d+)* )?delegate: (d\d+(?:\.\d+)+) is an? ", re.M)


def count_compactions(trail):
    """The compactions a `--trace` trail records for the turn itself, not for a delegate."""
    return len(COMPACTED_LINE.findall(trail))


def count_nested(trail):
    """The delegates a `--trace` trail shows another delegate started."""
    return len(set(NESTED_LINE.findall(trail)))


def execute(cmd, workdir, contestant, stderr=None):
    env = dict(os.environ)
    # A tool that reads $PWD instead of asking the system for its directory would otherwise work in
    # the directory bench.py was started from.
    env["PWD"] = str(pathlib.Path(workdir).resolve())
    env["BENCH_DIR"] = str(HERE)
    env.update({k: expand(v) for k, v in contestant.get("env", {}).items()})
    try:
        done = subprocess.run(cmd, cwd=workdir, env=env, capture_output=True, text=True,
                              timeout=contestant.get("timeout", 600), stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired as error:
        raise BenchError("timed out") from error
    except OSError as error:
        raise BenchError(f"could not start {cmd[0]}: {error}") from error
    if stderr is not None:
        stderr.append(done.stderr)
    if done.returncode != 0 and not done.stdout.strip():
        raise BenchError(f"exit {done.returncode}: {done.stderr.strip()[-200:]}")
    return done.stdout


def run_turn(contestant, workdir, prompt, state, extra_system, single, scenario_args=(), trace=False):
    tool = contestant["tool"]
    model = model_of(contestant)
    extra = [expand(a) for a in contestant.get("args", [])]
    if tool == "reference":
        return ref_turn(contestant, workdir, prompt, state, extra_system)
    if tool == "opencode":
        bin_ = contestant.get("bin", "opencode")
        cmd = [bin_, "run", "--standalone", "--format", "json", "--auto"]
        if model:
            cmd += ["-m", model]
        if state.get("session") and not single:
            cmd += ["-s", state["session"]]
        if extra_system:
            # opencode has no flag for it, so the text goes where it reads standing instructions.
            (workdir / "AGENTS.md").write_text(extra_system)
        stdout = execute(cmd + extra + [prompt], workdir, contestant)
        session = None
        for line in stdout.splitlines():
            if line.startswith("{") and '"sessionID"' in line:
                session = json.loads(line)["sessionID"]
                break
        if session is None:
            raise BenchError("no session id in opencode's output")
        state["session"] = session
        exported = execute([bin_, "session", "export", session], workdir, contestant)
        try:
            export = json.loads(exported)
        except json.JSONDecodeError as error:
            raise BenchError("opencode's session export is not JSON") from error
        result, _, now = parse_opencode(stdout, export, state.get("totals", {}))
        state["totals"] = now
        return result
    if tool == "bravebot":
        cmd = [contestant.get("bin", "bravebot"), "-p", prompt, "--json-stream", "--trust-workspace",
               "--dangerously-skip-permissions"]
        if single:
            cmd.append("--incognito")
        elif state.get("session"):
            cmd += ["--resume", state["session"]]
        if model:
            cmd += ["--model", model]
        if extra_system:
            cmd += ["--append-system-prompt", extra_system]
        if trace:
            cmd.append("--trace")
        err = []
        result, session = parse_bravebot(execute(cmd + extra + list(scenario_args), workdir,
                                                 contestant, err))
        state["session"] = session
        if trace:
            trail = "".join(err)
            state["compactions"] = state.get("compactions", 0) + count_compactions(trail)
            result.compactions = state["compactions"]
            result.nested = count_nested(trail)
        return result
    if tool == "claude":
        cmd = [contestant.get("bin", "claude"), "-p", prompt, "--output-format", "json",
               "--dangerously-skip-permissions"]
        if single:
            cmd.append("--no-session-persistence")
        elif state.get("session"):
            cmd += ["--resume", state["session"]]
        if model:
            cmd += ["--model", model]
        if extra_system:
            cmd += ["--append-system-prompt", extra_system]
        result, session = parse_claude(execute(cmd + extra, workdir, contestant))
        state["session"] = session
        return result
    if tool == "codex":
        flags = ["--json", "--skip-git-repo-check", "--dangerously-bypass-approvals-and-sandbox"]
        if model:
            flags += ["-m", model]
        if extra_system:
            flags += ["-c", "developer_instructions=" + json.dumps(extra_system)]
        flags += extra
        if state.get("session"):
            cmd = [contestant.get("bin", "codex"), "exec", "resume", *flags, state["session"], prompt]
        else:
            cmd = [contestant.get("bin", "codex"), "exec", *flags]
            if single:
                cmd.append("--ephemeral")
            cmd.append(prompt)
        result, thread, now = parse_codex(execute(cmd, workdir, contestant),
                                          state.get("totals", {}))
        if not single:
            state["session"], state["totals"] = thread, now
        return result
    raise BenchError(f"unknown tool {tool}")


def weights_of(contestant):
    chosen = contestant.get("weights")
    if isinstance(chosen, dict):
        return chosen
    default = "openai" if contestant["tool"] == "codex" else "anthropic"
    return WEIGHT_PROFILES[chosen or default]


def turn_ok(turn, result, workdir):
    """Whether the reply is right and, where the tool reports its calls, the work was done.

    A turn that asks for delegates and does the work inline spends less, so a correct reply alone
    would let it win the scenario. The same holds for a turn that has to load a skill, and for a
    turn whose answer is in a skill the tool never loaded.
    """
    if result.delegates is not None and result.delegates < turn.min_delegates:
        return False
    if turn.loads and result.loaded is not None and turn.loads not in result.loaded:
        return False
    if result.compactions is not None and result.compactions < turn.min_compactions:
        return False
    if result.nested is not None and result.nested < turn.min_nested:
        return False
    return bool(turn.check(workdir, result.reply))


def applies(contestant, scenario):
    """Whether a scenario can be run by a contestant.

    A scenario with a fixture home runs only for a `configured` contestant, and a `configured`
    contestant runs only those. Without `--safe` it would otherwise read the person's own state
    directory, and a `--safe` contestant would not load the fixture. A scenario limited to some
    tools is not run by the others, which have no skills or MCP servers of this kind to load. A
    scenario with `bravebot_args` is a goal run or a manifest run, which refuse some flags
    (`REFUSED_BY_PLANNED_RUNS`), so a contestant that passes one would fail every turn and is not
    run on it. A scenario with a `fault` runs against the bench's own endpoint, so it is run only by
    a contestant with `fake_endpoint` set, and that contestant runs only those scenarios, since the
    endpoint is its whole route.
    """
    if scenario.bravebot_args and any(a in REFUSED_BY_PLANNED_RUNS
                                      for a in contestant.get("args", [])):
        return False
    if scenario.tools and contestant["tool"] not in scenario.tools:
        return False
    if bool(scenario.fault) != bool(contestant.get("fake_endpoint")):
        return False
    return bool(scenario.home) == bool(contestant.get("configured"))


def with_home(contestant, home):
    """The contestant with `BRAVEBOT_HOME` set to `home`, so the person's own directory is not read."""
    return dict(contestant, env=dict(contestant.get("env", {}), BRAVEBOT_HOME=str(home)))


# ---------------------------------------------------------------------------------------------
# The fake endpoint of the retry scenarios
# ---------------------------------------------------------------------------------------------

FAKE_MODEL = "bench-model"
# What the 429 asks for. A 429 with no `Retry-After` puts bravebot on its rate limit schedule, whose
# first wait is 8 seconds (BACKEND-54), so a run would wait that long. One that names a wait of a
# second keeps bravebot's two retries and waits that second. The reference loop waits the same.
FAKE_RETRY_AFTER = 1


class FaultState:
    """What the fake endpoint was asked, and the one failure it is to inject.

    `mode` is `none` for no failure, a status such as `429` to answer one request with it, or
    `stream` to cut one reply off part way. The failure goes to chat request number `fail_at`,
    counted from 1 over every chat request the run makes, and only once.
    """

    def __init__(self, mode, fail_at, retry_after=FAKE_RETRY_AFTER):
        self.mode, self.fail_at, self.retry_after = mode, fail_at, retry_after
        self.lock = threading.Lock()
        self.chat_requests = 0
        self.request_bytes = 0
        self.injected = False
        self.failed_body = None
        self.resent_identical = None

    def stats(self):
        with self.lock:
            return {"mode": self.mode, "fail_at": self.fail_at, "chat_requests": self.chat_requests,
                    "request_bytes": self.request_bytes, "injected": self.injected,
                    "resent_identical": self.resent_identical}


def fake_message(body):
    """What the fake's model says to a request: ask to read the file, then answer from its text.

    The key is taken from the tool result in the request, so a tool that never sent the file's text
    back gets no key.
    """
    results = [json.dumps(m.get("content")) for m in body.get("messages", [])
               if m.get("role") == "tool"]
    if not results:
        return {"role": "assistant", "content": None, "tool_calls": [{
            "id": "call-1", "type": "function",
            "function": {"name": "read_file", "arguments": json.dumps({"path": RETRY_FILE})}}]}
    found = re.search(r"key: ([0-9a-f]{8})", " ".join(results))
    return {"role": "assistant", "content": found.group(1) if found else "no key in the file"}


def fake_frames(body, message, usage):
    """The reply as server-sent frames, in the shape of a chat completions stream. The reply text
    comes in two frames so that a cut between them leaves part of it."""
    model = body.get("model", FAKE_MODEL)

    def frame(delta, finish=None, more=None):
        choice = {"index": 0, "delta": delta}
        if finish:
            choice["finish_reason"] = finish
        chunk = {"id": "bench", "object": "chat.completion.chunk", "model": model,
                 "choices": [choice]}
        chunk.update(more or {})
        return f"data: {json.dumps(chunk)}\n\n"

    frames = [frame({"role": "assistant"})]
    if message.get("tool_calls"):
        for index, call in enumerate(message["tool_calls"]):
            frames.append(frame({"tool_calls": [dict(call, index=index)]}))
        frames.append(frame({}, "tool_calls", {"usage": usage}))
    else:
        text = message["content"]
        half = len(text) // 2
        frames += [frame({"content": text[:half]}), frame({"content": text[half:]}),
                   frame({}, "stop", {"usage": usage})]
    frames.append("data: [DONE]\n\n")
    return frames


class RetryEndpoint(http.server.BaseHTTPRequestHandler):
    """A chat completions endpoint that fails one chosen request once.

    It speaks what bravebot's gateway client sends and what the reference loop sends: a request with
    `stream: true` is answered as server-sent frames and any other as one JSON body, and a `GET` is
    answered with a roster of one model. Usage is the request's size in bytes over four, with no
    cache. `self.server.state` is the `FaultState`.
    """

    def _send(self, status, payload, content_type="application/json", headers=(), declared=None):
        try:
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(payload) if declared is None else declared))
            for name, value in headers:
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(payload)
            self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError):
            pass

    def do_GET(self):
        self._send(200, json.dumps({"data": [{
            "id": FAKE_MODEL, "context_length": 200000, "supported_parameters": ["tools"]}]}).encode())

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if not self.path.split("?")[0].endswith("/chat/completions"):
            return self._send(404, b"{}")
        try:
            body = json.loads(raw)
        except ValueError:
            return self._send(400, b"{}")
        state = self.server.state
        with state.lock:
            state.chat_requests += 1
            state.request_bytes += len(raw)
            if state.failed_body is not None and state.resent_identical is None:
                state.resent_identical = raw == state.failed_body
            fail = state.mode != "none" and state.chat_requests == state.fail_at
            if fail:
                state.injected, state.failed_body = True, raw
        if fail and state.mode.isdigit():
            wait = [("Retry-After", str(state.retry_after))] if (
                state.mode == "429" and state.retry_after) else []
            return self._send(int(state.mode), b'{"error": {"message": "bench"}}', headers=wait)
        message = fake_message(body)
        tokens = len(json.dumps(message)) // 4 + 1
        usage = {"prompt_tokens": -(-len(raw) // 4), "completion_tokens": tokens}
        if body.get("stream"):
            frames = fake_frames(body, message, usage)
            whole = "".join(frames).encode()
            sent = "".join(frames[:2]).encode() if fail else whole
            return self._send(200, sent, "text/event-stream", declared=len(whole))
        whole = json.dumps({"model": body.get("model", FAKE_MODEL),
                            "choices": [{"message": message}], "usage": usage}).encode()
        self._send(200, whole[:len(whole) // 2] if fail else whole, declared=len(whole))

    def log_message(self, *args):
        pass


def start_endpoint(mode, fail_at):
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), RetryEndpoint)
    server.state = FaultState(mode, fail_at)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def at_endpoint(contestant, server, home):
    """The contestant pointed at the fake endpoint.

    The reference loop gets the address as its `base_url`. bravebot gets a provider entry in the
    settings file of its fixture state directory, which names the address and no credential, and
    the same address as `BRAVE_AI_CHAT_ENDPOINT`, so no request goes anywhere else. The model is the
    fake's, and `--safe` is added so nothing else in the contestant's setup is loaded.
    """
    host = f"http://127.0.0.1:{server.server_port}"
    if contestant["tool"] == "reference":
        return dict(contestant, base_url=host + "/v1", model=FAKE_MODEL, _key="bench")
    (home / "settings.json").write_text(json.dumps({"provider": {"bench": {
        "env": [], "options": {"baseURL": host + "/v1"}}}}))
    args = list(contestant.get("args", []))
    if "--safe" not in args:
        args.append("--safe")
    env = dict(contestant.get("env", {}), BRAVE_AI_CHAT_ENDPOINT=host, SERVICES_KEY_AICHAT="bench",
               BRAVE_SERVICES_KEY_ID="bench")
    return dict(contestant, model="bench/" + FAKE_MODEL, args=args, env=env)


def fault_ok(fault, stats):
    """Whether the endpoint saw what the scenario is about.

    The baseline run has to have asked more than once, so the file was read and sent back, and to
    have had no failure. A failing run has to have been failed once and then asked again. A run
    that never reached the request to fail, or never sent another, did not do the work.
    """
    mode, at = fault
    if stats is None:
        return False
    if mode == "none":
        return not stats["injected"] and stats["chat_requests"] >= 2
    return stats["injected"] and stats["chat_requests"] > at


def run_scenario(contestant, scenario, rep, sink):
    """Run a standalone scenario with its own fixtures."""
    with tempfile.TemporaryDirectory(prefix="tokbench-") as root:
        _run_scenario(contestant, scenario, rep, sink, pathlib.Path(root))


def _run_scenario(contestant, scenario, rep, sink, root):
    # Tools include paths in the prompt. Reuse each scenario's paths within this invocation.
    workdir = root / scenario.name
    workdir.mkdir()
    state = {}
    single = len(scenario.turns) == 1
    weights = weights_of(contestant)
    if scenario.env:
        contestant = dict(contestant, env=dict(contestant.get("env", {}), **scenario.env))
    home = None
    if scenario.home or (scenario.fault and contestant["tool"] == "bravebot"):
        # The fixture home applies to every command, including the session purge below.
        home = root / (scenario.name + "-home")
        home.mkdir()
        contestant = with_home(contestant, home)
    endpoint = None
    try:
        if scenario.fault:
            endpoint = start_endpoint(*scenario.fault)
            contestant = at_endpoint(contestant, endpoint, home)
        if scenario.home:
            scenario.home(home)
        scenario.setup(workdir)
        for index, turn in enumerate(scenario.turns):
            waited = None
            if turn.gap:
                # Before the clock starts, so the wait is not part of the turn's wall time.
                waited = float(contestant.get("resume_gap", RESUME_GAP))
                _idle(waited)
            started = time.monotonic()
            record = {"contestant": contestant["name"], "scenario": scenario.name,
                      "category": scenario.category, "rep": rep, "turn": index,
                      "configured_model": contestant.get("model")}
            if waited is not None:
                record["gap_s"] = waited
            if contestant.get("baseline"):
                record["baseline"] = contestant["baseline"]
            if contestant.get("versus"):
                record["versus"] = contestant["versus"]
            try:
                result = run_turn(contestant, workdir, turn.prompt, state,
                                  scenario.system_extra, single, scenario.bravebot_args,
                                  trace=any(t.min_compactions or t.min_nested for t in scenario.turns))
                ok = turn_ok(turn, result, workdir) and (
                    endpoint is None or fault_ok(scenario.fault, endpoint.state.stats()))
                prompt_cost = replace(result.usage, output=0).cost(weights)
                if any(r.get("input") is None for r in result.requests_detail or []):
                    prompt_cost = None
                record.update(ok=ok, reply=result.reply[:200], tool_calls=result.tool_calls,
                              delegates=result.delegates, loaded=result.loaded,
                              by_tool=result.by_tool, reads=result.reads,
                              requests_detail=result.requests_detail, reported_model=result.reported_model,
                              prompt_cost=prompt_cost,
                              fresh=result.usage.fresh, cache_read=result.usage.cache_read,
                              cache_write=result.usage.cache_write, output=result.usage.output,
                              cache_write_1h=result.usage.cache_write_1h,
                              requests=result.usage.requests,
                              cost=result.usage.cost(weights), cost_usd=result.cost_usd)
            except BenchError as error:
                record.update(ok=False, error=str(error), tool_calls=0, delegates=None,
                              loaded=None, by_tool=None, reads=None, fresh=0,
                              cache_read=0,
                              cache_write=0, output=0, requests=0, cost=0.0, cost_usd=0.0)
            if endpoint is not None:
                record["endpoint"] = endpoint.state.stats()
            record["wall_s"] = round(time.monotonic() - started, 2)
            sink(record)
            if "error" in record:
                break
    finally:
        if contestant["tool"] == "opencode" and state.get("session"):
            subprocess.run([contestant.get("bin", "opencode"), "session", "delete", state["session"]],
                           cwd=workdir, capture_output=True, stdin=subprocess.DEVNULL)
        if contestant["tool"] == "bravebot" and not single:
            subprocess.run([contestant.get("bin", "bravebot"), "sessions", "purge", "-y"],
                           cwd=workdir, capture_output=True, stdin=subprocess.DEVNULL,
                           env=dict(os.environ, **{k: expand(v) for k, v in
                                                   contestant.get("env", {}).items()}))
        shutil.rmtree(workdir, ignore_errors=True)
        if endpoint is not None:
            endpoint.shutdown()
            endpoint.server_close()
        if home:
            shutil.rmtree(home, ignore_errors=True)


# ---------------------------------------------------------------------------------------------
# Scoring and reporting
# ---------------------------------------------------------------------------------------------


def load_records(path):
    with open(path) as handle:
        return [json.loads(line) for line in handle if line.strip()]


def per_run(records, expected_turns):
    """One row per (contestant, scenario, rep), summed over its turns.

    A run that stopped early or has a failed turn counts as failed, whatever the turns before it
    cost.
    """
    runs = {}
    for r in records:
        runs.setdefault((r["contestant"], r["scenario"], r["rep"]), []).append(r)
    rows = []
    for (contestant, scenario, rep), turns in runs.items():
        total = {k: sum(t[k] for t in turns) for k in
                 ("fresh", "cache_read", "cache_write", "output", "requests", "tool_calls",
                  "cost", "cost_usd", "wall_s")}
        total["delegates"] = sum(t.get("delegates") or 0 for t in turns)
        total["ok"] = len(turns) == expected_turns.get(scenario, len(turns)) and all(
            t["ok"] for t in turns)
        total.update(contestant=contestant, scenario=scenario, rep=rep,
                     category=turns[0]["category"])
        rows.append(total)
    return rows


def summarize(records):
    expected = {s.name: len(s.turns) for s in scenarios()}
    cells = {}
    for row in per_run(records, expected):
        cells.setdefault((row["contestant"], row["scenario"]), []).append(row)
    table = {}
    for key, rows in cells.items():
        med = lambda name: statistics.median(r[name] for r in rows)
        prompt = med("fresh") + med("cache_read") + med("cache_write")
        table[key] = {
            "category": rows[0]["category"], "runs": len(rows),
            "success": sum(r["ok"] for r in rows) / len(rows),
            "cost": med("cost"), "prompt": prompt, "fresh": med("fresh"),
            "cache_read": med("cache_read"), "cache_write": med("cache_write"),
            "output": med("output"), "requests": med("requests"),
            "tool_calls": med("tool_calls"), "wall_s": med("wall_s"),
            "delegates": med("delegates"),
            "hit": med("cache_read") / prompt if prompt else 0.0,
        }
    # Score each scenario against the cheapest contestant that solved it every time.
    for scenario in {s for _, s in table}:
        cells_here = {c: v for (c, s), v in table.items() if s == scenario}
        solved = [v["cost"] for v in cells_here.values() if v["success"] == 1 and v["cost"] > 0]
        best = min(solved) if solved else None
        for v in cells_here.values():
            v["score"] = 0.0 if not best or v["cost"] <= 0 else 100.0 * best / v["cost"] * v["success"]
    return table


def standings(table):
    """One row per contestant: the mean score, the mean of each category, and the totals.

    The scenarios in `UNSCORED` stay in their category's mean and in the success and cost columns
    and are left out of the overall score. A contestant that ran only those has no overall score,
    which is NaN and ranks last.
    """
    names = sorted({c for c, _ in table})
    out = []
    for name in names:
        mine = {s: v for (c, s), v in table.items() if c == name}
        by_category = {}
        for v in mine.values():
            by_category.setdefault(v["category"], []).append(v["score"])
        prompt = sum(v["prompt"] for v in mine.values())
        scored = [v["score"] for s, v in mine.items() if s not in UNSCORED]
        out.append({
            "contestant": name,
            "score": statistics.mean(scored) if scored else float("nan"),
            "categories": {k: statistics.mean(x) for k, x in by_category.items()},
            "scenarios": len(mine),
            "success": statistics.mean(v["success"] for v in mine.values()),
            "cost": sum(v["cost"] for v in mine.values()),
            "hit": sum(v["cache_read"] for v in mine.values()) / prompt if prompt else 0.0,
        })
    return sorted(out, key=lambda row: (math.isnan(row["score"]), -row["score"]))


def render_report(table):
    lines = []
    ranked = standings(table)
    categories = sorted({c for row in ranked for c in row["categories"]})
    header = ["rank", "contestant", "score", *categories, "solved", "cache hit", "cost units"]
    lines.append("  ".join(f"{h:>14}" if i > 1 else f"{h:<{4 if i == 0 else 22}}"
                           for i, h in enumerate(header)))
    for rank, row in enumerate(ranked, 1):
        cells = [f"{rank:<4}", f"{row['contestant']:<22}", f"{row['score']:>14.1f}"]
        cells += [f"{row['categories'].get(c, float('nan')):>14.1f}" for c in categories]
        cells += [f"{row['success'] * 100:>13.0f}%", f"{row['hit'] * 100:>13.0f}%",
                  f"{row['cost']:>14.0f}"]
        lines.append("  ".join(cells))
    lines.append("")
    lines.append("per scenario (median over repeats): cost units, prompt tokens, cache hit, "
                 "requests, delegates started (0 where the tool does not say), solved")
    for scenario in sorted({s for _, s in table}):
        lines.append(f"  {scenario}")
        here = sorted(((c, v) for (c, s), v in table.items() if s == scenario),
                      key=lambda item: -item[1]["score"])
        for name, v in here:
            lines.append(f"    {name:<22} score {v['score']:>5.1f}  cost {v['cost']:>9.0f}  "
                         f"prompt {v['prompt']:>8.0f}  hit {v['hit'] * 100:>3.0f}%  "
                         f"req {v['requests']:>3.0f}  delegates {v['delegates']:>2.0f}  "
                         f"solved {v['success'] * 100:>3.0f}%")
    return "\n".join(lines)


def _requests(row):
    if "error" in row:
        return None
    return len(row.get("requests_detail") or []) or row.get("requests")


def _first_cache_state(turns):
    details = turns[0].get("requests_detail")
    if turns[0]["turn"] != 0 or not details or "error" in turns[0]:
        return "unknown"
    first = details[0]
    read, size = first.get("cache_read"), first.get("input")
    if not size or read is None or not 0 <= read <= size:
        return "unknown"
    return "warm" if read else "cold"


def _complete_sum(values):
    values = list(values)
    return None if None in values else sum(values)


def _units(value):
    return "n/a" if value is None else f"{value:.2f}"


def _p95(values):
    # Nearest rank. Missing usage cannot count as a zero-cost attempt.
    if None in values:
        return None
    return sorted(values)[math.ceil(0.95 * len(values)) - 1]


def _display(value):
    return "n/a" if value is None else str(value)


def _model_name(value):
    return json.dumps(value)[1:-1] if isinstance(value, str) and value else "n/a"


def _cache_turns(turns):
    seen = set()
    for row in turns:
        details = row.get("requests_detail") or []
        count = _requests(row)
        requests = f"~{count}" if count is not None and not details else _display(count)
        reads = row.get("reads")
        repeats = notes = None
        if seen is None or reads is None or not all(reads):
            seen = None
        else:
            repeats = notes = 0
            for target in reads:
                if target in seen:
                    repeats += 1
                    notes += target == "notes.txt"
                seen.add(target)
        suffix = f", notes.txt repeats {_display(notes)}" if row["scenario"] == "multi_turn" else ""
        yield (f"    rep {row['rep']} turn {row['turn'] + 1}: requests {requests}, "
               f"repeated targets {_display(repeats)}{suffix}, "
               f"configured model {_model_name(row.get('configured_model'))}, "
               f"reported model {_model_name(row.get('reported_model'))}")
        for index, request in enumerate(details, 1):
            size, read = request.get("input"), request.get("cache_read")
            share = f"{read / size:.1%}" if size and read is not None and 0 <= read <= size else "n/a"
            source = ""
            if "provider" in request:
                source = (f", reported provider {_model_name(request.get('provider'))}, "
                          f"model {_model_name(request.get('model'))}")
            yield (f"      request {index} depth {request.get('delegate_depth') or 0}: "
                   f"read {_display(read)}/{_display(size)} ({share}), "
                   f"write {_display(request.get('cache_write'))}{source}")


def render_cache(records):
    """Compare repeats by their first observed request, independently of the ranking."""
    expected = {s.name: len(s.turns) for s in scenarios()}
    cells = {}
    for row in records:
        runs = cells.setdefault((row["contestant"], row["scenario"]), {})
        runs.setdefault(row["rep"], []).append(row)
    lines = ["Prompt units exclude output. First request: cold = zero read, warm = positive read. "
             "~ marks fallback counts. Model names do not confirm endpoints."]
    for (name, scenario), runs in sorted(cells.items()):
        groups = {}
        successes = 0
        costs = []
        for turns in runs.values():
            turns.sort(key=lambda r: r["turn"])
            complete = [t["turn"] for t in turns] == list(range(expected.get(scenario, len(turns))))
            successes += complete and all(t["ok"] and "error" not in t for t in turns)
            cost = _complete_sum(t.get("prompt_cost") if "error" not in t else None for t in turns)
            costs.append(cost)
            requests = _complete_sum(_requests(t) for t in turns)
            groups.setdefault(_first_cache_state(turns), []).append((requests, cost))
        total = _complete_sum(costs)
        per_success = total / successes if successes and total is not None else None
        lines.append(f"  {name} {scenario}: attempts {len(runs)}, successes {successes}, "
                     f"prompt units {_units(total)}, per success {_units(per_success)}")
        for state, samples in sorted(groups.items()):
            requests, units = zip(*samples)
            lines.append(f"    {state}: n={len(samples)}, p95 requests {_display(_p95(requests))}, "
                         f"p95 prompt units {_units(_p95(units))}")
        for rep in sorted(runs):
            lines.extend(_cache_turns(runs[rep]))
    return "\n".join(lines)


def render_extra(records):
    """The comparisons the ranking cannot show, from the scenarios that have one.

    `configured_hello` against the `--safe` contestant it names as `baseline`, and the two turns of
    `skill_load` against the same turns with the values given in the prompt. Empty where the
    records hold none of them.
    """
    lines = []
    table = summarize(records)
    baselines = {r["contestant"]: r["baseline"] for r in records if r.get("baseline")}
    for name in sorted(c for c, s in table if s == "configured_hello"):
        base = baselines.get(name)
        mine = table[(name, "configured_hello")]
        ref = table.get((base, "hello")) if base else None
        if ref is None:
            lines.append(f"  {name}: no hello run of its baseline {base or '(none named)'}")
            continue
        lines.append(f"  {name}: prompt {mine['prompt']:.0f} against {ref['prompt']:.0f} for "
                     f"{base} hello, so skills and MCP tools add {mine['prompt'] - ref['prompt']:+.0f} "
                     f"prompt tokens and {mine['cost'] - ref['cost']:+.0f} cost units "
                     f"(solved {mine['success'] * 100:.0f}%)"
                     + ("" if mine["prompt"] > ref["prompt"] else
                        "; not larger than the --safe run, so the configuration was not loaded"))
    if lines:
        lines.insert(0, "configured overhead: configured_hello minus the --safe baseline's hello "
                        "(includes the longer question)")

    turns = {}
    for r in records:
        if r["scenario"] in ("skill_load", "skill_inline") and "error" not in r:
            turns.setdefault((r["contestant"], r["scenario"], r["turn"]), []).append(r)
    med = lambda rs, key: statistics.median(r[key] for r in rs)
    skill_lines = []
    for name in sorted({c for c, _, _ in turns}):
        for scenario in ("skill_load", "skill_inline"):
            for turn in (0, 1):
                rs = turns.get((name, scenario, turn))
                if not rs:
                    continue
                prompt = med(rs, "fresh") + med(rs, "cache_read") + med(rs, "cache_write")
                skill_lines.append(
                    f"  {name:<22} {scenario:<13} turn {turn + 1}  prompt {prompt:>7.0f}  "
                    f"fresh {med(rs, 'fresh'):>7.0f}  read {med(rs, 'cache_read'):>7.0f}  "
                    f"write {med(rs, 'cache_write'):>7.0f}  "
                    f"hit {(med(rs, 'cache_read') / prompt * 100 if prompt else 0):>3.0f}%  "
                    f"req {med(rs, 'requests'):>3.0f}")
        a = turns.get((name, "skill_load", 0))
        b = turns.get((name, "skill_inline", 0))
        if a and b:
            total = lambda rs: med(rs, "fresh") + med(rs, "cache_read") + med(rs, "cache_write")
            skill_lines.append(f"  {name}: loading adds {total(a) - total(b):+.0f} prompt tokens to "
                               f"turn 1 over giving the values inline, and "
                               f"{med(a, 'requests') - med(b, 'requests'):+.0f} requests")
    if skill_lines:
        if lines:
            lines.append("")
        lines.append("skill loading, per turn (median): turn 2 read and write show whether the "
                     "load left the cached prefix as it was")
        lines += skill_lines
    more = render_modes_and_edits(records)
    if more:
        if lines:
            lines.append("")
        lines.append(more)
    more = render_retries(records)
    if more:
        if lines:
            lines.append("")
        lines.append(more)
    for more in (render_resume(records), render_routes(records)):
        if more:
            if lines:
                lines.append("")
            lines.append(more)
    return "\n".join(lines)


# How far apart two routes' gaps may be for the report to call them the same, in percentage points.
SAME_WITHIN = 5.0
# The scenarios a route comparison reports. `multi_turn` is the one measured in #4524, so the others
# are read against it.
ROUTE_SCENARIOS = ("multi_turn", "delegate_fanout", "delegate_serial", "delegate_nested")


def render_routes(records):
    """Each contestant that names a `versus` contestant against that one, and that one against it.

    For `multi_turn` and the delegate scenarios, the median cost of one route over the other as a
    percentage, in both directions, and whether the gap of each delegate scenario is larger, smaller
    or about the same (within `SAME_WITHIN` points) as the gap of `multi_turn` of the same pair. A
    scenario one of the two did not run is left out, and one a contestant did not solve every time
    is marked, since its cost is then of a run that did not do the work. Empty where no record names
    a `versus`.
    """
    pairs = {r["contestant"]: r["versus"] for r in records if r.get("versus")}
    if not pairs:
        return ""
    table = summarize(records)
    lines = []
    for name in sorted(pairs):
        other = pairs[name]
        gaps, marks, forward, backward = {}, {}, [], []
        for scenario in ROUTE_SCENARIOS:
            mine, theirs = table.get((name, scenario)), table.get((other, scenario))
            if not mine or not theirs or mine["cost"] <= 0 or theirs["cost"] <= 0:
                continue
            gaps[scenario] = (mine["cost"] / theirs["cost"] - 1) * 100
            back = (theirs["cost"] / mine["cost"] - 1) * 100
            marks[scenario] = "" if mine["success"] == 1 and theirs["success"] == 1 else (
                " (not solved every time)")
            forward.append(f"{scenario} {gaps[scenario]:+.0f}%{marks[scenario]}")
            backward.append(f"{scenario} {back:+.0f}%{marks[scenario]}")
        if not forward:
            lines.append(f"  {name}: no scenario run by both it and {other}")
            continue
        lines.append(f"  {name} against {other}: cost of {', '.join(forward)}")
        lines.append(f"  {other} against {name}: cost of {', '.join(backward)}")
        base = gaps.get("multi_turn")
        for scenario in ROUTE_SCENARIOS[1:]:
            if scenario not in gaps:
                continue
            if base is None:
                lines.append(f"  {name} on {scenario}: no multi_turn run of both routes to compare with")
                continue
            if abs(gaps[scenario] - base) <= SAME_WITHIN:
                size = "about the same as"
            else:
                size = "larger than" if gaps[scenario] > base else "smaller than"
            lines.append(f"  {name} on {scenario}: the gap, {gaps[scenario]:+.0f}%, is {size} the "
                         f"multi_turn gap, {base:+.0f}%{marks[scenario]}")
    lines.insert(0, "route comparison: the median cost of a contestant over its `versus` contestant, "
                    "and each delegate scenario's gap against the multi_turn gap (#4524)")
    return "\n".join(lines)


def render_resume(records):
    """The second turn of `resume_after_gap` against the second turn of `resume_warm`.

    The two have the same turns, and only the first waited past the cache lifetime before the second,
    so the difference is what a resume after the cache expired costs: what was read from the cache
    when it was warm is written or sent fresh when it was not. Empty where the records hold neither.
    """
    turns = {}
    for r in records:
        if r["scenario"] in ("resume_warm", "resume_after_gap") and r["turn"] == 1 and "error" not in r:
            turns.setdefault((r["contestant"], r["scenario"]), []).append(r)
    med = lambda rs, key: statistics.median(r[key] for r in rs)
    prompt = lambda rs: med(rs, "fresh") + med(rs, "cache_read") + med(rs, "cache_write")
    hit = lambda rs: med(rs, "cache_read") / prompt(rs) * 100 if prompt(rs) else 0.0
    lines = []
    for name in sorted({c for c, _ in turns}):
        cold, warm = turns.get((name, "resume_after_gap")), turns.get((name, "resume_warm"))
        if not cold:
            continue
        if not warm:
            lines.append(f"  {name}: resume_after_gap has no resume_warm run to compare with")
            continue
        waited = statistics.median(r.get("gap_s", 0) for r in cold)
        lines.append(
            f"  {name}: turn 2 after a {waited:.0f} s wait against none: cache read {med(cold, 'cache_read'):.0f} "
            f"against {med(warm, 'cache_read'):.0f}, cache write {med(cold, 'cache_write'):.0f} against "
            f"{med(warm, 'cache_write'):.0f}, fresh {med(cold, 'fresh'):.0f} against {med(warm, 'fresh'):.0f}, "
            f"hit {hit(cold):.0f}% against {hit(warm):.0f}%, cost {med(cold, 'cost'):.0f} against "
            f"{med(warm, 'cost'):.0f} ({med(cold, 'cost') - med(warm, 'cost'):+.0f}), solved "
            f"{sum(r['ok'] for r in cold) / len(cold) * 100:.0f}%")
    if lines:
        lines.insert(0, "resume after the cache expired: turn 2 of resume_after_gap against turn 2 of "
                        "resume_warm (the wait is not in the wall time)")
    return "\n".join(lines)


def render_retries(records):
    """The cost of a retry, as the difference between a failing run and the baseline run.

    For each contestant that ran `retry_baseline` and a failing scenario, over the medians of its
    repeats: the extra requests the endpoint received, the extra request bytes it received (the
    prompt sent again), the extra cost units from the usage the tool reported, and the extra wall
    seconds. A 429 bills nothing and a cut reply reports no usage, so the cost difference is expected
    to be near zero and the first two numbers are the cost. A run that ended in an error (retries
    exhausted, or a tool with no retry) has no figures, so a row says that it did not finish, with
    the start of its error, instead of leaving the contestant out. Empty where the records hold none.
    """
    runs, errors = {}, {}
    for r in records:
        if r["scenario"] not in RETRY_SCENARIOS:
            continue
        if "error" in r:
            errors.setdefault((r["contestant"], r["scenario"]), []).append(r)
        if "error" not in r and r.get("endpoint"):
            runs.setdefault((r["contestant"], r["scenario"]), []).append(r)
    med = lambda rs, get: statistics.median(get(r) for r in rs)
    lines = []
    for name in sorted({c for c, _ in runs} | {c for c, _ in errors}):
        for scenario in RETRY_SCENARIOS:
            failed = errors.get((name, scenario))
            if failed:
                total = len(failed) + len(runs.get((name, scenario), []))
                lines.append(f"  {name}: {scenario} did not finish in {len(failed)} of {total} runs, "
                             f"so those runs have no retry cost (error: {failed[0]['error'][:120]})")
        base = runs.get((name, "retry_baseline"))
        for scenario in ("retry_429", "retry_stream"):
            mine = runs.get((name, scenario))
            if not mine:
                continue
            if not base:
                lines.append(f"  {name}: {scenario} has no retry_baseline run to compare with")
                continue
            requests = lambda r: r["endpoint"]["chat_requests"]
            sent = lambda r: r["endpoint"]["request_bytes"]
            injected = sum(1 for r in mine if r["endpoint"]["injected"])
            same = sum(1 for r in mine if r["endpoint"]["resent_identical"])
            lines.append(
                f"  {name}: {scenario} extra requests {med(mine, requests) - med(base, requests):+.0f} "
                f"({med(mine, requests):.0f} against {med(base, requests):.0f}), extra prompt bytes "
                f"seen by the endpoint {med(mine, sent) - med(base, sent):+.0f} "
                f"({med(mine, sent):.0f} against {med(base, sent):.0f}), extra cost "
                f"{med(mine, lambda r: r['cost']) - med(base, lambda r: r['cost']):+.0f} units, "
                f"extra wall {med(mine, lambda r: r['wall_s']) - med(base, lambda r: r['wall_s']):+.1f} s, "
                f"failure injected in {injected} of {len(mine)} runs, request sent again unchanged "
                f"in {same}, solved "
                f"{sum(r['ok'] for r in mine) / len(mine) * 100:.0f}%")
    if lines:
        lines.insert(0, "retry cost: a run with one request failed once, minus the run with no failure "
                        "(extra requests and prompt bytes are counted by the fake endpoint)")
    return "\n".join(lines)


def render_modes_and_edits(records):
    """A goal run and a manifest run against the plain turn of the same task, and how the edits of
    `refactor_rename` were sent.

    `goal_copy` and `manifest_copy` set against `plain_copy` of the same contestant, which has the
    same fixture and prompt. For `refactor_rename`, the calls of each tool and the files read more
    than once, from the targets bravebot reports. A tool that does not report calls shows only its
    count. Empty where the records hold none of these scenarios.
    """
    table = summarize(records)
    lines = []
    for name in sorted({c for c, s in table if s in ("goal_copy", "manifest_copy")}):
        plain = table.get((name, "plain_copy"))
        for scenario in ("goal_copy", "manifest_copy"):
            mine = table.get((name, scenario))
            if mine is None:
                continue
            if plain is None:
                lines.append(f"  {name}: {scenario} has no plain_copy run to compare with")
                continue
            lines.append(
                f"  {name}: {scenario} prompt {mine['prompt']:.0f} against {plain['prompt']:.0f}, "
                f"cost {mine['cost']:.0f} against {plain['cost']:.0f} "
                f"({mine['cost'] - plain['cost']:+.0f}), requests {mine['requests']:.0f} against "
                f"{plain['requests']:.0f}, solved {mine['success'] * 100:.0f}% against "
                f"{plain['success'] * 100:.0f}% for plain_copy")
    if lines:
        lines.insert(0, "goal and manifest runs against the same task as a plain turn (plain_copy)")

    edits = {}
    for r in records:
        if r["scenario"] == "refactor_rename" and "error" not in r:
            edits.setdefault(r["contestant"], []).append(r)
    edit_lines = []
    for name in sorted(edits):
        rs = edits[name]
        median = lambda values: statistics.median(values)
        if any(r.get("by_tool") is None for r in rs):
            edit_lines.append(f"  {name:<22} calls {median(r['tool_calls'] for r in rs):.0f}, "
                              f"not reported per tool, so edits and re-reads are not shown")
            continue
        names = sorted({t for r in rs for t in r["by_tool"]})
        counts = ", ".join(f"{t} {median(r['by_tool'].get(t, 0) for r in rs):.0f}" for t in names)
        again = median(len(r["reads"]) - len(set(r["reads"])) for r in rs)
        edit_lines.append(f"  {name:<22} {counts or 'no calls'}; reads of a file already read "
                          f"{again:.0f}")
    if edit_lines:
        if lines:
            lines.append("")
        lines.append("refactor_rename: calls per tool (median over repeats), so edit_file against "
                     "write_file shows how the edits were sent, and read_file targets seen more "
                     "than once")
        lines += edit_lines
    return "\n".join(lines)


def plot(records, table, out_dir):
    try:
        import matplotlib
        matplotlib.use("Agg")
        import matplotlib.pyplot as plt
    except ImportError:
        sys.exit("plotting needs matplotlib: python3 -m pip install matplotlib")
    out_dir = pathlib.Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    ranked = standings(table)
    names = [row["contestant"] for row in ranked]
    categories = sorted({c for row in ranked for c in row["categories"]})

    fig, ax = plt.subplots(figsize=(max(7, 1.6 * len(names)), 5))
    width = 0.8 / (len(categories) + 1)
    for i, label in enumerate(["overall", *categories]):
        values = [row["score"] if label == "overall" else row["categories"].get(label, 0)
                  for row in ranked]
        ax.bar([x + i * width for x in range(len(names))], values, width, label=label)
    ax.set_xticks([x + 0.4 - width / 2 for x in range(len(names))], names, rotation=20, ha="right")
    ax.set_ylabel("score (100 = cheapest that solved it)")
    ax.set_title("Token cost score by contestant")
    ax.legend()
    fig.tight_layout()
    fig.savefig(out_dir / "scores.png", dpi=140)
    plt.close(fig)

    scenario_names = sorted({s for _, s in table})
    cols = min(4, len(scenario_names))
    rows = math.ceil(len(scenario_names) / cols)
    fig, axes = plt.subplots(rows, cols, figsize=(4.2 * cols, 3.6 * rows), squeeze=False)
    parts = [("fresh", "tab:red"), ("cache_write", "tab:orange"), ("cache_read", "tab:green"),
             ("output", "tab:blue")]
    for ax, scenario in zip(axes.flat, scenario_names):
        bottoms = [0] * len(names)
        for part, color in parts:
            heights = [table.get((n, scenario), {}).get(part, 0) for n in names]
            ax.bar(names, heights, bottom=bottoms, color=color, label=part)
            bottoms = [b + h for b, h in zip(bottoms, heights)]
        ax.set_title(scenario)
        ax.tick_params(axis="x", rotation=40)
    for ax in list(axes.flat)[len(scenario_names):]:
        ax.axis("off")
    axes.flat[0].legend(fontsize=7)
    fig.suptitle("Tokens per scenario, by kind (median)")
    fig.tight_layout()
    fig.savefig(out_dir / "tokens.png", dpi=140)
    plt.close(fig)

    by_turn = {}
    for r in records:
        if r["scenario"] == "multi_turn" and "error" not in r:
            by_turn.setdefault((r["contestant"], r["turn"]), []).append(r)
    if by_turn:
        fig, ax = plt.subplots(figsize=(7, 4.5))
        for name in names:
            points = sorted((t, statistics.median(
                x["cache_read"] / max(x["fresh"] + x["cache_read"] + x["cache_write"], 1)
                for x in rs) * 100) for (n, t), rs in by_turn.items() if n == name)
            if points:
                ax.plot([p[0] + 1 for p in points], [p[1] for p in points], marker="o", label=name)
        ax.set_xlabel("turn")
        ax.set_ylabel("prompt read from cache (%)")
        ax.set_ylim(0, 100)
        ax.set_title("Cache reuse across a five-turn conversation")
        ax.legend()
        fig.tight_layout()
        fig.savefig(out_dir / "cache_by_turn.png", dpi=140)
        plt.close(fig)
    return sorted(p.name for p in out_dir.glob("*.png"))


# ---------------------------------------------------------------------------------------------
# Command line
# ---------------------------------------------------------------------------------------------


def load_config(path):
    config = json.loads(pathlib.Path(path).read_text())
    seen = set()
    for c in config["contestants"]:
        if c["name"] in seen:
            sys.exit(f"contestant {c['name']} is listed twice")
        seen.add(c["name"])
        if c.get("configured"):
            if c["tool"] != "bravebot":
                sys.exit(f"contestant {c['name']} is configured, which only bravebot can be")
            if "--safe" in c.get("args", []):
                sys.exit(f"contestant {c['name']} is configured and passes --safe")
        if c.get("fake_endpoint"):
            if c["tool"] not in FAKE_ENDPOINT_TOOLS:
                sys.exit(f"contestant {c['name']} has fake_endpoint, which only bravebot and the "
                         f"reference loop can have, since the other tools cannot be pointed at one")
            if c.get("configured"):
                sys.exit(f"contestant {c['name']} is configured and has fake_endpoint")
    for c in config["contestants"]:
        if c.get("versus") and (c["versus"] not in seen or c["versus"] == c["name"]):
            sys.exit(f"contestant {c['name']} names {c['versus']} as its versus, which is not another "
                     f"contestant of the file")
    return config["contestants"]


def left_out(contestants, chosen):
    """One line for each contestant and scenario that is not run because the tool cannot be pointed
    at an endpoint, so the report of a run says what was left out and does not count it as failed."""
    return [f"left out: {c['name']} on {s.name}, {c['tool']} cannot be pointed at an endpoint"
            for s in chosen if s.fault for c in contestants
            if c["tool"] not in FAKE_ENDPOINT_TOOLS]


def pick(items, names, label):
    if not names:
        return items
    wanted = names.split(",")
    keys = [i["name"] if isinstance(i, dict) else i.name for i in items]
    missing = [w for w in wanted if w not in keys]
    if missing:
        sys.exit(f"no {label} named {', '.join(missing)}; have {', '.join(keys)}")
    return [i for i, k in zip(items, keys) if k in wanted]


def cmd_run(args):
    contestants = pick(load_config(args.config), args.only, "contestant")
    chosen = pick(scenarios(), args.scenarios, "scenario")
    out = pathlib.Path(args.out or HERE / "results" / time.strftime("%Y%m%d-%H%M%S.jsonl"))
    out.parent.mkdir(parents=True, exist_ok=True)
    for line in left_out(contestants, chosen):
        print(line, file=sys.stderr)

    def sink(record):
        handle.write(json.dumps(record) + "\n")
        handle.flush()
        mark = "ok  " if record["ok"] else "FAIL"
        print(f"{mark} {record['contestant']:<22} {record['scenario']:<16} rep {record['rep']} "
              f"turn {record['turn']} cost {record['cost']:>8.0f} "
              f"{record.get('error', '')}", file=sys.stderr)

    with open(out, "a") as handle, tempfile.TemporaryDirectory(prefix="tokbench-") as tmp:
        root = pathlib.Path(tmp)
        if not args.no_warmup:
            for c in contestants:
                first = next((s for s in scenarios() if applies(c, s)), None)
                if first and not first.fault:
                    _run_scenario(c, first, -1, lambda record: None, root)
        for rep in range(args.repeats):
            for scenario in chosen:
                for c in contestants:
                    if applies(c, scenario):
                        _run_scenario(c, scenario, rep, sink, root)
    print(f"wrote {out}", file=sys.stderr)
    records = load_records(out)
    print(render_report(summarize(records)))
    extra = render_extra(records)
    if extra:
        print()
        print(extra)


def cmd_report(args):
    records = load_records(args.results)
    table = summarize(records) if not args.cache or args.plot else None
    if args.cache:
        print(render_cache(records))
    else:
        print(render_report(table))
        extra = render_extra(records)
        if extra:
            print()
            print(extra)
    if args.plot:
        for name in plot(records, table, args.plot):
            print(f"wrote {pathlib.Path(args.plot) / name}")


def cmd_list(args):
    for c in load_config(args.config):
        print(f"{c['name']:<24} {c['tool']:<10} {c.get('model') or '(tool default)'}")
    print()
    for s in scenarios():
        print(f"{s.name:<18} {s.category:<14} {len(s.turns)} turn(s)  {s.description}")


def main():
    if "--selftest" in sys.argv:
        import selftest

        selftest.selftest()
        return
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    listing = sub.add_parser("list")
    listing.add_argument("--config", default=str(HERE / "contestants.example.json"))
    run = sub.add_parser("run")
    run.add_argument("--config", required=True)
    run.add_argument("--only", help="comma separated contestant names")
    run.add_argument("--scenarios", help="comma separated scenario names")
    run.add_argument("--repeats", type=int, default=3)
    run.add_argument("--out")
    run.add_argument("--no-warmup", action="store_true",
                     help="skip the unscored first call that puts the static prompt in the cache")
    report = sub.add_parser("report")
    report.add_argument("results")
    report.add_argument("--plot", metavar="DIR")
    report.add_argument("--cache", action="store_true", help="show cache diagnostics instead of scores")
    args = parser.parse_args()
    {"list": cmd_list, "run": cmd_run, "report": cmd_report}[args.command](args)


if __name__ == "__main__":
    main()
