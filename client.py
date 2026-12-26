"""Desktop half of claudev voice for Linux and macOS. On Windows use claude-voice.ps1.

Same flags, config.json and messages as the PowerShell client. It does not switch terminal tabs.
"""
import argparse
import base64
import io
import json
import queue
import shutil
import subprocess
import sys
import threading
import wave
from pathlib import Path

from terminals import VERSION

HERE = Path(__file__).resolve().parent
RATE = 16000
LONGEST = 120 * RATE * 2  # bytes: two minutes
DEFAULTS = {"server": "", "mode": "hold", "autosend": "on", "talkkey": "~", "repeatkey": "PageUp",
            "mutekey": "PageDown", "unmuted": False, "rate": 5, "volume": 5, "focus": "off"}
KEY_NAMES = {"ctrl", "shift", "alt", "cmd", "space", "tab", "enter", "esc", "backspace", "insert", "delete", "home",
             "end", "page_up", "page_down", "up", "down", "left", "right", "caps_lock", "num_lock", "scroll_lock",
             "pause", "print_screen", "menu", *(f"f{number}" for number in range(1, 21))}


def settings(argv, config):
    """Defaults, then config.json, then flags."""
    unknown = set(config) - set(DEFAULTS)
    if unknown:
        raise SystemExit(f"Unknown setting in config.json: {', '.join(sorted(unknown))}")
    parser = argparse.ArgumentParser(prog="claude-voice", allow_abbrev=False)
    parser.add_argument("-s", "--server", help="user@host; leave out to run everything on this computer")
    parser.add_argument("-m", "--mode", choices=("hold", "toggle"))
    parser.add_argument("-a", "--autosend", choices=("on", "off"))
    parser.add_argument("-tk", "--talkkey")
    parser.add_argument("-rk", "--repeatkey")
    parser.add_argument("-mk", "--mutekey")
    parser.add_argument("-u", "--unmuted", action="store_true", default=None)
    parser.add_argument("-r", "--rate", type=int, choices=range(1, 11))
    parser.add_argument("-v", "--volume", type=int, choices=range(1, 11))
    parser.add_argument("--testwav", help="send this WAV, print the reply, exit")
    flags = {name: value for name, value in vars(parser.parse_args(argv)).items() if value is not None}
    options = argparse.Namespace(**{**DEFAULTS, "testwav": None, **config, **flags})
    check(options)
    return options


def check(options):
    """config.json skips the checks argparse makes on flags, so check the result of both."""
    for name, allowed in (("mode", ("hold", "toggle")), ("autosend", ("on", "off"))):
        if getattr(options, name) not in allowed:
            raise SystemExit(f"{name} takes {' or '.join(allowed)}, not {getattr(options, name)!r}")
    for name in ("rate", "volume"):
        value = str(getattr(options, name))
        if value not in [str(number) for number in range(1, 11)]:
            raise SystemExit(f"{name} takes a number from 1 to 10, not {value!r}")
        setattr(options, name, int(value))
    for name in ("talkkey", "repeatkey", "mutekey"):
        for key in keys_of(str(getattr(options, name))):
            if len(key) != 1 and key not in KEY_NAMES:
                raise SystemExit(f"{name}: unknown key {key!r}. Use a character, or a name such as F8, PageUp or Ctrl.")


def keys_of(binding):
    """"Ctrl+Shift+V" -> {"ctrl", "shift", "v"}, in the names pynput uses."""
    names = {"pageup": "page_up", "pagedown": "page_down", "control": "ctrl", "~": "`", "escape": "esc"}
    parts = [part.strip().lower() for part in binding.split("+")]
    return frozenset(names.get(part, part) for part in parts)


def key_name(key):
    """The name of a pynput key, with left and right modifiers treated alike."""
    char = getattr(key, "char", None)
    if char:
        if char < " ":  # some systems report Ctrl+V as the control character
            char = chr(ord(char) + 96)
        return "`" if char == "~" else char.lower()
    name = getattr(key, "name", "")
    return name.removesuffix("_l").removesuffix("_r").removesuffix("_gr")


def remote_command(system):
    """How to start the bridge on the host, given what `uname` printed there (nothing on Windows)."""
    if system.strip() in ("Linux", "Darwin"):
        return "claude-voice/.venv/bin/python -u claude-voice/bridge.py"
    return r".\claude-voice\.venv\Scripts\python.exe -u .\claude-voice\bridge.py"


def bridge_command(server):
    if not server:
        if not (HERE / "bridge.py").exists():
            raise SystemExit("No server. Use --server user@host, or run install.sh here to use this computer.")
        return [sys.executable, "-u", str(HERE / "bridge.py")]
    system = subprocess.run(["ssh", "-T", server, "uname"], capture_output=True, text=True).stdout
    return ["ssh", "-T", "-o", "ServerAliveInterval=15", server, remote_command(system)]


def newer(theirs, ours=VERSION):
    """Is the host's version ahead of ours? A host too old to say is not."""
    return bool(theirs) and tuple(map(int, theirs.split("."))) > tuple(map(int, ours.split(".")))


class Speaker:
    """Reads text aloud with the system's voice, one piece after another."""

    def __init__(self, rate, volume):
        if sys.platform == "darwin":
            self.command = ["say", "-r", str(100 + rate * 20)]
            self.prefix = f"[[volm {volume / 10}]] "
        else:
            program = shutil.which("espeak-ng") or shutil.which("espeak")
            self.command = program and [program, "-s", str(100 + rate * 15), "-a", str(volume * 20)]
            self.prefix = ""
            if not program:
                print("No voice found: install espeak-ng to hear replies.")
        self.waiting = queue.Queue()
        self.speaking = None
        self.lock = threading.Lock()
        threading.Thread(target=self.run, daemon=True).start()

    def say(self, text):
        if self.command and text:
            self.waiting.put(text)

    def run(self):
        while True:
            text = self.waiting.get()
            with self.lock:
                self.speaking = subprocess.Popen([*self.command, "--", self.prefix + text])
            self.speaking.wait()

    def stop(self):
        with self.lock:
            while not self.waiting.empty():
                self.waiting.get()
            if self.speaking:
                self.speaking.terminate()


class Microphone:
    def __init__(self):
        import sounddevice
        self.audio = sounddevice
        self.stream, self.pcm = None, bytearray()

    def start(self):
        self.pcm = bytearray()

        def record(data, frames, time, status):
            if len(self.pcm) < LONGEST:
                self.pcm.extend(bytes(data))

        self.stream = self.audio.RawInputStream(samplerate=RATE, channels=1, dtype="int16", callback=record)
        self.stream.start()

    def stop(self):
        self.stream.stop()
        self.stream.close()
        return bytes(self.pcm)

    def beep(self, pitch):
        import math
        import struct
        samples = (int(6000 * math.sin(2 * math.pi * pitch * i / RATE)) for i in range(RATE * 9 // 100))
        with self.audio.RawOutputStream(samplerate=RATE, channels=1, dtype="int16") as out:
            out.write(b"".join(struct.pack("<h", sample) for sample in samples))


def to_wav(pcm):
    out = io.BytesIO()
    with wave.open(out, "wb") as wav:
        wav.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        wav.writeframes(pcm)
    return out.getvalue()


class Client:
    """What to do with each key and each message from the bridge."""

    def __init__(self, options, send, speaker, microphone=None):
        self.options, self.send, self.speaker, self.microphone = options, send, speaker, microphone
        self.reading = bool(options.unmuted)
        self.recording = False
        self.held = []  # arrived while you were talking
        self.last_reply, self.reply_done = [], True
        self.bindings = {action: keys_of(getattr(options, f"{action}key")) for action in ("talk", "repeat", "mute")}
        self.down, self.active = set(), set()
        self.lock = threading.RLock()

    def say(self, text):
        if self.reading and not self.options.testwav:
            self.speaker.say(text)

    def press(self, name):
        self.down.add(name)
        for action, keys in self.bindings.items():
            if name in keys and keys <= self.down and action not in self.active:  # holding a key repeats it
                self.active.add(action)
                with self.lock:
                    self.start_action(action)

    def release(self, name):
        self.down.discard(name)
        for action, keys in self.bindings.items():
            if name in keys and action in self.active:
                self.active.discard(action)
                if action == "talk" and self.options.mode == "hold":
                    with self.lock:
                        self.finish()

    def start_action(self, action):
        if action == "mute":
            self.reading = not self.reading
            self.speaker.stop()
            state = "Reading on." if self.reading else "Reading off."
            print(state)
            self.speaker.say(state)  # not self.say: "off" must be heard too
        elif action == "repeat":
            self.speaker.stop()
            for part in self.last_reply:
                self.say(part)
        elif self.recording:
            if self.options.mode == "toggle":
                self.finish()
        else:
            self.speaker.stop()  # don't record our own voice
            try:
                self.microphone.start()  # before the beep, so early words are kept
                self.recording = True
                self.microphone.beep(880)
                print("Listening...")
            except Exception as error:
                print(f"No microphone: {error}")
                self.say("No microphone.")

    def finish(self):
        if not self.recording:
            return
        self.recording = False
        pcm = self.microphone.stop()
        if len(pcm) > 10000:  # under about 0.3 s is an accidental tap. Sent before the beep, which takes time
            self.send_audio(to_wav(pcm))
        self.microphone.beep(520)
        for part in self.held:
            self.say(part)
        self.held.clear()

    def send_audio(self, wav):
        self.send({"type": "audio", "autosend": self.options.autosend == "on",
                   "wav": base64.b64encode(wav).decode()})

    def receive(self, message):
        """Handle one message from the bridge. Returns False when a test run is over."""
        kind, text = message.get("type"), message.get("text", "")
        with self.lock:
            if kind == "ready":
                how = "Hold" if self.options.mode == "hold" else "Press"
                print(f"Ready. {how} {self.options.talkkey} to talk. Reading is {'on' if self.reading else 'off'}. "
                      "Ctrl+C quits.")
                self.say("Voice ready.")
                if newer(message.get("version")):
                    print(f'The host has a newer version ({message["version"]}). Update with: git -C "{HERE}" pull')
                if self.options.testwav:
                    self.send_audio(Path(self.options.testwav).read_bytes())
            elif kind == "heard":
                print(f"You: {text or '(nothing sent)'}")
                if self.options.autosend == "off":
                    self.say(text)
            elif kind in ("say", "alert"):
                if kind == "say":
                    if self.reply_done:
                        self.last_reply, self.reply_done = [], False
                    self.last_reply.append(text)
                print(f"Claude: {text}")
                if self.recording:
                    self.held.append(text)
                else:
                    self.say(text)
            elif kind == "done":
                self.reply_done = True
            elif kind == "error":
                print(text)
                self.say(text)
            return not (self.options.testwav and kind in ("done", "error"))


def main():
    config_file = HERE / "config.json"
    config = json.loads(config_file.read_text(encoding="utf-8-sig")) if config_file.exists() else {}
    options = settings(sys.argv[1:], config)
    bridge = subprocess.Popen(bridge_command(options.server), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              text=True, encoding="utf-8")

    def send(message):
        bridge.stdin.write(json.dumps(message) + "\n")
        bridge.stdin.flush()

    speaker = Speaker(options.rate, options.volume)
    client = Client(options, send, speaker)
    listener = None
    if not options.testwav:
        try:
            from pynput import keyboard
            client.microphone = Microphone()
        except (ImportError, OSError) as error:
            raise SystemExit(f"Voice client parts are missing ({error}). Run: sh install.sh client") from error
        listener = keyboard.Listener(on_press=lambda key: client.press(key_name(key)),
                                     on_release=lambda key: client.release(key_name(key)))
        listener.start()
    print(f"claude-voice {VERSION}  Connecting...")
    try:
        for line in bridge.stdout:
            try:
                message = json.loads(line)
            except ValueError:
                print(line, end="")
                continue
            if not client.receive(message):
                return
        raise SystemExit("Voice connection lost.")
    except KeyboardInterrupt:
        pass
    finally:
        speaker.stop()
        if listener:
            listener.stop()
        bridge.stdin.close()
        try:
            bridge.wait(5)
        except subprocess.TimeoutExpired:
            bridge.kill()


if __name__ == "__main__":
    main()
