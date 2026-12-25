"""Claude Code hooks: how replies, questions and permission prompts reach claudev."""
import json
import secrets
import socketserver
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class LocalServer(ThreadingHTTPServer):
    def server_bind(self):
        # HTTPServer also looks up this computer's network name, which we never use and which can take 30 s on a Mac.
        socketserver.TCPServer.server_bind(self)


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


def start_server(token, on_message):
    """Listen on this machine only for hook events carrying `token`. Returns the port."""

    class Hook(BaseHTTPRequestHandler):
        def do_POST(self):
            body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
            allowed = secrets.compare_digest(self.headers.get("Authorization", ""), f"Bearer {token}")
            self.send_response(200 if allowed else 403)
            self.send_header("Content-Length", "0")
            self.end_headers()
            if allowed:
                try:
                    message = describe(json.loads(body))
                except ValueError:
                    return
                if message:
                    on_message(message)

        def log_message(self, *args):
            pass  # anything printed here would land in Claude's screen

    server = LocalServer(("127.0.0.1", 0), Hook)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_address[1]


def write_settings(path, port, token):
    """A settings file that adds the hooks to one Claude launch, leaving your own settings alone."""
    hook = {"type": "http", "url": f"http://127.0.0.1:{port}/", "timeout": 2,
            "headers": {"Authorization": f"Bearer {token}"}}
    path.write_text(json.dumps({"hooks": {
        "Stop": [{"hooks": [hook]}],
        "Notification": [{"matcher": "permission_prompt|elicitation_dialog", "hooks": [hook]}],
        "PreToolUse": [{"matcher": "AskUserQuestion|ExitPlanMode", "hooks": [hook]}],
    }}))
