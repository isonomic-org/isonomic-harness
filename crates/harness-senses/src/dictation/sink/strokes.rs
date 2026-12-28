// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Text cut into key events for the `Keys` method (rule 7.17.1).

/// One key event's worth of typing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stroke {
    /// At most 20 UTF-16 units; never half a surrogate pair.
    Text(Vec<u16>),
    /// One line break, sent as Shift+Return.
    LineBreak,
}

/// Most UTF-16 units in one key event.
const UNITS: usize = 20;

/// Split `text` for the Keys method: `\r\n`, `\n` and `\r` each give one
/// [`Stroke::LineBreak`]; the text between is cut into strokes of at most
/// 20 UTF-16 units, and a cut never splits a surrogate pair.
pub fn key_strokes(text: &str) -> Vec<Stroke> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['\r', '\n']) {
        push_text(&mut out, &rest[..at]);
        out.push(Stroke::LineBreak);
        let skip = if rest[at..].starts_with("\r\n") { 2 } else { 1 };
        rest = &rest[at + skip..];
    }
    push_text(&mut out, rest);
    out
}

fn push_text(out: &mut Vec<Stroke>, text: &str) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut start = 0;
    while start < units.len() {
        let mut end = (start + UNITS).min(units.len());
        if end < units.len() && (0xD800..0xDC00).contains(&units[end - 1]) {
            end -= 1;
        }
        out.push(Stroke::Text(units[start..end].to_vec()));
        start = end;
    }
}

#[cfg(test)]
#[path = "strokes_tests.rs"]
mod tests;
