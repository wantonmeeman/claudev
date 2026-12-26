//! Turn Claude's Markdown into text that sounds right when read aloud.
use crate::re;

const MAX_ROWS: usize = 12;
const MAX_SPOKEN_CODE_LINES: usize = 2;

fn inline(text: &str) -> String {
    let steps = [
        (re!(r"!\[([^\]]*)\]\([^)]*\)"), "image ${1}"),
        (re!(r"\[([^\]]+)\]\([^)]*\)"), "${1}"), // [label](target) -> label
        (re!(r"https?://(?:www\.)?([^/\s)>]+)[^\s)>]*"), "a link to ${1}"),
        // long paths -> file name only; "file.py:42" -> "file.py line 42"
        (re!(r"(?:[A-Za-z]:|~)?(?:[\w.\-]*[\\/]){2,}([\w.\-]+)"), "${1}"),
        (re!(r"(\.[A-Za-z]{1,5}):(\d+)"), "${1} line ${2}"),
        (re!(r"`([^`]*)`"), "${1}"),
        (re!(r"(\*\*|__|~~)(.+?)\1"), "${2}"),
        (re!(r"(?<![\w*])\*(?!\s)([^*]+?)\*(?![\w*])"), "${1}"),
        (re!(r"(?<!\w)_(?!\s)([^_]+?)_(?!\w)"), "${1}"),
        (re!(r"\s*(?:->|→|=>)\s*"), " to "),
        (re!(r"~(?=\d)"), "about "),
        (re!(r"[✅✓]"), "yes "),
        (re!(r"[❌✗]"), "no "),
        (re!(r"<[^>\n]+>"), ""),
        (re!(r"[\x{1F000}-\x{1FAFF}\x{2600}-\x{27BF}\x{FE0F}]"), ""),
        (re!(r"[ \t]+"), " "),
    ];
    let mut text = text.to_string();
    for (pattern, replacement) in steps {
        text = pattern.replace_all(&text, replacement).into_owned();
    }
    text.trim().to_string()
}

fn sentence(text: String) -> String {
    if text.is_empty() || text.ends_with(['.', '!', '?', ':', ';', ',']) { text } else { text + "." }
}

fn cells(line: &str) -> Vec<String> {
    let mut line = line.trim();
    line = line.strip_prefix('|').unwrap_or(line);
    if !line.ends_with("\\|") {
        line = line.strip_suffix('|').unwrap_or(line);
    }
    let mut cells = vec![String::new()];
    let mut escaped = false;
    for c in line.chars() {
        match c {
            '|' if escaped => {
                let last = cells.last_mut().expect("never empty");
                last.pop();
                last.push('|');
            }
            '|' => cells.push(String::new()),
            _ => cells.last_mut().expect("never empty").push(c),
        }
        escaped = c == '\\';
    }
    cells.iter().map(|cell| inline(cell)).collect()
}

fn is_divider(line: &str) -> bool {
    line.contains('|') && line.contains('-') && line.chars().all(|c| c.is_whitespace() || "|:-".contains(c))
}

fn table(header: &[String], rows: &[Vec<String>]) -> Vec<String> {
    let plural = if rows.len() == 1 { "" } else { "s" };
    let mut out = vec![format!("Table, {} row{plural}. Columns: {}.", rows.len(), header.join(", "))];
    for row in rows.iter().take(MAX_ROWS) {
        let first = row.first().cloned().unwrap_or_default();
        let rest: Vec<String> = header.iter().zip(row).skip(1).filter(|(_, v)| !v.is_empty())
            .map(|(h, v)| format!("{h}: {v}")).collect();
        out.push(sentence(if rest.is_empty() { first } else { format!("{first}. {}", rest.join("; ")) }));
    }
    if rows.len() > MAX_ROWS {
        out.push(format!("{} more rows are on screen.", rows.len() - MAX_ROWS));
    }
    out.push("End of table.".to_string());
    out
}

pub fn to_speech(markdown: &str) -> String {
    let markdown = markdown.replace("\r\n", "\n");
    let lines: Vec<&str> = markdown.split('\n').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Ok(Some(fence)) = re!(r"^\s*(`{3,}|~{3,})\s*([\w+#.\-]*)").captures(line) {
            let (mark, lang) = (&fence[1], &fence[2]);
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim().starts_with(mark) {
                if !lines[i].trim().is_empty() {
                    code.push(lines[i].trim().to_string());
                }
                i += 1;
            }
            i += 1;
            if code.len() <= MAX_SPOKEN_CODE_LINES {
                out.extend(code.into_iter().map(sentence));
            } else {
                let lang = if lang.is_empty() { "code" } else { lang };
                out.push(format!("Skipping {} lines of {lang}.", code.len()));
            }
            continue;
        }
        if line.contains('|') && i + 1 < lines.len() && is_divider(lines[i + 1]) {
            let header = cells(line);
            let mut rows = Vec::new();
            i += 2;
            while i < lines.len() && lines[i].contains('|') && !lines[i].trim().is_empty() {
                rows.push(cells(lines[i]));
                i += 1;
            }
            out.extend(table(&header, &rows));
            continue;
        }
        i += 1;
        if re!(r"^\s*([-*_])(\s*\1){2,}\s*$").is_match(line).unwrap_or(false) {
            continue;
        }
        let line = re!(r"^\s*(#{1,6}|>+)\s*").replace(line, "");
        let line = re!(r"^\s*[-*+]\s+(\[[ xX]\]\s+)?").replace(&line, "");
        let text = inline(&line);
        if !text.is_empty() {
            out.push(sentence(text));
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::to_speech;

    #[test]
    fn tables() {
        let said = to_speech("| Model | Speed |\n|---|---:|\n| **Qwen** | ~45 tok/s |\n| Opus | fast |");
        assert!(said.contains("Table, 2 rows. Columns: Model, Speed."), "{said}");
        assert!(said.contains("Qwen. Speed: about 45 tok/s."), "{said}");
        assert!(!said.contains('|') && !said.contains("---"));
        let rows: Vec<String> = (0..30).map(|n| format!("{n}|x")).collect();
        assert!(to_speech(&format!("a|b\n-|-\n{}", rows.join("\n"))).contains("18 more rows"));
    }

    #[test]
    fn code_and_noise() {
        assert_eq!(to_speech("```python\na=1\nb=2\nc=3\n```"), "Skipping 3 lines of python.");
        assert_eq!(to_speech("```\ngit status\n```"), "git status.");
        assert_eq!(to_speech("```\n1\n2\n3"), "Skipping 3 lines of code.");
        let said = to_speech("## Done\n- see [the file](a/b.py) at `C:\\Users\\me\\x\\bridge.py:12`\n\n---\n\
                              > https://www.example.com/a/b?c=1 → **ok** ✅");
        assert_eq!(said, "Done.\nsee the file at bridge.py line 12.\na link to example.com to ok yes.");
        assert_eq!(to_speech("set my_var_name now"), "set my_var_name now.");
        assert_eq!(to_speech("\n\n"), "");
    }
}
