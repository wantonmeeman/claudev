import unittest
from pathlib import Path
from unittest import mock

from client import Client, key_name, keys_of, newer, remote_command, settings
from terminals import VERSION


class Client_(unittest.TestCase):
    def make(self, *flags):
        sent = []
        microphone = mock.Mock()
        microphone.stop.return_value = bytes(20000)
        client = Client(settings(list(flags), {}), sent.append, mock.Mock(), microphone)
        return client, sent, microphone

    def test_flags_override_config(self):
        options = settings(["-m", "toggle"], {"mode": "hold", "talkkey": "F8"})
        self.assertEqual((options.mode, options.talkkey), ("toggle", "F8"))

    def test_bindings(self):
        self.assertEqual(keys_of("Ctrl+PageUp"), {"ctrl", "page_up"})
        self.assertEqual(keys_of("~"), {"`"})

    def test_bad_settings_are_refused(self):
        for config in ({"mode": "tap"}, {"rate": 11}, {"volume": "loud"}, {"talkkey": "F88x"}):
            with self.assertRaises(SystemExit, msg=config):
                settings([], config)
        self.assertEqual(settings([], {"rate": "7", "talkkey": "Ctrl+F8"}).rate, 7)

    def test_newer_host(self):
        self.assertTrue(newer("1.10.0", "1.9.0"))
        for theirs in ("1.9.0", "1.8.5", None):
            self.assertFalse(newer(theirs, "1.9.0"), theirs)

    def test_windows_client_has_the_same_version(self):
        script = (Path(__file__).parent.parent / "claude-voice.ps1").read_text(encoding="utf-8")
        self.assertIn(f'$version = "{VERSION}"', script)

    def test_key_names(self):
        for char, name in (("~", "`"), ("V", "v"), ("\x16", "v")):
            self.assertEqual(key_name(mock.Mock(char=char)), name)

    def test_remote_command_follows_the_host(self):
        self.assertIn(".venv/bin/python", remote_command("Linux\n"))
        self.assertIn("Scripts", remote_command(""))

    def test_hold_sends_on_release_and_ignores_key_repeat(self):
        client, sent, microphone = self.make()
        client.press("`")
        client.press("`")
        self.assertEqual(sent, [])
        client.release("`")
        self.assertEqual([message["type"] for message in sent], ["audio"])
        microphone.start.assert_called_once()

    def test_toggle_sends_on_second_press(self):
        client, sent, _ = self.make("-m", "toggle")
        client.press("`")
        client.release("`")
        self.assertEqual(sent, [])
        client.press("`")
        self.assertEqual(len(sent), 1)

    def test_replies_wait_while_you_talk_and_stay_silent_when_off(self):
        client, _, _ = self.make("-u")
        client.press("`")
        client.receive({"type": "say", "text": "Done."})
        client.speaker.say.assert_not_called()
        client.release("`")
        client.speaker.say.assert_called_once_with("Done.")
        quiet, _, _ = self.make()
        quiet.receive({"type": "say", "text": "Done."})
        quiet.speaker.say.assert_not_called()


if __name__ == "__main__":
    unittest.main()
