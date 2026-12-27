// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Moving a replacement from the indentation `find` used to the file's
//! own, so an edit typed with four spaces lands in a file indented with a
//! tab or eight spaces as the file has it.

/// The leading run of spaces and tabs.
pub fn lead(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// Whether a line is empty or only spaces and tabs.
pub fn blank(line: &str) -> bool {
    lead(line).len() == line.trim_end_matches(['\r', '\n']).len()
}

/// The leading run of the first line that is not blank.
pub fn first_lead(text: &str) -> &str {
    text.split('\n').find(|l| !blank(l)).map_or("", lead)
}

/// `replace` moved from find's indentation `q` to the file's `f`: every
/// line that is not blank and starts with `q` has that prefix replaced by
/// `f` (with `q` empty, `f` goes in front); other lines stay as written.
pub fn fit(replace: &str, q: &str, f: &str) -> String {
    let mut out = String::with_capacity(replace.len() + 16);
    for (i, line) in replace.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        match line.strip_prefix(q) {
            Some(rest) if !blank(line) => {
                out.push_str(f);
                out.push_str(rest);
            }
            _ => out.push_str(line),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_move_to_the_files_indentation() {
        assert_eq!(
            fit("    x = 2\n    return x", "    ", "        "),
            "        x = 2\n        return x"
        );
        assert_eq!(fit("  bar()\n\n  baz()", "  ", "\t"), "\tbar()\n\n\tbaz()");
        assert_eq!(fit("a\nb", "", "  "), "  a\n  b");
        assert_eq!(fit("odd\n  b", "  ", "\t"), "odd\n\tb");
        assert_eq!(first_lead("\n   x\n"), "   ");
    }
}
