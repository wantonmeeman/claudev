"""`claudev`: the normal Claude CLI, plus a local door so the voice bridge can type into it.

Claude runs in a pseudo-console. Your keystrokes and its output pass straight through, so it behaves
like plain `claude`. All arguments are handed to Claude; `-n NAME` also names the terminal.
"""
import ctypes
import json
import os
import re
import secrets
import shutil
import socket
import sys
import threading
import time
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from winpty import PtyProcess

HERE = Path(__file__).resolve().parent
RUN = Path(os.environ.get("CLAUDEV_RUN") or Path.home() / ".claude-voice")  # tests use their own
TOKEN = secrets.token_hex(16)
ICON = "\u2733"  # the mark Claude Code puts in its own tab title
VERSION = "1.3.11"  # keep in step with $version in claude-voice.ps1

kernel32 = ctypes.windll.kernel32
kernel32.GetStdHandle.restype = wintypes.HANDLE

write_lock = threading.Lock()  # keeps a spoken prompt from interleaving with typing
subscribers = []
subscribers_lock = threading.Lock()


def console_mode(std_id, change):
    """Apply change(mode) to a console handle; return a function that restores it."""
    handle = wintypes.HANDLE(kernel32.GetStdHandle(std_id))
    old = wintypes.DWORD()
    if not kernel32.GetConsoleMode(handle, ctypes.byref(old)):
        return lambda: None  # not a console (testing)
    kernel32.SetConsoleMode(handle, change(old.value))
    return lambda: kernel32.SetConsoleMode(handle, old.value)


def read_keys():
    """Yield raw terminal input (VT sequences, Ctrl+C as \\x03)."""
    handle = wintypes.HANDLE(kernel32.GetStdHandle(-10))
    buffer = ctypes.create_unicode_buffer(4096)
    count = wintypes.DWORD()
    while kernel32.ReadConsoleW(handle, buffer, 4096, ctypes.byref(count), None):
        yield buffer[:count.value]


TITLE = re.compile(r"\x1b\][012];[^\x07\x1b]*(?:\x07|\x1b\\)")  # "set the window title" sequences


def session_name(args):
    """The name given with Claude's own -n / --name, which also names the terminal."""
    for position, arg in enumerate(args):
        if arg in ("-n", "--name"):
            return clean("".join(args[position + 1:position + 2])).replace("\n", " ")
        if arg.startswith("--name="):
            return clean(arg.partition("=")[2]).replace("\n", " ")
    return ""


def free_number():
    """The lowest number no open terminal is using."""
    used = set()
    for path in RUN.glob("*.term"):
        try:
            info = json.loads(path.read_text())
            socket.create_connection(("127.0.0.1", info["port"]), timeout=0.5).close()
            used.add(info.get("number"))
        except (ConnectionRefusedError, TimeoutError):
            path.unlink(missing_ok=True)  # left behind by a killed terminal
        except (OSError, ValueError, KeyError):
            continue
    number = 1
    while number in used:
        number += 1
    return number


class Registry:
    def __init__(self, port, number, name):
        self.path = RUN / f"{os.getpid()}.term"
        self.info = {"port": port, "token": TOKEN, "cwd": os.getcwd(), "typed": time.time(),
                     "number": number, "name": name, "icon": ICON}
        self.save()

    def save(self):
        temp = self.path.with_suffix(".tmp")
        temp.write_text(json.dumps(self.info))
        os.replace(temp, self.path)

    def typed(self, now=False):
        """The bridge sends voice to the terminal that was typed in or focused most recently."""
        if now or time.time() - self.info["typed"] > 1:
            self.info["typed"] = time.time()
            self.save()


def clean(text):
    """No control characters: spoken text must not be able to send escape sequences."""
    return "".join(c for c in text if c == "\n" or c >= " " and not "\x7f" <= c <= "\x9f").strip()


def type_prompt(pty, text, submit=True):
    text = clean(text)
    if not text:
        return
    with write_lock:
        # slash commands are typed; everything else is pasted so newlines don't submit early
        pty.write(text if text.startswith("/") else f"\x1b[200~{text}\x1b[201~")
        if submit:
            time.sleep(0.2)
            pty.write("\r")


def broadcast(message):
    line = (json.dumps(message) + "\n").encode()
    with subscribers_lock:
        for sock in list(subscribers):
            try:
                sock.sendall(line)
            except OSError:
                subscribers.remove(sock)


def serve(connection, pty):
    try:
        with connection, connection.makefile("r", encoding="utf-8") as lines:
            for line in lines:
                msg = json.loads(line)
                if not secrets.compare_digest(str(msg.get("token", "")), TOKEN):
                    return
                op = msg.get("op")
                if op == "subscribe":
                    with subscribers_lock:
                        subscribers.append(connection)
                elif op == "type":
                    type_prompt(pty, str(msg.get("text", "")), msg.get("submit", True))
                elif op in ("submit", "clear"):
                    with write_lock:
                        pty.write("\r" if op == "submit" else "\x15")  # Ctrl+U clears the line
                elif op == "interrupt":
                    with write_lock:
                        pty.write("\x1b")
    except (EOFError, OSError, ValueError):
        pass
    finally:
        with subscribers_lock:
            if connection in subscribers:
                subscribers.remove(connection)


def describe(data):
    """The message for the bridge that a hook payload turns into, or None."""
    event = data.get("hook_event_name")
    if event == "Stop":
        return {"kind": "finished", "text": data.get("last_assistant_message") or ""}
    if event == "Notification":
        return {"kind": "attention", "text": data.get("message", "")}
    if event == "PreToolUse":
        if data.get("tool_name") == "ExitPlanMode":
            return {"kind": "attention", "text": "A plan is waiting for your approval."}
        questions = data.get("tool_input", {}).get("questions", [])
        spoken = [q.get("question", "") + " Options: " +
                  ", ".join(o.get("label", "") for o in q.get("options", [])) for q in questions]
        return {"kind": "attention", "text": "A question is on screen. " + " ".join(spoken)}
    return None


class Hook(BaseHTTPRequestHandler):
    """Claude Code posts hook events here, so nothing has to be started for each one."""

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        allowed = secrets.compare_digest(self.headers.get("Authorization", ""), f"Bearer {TOKEN}")
        self.send_response(200 if allowed else 403)
        self.send_header("Content-Length", "0")
        self.end_headers()
        if allowed:
            try:
                message = describe(json.loads(body))
            except ValueError:
                return
            if message:
                broadcast(message)

    def log_message(self, *args):
        pass  # anything printed here would land in Claude's screen


def hook_settings(port):
    hook = {"type": "http", "url": f"http://127.0.0.1:{port}/", "timeout": 2,
            "headers": {"Authorization": f"Bearer {TOKEN}"}}
    path = RUN / f"hooks-{os.getpid()}.json"
    path.write_text(json.dumps({"hooks": {
        "Stop": [{"hooks": [hook]}],
        "Notification": [{"matcher": "permission_prompt|elicitation_dialog", "hooks": [hook]}],
        "PreToolUse": [{"matcher": "AskUserQuestion|ExitPlanMode", "hooks": [hook]}],
    }}))
    return path


def main():
    RUN.mkdir(exist_ok=True)
    args = sys.argv[1:]
    name = session_name(args)
    number = free_number()
    label = name or Path.cwd().name or "home"
    title = f"\x1b]0;{ICON} {number}, {label}\x07"
    print(f"claudev {VERSION}: terminal {number}, {label}", flush=True)
    server = socket.create_server(("127.0.0.1", 0))
    env = {k: v for k, v in os.environ.items()
           if k not in ("CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_SESSION_ID",
                        "CLAUDE_CODE_MESSAGING_SOCKET", "CLAUDE_CODE_MESSAGING_TOKEN")}
    hooks = ThreadingHTTPServer(("127.0.0.1", 0), Hook)
    threading.Thread(target=hooks.serve_forever, daemon=True).start()
    settings = hook_settings(hooks.server_address[1])
    claude = shutil.which("claude") or str(Path.home() / ".local/bin/claude.exe")
    env["CLAUDE_CODE_DISABLE_TERMINAL_TITLE"] = "1"  # the tab title is ours
    size = shutil.get_terminal_size((120, 30))

    restore_in = console_mode(-10, lambda mode: 0x0200 | 0x0080)  # raw VT input, no quick edit
    restore_out = console_mode(-11, lambda mode: mode | 0x0001 | 0x0004 | 0x0008)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace", newline="")
    registry = None
    try:
        pty = PtyProcess.spawn([claude, "--settings", str(settings), *args], cwd=os.getcwd(),
                               env=env, dimensions=(size.lines, size.columns))
        registry = Registry(server.getsockname()[1], number, name)
        sys.stdout.write(title + "\x1b[?1004h")  # ask the terminal to report focus

        def accept():
            while True:
                connection, _ = server.accept()
                threading.Thread(target=serve, args=(connection, pty), daemon=True).start()

        def keyboard():
            for data in read_keys():
                try:
                    with write_lock:
                        pty.write(data)
                except (EOFError, OSError):
                    return  # Claude has exited
                if "\x1b[I" in data:  # this tab just got focus
                    registry.typed(now=True)
                elif not data.startswith("\x1b"):  # other reports from the terminal are not you
                    registry.typed()

        def resize():
            last = size
            while True:
                time.sleep(0.5)
                now = shutil.get_terminal_size((120, 30))
                if now != last:
                    try:
                        pty.setwinsize(now.lines, now.columns)
                    except (EOFError, OSError):
                        return
                    last = now

        for target in (accept, keyboard, resize):
            threading.Thread(target=target, daemon=True).start()

        while True:
            try:
                data = pty.read(65536)
            except EOFError:
                break
            data, renamed = TITLE.subn("", data)  # the pseudo-console sets titles of its own
            sys.stdout.write(data + title if renamed else data)
            sys.stdout.flush()
        pty.wait()
        return pty.exitstatus or 0
    finally:
        if registry:
            registry.path.unlink(missing_ok=True)
        settings.unlink(missing_ok=True)
        sys.stdout.write("\x1b[?1004l")
        sys.stdout.flush()
        restore_out()
        restore_in()


if __name__ == "__main__":
    code = main()
    sys.stdout.flush()
    os._exit(code)  # the keyboard thread is blocked in a console read
