"""Reading one line of stdout."""

from __future__ import annotations

import json
from typing import Any

from .errors import ProtocolError
from .shapes import BravebotEvent, Message


def is_event(event: BravebotEvent, kind: str) -> bool:
    """Whether ``event`` is the event named ``kind``."""
    return event.get("event") == kind


def _refuse_constant(_: str) -> Any:
    raise ValueError("not JSON")


def parse_line(line: bytes, number: int) -> Message:
    """Reads one line, which ends at ``\\n`` only, so U+2028 inside a string does not split it.

    An object with an ``event`` field is an event and one without is the result object (CLI-24). The
    library reads only the envelope: ``event``, and ``ok`` and ``status`` of the result.
    """
    text = line.decode("utf-8", errors="replace").rstrip("\r\n")
    try:
        value = json.loads(text, parse_constant=_refuse_constant)
        parsed = True
    except (ValueError, RecursionError):
        parsed = False
    # Raised outside the `except`, so the error carries no context that holds the line.
    if not parsed:
        raise ProtocolError(f"line {number} of the output is not JSON")
    if not isinstance(value, dict):
        raise ProtocolError(f"line {number} of the output is not an object")
    if "event" in value:
        if not isinstance(value["event"], str):
            raise ProtocolError(f"line {number} of the output has an event that is not a name")
        return {"type": "event", "event": value}
    if type(value.get("ok")) is not bool or type(value.get("status")) not in (int, float):
        raise ProtocolError(f"line {number} of the output is neither an event nor a result")
    return {"type": "result", "result": value}
