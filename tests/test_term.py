"""claudev end to end on Linux and macOS, with a stand-in for Claude that records what gets typed."""
import os
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

import terminals

HERE = Path(__file__).resolve().parent.parent
FAKE = """#!/bin/sh
printf 'ready\\n'
while IFS= read -r line; do printf '%s\\n' "$line" >> "$HEARD"; done
"""


@unittest.skipIf(sys.platform == "win32", "needs a POSIX pseudo-terminal")
class Claudev(unittest.TestCase):
    def test_spoken_words_reach_claude(self):
        from ptyprocess import PtyProcessUnicode

        with tempfile.TemporaryDirectory() as temp:
            temp = Path(temp)
            run, heard = temp / "run", temp / "heard"
            fake = temp / "claude"
            fake.write_text(FAKE)
            fake.chmod(0o755)
            env = dict(os.environ, CLAUDEV_RUN=str(run), HEARD=str(heard), PATH=f"{temp}:{os.environ['PATH']}")
            claudev = PtyProcessUnicode.spawn([sys.executable, str(HERE / "term.py"), "-n", "build"], env=env)
            self.output = []
            threading.Thread(target=self.drain, args=(claudev,), daemon=True).start()  # a full buffer would stall it
            self.started = time.time()
            try:
                said = []
                with mock.patch.object(terminals, "RUN", run):
                    links = terminals.Terminals(lambda kind, text="": said.append((kind, text)))
                    self.wait(lambda: list(run.glob("*.term")))
                    print(f"claudev started in {time.time() - self.started:.1f} s")
                    self.assertEqual(run.stat().st_mode & 0o777, 0o700)
                    links.scan()
                    links.handle("/compact")
                    self.wait(lambda: heard.exists() and "/compact" in heard.read_text())
            finally:
                claudev.terminate(force=True)
                for link in links.links.values():
                    link["sock"].close()

    def drain(self, claudev):
        try:
            while True:
                self.output.append(claudev.read(4096))
        except (EOFError, OSError):
            pass

    def wait(self, done):
        until = time.time() + 60
        while not done():
            if time.time() > until:
                self.fail(f"timed out; claudev printed: {''.join(self.output)!r}")
            time.sleep(0.05)
