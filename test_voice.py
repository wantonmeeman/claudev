import unittest

from bridge import parse_command
from hook import describe
from term import clean


class Commands(unittest.TestCase):
    def test_spoken_controls(self):
        self.assertEqual(parse_command("Switch to the My Project terminal."), ("switch", "my project"))
        self.assertEqual(parse_command("Which terminal am I on?"), ("list", ""))
        self.assertEqual(parse_command("Command compact."), ("prompt", "/compact"))
        self.assertEqual(parse_command("Slash model, opus."), ("prompt", "/model opus"))

    def test_stop(self):
        self.assertEqual(parse_command("Stop."), ("interrupt", ""))
        self.assertEqual(parse_command("Stop the server.")[0], "prompt")

    def test_ordinary_speech_is_left_alone(self):
        for text in ("Switch to using a queue instead of the list we have now.",
                     "What command did you run?"):
            self.assertEqual(parse_command(text), ("prompt", text))


class Safety(unittest.TestCase):
    def test_control_characters_are_removed(self):
        self.assertEqual(clean("hi\x1b[201~\r\x03 there"), "hi[201~ there")


class Hooks(unittest.TestCase):
    def test_payloads(self):
        self.assertEqual(describe({"hook_event_name": "Stop", "last_assistant_message": "ok"}), ("reply", "ok"))
        self.assertIsNone(describe({"hook_event_name": "Stop"}))
        asked = describe({"hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion",
                          "tool_input": {"questions": [{"question": "Which?", "options": [{"label": "A"}]}]}})
        self.assertIn("Which? Options: A", asked[1])


if __name__ == "__main__":
    unittest.main()
