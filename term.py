"""`claudev`: the normal Claude CLI, plus a local door so the voice bridge can type into it.

Claude runs in a pseudo-console. Your keystrokes and its output pass straight through, so it behaves
like plain `claude`. All arguments are handed to Claude.
"""
import ctypes
import json
import os
import secrets
import shutil
import socket
import sys
import threading
import time
from ctypes import wintypes
from pathlib import Path

from winpty import PtyProcess

HERE = Path(__file__).resolve().parent
RUN = Path.home() / ".claude-voice"
TOKEN = secrets.token_hex(16)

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


class Registry:
    def __init__(self, port):
        self.path = RUN / f"{os.getpid()}.term"
        self.info = {"port": port, "token": TOKEN, "cwd": os.getcwd(), "typed": time.time()}
        self.save()

    def save(self):
        temp = self.path.with_suffix(".tmp")
        temp.write_text(json.dumps(self.info))
        os.replace(temp, self.path)

    def typed(self):
        """The bridge sends voice to the terminal that was typed in most recently."""
        if time.time() - self.info["typed"] > 1:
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
                elif op == "event":
                    broadcast({"kind": msg.get("kind"), "text": msg.get("text", "")})
    except (OSError, ValueError):
        pass
    finally:
        with subscribers_lock:
            if connection in subscribers:
                subscribers.remove(connection)


def hook_settings():
    python = (HERE / ".venv/Scripts/python.exe").as_posix()
    command = {"type": "command", "command": f'"{python}" "{(HERE / "hook.py").as_posix()}"', "timeout": 10}
    path = RUN / "hooks.json"
    path.write_text(json.dumps({"hooks": {
        "Stop": [{"hooks": [command]}],
        "Notification": [{"matcher": "permission_prompt|elicitation_dialog", "hooks": [command]}],
        "PreToolUse": [{"matcher": "AskUserQuestion|ExitPlanMode", "hooks": [command]}],
    }}))
    return str(path)


def main():
    RUN.mkdir(exist_ok=True)
    server = socket.create_server(("127.0.0.1", 0))
    env = {k: v for k, v in os.environ.items()
           if k not in ("CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_SESSION_ID",
                        "CLAUDE_CODE_MESSAGING_SOCKET", "CLAUDE_CODE_MESSAGING_TOKEN")}
    env["CV_PORT"] = str(server.getsockname()[1])
    env["CV_TOKEN"] = TOKEN
    claude = shutil.which("claude") or str(Path.home() / ".local/bin/claude.exe")
    size = shutil.get_terminal_size((120, 30))

    restore_in = console_mode(-10, lambda mode: 0x0200 | 0x0080)  # raw VT input, no quick edit
    restore_out = console_mode(-11, lambda mode: mode | 0x0001 | 0x0004 | 0x0008)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace", newline="")
    registry = None
    try:
        pty = PtyProcess.spawn([claude, "--settings", hook_settings(), *sys.argv[1:]], cwd=os.getcwd(),
                               env=env, dimensions=(size.lines, size.columns))
        registry = Registry(server.getsockname()[1])

        def accept():
            while True:
                connection, _ = server.accept()
                threading.Thread(target=serve, args=(connection, pty), daemon=True).start()

        def keyboard():
            for data in read_keys():
                with write_lock:
                    pty.write(data)
                if not data.startswith("\x1b"):  # ignore focus reports and the like
                    registry.typed()

        def resize():
            last = size
            while True:
                time.sleep(0.5)
                now = shutil.get_terminal_size((120, 30))
                if now != last:
                    pty.setwinsize(now.lines, now.columns)
                    last = now

        for target in (accept, keyboard, resize):
            threading.Thread(target=target, daemon=True).start()

        while True:
            try:
                data = pty.read(65536)
            except EOFError:
                break
            sys.stdout.write(data)
            sys.stdout.flush()
        pty.wait()
        return pty.exitstatus or 0
    finally:
        if registry:
            registry.path.unlink(missing_ok=True)
        restore_out()
        restore_in()


if __name__ == "__main__":
    code = main()
    sys.stdout.flush()
    os._exit(code)  # the keyboard thread is blocked in a console read
