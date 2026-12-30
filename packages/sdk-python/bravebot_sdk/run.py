"""One-shot runs."""

from __future__ import annotations

from typing import Any, Iterator, List, Mapping

from .args import run_arguments
from .errors import ProcessError, ProtocolError
from .process import Process
from .shapes import Message, Turn


def _messages(args: List[str], options: Mapping[str, Any]) -> Iterator[Message]:
    process = Process(args, options)
    try:
        # A one-shot run has nothing to send, so stdin is closed at once and nothing waits on it.
        process.end_input()
        observe = options.get("on_event")
        result = None
        while True:
            message = process.read()
            if message is None:
                break
            if result is not None:
                raise ProtocolError("bravebot wrote a line after the result object")
            if message["type"] == "result":
                # Given only once the output has ended as a whole stream.
                result = message
                continue
            if observe:
                observe(message["event"])
            yield message
        if result is None:
            info = process.exit
            assert info is not None
            raise ProcessError("bravebot ended without writing a result object", info.code, info.signal)
        yield result
    finally:
        process.kill()


def stream(prompt: str, **options: Any) -> Iterator[Message]:
    """Like ``run``, but gives each event as it is written and then the result object.

    The process starts at the first ``next``. Closing the iterator stops it.
    """
    return _messages(run_arguments(prompt, options), options)


def run(prompt: str, **options: Any) -> Turn:
    """Runs ``bravebot --json-stream -p <prompt>`` once and returns its events and result object.

    A run that ended badly still returns: ``result["ok"]``, ``["status"]``, ``["reason"]`` and
    ``["refusals"][n]["principle"]`` say how. It raises only when there is no result to give.
    """
    # `stream` gives the events and then exactly one result, or raises.
    *events, last = stream(prompt, **options)
    return Turn([message["event"] for message in events], last["result"])
