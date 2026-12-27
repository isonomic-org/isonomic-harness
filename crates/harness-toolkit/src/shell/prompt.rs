// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading what a process shows: a request for a password, a line that
//! waits for an answer, the program that reads code from its input, and
//! how long it has run, in words.

use super::danger::{program_name, read};
use harness_core::shell::WAITING_SILENCE_MS;

/// Programs that run what is typed into them as code.
const INTERPRETERS: &[&str] = &[
    "sh", "bash", "zsh", "python", "python3", "node", "ruby", "irb", "psql", "sqlite3", "mysql",
];

/// Whether a process's last line asks for a password: trimmed and in
/// lower case, it ends with `password:` or `passphrase:`, or holds
/// `password for` or `enter passphrase`.
pub fn is_secret_prompt(line: &str) -> bool {
    let l = line.trim().to_lowercase();
    l.ends_with("password:")
        || l.ends_with("passphrase:")
        || l.contains("password for")
        || l.contains("enter passphrase")
}

/// The fallback for a backend that cannot see a blocked read: the output
/// ends inside a line and nothing came for [`WAITING_SILENCE_MS`].
pub fn inferred_waiting(last_output: &str, silence_ms: u64) -> bool {
    silence_ms >= WAITING_SILENCE_MS && !last_output.is_empty() && !last_output.ends_with('\n')
}

/// The program a command starts that reads code from its input, read
/// from its first separate command as the danger reader splits it, a
/// full path reduced to its last part.
pub fn interpreter(command: &str) -> Option<&'static str> {
    let reading = read(command);
    let first = reading.commands.first()?.program.first()?;
    let name = program_name(first);
    INTERPRETERS.iter().copied().find(|p| *p == name)
}

/// `45 s`, `4 min`, `2 h 5 min`: seconds under a minute, whole minutes
/// under an hour, else hours and minutes.
pub fn elapsed_words(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s} s"),
        60..=3599 => format!("{} min", s / 60),
        _ => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-SHL-21-3
    #[test]
    fn an_open_line_after_silence_is_taken_for_waiting() {
        assert!(inferred_waiting("Name: ", 3_000));
        assert!(!inferred_waiting("Name: ", 2_999));
        assert!(!inferred_waiting("done\n", 60_000));
        assert!(!inferred_waiting("", 60_000));
    }

    // T-SHL-22-1
    #[test]
    fn a_password_prompt_is_known_and_its_lookalikes_are_not() {
        for yes in [
            "Password:",
            "[sudo] password for kim: ",
            "Enter passphrase for key '/home/k/.ssh/id_ed25519':",
            "  Passphrase: ",
            "kim@host's password:",
        ] {
            assert!(is_secret_prompt(yes), "{yes}");
        }
        for no in [
            "Password hint: ",
            "Enter password policy name",
            "Name: ",
            "",
        ] {
            assert!(!is_secret_prompt(no), "{no}");
        }
    }

    #[test]
    fn interpreters_and_elapsed_words() {
        assert_eq!(interpreter("python3 -i"), Some("python3"));
        assert_eq!(interpreter("/usr/bin/node"), Some("node"));
        assert_eq!(interpreter("sh install.sh"), Some("sh"));
        assert_eq!(interpreter("npm run dev"), None);
        assert_eq!(elapsed_words(45_000), "45 s");
        assert_eq!(elapsed_words(240_000), "4 min");
        assert_eq!(elapsed_words(7_500_000), "2 h 5 min");
    }
}
