import io
import unittest
from contextlib import redirect_stdout
from unittest import mock

import doctor


class Doctor(unittest.TestCase):
    def run_with(self, host, talk, *roles):
        groups = {"Host": [(host, "a", "b")], "Talk": [(talk, "c", "d")]}
        with mock.patch.object(doctor, "checks", return_value=groups), redirect_stdout(io.StringIO()):
            return doctor.main(roles)

    def test_a_server_needs_no_microphone(self):
        self.assertEqual(self.run_with(True, False), 0)
        self.assertEqual(self.run_with(True, False, "host"), 0)
        self.assertEqual(self.run_with(True, False, "client"), 1)
        self.assertEqual(self.run_with(False, False), 1)


if __name__ == "__main__":
    unittest.main()
