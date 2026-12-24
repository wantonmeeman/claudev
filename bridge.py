"""Laptop half of claude-voice. Started by the desktop client over SSH.

Types your speech into a `claudev` terminal and passes its replies back to be read aloud.
stdin,  one JSON object per line: {"type":"audio","wav":<base64>} | {"type":"text","text":..} | {"type":"interrupt"}
stdout, one JSON object per line: {"type":"ready"|"heard"|"say"|"alert"|"done"|"error", "text":..}
"""
import base64
import io
import json
import os
import re
import socket
import sys
import threading
import time
import wave
from pathlib import Path

import numpy as np

from speech import to_speech

RUN = Path(os.environ.get("CLAUDEV_RUN") or Path.home() / ".claude-voice")  # tests use their own
LONG_AUDIO = 25 * 16000  # Parakeet needs speech split above about this many samples

out_lock = threading.Lock()


def emit(kind, text=""):
    with out_lock:
        # ensure_ascii keeps the line safe whatever code page the SSH channel uses
        sys.stdout.write(json.dumps({"type": kind, "text": text}) + "\n")
        sys.stdout.flush()


def samples(wav_base64):
    """The client always records 16 kHz mono 16-bit, which is what the model wants."""
    with wave.open(io.BytesIO(base64.b64decode(wav_base64))) as wav:
        frames = wav.readframes(wav.getnframes())
    return np.frombuffer(frames, dtype=np.int16).astype(np.float32) / 32768


def flat(text):
    return re.sub(r"[^a-z0-9]", "", text.lower())


def parse_command(text):
    """Spoken controls. Returns (action, argument); ("prompt", text) is anything else."""
    said = text.strip().rstrip(".!?").strip()
    lower = said.lower()
    if re.fullmatch(r"(stop|interrupt)( claude)?", lower):
        return "interrupt", ""
    switch = re.fullmatch(r"switch to (?:the )?(.+?)(?: terminal| session)?", lower)
    if switch and len(switch.group(1).split()) <= 4:
        return "switch", switch.group(1)
    if re.fullmatch(r"(which|what|list) (terminal|session)s?( am i (on|in))?", lower):
        return "list", ""
    slash = re.fullmatch(r"(?:slash |command )([a-z][\w-]*)[,.]?(?: (.+))?", lower)
    if slash:
        return "prompt", "/" + " ".join(p for p in slash.groups() if p)
    return "prompt", text.strip()


class Terminals:
    """Every running `claudev`, found through the small files it leaves in RUN."""

    def __init__(self):
        self.links = {}  # file -> {"sock", "info", "name"}
        self.pinned = None  # (file, time pinned) after "switch to"
        self.lock = threading.RLock()

    def scan(self):
        with self.lock:
            for path in RUN.glob("*.term"):
                try:
                    info = json.loads(path.read_text())
                    if path in self.links:
                        self.links[path]["info"] = info
                        continue
                    sock = socket.create_connection(("127.0.0.1", info["port"]), timeout=2)
                    sock.settimeout(None)
                except ConnectionRefusedError:
                    path.unlink(missing_ok=True)  # left behind by a killed terminal
                    continue
                except (OSError, ValueError, KeyError):
                    continue
                base = Path(info["cwd"]).name or "home"
                taken = {link["name"] for link in self.links.values()}
                name, number = base, 2
                while name in taken:
                    name, number = f"{base} {number}", number + 1
                self.links[path] = {"sock": sock, "info": info, "name": name}
                self.send(path, op="subscribe")
                threading.Thread(target=self.listen, args=(path, sock), daemon=True).start()

    def listen(self, path, sock):
        try:
            with sock.makefile("r", encoding="utf-8") as lines:
                for line in lines:
                    self.event(path, json.loads(line))
        except (OSError, ValueError):
            pass
        with self.lock:
            self.links.pop(path, None)

    def send(self, path, **message):
        link = self.links[path]
        message["token"] = link["info"]["token"]
        link["sock"].sendall((json.dumps(message) + "\n").encode())

    def target(self):
        """The pinned terminal, until you type somewhere else; otherwise the last one typed in."""
        with self.lock:
            if not self.links:
                return None
            newest = max(self.links, key=lambda p: self.links[p]["info"]["typed"])
            if self.pinned:
                path, since = self.pinned
                if path in self.links and self.links[newest]["info"]["typed"] <= since:
                    return path
                self.pinned = None
            return newest

    def event(self, path, msg):
        self.scan()  # fresh "last typed" times
        with self.lock:
            if path not in self.links:
                return
            name, current = self.links[path]["name"], self.target()
        text = to_speech(msg.get("text", ""))
        if msg.get("kind") == "attention":
            emit("alert", f"{name} needs you. {text}")
        elif path != current:
            emit("say", f"{name} has finished.")
        elif text:
            emit("say", text)
        emit("done")

    def handle(self, text, autosend=True):
        action, argument = parse_command(text)
        if not autosend:  # these words only mean something while text is waiting to be sent
            said = text.strip().rstrip(".!?").lower()
            if said in ("send", "send it"):
                action = "submit"
            elif said == "correction":
                action = "clear"
        self.scan()
        with self.lock:
            path = self.target()
            if path is None:
                emit("error", "No Claude terminal is open. Start one with claudev.")
                return
            names = ", ".join(link["name"] for link in self.links.values())
            matches = []
            if action == "switch":
                matches = [p for p, link in self.links.items() if flat(argument) == flat(link["name"])]
                if not matches:  # not a terminal's name, so it was meant for Claude
                    action, argument = "prompt", text.strip()
            if action == "switch":
                self.pinned = (matches[0], time.time())
                emit("say", f"Now on {self.links[matches[0]]['name']}.")
            elif action in ("submit", "clear"):
                self.send(path, op=action)
            elif action == "list":
                emit("say", f"You are on {self.links[path]['name']}. Open terminals: {names}.")
            else:
                self.send(path, op="type", text=argument, submit=autosend)


def load_recognizer():
    import onnx_asr
    import onnxruntime

    options = onnxruntime.SessionOptions()
    options.intra_op_num_threads = 4  # measured: 0.9 s per phrase, against 2.1 s with 8
    model = onnx_asr.load_model("nemo-parakeet-tdt-0.6b-v2", quantization="int8", sess_options=options)
    model.recognize(np.zeros(16000, dtype=np.float32), sample_rate=16000)  # warm up
    split = []

    def recognize(audio):
        if len(audio) <= LONG_AUDIO:
            return model.recognize(audio, sample_rate=16000)
        if not split:
            split.append(model.with_vad(onnx_asr.load_vad("silero")))
        return " ".join(s.text for s in split[0].recognize(audio, sample_rate=16000))

    return recognize


def main():
    sys.stdin.reconfigure(encoding="utf-8-sig")  # PowerShell may prefix a byte order mark
    RUN.mkdir(exist_ok=True)
    recognize = load_recognizer()
    terminals = Terminals()

    def watch():
        while True:
            terminals.scan()
            time.sleep(1)

    terminals.scan()
    threading.Thread(target=watch, daemon=True).start()
    emit("ready")

    for line in sys.stdin:
        try:
            msg = json.loads(line)
            if msg["type"] == "interrupt":
                with terminals.lock:
                    path = terminals.target()
                    if path:
                        terminals.send(path, op="interrupt")
                continue
            text = msg.get("text", "")
            if msg["type"] == "audio":
                text = recognize(samples(msg["wav"]))
            if not text.strip():
                emit("error", "I didn't catch that.")
                continue
            emit("heard", text)
            terminals.handle(text, msg.get("autosend", True))
        except Exception as error:  # one bad recording must not end the session
            emit("error", f"Bridge error: {error}")


if __name__ == "__main__":
    main()
