// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The chords a person may bind (rule 7.3), and whether one can fire under
//! secure keyboard entry (rule 7.4).

use super::Binding;
use harness_core::senses::errors;

/// Modifiers, in canonical order.
const MODIFIERS: &[&str] = &["control", "option", "shift", "command", "fn", "super"];
/// Keys that may stand without a modifier.
const PLAIN_OK: &[&str] = &["caps_lock", "escape", "mouse4", "mouse5"];
const NAMED: &[&str] = &[
    "space",
    "escape",
    "return",
    "tab",
    "caps_lock",
    "minus",
    "equal",
    "comma",
    "period",
    "slash",
    "semicolon",
    "quote",
    "backquote",
    "mouse4",
    "mouse5",
];
/// Chords the system or every app keeps: modifiers, then the keys.
const RESERVED: &[(&[&str], &[&str])] = &[
    (
        &["command"],
        &["c", "v", "x", "z", "a", "q", "w", "tab", "space"],
    ),
    (&["shift", "command"], &["3", "4", "5", "z"]),
    (&["control"], &["space"]),
    (&["control", "command"], &["q"]),
];
/// Secure keyboard entry this long blocks or bends a key.
const SECURE_MS: u64 = 3_000;

/// A validated chord: one to three keys, in canonical order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    /// Modifier names as written (`left_shift`), in canonical order.
    modifiers: Vec<String>,
    /// The key that is not a modifier.
    key: Option<String>,
}

impl Chord {
    /// The modifiers without their side.
    fn bases(&self) -> Vec<&str> {
        let mut b: Vec<&str> = self.modifiers.iter().map(|m| base(m)).collect();
        b.dedup();
        b
    }

    fn holds(&self, name: &str) -> bool {
        self.bases().contains(&name) || self.key.as_deref() == Some(name)
    }
}

impl std::fmt::Display for Chord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut names: Vec<&str> = self.modifiers.iter().map(String::as_str).collect();
        names.extend(self.key.as_deref());
        f.write_str(&names.join("+"))
    }
}

/// A refusal of a chord or a set; `code` is a `key.*` constant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyError {
    /// The code.
    pub code: &'static str,
    /// The bindings it concerns; empty for one chord alone.
    pub bindings: Vec<Binding>,
}

fn refuse(code: &'static str) -> KeyError {
    KeyError {
        code,
        bindings: Vec::new(),
    }
}

fn base(modifier: &str) -> &str {
    modifier
        .strip_prefix("left_")
        .or_else(|| modifier.strip_prefix("right_"))
        .unwrap_or(modifier)
}

fn is_key(name: &str) -> bool {
    let single = name.len() == 1
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let f = name
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=20).contains(&n));
    single || f || NAMED.contains(&name)
}

/// Parse and check one chord written as names joined by `+` (rule 7.3).
pub fn validate(chord: &str) -> Result<Chord, KeyError> {
    let names: Vec<String> = chord.split('+').map(|n| n.trim().to_lowercase()).collect();
    if names.len() > 3 {
        return Err(refuse(errors::KEY_TOO_MANY));
    }
    let mut modifiers: Vec<String> = Vec::new();
    let mut key: Option<String> = None;
    for n in names {
        if MODIFIERS.contains(&base(&n)) {
            if modifiers.contains(&n) {
                return Err(refuse(errors::KEY_UNKNOWN));
            }
            modifiers.push(n);
        } else if is_key(&n) && key.is_none() {
            key = Some(n);
        } else {
            return Err(refuse(errors::KEY_UNKNOWN));
        }
    }
    let order = |m: &String| MODIFIERS.iter().position(|b| *b == base(m)).unwrap_or(0);
    modifiers.sort_by_key(|m| (order(m), m.clone()));
    let c = Chord { modifiers, key };
    // Both sides of one modifier only as the whole chord.
    let sided = c.bases().len() < c.modifiers.len();
    if sided && (c.key.is_some() || c.modifiers.len() != 2) {
        return Err(refuse(errors::KEY_UNKNOWN));
    }
    let plain_ok = |k: &str| PLAIN_OK.contains(&k) || (k.starts_with('f') && k.len() > 1);
    match &c.key {
        Some(k) if c.modifiers.is_empty() && !plain_ok(k) => return Err(refuse(errors::KEY_PLAIN)),
        None if c.modifiers.is_empty() => return Err(refuse(errors::KEY_UNKNOWN)),
        _ => {}
    }
    let reserved = RESERVED.iter().any(|(mods, keys)| {
        c.bases() == *mods && c.key.as_deref().is_some_and(|k| keys.contains(&k))
    });
    if reserved {
        return Err(refuse(errors::KEY_RESERVED));
    }
    Ok(c)
}

/// Check a whole set (rule 7.3.6): no two equal chords, and no
/// modifier-only chord whose modifiers are all in another's.
pub fn validate_set(set: &[(Binding, Chord)]) -> Result<(), KeyError> {
    for (i, (a, x)) in set.iter().enumerate() {
        for (b, y) in &set[i + 1..] {
            let subset = |p: &Chord, q: &Chord| {
                p.key.is_none()
                    && q.key.is_none()
                    && p.modifiers.iter().all(|m| q.modifiers.contains(m))
            };
            if x == y || subset(x, y) || subset(y, x) {
                return Err(KeyError {
                    code: errors::KEY_CONFLICT,
                    bindings: vec![*a, *b],
                });
            }
        }
    }
    Ok(())
}

/// The built-in bindings: option+space, option+shift+space, escape, none.
pub fn default_set() -> Vec<(Binding, Chord)> {
    let chord = |c: &str| validate(c).unwrap_or_else(|e| unreachable!("{c}: {}", e.code));
    vec![
        (Binding::Dictate, chord("option+space")),
        (Binding::DictatePolish, chord("option+shift+space")),
        (Binding::Cancel, chord("escape")),
    ]
}

/// Whether a binding can fire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    /// As usual.
    Ok,
    /// Through the helper's fallback; it behaves as `Ok`.
    Fallback,
    /// It cannot fire while secure keyboard entry lasts.
    Blocked,
}

/// The state of `chord` after `secure_ms` of continuous secure keyboard
/// entry (rule 7.4.2).
pub fn key_health(chord: &Chord, secure_ms: u64) -> KeyState {
    match secure_ms < SECURE_MS {
        true => KeyState::Ok,
        false if chord.holds("fn") || chord.holds("caps_lock") => KeyState::Blocked,
        false => KeyState::Fallback,
    }
}

#[cfg(test)]
#[path = "chord_tests.rs"]
mod tests;
