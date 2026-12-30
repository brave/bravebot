"""The library against the real ``bravebot`` binary and a stand-in model service.

Nothing is trusted: each run starts in an empty directory with a home of its own and no
--trust-workspace. The binary is never built here: BRAVEBOT_BIN names it, or the workspace's debug
build is used.
"""

import json
import os
import shutil
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from bravebot_sdk import InputRefusedError, is_event, run, start_session

from .support import TestCase

ROOT = Path(__file__).resolve().parents[3]


def binary():
    built = ROOT / "target/debug" / ("bravebot.exe" if os.name == "nt" else "bravebot")
    path = Path(os.environ.get("BRAVEBOT_BIN") or built).resolve()
    assert path.is_file(), f"bravebot is not built at {path}; run `make check-sdk` or set BRAVEBOT_BIN"
    return str(path)


class ModelStub:
    """A model service of the test's own.

    The latest user message carrying a plan key picks the plan, and the tool results after it pick
    the step, so no state is kept per session. A step with ``hold`` waits for ``release``.
    """

    def __init__(self, plans):
        self.plans = plans
        self.requests = []
        self.gates = {}
        stub = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def send(self, kind, body):
                self.send_response(200)
                self.send_header("Content-Type", kind)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                models = [{
                    "key": "stub-model", "display_name": "Stub", "capabilities": ["tools"],
                    "options": {"access": "basic_and_premium", "long_conversation_warning_character_limit": 400000},
                }]
                self.send("application/json", json.dumps(models).encode())

            def do_POST(self):
                body = self.rfile.read(int(self.headers["Content-Length"])).decode("utf-8")
                stub.requests.append(body)
                chunk = stub.reply(json.loads(body)["messages"])
                self.send("text/event-stream", f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n".encode())

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        # A process a test stops may drop its connection, which is not the test's failure.
        self.server.handle_error = lambda request, address: None
        self.endpoint = f"http://127.0.0.1:{self.server.server_address[1]}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def gate(self, name):
        return self.gates.setdefault(name, (threading.Event(), threading.Event()))

    def reached(self, name):
        assert self.gate(name)[0].wait(30), f"no model request reached the gate {name}"

    def release(self, name):
        self.gate(name)[1].set()

    def reply(self, messages):
        keyed = [
            at for at, message in enumerate(messages)
            if message["role"] == "user" and any(key in json.dumps(message["content"]) for key in self.plans)
        ]
        step, results = {"say": "done"}, 0
        if keyed:
            prompt = json.dumps(messages[keyed[-1]]["content"])
            plan = next(steps for key, steps in self.plans.items() if key in prompt)
            results = sum(message["role"] == "tool" for message in messages[keyed[-1] + 1:])
            if results < len(plan):
                step = plan[results]
        if "hold" in step:
            arrived, released = self.gate(step["hold"])
            arrived.set()
            released.wait(30)
        if "tool" in step:
            name, arguments = step["tool"]
            delta = {"role": "assistant", "tool_calls": [{
                "index": 0, "id": f"call_{results}", "type": "function",
                "function": {"name": name, "arguments": json.dumps(arguments)},
            }]}
        else:
            delta = {"role": "assistant", "content": step.get("say", "done")}
        return {
            "id": "c1", "object": "chat.completion.chunk", "model": "stub-model",
            "choices": [{"index": 0, "delta": delta, "finish_reason": "tool_calls" if "tool" in step else "stop"}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 1},
        }

    def stop(self):
        for _, released in self.gates.values():
            released.set()
        self.server.shutdown()
        self.server.server_close()


ASKING = [
    {"tool": ("ask_user", {"questions": [{"header": "Cache", "question": "Which layer?",
                                          "options": [{"label": "HTTP"}, {"label": "Query"}]}]})},
    {"say": "asked"},
]
WRITING = [{"tool": ("write_file", {"path": "out.txt", "contents": "must not land"})}, {"say": "finished"}]


class RealBinary(TestCase):
    def rig(self, plans, stderr=None):
        """The stub, the project directory, and options that point the library at both."""
        command = binary()
        scratch = Path(tempfile.mkdtemp(prefix="sdk-python-real-")).resolve()
        self.addCleanup(shutil.rmtree, scratch, True)
        (scratch / "project").mkdir()
        (scratch / "home/.bravebot").mkdir(parents=True)
        stub = ModelStub(plans)
        self.addCleanup(stub.stop)
        # Nothing is inherited, so no real credential, setting or session is read or written.
        env = {
            "HOME": str(scratch / "home"),
            "BRAVEBOT_LOCALE": "en-US",
            "SERVICES_KEY_AICHAT": "a-services-key",
            "BRAVE_SERVICES_KEY_ID": "a-key-id",
            "BRAVE_AI_CHAT_ENDPOINT": stub.endpoint,
            "BRAVE_AI_CHAT_PREMIUM_ENDPOINT": stub.endpoint,
            "BRAVEBOT_DEFAULT_MODEL": "stub-model",
        }
        sink = (lambda text: None) if stderr is None else stderr.append
        options = {"command": command, "cwd": str(scratch / "project"), "env": env, "on_stderr": sink}
        return stub, scratch / "project", options

    def session(self, **options):
        session = start_session(**options)
        self.addCleanup(session.kill)
        return session

    def test_a_run_ends_on_a_result_object(self):
        _, _, options = self.rig({"plan:plain": [{"say": "all done"}]})
        turn = run("plan:plain please", **options)
        self.assertEqual(
            (turn.result["ok"], turn.result["status"], turn.result["reason"], turn.result["reply"]),
            (True, 0, "done", "all done"),
        )
        self.assertEqual(sorted(turn.result["tokens"]), ["cache_read", "cache_written", "context", "output", "total"])
        self.assertIn("usage", [event["event"] for event in turn.events])

    def test_a_write_nobody_can_approve_is_refused_and_writes_nothing(self):
        stderr = []
        _, project, options = self.rig({"plan:write": WRITING}, stderr)
        turn = run("plan:write", **options)
        self.assertEqual((turn.result["ok"], turn.result["status"]), (False, 4))
        principles = [one["principle"] for one in turn.result["refusals"]]
        self.assertTrue(principles)
        self.assertEqual([event["principle"] for event in turn.events if is_event(event, "refusal")], principles)
        self.assertFalse((project / "out.txt").exists())
        self.assertTrue("".join(stderr), "the refusal reached the sink")

    def test_the_words_of_an_unvouched_line_reach_neither_the_planner_nor_a_callback(self):
        stderr, events, failures = [], [], []
        stub, _, options = self.rig({"plan:one": [{"say": "first"}], "plan:two": [{"say": "second"}]}, stderr)
        session = self.session(
            on_event=events.append, on_question=lambda event: [[] for _ in event["questions"]],
            on_error=failures.append, **options,
        )
        first = session.prompt("plan:one")
        second = session.prompt("plan:two")
        session.close()
        # The stand-in finds no plan key, so it answers `done`, which shows the words were not sent.
        self.assertEqual((first.result["reply"], second.result["reply"]), ("done", "done"))
        self.assertIsNotNone(first.result["session"])
        self.assertEqual(first.result["session"], second.result["session"])
        self.assertGreaterEqual(len(stub.requests), 2)
        for seen in (stub.requests, events, [first, second], stderr, failures):
            text = repr(seen)
            self.assertNotIn("plan:one", text)
            self.assertNotIn("plan:two", text)

    def test_a_question_is_put_as_an_event_and_the_picked_position_is_what_the_planner_is_told(self):
        stub, _, options = self.rig({"plan:ask": ASKING})
        session = self.session(trust_input_lines=True, on_question=lambda event: [[1]], **options)
        turn = session.prompt("plan:ask")
        session.close()
        self.assertEqual(turn.result["reply"], "asked")
        told = [
            json.dumps(message["content"])
            for body in stub.requests for message in json.loads(body)["messages"] if message["role"] == "tool"
        ]
        self.assertTrue(any("The user chose: Query" in one for one in told), told)
        self.assertFalse(any("The user chose: HTTP" in one for one in told), told)

    def test_a_prompt_behind_a_running_turn_returns_its_own_turn(self):
        stub, _, options = self.rig({"plan:slow": [{"say": "late", "hold": "slow"}], "plan:next": [{"say": "next answer"}]})
        session = self.session(trust_input_lines=True, **options)
        session.send("plan:slow")
        stub.reached("slow")
        write = session._process.write

        def writes_then_releases(line):
            written = write(line)
            stub.release("slow")
            return written

        # The slow turn is released only once the second prompt is on its way.
        session._process.write = writes_then_releases
        self.assertEqual(session.prompt("plan:next").result["reply"], "next answer")
        self.assertEqual(session.next_turn().result["reply"], "late")

    def test_a_refused_prompt_raises_its_reason_and_the_session_goes_on(self):
        _, _, options = self.rig({"plan:next": [{"say": "next answer"}]})
        session = self.session(trust_input_lines=True, **options)
        with self.assertRaises(InputRefusedError) as raised:
            session.prompt("")
        self.assertEqual((raised.exception.line, raised.exception.reason), (1, "bad_field"))
        self.assertEqual(session.prompt("plan:next").result["reply"], "next answer")

    def test_a_stop_ends_the_running_turn(self):
        stub, _, options = self.rig({"plan:slow": [{"say": "late", "hold": "slow"}]})
        session = self.session(trust_input_lines=True, **options)
        session.send("plan:slow")
        stub.reached("slow")
        session.stop()
        stopped = session.next_turn()
        self.assertFalse(stopped.result["ok"])
        self.assertNotEqual(stopped.result["reply"], "late")
        self.assertEqual(session.close().signal, None)
