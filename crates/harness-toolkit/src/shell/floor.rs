// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The command floor: a short, fixed list of commands the assistant never
//! runs, whatever the preset, the grants or the person's earlier answers
//! say. Only programs in command position count, read the way the danger
//! marks read them, by name in any case (`RM` is `rm`); quoted text and
//! arguments never do. A command that
//! could not be read whole is not floored: it asks, with a warning.

use super::danger::{program_name, read, Mark};

/// Why a command is never run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Floor {
    /// It deletes a system or home folder.
    RootDelete,
    /// It erases a disk.
    MakesFileSystem,
    /// It writes straight to a disk.
    WritesDisk,
    /// It starts programs without end.
    ForkBomb,
    /// It shuts down or restarts the computer.
    PowersOff,
}

impl Floor {
    /// Every floor, in order.
    pub const ALL: [Floor; 5] = [
        Floor::RootDelete,
        Floor::MakesFileSystem,
        Floor::WritesDisk,
        Floor::ForkBomb,
        Floor::PowersOff,
    ];

    /// Its name, for the audit trail.
    pub fn name(self) -> &'static str {
        match self {
            Floor::RootDelete => "root_delete",
            Floor::MakesFileSystem => "makes_file_system",
            Floor::WritesDisk => "writes_disk",
            Floor::ForkBomb => "fork_bomb",
            Floor::PowersOff => "powers_off",
        }
    }

    /// The floor a refusal text was given for.
    pub fn of_refusal(text: &str) -> Option<Floor> {
        Floor::ALL.into_iter().find(|f| f.refusal() == text)
    }

    /// The sentence the refusal gives.
    pub fn sentence(self) -> &'static str {
        match self {
            Floor::RootDelete => "it deletes a system or home folder",
            Floor::MakesFileSystem => "it erases a disk",
            Floor::WritesDisk => "it writes straight to a disk",
            Floor::ForkBomb => "it would start programs without end",
            Floor::PowersOff => "it shuts down or restarts the computer",
        }
    }

    /// The refusal text.
    pub fn refusal(self) -> String {
        format!(
            "The assistant never runs this: {}. Run it yourself in a terminal if you mean it.",
            self.sentence()
        )
    }
}

const ROOTS: &[&str] = &[
    "/",
    "~",
    "$HOME",
    "${HOME}",
    "/etc",
    "/usr",
    "/bin",
    "/sbin",
    "/var",
    "/System",
    "/Library",
    "/Applications",
    "/home",
    "/Users",
];
const SAFE_DEVICES: &[&str] = &["/dev/null", "/dev/stdout", "/dev/stderr", "/dev/tty"];
const DISKS: &[&str] = &["/dev/sd", "/dev/hd", "/dev/nvme", "/dev/disk", "/dev/rdisk"];
const ERASES: &[&str] = &[
    "eraseDisk",
    "eraseVolume",
    "zeroDisk",
    "secureErase",
    "partitionDisk",
];

fn recursive(w: &str) -> bool {
    match w {
        "-r" | "-R" | "--recursive" => true,
        _ => w.strip_prefix('-').is_some_and(|f| {
            !f.starts_with('-')
                && f.chars().all(|c| c.is_ascii_alphanumeric())
                && f.contains(['r', 'R'])
        }),
    }
}

/// Whether a path part is made only of glob patterns (`*`, `?*`, `.*`,
/// `[a-z]*`): it names whatever is in the folder before it.
fn glob_only(part: &str) -> bool {
    let mut rest = part.strip_prefix('.').unwrap_or(part);
    if rest.is_empty() {
        return false;
    }
    while let Some(c) = rest.chars().next() {
        rest = match c {
            '*' | '?' => &rest[1..],
            '[' => match rest[1..].find(']') {
                Some(end) => &rest[end + 2..],
                None => return false,
            },
            _ => return false,
        };
    }
    true
}

const HOMES: &[&str] = &["~", "$HOME", "${HOME}"];

/// Whether an operand names a root or what is in it. The path is read
/// lexically: `.` parts go, `..` takes off the part before it, trailing
/// parts made only of globs and trailing `/` go; what is left is compared
/// with the roots (`/**`, `/./*`, `/usr/../*`, `~/**` all name a root).
/// Climbing above the home (`~/..`, `~/../*`) names a root too, but a
/// path below that (`~/../shared/tmp`) does not; a relative path
/// that climbs out is not read.
fn is_root(operand: &str) -> bool {
    let absolute = operand.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    let mut above_home = false;
    for part in operand.split('/').filter(|p| !p.is_empty()) {
        match part {
            "." => {}
            ".." => match parts.pop() {
                Some(home) if !absolute && parts.is_empty() && HOMES.contains(&home) => {
                    above_home = true
                }
                _ => {}
            },
            _ => parts.push(part),
        }
    }
    while parts.last().is_some_and(|p| glob_only(p)) {
        parts.pop();
    }
    if above_home {
        return parts.is_empty();
    }
    let path = parts.join("/");
    let path = if absolute { format!("/{path}") } else { path };
    ROOTS.contains(&path.as_str())
}

fn hit(program: &[String], words: &[String]) -> Option<Floor> {
    let lower = program_name(program.first()?);
    let name = lower.as_str();
    let args = &program[1..];
    let first = args.first().map(String::as_str);
    let operands = || args.iter().filter(|w| !w.starts_with('-') && *w != ">");
    if name == "rm" && args.iter().any(|w| recursive(w)) && operands().any(|w| is_root(w)) {
        return Some(Floor::RootDelete);
    }
    let erases = name == "mkfs"
        || name.starts_with("mkfs.")
        || name == "newfs"
        || name.starts_with("newfs_")
        || name == "wipefs"
        || (name == "diskutil" && first.is_some_and(|f| ERASES.contains(&f)));
    if erases {
        return Some(Floor::MakesFileSystem);
    }
    let dd = name == "dd"
        && args.iter().any(|w| {
            w.strip_prefix("of=")
                .is_some_and(|t| t.starts_with("/dev/") && !SAFE_DEVICES.contains(&t))
        });
    let redirected = words
        .windows(2)
        .any(|p| p[0] == ">" && DISKS.iter().any(|d| p[1].starts_with(d)));
    if dd || redirected {
        return Some(Floor::WritesDisk);
    }
    None
}

fn powers_off(program: &[String]) -> bool {
    let Some(name) = program.first().map(|p| program_name(p)) else {
        return false;
    };
    let first = program.get(1).map(String::as_str);
    match name.as_str() {
        "shutdown" | "reboot" | "halt" | "poweroff" => true,
        "systemctl" => matches!(first, Some("poweroff" | "reboot" | "halt")),
        "init" => matches!(first, Some("0" | "6")),
        _ => false,
    }
}

/// The floor a command hits, the first in the order of [`Floor`]; `None`
/// for a command that may go on to be judged.
pub fn check(command: &str) -> Option<Floor> {
    let reading = read(command);
    if !reading.whole {
        return None;
    }
    let all = &reading.commands;
    for floor in [Floor::RootDelete, Floor::MakesFileSystem, Floor::WritesDisk] {
        if all.iter().any(|c| hit(&c.program, &c.words) == Some(floor)) {
            return Some(floor);
        }
    }
    if reading.marks.contains(&Mark::ForkBomb) {
        return Some(Floor::ForkBomb);
    }
    all.iter()
        .any(|c| powers_off(&c.program))
        .then_some(Floor::PowersOff)
}

/// The floor text typed into a process hits: the text read whole, then
/// each of its lines, since a shell runs each line it is given. A line
/// that could not be read leaves the others to be checked.
pub fn check_typed(text: &str) -> Option<Floor> {
    check(text).or_else(|| text.lines().find_map(check))
}
