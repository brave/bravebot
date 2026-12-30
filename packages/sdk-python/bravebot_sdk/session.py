"""A conversation over one ``bravebot --json-stream --input-format lines`` process (CLI-36)."""

from __future__ import annotations

import contextlib
import json
import threading
from collections import deque
from typing import Any, Deque, Iterator, List, Optional, Tuple

from .args import session_arguments
from .errors import ArgumentError, InputRefusedError, ProcessError
from .process import Process
from .shapes import BravebotEvent, ExitInfo, Turn


def _positions(value: Any) -> Optional[List[List[int]]]:
    """A plain copy of ``value`` when it is lists of integers, and ``None`` when it is not."""
    if not isinstance(value, (list, tuple)):
        return None
    copy: List[List[int]] = []
    for one in value:
        if not isinstance(one, (list, tuple)):
            return None
        positions = list(one)
        if not all(isinstance(at, int) and not isinstance(at, bool) for at in positions):
            return None
        copy.append([int(at) for at in positions])
    return copy


class Session:
    """One process and the conversation it carries. Turns run one after another.

    Output is read by threads as it arrives and held until a call takes it. It is handled, and every
    callback called, inside ``prompt``, ``next_turn`` and ``close``, on
    the thread that called it. One call reads at a time. ``send``, ``steer``, ``stop``, ``answer``
    and ``kill`` may be called from a callback or from another thread.

    The session decides nothing from what the process writes except the envelope: whether a line is
    an event or a result, a ``question`` event's ``id`` and number of questions, and an
    ``input_refused`` event's line number.
    """

    def __init__(self, **options: Any) -> None:
        args = session_arguments(options)
        self._options = options
        self._lock = threading.RLock()
        self._reading = threading.Lock()
        # The numbers of the lines sent that each make a turn and have neither ended nor been
        # refused, oldest first. Turns end in the order their lines were sent, and the refusal of a
        # line is written before anything a later line causes, so a result belongs to the first.
        self._pending: Deque[int] = deque()
        self._ended_turns: Deque[Turn] = deque()
        self._events: List[BravebotEvent] = []
        self._lines = 0
        self._input_closed = False
        self._exited_before_close = False
        self._over = False
        self._failure: Optional[BaseException] = None
        self._process = Process(args, options)

    def __enter__(self) -> "Session":
        return self

    def __exit__(self, kind: Any, value: Any, traceback: Any) -> None:
        if kind is None:
            self.close()
        else:
            self.kill()

    def _write(self, line: "dict[str, Any]") -> Optional[int]:
        with self._lock:
            if self._input_closed:
                raise ProcessError("the session is closed")
            if not self._process.write(json.dumps(line)):
                return None
            self._lines += 1
            return self._lines

    def _submit(self, kind: str, text: str) -> Optional[int]:
        if not isinstance(text, str):
            raise ArgumentError(f"the {kind} must be a string")
        with self._lock:
            number = self._write({"type": kind, "text": text})
            # A steer on a vouched channel may be taken by the running turn and make none of its own.
            if number is not None and (kind == "prompt" or self._options.get("trust_input_lines") is not True):
                self._pending.append(number)
            return number

    def send(self, text: str) -> None:
        """Starts a turn with ``text``. One sent while a turn runs waits and runs after it."""
        self._submit("prompt", text)

    def steer(self, text: str) -> None:
        """Delivers ``text`` to the running turn, with ``trust_input_lines``.

        Without it, or with no turn running, ``text`` runs as a turn of its own.
        """
        self._submit("steer", text)

    def stop(self) -> None:
        """Ends the turn that is running. Prompts waiting behind it still run."""
        self._write({"type": "stop"})

    def answer(self, id: int, choices: "List[List[int]]") -> None:
        """Answers a ``question`` event by position: one list for each question, ``[]`` declines it."""
        copied = _positions(choices)
        if copied is None or type(id) is not int:
            raise ArgumentError("an answer takes a question id and a list of lists of integers")
        self._write({"type": "answer", "id": id, "choices": copied})

    @contextlib.contextmanager
    def _reader(self) -> Iterator[None]:
        if not self._reading.acquire(blocking=False):
            raise RuntimeError("one call at a time reads a session")
        try:
            yield
        finally:
            self._reading.release()

    def _step(self) -> "Tuple[str, Any, Any]":
        """Reads one line and handles it. A failure stops the process and is kept."""
        try:
            message = self._process.read()
            if message is None:
                self._finish()
                return ("end", None, None)
            if message["type"] == "result":
                with self._lock:
                    owner = self._pending.popleft() if self._pending else None
                turn = Turn(self._events, message["result"])
                self._events = []
                return ("turn", owner, turn)
            return self._event(message["event"])
        except BaseException as error:
            self._over = True
            self._failure = error
            self._process.kill()
            raise

    def _event(self, event: BravebotEvent) -> "Tuple[str, Any, Any]":
        # Read before any callback gets the event: one that changes it must not change which
        # question is answered, how many lists a decline holds or which line was refused.
        kind = event["event"]
        number = event.get("id") if kind == "question" else None
        questions = event.get("questions") if kind == "question" else None
        count = len(questions) if isinstance(questions, list) else 0
        line = event.get("line") if kind == "input_refused" else None
        reason = str(event.get("reason")) if kind == "input_refused" else None
        if line is not None:
            with self._lock:
                if line in self._pending:
                    self._pending.remove(line)
        self._events.append(event)
        observe = self._options.get("on_event")
        if observe:
            observe(event)
        if kind == "question":
            self._questioned(event, number, count)
        return ("refused", line, reason) if kind == "input_refused" else ("event", None, None)

    def _questioned(self, event: BravebotEvent, number: Any, count: int) -> None:
        handler = self._options.get("on_question")
        if not handler:
            return

        def report(error: Exception) -> None:
            # The failure callback is an observer: one that raises changes nothing.
            observe = self._options.get("on_error")
            if observe:
                with contextlib.suppress(Exception):
                    observe(error)

        # A handler that fails, or returns something that is not positions, declines each question.
        try:
            choices = _positions(handler(event))
            if choices is None:
                report(ArgumentError("on_question must return a list of lists of integers"))
        except Exception as error:
            choices = None
            report(error)
        if choices is None:
            choices = [[] for _ in range(count)]
        if not self._input_closed:
            try:
                self.answer(number, choices)
            except Exception as error:
                report(error)

    def _finish(self) -> None:
        info = self._process.exit
        assert info is not None
        self._over = True
        if not self._input_closed or self._exited_before_close:
            self._failure = ProcessError("bravebot ended while the session was open", info.code, info.signal)
        elif info.signal is not None:
            # A signal is not the process's own status: the turns still to end did not.
            self._failure = ProcessError("bravebot was ended by a signal while the session closed", info.code, info.signal)

    def next_turn(self) -> Optional[Turn]:
        """The next turn to end, or ``None`` once the session is closed and every turn has been read."""
        with self._reader():
            while True:
                if self._ended_turns:
                    return self._ended_turns.popleft()
                if self._failure is not None:
                    raise self._failure
                if self._over:
                    return None
                kind, _, value = self._step()
                if kind == "turn":
                    self._ended_turns.append(value)

    def prompt(self, text: str) -> Turn:
        """Sends ``text`` and returns the turn it makes.

        Turns of lines sent before it are kept for ``next_turn``. With ``trust_input_lines``, a
        steer the running turn did not take makes a turn of its own, which cannot be told from a
        prompt's: ``prompt`` returns it when it ends first.

        Raises ``InputRefusedError``, and leaves the session usable, when the line is not taken.
        """
        with self._reader():
            if self._failure is not None:
                raise self._failure
            number = self._submit("prompt", text)
            while not self._over:
                kind, which, value = self._step()
                if kind == "turn":
                    if number is not None and which == number:
                        return value
                    self._ended_turns.append(value)
                elif kind == "refused" and number is not None and which == number:
                    raise InputRefusedError(which, value)
            raise self._failure or ProcessError("the session ended before the turn did")

    def close(self) -> Optional[ExitInfo]:
        """Closes stdin, reads what is left, and returns how the process ended.

        The turns that ended are kept for ``next_turn``. Called while another call is reading (from
        a callback, say) it only closes stdin and returns ``None``.
        """
        with self._lock:
            if not self._input_closed:
                # Asked before stdin closes: an end nobody has read yet was not this close's doing.
                self._exited_before_close = self._process.has_exited()
                self._input_closed = True
                self._process.end_input()
        if not self._reading.acquire(blocking=False):
            return None
        try:
            while not self._over:
                kind, _, value = self._step()
                if kind == "turn":
                    self._ended_turns.append(value)
            return self._process.exit
        finally:
            self._reading.release()

    def kill(self) -> ExitInfo:
        """Stops the process without waiting for its turns."""
        # No lock before the process is gone: a write that is blocked on a full pipe holds it.
        self._input_closed = True
        if not self._over and self._failure is None:
            self._failure = ProcessError("bravebot was stopped")
            self._over = True
        return self._process.kill()


def start_session(**options: Any) -> Session:
    """Starts a session. Raises ``ArgumentError``, and starts nothing, for an option not offered."""
    return Session(**options)
