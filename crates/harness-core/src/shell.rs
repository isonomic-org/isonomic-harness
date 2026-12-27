// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell kit's specs, limits and error codes (`docs/kits.md`):
//! `run_command`, `process_read`, `process_stop` and `process_write`. The
//! tools live in harness-toolkit.

mod line;

pub use line::{is_secret_name, shell_line, KEYS, PROTECTED, SECRET_WORDS};

use crate::kinds::{Concurrency, Effect, ScopeKind};
use crate::kits::{KitField, KitSpec};

/// The longest command `run_command` takes and the longest text
/// `process_write` takes, in characters. A longer one belongs in a script
/// file the person can read.
pub const COMMAND_MAX: usize = 2_000;
/// How long `run_command` waits when the call does not say, in seconds.
pub const WAIT_DEFAULT: u64 = 10;
/// The longest `run_command` waits, in seconds.
pub const WAIT_MAX: u64 = 120;
/// The most processes one session has running.
pub const PROCESS_MAX: usize = 4;
/// The longest `process_read` waits for output, in seconds.
pub const READ_WAIT_MAX: u64 = 60;
/// How long a command started with a wait of 0 is watched for an early
/// end, in milliseconds.
pub const START_WINDOW_MS: u64 = 200;
/// How long a waiting read goes on collecting after the first new output,
/// in milliseconds, so one burst is one result.
pub const BURST_MS: u64 = 200;
/// How long a stop waits after the polite signal before it kills, in
/// milliseconds.
pub const STOP_GRACE_MS: u64 = 3_000;
/// The longest a stop takes before it reports a failure, in milliseconds.
pub const STOP_BOUND_MS: u64 = 5_000;
/// A process is ended this long after it started, in seconds.
pub const LIFE_S: u64 = 3_600;
/// A process is ended after this long without output, a read or a write,
/// in seconds.
pub const SILENCE_S: u64 = 900;
/// An ended process nobody read is forgotten after this long, in seconds.
pub const KEPT_S: u64 = 1_800;
/// The most output a backend holds for one command or process, in bytes.
/// Older bytes are dropped and counted.
pub const OUTPUT_KEPT: usize = 262_144;
/// A write returns after this long without new output once some arrived,
/// in milliseconds.
pub const SETTLE_QUIET_MS: u64 = 1_000;
/// The longest a write collects output, in milliseconds.
pub const SETTLE_MAX_MS: u64 = 10_000;
/// A backend that can see a blocked read checks no earlier than this long
/// after the last output, in milliseconds.
pub const WAITING_PROBE_MS: u64 = 150;
/// A backend that cannot see it reports waiting after this much silence
/// behind an unfinished line, in milliseconds.
pub const WAITING_SILENCE_MS: u64 = 3_000;
/// The most refusals a backend lists for one result.
pub const DENIED_MAX: usize = 8;
/// The tools whose subjects are commands. A deny rule on one of them
/// names them all, so a command typed into a running shell is refused as
/// if it were run.
pub const COMMAND_TOOLS: &[&str] = &["run_command", "process_write"];
/// The longest path of a refusal, in bytes, after escaping.
pub const DENIED_PATH_MAX: usize = 200;
/// How many refusals a result text names before it counts the rest.
pub const DENIED_SHOWN: usize = 3;
/// How long a backend waits after a command ended for late refusal
/// reports, in milliseconds.
pub const DENIED_LATE_MS: u64 = 100;
/// The terminal a command with input gets: columns and rows.
pub const TERMINAL_SIZE: (u16, u16) = (120, 40);
/// Live output is forwarded at most once in this many milliseconds a call.
pub const LIVE_EVERY_MS: u64 = 250;
/// The largest live output message, in bytes.
pub const LIVE_MAX: usize = 16_384;
/// The lines of output the card of a write shows, and their byte limit.
pub const CARD_LINES: usize = 10;
/// See [`CARD_LINES`].
pub const CARD_BYTES: usize = 1_200;
/// A line longer than this many characters is shortened before the fit.
pub const LINE_MAX: usize = 2_000;
/// What a shortened line keeps of its start and of its end, in characters.
pub const LINE_KEEP: (usize, usize) = (1_000, 500);

const EVERY: &[Effect] = &[
    Effect::ExecutesCode,
    Effect::ReadsPrivateData,
    Effect::IngestsUntrustedContent,
    Effect::ModifiesData,
    Effect::ActsOutward,
];
const READ_IN: &[Effect] = &[Effect::ReadsPrivateData, Effect::IngestsUntrustedContent];

const PROCESS: KitField = KitField {
    name: "process",
    kind: "string",
    description: "Process id, like p1",
    required: true,
};

const fn field(
    name: &'static str,
    kind: &'static str,
    description: &'static str,
    required: bool,
) -> KitField {
    KitField {
        name,
        kind,
        description,
        required,
    }
}

const fn shell(
    name: &'static str,
    description: &'static str,
    fields: &'static [KitField],
    effects: &'static [Effect],
    core: bool,
    since_revision: u32,
) -> KitSpec {
    KitSpec {
        kit: "shell",
        name,
        description,
        fields,
        effects,
        concurrency: Concurrency::Serial,
        scope: ScopeKind::Folder,
        core,
        since_revision,
    }
}

/// The shell kit, in a fixed order, which is also the order of admission
/// after the core tool. A command can do anything, so `run_command` and
/// `process_write` declare every effect; `run_command` is the kit's core
/// tool, and the other three are offered only with it.
pub const SHELL_SPECS: &[KitSpec] = &[
    shell(
        "run_command",
        "Run a shell command in a linked folder. A long one becomes a process.",
        &[
            field("path", "string", "Linked folder", true),
            field("command", "string", "Max 2,000 characters", true),
            field("wait_seconds", "integer", "Default 10; 0: background", false),
            field("input", "boolean", "Takes input later", false),
        ],
        EVERY,
        true,
        1,
    ),
    shell(
        "process_read",
        "Read the new output of a command that is still running, and whether it has ended.",
        &[
            PROCESS,
            field("wait_seconds", "integer", "Wait for output, 0 to 60", false),
        ],
        READ_IN,
        false,
        1,
    ),
    shell(
        "process_stop",
        "Stop a command that is still running. Gives its last output.",
        &[PROCESS],
        &[],
        false,
        1,
    ),
    shell(
        "process_write",
        "Send text and a key (enter, none, tab, escape, up, down, ctrl-c, ctrl-d) to the input of a running process.",
        &[
            PROCESS,
            field("text", "string", "Max 2,000 characters", false),
            field("key", "string", "Key after the text; enter if left out", false),
        ],
        EVERY,
        false,
        5,
    ),
];

/// The shell kit's error codes.
pub mod errors {
    /// The command or the text is over [`super::COMMAND_MAX`] characters.
    pub const TOO_LONG: &str = "shell.too_long";
    /// No such process in this session.
    pub const UNKNOWN_PROCESS: &str = "shell.unknown_process";
    /// The session already has [`super::PROCESS_MAX`] processes running.
    pub const TOO_MANY: &str = "shell.too_many";
    /// The confinement could not be applied, so the command did not run.
    pub const UNCONFINED: &str = "shell.unconfined";
    /// The command floor: the assistant never runs this command.
    pub const FORBIDDEN: &str = "shell.forbidden";
    /// The process has ended, so nothing can be sent to it.
    pub const ENDED: &str = "shell.ended";
    /// The process takes no input: it was started without, or its input
    /// was closed.
    pub const NO_INPUT: &str = "shell.no_input";
    /// The process asks for a password. Only the person types it.
    pub const SECRET_PROMPT: &str = "shell.secret_prompt";
    /// The process was still alive [`super::STOP_BOUND_MS`] after a stop.
    pub const STOP_FAILED: &str = "shell.stop_failed";
    /// Every code of this module.
    pub const ALL: &[&str] = &[
        TOO_LONG,
        UNKNOWN_PROCESS,
        TOO_MANY,
        UNCONFINED,
        FORBIDDEN,
        ENDED,
        NO_INPUT,
        SECRET_PROMPT,
        STOP_FAILED,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::grant_effect;
    use crate::kits::kit_spec;
    use crate::offer::bytes::spec_bytes;

    #[test]
    fn specs_are_flat_short_and_scoped() {
        let names: Vec<&str> = SHELL_SPECS.iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            [
                "run_command",
                "process_read",
                "process_stop",
                "process_write"
            ]
        );
        let bytes: Vec<usize> = SHELL_SPECS
            .iter()
            .map(|s| spec_bytes(&s.tool_spec()))
            .collect();
        for s in SHELL_SPECS {
            assert_eq!(s.kit, "shell");
            assert!(s.fields.len() <= 4, "{}", s.name);
            assert!(s.description.chars().count() <= 140, "{}", s.name);
            for f in s.fields {
                assert!(["string", "integer", "boolean"].contains(&f.kind));
                assert!(f.description.chars().count() <= 40, "{}.{}", s.name, f.name);
            }
            let t = s.tool_spec();
            assert!(spec_bytes(&t) <= 400, "{}: {}", s.name, spec_bytes(&t));
            assert_eq!(t.scope, Some(ScopeKind::Folder));
            assert_eq!(t.concurrency, Concurrency::Serial);
            assert_eq!(kit_spec(s.name).map(|k| k.name), Some(s.name));
            assert_eq!(s.core, s.name == "run_command");
        }
        assert_eq!(bytes, [399, 287, 191, 379]);
        assert_eq!(SHELL_SPECS[3].since_revision, 5);
        // One byte more on any spec at the limit would fail the check.
        let mut long = SHELL_SPECS[0].tool_spec();
        long.description.push_str(&"x".repeat(401 - bytes[0]));
        assert!(spec_bytes(&long) > 400);
    }

    #[test]
    fn a_command_declares_every_effect_and_needs_the_execute_grant() {
        for i in [0, 3] {
            let t = SHELL_SPECS[i].tool_spec();
            assert_eq!(t.effects.len(), 5);
            assert_eq!(
                grant_effect(t.scope.as_ref(), &t.effects),
                Some(Effect::ExecutesCode)
            );
        }
        // Reading and stopping a process need the folder's read grant.
        for s in &SHELL_SPECS[1..3] {
            let t = s.tool_spec();
            assert_eq!(
                grant_effect(t.scope.as_ref(), &t.effects),
                Some(Effect::ReadsPrivateData)
            );
        }
        assert!(SHELL_SPECS[2].effects.is_empty());
    }
}
