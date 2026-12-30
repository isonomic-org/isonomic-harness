// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen part of a turn's context (rule LIV-03): its lines, its cap
//! by hardware profile, and the cut that keeps whole lines, centred on the
//! selection when there is one.

use super::glance::{escaped, glance_hash, Glance};
use harness_core::frame::defuse;
use harness_core::screen::{ScreenNote, SCREEN_HEADER};
use harness_core::text::shows;
use harness_core::Profile;

/// The longest `App:` line, in bytes.
const APP_LINE_BYTES: usize = 400;
/// How much of the selection finds the line the cut centres on.
const CENTRE_CHARS: usize = 40;

/// The most bytes a screen part may have. `beside_transcript` halves it.
pub fn screen_cap(profile: &Profile, beside_transcript: bool) -> usize {
    let cap = match profile {
        Profile::Intel | Profile::Low => 1_200,
        Profile::High => 8_192,
        _ => 4_096,
    };
    match beside_transcript {
        true => cap / 2,
        false => cap,
    }
}

/// A screen part ready for the context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// The part's text.
    pub text: String,
    /// Window lines kept.
    pub shown: u32,
    /// Window lines in the glance.
    pub lines: u32,
}

/// `text` cut at a character boundary so that it and `extra` bytes after
/// it fit in `max` bytes, ending in `…` when cut.
fn shortened(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let room = max.saturating_sub('…'.len_utf8());
    let mut end = room.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

/// Outside text made safe for the part: escaped, so it holds no quote,
/// then defused.
fn clean(text: &str) -> String {
    defuse(&escaped(&visible(text)))
}

/// Outside text defused as framed text is, and with no character that
/// does not show anywhere in it ([`shows`]): a zero-width or tag
/// character hides nothing in the part. The hidden characters go first,
/// so one split inside a mark cannot rejoin it after the defuse.
fn defused(text: &str) -> String {
    defuse(&visible(text))
}

/// `text` without the characters that do not show ([`shows`]).
fn visible(text: &str) -> String {
    text.chars().filter(|c| shows(*c)).collect()
}

/// `App: "<app>". Window: "<window>".`, at most 400 bytes. The quotes keep
/// an app's name from posing as more of the line.
fn app_line(app: &str, window: &str) -> String {
    let head = format!("App: \"{app}\". Window: \"");
    let room = APP_LINE_BYTES.saturating_sub(head.len() + 2);
    format!("{head}{}\".", shortened(window, room))
}

/// `Selected: "<selection>"`, at most `max` bytes.
fn selected_line(selection: &str, max: usize) -> String {
    let flat = clean(&selection.replace(['\n', '\r'], " "));
    let room = max.saturating_sub("Selected: \"\"".len());
    format!("Selected: \"{}\"", shortened(&flat, room))
}

/// Which window lines to keep, in window order, within `room` bytes, each
/// costing its length and a line break. Lines longer than `longest` are
/// never kept.
fn keep(lines: &[&str], room: usize, longest: usize, centre: Option<usize>) -> Vec<usize> {
    let fits = |i: usize| lines[i].len() <= longest;
    let cost = |i: usize| lines[i].len() + 1;
    let mut used = 0;
    let mut kept = Vec::new();
    let Some(c) = centre.filter(|c| fits(*c) && cost(*c) <= room) else {
        // From the top, passing over lines that never fit.
        for i in (0..lines.len()).filter(|i| fits(*i)) {
            if used + cost(i) > room {
                break;
            }
            used += cost(i);
            kept.push(i);
        }
        return kept;
    };
    used += cost(c);
    kept.push(c);
    let (mut before, mut after) = (Some(c), Some(c));
    while before.is_some() || after.is_some() {
        if let Some(b) = before {
            before = b
                .checked_sub(1)
                .filter(|i| fits(*i) && used + cost(*i) <= room);
            if let Some(i) = before {
                used += cost(i);
                kept.push(i);
            }
        }
        if let Some(a) = after {
            after = Some(a + 1).filter(|i| *i < lines.len() && fits(*i) && used + cost(*i) <= room);
            if let Some(i) = after {
                used += cost(i);
                kept.push(i);
            }
        }
    }
    kept.sort_unstable();
    kept
}

/// Build the part of a prepared glance within `cap` bytes.
pub fn screen_part(g: &Glance, cap: usize) -> Part {
    let app = clean(&g.app);
    if g.excluded {
        let text = format!("{SCREEN_HEADER}\nApp: \"{app}\" (excluded; not read)");
        return Part {
            text,
            shown: 0,
            lines: 0,
        };
    }
    let mut head = vec![SCREEN_HEADER.to_owned(), app_line(&app, &clean(&g.window))];
    let selection = g.selection.as_deref().filter(|s| !s.is_empty());
    if let Some(s) = selection {
        head.push(selected_line(s, cap / 3));
    }
    let text = defused(&g.text);
    let lines: Vec<&str> = text.lines().collect();
    let m = lines.len();
    let used: usize = head.iter().map(|l| l.len() + 1).sum();
    let room = cap.saturating_sub(used);
    if text.len() <= room {
        head.extend(lines.iter().map(|l| (*l).to_owned()));
        return Part {
            text: head.join("\n"),
            shown: m as u32,
            lines: m as u32,
        };
    }
    let reserve = format!("(cut: {m} of {m} lines shown)").len() + 1;
    let room = room.saturating_sub(reserve);
    let needle: Option<String> = selection.map(|s| {
        defused(s)
            .replace(['\n', '\r'], " ")
            .chars()
            .take(CENTRE_CHARS)
            .collect()
    });
    let centre = needle.and_then(|n| lines.iter().position(|l| l.contains(n.as_str())));
    let kept = keep(&lines, room, room.saturating_sub(1), centre);
    head.extend(kept.iter().map(|i| lines[*i].to_owned()));
    head.push(format!("(cut: {} of {m} lines shown)", kept.len()));
    Part {
        text: head.join("\n"),
        shown: kept.len() as u32,
        lines: m as u32,
    }
}

/// The context record of a prepared glance: the note with `text` set to the
/// part, `bytes` to its length, the hash, `redacted` and `at`.
pub fn note_for(g: &Glance, cap: usize, redacted: u32) -> ScreenNote {
    let part = screen_part(g, cap);
    ScreenNote {
        app: clean(&g.app),
        bundle: g.bundle.clone(),
        window: clean(&g.window),
        source: g.source.as_str().to_owned(),
        bytes: part.text.len() as u32,
        hash: glance_hash(g),
        unchanged: false,
        excluded: g.excluded,
        redacted,
        at: g.at,
        text: part.text,
    }
}
