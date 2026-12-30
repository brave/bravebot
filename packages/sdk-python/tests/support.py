"""What the tests share: a deadline, and a launcher for the stand-in command line."""

import faulthandler
import json
import os
import shutil
import sys
import tempfile
import time
import unittest
from pathlib import Path

FAKE = Path(__file__).resolve().parent / "fake_bravebot.py"


class TestCase(unittest.TestCase):
    """A test that hangs ends the run with a traceback instead of holding the job."""

    def setUp(self):
        faulthandler.dump_traceback_later(60, exit=True)
        self.addCleanup(faulthandler.cancel_dump_traceback_later)


class Fake:
    """A ``bravebot`` in a directory of its own that runs one scenario of ``fake_bravebot.py``."""

    def __init__(self, test, scenario):
        if os.name == "nt":
            test.skipTest("the stand-in is started by its first line, which Windows does not read")
        self.root = Path(tempfile.mkdtemp(prefix="sdk-python-"))
        test.addCleanup(shutil.rmtree, self.root, True)
        self.command = str(self.root / "bravebot")
        Path(self.command).write_text(
            f"#!{sys.executable}\nimport runpy\nrunpy.run_path({str(FAKE)!r}, run_name='__main__')\n",
            encoding="utf-8",
        )
        os.chmod(self.command, 0o755)
        self.env = dict(
            os.environ,
            FAKE_SCENARIO=scenario,
            FAKE_ARGV_FILE=str(self.root / "argv"),
            FAKE_STDIN_FILE=str(self.root / "stdin"),
            FAKE_PID_FILE=str(self.root / "pid"),
        )
        self.options = {"command": self.command, "env": self.env}

    def argv(self):
        return json.loads((self.root / "argv").read_text(encoding="utf-8"))

    def stdin(self):
        path = self.root / "stdin"
        if not path.exists():
            return []
        return [json.loads(line) for line in path.read_bytes().decode("utf-8").split("\n") if line]

    def ends(self, within=10):
        """Waits for the stand-in to be gone, and says whether it went in time."""
        deadline = time.monotonic() + within
        while self.running():
            if time.monotonic() > deadline:
                return False
            time.sleep(0.01)
        return True

    def running(self):
        """Whether the stand-in that started last is still a process."""
        try:
            os.kill(int((self.root / "pid").read_text(encoding="utf-8")), 0)
        except ProcessLookupError:
            return False
        return True
