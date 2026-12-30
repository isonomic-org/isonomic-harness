// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The texts of `session_search`, one per shape. Dates are UTC; a title
//! is clipped to 80 bytes, and no title reads `Untitled`. Every passage
//! is prefixed `you:` or `assistant:` so old text reads as a record.

use harness_core::search::{SessionHit, SessionLine};
use harness_core::text::{prefix, utc_day, utc_minute};
use harness_log::search::passage;

/// Hits a discovery shows; one more only sets the "More match" line.
pub const SHOWN: usize = 5;
/// The most bytes of a within result before it stops adding lines.
pub const WITHIN_MAX: usize = 65_536;
/// The last line of a discovery and a recent list.
const READ_ONE: &str = "To read one: session_search with session.";

fn title(t: Option<&str>) -> &str {
    match t.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => prefix(t, 80),
        None => "Untitled",
    }
}

fn row(n: usize, h: &SessionHit) -> String {
    let day = utc_day(h.updated_at);
    format!("{n}. {} | {day} | {}", h.session, title(h.title.as_deref()))
}

/// `2 conversations match (newest first):`, a row and a passage per hit,
/// then the way to read one.
pub fn discovery(hits: &[SessionHit]) -> String {
    let shown = &hits[..hits.len().min(SHOWN)];
    let mut out = match shown.len() {
        1 => "1 conversation matches (newest first):".to_owned(),
        n => format!("{n} conversations match (newest first):"),
    };
    for (i, h) in shown.iter().enumerate() {
        out.push('\n');
        out.push_str(&row(i + 1, h));
        out.push_str(&format!("\n   {}: {}", h.speaker.as_str(), h.passage));
    }
    if hits.len() > SHOWN {
        out.push_str("\nMore match: add a word to narrow.");
    }
    out.push('\n');
    out.push_str(READ_ONE);
    out
}

fn line(at: u64, speaker: &str, text: &str) -> String {
    format!("[{}] {speaker}: {text}", utc_minute(at))
}

/// `<header> | 3 matches`, then one line per match in log order, at most
/// [`WITHIN_MAX`] bytes.
pub fn within(header: &str, hits: &[SessionHit]) -> String {
    let count = match hits.len() {
        1 => "1 match".to_owned(),
        n => format!("{n} matches"),
    };
    let mut out = format!("{header} | {count}");
    for h in hits {
        let next = line(h.at, h.speaker.as_str(), &h.passage);
        if out.len() + next.len() + 1 > WITHIN_MAX {
            out.push_str("\n(more matches: add a word to narrow)");
            break;
        }
        out.push('\n');
        out.push_str(&next);
    }
    out
}

/// `<header> | 10 messages`, the first three lines, how many are
/// between, the last three; all of them when six or fewer.
pub fn head_tail(header: &str, lines: &[SessionLine]) -> String {
    let count = match lines.len() {
        1 => "1 message".to_owned(),
        n => format!("{n} messages"),
    };
    let mut out = format!("{header} | {count}");
    let show = |l: &SessionLine| {
        let text = passage(&l.text, &[], harness_core::search::PASSAGE);
        line(l.at, l.speaker.as_str(), &text)
    };
    let n = lines.len();
    for (i, l) in lines.iter().enumerate() {
        if n > 6 && i == 3 {
            let between = n - 6;
            let word = if between == 1 { "message" } else { "messages" };
            out.push_str(&format!("\n(... {between} {word} between ...)"));
        }
        if n <= 6 || i < 3 || i >= n - 3 {
            out.push('\n');
            out.push_str(&show(l));
        }
    }
    out
}

/// `Recent conversations (newest first):`, a row per session, then the
/// way to read one.
pub fn recent(hits: &[SessionHit]) -> String {
    let mut out = "Recent conversations (newest first):".to_owned();
    for (i, h) in hits.iter().take(SHOWN).enumerate() {
        out.push('\n');
        out.push_str(&row(i + 1, h));
    }
    out.push('\n');
    out.push_str(READ_ONE);
    out
}

/// The header of a within or head-and-tail result: `s_2 | Migration plan`.
pub fn header(session: &str, t: Option<&str>) -> String {
    format!("{session} | {}", title(t))
}
