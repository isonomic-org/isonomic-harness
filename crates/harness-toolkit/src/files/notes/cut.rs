// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Neutralising and cutting an instruction file's text (MEM-25, MEM-26).

use harness_core::text::{plain, shows};

/// The line prefixes [`neutralise`] quotes: the harness's own headings
/// and notices, which a file must not imitate.
pub const HEADINGS: &[&str] = &[
    "Notes from the folder",
    "Notes from \"",
    "The notes from",
    "What you remember about the person",
    "Your own notes",
    "Linked folders:",
    "(cut:",
    "(notes in",
    "(more notes",
    "[Notice]",
    "The person changed what you remember",
];

/// The notice line stays within this many bytes.
const NOTICE_MAX: usize = 120;

/// Line feeds only, no character that does not show, imitated headings
/// quoted with `> `: a line whose lookalikes read as ASCII
/// ([`plain`]) starts, after any white space, with one of [`HEADINGS`].
/// Nothing else is interpreted.
pub fn neutralise(text: &str) -> String {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n");
    let visible: String = unified.chars().filter(|&c| shows(c)).collect();
    let lines: Vec<String> = visible
        .split('\n')
        .map(|line| {
            let read = plain(line);
            let bare = read.trim_start_matches(char::is_whitespace);
            if HEADINGS.iter().any(|h| bare.starts_with(h)) {
                format!("> {line}")
            } else {
                line.to_owned()
            }
        })
        .collect();
    lines.join("\n")
}

/// How many bytes of `text` are placed under `cap`: all of it, else up
/// to and with the last line feed within the cap, else the last
/// character boundary within it.
pub(crate) fn shown(text: &str, cap: usize) -> usize {
    if text.len() <= cap {
        return text.len();
    }
    if let Some(at) = text.as_bytes()[..cap].iter().rposition(|&b| b == b'\n') {
        return at + 1;
    }
    (0..=cap)
        .rev()
        .find(|&i| text.is_char_boundary(i))
        .unwrap_or(0)
}

/// A folder label, with a directory inside it, as notices show it.
pub(crate) fn label(folder: &str, dir: &str) -> String {
    let folder = harness_core::notes::shown_label(folder);
    match dir {
        "" => folder,
        dir => format!("{folder}/{dir}"),
    }
}

/// The text within `cap` and, when cut, the notice line after it.
pub fn cut_notes(text: &str, cap: usize, label: &str, name: &str, read_offered: bool) -> String {
    let n = shown(text, cap);
    if n == text.len() {
        return text.to_owned();
    }
    let total = text.len();
    let notice = |label: &str| match read_offered {
        true => format!("(cut: {n} of {total} bytes; read_file \"{label}/{name}\" shows the rest)"),
        false => format!("(cut: {n} of {total} bytes)"),
    };
    let mut line = notice(label);
    if line.len() > NOTICE_MAX {
        let keep = label.len().saturating_sub(line.len() - NOTICE_MAX);
        let keep = (0..=keep)
            .rev()
            .find(|&i| label.is_char_boundary(i))
            .unwrap_or(0);
        line = notice(&label[..keep]);
    }
    let mut out = text[..n].to_owned();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&line);
    out
}
