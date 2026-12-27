// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Protected places: what the kits never change, whatever is granted.
//! Version-control metadata, the project instruction file, the shell's
//! start-up files, editor and engine settings, keys, and the connector
//! list. Reading them stays allowed. Names are compared in lower case,
//! all of Unicode: this check sees spellings only, and the engine's
//! service compares what it opened.

/// Version-control metadata folders, at any depth.
pub const VCS: &[&str] = &[".git", ".hg", ".svn", ".jj"];
/// Folders of settings and keys, at any depth.
pub const SETTINGS: &[&str] = &[".vscode", ".idea", ".isonomic", ".ssh"];
/// Files that are protected wherever they are: the instruction file and
/// its override, the start-up files, and the connector list.
pub const FILES: &[&str] = &[
    "agents.md",
    "agents.override.md",
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".profile",
    ".envrc",
    ".npmrc",
    "connectors.json",
];
/// The start-up files of a shell or a tool, which run on their own.
pub const STARTUP: &[&str] = &[
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".profile",
    ".envrc",
    ".npmrc",
];
/// Secret places under the home folder, kept from a confined command.
pub const SECRETS: &[&str] = &[
    ".ssh/id",
    ".git-credentials",
    ".netrc",
    ".gnupg",
    "login.keychain",
];

/// Whether a `/`-separated logical path is a protected place or lies in
/// one.
pub fn is_protected(path: &str) -> bool {
    let segments: Vec<String> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect();
    let any = |list: &[&str]| segments.iter().any(|s| list.contains(&s.as_str()));
    let last = segments.last().map(String::as_str).unwrap_or("");
    any(VCS) || any(SETTINGS) || FILES.contains(&last)
}

/// The places inside a writable folder that no command may change: its
/// hooks and settings, and its start-up files.
pub fn never_for(folder: &str) -> Vec<String> {
    let fixed = [
        ".git/hooks",
        ".git/config",
        ".hg/hgrc",
        ".vscode",
        ".idea",
        ".isonomic",
        ".ssh",
    ];
    let names = fixed.iter().chain(STARTUP);
    names.map(|n| format!("{folder}/{n}")).collect()
}

/// The secret places under the home folder, as a confining backend reads
/// them.
pub fn home_secrets() -> Vec<String> {
    SECRETS.iter().map(|s| format!("~/{s}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_never_list_names_each_place_once() {
        let all = never_for("f1");
        assert_eq!(all.len(), 17);
        assert!(all.iter().all(|p| is_protected(p)), "{all:?}");
        let mut unique = all.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), all.len());
        assert_eq!(home_secrets()[0], "~/.ssh/id");
    }
}
