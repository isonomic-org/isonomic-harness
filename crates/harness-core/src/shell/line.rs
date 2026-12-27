// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the shell kit says about where commands run: the protected
//! repository places, the keys `process_write` takes, the variable names
//! kept from every command, and the line that names the shell to the
//! model.

/// Inside every folder a command may write, these stay read-only to it:
/// they make code run later without an approval. Relative paths.
pub const PROTECTED: &[&str] = &[
    ".git/hooks",
    ".git/config",
    ".git/info/attributes",
    ".gitmodules",
    ".envrc",
    ".vscode/tasks.json",
    ".husky",
];

/// The key names `process_write` takes, in the order its refusal lists
/// them.
pub const KEYS: &[&str] = &[
    "enter", "none", "tab", "escape", "up", "down", "ctrl-c", "ctrl-d",
];

/// Words that mark an environment variable as a secret.
pub const SECRET_WORDS: &[&str] = &[
    "KEY",
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "CREDENTIAL",
    "AUTH",
];

/// Whether a variable of this name is kept from every command: its name,
/// in upper case, contains one of [`SECRET_WORDS`]. A plain substring
/// match: `MONKEY_PATCH` and `AUTHOR` are kept from commands too.
pub fn is_secret_name(name: &str) -> bool {
    let upper = name.to_uppercase();
    SECRET_WORDS.iter().any(|w| upper.contains(w))
}

/// The one line that tells the model how commands run. `platform` may be
/// empty; then " on <platform>" is left out.
pub fn shell_line(shell: &str, platform: &str) -> String {
    let on = if platform.is_empty() {
        String::new()
    } else {
        format!(" on {platform}")
    };
    format!(
        "Commands run with {shell}{on}, each in a fresh shell. Use the path field, not cd. Quote names with spaces."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_the_shell_and_the_platform() {
        assert_eq!(
            shell_line("sh", "Linux"),
            "Commands run with sh on Linux, each in a fresh shell. Use the path field, not cd. Quote names with spaces."
        );
        assert_eq!(
            shell_line("zsh", ""),
            "Commands run with zsh, each in a fresh shell. Use the path field, not cd. Quote names with spaces."
        );
        assert!(shell_line("bash", "macOS").len() <= 130);
    }

    #[test]
    fn secret_names_are_matched_by_substring() {
        for n in [
            "API_KEY",
            "github_token",
            "OAUTH_CLIENT",
            "MONKEY_PATCH",
            "AUTHOR",
        ] {
            assert!(is_secret_name(n), "{n}");
        }
        for n in ["PATH", "HOME", "LANG", "LC_ALL", "TERM"] {
            assert!(!is_secret_name(n), "{n}");
        }
    }
}
