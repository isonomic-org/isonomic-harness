// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The values of the files service's guarded reads, searches and writes
//! (`docs/kits-files.md`).

use super::Hit;

/// One state of a file, as the service names it. Two equal versions of one
/// place mean the same bytes. Opaque: only compared and logged.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version(pub String);

impl Version {
    /// Its text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A text file read whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    /// The text. A UTF-8 byte order mark stays as its first character.
    pub text: String,
    /// The state that was read.
    pub version: Version,
    /// Decoded from UTF-16 with a mark; such a file is read, never changed.
    pub utf16: bool,
}

/// Some display lines of a file, read without holding the whole file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    /// The lines, with their endings, concatenated.
    pub text: String,
    /// The display line number of the first one, from 1; 0 when empty.
    pub first: usize,
    /// How many display lines `text` holds.
    pub count: usize,
    /// How many display lines the file has.
    pub total: usize,
    /// The state that was read.
    pub version: Version,
    /// Decoded from UTF-16 with a mark.
    pub utf16: bool,
}

/// How a search matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Names by a forgiving match, best first.
    Names,
    /// Names by a wildcard pattern, newest first.
    Wildcard,
    /// Lines holding plain text, without letter case.
    Text,
    /// Lines matching a pattern.
    Regex,
}

impl Mode {
    /// Whether it looks into files.
    pub fn content(self) -> bool {
        matches!(self, Mode::Text | Mode::Regex)
    }
}

/// Where a search goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum After {
    /// Skip this many names (name searches).
    Count(usize),
    /// Only hits after this display line of this path (content searches);
    /// the path is inside the linked folder.
    Hit {
        /// The path.
        path: String,
        /// The display line.
        line: usize,
    },
}

/// One search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query<'a> {
    /// How to match.
    pub mode: Mode,
    /// The name, wildcard, text or pattern.
    pub query: &'a str,
    /// For a content search: a wildcard that file names must match.
    pub only: Option<&'a str>,
    /// Where to go on.
    pub after: Option<After>,
    /// The most hits to return: 1,000 names or 250 lines.
    pub limit: usize,
}

/// Why a walk ended early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The entry limit was reached.
    Entries,
    /// The time limit was reached.
    Time,
}

/// Files a content search did not look into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Skipped {
    /// Not text.
    pub not_text: u32,
    /// Over the size limit.
    pub too_large: u32,
    /// Secret-like by name.
    pub secret: u32,
}

/// What a search found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    /// The hits, in the mode's order, at most `Query::limit`.
    pub hits: Vec<Hit>,
    /// More hits exist after the last one.
    pub more: bool,
    /// The walk ended early, and why.
    pub stopped: Option<Stop>,
    /// Entries the walk visited.
    pub entries: u64,
    /// Whole seconds the walk took, for the stop line.
    pub seconds: u32,
    /// Files skipped.
    pub skipped: Skipped,
}

/// How a write is made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WriteOpts {
    /// Add to the end instead of replacing.
    pub append: bool,
    /// Keep what was there, for an undo.
    pub keep: bool,
    /// Write only when the file is in this state.
    pub expected: Option<Version>,
    /// Write only when nothing is there.
    pub create: bool,
    /// Write only when the file holds exactly this text, as `write`'s
    /// `expect` (the merged guard: refused with `files.changed`).
    pub expect: Option<String>,
}
