// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The keys `process_write` sends after its text, and what each is on a
//! terminal and on a plain pipe.

use harness_core::shell::KEYS;

/// A key of `process_write`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Enter.
    Enter,
    /// No key: the text alone.
    None,
    /// Tab.
    Tab,
    /// Escape.
    Escape,
    /// The up arrow.
    Up,
    /// The down arrow.
    Down,
    /// The interrupt key.
    CtrlC,
    /// End of input.
    CtrlD,
}

const ALL: [Key; 8] = [
    Key::Enter,
    Key::None,
    Key::Tab,
    Key::Escape,
    Key::Up,
    Key::Down,
    Key::CtrlC,
    Key::CtrlD,
];

impl Key {
    /// From a name of [`KEYS`], exact, lower case.
    pub fn parse(name: &str) -> Option<Key> {
        KEYS.iter().position(|k| *k == name).map(|i| ALL[i])
    }

    /// For the card.
    pub fn label(self) -> &'static str {
        match self {
            Key::Enter => "Enter",
            Key::None => "no key",
            Key::Tab => "Tab",
            Key::Escape => "Escape",
            Key::Up => "Up",
            Key::Down => "Down",
            Key::CtrlC => "Ctrl-C",
            Key::CtrlD => "Ctrl-D",
        }
    }
}

/// What a key is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyBytes {
    /// These bytes.
    Bytes(&'static [u8]),
    /// The interrupt signal to the process group.
    Interrupt,
    /// The pipe is closed.
    EndOfInput,
}

/// What a key is on a terminal and on a pipe.
pub fn key_bytes(key: Key, terminal: bool) -> KeyBytes {
    match (key, terminal) {
        (Key::Enter, true) => KeyBytes::Bytes(b"\r"),
        (Key::Enter, false) => KeyBytes::Bytes(b"\n"),
        (Key::None, _) => KeyBytes::Bytes(b""),
        (Key::Tab, _) => KeyBytes::Bytes(b"\t"),
        (Key::Escape, _) => KeyBytes::Bytes(b"\x1b"),
        (Key::Up, _) => KeyBytes::Bytes(b"\x1b[A"),
        (Key::Down, _) => KeyBytes::Bytes(b"\x1b[B"),
        (Key::CtrlC, true) => KeyBytes::Bytes(b"\x03"),
        (Key::CtrlC, false) => KeyBytes::Interrupt,
        (Key::CtrlD, true) => KeyBytes::Bytes(b"\x04"),
        (Key::CtrlD, false) => KeyBytes::EndOfInput,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-SHL-20-1
    #[test]
    fn every_key_has_its_bytes_on_a_terminal_and_a_pipe() {
        let b = |k, t| key_bytes(k, t);
        assert_eq!(b(Key::Enter, true), KeyBytes::Bytes(&[0x0d]));
        assert_eq!(b(Key::Enter, false), KeyBytes::Bytes(&[0x0a]));
        for t in [true, false] {
            assert_eq!(b(Key::None, t), KeyBytes::Bytes(&[]));
            assert_eq!(b(Key::Tab, t), KeyBytes::Bytes(&[0x09]));
            assert_eq!(b(Key::Escape, t), KeyBytes::Bytes(&[0x1b]));
            assert_eq!(b(Key::Up, t), KeyBytes::Bytes(&[0x1b, 0x5b, 0x41]));
            assert_eq!(b(Key::Down, t), KeyBytes::Bytes(&[0x1b, 0x5b, 0x42]));
        }
        assert_eq!(b(Key::CtrlC, true), KeyBytes::Bytes(&[0x03]));
        assert_eq!(b(Key::CtrlC, false), KeyBytes::Interrupt);
        assert_eq!(b(Key::CtrlD, true), KeyBytes::Bytes(&[0x04]));
        assert_eq!(b(Key::CtrlD, false), KeyBytes::EndOfInput);
        // Exactly the eight names, lower case, in order.
        let parsed: Vec<Key> = KEYS.iter().filter_map(|k| Key::parse(k)).collect();
        assert_eq!(parsed, ALL);
        for bad in ["Enter", "ENTER", "ctrl+c", "return", "", " enter"] {
            assert_eq!(Key::parse(bad), None, "{bad}");
        }
        assert_eq!(Key::CtrlD.label(), "Ctrl-D");
        assert_eq!(Key::None.label(), "no key");
    }
}
