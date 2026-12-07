// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fitting a command's output into a result. Output cannot be paged: what
//! a command wrote is gone once read. So output that does not fit keeps
//! its beginning and its end, with one line between that says how much
//! was left out and how to get all of it.

use super::Output;

/// The most the note lines can take, whatever the counts.
const NOTES: usize = 200;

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

/// `output` in at most `room` bytes. Text that fits is returned as it is.
/// Text that does not keeps its first and last parts, cut at character
/// boundaries, around a line that counts the bytes left out. Bytes the
/// backend itself dropped are counted on a first line.
pub fn fit(output: &Output, room: usize) -> String {
    let text = output.text.as_str();
    let dropped = if output.omitted > 0 {
        format!(
            "[{} bytes of output were not kept. Send long output to a file and read that.]\n",
            output.omitted
        )
    } else {
        String::new()
    };
    if dropped.len() + text.len() <= room {
        return format!("{dropped}{text}");
    }
    let keep = room.saturating_sub(NOTES);
    let head = floor(text, keep / 2);
    let tail = ceil(text, text.len() - (keep - keep / 2));
    let tail = tail.max(head);
    let left_out = tail - head;
    let mut out = String::with_capacity(room);
    out.push_str(&text[..head]);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!(
        "[{left_out} bytes left out here. Send long output to a file and read that.]\n"
    ));
    if output.omitted > 0 {
        out.push_str(&format!("[{} more bytes were not kept.]\n", output.omitted));
    }
    out.push_str(&text[tail..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_that_fits_is_kept_whole() {
        assert_eq!(fit(&Output::of("one\ntwo\n"), 64), "one\ntwo\n");
        assert_eq!(fit(&Output::of(""), 0), "");
    }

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
        assert!(shown + n >= text.len() && shown + n <= text.len() + 1);
    }

    #[test]
    fn a_cut_never_splits_a_character_and_never_passes_the_room() {
        let text = "é😀a".repeat(700);
        for room in [0, 1, 199, 200, 201, 256, 1000, 1024, 2048, 4095] {
            for omitted in [0, 7, u64::MAX] {
                let out = Output {
                    text: text.clone(),
                    omitted,
                };
                let got = fit(&out, room);
                assert!(got.len() <= room.max(NOTES), "{room}: {}", got.len());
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
        assert!(got.starts_with("[5000 bytes of output were not kept."));
        assert!(got.ends_with("tail\n"));
    }
}
