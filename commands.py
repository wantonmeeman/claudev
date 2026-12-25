"""What the spoken words mean: filler removal, "correction" and the voice controls. Pure functions."""
import re

# Hesitation sounds only. "am", "er" inside words, "uh-huh" and "5 mm" are left alone.
FILLER = re.compile(r"(?<![\w-])(?:u+m+|u+h+m*|e+r+m*|a+h+|h+m+)(?![\w-])[,.…]*", re.IGNORECASE)


def remove_fillers(text):
    cleaned = FILLER.sub("", text)
    if cleaned == text:
        return text
    cleaned = re.sub(r"\s+", " ", cleaned)
    cleaned = re.sub(r" (?=[,.;:!?])", "", cleaned).strip(" ,.;:")
    if not cleaned:
        return ""
    end = text.rstrip()[-1] if text.rstrip()[-1] in ".?!" else ""
    return cleaned[0].upper() + cleaned[1:] + ("" if cleaned[-1] in ".?!" else end)


def correct(text):
    """Drop everything up to the last spoken "correction". Returns (what is left, whether it was said)."""
    parts = re.split(r"\bcorrection\b", text, flags=re.IGNORECASE)
    if len(parts) == 1:
        return text, False
    rest = parts[-1].lstrip(" ,.;:!?-").strip()
    return rest[:1].upper() + rest[1:], True


def parse_command(text):
    """Spoken controls. Returns (action, argument); ("prompt", text) is anything else."""
    said = text.strip().rstrip(".!?").strip()
    lower = said.lower()
    if re.fullmatch(r"(stop|interrupt)( claude)?", lower):
        return "interrupt", ""
    switch = re.fullmatch(r"switch to (?:the )?(.+?)(?: terminal| session)?", lower)
    if switch and len(switch.group(1).split()) <= 4:
        return "switch", switch.group(1)
    if re.fullmatch(r"(which|what|list) (terminal|session)s?( am i (on|in))?", lower):
        return "list", ""
    slash = re.fullmatch(r"slash ([a-z][\w-]*)[,.]?(?: (.+))?", lower)
    if slash:
        return "prompt", "/" + " ".join(p for p in slash.groups() if p)
    return "prompt", text.strip()


def as_sent(text):
    """What to show as "You:": exactly what Claude receives. Voice controls are shown as spoken."""
    text = correct(text)[0]
    action, argument = parse_command(text)
    return argument if action == "prompt" else text


def heard_parts(raw):
    """What was heard, cut into [text, kind] pieces so the client can highlight what was not sent.

    kind is "deleted", "filler" or "" for kept words. Empty if nothing was removed.
    """
    parts = []
    deleted = re.match(r"(?is)(.*\bcorrection\b[,.;:!?]*)", raw)
    if deleted:
        parts.append([deleted.group(1), "deleted"])
        raw = raw[deleted.end():]
    end = 0
    for filler in FILLER.finditer(raw):
        parts += [[raw[end:filler.start()], ""], [filler.group(), "filler"]]
        end = filler.end()
    if not parts:
        return []
    return [part for part in [*parts, [raw[end:], ""]] if part[0]]
