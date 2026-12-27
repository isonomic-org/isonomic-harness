// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A scrubbed environment: the names a command's environment keeps. A
//! backend builds each command's environment with [`filter`]; the person's
//! extra names and the names they marked as safe come from the engine.
//! Nothing here reads the environment.

/// Names every command keeps.
pub const ALLOWED: &[&str] = &[
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "TERM", "LANG", "TZ", "TMPDIR", "PWD",
];
/// Words that make a name a secret, compared in upper case.
pub const SECRET_WORDS: &[&str] = &[
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "API_KEY",
    "APIKEY",
    "PRIVATE",
    "CREDENTIAL",
    "AUTH",
    "SESSION",
    "COOKIE",
];

/// The names kept, in the order given: allowed, `LC_` or extra, and not
/// a secret unless marked.
pub fn filter<'a>(names: &[&'a str], extra: &[&str], marked: &[&str]) -> Vec<&'a str> {
    names
        .iter()
        .copied()
        .filter(|n| ALLOWED.contains(n) || n.starts_with("LC_") || extra.contains(n))
        .filter(|n| {
            let upper = n.to_uppercase();
            marked.contains(n) || !SECRET_WORDS.iter().any(|w| upper.contains(w))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-PRM-20-1
    #[test]
    fn only_allowed_names_stay_and_secrets_go_unless_marked() {
        let names = [
            "PATH",
            "API_TOKEN",
            "LC_ALL",
            "HOME",
            "GITHUB_TOKEN",
            "EDITOR",
            "AUTH_HEADER",
        ];
        assert_eq!(filter(&names, &[], &[]), ["PATH", "LC_ALL", "HOME"]);
        let extra = ["EDITOR", "GITHUB_TOKEN"];
        assert_eq!(
            filter(&names, &extra, &[]),
            ["PATH", "LC_ALL", "HOME", "EDITOR"]
        );
        assert_eq!(
            filter(&names, &extra, &["GITHUB_TOKEN"]),
            ["PATH", "LC_ALL", "HOME", "GITHUB_TOKEN", "EDITOR"]
        );
    }
}
