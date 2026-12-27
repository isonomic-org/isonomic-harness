// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a session has seen of each file: the version it read and the
//! display lines shown at that version. `write_file` replaces a file only
//! when the session saw all of it at the version that is there now.

use super::Version;
use harness_core::{Number, Value};
use std::collections::VecDeque;

/// Files kept per session; the oldest goes first.
pub const SEEN_MAX: usize = 256;
/// Ranges kept per file; past it the file counts as not seen in full.
pub const RANGES_MAX: usize = 64;

/// What a session has seen of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenFile {
    /// The version the lines were shown at.
    pub version: Version,
    /// The file's display-line count at that version.
    pub total: usize,
    /// Display-line ranges shown at `version`, merged, inclusive.
    pub shown: Vec<(usize, usize)>,
    /// Too many ranges were shown: not full until a read from line 1.
    pub spilled: bool,
}

impl SeenFile {
    /// Every display line from 1 to `total` was shown.
    pub fn full(&self) -> bool {
        !self.spilled && (self.total == 0 || self.shown == [(1, self.total)])
    }

    fn add(&mut self, first: usize, last: usize) {
        if last < first {
            return;
        }
        if first == 1 && self.spilled {
            self.spilled = false;
            self.shown.clear();
        }
        self.shown.push((first, last));
        self.shown.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (a, b) in self.shown.drain(..) {
            match merged.last_mut() {
                Some(m) if a <= m.1 + 1 => m.1 = m.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        if merged.len() > RANGES_MAX {
            merged.truncate(RANGES_MAX);
            self.spilled = true;
        }
        self.shown = merged;
    }
}

/// A session's seen files, newest last; at most [`SEEN_MAX`].
#[derive(Clone, Debug, Default)]
pub struct Seen {
    files: VecDeque<((String, String), SeenFile)>,
}

impl Seen {
    fn at(&mut self, folder: &str, path: &str) -> Option<usize> {
        self.files
            .iter()
            .position(|(k, _)| k.0 == folder && k.1 == path)
    }

    fn put(&mut self, folder: &str, path: &str, file: SeenFile) {
        if let Some(i) = self.at(folder, path) {
            self.files.remove(i);
        }
        if self.files.len() >= SEEN_MAX {
            self.files.pop_front();
        }
        self.files.push_back(((folder.into(), path.into()), file));
    }

    /// A read showed lines `first..=last` of `total` at `version`.
    pub fn read(
        &mut self,
        folder: &str,
        path: &str,
        version: &Version,
        first: usize,
        last: usize,
        total: usize,
    ) {
        let mut file = match self.at(folder, path) {
            Some(i) if self.files[i].1.version == *version => self.files[i].1.clone(),
            _ => SeenFile {
                version: version.clone(),
                total,
                shown: Vec::new(),
                spilled: false,
            },
        };
        file.total = total;
        file.add(first, last);
        self.put(folder, path, file);
    }

    /// The session changed the file and left it at `version`.
    pub fn wrote(&mut self, folder: &str, path: &str, version: &Version) {
        let file = SeenFile {
            version: version.clone(),
            total: 0,
            shown: Vec::new(),
            spilled: false,
        };
        self.put(folder, path, file);
    }

    /// Forget a file: it moved or went to the Trash.
    pub fn drop_file(&mut self, folder: &str, path: &str) {
        if let Some(i) = self.at(folder, path) {
            self.files.remove(i);
        }
    }

    /// What the session saw of a file.
    pub fn get(&self, folder: &str, path: &str) -> Option<&SeenFile> {
        self.files
            .iter()
            .find(|(k, _)| k.0 == folder && k.1 == path)
            .map(|(_, f)| f)
    }

    /// Replay one successful result's meta (rule 14.8 of the files doc).
    pub fn replay(&mut self, tool: &str, meta: &Value) {
        let text = |k: &str| meta.get(k).and_then(Value::as_str);
        let num = |k: &str| match meta.get(k) {
            Some(Value::Number(Number::Unsigned(n))) => usize::try_from(*n).ok(),
            _ => None,
        };
        let (Some(folder), Some(path)) = (text("scope"), text("path")) else {
            return;
        };
        // The meta path is logical: drop the folder's label.
        let inner = path.split_once('/').map_or("", |(_, p)| p);
        let version = text("version").map(|v| Version(v.to_owned()));
        match tool {
            "read_file" if meta.get("as").is_none() => {
                if let (Some(v), Some(a), Some(b), Some(n)) =
                    (version, num("first"), num("last"), num("total"))
                {
                    self.read(folder, inner, &v, a, b, n);
                }
            }
            "write_file" | "edit_file" => {
                if let Some(v) = version {
                    self.wrote(folder, inner, &v);
                }
            }
            "move_path" | "trash_path" => self.drop_file(folder, inner),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_merge_into_a_full_read() {
        let v = Version("m1".into());
        let mut s = Seen::default();
        s.read("f1", "a.md", &v, 3, 4, 4);
        assert!(!s.get("f1", "a.md").unwrap().full());
        s.read("f1", "a.md", &v, 1, 2, 4);
        assert!(s.get("f1", "a.md").unwrap().full());
        s.read("f1", "a.md", &Version("m2".into()), 1, 2, 4);
        assert!(!s.get("f1", "a.md").unwrap().full());
        s.wrote("f1", "a.md", &v);
        assert!(s.get("f1", "a.md").unwrap().full());
    }
}
