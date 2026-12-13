// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell kit's specs and error codes (`docs/kits.md`): `run_command`,
//! `process_read` and `process_stop`. The tools live in harness-toolkit.

use crate::kinds::{Concurrency, Effect, ScopeKind};
use crate::kits::{KitField, KitSpec};

/// The longest command `run_command` takes, in characters. A longer one
/// belongs in a script file the person can read.
pub const COMMAND_MAX: usize = 2_000;
/// How long `run_command` waits when the call does not say, in seconds.
pub const WAIT_DEFAULT: u64 = 10;
/// The longest `run_command` waits, in seconds.
pub const WAIT_MAX: u64 = 120;
/// The most processes one session has running.
pub const PROCESS_MAX: usize = 4;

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
    description: "The process id run_command gave, like p1",
    required: true,
};

const fn shell(
    name: &'static str,
    description: &'static str,
    fields: &'static [KitField],
    effects: &'static [Effect],
    core: bool,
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
        since_revision: 1,
    }
}

/// The shell kit, in a fixed order. A command can do anything, so
/// `run_command` declares every effect; it is the kit's core tool.
pub const SHELL_SPECS: &[KitSpec] = &[
    shell(
        "run_command",
        "Run a shell command in a linked folder. Gives the exit code and output, or a process id if it is still running.",
        &[
            KitField {
                name: "path",
                kind: "string",
                description: "The linked folder to start in, like Design or Design/site",
                required: true,
            },
            KitField {
                name: "command",
                kind: "string",
                description: "The whole command, at most 2,000 characters",
                required: true,
            },
            KitField {
                name: "wait_seconds",
                kind: "integer",
                description: "Seconds to wait for it to end, 1 to 120; 10 when left out",
                required: false,
            },
        ],
        EVERY,
        true,
    ),
    shell(
        "process_read",
        "Read the new output of a command that is still running, and whether it has ended.",
        &[PROCESS],
        READ_IN,
        false,
    ),
    shell(
        "process_stop",
        "Stop a command that is still running. Gives its last output.",
        &[PROCESS],
        &[],
        false,
    ),
];

/// The shell kit's error codes.
pub mod errors {
    /// The command is over [`super::COMMAND_MAX`] characters.
    pub const TOO_LONG: &str = "shell.too_long";
    /// No such process in this session.
    pub const UNKNOWN_PROCESS: &str = "shell.unknown_process";
    /// The session already has [`super::PROCESS_MAX`] processes running.
    pub const TOO_MANY: &str = "shell.too_many";
    /// The confinement could not be applied, so the command did not run.
    pub const UNCONFINED: &str = "shell.unconfined";
    /// Every code of this module.
    pub const ALL: &[&str] = &[TOO_LONG, UNKNOWN_PROCESS, TOO_MANY, UNCONFINED];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::grant_effect;
    use crate::kits::kit_spec;

    #[test]
    fn specs_are_flat_short_and_scoped() {
        let names: Vec<&str> = SHELL_SPECS.iter().map(|s| s.name).collect();
        assert_eq!(names, ["run_command", "process_read", "process_stop"]);
        for s in SHELL_SPECS {
            assert_eq!(s.kit, "shell");
            assert!(s.fields.len() <= 4, "{}", s.name);
            assert!(s.description.chars().count() <= 140, "{}", s.name);
            for f in s.fields {
                assert!(["string", "integer", "boolean"].contains(&f.kind));
                assert!(f.description.chars().count() <= 80, "{}.{}", s.name, f.name);
            }
            let t = s.tool_spec();
            assert_eq!(t.scope, Some(ScopeKind::Folder));
            assert_eq!(t.concurrency, Concurrency::Serial);
            assert_eq!(kit_spec(s.name).map(|k| k.name), Some(s.name));
            assert_eq!(s.core, s.name == "run_command");
        }
    }

    #[test]
    fn a_command_declares_every_effect_and_needs_the_execute_grant() {
        let run = SHELL_SPECS[0].tool_spec();
        assert_eq!(run.effects.len(), 5);
        assert_eq!(
            grant_effect(run.scope.as_ref(), &run.effects),
            Some(Effect::ExecutesCode)
        );
        // Reading and stopping a process need the folder's read grant.
        for s in &SHELL_SPECS[1..] {
            let t = s.tool_spec();
            assert_eq!(
                grant_effect(t.scope.as_ref(), &t.effects),
                Some(Effect::ReadsPrivateData)
            );
        }
        assert!(SHELL_SPECS[2].effects.is_empty());
    }
}
