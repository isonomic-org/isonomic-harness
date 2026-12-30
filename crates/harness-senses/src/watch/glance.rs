// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A glance: the window the person was last using, as brief text without
//! refs (rule LIV-02), and how every glance is made safe before it is
//! hashed, cut, kept or logged.

use super::redact::{redact, HIDDEN};
use crate::screen::lines::{cut, escape, format_line, parse_line, NAME_MAX, VALUE_MAX};
use harness_core::{Millis, Profile};

/// The most elements a glance visits.
pub const GLANCE_ELEMENTS: usize = 400;
/// The longest a glance's walk takes, in milliseconds.
pub const GLANCE_WALK_MS: u64 = 60;
/// The longest one accessibility message may take.
pub const GLANCE_MESSAGE_MS: u64 = 350;
/// The host's deadline for a glance.
pub const GLANCE_DEADLINE_MS: u64 = 500;
/// The longest app name kept, in characters.
pub const APP_CHARS: usize = 120;
/// The longest window title kept, in characters.
pub const TITLE_CHARS: usize = 240;
/// The longest selection kept, in characters.
pub const SELECTION_CHARS: usize = 2_000;
/// The longest name or value of a line, in characters.
pub const LINE_VALUE_CHARS: usize = 200;
/// The most window text a watch glance keeps, in bytes.
pub const WATCH_GLANCE_BYTES: usize = 8_192;
/// How old a kept glance may be to stand for a turn in watch mode.
pub const REUSE_MS: u64 = 2_000;
/// How long a prepared glance is held for the next flagged input.
pub const HELD_MS: u64 = 120_000;

/// How a glance's text was read.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlanceSource {
    /// The accessibility tree.
    #[default]
    Tree,
}

impl GlanceSource {
    /// Its word in the context record.
    pub fn as_str(self) -> &'static str {
        match self {
            GlanceSource::Tree => "tree",
        }
    }
}

/// What the host asks of one glance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlanceAsk {
    /// The most bytes of window text to return.
    pub cap: usize,
    /// A kept glance of the window in front may be returned when it is
    /// younger than this. 0 always reads the window.
    pub reuse_ms: u64,
    /// Show "Reading the screen" for one second.
    pub flash: bool,
}

impl GlanceAsk {
    /// For an input the person flagged: read now, flash.
    pub fn on_ask(profile: &Profile) -> Self {
        GlanceAsk {
            cap: super::screen_cap(profile, false),
            reuse_ms: 0,
            flash: true,
        }
    }

    /// For a turn in watch mode: reuse up to [`REUSE_MS`], no flash.
    pub fn in_watch(profile: &Profile) -> Self {
        GlanceAsk {
            cap: super::screen_cap(profile, false),
            reuse_ms: REUSE_MS,
            flash: false,
        }
    }
}

/// The window the person was last using, as brief text. Carries no ref.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Glance {
    /// The app's name.
    pub app: String,
    /// The app's identifier.
    pub bundle: String,
    /// The window's title.
    pub window: String,
    /// The selected text of the focused element, at most [`SELECTION_CHARS`].
    pub selection: Option<String>,
    /// How the text was read.
    pub source: GlanceSource,
    /// One line per element: `role "name" = value`, two spaces per level.
    pub text: String,
    /// When it was taken.
    pub at: Millis,
    /// The display that holds the window, from 1.
    pub display: u8,
    /// How many displays there are.
    pub displays: u8,
    /// The walk stopped at a limit.
    pub truncated: bool,
    /// The app or window is excluded or private: `window`, `selection` and
    /// `text` are empty.
    pub excluded: bool,
    /// An excluded app that was in front and was passed over. Unused by a
    /// glance (always `None`).
    pub skipped: Option<String>,
    /// How long the read took.
    pub took_ms: u32,
}

/// Control characters become spaces, runs of white space collapse, ends are
/// trimmed, and the result is cut to `max_chars` characters.
pub fn clean_header(raw: &str, max_chars: usize) -> String {
    let spaced: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let joined = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(max_chars).collect()
}

/// Text made safe inside quotes ([`escape`]), a hidden value kept as it
/// was hidden.
pub(crate) fn escaped(text: &str) -> String {
    escape(text).replace("(hidden)", HIDDEN)
}

/// One window line made safe: a line of the view grammar without its ref,
/// name and value cut and escaped, a secure value left out. A hidden value
/// stays as it was hidden. `None` for a line that is not one.
fn safe_line(raw: &str) -> Option<String> {
    if raw == HIDDEN {
        return Some(raw.to_owned());
    }
    let mut l = parse_line(raw)?;
    let keep = |t: String, max: usize| escaped(&cut(&t, max));
    l.r#ref = None;
    l.name = l.name.map(|n| keep(n, NAME_MAX));
    l.value = match l.states.iter().any(|s| s == "secure") {
        true => None,
        false => l.value.map(|v| keep(v, VALUE_MAX.min(LINE_VALUE_CHARS))),
    };
    // The line grammar writes brackets as parentheses; the stand-in
    // stays as it is, so it can be counted.
    Some(format_line(&l).replace("(hidden)", HIDDEN))
}

/// Clean the header fields, cut the selection, make the lines safe, and
/// hide secrets in the title, the selection and the text. Returns the
/// glance and how many values are hidden in it. Idempotent.
pub fn prepare(mut g: Glance) -> (Glance, u32) {
    g.app = clean_header(&g.app, APP_CHARS);
    g.bundle = clean_header(&g.bundle, 255);
    if g.excluded {
        g.window.clear();
        g.selection = None;
        g.text.clear();
        return (g, 0);
    }
    g.window = redact(&clean_header(&g.window, TITLE_CHARS)).0;
    g.selection = g.selection.map(|s| redact(&cut(&s, SELECTION_CHARS)).0);
    let lines: Vec<String> = redact(&g.text).0.lines().filter_map(safe_line).collect();
    g.text = redact(&lines.join("\n")).0;
    let hidden = |t: &str| t.matches(HIDDEN).count() as u32;
    let selection = g.selection.as_deref().unwrap_or_default();
    let n = hidden(&g.window) + hidden(selection) + hidden(&g.text);
    (g, n)
}

/// Sixteen hexadecimal characters over bundle, window, selection and text
/// of a prepared glance, each followed by one 0x1F byte.
pub fn glance_hash(g: &Glance) -> String {
    let mut bytes = Vec::with_capacity(g.text.len() + 64);
    let selection = g.selection.as_deref().unwrap_or_default();
    for part in [g.bundle.as_str(), &g.window, selection, &g.text] {
        bytes.extend_from_slice(part.as_bytes());
        bytes.push(0x1F);
    }
    harness_core::future::fnv1a64(&bytes)
}
