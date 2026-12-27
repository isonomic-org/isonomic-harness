// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pattern subset every files service accepts, and all that
//! [`super::MemoryFs`] accepts (`docs/kits-files.md`), written by hand:
//! literals, `.`, `\d \D \w \W \s \S \t \b`, classes, groups, `|`, the
//! repeats `* + ? {n} {n,} {n,m}` (lazy forms give the same hits), `^`,
//! `$`, and a leading `(?i)`. A match is tested one line at a time with a
//! set of program positions per character, never backtracking, so the time
//! is at most the line's length times the program's size.

mod parse;
mod run;

pub use super::glob::BadPattern;

/// The most program steps, after counted repeats are expanded.
pub const PROGRAM_MAX: usize = 2000;

/// One item of a class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
}

/// What one character must be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Set {
    /// Exactly this character.
    Char(char),
    /// Any character.
    Any,
    /// A class: negated, and its items.
    Class(bool, Vec<Item>),
}

/// A zero-width test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Assert {
    Start,
    End,
    Boundary,
}

/// The syntax tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Node {
    One(Set),
    Assert(Assert),
    Concat(Vec<Node>),
    Alt(Vec<Node>),
    /// A repeat: at least, at most (`None`: no bound).
    Repeat(Box<Node>, u32, Option<u32>),
}

/// A compiled pattern of the documented subset.
#[derive(Clone, Debug)]
pub struct Pattern {
    program: Vec<run::Op>,
    fold: bool,
}

/// Whether `c` is a word character: a letter or digit of any script, or `_`.
pub(crate) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Pattern {
    /// Compile a pattern; the error names the reason and the position.
    pub fn compile(pattern: &str) -> Result<Pattern, BadPattern> {
        if pattern.len() > super::glob::PATTERN_MAX {
            return Err(BadPattern {
                reason: "pattern too long",
                at: super::glob::PATTERN_MAX + 1,
            });
        }
        let (tree, fold) = parse::parse(pattern)?;
        let program = run::compile(&tree, fold);
        if program.len() > PROGRAM_MAX {
            return Err(BadPattern {
                reason: "pattern too large",
                at: 1,
            });
        }
        Ok(Pattern { program, fold })
    }

    /// The byte offset where the leftmost match in `line` starts.
    pub fn find(&self, line: &str) -> Option<usize> {
        run::find(&self.program, self.fold, line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(p: &str, line: &str) -> Option<usize> {
        Pattern::compile(p).unwrap().find(line)
    }

    fn reason(p: &str) -> (&'static str, usize) {
        let e = Pattern::compile(p).unwrap_err();
        (e.reason, e.at)
    }

    #[test]
    fn the_subset_matches() {
        assert_eq!(at(r"fn\s+\w+", "  fn  one() {}"), Some(2));
        assert_eq!(at("a.c", "xxabc"), Some(2));
        assert_eq!(at(r"\d{3}", "ab1234"), Some(2));
        assert_eq!(at(r"^ab", "xab"), None);
        assert_eq!(at(r"b$", "ab"), Some(1));
        assert_eq!(at(r"\bcat\b", "concat cat"), Some(7));
        assert_eq!(at("(?i)HELLO", "say hello"), Some(4));
        assert_eq!(at("colou?r", "color"), Some(0));
        assert_eq!(at("(ab|cd)+e", "xcdabe"), Some(1));
        assert_eq!(at("[^a-c]x", "axbxzx"), Some(4));
        assert_eq!(at(r"[\d\-]+", "a-1"), Some(1));
        assert_eq!(at("a{2,}?", "baaa"), Some(1));
        assert_eq!(at(r"\.", "a.b"), Some(1));
        assert_eq!(at("é+", "aéé"), Some(1));
    }

    #[test]
    fn refusals_name_the_reason_and_place() {
        assert_eq!(reason("("), ("unclosed group", 1));
        assert_eq!(reason("ab[cd"), ("unclosed [", 3));
        assert_eq!(reason("a)"), ("unmatched )", 2));
        assert_eq!(reason("*a"), ("nothing to repeat", 1));
        assert_eq!(reason("a{3,2}"), ("bad repeat count", 2));
        assert_eq!(reason("a{101}"), ("bad repeat count", 2));
        assert_eq!(reason(r"\q"), ("unknown escape", 1));
        assert_eq!(reason("a\\"), ("trailing backslash", 2));
        for p in [
            r"(a)\1", "(?=a)", "(?!a)", "(?<=a)", "(?<n>a)", r"\p{L}", r"\x41", r"\A",
        ] {
            assert_eq!(reason(p).0, "not supported", "{p}");
        }
        assert_eq!(reason("[[:alpha:]]").0, "not supported");
        assert_eq!(reason("a*+").0, "not supported");
        assert_eq!(reason("a(?i)b").0, "not supported");
        assert_eq!(reason("(a{100}){100}").0, "pattern too large");
    }
}
