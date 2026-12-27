// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fitting a command's output into a result. Lines over
//! [`LINE_MAX`] characters are shortened first. Output that still does
//! not fit keeps its first 40 and last 60 parts in a hundred, cut at line
//! ends where one is near, around one line that says how much was left
//! out and where all of it is: kept for `result_read`, or nowhere.

use super::Output;
use harness_core::shell::{LINE_KEEP, LINE_MAX};

/// The least the note lines are given, whatever their size.
const NOTES: usize = 200;
/// How far a cut moves to reach a line end, in bytes.
const NEAR: usize = 200;

/// What the left-out line says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cut {
    /// The whole text is kept under this result id, for `result_read`.
    Kept(String),
    /// Nothing is kept.
    NotKept,
}

impl Cut {
    fn line(&self, n: usize) -> String {
        match self {
            Cut::Kept(id) => {
                format!("[{n} bytes left out here. Read all of it with result_read {id}.]")
            }
            Cut::NotKept => {
                format!("[{n} bytes left out here. Send long output to a file and read that.]")
            }
        }
    }
}

fn floor(s: &str, mut at: usize) -> usize {
    at = at.min(s.len());
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn ceil(s: &str, mut at: usize) -> usize {
    at = at.min(s.len());
    while !s.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// Lines over [`LINE_MAX`] characters cut to their first and last
/// [`LINE_KEEP`] characters, with `[...N characters...]` between.
pub fn shorten_lines(text: &str) -> String {
    let (head, tail) = LINE_KEEP;
    let mut out = String::with_capacity(text.len().min(1 << 20));
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let n = line.chars().count();
        if n <= LINE_MAX {
            out.push_str(line);
            continue;
        }
        let start: String = line.chars().take(head).collect();
        let end: String = line.chars().skip(n - tail).collect();
        let left = n - head - tail;
        out.push_str(&format!("{start}[...{left} characters...]{end}"));
    }
    out
}

/// The line that counts bytes the backend itself dropped.
fn dropped(omitted: u64) -> String {
    if omitted == 0 {
        return String::new();
    }
    format!("[{omitted} bytes of output were not kept.]\n")
}

/// Whether `output` fits `room` as it is (lines shortened): then
/// [`fit_with`] gives it whole and nothing needs keeping.
pub fn fits(output: &Output, room: usize) -> bool {
    dropped(output.omitted).len() + shorten_lines(&output.text).len() <= room
}

/// `output` in at most `room` bytes: whole, or head and tail around one
/// left-out line. Never splits a character; a first line counts what the
/// backend dropped.
pub fn fit_with(output: &Output, room: usize, cut: &Cut) -> String {
    let first = dropped(output.omitted);
    let text = shorten_lines(&output.text);
    if first.len() + text.len() <= room {
        return format!("{first}{text}");
    }
    let notes = first.len() + cut.line(text.len()).len() + 2;
    let keep = room.saturating_sub(notes.max(NOTES));
    let mut head = floor(&text, keep * 40 / 100);
    let mut tail = ceil(&text, text.len() - (keep - keep * 40 / 100));
    if let Some(at) = text[floor(&text, head.saturating_sub(NEAR))..head].rfind('\n') {
        head = floor(&text, head.saturating_sub(NEAR)) + at + 1;
    }
    let near = ceil(&text, tail + NEAR);
    if let Some(at) = text[tail..near].find('\n') {
        if tail + at + 1 < text.len() {
            tail += at + 1;
        }
    }
    let tail = tail.max(head);
    let mut out = String::with_capacity(room);
    out.push_str(&first);
    out.push_str(&text[..head]);
    if head > 0 && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&cut.line(tail - head));
    out.push('\n');
    out.push_str(&text[tail..]);
    out
}

/// `output` in at most `room` bytes, with nothing kept.
pub fn fit(output: &Output, room: usize) -> String {
    fit_with(output, room, &Cut::NotKept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_that_fits_is_kept_whole() {
        assert_eq!(fit(&Output::of("one\ntwo\n"), 64), "one\ntwo\n");
        assert_eq!(fit(&Output::of(""), 0), "");
    }

    // T-SHL-05-1
    #[test]
    fn a_cut_names_the_kept_result_or_says_nothing_is_kept() {
        let text: String = (0..400).map(|n| format!("line {n}\n")).collect();
        let kept = fit_with(
            &Output::of(text.clone()),
            1024,
            &Cut::Kept("cal_0003".into()),
        );
        let line = kept.lines().find(|l| l.starts_with('[')).unwrap();
        assert!(line.ends_with(" bytes left out here. Read all of it with result_read cal_0003.]"));
        let lost = fit(&Output::of(text), 1024);
        assert!(lost.contains(" bytes left out here. Send long output to a file and read that.]"));
    }

    // T-SHL-05-2
    #[test]
    fn long_output_keeps_its_head_and_tail_and_counts_the_rest() {
        let text: String = (0..400).map(|n| format!("line {n}\n")).collect();
        let got = fit(&Output::of(text.clone()), 1024);
        assert!(got.len() <= 1024, "{}", got.len());
        assert!(got.starts_with("line 0\nline 1\n"));
        assert!(got.ends_with("line 398\nline 399\n"));
        let note = got.lines().find(|l| l.starts_with('[')).unwrap();
        let n: usize = note[1..].split(' ').next().unwrap().parse().unwrap();
        // What is shown and what is counted add up to the whole.
        let shown = got.len() - note.len() - 1;
        assert_eq!(shown + n, text.len());
        // About 40 parts in a hundred before the line, 60 after, each cut
        // at a line end.
        let (head, tail) = got.split_once(note).unwrap();
        assert!(head.ends_with('\n') && tail.starts_with('\n'));
        let (h, t) = (head.len() as f64, tail.len() as f64);
        let share = h / (h + t);
        assert!((0.25..0.45).contains(&share), "{share}");
    }

    // T-SHL-05-3
    #[test]
    fn a_long_line_is_shortened_and_counted() {
        let line = "x".repeat(5000);
        let short = shorten_lines(&format!("{line}\nok\n"));
        assert_eq!(
            short,
            format!(
                "{}[...3500 characters...]{}\nok\n",
                "x".repeat(1000),
                "x".repeat(500)
            )
        );
        assert_eq!(shorten_lines("é".repeat(2000).as_str()), "é".repeat(2000));
        assert!(fits(&Output::of(format!("{line}\n")), 1600));
    }

    #[test]
    fn a_cut_never_splits_a_character_and_never_passes_the_room() {
        let text = "é😀a\n".repeat(700);
        for room in [0, 1, 199, 200, 201, 256, 1000, 1024, 2048, 4095] {
            for omitted in [0, 7, u64::MAX] {
                let out = Output {
                    text: text.clone(),
                    omitted,
                };
                for cut in [Cut::NotKept, Cut::Kept("cal_0001".into())] {
                    let got = fit_with(&out, room, &cut);
                    assert!(got.len() <= room.max(NOTES), "{room}: {}", got.len());
                }
            }
        }
        assert_eq!(fit(&Output::of(text.clone()), text.len()), text);
    }

    #[test]
    fn what_the_backend_dropped_is_said_first() {
        let out = Output {
            text: "tail\n".into(),
            omitted: 5000,
        };
        let got = fit(&out, 1024);
        assert_eq!(got, "[5000 bytes of output were not kept.]\ntail\n");
    }
}
