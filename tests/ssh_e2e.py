"""Two computers, on one: talk over real SSH to a claudev running a stand-in for Claude, and hear it answer.

Run by CI on Linux. Needs `ssh localhost` to work without a password and ~/claude-voice installed.
"""
import os
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

from ptyprocess import PtyProcessUnicode

HERE = Path(__file__).resolve().parent.parent
RUN = Path.home() / ".claude-voice"  # the default: the bridge started by SSH looks here
FAKE_CLAUDE = """#!{python}
import json, sys, urllib.request
hook = json.load(open(sys.argv[sys.argv.index("--settings") + 1]))["hooks"]["Stop"][0]["hooks"][0]
print("ready", flush=True)
for line in sys.stdin:
    open({heard!r}, "a").write(line)
    body = json.dumps({{"hook_event_name": "Stop", "last_assistant_message": "I heard you."}}).encode()
    urllib.request.urlopen(urllib.request.Request(hook["url"], body, hook["headers"]))
"""


def drain(process):
    try:
        while True:
            process.read(4096)
    except (EOFError, OSError):
        pass


def main(wav):
    temp = Path(tempfile.mkdtemp())
    heard = temp / "heard"
    fake = temp / "claude"
    fake.write_text(FAKE_CLAUDE.format(python=sys.executable, heard=str(heard)))
    fake.chmod(0o755)
    env = dict(os.environ, PATH=f"{temp}:{os.environ['PATH']}")
    claudev = PtyProcessUnicode.spawn([sys.executable, str(HERE / "term.py")], env=env)
    threading.Thread(target=drain, args=(claudev,), daemon=True).start()
    try:
        until = time.time() + 60
        while not list(RUN.glob("*.term")):
            assert time.time() < until, "claudev did not start"
            time.sleep(0.1)
        client = subprocess.run([sys.executable, str(HERE / "client.py"), "--server", "localhost", "--testwav", wav],
                                capture_output=True, text=True, timeout=600)
        print(client.stdout, client.stderr)
        typed = heard.read_text() if heard.exists() else ""
        print("typed into Claude:", repr(typed))
        assert "files" in typed.lower(), "the spoken words did not reach Claude"
        assert "Claude: I heard you." in client.stdout, "the reply did not come back"
    finally:
        claudev.terminate(force=True)


if __name__ == "__main__":
    main(sys.argv[1])
