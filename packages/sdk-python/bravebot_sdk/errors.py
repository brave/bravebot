"""The errors the library raises."""

from __future__ import annotations

from typing import Optional


class ArgumentError(ValueError):
    """An option or argument the library refuses to turn into a command line or a line."""


class ProtocolError(Exception):
    """A line on stdout that is not one of the objects the event stream writes.

    The message names the line by its number and never repeats the line.
    """


class InputRefusedError(Exception):
    """The command line did not take a line the session sent (an ``input_refused`` event).

    ``line`` is the number of the line among those sent, and ``reason`` is the fixed word of CLI-36.
    """

    def __init__(self, line: int, reason: str) -> None:
        super().__init__(f"the command line did not take line {line}")
        self.line = line
        self.reason = reason


class ProcessError(Exception):
    """bravebot could not be started, was stopped, or ended before it wrote what was asked of it."""

    def __init__(self, message: str, code: Optional[int] = None, signal: Optional[int] = None) -> None:
        super().__init__(message)
        self.code = code
        self.signal = signal
