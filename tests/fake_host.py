"""The host side of a test between two systems: claudev running a stand-in for Claude, until killed.

    python3 tests/fake_host.py <claudev program> <file to record what was typed>

Linux and macOS only. The client, on any system, should then get "I heard you." back.
"""
import os
import sys
import tempfile
import threading
from pathlib import Path

from ptyprocess import PtyProcessUnicode

FAKE_CLAUDE = """#!{python}
import json, sys, urllib.request
hook = json.load(open(sys.argv[sys.argv.index("--settings") + 1]))["hooks"]["Stop"][0]["hooks"][0]
print("ready", flush=True)
for line in sys.stdin:
    open({heard!r}, "a").write(line)
    body = json.dumps({{"hook_event_name": "Stop", "last_assistant_message": "I heard you."}}).encode()
    urllib.request.urlopen(urllib.request.Request(hook["url"], body, hook["headers"]))
"""

temp = Path(tempfile.mkdtemp())
fake = temp / "claude"
fake.write_text(FAKE_CLAUDE.format(python=sys.executable, heard=str(Path(sys.argv[2]).resolve())))
fake.chmod(0o755)
env = dict(os.environ, PATH=f"{temp}:{os.environ['PATH']}")
claudev = PtyProcessUnicode.spawn([str(Path(sys.argv[1]).resolve())], env=env)


def drain():
    try:
        while True:
            claudev.read(4096)
    except (EOFError, OSError):
        pass


thread = threading.Thread(target=drain)
thread.start()
thread.join()
