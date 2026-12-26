"""The bridge's view of every running `claudev`, and which one you are talking to."""
import json
import os
import re
import socket
import threading
import time
from pathlib import Path

from commands import correct, parse_command
from speech import to_speech

VERSION = "1.5.0"  # keep in step with $version in claude-voice.ps1

# Each claudev leaves a small file here saying how to reach it. Tests point this somewhere else.
RUN = Path(os.environ.get("CLAUDEV_RUN") or Path.home() / ".claude-voice")


def private_dir(path):
    """The files in here hold the tokens that let a program type into your terminal: keep them yours."""
    path.mkdir(mode=0o700, exist_ok=True)
    path.chmod(0o700)  # no effect on Windows, where your home folder is already private


def flat(text):
    return re.sub(r"[^a-z0-9]", "", text.lower())


_WORDS = ("one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten")
NUMBERS = {word: number for number, word in enumerate(_WORDS, 1)}


def label(link):
    number = link["info"].get("number")
    return f"terminal {number}, {link['name']}" if number else link["name"]


def find(links, spoken):
    """Which terminal "switch to <spoken>" means: its number or its name. None if neither."""
    wanted = flat(spoken)
    short = re.sub(r"^(terminal|number)", "", wanted)
    number = NUMBERS.get(short, int(short) if short.isdigit() else None)
    for path, link in links.items():
        if flat(link["name"]) in (wanted, short) or number and link["info"].get("number") == number:
            return path
    return None


class Terminals:
    """Every running `claudev`, found through the small files it leaves in RUN."""

    def __init__(self, emit):
        self.emit = emit  # emit(kind, text) sends a message to the desktop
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
                    sock = socket.create_connection(("127.0.0.1", info["port"]), timeout=0.5)
                    sock.settimeout(None)
                except (ConnectionRefusedError, TimeoutError):
                    path.unlink(missing_ok=True)  # left behind by a killed terminal
                    continue
                except (OSError, ValueError, KeyError):
                    continue
                name = info.get("name") or Path(info["cwd"]).name or "home"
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
            name, current = label(self.links[path]), self.target()
        text = to_speech(msg.get("text", ""))
        if msg.get("kind") == "attention":
            self.emit("alert", f"{name} needs you. {text}")
        elif path != current:
            self.emit("say", f"{name} has finished.")
        elif text:
            self.emit("say", text)
        self.emit("done")

    def handle(self, text, autosend=True):
        """Act on one spoken message: a voice control, or words to type into the target terminal."""
        text, corrected = correct(text)
        action, argument = parse_command(text)
        # "send" only means something while typed words are waiting to be sent
        if not autosend and text.strip().rstrip(".!?").lower() in ("send", "send it"):
            action = "submit"
        self.scan()
        with self.lock:
            path = self.target()
            if path is None:
                self.emit("error", "No Claude terminal is open. Start one with claudev.")
                return
            if corrected and not autosend:
                self.send(path, op="clear")  # also drop words already typed and waiting
            if not text:
                return
            if action == "switch":
                match = find(self.links, argument)
                if match is not None:
                    self.switch_to(match)
                    return
                action, argument = "prompt", text.strip()  # not a terminal, so it was meant for Claude
            if action == "list":
                names = "; ".join(sorted(label(link) for link in self.links.values()))
                self.emit("say", f"You are on {label(self.links[path])}. Open: {names}.")
            elif action == "prompt":
                self.send(path, op="type", text=argument, submit=autosend)
            else:  # submit or interrupt
                self.send(path, op=action)
                if action == "interrupt":
                    self.emit("say", "Interrupted.")

    def switch_to(self, path):
        self.pinned = (path, time.time())
        link = self.links[path]
        info = link["info"]
        if info.get("number"):  # the desktop selects the tab with this title
            self.emit("focus", f"{info.get('icon', '')} {info['number']}, {link['name']}".strip())
        note = " Its replies cannot be read: it is attached to a background session." if info.get("attached") else ""
        self.emit("say", f"Now on {label(link)}.{note}")

    def interrupt(self):
        with self.lock:
            path = self.target()
            if path:
                self.send(path, op="interrupt")
