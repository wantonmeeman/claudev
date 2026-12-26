"""`python doctor.py [host|client]`: check what claudev needs and say how to fix what is missing."""
import json
import shutil
import sys
import urllib.request
from importlib.util import find_spec
from pathlib import Path

import hooks

WINDOWS = sys.platform == "win32"
INSTALLER = "install.ps1" if WINDOWS else "install.sh"


def installed(*modules):
    return all(find_spec(module) for module in modules)


def hooks_reach_us():
    """Claude reports its replies over HTTP to this computer; proxies and firewalls can get in the way."""
    received = []
    port = hooks.start_server("check", received.append)
    request = urllib.request.Request(f"http://127.0.0.1:{port}/", json.dumps({"hook_event_name": "Stop"}).encode(),
                                     {"Authorization": "Bearer check"})
    try:
        urllib.request.build_opener(urllib.request.ProxyHandler({})).open(request, timeout=2).close()
    except OSError:
        return False
    return bool(received)


def microphones():
    if WINDOWS:
        import ctypes
        return ctypes.windll.winmm.waveInGetNumDevs()
    try:
        import sounddevice
        return sum(device["max_input_channels"] > 0 for device in sounddevice.query_devices())
    except (ImportError, OSError):
        return 0


def checks():
    """(passed, what was checked, how to fix it). The first group is for hosting, the second for talking."""
    host = [
        (sys.version_info >= (3, 11), "Python 3.11 or newer", "install it from https://python.org"),
        (bool(shutil.which("claude") or list(Path.home().glob(".local/bin/claude*"))), "Claude Code",
         "install it from https://code.claude.com"),
        (installed("numpy", "onnx_asr", "winpty" if WINDOWS else "ptyprocess"), "speech-to-text and terminal packages",
         f"run {INSTALLER}"),
        (hooks_reach_us(), "replies can reach claudev", "allow connections to 127.0.0.1"),
    ]
    talk = [(microphones() > 0, "microphone", "set a default recording device")]
    if not WINDOWS:
        talk.append((installed("pynput", "sounddevice"), "hotkey and audio packages", "run sh install.sh client"))
        if sys.platform == "linux":
            talk.append((bool(shutil.which("espeak-ng") or shutil.which("espeak")), "a voice", "install espeak-ng"))
    return {"To run Claude here": host, "To talk from here": talk}


def main(roles=()):
    """With no role, succeed if this computer can do either job: a server needs no microphone."""
    ready = []
    for role, (title, group) in zip(("host", "client"), checks().items(), strict=True):
        if roles and role not in roles:
            continue
        print(title)
        for passed, name, fix in group:
            print(f"  {'ok     ' if passed else 'MISSING'} {name}" + ("" if passed else f": {fix}"))
        ready.append(all(passed for passed, _, _ in group))
    return 0 if (all if roles else any)(ready) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
