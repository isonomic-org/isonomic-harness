// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! One page of display lines under its header: as many lines as fit the
//! cap with the longest header this file could have, at least one.

/// Which lines a read asks for.
#[derive(Clone, Copy, Debug)]
pub(super) enum Ask {
    /// From this display line, at most this many.
    From(usize, Option<usize>),
    /// The last this many.
    Tail(usize),
}

/// A page and where it is in the file.
pub(super) struct Page {
    /// The header, the lines, and any closing lines.
    pub text: String,
    /// The first display line shown, from 1.
    pub first: usize,
    /// The last display line shown.
    pub last: usize,
}

/// The digits of `n`.
fn width(n: usize) -> usize {
    n.to_string().len()
}

/// Page `lines`, which are display lines `from..` of a file of `total`
/// lines, under the header for `name` (the path and its note). `closing`
/// lines go after the last line of the file, and their room is kept on
/// every page.
pub(super) fn page(
    name: &str,
    lines: &[&str],
    from: usize,
    total: usize,
    ask: Ask,
    cap: usize,
    closing: &[String],
) -> Page {
    let w = "9".repeat(width(total + 1));
    let longest = format!("{name}, lines {w} to {w} of {w}. Go on with from_line = {w}.\n").len();
    let room = cap.saturating_sub(longest + closing.iter().map(String::len).sum::<usize>());
    let (start, end) = match ask {
        Ask::From(a, most) => {
            let i = a.saturating_sub(from);
            let most = most.unwrap_or(usize::MAX);
            let (mut used, mut j) = (0, i);
            while j < lines.len() && j - i < most && (j == i || used + lines[j].len() <= room) {
                used += lines[j].len();
                j += 1;
            }
            (i, j)
        }
        Ask::Tail(k) => {
            let (mut used, mut i) = (0, lines.len());
            while i > 0
                && lines.len() - i < k
                && (i == lines.len() || used + lines[i - 1].len() <= room)
            {
                used += lines[i - 1].len();
                i -= 1;
            }
            (i, lines.len())
        }
    };
    let (first, last) = (from + start, from + end - 1);
    let more = match last < total {
        true => format!(" Go on with from_line = {}.", last + 1),
        false => String::new(),
    };
    let mut text = format!("{name}, lines {first} to {last} of {total}.{more}\n");
    for l in &lines[start..end] {
        text.push_str(l);
    }
    if last == total {
        for c in closing {
            text.push_str(c);
        }
    }
    Page { text, first, last }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tail_and_a_first_page() {
        let lines: Vec<String> = (1..=10).map(|i| format!("l{i}\n")).collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let p = page("D/a.txt", &lines, 1, 10, Ask::Tail(3), 8192, &[]);
        assert_eq!(p.text, "D/a.txt, lines 8 to 10 of 10.\nl8\nl9\nl10\n");
        let p = page("D/a.txt", &lines, 1, 10, Ask::From(2, Some(2)), 8192, &[]);
        assert_eq!(
            p.text,
            "D/a.txt, lines 2 to 3 of 10. Go on with from_line = 4.\nl2\nl3\n"
        );
    }
}
