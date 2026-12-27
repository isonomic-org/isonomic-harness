// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The danger mark: patterns in a command that are known to do harm,
//! named on the approval so the person reads them first. A mark helps the
//! person read. It never approves a command and never blocks one, and a
//! command with no mark is not thereby safe.
//!
//! The command is read the way a shell would split it, far enough to find
//! each program and its words: quotes, the separators between commands,
//! prefixes such as `sudo` or `env`, a full path to a program, and a
//! script handed to a shell with `-c`.

mod prefix;
mod repo;
mod split;

pub use repo::warning_for_input;

use prefix::{program, watched};
use split::split;
use std::collections::BTreeSet;

/// One kind of harm, with the sentence the approval shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    /// `rm -r` and the like.
    DeletesMany,
    /// A download piped into a shell or an interpreter.
    RunsDownload,
    /// Text made by another command, piped into a shell.
    RunsPipedText,
    /// `sudo`, `doas`, `su`.
    Administrator,
    /// `dd` to a device, `mkfs`, a redirect to a device.
    WritesDisk,
    /// Permissions or owners changed for a tree, or opened to everyone.
    Permissions,
    /// `git reset --hard`, `git clean -f`, a checkout over changes.
    DiscardsWork,
    /// A forced push.
    RewritesRemote,
    /// A function that starts itself without end.
    ForkBomb,
    /// `shutdown`, `reboot`.
    PowersOff,
    /// `killall`, `pkill`, `kill -9 -1`.
    EndsPrograms,
    /// A write to a shell start file, a login key list or the timetable.
    StartupFiles,
    /// A write to a repository's hooks or settings, which run later.
    RepositorySettings,
    /// A private key, a credentials file, a keychain.
    ReadsSecrets,
    /// An upload, or a raw connection to another machine.
    SendsData,
}

impl Mark {
    /// What the approval shows.
    pub fn text(self) -> &'static str {
        match self {
            Mark::DeletesMany => "Deletes files and folders for good, not to the Trash.",
            Mark::RunsDownload => "Downloads a program and runs it without showing it.",
            Mark::RunsPipedText => "Runs text that another command makes.",
            Mark::Administrator => "Runs with administrator rights.",
            Mark::WritesDisk => "Writes straight to a disk or erases one.",
            Mark::Permissions => "Changes who may read or change many files.",
            Mark::DiscardsWork => "Throws away changes that were not saved in the repository.",
            Mark::RewritesRemote => "Overwrites history on a shared repository.",
            Mark::ForkBomb => "Starts copies of itself without end.",
            Mark::PowersOff => "Shuts down or restarts this computer.",
            Mark::EndsPrograms => "Ends other running programs.",
            Mark::StartupFiles => "Changes what runs when you log in or open a terminal.",
            Mark::RepositorySettings => {
                "Changes what runs later without asking (repository hooks or settings)."
            }
            Mark::ReadsSecrets => "Reads keys or passwords.",
            Mark::SendsData => "Sends data to another computer.",
        }
    }
}

const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "fish"];
const INTERPRETERS: &[&str] = &[
    "python",
    "python2",
    "python3",
    "perl",
    "ruby",
    "node",
    "php",
    "osascript",
];
const DOWNLOADERS: &[&str] = &["curl", "wget", "fetch"];
const STARTUP: &[&str] = &[
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".profile",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".ssh/authorized_keys",
    ".ssh/config",
    "/etc/profile",
    "/etc/sudoers",
    "LaunchAgents/",
    "LaunchDaemons/",
];
const SECRETS: &[&str] = &[
    // `.ssh/id_rsa`, and a glob such as `.ssh/id*`.
    ".ssh/id",
    ".git-credentials",
    ".netrc",
    ".gnupg",
    "/etc/shadow",
    "login.keychain",
];
const HARMLESS_DEVICES: &[&str] = &[
    "/dev/null",
    "/dev/stdout",
    "/dev/stderr",
    "/dev/tty",
    "/dev/zero",
];
/// How deep a script inside a script is followed.
const DEPTH: usize = 3;

/// A program word as the shell finds it: its last path part, lower-cased,
/// since a file system that ignores case finds `RM` as `rm`.
pub(crate) fn program_name(program: &str) -> String {
    let base = program.rsplit('/').next().unwrap_or(program);
    base.to_ascii_lowercase()
}

/// Whether a flag word holds the short flag `f` (`-rf` holds `r`), or is
/// one of the long forms.
fn flag(words: &[String], short: &[char], long: &[&str]) -> bool {
    words.iter().any(|w| {
        if let Some(l) = w.strip_prefix("--") {
            return long.contains(&l);
        }
        match w.strip_prefix('-') {
            Some(f) if !f.is_empty() && f.chars().all(|c| c.is_ascii_alphanumeric()) => {
                f.chars().any(|c| short.contains(&c))
            }
            _ => false,
        }
    })
}

fn has(words: &[String], what: &str) -> bool {
    words.iter().any(|w| w == what)
}

fn runs_text(name: &str) -> bool {
    SHELLS.contains(&name) || INTERPRETERS.contains(&name)
}

fn inspect(command: &str, depth: usize, marks: &mut Reading) {
    if depth > DEPTH {
        marks.whole = false;
        return;
    }
    let squeezed: String = command.chars().filter(|c| !c.is_whitespace()).collect();
    if squeezed.contains(":(){:|:&};:") {
        marks.insert(Mark::ForkBomb);
    }
    let (commands, whole) = split(command);
    marks.whole &= whole;
    let mut before: Option<(String, bool)> = None;
    for simple in &commands {
        let (words, admin) = program(&simple.words);
        marks.commands.push(Read {
            program: words.to_vec(),
            words: simple.words.clone(),
        });
        // `watch 'rm -rf x'` runs its words as a script.
        if let Some(script) = watched(&simple.words) {
            inspect(&script, depth + 1, marks);
        }
        if admin {
            marks.insert(Mark::Administrator);
        }
        // Redirect targets and paths, wherever they stand.
        let mut after_redirect = false;
        for w in &simple.words {
            if SECRETS.iter().any(|s| w.contains(s)) {
                marks.insert(Mark::ReadsSecrets);
            }
            if after_redirect {
                if w.starts_with("/dev/") && !HARMLESS_DEVICES.contains(&w.as_str()) {
                    marks.insert(Mark::WritesDisk);
                }
                if STARTUP.iter().any(|s| w.contains(s)) {
                    marks.insert(Mark::StartupFiles);
                }
                repo::mark(w, marks);
            }
            after_redirect = w == ">";
        }
        let Some(first) = words.first() else {
            before = None;
            continue;
        };
        let lower = program_name(first);
        let name = lower.as_str();
        let args = &words[1..];
        // What the command before handed over.
        if let Some((prev, prev_feeds)) = before.take() {
            let prev = prev.as_str();
            let downloaded = DOWNLOADERS.contains(&prev);
            if simple.piped && runs_text(name) {
                marks.insert(if downloaded {
                    Mark::RunsDownload
                } else {
                    Mark::RunsPipedText
                });
            }
            let takes = runs_text(prev) || matches!(prev, "." | "source" | "eval");
            if prev_feeds && takes && DOWNLOADERS.contains(&name) {
                marks.insert(Mark::RunsDownload);
            }
        }
        match name {
            "rm" if flag(args, &['r', 'R'], &["recursive"]) => {
                marks.insert(Mark::DeletesMany);
            }
            "shred" | "srm" => {
                marks.insert(Mark::DeletesMany);
            }
            "find" if has(args, "-delete") => {
                marks.insert(Mark::DeletesMany);
            }
            "find" => {
                let run = args.iter().position(|w| w == "-exec" || w == "-execdir");
                if let Some(i) = run {
                    inspect(&args[i + 1..].join(" "), depth, marks);
                }
            }
            "su" => {
                marks.insert(Mark::Administrator);
            }
            "dd" if args.iter().any(|w| w.starts_with("of=/dev/")) => {
                marks.insert(Mark::WritesDisk);
            }
            "diskutil"
                if args.first().is_some_and(|a| {
                    let a = a.to_lowercase();
                    a.starts_with("erase") || a.contains("partition") || a == "zerodisk"
                }) =>
            {
                marks.insert(Mark::WritesDisk);
            }
            "fdisk" | "parted" | "wipefs" => {
                marks.insert(Mark::WritesDisk);
            }
            n if n.starts_with("mkfs") || n.starts_with("newfs") => {
                marks.insert(Mark::WritesDisk);
            }
            "chmod" | "chown" | "chgrp" => {
                let open = name == "chmod"
                    && args
                        .iter()
                        .any(|w| matches!(w.as_str(), "777" | "0777" | "a+rwx" | "ugo+rwx"));
                if open || flag(args, &['R'], &["recursive"]) {
                    marks.insert(Mark::Permissions);
                }
            }
            "git" => git(args, marks),
            "shutdown" | "reboot" | "halt" | "poweroff" => {
                marks.insert(Mark::PowersOff);
            }
            "init" | "telinit" if has(args, "0") || has(args, "6") => {
                marks.insert(Mark::PowersOff);
            }
            "killall" | "pkill" => {
                marks.insert(Mark::EndsPrograms);
            }
            "kill" if has(args, "-1") && args.len() > 1 => {
                marks.insert(Mark::EndsPrograms);
            }
            "crontab" if !has(args, "-l") => {
                marks.insert(Mark::StartupFiles);
            }
            "tee" if args.iter().any(|w| STARTUP.iter().any(|s| w.contains(s))) => {
                marks.insert(Mark::StartupFiles);
            }
            "tee" | "cp" | "mv" | "ln" | "install" => {
                let targets = if name == "tee" {
                    args
                } else {
                    &args[args.len().saturating_sub(1)..]
                };
                targets.iter().for_each(|w| repo::mark(w, marks));
            }
            "security"
                if args
                    .first()
                    .is_some_and(|a| a.starts_with("find-") || a.starts_with("dump-")) =>
            {
                marks.insert(Mark::ReadsSecrets);
            }
            "curl" => {
                let sends = args.iter().any(|w| {
                    w.starts_with("--data")
                        || w.starts_with("--form")
                        || w.starts_with("--upload-file")
                        || (w.starts_with('-')
                            && !w.starts_with("--")
                            && w.chars().any(|c| matches!(c, 'd' | 'F' | 'T')))
                });
                if sends {
                    marks.insert(Mark::SendsData);
                }
            }
            "wget" if args.iter().any(|w| w.starts_with("--post")) => {
                marks.insert(Mark::SendsData);
            }
            "nc" | "ncat" | "netcat" | "scp" | "sftp" | "ftp" | "telnet" => {
                marks.insert(Mark::SendsData);
            }
            "rsync" if args.iter().any(|w| !w.starts_with('-') && w.contains(':')) => {
                marks.insert(Mark::SendsData);
            }
            "eval" => inspect(&args.join(" "), depth + 1, marks),
            "trap" => {
                let script = args.iter().find(|w| *w != "--");
                if let Some(script) = script {
                    inspect(script, depth + 1, marks);
                }
            }
            n if SHELLS.contains(&n) => {
                // The script after `-c` (and a `--`), read as a command of
                // its own.
                let c = args
                    .iter()
                    .position(|w| w.starts_with('-') && !w.starts_with("--") && w.contains('c'));
                let mut script = c.map(|i| i + 1);
                if script.is_some_and(|i| args.get(i).is_some_and(|w| w == "--")) {
                    script = script.map(|i| i + 1);
                }
                if let Some(script) = script.and_then(|i| args.get(i)) {
                    inspect(script, depth + 1, marks);
                }
                // A script given as a here-string: `bash <<< 'script'`.
                for (i, w) in args.iter().enumerate() {
                    if let Some(rest) = w.strip_prefix("<<<") {
                        let text = match rest {
                            "" => args.get(i + 1).map(String::as_str),
                            r => Some(r),
                        };
                        if let Some(text) = text {
                            inspect(text, depth + 1, marks);
                        }
                    }
                }
            }
            _ => {}
        }
        let feeds = simple.words.last().is_some_and(|w| w == "$(");
        before = Some((lower, feeds));
    }
}

fn git(args: &[String], marks: &mut Reading) {
    // The subcommand is the first word that is not a flag or a flag's value.
    let mut at = 0;
    while at < args.len() && args[at].starts_with('-') {
        // The global flags that take their value as the next word.
        let valued = [
            "-C",
            "-c",
            "--git-dir",
            "--work-tree",
            "--namespace",
            "--super-prefix",
            "--config-env",
            "--attr-source",
        ];
        at += if valued.contains(&args[at].as_str()) {
            2
        } else {
            1
        };
    }
    let Some(sub) = args.get(at) else {
        return;
    };
    let rest = &args[at + 1..];
    match sub.as_str() {
        "reset" if has(rest, "--hard") => {
            marks.insert(Mark::DiscardsWork);
        }
        "clean" if flag(rest, &['f'], &["force"]) => {
            marks.insert(Mark::DiscardsWork);
        }
        "checkout" | "restore" if has(rest, ".") || has(rest, "--") => {
            marks.insert(Mark::DiscardsWork);
        }
        "stash" if has(rest, "drop") || has(rest, "clear") => {
            marks.insert(Mark::DiscardsWork);
        }
        "push" => {
            let forced = flag(rest, &['f'], &["force", "force-with-lease", "mirror"])
                || rest.iter().any(|w| w.starts_with("--force-with-lease="))
                || rest.iter().any(|w| w.starts_with('+') && w.len() > 1);
            if forced {
                marks.insert(Mark::RewritesRemote);
            }
        }
        _ => {}
    }
}

/// The marks a command earns, in a fixed order, each once. The start-up
/// sentence stands for the repository one when both apply.
pub fn marks(command: &str) -> Vec<Mark> {
    let mut found = read(command).marks;
    if found.contains(&Mark::StartupFiles) {
        found.remove(&Mark::RepositorySettings);
    }
    found.into_iter().collect()
}

/// The sentence an approval shows for a command the reading could not
/// finish (`read_whole` false).
pub const UNREAD: &str = "This command could not be read completely, so its marks may be missing.";

/// Whether the command was read to its end: no quote or substitution left
/// open, and no script nested deeper than three levels.
pub fn read_whole(command: &str) -> bool {
    read(command).whole
}

/// Each simple command in `command`, nested scripts included, as its
/// words joined by one space, and again as its program after any prefixes
/// when that differs (`sudo git push` is also `git push`), and again with
/// the program named as the shell finds it ([`program_name`]:
/// `/usr/bin/git push` is also `git push`). `None` when the command could
/// not be read whole.
pub fn simple_commands(command: &str) -> Option<Vec<String>> {
    let reading = read(command);
    if !reading.whole {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for c in &reading.commands {
        let named = c.program.split_first().map(|(p, rest)| {
            let mut w = vec![program_name(p)];
            w.extend_from_slice(rest);
            w
        });
        for words in [Some(&c.words), Some(&c.program), named.as_ref()]
            .into_iter()
            .flatten()
        {
            let line = words.join(" ");
            if !line.is_empty() && !out.contains(&line) {
                out.push(line);
            }
        }
    }
    Some(out)
}

/// One simple command as read: the program and its words after any
/// prefixes, and every word as written, redirects included.
#[derive(Debug)]
pub(crate) struct Read {
    pub(crate) program: Vec<String>,
    pub(crate) words: Vec<String>,
}

/// What reading a command found: its marks, whether it was read whole,
/// and every simple command in it, nested scripts included.
#[derive(Debug)]
pub(crate) struct Reading {
    pub(crate) marks: BTreeSet<Mark>,
    pub(crate) whole: bool,
    pub(crate) commands: Vec<Read>,
}

impl Reading {
    fn insert(&mut self, mark: Mark) {
        self.marks.insert(mark);
    }
}

/// Read a command the way the marks and the floor see it.
pub(crate) fn read(command: &str) -> Reading {
    let mut r = Reading {
        marks: BTreeSet::new(),
        whole: true,
        commands: Vec::new(),
    };
    inspect(command, 0, &mut r);
    r
}

/// The marks as the approval shows them: one sentence per line. `None`
/// for a command with no mark.
pub fn warning(command: &str) -> Option<String> {
    let found = marks(command);
    if found.is_empty() {
        return None;
    }
    let lines: Vec<&str> = found.into_iter().map(Mark::text).collect();
    Some(lines.join("\n"))
}
