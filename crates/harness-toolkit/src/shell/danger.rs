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
const PREFIXES: &[&str] = &[
    "sudo", "doas", "env", "nohup", "time", "command", "exec", "nice", "xargs", "builtin",
];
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
    ".ssh/id_",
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

/// One simple command: its words, and whether it reads the output of the
/// one before it. A command whose output another takes as its text (a
/// command or process substitution) is preceded by one ending in `$(`.
#[derive(Debug, Default)]
struct Simple {
    words: Vec<String>,
    piped: bool,
}

/// Split a command line into simple commands. Single quotes hold
/// everything; double quotes hold everything but a command substitution;
/// a backslash takes the next character as it is.
#[allow(unused_assignments)]
fn split(command: &str) -> Vec<Simple> {
    let mut out: Vec<Simple> = Vec::new();
    let mut cur = Simple::default();
    let mut word = String::new();
    let mut has_word = false;
    let (mut single, mut double, mut ticked) = (false, false, false);
    // The quoting each open bracket interrupted, to take up again after it.
    let mut outer: Vec<bool> = Vec::new();
    let mut chars = command.chars().peekable();
    macro_rules! end_word {
        () => {
            if has_word {
                cur.words.push(std::mem::take(&mut word));
                has_word = false;
            }
        };
    }
    macro_rules! end_command {
        ($piped:expr) => {
            end_word!();
            let next = Simple {
                piped: $piped,
                ..Simple::default()
            };
            let done = std::mem::replace(&mut cur, next);
            if !done.words.is_empty() {
                out.push(done);
            } else {
                // Nothing stood between two separators: what the earlier
                // one said still holds.
                cur.piped |= done.piped;
            }
        };
    }
    while let Some(c) = chars.next() {
        if single {
            if c == '\'' {
                single = false;
            } else {
                word.push(c);
            }
            continue;
        }
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    if n != '\n' {
                        word.push(n);
                        has_word = true;
                    }
                }
            }
            '\'' if !double => {
                single = true;
                has_word = true;
            }
            '"' => {
                double = !double;
                has_word = true;
            }
            '$' if chars.peek() == Some(&'(') => {
                chars.next();
                end_word!();
                cur.words.push("$(".into());
                end_command!(false);
                outer.push(double);
                double = false;
            }
            '`' => {
                ticked = !ticked;
                end_word!();
                if ticked {
                    cur.words.push("$(".into());
                }
                end_command!(false);
            }
            _ if double => word.push(c),
            '<' if chars.peek() == Some(&'(') => {
                chars.next();
                end_word!();
                cur.words.push("$(".into());
                end_command!(false);
                outer.push(false);
            }
            '(' => {
                end_command!(false);
                outer.push(false);
            }
            ')' => {
                end_command!(false);
                double = outer.pop().unwrap_or(false);
            }
            ';' | '\n' | '{' | '}' => {
                end_command!(false);
            }
            '&' => {
                // `>&2` and `&>` are redirects, not separators.
                let redirect = word.ends_with('>') || chars.peek() == Some(&'>');
                if redirect {
                    word.push(c);
                } else {
                    if chars.peek() == Some(&'&') {
                        chars.next();
                    }
                    end_command!(false);
                }
            }
            '|' => {
                let or = chars.peek() == Some(&'|');
                // `||` and `|&` are both two characters.
                if or || chars.peek() == Some(&'&') {
                    chars.next();
                }
                end_command!(!or);
            }
            '>' => {
                // The redirect is its own word, so its target is the next.
                let digits = !word.is_empty() && word.chars().all(|d| d.is_ascii_digit());
                if digits || word == "&" {
                    word.clear();
                    has_word = false;
                }
                end_word!();
                if chars.peek() == Some(&'>') || chars.peek() == Some(&'|') {
                    chars.next();
                }
                cur.words.push(">".into());
            }
            c if c.is_whitespace() => {
                end_word!();
            }
            _ => {
                word.push(c);
                has_word = true;
            }
        }
    }
    end_command!(false);
    out
}

fn base(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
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

/// The words after any prefixes, the program first; and whether a prefix
/// gave administrator rights.
fn program(words: &[String]) -> (&[String], bool) {
    let mut at = 0;
    let mut admin = false;
    while at < words.len() {
        let w = words[at].as_str();
        let is_assignment = w.split_once('=').is_some_and(|(k, _)| {
            !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_')
        });
        if is_assignment {
            at += 1;
        } else if PREFIXES.contains(&base(w)) {
            admin |= matches!(base(w), "sudo" | "doas");
            at += 1;
            // The prefix's own flags.
            while at < words.len() && words[at].starts_with('-') {
                at += 1;
            }
        } else {
            break;
        }
    }
    (&words[at..], admin)
}

fn runs_text(name: &str) -> bool {
    SHELLS.contains(&name) || INTERPRETERS.contains(&name)
}

fn inspect(command: &str, depth: usize, marks: &mut BTreeSet<Mark>) {
    let squeezed: String = command.chars().filter(|c| !c.is_whitespace()).collect();
    if squeezed.contains(":(){:|:&};:") {
        marks.insert(Mark::ForkBomb);
    }
    let commands = split(command);
    let mut before: Option<(&str, bool)> = None;
    for simple in &commands {
        let (words, admin) = program(&simple.words);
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
            }
            after_redirect = w == ">";
        }
        let Some(first) = words.first() else {
            before = None;
            continue;
        };
        let name = base(first);
        let args = &words[1..];
        // What the command before handed over.
        if let Some((prev, prev_feeds)) = before {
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
            "eval" if depth < DEPTH => inspect(&args.join(" "), depth + 1, marks),
            n if SHELLS.contains(&n) && depth < DEPTH => {
                // The script after `-c`, read as a command of its own.
                let c = args
                    .iter()
                    .position(|w| w.starts_with('-') && !w.starts_with("--") && w.contains('c'));
                if let Some(script) = c.and_then(|i| args.get(i + 1)) {
                    inspect(script, depth + 1, marks);
                }
            }
            _ => {}
        }
        let feeds = simple.words.last().is_some_and(|w| w == "$(");
        before = Some((name, feeds));
    }
}

fn git(args: &[String], marks: &mut BTreeSet<Mark>) {
    // The subcommand is the first word that is not a flag or a flag's value.
    let mut at = 0;
    while at < args.len() && args[at].starts_with('-') {
        at += if matches!(args[at].as_str(), "-C" | "-c") {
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

/// The marks a command earns, in a fixed order, each once.
pub fn marks(command: &str) -> Vec<Mark> {
    let mut found = BTreeSet::new();
    inspect(command, 0, &mut found);
    found.into_iter().collect()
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
