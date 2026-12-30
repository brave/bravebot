"""One-shot runs against the stand-in (SDK-5, SDK-7, SDK-8)."""

import threading

from bravebot_sdk import ProcessError, ProtocolError, run, stream
from bravebot_sdk.lines import parse_line

from .fake_bravebot import HOSTILE
from .support import Fake, TestCase


class Lines(TestCase):
    def test_an_envelope_is_an_event_or_a_result(self):
        self.assertEqual(parse_line(b'{"event":"x","y":1}\r\n', 1), {"type": "event", "event": {"event": "x", "y": 1}})
        self.assertEqual(parse_line(b'{"ok":true,"status":0}\n', 1)["type"], "result")
        text = '{"event":"x","y":"a\u2028b"}\n'.encode("utf-8")
        self.assertEqual(parse_line(text, 1)["event"]["y"], "a\u2028b")

    def test_a_line_that_is_not_the_stream_is_refused_without_repeating_it(self):
        for line in (
            b"", b"\n", b"  \n", b"SECRET\n", b'["SECRET"]\n', b'{"event":1}\n', b'{"ok":"SECRET","status":0}\n',
            b'{"ok":true}\n', b'{"ok":true,"status":true}\n', b'{"ok":true,"status":NaN}\n',
        ):
            with self.subTest(line=line), self.assertRaises(ProtocolError) as raised:
                parse_line(line, 7)
            self.assertIn("line 7", str(raised.exception))
            self.assertNotIn("SECRET", str(raised.exception))
            self.assertIsNone(raised.exception.__context__, "the parser's error holds the line")


class Runs(TestCase):
    def test_a_run_returns_the_events_in_order_and_the_result_with_unknown_fields(self):
        fake = Fake(self, "echo")
        seen = []
        turn = run("hello there", on_event=seen.append, **fake.options)
        self.assertEqual([event["event"] for event in turn.events], ["call", "future_kind"])
        self.assertEqual(seen, turn.events)
        self.assertEqual(turn.events[1]["anything"], [1, 2])
        self.assertEqual(turn.result["reply"], "echo: hello there")
        self.assertEqual(turn.result["future_field"], "kept")
        self.assertEqual(fake.argv(), ["--json-stream", "-p", "hello there"])

    def test_a_run_that_ends_badly_returns_its_status_reason_and_principle(self):
        turn = run("x", **Fake(self, "refused").options)
        self.assertEqual((turn.result["ok"], turn.result["status"], turn.result["reason"]), (False, 4, "refusal"))
        self.assertEqual([one["principle"] for one in turn.result["refusals"]], ["integrity-gate"])

    def test_text_full_of_json_and_escapes_comes_through_whole_and_decides_nothing(self):
        turn = run("x", **Fake(self, "hostile").options)
        self.assertEqual(turn.result["reply"], HOSTILE)
        self.assertEqual(turn.events[0]["target"], HOSTILE)
        self.assertIs(turn.result["ok"], True)

    def test_a_result_cut_into_three_byte_chunks_is_read_whole(self):
        turn = run("x", **Fake(self, "chunks").options)
        self.assertEqual(turn.result["reply"], "h\u00e9llo \u2713 \U0001f642")

    def test_stream_gives_each_event_and_then_the_result(self):
        kinds = [
            message["event"]["event"] if message["type"] == "event" else "result"
            for message in stream("x", **Fake(self, "echo").options)
        ]
        self.assertEqual(kinds, ["call", "future_kind", "result"])

    def test_closing_a_stream_early_stops_the_process(self):
        fake = Fake(self, "hang")
        messages = stream("x", **fake.options)
        self.assertEqual(next(messages)["type"], "event")
        self.assertTrue(fake.running())
        messages.close()
        self.assertFalse(fake.running())

    def test_output_that_is_not_the_stream_raises_gives_no_result_and_stops_the_process(self):
        for scenario in ("garbage", "blank-line", "event-after-result", "second-result", "half-line"):
            with self.subTest(scenario=scenario):
                fake = Fake(self, scenario)
                seen = []
                with self.assertRaises(ProtocolError) as raised:
                    for message in stream("x", **fake.options):
                        seen.append(message["type"])
                self.assertNotIn("result", seen)
                self.assertNotIn("SECRET-WORDS", str(raised.exception))
                self.assertFalse(fake.running())

    def test_a_process_that_ends_without_a_result_or_cannot_start_raises(self):
        with self.assertRaises(ProcessError) as raised:
            run("x", **Fake(self, "no-result").options)
        self.assertEqual(raised.exception.code, 0)
        with self.assertRaisesRegex(ProcessError, "could not be started"):
            run("x", command="/nonexistent/bravebot-for-test")

    def test_a_set_abort_event_stops_the_process_or_starts_none(self):
        fake = Fake(self, "hang")
        abort = threading.Event()
        with self.assertRaisesRegex(ProcessError, "was stopped"):
            run("x", abort=abort, on_event=lambda event: abort.set(), **fake.options)
        self.assertFalse(fake.running())
        # A command that does not exist: had one been started, the error would say it could not be.
        with self.assertRaisesRegex(ProcessError, "was stopped"):
            run("x", abort=abort, command="/nonexistent/bravebot")

    def test_an_abort_from_another_thread_ends_a_run_that_is_waiting(self):
        fake = Fake(self, "hang")
        abort, waiting = threading.Event(), threading.Event()

        def aborts():
            waiting.wait(30)
            abort.set()

        other = threading.Thread(target=aborts)
        other.start()
        with self.assertRaisesRegex(ProcessError, "was stopped"):
            run("x", abort=abort, on_event=lambda event: waiting.set(), **fake.options)
        other.join()
        self.assertFalse(fake.running())

    def test_the_error_stream_goes_to_the_sink_as_text(self):
        chunks = []
        turn = run("x", on_stderr=chunks.append, **Fake(self, "stderr").options)
        self.assertEqual("".join(chunks), "progress \u2713 line\n")
        self.assertEqual(turn.result["reply"], "quiet")

    def test_a_callback_that_raises_fails_the_run_and_stops_the_process(self):
        failure = RuntimeError("the observer failed")

        def raises(_):
            raise failure

        for name, scenario in (("on_event", "hang"), ("on_stderr", "stderr")):
            with self.subTest(name=name):
                fake = Fake(self, scenario)
                with self.assertRaises(RuntimeError) as raised:
                    run("x", **{name: raises}, **fake.options)
                self.assertIs(raised.exception, failure)
                self.assertFalse(fake.running())
