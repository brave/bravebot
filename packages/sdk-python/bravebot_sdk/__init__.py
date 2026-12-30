"""Run the ``bravebot`` command line from a Python program (docs/specs/sdk.md)."""

from .errors import ArgumentError, InputRefusedError, ProcessError, ProtocolError
from .lines import is_event
from .run import run, stream
from .session import Session, start_session
from .shapes import (
    BravebotEvent,
    CallEvent,
    CallRecord,
    ExitInfo,
    InputRefusedEvent,
    Message,
    QuestionChoice,
    QuestionEvent,
    QuestionPrompt,
    RefusalEvent,
    RefusalRecord,
    RunResult,
    Tokens,
    Turn,
    UsageEvent,
)

__all__ = [
    "ArgumentError",
    "BravebotEvent",
    "CallEvent",
    "CallRecord",
    "ExitInfo",
    "InputRefusedError",
    "InputRefusedEvent",
    "Message",
    "ProcessError",
    "ProtocolError",
    "QuestionChoice",
    "QuestionEvent",
    "QuestionPrompt",
    "RefusalEvent",
    "RefusalRecord",
    "RunResult",
    "Session",
    "Tokens",
    "Turn",
    "UsageEvent",
    "is_event",
    "run",
    "start_session",
    "stream",
]
