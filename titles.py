"""Keeps the terminal tab titled "<icon> <number>, <name>" while Claude is running in it."""
import re
import time

TITLE = re.compile(r"\x1b\][012];[^\x07\x1b]*(?:\x07|\x1b\\)")  # "set the window title" sequences


class Titles:
    """Keep the tab title ours: drop the ones in Claude's output, and put ours back now and then."""

    PARTIAL = re.compile(r"\x1b(?:\](?:[012](?:;[^\x07\x1b]*\x1b?)?)?)?$")  # a title cut off mid-way

    def __init__(self, title):
        self.title, self.held, self.put_back = title, "", 0.0

    def filter(self, data):
        data = self.held + data
        cut = self.PARTIAL.search(data)
        self.held = data[cut.start():] if cut else ""
        data, renamed = TITLE.subn("", data[:cut.start()] if cut else data)
        plain_end = not re.search(r"\x1b[^a-zA-Z\x07]*$", data)  # not inside another sequence
        if renamed or plain_end and time.time() - self.put_back > 2:
            self.put_back = time.time()
            data += self.title
        return data
