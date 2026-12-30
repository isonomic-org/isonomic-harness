// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `[delegate]`: how many helpers a session may start, and how much of its
//! turn's limits each may use (`docs/presets.md`).

use crate::validate::Check;
use serde::Deserialize;

/// `[delegate]` as written.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DelegateFile {
    pub share_percent: Option<i64>,
    pub max_children: Option<i64>,
    pub max_per_turn: Option<i64>,
    pub steps: Option<i64>,
    pub wall_seconds: Option<i64>,
}

/// The `[delegate]` table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DelegateSettings {
    /// Share of the parent's turn limits for one helper, in percent.
    pub share_percent: u32,
    /// Helpers at once in one session tree (the profile may allow fewer).
    pub max_children: u32,
    /// Helpers one parent turn may start in all.
    pub max_per_turn: u32,
    /// The most steps of a helper.
    pub steps: u32,
    /// A helper's wall-time limit in seconds; `None` takes the profile's.
    pub wall_seconds: Option<u32>,
}

impl Default for DelegateSettings {
    fn default() -> Self {
        Self {
            share_percent: 25,
            max_children: 2,
            max_per_turn: 6,
            steps: 30,
            wall_seconds: None,
        }
    }
}

/// The value at `delegate.<key>` within `lo..=hi`, else an error and
/// `default`.
fn ranged(c: &mut Check, key: &str, v: Option<i64>, lo: i64, hi: i64, default: u32) -> u32 {
    match v {
        None => default,
        Some(v) if (lo..=hi).contains(&v) => v as u32,
        Some(_) => {
            c.error(
                &format!("delegate.{key}"),
                format!("must be between {lo} and {hi}"),
            );
            default
        }
    }
}

pub(crate) fn settings(c: &mut Check, f: &DelegateFile) -> DelegateSettings {
    let d = DelegateSettings::default();
    let wall = f
        .wall_seconds
        .map(|w| ranged(c, "wall_seconds", Some(w), 60, 7_200, 600));
    DelegateSettings {
        share_percent: ranged(c, "share_percent", f.share_percent, 5, 100, d.share_percent),
        max_children: ranged(c, "max_children", f.max_children, 1, 4, d.max_children),
        max_per_turn: ranged(c, "max_per_turn", f.max_per_turn, 1, 20, d.max_per_turn),
        steps: ranged(c, "steps", f.steps, 1, 200, d.steps),
        wall_seconds: wall,
    }
}
