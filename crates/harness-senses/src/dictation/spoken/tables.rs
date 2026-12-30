// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The spoken commands (rule 7.21), written without accents and in lower
//! case, as they are matched.

/// Line and paragraph breaks: the language (`*`: any), the phrase, how
/// many line feeds.
pub(super) const LAYOUT: &[(&str, &str, usize)] = &[
    ("*", "new paragraph", 2),
    ("*", "new line", 1),
    ("*", "next line", 1),
    ("*", "line break", 1),
    ("es", "nuevo parrafo", 2),
    ("es", "nueva linea", 1),
    ("es", "salto de linea", 1),
];

/// Where a spoken mark goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Attach {
    /// On the word before, one space after.
    Before,
    /// On the word after.
    Next,
    /// Between the words on both sides, joining them.
    Join,
}

/// English punctuation and symbols, at the level `all`.
pub(super) const MARKS: &[(&str, &str, Attach)] = &[
    ("question mark", "?", Attach::Before),
    ("exclamation mark", "!", Attach::Before),
    ("exclamation point", "!", Attach::Before),
    ("full stop", ".", Attach::Before),
    ("open quote", "\"", Attach::Next),
    ("close quote", "\"", Attach::Before),
    ("at sign", "@", Attach::Next),
    ("period", ".", Attach::Before),
    ("comma", ",", Attach::Before),
    ("colon", ":", Attach::Before),
    ("semicolon", ";", Attach::Before),
    ("hashtag", "#", Attach::Next),
    ("underscore", "_", Attach::Join),
    ("hyphen", "-", Attach::Join),
    ("slash", "/", Attach::Join),
];

/// A command's last word followed by this word is speech: "a period of
/// rain", "comma separated", "colon cancer".
pub(super) const STOPS: &[(&str, &str)] = &[
    ("period", "of"),
    ("comma", "separated"),
    ("colon", "cancer"),
    ("slash", "and"),
    ("hyphen", "is"),
    ("quote", "from"),
];
