"""The Rust claudev and bridge together, with a stand-in for Claude: a recording in, a reply out.

    python tests/rust_e2e.py <folder with the built programs> <recording.wav>

With SERVER=user@host set, the client reaches the bridge over SSH, as installed in ~/claude-voice there.
"""
import base64
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

WINDOWS = sys.platform == "win32"
if WINDOWS:
    from winpty import PtyProcess
else:
    from ptyprocess import PtyProcessUnicode as PtyProcess

built, wav = Path(sys.argv[1]).resolve(), Path(sys.argv[2])
suffix = ".exe" if WINDOWS else ""
temp = Path(tempfile.mkdtemp())
shutil.copy(built / "examples" / f"fake_claude{suffix}", temp / f"claude{suffix}")
heard = temp / "heard"
server = os.environ.get("SERVER")
run = Path.home() / ".claude-voice" if server else temp / "run"  # over SSH the bridge uses the default
env = dict(os.environ, CLAUDEV_RUN=str(run), HEARD=str(heard), PATH=f"{temp}{os.pathsep}{os.environ['PATH']}")
screen = []


def drain(process):
    try:
        while True:
            screen.append(process.read(4096))
            if "\x1b[6n" in screen[-1]:  # "where is the cursor?": a real terminal answers, so we must
                process.write("\x1b[1;1R")
    except (EOFError, OSError):
        pass


def wait(done, what, seconds=60):
    until = time.time() + seconds
    while not done():
        assert time.time() < until, f"{what}; claudev showed {''.join(screen)!r}"
        time.sleep(0.05)


claudev = PtyProcess.spawn([str(built / f"claudev{suffix}"), "-n", "build"], env=env, cwd=str(temp))
threading.Thread(target=drain, args=(claudev,), daemon=True).start()
bridge = None
try:
    wait(lambda: list(run.glob("*.term")) and "ready" in "".join(screen), "claudev did not start")
    bridge = subprocess.Popen([str(built / f"claude-voice{suffix}"), "bridge"], stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, env=env, text=True)
    got = []

    def until(kind):
        while True:
            line = bridge.stdout.readline()
            assert line, f"the bridge stopped with exit code {bridge.wait()} (negative: killed by that signal)"
            got.append(json.loads(line))
            print(line, end="")
            if got[-1]["type"] == kind:
                return got[-1]

    def send(**message):
        bridge.stdin.write(json.dumps(message) + "\n")
        bridge.stdin.flush()

    until("ready")
    send(type="audio", wav=base64.b64encode(wav.read_bytes()).decode())
    until("done")
    assert "files" in heard.read_bytes().decode().lower(), "the words did not reach Claude"
    assert {"type": "say", "text": "I heard you."} in got, "the reply did not come back"
    send(type="text", text="Terminal status.")
    assert until("say")["text"] == "You are on terminal 1, build. Open: terminal 1, build."
    bridge.kill()
    heard.unlink()
    client = subprocess.run([str(built / f"claude-voice{suffix}"), "--testwav", str(wav)]
                            + (["--server", server] if server else [])
                            + (["--host", os.environ["HOST_SYSTEM"]] if "HOST_SYSTEM" in os.environ else []), env=env,
                            capture_output=True, text=True, encoding="utf-8", timeout=300)
    print(client.stdout, client.stderr)
    assert "files" in heard.read_bytes().decode().lower(), "the client's words did not reach Claude"
    assert "Claude: I heard you." in client.stdout, "the client did not get the reply"
    claudev.terminate(force=True)
    print("PASSED")
finally:
    if bridge:
        bridge.kill()
    if claudev.isalive():
        claudev.terminate(force=True)
