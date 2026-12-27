// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A scrubbed environment: the names a command's environment keeps, and
//! the variables the tool sets on top. A backend builds each command's
//! environment as [`filter`] of its own variables, then `Command.env` in
//! order; with neither `LANG` nor an `LC_` name it adds `LC_ALL=C.UTF-8`,
//! and an empty `PATH` is [`PATH_DEFAULT`]. The person's extra names and
//! the names they marked as safe come from the engine. Nothing here reads
//! the environment.

use harness_core::SessionId;

/// Names every command keeps.
pub const ALLOWED: &[&str] = &[
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "TERM", "LANG", "TZ", "TMPDIR", "PWD",
];
/// Words that make a name a secret ([`harness_core::shell::is_secret_name`]).
pub use harness_core::shell::SECRET_WORDS;
/// The `PATH` a backend uses when its own is empty.
pub const PATH_DEFAULT: &str = "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";

/// The names kept, in the order given: allowed, `LC_` or extra, and not
/// a secret unless marked.
pub fn filter<'a>(names: &[&'a str], extra: &[&str], marked: &[&str]) -> Vec<&'a str> {
    names
        .iter()
        .copied()
        .filter(|n| ALLOWED.contains(n) || n.starts_with("LC_") || extra.contains(n))
        .filter(|n| marked.contains(n) || !harness_core::shell::is_secret_name(n))
        .collect()
}

/// The variables the tool sets on a command, in order: no colour, the
/// terminal's kind, no pager, the session and, when there is one, the
/// read-only place of the skills.
pub fn command_env(
    session: &SessionId,
    skills: Option<&str>,
    terminal: bool,
) -> Vec<(String, String)> {
    let term = if terminal { "xterm" } else { "dumb" };
    let mut env = vec![
        ("NO_COLOR", "1".to_owned()),
        ("TERM", term.to_owned()),
        ("PAGER", "cat".to_owned()),
        ("GIT_PAGER", "cat".to_owned()),
        ("ISONOMIC_SESSION", session.to_string()),
    ];
    if let Some(place) = skills {
        env.push(("ISONOMIC_SKILLS", place.to_owned()));
    }
    env.into_iter().map(|(n, v)| (n.to_owned(), v)).collect()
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
            "OAUTH_CLIENT",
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
