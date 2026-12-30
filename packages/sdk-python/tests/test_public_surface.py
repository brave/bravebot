"""The exported names (SDK-2, SDK-6, SDK-9). An addition is a diff to these lists."""

import bravebot_sdk

from .support import TestCase


class PublicSurface(TestCase):
    def test_the_package_exports_exactly_these_names(self):
        self.assertEqual(
            sorted(bravebot_sdk.__all__),
            [
                "ArgumentError", "BravebotEvent", "CallEvent", "CallRecord", "ExitInfo", "InputRefusedError",
                "InputRefusedEvent", "Message", "ProcessError", "ProtocolError", "QuestionChoice",
                "QuestionEvent", "QuestionPrompt", "RefusalEvent", "RefusalRecord", "RunResult", "Session",
                "Tokens", "Turn", "UsageEvent", "is_event", "run", "start_session", "stream",
            ],
        )

    def test_a_session_has_no_method_that_approves_vouches_or_types_an_answer(self):
        self.assertEqual(
            sorted(name for name in dir(bravebot_sdk.Session) if not name.startswith("_")),
            ["answer", "close", "kill", "next_turn", "prompt", "send", "steer", "stop"],
        )
