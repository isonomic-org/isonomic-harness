// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The repository part of the start-up row: a write to a folder's hooks
//! or settings ([`harness_core::shell::PROTECTED`]), which make code run
//! later without an approval; and the warning for text typed into a
//! process.

use super::super::prompt::interpreter;
use super::{marks, Mark, Reading};
use harness_core::shell::PROTECTED;

/// Whether a word names a protected repository place: after a leading
/// `./`, it is one or lies in one, or it holds `/` and one.
pub(super) fn names(word: &str) -> bool {
    let w = word.strip_prefix("./").unwrap_or(word);
    PROTECTED.iter().any(|p| {
        let under = w
            .strip_prefix(p)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
        under || w.contains(&format!("/{p}"))
    })
}

/// Marks a write to `word` when it names a protected place.
pub(super) fn mark(word: &str, reading: &mut Reading) {
    if names(word) {
        reading.insert(Mark::RepositorySettings);
    }
}

/// The warning for text sent to a process started by `command`: the
/// danger marks of the text, one a line, then that it runs as code when
/// the command starts an interpreter.
pub fn warning_for_input(command: &str, text: &str) -> Option<String> {
    let mut lines: Vec<String> = marks(text)
        .into_iter()
        .map(|m| m.text().to_owned())
        .collect();
    if let Some(program) = interpreter(command) {
        lines.push(format!("This text runs as code in {program}."));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_places_are_named_in_any_spelling() {
        for yes in [
            ".git/hooks/pre-commit",
            "./.git/config",
            "repo/.git/hooks",
            ".husky",
            ".vscode/tasks.json",
        ] {
            assert!(names(yes), "{yes}");
        }
        for no in [
            ".github/workflows/x.yml",
            ".gitignore",
            ".git/HEAD",
            "husky",
        ] {
            assert!(!names(no), "{no}");
        }
    }

    #[test]
    fn a_write_to_a_hook_is_marked_and_a_start_file_wins() {
        assert_eq!(
            marks("echo x > .git/hooks/pre-commit"),
            [Mark::RepositorySettings]
        );
        assert_eq!(
            marks("cp hook .git/hooks/pre-push"),
            [Mark::RepositorySettings]
        );
        assert_eq!(
            marks("echo x | tee .zshrc .git/config"),
            [Mark::StartupFiles]
        );
        assert!(marks("cat .git/config").is_empty());
        assert_eq!(
            warning_for_input("python3", "import os"),
            Some("This text runs as code in python3.".into())
        );
        assert_eq!(warning_for_input("npm run dev", "y"), None);
    }
}
