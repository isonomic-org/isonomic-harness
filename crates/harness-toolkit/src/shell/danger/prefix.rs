// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The prefixes a command may stand behind (`sudo`, `env`, `nice` and the
//! like), with their own flags, so the program after them is found.

use super::base;

const PREFIXES: &[&str] = &[
    "sudo",
    "doas",
    "env",
    "nohup",
    "time",
    "command",
    "exec",
    "nice",
    "xargs",
    "builtin",
    "timeout",
    "stdbuf",
    "caffeinate",
    "arch",
    "watch",
];

/// Shell words after which a command starts (`then rm -rf x`).
const KEYWORDS: &[&str] = &["if", "then", "else", "elif", "do", "while", "until", "!"];

/// The flags of a prefix that take a value: the short ones, and the long
/// ones that take theirs as the next word. Without them the value would
/// be read as the program (`sudo -u root rm -rf x`).
fn takes_value(prefix: &str) -> (&'static str, &'static [&'static str]) {
    match prefix {
        "sudo" => (
            "CDghpRrTtUu",
            &[
                "close-from",
                "chdir",
                "group",
                "host",
                "prompt",
                "chroot",
                "role",
                "command-timeout",
                "type",
                "other-user",
                "user",
            ],
        ),
        "doas" => ("Cu", &[]),
        "env" => ("uCSP", &["unset", "chdir", "split-string"]),
        "nice" => ("n", &["adjustment"]),
        "time" => ("of", &["output", "format"]),
        "exec" => ("a", &[]),
        "xargs" => (
            "IJnPLsdEaRS",
            &[
                "max-args",
                "max-procs",
                "max-chars",
                "delimiter",
                "arg-file",
            ],
        ),
        "timeout" => ("sk", &["signal", "kill-after"]),
        "stdbuf" => ("ioe", &["input", "output", "error"]),
        "caffeinate" => ("tw", &[]),
        "arch" => ("d", &["arch"]),
        "watch" => ("dn", &["differences", "interval"]),
        _ => ("", &[]),
    }
}

/// The index after a prefix's own flags and their values, from `at`.
fn after_flags(prefix: &str, words: &[String], mut at: usize) -> usize {
    let (short, long) = takes_value(prefix);
    while at < words.len() {
        let w = words[at].as_str();
        at += 1;
        if w == "--" {
            break;
        }
        if prefix == "arch" && w == "-arch" {
            at += 1;
        } else if let Some(l) = w.strip_prefix("--") {
            // `--user=root` holds its value; `--user root` takes the next.
            if long.contains(&l) {
                at += 1;
            }
        } else if let Some(f) = w.strip_prefix('-') {
            // In `-iu root` the last flag takes the next word; in
            // `-uroot` the value is in the word.
            let value = f.find(|c| short.contains(c));
            if value.is_some_and(|i| i + 1 == f.len()) {
                at += 1;
            }
        } else {
            return at - 1;
        }
    }
    at.min(words.len())
}

/// For `watch` without `-x`, the script it hands to a shell: its words
/// after its flags, joined. `None` for any other command.
pub(super) fn watched(words: &[String]) -> Option<String> {
    let first = words.first()?;
    if !base(first).eq_ignore_ascii_case("watch") {
        return None;
    }
    let at = after_flags("watch", words, 1);
    let exec = words[1..at]
        .iter()
        .any(|w| w == "--exec" || (w.starts_with('-') && !w.starts_with("--") && w.contains('x')));
    let rest = &words[at..];
    (!exec && !rest.is_empty()).then(|| rest.join(" "))
}

/// The words after any prefixes, the program first; and whether a prefix
/// gave administrator rights.
pub(super) fn program(words: &[String]) -> (&[String], bool) {
    let mut at = 0;
    let mut admin = false;
    while at < words.len() {
        let w = words[at].as_str();
        let is_assignment = w.split_once('=').is_some_and(|(k, _)| {
            !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_')
        });
        if is_assignment || KEYWORDS.contains(&w) {
            at += 1;
        } else if let Some(p) = PREFIXES.iter().find(|p| base(w).eq_ignore_ascii_case(p)) {
            admin |= matches!(*p, "sudo" | "doas");
            at = after_flags(p, words, at + 1);
            // `timeout` takes its duration before the program.
            if *p == "timeout" && at < words.len() {
                at += 1;
            }
        } else {
            break;
        }
    }
    (&words[at..], admin)
}
