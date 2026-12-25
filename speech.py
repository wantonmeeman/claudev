"""Turn Claude's Markdown into text that sounds right when read aloud."""
import re

MAX_ROWS = 12
MAX_SPOKEN_CODE_LINES = 2


def _inline(text):
    text = re.sub(r"!\[([^\]]*)\]\([^)]*\)", r"image \1", text)
    # [label](target) -> label
    text = re.sub(r"\[([^\]]+)\]\([^)]*\)", r"\1", text)
    text = re.sub(r"https?://(?:www\.)?([^/\s)>]+)[^\s)>]*", r"a link to \1", text)
    # long paths -> file name only; "file.py:42" -> "file.py line 42"
    text = re.sub(r"(?:[A-Za-z]:|~)?(?:[\w.\-]*[\\/]){2,}([\w.\-]+)", r"\1", text)
    text = re.sub(r"(\.[A-Za-z]{1,5}):(\d+)", r"\1 line \2", text)
    text = re.sub(r"`([^`]*)`", r"\1", text)
    text = re.sub(r"(\*\*|__|~~)(.+?)\1", r"\2", text)
    text = re.sub(r"(?<![\w*])\*(?!\s)([^*]+?)\*(?![\w*])", r"\1", text)
    text = re.sub(r"(?<!\w)_(?!\s)([^_]+?)_(?!\w)", r"\1", text)
    text = re.sub(r"\s*(?:->|→|=>)\s*", " to ", text)
    text = re.sub(r"~(?=\d)", "about ", text)
    text = text.replace("✅", "yes ").replace("✓", "yes ").replace("❌", "no ").replace("✗", "no ")
    text = re.sub(r"<[^>\n]+>", "", text)
    text = re.sub(r"[\U0001F000-\U0001FAFF\u2600-\u27BF\uFE0F]", "", text)
    return re.sub(r"[ \t]+", " ", text).strip()


def _sentence(text):
    return text if not text or text[-1] in ".!?:;," else text + "."


def _cells(line):
    line = line.strip()
    line = line[1:] if line.startswith("|") else line
    line = line[:-1] if line.endswith("|") and not line.endswith("\\|") else line
    return [_inline(c.replace("\\|", "|")) for c in re.split(r"(?<!\\)\|", line)]


def _is_divider(line):
    return "|" in line and "-" in line and re.fullmatch(r"[\s|:\-]+", line) is not None


def _table(header, rows):
    out = [f"Table, {len(rows)} row{'s' * (len(rows) != 1)}. Columns: {', '.join(header)}."]
    for row in rows[:MAX_ROWS]:
        first = row[0] if row else ""
        rest = [f"{h}: {v}" for h, v in zip(header[1:], row[1:], strict=False) if v]
        out.append(_sentence(f"{first}. " + "; ".join(rest) if rest else first))
    if len(rows) > MAX_ROWS:
        out.append(f"{len(rows) - MAX_ROWS} more rows are on screen.")
    out.append("End of table.")
    return out


def to_speech(markdown):
    lines = markdown.replace("\r\n", "\n").split("\n")
    out = []
    i = 0
    while i < len(lines):
        line = lines[i]
        fence = re.match(r"\s*(`{3,}|~{3,})\s*([\w+#.\-]*)", line)
        if fence:
            mark, lang = fence.group(1), fence.group(2)
            body = []
            i += 1
            while i < len(lines) and not lines[i].strip().startswith(mark):
                body.append(lines[i])
                i += 1
            i += 1
            code = [c.strip() for c in body if c.strip()]
            if len(code) <= MAX_SPOKEN_CODE_LINES:
                out.extend(_sentence(c) for c in code)
            else:
                out.append(f"Skipping {len(code)} lines of {lang or 'code'}.")
            continue
        if "|" in line and i + 1 < len(lines) and _is_divider(lines[i + 1]):
            header = _cells(line)
            rows = []
            i += 2
            while i < len(lines) and "|" in lines[i] and lines[i].strip():
                rows.append(_cells(lines[i]))
                i += 1
            out.extend(_table(header, rows))
            continue
        i += 1
        if re.fullmatch(r"\s*([-*_])(\s*\1){2,}\s*", line):
            continue
        line = re.sub(r"^\s*(#{1,6}|>+)\s*", "", line)
        line = re.sub(r"^\s*[-*+]\s+(\[[ xX]\]\s+)?", "", line)
        text = _inline(line)
        if text:
            out.append(_sentence(text))
    return "\n".join(out)
