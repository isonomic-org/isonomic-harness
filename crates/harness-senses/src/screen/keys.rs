// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keys and chords, scroll and size texts, as the model writes them. A
//! chord is parsed into one canonical form, so a blocked chord is refused
//! in every spelling.

use super::lists::{BLOCKED_KEYS, KEYS};
use crate::{SenseError, SenseResult};
use harness_core::kits::computer_errors::{BAD_INPUT, BAD_KEY};

/// A modifier key, in canonical order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Modifier {
    /// Command.
    Cmd,
    /// Control.
    Ctrl,
    /// Option (alt).
    Option,
    /// Shift.
    Shift,
    /// The function key.
    Fn,
}

impl Modifier {
    fn word(self) -> &'static str {
        match self {
            Modifier::Cmd => "cmd",
            Modifier::Ctrl => "ctrl",
            Modifier::Option => "option",
            Modifier::Shift => "shift",
            Modifier::Fn => "fn",
        }
    }

    fn named(word: &str) -> Option<Self> {
        Some(match word {
            "cmd" | "command" => Modifier::Cmd,
            "ctrl" | "control" => Modifier::Ctrl,
            "option" | "alt" => Modifier::Option,
            "shift" => Modifier::Shift,
            "fn" => Modifier::Fn,
            _ => return None,
        })
    }
}

/// One key with modifiers and a repeat count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    /// Sorted, each once.
    pub modifiers: Vec<Modifier>,
    /// A word of `KEYS`, or one printable character in lower case.
    pub key: String,
    /// 1 to 20.
    pub repeat: u8,
}

impl Chord {
    /// `cmd+shift+s`, with ` x3` appended when `repeat > 1`.
    pub fn canonical(&self) -> String {
        let mut parts: Vec<&str> = self.modifiers.iter().map(|m| m.word()).collect();
        parts.push(&self.key);
        let mut out = parts.join("+");
        if self.repeat > 1 {
            out.push_str(&format!(" x{}", self.repeat));
        }
        out
    }
}

fn bad(message: impl Into<String>) -> SenseError {
    SenseError::new(BAD_INPUT, message)
}

fn bad_key(message: impl Into<String>) -> SenseError {
    SenseError::new(BAD_KEY, message)
}

/// The parts of a chord without its repeat: split at `+` and `-`; an empty
/// part after the last separator means that separator is the key.
fn parts(text: &str) -> SenseResult<Vec<String>> {
    if text.chars().count() == 1 {
        return Ok(vec![text.to_owned()]);
    }
    let is_sep = |c: char| c == '+' || c == '-';
    let mut out: Vec<String> = Vec::new();
    let mut rest = text;
    let last = rest.chars().last().unwrap_or(' ');
    let mut tail = None;
    if is_sep(last) {
        let before = &rest[..rest.len() - 1];
        if before.ends_with(is_sep) {
            tail = Some(last.to_string());
            rest = &before[..before.len() - 1];
        }
    }
    for part in rest.split(is_sep) {
        if part.trim().is_empty() {
            return Err(bad("Write a chord like cmd+s."));
        }
        out.push(part.trim().to_owned());
    }
    out.extend(tail);
    Ok(out)
}

/// The key a part names, in canonical form.
fn key_of(part: &str) -> Option<String> {
    let lower = part.to_ascii_lowercase();
    let named = match lower.as_str() {
        "enter" => "return",
        "backspace" => "delete",
        "esc" => "escape",
        other => other,
    };
    if KEYS.contains(&named) {
        return Some(named.to_owned());
    }
    let mut chars = part.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if !c.is_whitespace() && !c.is_control() => {
            Some(c.to_lowercase().collect())
        }
        _ => None,
    }
}

/// Parse a chord. `computer.bad_key` or `computer.bad_input`. Never panics.
pub fn parse_chord(text: &str) -> SenseResult<Chord> {
    let text = text.trim();
    if text.len() > 64 {
        return Err(bad("A chord is at most 64 characters."));
    }
    if text.is_empty() {
        return Err(bad("Write a chord like cmd+s."));
    }
    let (body, repeat) = match text.rsplit_once(' ') {
        Some((body, n)) if n.len() > 1 && n.starts_with(['x', 'X']) => {
            let digits = &n[1..];
            match digits.bytes().all(|b| b.is_ascii_digit()) {
                true => match digits.parse::<u8>() {
                    Ok(r @ 1..=20) => (body.trim(), r),
                    _ => return Err(bad("Repeat a key at most 20 times.")),
                },
                false => (text, 1),
            }
        }
        _ => (text, 1),
    };
    let mut modifiers = Vec::new();
    let mut key = None;
    for part in parts(body)? {
        if part.chars().count() > 1 {
            if let Some(m) = Modifier::named(&part.to_ascii_lowercase()) {
                modifiers.push(m);
                continue;
            }
        }
        let Some(k) = key_of(&part) else {
            return Err(bad_key(format!("\"{part}\" is not a key.")));
        };
        if key.replace(k).is_some() {
            return Err(bad_key("One key per chord."));
        }
    }
    let Some(key) = key else {
        return Err(bad_key("A chord needs a key."));
    };
    modifiers.sort();
    modifiers.dedup();
    Ok(Chord {
        modifiers,
        key,
        repeat,
    })
}

/// Modifiers alone, for a click: `"shift+cmd"`. Empty text gives none.
pub fn parse_modifiers(text: &str) -> SenseResult<Vec<Modifier>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in text.split(['+', '-']) {
        match Modifier::named(&part.trim().to_ascii_lowercase()) {
            Some(m) => out.push(m),
            None => return Err(bad_key(format!("\"{}\" is not a modifier.", part.trim()))),
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// The modifiers as a chord without a key: `cmd+shift`.
pub(crate) fn modifier_words(m: &[Modifier]) -> String {
    m.iter().map(|m| m.word()).collect::<Vec<_>>().join("+")
}

/// Whether the chord holds every part of an entry of `BLOCKED_KEYS`.
/// Extra modifiers do not help. Power and media keys are not keys at all.
pub fn blocked(c: &Chord) -> bool {
    BLOCKED_KEYS
        .iter()
        .filter_map(|e| parse_chord(e).ok())
        .any(|e| e.key == c.key && e.modifiers.iter().all(|m| c.modifiers.contains(m)))
}

/// A scroll direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Up.
    Up,
    /// Down.
    Down,
    /// Left.
    Left,
    /// Right.
    Right,
}

impl Direction {
    /// Its word.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Direction::Up => "up",
            Direction::Down => "down",
            Direction::Left => "left",
            Direction::Right => "right",
        }
    }
}

/// `"down"`, `"down 5"`: a direction and 1 to 10 lines, default 3.
pub fn parse_scroll(text: &str) -> SenseResult<(Direction, u8)> {
    let mut words = text.split_whitespace();
    let dir = match words.next().map(str::to_ascii_lowercase).as_deref() {
        Some("up") => Direction::Up,
        Some("down") => Direction::Down,
        Some("left") => Direction::Left,
        Some("right") => Direction::Right,
        _ => return Err(bad("Scroll up, down, left or right.")),
    };
    let count = match (words.next(), words.next()) {
        (None, _) => 3,
        (Some(n), None) => match n.parse::<u8>() {
            Ok(n @ 1..=10) => n,
            _ => return Err(bad("Scroll 1 to 10 lines at a time.")),
        },
        _ => return Err(bad("Scroll up, down, left or right.")),
    };
    Ok((dir, count))
}

/// `"800x600"`: at least 200 by 150, spaces allowed around the `x`.
pub fn parse_resize(text: &str) -> SenseResult<(u32, u32)> {
    let size = text.to_ascii_lowercase();
    let pair = size.split_once('x').and_then(|(w, h)| {
        let num = |s: &str| {
            let s = s.trim();
            (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .then(|| s.parse::<u32>().ok())
                .flatten()
        };
        Some((num(w)?, num(h)?))
    });
    match pair {
        None => Err(bad("Write a size as 800x600.")),
        Some((w, h)) if w < 200 || h < 150 => Err(bad("A window is at least 200x150.")),
        Some(p) => Ok(p),
    }
}
