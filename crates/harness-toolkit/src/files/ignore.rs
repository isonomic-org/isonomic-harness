// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ignore-file rules for a search walk (`docs/kits-files.md`): blank lines
//! and `#` lines are skipped; a leading `!` un-ignores; a trailing `/`
//! matches folders only; a leading `/` or a `/` in the middle anchors the
//! pattern to the ignore file's folder, otherwise it matches the base
//! name at any depth below; the rest is a wildcard of [`super::glob`].

use super::glob::Glob;

/// The names of ignore files, in the order they are applied in a folder.
pub const IGNORE_FILES: &[&str] = &[".gitignore", ".ignore"];
/// An ignore file over this size is not used.
pub const IGNORE_MAX: usize = 64 * 1024;

struct Rule {
    negate: bool,
    dirs_only: bool,
    anchored: bool,
    glob: Glob,
}

/// The ignore rules of one folder's ignore files, in file order.
pub struct Ignore {
    dir: String,
    rules: Vec<Rule>,
}

impl Ignore {
    /// `dir` is the folder the text came from, inside the linked folder.
    pub fn parse(dir: &str, text: &str) -> Ignore {
        let mut rules = Vec::new();
        for line in text.lines() {
            let line = line.trim_end();
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let (negate, rest) = match line.strip_prefix('!') {
                Some(r) => (true, r),
                None => (false, line),
            };
            let (dirs_only, rest) = match rest.strip_suffix('/') {
                Some(r) => (true, r),
                None => (false, rest),
            };
            let anchored = rest.contains('/');
            let rest = rest.trim_start_matches('/');
            if let Ok(glob) = Glob::compile(rest) {
                rules.push(Rule {
                    negate,
                    dirs_only,
                    anchored,
                    glob,
                });
            }
        }
        Ignore {
            dir: dir.trim_matches('/').to_owned(),
            rules,
        }
    }

    /// `Some(true)` ignored, `Some(false)` un-ignored, `None` no rule. The
    /// last rule that matches decides; `path` is inside the linked folder.
    pub fn decide(&self, path: &str, is_dir: bool) -> Option<bool> {
        let rel = match self.dir.as_str() {
            "" => path,
            d => path.strip_prefix(d)?.strip_prefix('/')?,
        };
        let base = rel.rsplit('/').next().unwrap_or(rel);
        let mut answer = None;
        for r in &self.rules {
            if r.dirs_only && !is_dir {
                continue;
            }
            let hit = match r.anchored {
                true => r.glob.matches_whole(rel),
                false => r.glob.matches_whole(base),
            };
            if hit {
                answer = Some(!r.negate);
            }
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_by_folder_and_kind() {
        let i = Ignore::parse(
            "",
            "# c\n\nbuild/\n*.log\n!keep.log\n/top.txt\ndocs/*.tmp\n",
        );
        assert_eq!(i.decide("build", true), Some(true));
        assert_eq!(i.decide("build", false), None);
        assert_eq!(i.decide("a/b/x.log", false), Some(true));
        assert_eq!(i.decide("a/keep.log", false), Some(false));
        assert_eq!(i.decide("top.txt", false), Some(true));
        assert_eq!(i.decide("a/top.txt", false), None);
        assert_eq!(i.decide("docs/a.tmp", false), Some(true));
        let sub = Ignore::parse("src", "*.o\n");
        assert_eq!(sub.decide("src/a.o", false), Some(true));
        assert_eq!(sub.decide("lib/a.o", false), None);
    }
}
