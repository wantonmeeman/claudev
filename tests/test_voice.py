import unittest

from commands import as_sent, correct, heard_parts, parse_command, remove_fillers
from hooks import describe
from term import clean, session_name
from terminals import find
from titles import Titles


class Commands(unittest.TestCase):
    def test_spoken_controls(self):
        self.assertEqual(parse_command("Switch to the My Project terminal."), ("switch", "my project"))
        self.assertEqual(parse_command("Which terminal am I on?"), ("list", ""))
        self.assertEqual(parse_command("Slash compact."), ("prompt", "/compact"))
        self.assertEqual(parse_command("Command line tools are missing.")[1], "Command line tools are missing.")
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
        self.assertEqual(describe({"hook_event_name": "Stop"}), {"kind": "finished", "text": ""})
        asked = describe({"hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion",
                          "tool_input": {"questions": [{"question": "Which?", "options": [{"label": "A"}]}]}})
        self.assertIn("Which? Options: A", asked["text"])


class Identifiers(unittest.TestCase):
    links = {"a": {"name": "home", "info": {"number": 1}}, "b": {"name": "my build", "info": {"number": 2}}}

    def test_number_or_name(self):
        for spoken in ("two", "2", "terminal two", "number 2", "My Build", "terminal my build"):
            self.assertEqual(find(self.links, spoken), "b", spoken)
        for spoken in ("three", "main branch", "terminal"):
            self.assertIsNone(find(self.links, spoken), spoken)

    def test_name_flag(self):
        for args in (["--resume", "-n", "build"], ["--name", "build"], ["--name=build"]):
            self.assertEqual(session_name(args), "build", args)
        self.assertEqual(session_name(["--resume", "-n"]), "")


class Correction(unittest.TestCase):
    def test_everything_before_it_is_dropped(self):
        self.assertEqual(correct("Open the log. Correction, open the config."), ("Open the config.", True))
        self.assertEqual(correct("one correction two correction three"), ("Three", True))
        self.assertEqual(correct("Delete that file, correction."), ("", True))
        self.assertEqual(correct("Fix the corrections list."), ("Fix the corrections list.", False))


class Fillers(unittest.TestCase):
    def test_hesitations_are_removed(self):
        self.assertEqual(remove_fillers("Um, open the, uh, log."), "Open the, log.")
        self.assertEqual(remove_fillers("How do I get this uh updated version?"), "How do I get this updated version?")
        self.assertEqual(remove_fillers("Umm... hmm."), "")
        self.assertEqual(remove_fillers("Um slash compact."), "Slash compact.")

    def test_real_words_stay(self):
        for text in ("I am sure.", "Uh-huh, do it.", "The server error is 5 mm wide.", "ls -a"):
            self.assertEqual(remove_fillers(text), text)


class Shown(unittest.TestCase):
    def test_you_line_is_what_claude_gets(self):
        self.assertEqual(as_sent("Open the log. Correction, open the config."), "Open the config.")
        self.assertEqual(as_sent("Slash compact."), "/compact")
        self.assertEqual(as_sent("Delete that, correction."), "")
        self.assertEqual(as_sent("Stop."), "Stop.")


class TabTitle(unittest.TestCase):
    def test_claude_titles_are_replaced_even_when_split(self):
        titles = Titles("<ours>")
        titles.put_back = float("inf")  # no periodic refresh in this test
        self.assertEqual(titles.filter("a\x1b]0;Local mod"), "a")
        self.assertEqual(titles.filter("el usage\x07b"), "b<ours>")
        self.assertEqual(titles.filter("c\x1b]2;x\x1b"), "c")
        self.assertEqual(titles.filter("\\d"), "d<ours>")
        self.assertEqual(titles.filter("\x1b[31mred"), "\x1b[31mred")


class Highlighting(unittest.TestCase):
    def test_removed_pieces_are_marked(self):
        self.assertEqual(heard_parts("No. Correction, open the uh log."),
                         [["No. Correction,", "deleted"], [" open the ", ""], ["uh", "filler"], [" log.", ""]])
        self.assertEqual(heard_parts("Open the log."), [])


if __name__ == "__main__":
    unittest.main()
