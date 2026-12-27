// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Protected places: what the kits never change, whatever is granted.
//! Version-control metadata, the project instruction file, the shell's
//! start-up files, editor and engine settings, keys, and the connector
//! list. Reading them stays allowed. Names are compared in lower case,
//! all of Unicode: this check sees spellings only, and the engine's
//! service compares what it opened.

/// Version-control metadata folders, at any depth.
pub const VCS: &[&str] = &[".git", ".hg", ".svn", ".jj", ".bzr", ".sl"];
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

/// The places inside a writable folder that no command may read or
/// write: its keys and secret files.
pub fn never_for(folder: &str) -> Vec<String> {
    let secrets = SECRETS.iter().filter(|s| !s.starts_with(".ssh/"));
    let names = std::iter::once(&".ssh").chain(secrets);
    names.map(|n| format!("{folder}/{n}")).collect()
}

/// The places inside a writable folder that a command may read and not
/// change or create: they make code run later without an approval. The
/// repository's hooks and settings first
/// ([`harness_core::shell::PROTECTED`]), then the other settings folders
/// and the start-up files. Each once.
pub fn read_only_for(folder: &str) -> Vec<String> {
    let more = [".hg/hgrc", ".vscode", ".idea", ".isonomic"];
    let names = harness_core::shell::PROTECTED
        .iter()
        .chain(&more)
        .chain(STARTUP);
    let mut out: Vec<String> = Vec::new();
    for n in names {
        let place = format!("{folder}/{n}");
        if !out.contains(&place) {
            out.push(place);
        }
    }
    out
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
    fn the_never_and_read_only_lists_name_each_place_once() {
        let never = never_for("f1");
        assert_eq!(never[0], "f1/.ssh");
        let read_only = read_only_for("f1");
        assert_eq!(read_only[..2], ["f1/.git/hooks", "f1/.git/config"]);
        assert_eq!(read_only.len(), 7 + 4 + STARTUP.len() - 1);
        for list in [&never, &read_only] {
            let mut unique = list.to_vec();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), list.len());
        }
        assert!(never.iter().all(|n| !read_only.contains(n)));
        assert!(read_only.contains(&"f1/.zshrc".to_owned()));
        assert_eq!(home_secrets()[0], "~/.ssh/id");
    }
}
