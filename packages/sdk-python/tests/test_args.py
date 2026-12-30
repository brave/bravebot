"""The closed option list and the command lines it becomes (SDK-1, SDK-2, SDK-3, SDK-11)."""

import os

import bravebot_sdk
from bravebot_sdk import ArgumentError
from bravebot_sdk.args import RUN_OPTION_NAMES, SESSION_OPTION_NAMES, run_arguments, session_arguments

from .support import TestCase

EVERY = {
    "model": "m", "effort": "high", "output_schema": "s.json", "answer_shapes": {"a": "x.json", "b": "y.json"},
    "max_rounds": 2, "max_tokens": 3, "tools": ["read_file", "search"], "no_shell": True,
    "system_prompt": "be brief", "incognito": True, "resume": "abc",
}

FLAGS = [
    "--model", "m", "--effort", "high", "--output-schema", "s.json", "--answer-shape", "a=x.json",
    "--answer-shape", "b=y.json", "--max-rounds", "2", "--max-tokens", "3", "--tools", "read_file,search",
    "--no-shell", "--system-prompt", "be brief", "--incognito", "--resume", "abc",
]


class Arguments(TestCase):
    def test_a_run_and_a_session_become_exactly_these_command_lines(self):
        self.assertEqual(run_arguments("hi", {}), ["--json-stream", "-p", "hi"])
        self.assertEqual(run_arguments("hi", EVERY), ["--json-stream", *FLAGS, "-p", "hi"])
        self.assertEqual(session_arguments({}), ["--json-stream", "--input-format", "lines"])
        self.assertEqual(
            session_arguments(dict(EVERY, trust_input_lines=True)),
            ["--json-stream", "--input-format", "lines", "--trust-input-lines", *FLAGS],
        )
        self.assertEqual(session_arguments({"trust_input_lines": False, "model": None}), ["--json-stream", "--input-format", "lines"])

    def test_a_name_that_is_not_utf8_reaches_the_command_line_as_its_own_bytes(self):
        raw, lookalike = os.fsdecode(b"s-\xff.json"), "s-\ufffd.json"
        given = [
            run_arguments("hi", {"output_schema": name, "answer_shapes": {"a": name}}) for name in (raw, lookalike)
        ]
        self.assertEqual([os.fsencode(args[2]) for args in given], [b"s-\xff.json", b"s-\xef\xbf\xbd.json"])
        self.assertEqual([os.fsencode(args[4]) for args in given], [b"a=s-\xff.json", b"a=s-\xef\xbf\xbd.json"])

    def test_the_option_list_is_exactly_this(self):
        run = {
            "abort", "answer_shapes", "command", "cwd", "effort", "env", "incognito", "max_rounds",
            "max_tokens", "model", "no_shell", "on_event", "on_stderr", "output_schema", "resume",
            "system_prompt", "tools",
        }
        self.assertEqual(RUN_OPTION_NAMES, run)
        self.assertEqual(SESSION_OPTION_NAMES, run | {"on_error", "on_question", "trust_input_lines"})

    def test_an_option_that_is_not_listed_is_refused_under_any_spelling(self):
        for name in (
            "dangerously_skip_permissions", "accept_edits", "auto", "trust_workspace", "add_dir", "settings",
            "approve_input_lines", "trustInputLines", "extra_args", "flags", "on_permission",
        ):
            for call in (bravebot_sdk.run, bravebot_sdk.stream):
                with self.assertRaisesRegex(ArgumentError, "not an option"):
                    call("hi", command="/nonexistent/bravebot", **{name: True})
            with self.assertRaisesRegex(ArgumentError, "not an option"):
                bravebot_sdk.start_session(command="/nonexistent/bravebot", **{name: True})

    def test_a_session_only_option_is_refused_by_a_run(self):
        for name in ("trust_input_lines", "on_question", "on_error"):
            with self.assertRaises(ArgumentError):
                run_arguments("hi", {name: True})

    def test_a_value_that_is_not_acceptable_is_refused_before_anything_starts(self):
        bad = [
            {"model": "--dangerously-skip-permissions"}, {"model": ""}, {"model": " "}, {"model": 5},
            {"cwd": "-x"}, {"command": "-x"}, {"resume": "a\0b"}, {"max_rounds": 0}, {"max_rounds": True},
            {"max_tokens": 1.5}, {"tools": []}, {"tools": "read_file"}, {"tools": ["a,b"]}, {"tools": ["-x"]},
            {"answer_shapes": {}}, {"answer_shapes": ["a"]}, {"answer_shapes": {"a=b": "x"}},
            {"answer_shapes": {"a": "-x"}}, {"answer_shapes": {"-a": "x"}}, {"no_shell": "yes"},
            {"incognito": 1},
        ]
        for options in bad:
            with self.subTest(options=options), self.assertRaises(ArgumentError):
                bravebot_sdk.run("hi", **{"command": "/nonexistent/bravebot", **options})
        for prompt in ("--trust-workspace", "-p", "", 5):
            with self.subTest(prompt=prompt), self.assertRaises(ArgumentError):
                bravebot_sdk.run(prompt, command="/nonexistent/bravebot")
        with self.assertRaises(ArgumentError):
            bravebot_sdk.start_session(command="/nonexistent/bravebot", trust_input_lines="no")

    def test_a_callback_that_is_async_or_not_callable_is_refused(self):
        async def handler(event):
            return []

        class Handler:
            async def __call__(self, event):
                return []

        for name in ("on_event", "on_stderr", "on_question", "on_error"):
            for value in (handler, Handler(), 5):
                with self.subTest(name=name, value=value), self.assertRaises(ArgumentError):
                    session_arguments({name: value})
