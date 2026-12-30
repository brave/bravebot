"""Sessions against the stand-in (SDK-4, SDK-6, SDK-8)."""

import signal
import threading

from bravebot_sdk import ArgumentError, InputRefusedError, ProcessError, ProtocolError, start_session

from .support import Fake, TestCase


class Sessions(TestCase):
    def open(self, scenario="lines", **options):
        fake = Fake(self, scenario)
        session = start_session(**fake.options, **options)
        self.addCleanup(session.kill)
        return fake, session

    def test_two_prompts_give_two_results_and_closing_ends_the_process(self):
        fake, session = self.open()
        self.assertEqual(session.prompt("hello").result["reply"], "Reply 1 to: hello")
        self.assertEqual(session.prompt("again").result["reply"], "Reply 2 to: again")
        self.assertEqual(session.close(), (0, None))
        self.assertIsNone(session.next_turn())
        self.assertEqual(fake.argv(), ["--json-stream", "--input-format", "lines"])
        self.assertEqual(fake.stdin(), [{"type": "prompt", "text": "hello"}, {"type": "prompt", "text": "again"}])

    def test_the_flag_that_vouches_for_the_lines_is_passed_only_when_asked_for(self):
        fake, session = self.open(trust_input_lines=True)
        session.prompt("hello")
        self.assertEqual(fake.argv(), ["--json-stream", "--input-format", "lines", "--trust-input-lines"])

    def test_a_prompt_with_quotes_newlines_and_u2028_is_one_line(self):
        fake, session = self.open()
        text = 'say "hi"\nthen {"type":"stop"}\u2028 \u2713'
        self.assertEqual(session.prompt(text).result["reply"], f"Reply 1 to: {text}")
        self.assertEqual(fake.stdin(), [{"type": "prompt", "text": text}])

    def test_a_question_is_answered_with_the_positions_the_handler_returns(self):
        asked = []

        def handler(event):
            asked.append(event["questions"][0]["choices"][1]["label"])
            return [[1], []]

        fake, session = self.open(on_question=handler)
        turn = session.prompt("ASK which cache")
        self.assertEqual(asked, ["Query"])
        self.assertEqual(turn.result["reply"], "answered [[1], []]")
        self.assertEqual([event["event"] for event in turn.events], ["question"])
        self.assertEqual(fake.stdin()[1], {"type": "answer", "id": 1, "choices": [[1], []]})

    def test_a_handler_that_fails_or_returns_no_positions_declines_every_question(self):
        def raises(event):
            raise RuntimeError("handler failed")

        def changes_the_event_then_raises(event):
            event["id"] = 99
            event["questions"].clear()
            raise RuntimeError("handler failed")

        def observer(error):
            failures.append(error)
            raise RuntimeError("the observer failed too")

        for handler in (
            raises, changes_the_event_then_raises, lambda e: ["HTTP"], lambda e: [["1"]], lambda e: [[1.5]],
            lambda e: [[True]], lambda e: None,
        ):
            failures = []
            fake, session = self.open(on_question=handler, on_error=observer)
            self.assertEqual(session.prompt("ASK x").result["reply"], "answered [[], []]")
            self.assertEqual(len(failures), 1)
            self.assertEqual(fake.stdin()[1], {"type": "answer", "id": 1, "choices": [[], []]})

    def test_without_a_handler_the_library_answers_nothing(self):
        def stops_at_the_question(event):
            if event["event"] == "question":
                session.stop()

        fake, session = self.open(on_event=stops_at_the_question)
        self.assertEqual(session.prompt("ASK x").result["reason"], "stopped")
        # The stand-in has read everything written once it has ended.
        session.close()
        self.assertEqual(fake.stdin(), [{"type": "prompt", "text": "ASK x"}, {"type": "stop"}])

    def test_answer_stop_and_steer_are_the_lines_of_cli_36(self):
        fake, session = self.open()
        session.send("ASK first")
        session.answer(1, [[0], [0, 1]])
        self.assertEqual(session.next_turn().result["reply"], "answered [[0], [0, 1]]")
        session.answer(99, [[0]])
        session.send("HOLD")
        session.steer("think harder")
        session.stop()
        stopped = session.next_turn()
        self.assertEqual(stopped.result["reason"], "stopped")
        refusals = [event for event in stopped.events if event["event"] == "input_refused"]
        self.assertEqual([event["reason"] for event in refusals], ["no_such_question"])
        session.close()
        self.assertEqual(
            fake.stdin(),
            [
                {"type": "prompt", "text": "ASK first"},
                {"type": "answer", "id": 1, "choices": [[0], [0, 1]]},
                {"type": "answer", "id": 99, "choices": [[0]]},
                {"type": "prompt", "text": "HOLD"},
                {"type": "steer", "text": "think harder"},
                {"type": "stop"},
            ],
        )

    def test_a_refused_prompt_raises_its_reason_and_the_session_goes_on(self):
        _, session = self.open()
        with self.assertRaises(InputRefusedError) as raised:
            session.prompt("")
        self.assertEqual((raised.exception.line, raised.exception.reason), (1, "bad_field"))
        self.assertEqual(session.prompt("hello").result["reply"], "Reply 1 to: hello")

    def test_a_prompt_returns_its_own_turn_and_keeps_the_earlier_ones(self):
        _, session = self.open()
        session.send("a")
        session.steer("b")
        self.assertEqual(session.prompt("c").result["reply"], "Reply 3 to: c")
        self.assertEqual(session.next_turn().result["reply"], "Reply 1 to: a")
        self.assertEqual(session.next_turn().result["reply"], "Reply 2 to: b")

    def test_a_refused_prompt_leaves_an_earlier_turn_for_next_turn(self):
        _, session = self.open()
        session.send("earlier")
        with self.assertRaises(InputRefusedError):
            session.prompt("")
        self.assertEqual(session.next_turn().result["reply"], "Reply 1 to: earlier")

    def test_an_answer_that_is_not_positions_and_text_that_is_not_a_string_write_nothing(self):
        fake, session = self.open()
        for bad in (["x"], [["1"]], [[1.5]], "words", None):
            with self.subTest(bad=bad), self.assertRaises(ArgumentError):
                session.answer(3, bad)
        for bad_id in (True, "1", 1.0, None):
            with self.subTest(id=bad_id), self.assertRaises(ArgumentError):
                session.answer(bad_id, [[0]])
        with self.assertRaises(ArgumentError):
            session.send(5)
        with self.assertRaises(ArgumentError):
            session.steer(None)
        session.close()
        with self.assertRaisesRegex(ProcessError, "closed"):
            session.send("late")
        self.assertEqual(fake.stdin(), [])

    def test_a_call_from_a_callback_cannot_read_the_session_again(self):
        refused, closed = [], []

        def handler(event):
            for reads in (session.next_turn, lambda: session.prompt("nested")):
                try:
                    reads()
                except RuntimeError as error:
                    refused.append(error)
            return [[0], []]

        def observes(event):
            if event["event"] == "input_refused":
                closed.append(session.close())

        fake, session = self.open(on_question=handler, on_event=observes)
        session.prompt("ASK x")
        self.assertEqual(len(refused), 2)
        self.assertNotIn({"type": "prompt", "text": "nested"}, fake.stdin())
        session.send("")
        self.assertIsNone(session.next_turn())
        self.assertEqual(closed, [None])

    def test_a_callback_that_raises_fails_the_session_and_stops_the_process(self):
        failure = RuntimeError("the observer failed")

        def raises(event):
            raise failure

        fake, session = self.open("hang", on_event=raises)
        for _ in range(2):
            with self.assertRaises(RuntimeError) as raised:
                session.next_turn()
            self.assertIs(raised.exception, failure)
        self.assertFalse(fake.running())

    def test_a_process_that_ends_while_the_session_is_open_raises(self):
        _, session = self.open("no-result")
        with self.assertRaisesRegex(ProcessError, "while the session was open"):
            session.next_turn()

    def test_a_process_that_ended_before_close_raises_though_its_end_was_not_read(self):
        fake, session = self.open("no-result")
        session._process._child.wait(30)
        session.close()
        with self.assertRaisesRegex(ProcessError, "while the session was open"):
            session.next_turn()

    def test_abort_stops_the_process_while_no_call_is_reading(self):
        abort = threading.Event()
        fake, session = self.open(abort=abort)
        session.prompt("hello")
        abort.set()
        self.assertTrue(fake.ends())
        with self.assertRaisesRegex(ProcessError, "was stopped"):
            session.send("late")
        self.assertEqual(fake.stdin(), [{"type": "prompt", "text": "hello"}])
        with self.assertRaisesRegex(ProcessError, "was stopped"):
            session.next_turn()

    def test_output_that_ends_in_the_middle_of_a_line_raises(self):
        _, session = self.open("half-line")
        with self.assertRaises(ProtocolError):
            session.next_turn()

    def test_a_signal_while_the_session_drains_fails_the_next_turn(self):
        _, session = self.open("signal-on-close")
        self.assertEqual(session.close().signal, 15)
        with self.assertRaisesRegex(ProcessError, "by a signal") as raised:
            session.next_turn()
        self.assertEqual(raised.exception.signal, 15)

    def test_kill_stops_a_turn_that_is_running_from_another_thread(self):
        seen = threading.Event()
        fake, session = self.open("hang", on_event=lambda event: seen.set())
        killer = threading.Thread(target=lambda: seen.wait(30) and session.kill())
        killer.start()
        with self.assertRaisesRegex(ProcessError, "was stopped"):
            session.next_turn()
        killer.join()
        self.assertFalse(fake.running())

    def test_leaving_a_with_block_closes_or_kills(self):
        fake = Fake(self, "lines")
        with start_session(**fake.options) as session:
            session.prompt("hello")
        self.assertFalse(fake.running())
        held = Fake(self, "lines")
        with self.assertRaisesRegex(KeyError, "mine"):
            with start_session(**held.options) as session:
                session.prompt("hello")
                session.send("HOLD")
                raise KeyError("mine")
        self.assertFalse(held.running())
        # The recorded end: a close would have left status 0.
        self.assertEqual(session.kill(), (None, signal.SIGTERM))

    def test_a_steer_the_running_turn_takes_makes_no_turn_of_its_own(self):
        fake, session = self.open(trust_input_lines=True)
        session.send("HOLD")
        session.steer("think harder")
        session.stop()
        self.assertEqual(session.next_turn().result["reason"], "stopped")
        self.assertEqual(session.prompt("next").result["reply"], "Reply 1 to: next")
        self.assertEqual([line["type"] for line in fake.stdin()], ["prompt", "steer", "stop", "prompt"])
