// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Lines that stand for content left out, like `// ... rest of code ...`:
//! a write or an edit that holds one would replace real text with the
//! placeholder, so it is refused.

const PHRASES: &[&str] = &[
    "rest of",
    "rest of file",
    "rest of the file",
    "rest of code",
    "rest of the code",
    "rest of method",
    "rest of methods",
    "unchanged",
    "unchanged code",
    "unchanged method",
    "unchanged methods",
    "existing code",
    "same as before",
];

const OPEN: &[&str] = &["<!--", "//", "/*", "--", "#", ";", "*"];
const CLOSE: &[&str] = &["*/", "-->"];
const PAIRS: &[(char, char)] = &[('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];

fn dots(s: &str) -> (usize, usize) {
    let lead = s.len() - s.trim_start_matches(['.', '\u{2026}']).len();
    let trail = s.len() - s.trim_end_matches(['.', '\u{2026}']).len();
    (lead, trail)
}

/// A run of three or more dots, or one or more ellipsis characters.
fn is_run(run: &str) -> bool {
    !run.is_empty() && (run.contains('\u{2026}') || run.len() >= 3)
}

/// Whether one line stands for omitted content.
pub fn is_placeholder(line: &str) -> bool {
    let mut s = line.trim();
    if let Some(m) = OPEN.iter().find(|m| s.starts_with(**m)) {
        s = &s[m.len()..];
    }
    if let Some(m) = CLOSE.iter().find(|m| s.ends_with(**m)) {
        s = &s[..s.len() - m.len()];
    }
    s = s.trim();
    for (a, b) in PAIRS {
        if let Some(inner) = s.strip_prefix(*a).and_then(|r| r.strip_suffix(*b)) {
            s = inner.trim();
            break;
        }
    }
    let (lead, trail) = dots(s);
    if !is_run(&s[..lead]) && !is_run(&s[s.len() - trail..]) {
        return false;
    }
    let core = s.trim_matches(|c: char| c == '.' || c == '\u{2026}' || c.is_whitespace());
    let words: Vec<String> = core.split_whitespace().map(str::to_lowercase).collect();
    PHRASES.contains(&words.join(" ").as_str())
}

/// The 1-based number of the first line of `text` that stands for
/// omitted content and is not (trimmed) a line of `known`.
pub fn placeholder_line(text: &str, known: &str) -> Option<usize> {
    let known: Vec<&str> = known.lines().map(str::trim).collect();
    text.lines()
        .position(|l| is_placeholder(l) && !known.contains(&l.trim()))
        .map(|i| i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_and_ordinary_lines() {
        for line in [
            "// ... rest of code ...",
            "# ...existing code",
            "/* … unchanged … */",
            "(... rest of the file)",
            "<!-- ... same as before -->",
        ] {
            assert!(is_placeholder(line), "{line}");
        }
        for line in [
            "print('loading...')",
            "// wait for the rest of the data...",
            "...",
            "rest of code",
            "// .. rest of code",
        ] {
            assert!(!is_placeholder(line), "{line}");
        }
        assert_eq!(
            placeholder_line("a\n# rest of file ...\n", "# rest of file ..."),
            None
        );
        assert_eq!(placeholder_line("a\n# rest of file ...\n", ""), Some(2));
    }
}
