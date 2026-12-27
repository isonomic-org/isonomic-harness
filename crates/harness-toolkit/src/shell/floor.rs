// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The command floor: a short, fixed list of commands the assistant never
//! runs, whatever the preset, the grants or the person's earlier answers
//! say. Only programs in command position count, read the way the danger
//! marks read them; quoted text and arguments never do. A command that
//! could not be read whole is not floored: it asks, with a warning.

use super::danger::{read, Mark};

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

fn base(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}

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

/// Whether an operand names a root or its contents: trailing `/`, `/*`
/// and `/.*` come off, as many as there are, and nothing left is `/`
/// itself (`/*`, `//`, `/.*`).
fn is_root(operand: &str) -> bool {
    let mut w = operand;
    while let Some(less) = ["/*", "/.*", "/"].iter().find_map(|s| w.strip_suffix(s)) {
        w = less;
    }
    (w.is_empty() && !operand.is_empty()) || ROOTS.contains(&w)
}

fn hit(program: &[String], words: &[String]) -> Option<Floor> {
    let name = base(program.first()?);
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
    let Some(name) = program.first().map(|p| base(p)) else {
        return false;
    };
    let first = program.get(1).map(String::as_str);
    match name {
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
