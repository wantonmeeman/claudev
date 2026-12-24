import unittest

from speech import to_speech


class ToSpeech(unittest.TestCase):
    def test_table(self):
        said = to_speech("| Model | Speed |\n|---|---:|\n| **Qwen** | ~45 tok/s |\n| Opus | fast |")
        self.assertIn("Table, 2 rows. Columns: Model, Speed.", said)
        self.assertIn("Qwen. Speed: about 45 tok/s.", said)
        self.assertNotIn("|", said)
        self.assertNotIn("---", said)

    def test_long_table_is_cut(self):
        said = to_speech("a|b\n-|-\n" + "\n".join(f"{n}|x" for n in range(30)))
        self.assertIn("18 more rows", said)

    def test_long_code_is_skipped_short_is_read(self):
        self.assertEqual(to_speech("```python\na=1\nb=2\nc=3\n```"), "Skipping 3 lines of python.")
        self.assertEqual(to_speech("```\ngit status\n```"), "git status.")

    def test_unclosed_fence(self):
        self.assertEqual(to_speech("```\n1\n2\n3"), "Skipping 3 lines of code.")

    def test_markdown_noise(self):
        said = to_speech("## Done\n- see [the file](a/b.py) at `C:\\Users\\me\\x\\bridge.py:12`\n\n---\n"
                         "> https://www.example.com/a/b?c=1 → **ok** ✅")
        self.assertEqual(said, "Done.\nsee the file at bridge.py line 12.\na link to example.com to ok yes.")

    def test_underscores_in_names_survive(self):
        self.assertEqual(to_speech("set my_var_name now"), "set my_var_name now.")

    def test_empty(self):
        self.assertEqual(to_speech("\n\n"), "")


if __name__ == "__main__":
    unittest.main()
