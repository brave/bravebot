"""The shapes of what ``bravebot --json-stream`` writes (CLI-12, CLI-24 and CLI-36).

At run time each is the dictionary the command line wrote, with any field or event kind this
version does not know kept. Every string is data: ``reply``, ``message``, ``target``, ``reason``
and the words of a question can hold text from outside the run, so a program does not treat them as
instructions.
"""

from __future__ import annotations

from typing import Any, Dict, List, NamedTuple, Optional, TypedDict


class Tokens(TypedDict):
    total: int
    output: int
    context: int
    cache_read: int
    cache_written: int


class CallRecord(TypedDict):
    tool: str
    target: str
    refused: bool


class RefusalRecord(TypedDict):
    """``gate`` and ``principle`` are fixed names a program may branch on. ``reason`` is prose."""

    gate: str
    principle: str
    reason: str


class RunResult(TypedDict):
    """The result object of CLI-12."""

    schema: int
    ok: bool
    status: int
    reason: str
    identifier: Optional[str]
    message: Optional[str]
    reply: str
    silent: bool
    model: str
    agent: Optional[str]
    session: Optional[str]
    steps: int
    tokens: Tokens
    calls: List[CallRecord]
    refusals: List[RefusalRecord]
    notices: List[str]
    structured: Any


class CallEvent(TypedDict):
    schema: int
    event: str
    tool: str
    target: str
    refused: bool


class RefusalEvent(TypedDict):
    schema: int
    event: str
    gate: str
    principle: str
    reason: str


class UsageEvent(TypedDict):
    schema: int
    event: str
    tokens: Tokens


class QuestionChoice(TypedDict):
    label: str
    detail: Optional[str]


class QuestionPrompt(TypedDict):
    header: str
    question: str
    choices: List[QuestionChoice]
    multiple: bool


class QuestionEvent(TypedDict):
    """The planner asked. An answer names positions among ``choices``, one list for each question."""

    schema: int
    event: str
    id: int
    questions: List[QuestionPrompt]


class InputRefusedEvent(TypedDict):
    schema: int
    event: str
    line: int
    reason: str


#: Any event, known or not. ``event["event"]`` names its kind.
BravebotEvent = Dict[str, Any]

#: ``{"type": "event", "event": ...}`` or ``{"type": "result", "result": ...}``.
Message = Dict[str, Any]


class Turn(NamedTuple):
    """The events of one run or turn and the result object that closed it."""

    events: List[BravebotEvent]
    result: RunResult


class ExitInfo(NamedTuple):
    """How the process ended: its exit status, or the number of the signal that ended it."""

    code: Optional[int]
    signal: Optional[int]
