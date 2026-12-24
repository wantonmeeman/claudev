"""Claude Code hook: hand replies and "needs you" moments to the `claudev` wrapper."""
import json
import os
import socket
import sys


def describe(data):
    """(kind, text) for a hook payload, or None if there is nothing to say."""
    event = data.get("hook_event_name")
    if event == "Stop" and data.get("last_assistant_message"):
        return "reply", data["last_assistant_message"]
    if event == "Notification":
        return "attention", data.get("message", "")
    if event == "PreToolUse":
        if data.get("tool_name") == "ExitPlanMode":
            return "attention", "A plan is waiting for your approval."
        questions = data.get("tool_input", {}).get("questions", [])
        spoken = [q.get("question", "") + " Options: " +
                  ", ".join(o.get("label", "") for o in q.get("options", [])) for q in questions]
        return "attention", "A question is on screen. " + " ".join(spoken)
    return None


def main():
    if "CV_PORT" not in os.environ:
        return
    found = describe(json.loads(sys.stdin.buffer.read().decode("utf-8")))
    if found:
        message = {"token": os.environ["CV_TOKEN"], "op": "event", "kind": found[0], "text": found[1]}
        with socket.create_connection(("127.0.0.1", int(os.environ["CV_PORT"])), timeout=3) as sock:
            sock.sendall((json.dumps(message) + "\n").encode())


if __name__ == "__main__":
    try:
        main()
    except Exception as error:  # voice must never get in Claude's way
        print(f"claude-voice hook: {error}", file=sys.stderr)
