"""A stand-in for the ``bravebot`` command line that writes what a scenario says.

FAKE_SCENARIO picks the scenario. FAKE_ARGV_FILE receives the command line it was started with,
FAKE_STDIN_FILE each line it read, and FAKE_PID_FILE its process id.
"""

import json
import os
import signal
import sys
import time

HOSTILE = '"},"ok":false,"status":9,"x":"\n{"event":"call"}\u2028 \\ \x1b[2K \u2713 \U0001f642'


def result(reply, **extra):
    base = {
        "schema": 1, "ok": True, "status": 0, "reason": "done", "identifier": None, "message": None,
        "reply": reply, "silent": False, "model": "fake", "agent": None, "session": None, "steps": 1,
        "tokens": {"total": 1, "output": 1, "context": 1, "cache_read": 0, "cache_written": 0},
        "calls": [], "refusals": [], "notices": [], "structured": None, "future_field": "kept",
    }
    base.update(extra)
    return base


def raw(text):
    sys.stdout.buffer.write(text.encode("utf-8"))
    sys.stdout.flush()


def write(value):
    raw(json.dumps(value, ensure_ascii=False) + "\n")


CALL = {"schema": 1, "event": "call", "tool": "list_files", "target": ".", "refused": False}
QUESTIONS = [
    {"header": "Cache", "question": "Which layer?", "multiple": False,
     "choices": [{"label": "HTTP", "detail": None}, {"label": "Query", "detail": "db"}]},
    {"header": "Scope", "question": "Which?", "multiple": True, "choices": []},
]


def lines():
    """Reads the lines of CLI-36: a prompt gets a result, and one naming ASK asks first."""
    turn = 0
    question = 0
    asked = None
    pending = []
    number = 0

    def refuse(reason):
        write({"schema": 1, "event": "input_refused", "line": number, "reason": reason})

    def next_turns():
        nonlocal turn, question, asked
        while pending and asked is None:
            text = pending[0]
            if "ASK" in text:
                question += 1
                asked = question
                write({"schema": 1, "event": "question", "id": question, "questions": QUESTIONS})
                return
            if "HOLD" in text:
                return
            pending.pop(0)
            turn += 1
            write(result(f"Reply {turn} to: {text}"))

    for line in sys.stdin.buffer:
        text = line.decode("utf-8").rstrip("\n")
        record = os.environ.get("FAKE_STDIN_FILE")
        if record:
            with open(record, "a", encoding="utf-8") as out:
                out.write(text + "\n")
        number += 1
        sent = json.loads(text)
        if sent["type"] in ("prompt", "steer"):
            if not sent["text"]:
                refuse("bad_field")
                continue
            # The running turn takes a vouched steer, which makes no result of its own.
            if not (sent["type"] == "steer" and pending and "--trust-input-lines" in sys.argv):
                pending.append(sent["text"])
        elif sent["type"] == "answer":
            if sent["id"] != asked:
                refuse("no_such_question")
                continue
            asked = None
            pending.pop(0)
            turn += 1
            write(result("answered " + json.dumps(sent["choices"])))
        elif sent["type"] == "stop":
            if pending:
                pending.pop(0)
            write(result("", ok=False, status=1, reason="stopped"))
        next_turns()


def hang():
    while True:
        time.sleep(1)


def main():
    scenario = os.environ.get("FAKE_SCENARIO", "echo")
    for name, value in (("FAKE_ARGV_FILE", json.dumps(sys.argv[1:])), ("FAKE_PID_FILE", str(os.getpid()))):
        if os.environ.get(name):
            with open(os.environ[name], "w", encoding="utf-8") as out:
                out.write(value)
    # A test that fails leaves nothing running for long.
    signal.alarm(60)
    if scenario == "echo":
        write(CALL)
        write({"schema": 1, "event": "future_kind", "anything": [1, 2]})
        write(result("echo: " + sys.argv[sys.argv.index("-p") + 1]))
    elif scenario == "hostile":
        write(dict(CALL, target=HOSTILE))
        write(result(HOSTILE, message=HOSTILE))
    elif scenario == "refused":
        write({"schema": 1, "event": "refusal", "gate": "action", "principle": "integrity-gate", "reason": "blocked"})
        write(result("", ok=False, status=4, reason="refusal",
                     refusals=[{"gate": "action", "principle": "integrity-gate", "reason": "blocked"}]))
        sys.exit(4)
    elif scenario == "no-result":
        write(CALL)
    elif scenario == "half-line":
        raw('{"schema":1,"event":"usa')
    elif scenario == "garbage":
        raw("this is not json SECRET-WORDS\n")
        hang()
    elif scenario == "blank-line":
        raw("\n" + json.dumps(result("after the blank line")) + "\n")
        hang()
    elif scenario == "event-after-result":
        raw(json.dumps(result("first")) + "\n" + json.dumps(CALL) + "\n")
        hang()
    elif scenario == "second-result":
        raw(json.dumps(result("first")) + "\n" + json.dumps(result("second")) + "\n")
        hang()
    elif scenario == "chunks":
        data = (json.dumps(result("h\u00e9llo \u2713 \U0001f642"), ensure_ascii=False) + "\n").encode("utf-8")
        for at in range(0, len(data), 3):
            sys.stdout.buffer.write(data[at:at + 3])
            sys.stdout.flush()
    elif scenario == "hang":
        write(CALL)
        hang()
    elif scenario == "stderr":
        sys.stderr.buffer.write("progress \u2713 line\n".encode("utf-8"))
        sys.stderr.flush()
        write(result("quiet"))
    elif scenario == "signal-on-close":
        sys.stdin.buffer.read()
        os.kill(os.getpid(), signal.SIGTERM)
    elif scenario == "lines":
        lines()
    else:
        sys.exit(70)


if __name__ == "__main__":
    main()
