"""The subprocess. Its output is read by threads and handled on the thread that calls ``read``."""

from __future__ import annotations

import codecs
import queue
import subprocess
import threading
from typing import Any, List, Mapping, Optional, Tuple

from .errors import ProcessError
from .lines import parse_line
from .shapes import ExitInfo, Message

_POLL = 0.05
_GRACE = 5.0


class Process:
    """``command`` with ``args``. Every callback runs inside ``read``, on the caller's thread."""

    def __init__(self, args: List[str], options: Mapping[str, Any]) -> None:
        self._command: str = options.get("command") or "bravebot"
        self._sink = options.get("on_stderr")
        self._abort = options.get("abort")
        self._stopped = False
        self._number = 0
        self._decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self._queue: "queue.Queue[Tuple[str, bytes]]" = queue.Queue()
        self.exit: Optional[ExitInfo] = None
        if self._abort is not None and self._abort.is_set():
            raise ProcessError(f"{self._command} was stopped")
        try:
            self._child = subprocess.Popen(
                [self._command, *args],
                cwd=options.get("cwd"),
                env=options.get("env"),
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE if self._sink else None,
            )
        except OSError as error:
            raise ProcessError(f"{self._command} could not be started") from error
        self._open = 0
        self._reader("out", self._child.stdout)
        if self._sink:
            self._reader("err", self._child.stderr)
        if self._abort is not None:
            threading.Thread(target=self._watch_abort, daemon=True).start()

    def _watch_abort(self) -> None:
        """Stops the child once ``abort`` is set, whether or not a call is reading."""
        while self._child.poll() is None:
            if self._abort.wait(_POLL):
                self._stopped = True
                self._terminate()
                return

    def _terminate(self) -> None:
        self._child.terminate()
        try:
            self._child.wait(_GRACE)
        except subprocess.TimeoutExpired:
            self._child.kill()
            self._child.wait()

    def has_exited(self) -> bool:
        """Whether the child is over, whether or not all it wrote has been read."""
        return self._child.poll() is not None

    def _reader(self, name: str, stream: Any) -> None:
        self._open += 1

        def pump() -> None:
            try:
                with stream:
                    # Lines of stdout end at `\n`; stderr is handed on as it arrives.
                    read = stream.readline if name == "out" else lambda: stream.read1(65536)
                    for chunk in iter(read, b""):
                        self._queue.put((name, chunk))
            finally:
                self._queue.put((name, b""))

        threading.Thread(target=pump, daemon=True).start()

    def write(self, line: str) -> bool:
        """Writes one line to stdin and says whether it could. Raises once ``abort`` is set."""
        if self._abort is not None and self._abort.is_set():
            raise ProcessError(f"{self._command} was stopped")
        stdin = self._child.stdin
        if stdin is None or stdin.closed:
            return False
        try:
            stdin.write(line.encode("utf-8") + b"\n")
            stdin.flush()
        except (OSError, ValueError):
            # The process ended. `read` is where the caller learns of it.
            return False
        return True

    def end_input(self) -> None:
        try:
            if self._child.stdin is not None:
                self._child.stdin.close()
        except OSError:
            pass

    def _stop_requested(self) -> bool:
        return self._stopped or (self._abort is not None and self._abort.is_set())

    def read(self) -> Optional[Message]:
        """The next line of stdout, or ``None`` once the process ended and all it wrote was read.

        Raises ``ProcessError`` when the process was stopped, ``ProtocolError`` for a line that is
        not the stream, and whatever ``on_stderr`` raised.
        """
        while True:
            if self._stop_requested():
                info = self.kill()
                raise ProcessError(f"{self._command} was stopped", info.code, info.signal)
            if self._open == 0:
                try:
                    self._child.wait(_POLL)
                except subprocess.TimeoutExpired:
                    continue
                self._ended()
                return None
            try:
                name, chunk = self._queue.get(timeout=_POLL)
            except queue.Empty:
                continue
            if name == "out":
                if not chunk:
                    self._open -= 1
                    continue
                self._number += 1
                return parse_line(chunk, self._number)
            if not chunk:
                self._open -= 1
            text = self._decoder.decode(chunk, not chunk)
            if text and self._sink:
                self._sink(text)

    def _ended(self) -> ExitInfo:
        status = self._child.returncode
        self.exit = ExitInfo(None, -status) if status < 0 else ExitInfo(status, None)
        self.end_input()
        return self.exit

    def kill(self) -> ExitInfo:
        """Stops the process and reaps it."""
        if self.exit is not None:
            return self.exit
        self._stopped = True
        self._terminate()
        return self._ended()
